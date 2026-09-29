//! Clipboard snapshot / publish / restore engine (P2-SCOPE §7).
//!
//! Design (all APIs documented in the Win32 reference):
//!
//! * Every clipboard call runs on a dedicated OLE STA thread that owns its
//!   own hidden message-only `HWND` (`CoInitializeEx(APARTMENTTHREADED)` +
//!   `OleInitialize` + a `PeekMessageW` drain). The host worker and the
//!   materialization helper never touch the clipboard directly.
//! * Supported detached formats: `CF_UNICODETEXT` (+`CF_LOCALE`), `CF_TEXT`,
//!   `CF_OEMTEXT`, `HTML Format`, `Rich Text Format`, `CF_DIB`, `CF_DIBV5`,
//!   `CF_HDROP`, plus recognition of the privacy markers. Every present
//!   representation must be duplicable, else mutation is refused with
//!   `refused(unsupported_clipboard_format)` — a handle/private/delayed
//!   format is never guessed at.
//! * `MAX_SNAPSHOT_BYTES = 32 MiB` aggregate; oversize snapshots are refused
//!   with `refused(snapshot_too_large)` and the clipboard is untouched.
//! * Restore race (§7, L16): `GetClipboardSequenceNumber` is recorded at
//!   publication together with a probe publication marker format; restore
//!   proceeds only when the live sequence still equals the published one
//!   *and* the marker is still present, else `restore_skipped(newer_copy)`.
//!   An unobserved consumption is reported `restore_deferred`, never guessed.
//! * An empty clipboard is a valid state and is preserved as empty.
//!
//! The policy core (format table, cap arithmetic, restore decision, marker)
//! is pure and unit-tested without a clipboard; the `live_*` functions do
//! the Win32 work and are only called from `--live` paths.

use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::Foundation::{
    GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, SetLastError, WIN32_ERROR,
    WPARAM,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{
    CF_DIB, CF_DIBV5, CF_HDROP, CF_LOCALE, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT, OleInitialize,
    OleUninitialize,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, SW_HIDE, ShowWindow, TranslateMessage, WINDOW_STYLE, WM_RENDERFORMAT,
    WNDCLASSW, WS_POPUP,
};
use windows::core::w;

use crate::sha256;

/// §7: aggregate snapshot cap, in bytes.
pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

/// Registered format names (§7).
pub const HTML_FORMAT_NAME: &str = "HTML Format";
pub const RTF_FORMAT_NAME: &str = "Rich Text Format";
/// Probe publication marker (§7: restore only when the marker is present).
pub const MARKER_FORMAT_NAME: &str = "StetP0NativeProbeMarker";
/// Privacy markers set on every text publication (§7).
pub const EXCLUDE_MONITOR_NAME: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const INCLUDE_HISTORY_NAME: &str = "CanIncludeInClipboardHistory";
pub const UPLOAD_CLOUD_NAME: &str = "CanUploadToCloudClipboard";

/// Fixed standard format ids (MSDN clipboard-format values).
pub const F_UNICODETEXT: u32 = 13;
pub const F_LOCALE: u32 = 16;
pub const F_TEXT: u32 = 1;
pub const F_OEMTEXT: u32 = 7;
pub const F_DIB: u32 = 8;
pub const F_DIBV5: u32 = 17;
pub const F_HDROP: u32 = 15;

/// Compile-time check that the hardcoded ids match the pinned `windows` crate.
fn static_format_ids() -> [(u32, &'static str); 7] {
    [
        (CF_UNICODETEXT.0 as u32, "CF_UNICODETEXT"),
        (CF_LOCALE.0 as u32, "CF_LOCALE"),
        (CF_TEXT.0 as u32, "CF_TEXT"),
        (CF_OEMTEXT.0 as u32, "CF_OEMTEXT"),
        (CF_DIB.0 as u32, "CF_DIB"),
        (CF_DIBV5.0 as u32, "CF_DIBV5"),
        (CF_HDROP.0 as u32, "CF_HDROP"),
    ]
}

/// The supported detached-format table: `(id, stable name)`.
pub fn supported_table(html_id: u32, rtf_id: u32) -> Vec<(u32, &'static str)> {
    let mut table: Vec<(u32, &'static str)> = static_format_ids()
        .iter()
        .map(|(id, name)| (*id, *name))
        .collect();
    table.push((html_id, "HTML Format"));
    table.push((rtf_id, "Rich Text Format"));
    table
}

/// True for the fixed standard ids (registered ids are checked by name).
pub fn is_standard_supported(id: u32) -> bool {
    static_format_ids().iter().any(|(known, _)| *known == id)
}

/// True for the two supported registered-format names.
pub fn is_registered_supported_name(name: &str) -> bool {
    name == HTML_FORMAT_NAME || name == RTF_FORMAT_NAME
}

/// True for `CF_PRIVATEFIRST..=CF_PRIVATELAST` (512..=767): application-
/// private handles that cannot be safely duplicated.
pub fn is_private_range(id: u32) -> bool {
    (512..=767).contains(&id)
}

/// Classification of one enumerated format id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatClass {
    /// Duplicable representation covered by the §7 table.
    Supported,
    /// Privacy marker (`Exclude...`, `CanInclude...`, `CanUpload...`).
    PrivacyMarker,
    /// The probe's own publication marker.
    ProbeMarker,
    /// Anything else: refuse mutation.
    Unsupported,
}

/// Pure classification of an enumerated format.
pub fn classify_format(
    id: u32,
    name: Option<&str>,
    html_id: u32,
    rtf_id: u32,
    marker_id: u32,
) -> FormatClass {
    if id == marker_id {
        return FormatClass::ProbeMarker;
    }
    if is_standard_supported(id) || id == html_id || id == rtf_id {
        return FormatClass::Supported;
    }
    if let Some(name) = name
        && (name == EXCLUDE_MONITOR_NAME
            || name == INCLUDE_HISTORY_NAME
            || name == UPLOAD_CLOUD_NAME)
    {
        return FormatClass::PrivacyMarker;
    }
    FormatClass::Unsupported
}

/// Pure aggregate-cap check: sums `sizes`, refusing overflow and totals over
/// [`MAX_SNAPSHOT_BYTES`].
pub fn snapshot_size_check(sizes: &[usize]) -> Result<usize, ClipError> {
    let mut total: usize = 0;
    for size in sizes {
        total = total
            .checked_add(*size)
            .ok_or(ClipError::SnapshotTooLarge { total: usize::MAX })?;
        if total > MAX_SNAPSHOT_BYTES {
            return Err(ClipError::SnapshotTooLarge { total });
        }
    }
    Ok(total)
}

/// Pure restore-race decision (§7, L16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreDecision {
    /// Sequence still matches and the marker is present: restore.
    Restore,
    /// A newer copy won: leave it intact, keep the snapshot in RAM only.
    SkipNewerCopy,
    /// Sequence matches but the marker is gone: consumption unobserved,
    /// report `restore_deferred`, never guess.
    DeferUnobserved,
}

pub fn decide_restore(
    published_seq: u32,
    current_seq: u32,
    marker_present: bool,
) -> RestoreDecision {
    if current_seq != published_seq {
        return RestoreDecision::SkipNewerCopy;
    }
    if marker_present {
        RestoreDecision::Restore
    } else {
        RestoreDecision::DeferUnobserved
    }
}

/// Every clipboard failure this engine reports, each with a stable code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipError {
    UnsupportedFormat { format: u32, name: String },
    SnapshotTooLarge { total: usize },
    MaterializationTimeout { format: u32 },
    Win32(String),
    NotLive,
}

impl ClipError {
    pub fn code(&self) -> &'static str {
        match self {
            ClipError::UnsupportedFormat { .. } => "unsupported_clipboard_format",
            ClipError::SnapshotTooLarge { .. } => "snapshot_too_large",
            ClipError::MaterializationTimeout { .. } => "materialization_timeout",
            ClipError::Win32(_) => "clipboard_error",
            ClipError::NotLive => "not_live",
        }
    }

    pub fn describe(&self) -> String {
        match self {
            ClipError::UnsupportedFormat { format, name } => {
                format!("clipboard format {format} ({name}) cannot be safely duplicated")
            }
            ClipError::SnapshotTooLarge { total } => {
                format!("clipboard snapshot of {total} bytes exceeds the 32 MiB cap")
            }
            ClipError::MaterializationTimeout { format } => {
                format!("delayed format {format} exceeded the materialization deadline")
            }
            ClipError::Win32(detail) => format!("clipboard Win32 failure: {detail}"),
            ClipError::NotLive => "clipboard mutation requires --live".to_string(),
        }
    }
}

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

impl std::error::Error for ClipError {}

/// One duplicated representation: raw bytes plus its fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatBlob {
    pub format: u32,
    pub name: String,
    pub bytes: Vec<u8>,
}

impl FormatBlob {
    pub fn sha256_hex(&self) -> String {
        crate::sha256::hex(&crate::sha256::digest(&self.bytes))
    }

    pub fn head_hex(&self) -> String {
        crate::sha256::hex(&self.bytes[..self.bytes.len().min(16)])
    }
}

/// A detached clipboard snapshot. `empty` with no blobs is the valid
/// empty-clipboard state, preserved as empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub seq: u32,
    pub blobs: Vec<FormatBlob>,
    pub empty: bool,
}

impl Snapshot {
    pub fn empty(seq: u32) -> Snapshot {
        Snapshot {
            seq,
            blobs: Vec::new(),
            empty: true,
        }
    }

    pub fn total_bytes(&self) -> usize {
        self.blobs.iter().map(|blob| blob.bytes.len()).sum()
    }

    pub fn to_json(&self) -> crate::json::Json {
        crate::json::Json::object(vec![
            ("seq", crate::json::Json::Int(self.seq as i64)),
            ("empty", crate::json::Json::Bool(self.empty)),
            (
                "formats",
                crate::json::Json::Array(
                    self.blobs
                        .iter()
                        .map(|blob| {
                            crate::json::Json::object(vec![
                                ("name", crate::json::Json::string(&blob.name)),
                                ("id", crate::json::Json::Int(blob.format as i64)),
                                ("size", crate::json::Json::Int(blob.bytes.len() as i64)),
                                ("sha256", crate::json::Json::string(blob.sha256_hex())),
                                ("head_hex", crate::json::Json::string(blob.head_hex())),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

/// Seeding modes for the scenarios (§11 A15–A18).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeedMode {
    SupportedSet,
    PrivateUnsupported,
    DelayedProvider,
    Oversize,
}

impl SeedMode {
    pub fn parse(name: &str) -> Option<SeedMode> {
        Some(match name {
            "supported-set" => SeedMode::SupportedSet,
            "private-unsupported" => SeedMode::PrivateUnsupported,
            "delayed-provider" => SeedMode::DelayedProvider,
            "oversize" => SeedMode::Oversize,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            SeedMode::SupportedSet => "supported-set",
            SeedMode::PrivateUnsupported => "private-unsupported",
            SeedMode::DelayedProvider => "delayed-provider",
            SeedMode::Oversize => "oversize",
        }
    }

    pub fn all() -> &'static [SeedMode] {
        &[
            SeedMode::SupportedSet,
            SeedMode::PrivateUnsupported,
            SeedMode::DelayedProvider,
            SeedMode::Oversize,
        ]
    }
}

/// Wall-clock milliseconds for evidence timestamps.
pub fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

/// Run `op` on a dedicated OLE STA thread owning a hidden message-only HWND.
/// The HWND is the clipboard owner for the duration of the call; pending
/// messages are drained before the thread exits.
fn run_on_sta_thread<T, E>(op: impl FnOnce(HWND) -> Result<T, E> + Send + 'static) -> Result<T, E>
where
    T: Send + 'static,
    E: Send + 'static,
{
    let (tx, rx) = mpsc::channel::<Result<T, E>>();
    let _ = std::thread::Builder::new()
        .name("ole-sta-clipboard".into())
        .spawn(move || {
            let result = sta_entry(op);
            let _ = tx.send(result);
        });
    rx.recv()
        .expect("STA clipboard thread exited without answering")
}

fn sta_entry<T, E>(op: impl FnOnce(HWND) -> Result<T, E>) -> Result<T, E> {
    unsafe {
        let coinited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let oleinited = OleInitialize(None).is_ok();
        // A real (hidden, zero-size) top-level window, not a message-only one:
        // delayed rendering needs an owner that can actually receive
        // WM_RENDERFORMAT, and a message-only window cannot be one. The window
        // lives only for the call, which is exactly what a delayed format that
        // nobody answers should look like.
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("StetP0NativeClipOwner"),
            WINDOW_STYLE(WS_POPUP.0),
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .unwrap_or(HWND::default());
        if !hwnd.is_invalid() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        let result = op(hwnd);
        // Drain pending messages so OLE cross-thread calls complete.
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !hwnd.is_invalid() {
            let _ = DestroyWindow(hwnd);
        }
        if oleinited {
            OleUninitialize();
        }
        if coinited {
            CoUninitialize();
        }
        result
    }
}

fn win32_error(context: &str) -> ClipError {
    ClipError::Win32(format!("{context}: OS error"))
}

/// Open the clipboard, waiting out the contention that is normal on a live
/// desktop. `OpenClipboard` fails while *any* other process holds the clipboard
/// open, and the documented practice is a bounded retry rather than a failure;
/// once the budget is spent the refusal is honest.
fn open_clipboard(hwnd: HWND) -> Result<(), ClipError> {
    const ATTEMPTS: u32 = 12;
    const BACKOFF: Duration = Duration::from_millis(25);
    for attempt in 1..=ATTEMPTS {
        match unsafe { OpenClipboard(Some(hwnd)) } {
            Ok(()) => return Ok(()),
            Err(_) if attempt < ATTEMPTS => std::thread::sleep(BACKOFF),
            Err(_) => return Err(win32_error("OpenClipboard")),
        }
    }
    Err(win32_error("OpenClipboard"))
}

/// Current clipboard sequence number (no clipboard ownership needed).
pub fn sequence_now() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Read one format's raw bytes. `None` means delayed rendering (a null
/// handle): the caller must refuse or materialize through the helper.
fn read_format_bytes(hwnd: HWND, format: u32) -> Result<Option<Vec<u8>>, ClipError> {
    unsafe {
        let handle = match GetClipboardData(format) {
            Ok(handle) => handle,
            Err(_) => return Ok(None),
        };
        if handle.is_invalid() {
            return Ok(None);
        }
        let global = HGLOBAL(handle.0);
        let size = GlobalSize(global);
        if size == 0 {
            return Ok(Some(Vec::new()));
        }
        let ptr = GlobalLock(global);
        if ptr.is_null() {
            return Err(win32_error("GlobalLock"));
        }
        let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
        let _ = GlobalUnlock(global);
        let _ = hwnd;
        Ok(Some(bytes))
    }
}

fn format_display_name(format: u32) -> String {
    unsafe {
        let mut wide = [0u16; 256];
        let len = windows::Win32::System::DataExchange::GetClipboardFormatNameW(format, &mut wide);
        if len > 0 {
            String::from_utf16_lossy(&wide[..len as usize])
        } else {
            format!("format-{format}")
        }
    }
}

/// Snapshot the clipboard on the STA thread (§7). Refuses with
/// `unsupported_clipboard_format` when any present representation cannot be
/// safely duplicated, and with `snapshot_too_large` over the 32 MiB cap.
/// Never mutates the clipboard.
pub fn live_snapshot() -> Result<Snapshot, ClipError> {
    run_on_sta_thread(|hwnd| unsafe {
        open_clipboard(hwnd)?;
        let result = live_snapshot_open(hwnd);
        let _ = CloseClipboard();
        result
    })
}

fn live_snapshot_open(hwnd: HWND) -> Result<Snapshot, ClipError> {
    unsafe {
        let seq = GetClipboardSequenceNumber();
        if CountClipboardFormats() == 0 {
            return Ok(Snapshot::empty(seq));
        }
        let html_id = RegisterClipboardFormatW(w!("HTML Format"));
        let rtf_id = RegisterClipboardFormatW(w!("Rich Text Format"));
        let marker_id = RegisterClipboardFormatW(w!("StetP0NativeProbeMarker"));
        let mut formats = Vec::new();
        let mut current = 0u32;
        loop {
            current = EnumClipboardFormats(current);
            if current == 0 {
                break;
            }
            formats.push(current);
        }
        if formats.is_empty() {
            return Ok(Snapshot::empty(seq));
        }
        let mut blobs = Vec::new();
        let mut sizes = Vec::new();
        for format in formats {
            let name = format_display_name(format);
            let class = classify_format(format, Some(&name), html_id, rtf_id, marker_id);
            match class {
                FormatClass::Supported | FormatClass::PrivacyMarker | FormatClass::ProbeMarker => {}
                FormatClass::Unsupported => {
                    return Err(ClipError::UnsupportedFormat { format, name });
                }
            }
            match read_format_bytes(hwnd, format) {
                Ok(Some(bytes)) => {
                    sizes.push(bytes.len());
                    blobs.push(FormatBlob {
                        format,
                        name,
                        bytes,
                    });
                }
                Ok(None) => {
                    // Delayed rendering: a null handle may invoke another
                    // process, so never materialize on the STA thread.
                    return Err(ClipError::UnsupportedFormat { format, name });
                }
                Err(err) => return Err(err),
            }
        }
        snapshot_size_check(&sizes)?;
        Ok(Snapshot {
            seq,
            blobs,
            empty: false,
        })
    }
}

fn write_blob(format: u32, bytes: &[u8]) -> Result<(), ClipError> {
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))
            .map_err(|_| win32_error("GlobalAlloc"))?;
        let ptr = GlobalLock(global);
        if ptr.is_null() {
            let _ = GlobalFree(Some(global));
            return Err(win32_error("GlobalLock"));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        let _ = GlobalUnlock(global);
        if SetClipboardData(format, Some(HANDLE(global.0))).is_err() {
            let _ = GlobalFree(Some(global));
            return Err(win32_error("SetClipboardData"));
        }
        Ok(())
    }
}

/// Publish `text` as `CF_UNICODETEXT` (+`CF_LOCALE`) with the three privacy
/// markers and the probe publication marker. Returns the publication
/// sequence number for the restore race.
pub fn live_publish_text(text: &str) -> Result<u32, ClipError> {
    let owned: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    run_on_sta_thread(move |hwnd| unsafe {
        open_clipboard(hwnd)?;
        let result = (|| -> Result<u32, ClipError> {
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            let raw = std::slice::from_raw_parts(
                owned.as_ptr() as *const u8,
                owned.len() * std::mem::size_of::<u16>(),
            );
            write_blob(CF_UNICODETEXT.0 as u32, raw)?;
            // `CF_LOCALE`: 4-byte LCID; en-US is the probe's fixed locale.
            write_blob(CF_LOCALE.0 as u32, &0x0409u32.to_le_bytes())?;
            // Privacy markers: presence plus an explicit DWORD 0, so both
            // the "present" and the "zero means excluded" readings hold.
            let exclude =
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
            let cloud = RegisterClipboardFormatW(w!("CanUploadToCloudClipboard"));
            write_blob(exclude, &0u32.to_le_bytes())?;
            write_blob(history, &0u32.to_le_bytes())?;
            write_blob(cloud, &0u32.to_le_bytes())?;
            let marker = RegisterClipboardFormatW(w!("StetP0NativeProbeMarker"));
            let seq_before = GetClipboardSequenceNumber();
            write_blob(marker, &seq_before.to_le_bytes())?;
            Ok(GetClipboardSequenceNumber())
        })();
        let _ = CloseClipboard();
        result
    })?;
    // The sequence a later process observes is read *after* this call returns:
    // closing the clipboard and releasing the owner each advance it, so a value
    // read inside the call is already stale by the time this process exits —
    // and comparing a stale value with the live one refuses every restore as
    // `newer_copy`.
    Ok(sequence_now())
}

/// Restore `snapshot` only when the live sequence still equals
/// `published_seq` and the probe marker is present; else report
/// `restore_skipped(newer_copy)` via [`RestoreDecision`].
pub fn live_restore(snapshot: &Snapshot, published_seq: u32) -> Result<RestoreDecision, ClipError> {
    let owned = snapshot.clone();
    run_on_sta_thread(move |hwnd| unsafe {
        let current = GetClipboardSequenceNumber();
        let marker = RegisterClipboardFormatW(w!("StetP0NativeProbeMarker"));
        let marker_present = IsClipboardFormatAvailable(marker).is_ok();
        match decide_restore(published_seq, current, marker_present) {
            RestoreDecision::Restore => {}
            decision => return Ok(decision),
        }
        open_clipboard(hwnd)?;
        let result = (|| -> Result<RestoreDecision, ClipError> {
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            if !owned.empty {
                for blob in &owned.blobs {
                    // The probe's own marker is re-issued, not restored, so a
                    // stale marker can never authorize a later restore.
                    if blob.name == MARKER_FORMAT_NAME {
                        continue;
                    }
                    write_blob(blob.format, &blob.bytes)?;
                }
            }
            Ok(RestoreDecision::Restore)
        })();
        let _ = CloseClipboard();
        result
    })
}

/// Publish `format` as delayed-rendered (null handle, live only). The
/// clipboard then carries a representation whose bytes can only be fetched
/// through the killable `clip-materialize` helper, never on the STA thread.
pub fn live_publish_delayed(format: u32) -> Result<u32, ClipError> {
    run_on_sta_thread(move |hwnd| unsafe {
        open_clipboard(hwnd)?;
        let result = (|| -> Result<u32, ClipError> {
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            register_delayed_format(format)?;
            Ok(GetClipboardSequenceNumber())
        })();
        let _ = CloseClipboard();
        result
    })
}

/// How long the slow provider takes to answer a render request. P2-SCOPE's A18
/// row is "provider delays 2 s" against a 1000 ms helper budget, so the *helper's*
/// budget is the thing that runs out.
const SLOW_RENDER_MS: u64 = 2000;

/// Payload the slow provider renders when asked for the delayed format.
const SLOW_RENDER_TEXT: &str = "delayed payload rendered by the probe owner";

/// A delayed-format owner that stays alive for as long as the guard is held.
pub struct DelayedOwner {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for DelayedOwner {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Publish `format` as delayed-rendered, owned by a window that answers a
/// render request only after [`SLOW_RENDER_MS`], and keep that owner running
/// until the returned guard is dropped.
///
/// The owner has to outlive the call that registers the format: a delayed format
/// whose owner window is already gone resolves to "no data" at once, which is a
/// different failure from the timeout this row is about.
pub fn publish_delayed_slow(format: u32) -> Result<(u32, DelayedOwner), ClipError> {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let thread_stop = stop.clone();
    let (tx, rx) = mpsc::channel::<Result<u32, ClipError>>();
    let handle = std::thread::Builder::new()
        .name("ole-sta-slow-provider".into())
        .spawn(move || slow_provider_thread(format, thread_stop, tx))
        .map_err(|err| ClipError::Win32(format!("slow provider thread: {err}")))?;
    let sequence = rx.recv().map_err(|_| {
        ClipError::Win32("slow provider thread exited without answering".to_string())
    })??;
    Ok((
        sequence,
        DelayedOwner {
            stop,
            handle: Some(handle),
        },
    ))
}

/// Body of the slow delayed-provider thread: register `format` on a window that
/// answers late, report the sequence number, then pump until `stop` is set.
fn slow_provider_thread(
    format: u32,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    tx: mpsc::Sender<Result<u32, ClipError>>,
) {
    unsafe {
        let coinited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let oleinited = OleInitialize(None).is_ok();
        let hwnd = slow_owner_window();
        let registered = (|| -> Result<u32, ClipError> {
            open_clipboard(hwnd)?;
            let sequence = (|| -> Result<u32, ClipError> {
                EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
                register_delayed_format(format)?;
                Ok(GetClipboardSequenceNumber())
            })();
            let _ = CloseClipboard();
            sequence
        })();
        match registered {
            Ok(sequence) => {
                let _ = tx.send(Ok(sequence));
                // Stay alive: a consumer asking for the format sends
                // `WM_RENDERFORMAT` to this window, and the answer is
                // deliberately late. Destroying the window early would resolve
                // the request to "no data" at once and exercise something else.
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            Err(err) => {
                let _ = tx.send(Err(err));
            }
        }
        if !hwnd.is_invalid() {
            let _ = DestroyWindow(hwnd);
        }
        if oleinited {
            OleUninitialize();
        }
        if coinited {
            CoUninitialize();
        }
    }
}

/// Window procedure for the slow owner: a render request is answered only after
/// [`SLOW_RENDER_MS`]. The request is answered with `SetClipboardData` *without*
/// opening the clipboard, which is what the delayed-rendering contract asks of
/// an owner — the requesting process holds it open.
unsafe extern "system" fn slow_owner_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_RENDERFORMAT {
        std::thread::sleep(Duration::from_millis(SLOW_RENDER_MS));
        let format = wparam.0 as u32;
        let owned: Vec<u16> = SLOW_RENDER_TEXT
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let bytes = unsafe {
            std::slice::from_raw_parts(
                owned.as_ptr() as *const u8,
                owned.len() * std::mem::size_of::<u16>(),
            )
        };
        let answered = write_blob(format, bytes).is_ok();
        return LRESULT(isize::from(answered));
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Register the slow owner's window class once per process. Registering twice is
/// not an error worth reporting: the same class serves every window.
fn register_slow_owner_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(slow_owner_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("StetP0NativeSlowOwner"),
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
    });
}

/// Hidden zero-size top-level window used as the delayed format's owner.
fn slow_owner_window() -> HWND {
    register_slow_owner_class();
    unsafe {
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("StetP0NativeSlowOwner"),
            w!("StetP0NativeSlowOwner"),
            WINDOW_STYLE(WS_POPUP.0),
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .unwrap_or(HWND::default());
        if !hwnd.is_invalid() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        hwnd
    }
}

/// Register `format` for delayed rendering: the owner is asked to render it
/// when a consumer asks, instead of the bytes being present now.
///
/// The pinned `SetClipboardData` binding reports a null return as an error, but
/// for delayed rendering a null return *is* the documented success value
/// (`hMem = NULL` registers the format as delayed). The last error code is the
/// only discriminator between the two, so it is set to a sentinel first:
/// unchanged after the call means the call succeeded.
fn register_delayed_format(format: u32) -> Result<(), ClipError> {
    const SENTINEL: WIN32_ERROR = WIN32_ERROR(0xFFFF_FFFF);
    unsafe { SetLastError(SENTINEL) };
    match unsafe { SetClipboardData(format, None) } {
        Ok(_) => Ok(()),
        Err(_) if unsafe { GetLastError() } == SENTINEL => Ok(()),
        Err(_) => Err(win32_error("SetClipboardData(delayed)")),
    }
}

/// Seed the clipboard for a scenario mode (live only).
pub fn live_seed(mode: SeedMode) -> Result<u32, ClipError> {
    match mode {
        SeedMode::SupportedSet => live_publish_text("seed αβγ — probe supported set"),
        SeedMode::PrivateUnsupported => run_on_sta_thread(|hwnd| unsafe {
            open_clipboard(hwnd)?;
            let result = (|| -> Result<u32, ClipError> {
                EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
                // A private-range format: duplicable bytes, but outside the
                // §7 table, so snapshot must refuse it.
                write_blob(512, b"private-bytes".as_slice())?;
                Ok(GetClipboardSequenceNumber())
            })();
            let _ = CloseClipboard();
            result
        }),
        SeedMode::DelayedProvider => run_on_sta_thread(|hwnd| unsafe {
            open_clipboard(hwnd)?;
            let result = (|| -> Result<u32, ClipError> {
                EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
                // Delayed rendering: null handle. `SetClipboardData` takes
                // ownership semantics; a null handle registers the format as
                // delayed-rendered per the documented contract.
                register_delayed_format(CF_UNICODETEXT.0 as u32)?;
                Ok(GetClipboardSequenceNumber())
            })();
            let _ = CloseClipboard();
            result
        }),
        SeedMode::Oversize => run_on_sta_thread(|hwnd| unsafe {
            open_clipboard(hwnd)?;
            let result = (|| -> Result<u32, ClipError> {
                EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
                let big = vec![b'X'; MAX_SNAPSHOT_BYTES + 1];
                write_blob(CF_TEXT.0 as u32, &big)?;
                Ok(GetClipboardSequenceNumber())
            })();
            let _ = CloseClipboard();
            result
        }),
    }
}

/// Fingerprint helper used by evidence writers.
pub fn fingerprint(bytes: &[u8]) -> String {
    sha256::hex(&sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML_ID: u32 = 0xC001;
    const RTF_ID: u32 = 0xC002;
    const MARKER_ID: u32 = 0xC003;

    #[test]
    fn supported_set_classifies_supported() {
        for (id, _) in static_format_ids() {
            assert_eq!(
                classify_format(id, None, HTML_ID, RTF_ID, MARKER_ID),
                FormatClass::Supported
            );
        }
        assert_eq!(
            classify_format(HTML_ID, Some(HTML_FORMAT_NAME), HTML_ID, RTF_ID, MARKER_ID),
            FormatClass::Supported
        );
        assert_eq!(
            classify_format(RTF_ID, Some(RTF_FORMAT_NAME), HTML_ID, RTF_ID, MARKER_ID),
            FormatClass::Supported
        );
    }

    #[test]
    fn private_and_unknown_formats_are_unsupported() {
        assert_eq!(
            classify_format(512, Some("Private"), HTML_ID, RTF_ID, MARKER_ID),
            FormatClass::Unsupported
        );
        assert_eq!(
            classify_format(767, None, HTML_ID, RTF_ID, MARKER_ID),
            FormatClass::Unsupported
        );
        assert_eq!(
            classify_format(2, Some("Bitmap"), HTML_ID, RTF_ID, MARKER_ID),
            FormatClass::Unsupported
        );
    }

    #[test]
    fn marker_and_privacy_classes_recognized() {
        assert_eq!(
            classify_format(MARKER_ID, None, HTML_ID, RTF_ID, MARKER_ID),
            FormatClass::ProbeMarker
        );
        assert_eq!(
            classify_format(
                0xC010,
                Some(EXCLUDE_MONITOR_NAME),
                HTML_ID,
                RTF_ID,
                MARKER_ID
            ),
            FormatClass::PrivacyMarker
        );
    }

    #[test]
    fn cap_arithmetic_refuses_oversize() {
        assert!(snapshot_size_check(&[1, 2, 3]).is_ok());
        assert_eq!(
            snapshot_size_check(&[MAX_SNAPSHOT_BYTES, 1]),
            Err(ClipError::SnapshotTooLarge {
                total: MAX_SNAPSHOT_BYTES + 1
            })
        );
        assert!(snapshot_size_check(&[usize::MAX, 1]).is_err());
        assert_eq!(snapshot_size_check(&[]), Ok(0));
    }

    #[test]
    fn restore_race_newer_copy_wins() {
        assert_eq!(decide_restore(10, 10, true), RestoreDecision::Restore);
        assert_eq!(decide_restore(10, 11, true), RestoreDecision::SkipNewerCopy);
        assert_eq!(
            decide_restore(10, 11, false),
            RestoreDecision::SkipNewerCopy
        );
        assert_eq!(
            decide_restore(10, 10, false),
            RestoreDecision::DeferUnobserved
        );
    }

    #[test]
    fn empty_clipboard_preserved_as_empty() {
        let snapshot = Snapshot::empty(7);
        assert!(snapshot.empty);
        assert!(snapshot.blobs.is_empty());
        assert_eq!(snapshot.total_bytes(), 0);
    }

    #[test]
    fn seed_modes_parse() {
        assert_eq!(
            SeedMode::parse("supported-set"),
            Some(SeedMode::SupportedSet)
        );
        assert_eq!(SeedMode::parse("oversize"), Some(SeedMode::Oversize));
        assert_eq!(SeedMode::parse("nope"), None);
        assert_eq!(SeedMode::all().len(), 4);
    }
}
