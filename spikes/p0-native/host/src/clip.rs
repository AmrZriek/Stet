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

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::{
    GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, SetLastError,
    WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER, BITMAPV5HEADER};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_HDROP, CF_LOCALE, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT,
    OleInitialize, OleUninitialize,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Shell::DROPFILES;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, KillTimer, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage, RegisterClassW,
    SW_HIDE, SetTimer, SetWindowLongPtrW, ShowWindow, TranslateMessage, WINDOW_STYLE,
    WM_DESTROYCLIPBOARD, WM_RENDERALLFORMATS, WM_RENDERFORMAT, WM_TIMER, WNDCLASSW, WS_POPUP,
};
use windows::core::{BOOL, PCWSTR, w};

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
    /// `CF_BITMAP`: a GDI object, not a duplicable memory representation. It
    /// appears beside a DIB the clipboard system synthesised, so it is recorded
    /// and skipped instead of being treated as an unknown format.
    SynthesisedBitmap,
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
    if id == CF_BITMAP.0 as u32 {
        return FormatClass::SynthesisedBitmap;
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
    ClipboardChanged,
    Win32(String),
    NotLive,
}

impl ClipError {
    pub fn code(&self) -> &'static str {
        match self {
            ClipError::UnsupportedFormat { .. } => "unsupported_clipboard_format",
            ClipError::SnapshotTooLarge { .. } => "snapshot_too_large",
            ClipError::MaterializationTimeout { .. } => "materialization_timeout",
            ClipError::ClipboardChanged => "clipboard_changed",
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
            ClipError::ClipboardChanged => "clipboard changed after snapshot".to_string(),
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
    /// Formats the clipboard system synthesised beside a captured
    /// representation (`CF_BITMAP` beside a DIB), recorded so the evidence says
    /// they were seen and skipped rather than lost.
    pub synthesised: Vec<(u32, String)>,
}

impl Snapshot {
    pub fn empty(seq: u32) -> Snapshot {
        Snapshot {
            seq,
            blobs: Vec::new(),
            synthesised: Vec::new(),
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
            // Seen and skipped, never lost: a synthesised representation is part
            // of what the clipboard held when the snapshot was taken.
            (
                "synthesised_skipped",
                crate::json::Json::Array(
                    self.synthesised
                        .iter()
                        .map(|(format, name)| {
                            crate::json::Json::object(vec![
                                ("name", crate::json::Json::string(name)),
                                ("id", crate::json::Json::Int(*format as i64)),
                                (
                                    "reason",
                                    crate::json::Json::string(
                                        "synthesised from a captured representation",
                                    ),
                                ),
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
        let marker_id = marker_id();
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
        // Windows materialises a `CF_BITMAP` beside a DIB placed on the
        // clipboard (measured on this build), and a GDI object is not a
        // duplicable representation. When a DIB is present the synthesis is
        // recorded and skipped: the §7 table carries the DIB itself, and
        // refusing here would make the documented DIB/DIBV5 set impossible to
        // snapshot. With no DIB there is nothing to attribute a bitmap to, so
        // it still refuses — an unduplicable format must never be a silent
        // drop.
        let has_dib = formats
            .iter()
            .any(|id| *id == CF_DIB.0 as u32 || *id == CF_DIBV5.0 as u32);
        let mut synthesised: Vec<(u32, String)> = Vec::new();
        let mut blobs = Vec::new();
        let mut sizes = Vec::new();
        for format in formats {
            let name = format_display_name(format);
            let class = classify_format(format, Some(&name), html_id, rtf_id, marker_id);
            match class {
                FormatClass::Supported | FormatClass::PrivacyMarker | FormatClass::ProbeMarker => {}
                FormatClass::SynthesisedBitmap if has_dib => {
                    synthesised.push((format, name));
                    continue;
                }
                FormatClass::SynthesisedBitmap | FormatClass::Unsupported => {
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
            synthesised,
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

/// Bytes of the small fixed image shared by the DIB and DIBV5 payloads: 2x2
/// pixels, 24-bit bottom-up, each row padded to the 4-byte boundary a 24-bit
/// `BITMAPINFO` scanline requires (2 px * 3 B = 6, padded to 8). Both
/// representations carry identical pixel bytes, so a restore compares them
/// like for like.
const PROBE_PIXELS: [u8; 16] = [
    0x00, 0x00, 0xFF, // bottom row, left pixel: red (BGR)
    0x00, 0xFF, 0x00, // bottom row, right pixel: green
    0x00, 0x00, // bottom row padding to 4 bytes
    0xFF, 0x00, 0x00, // top row, left pixel: blue
    0xFF, 0xFF, 0xFF, // top row, right pixel: white
    0x00, 0x00, // top row padding to 4 bytes
];

/// Build the `CF_TEXT` / `CF_OEMTEXT` payload: single-byte bytes with a
/// terminating NUL. `CF_TEXT` is the ANSI codepage and `CF_OEMTEXT` the OEM
/// codepage; for ASCII-only payload bytes the two codepages coincide, which
/// is fine here — the probe publishes an ASCII-only seed rather than
/// transcode it through `WideCharToMultiByte` for each codepage.
fn build_ansi_text(text: &str) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

/// Build the `HTML Format` (CF_HTML) payload: the documented `Version:0.9`
/// header, then the `StartHTML`/`EndHTML`/`StartFragment`/`EndFragment`
/// offsets, then the fragment. The offsets are computed from the bytes
/// actually written — the offset fields are fixed-width decimal padded to ten
/// ASCII digits, so the header length is a constant and the slots are found
/// by label, never by a hard-coded index.
fn build_html_format(text: &str) -> Vec<u8> {
    fn put_offset(out: &mut [u8], label: &str, value: usize) {
        let marker = format!("{label}:");
        let start = out
            .windows(marker.len())
            .position(|window| window == marker.as_bytes())
            .expect("offset field present")
            + marker.len();
        out[start..start + 10].copy_from_slice(format!("{value:010}").as_bytes());
    }
    let header = "Version:0.9\r\n\
StartHTML:0000000000\r\n\
EndHTML:0000000000\r\n\
StartFragment:0000000000\r\n\
EndFragment:0000000000\r\n";
    let prefix = "<html><body>\r\n<!--StartFragment-->";
    let suffix = "<!--EndFragment-->\r\n</body></html>\r\n";
    let start_html = header.len();
    let start_fragment = start_html + prefix.len();
    let end_fragment = start_fragment + text.len();
    let end_html = end_fragment + suffix.len();
    let mut out = format!("{header}{prefix}{text}{suffix}").into_bytes();
    put_offset(&mut out, "StartHTML", start_html);
    put_offset(&mut out, "EndHTML", end_html);
    put_offset(&mut out, "StartFragment", start_fragment);
    put_offset(&mut out, "EndFragment", end_fragment);
    debug_assert_eq!(out.len(), end_html);
    out
}

/// Build the `Rich Text Format` payload: a minimal RTF document containing
/// the probe text as ASCII bytes.
fn build_rtf(text: &str) -> Vec<u8> {
    format!("{{\\rtf1\\ansi{{\\b {text}}}}}\r\n").into_bytes()
}

/// Build the `CF_DIB` payload: a `BITMAPINFOHEADER` (40 bytes, explicit
/// initialiser so the field order is reviewable) followed by the pixel data.
fn build_dib() -> Vec<u8> {
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: 2,
        biHeight: 2, // positive: bottom-up rows
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB.0,
        biSizeImage: PROBE_PIXELS.len() as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut out = Vec::with_capacity(std::mem::size_of_val(&header) + PROBE_PIXELS.len());
    out.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            (&header as *const BITMAPINFOHEADER) as *const u8,
            std::mem::size_of::<BITMAPINFOHEADER>(),
        )
    });
    out.extend_from_slice(&PROBE_PIXELS);
    out
}

/// Build the `CF_DIBV5` payload: a `BITMAPV5HEADER` (124 bytes) followed by
/// the same pixel data as the DIB payload.
fn build_dibv5() -> Vec<u8> {
    let header = BITMAPV5HEADER {
        bV5Size: std::mem::size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: 2,
        bV5Height: 2,
        bV5Planes: 1,
        bV5BitCount: 24,
        bV5Compression: BI_RGB,
        bV5SizeImage: PROBE_PIXELS.len() as u32,
        bV5XPelsPerMeter: 0,
        bV5YPelsPerMeter: 0,
        bV5ClrUsed: 0,
        bV5ClrImportant: 0,
        bV5RedMask: 0,
        bV5GreenMask: 0,
        bV5BlueMask: 0,
        bV5AlphaMask: 0,
        bV5CSType: 0,
        bV5Endpoints: Default::default(),
        bV5GammaRed: 0,
        bV5GammaGreen: 0,
        bV5GammaBlue: 0,
        bV5Intent: 0,
        bV5ProfileData: 0,
        bV5ProfileSize: 0,
        bV5Reserved: 0,
    };
    let mut out = Vec::with_capacity(std::mem::size_of_val(&header) + PROBE_PIXELS.len());
    out.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            (&header as *const BITMAPV5HEADER) as *const u8,
            std::mem::size_of::<BITMAPV5HEADER>(),
        )
    });
    out.extend_from_slice(&PROBE_PIXELS);
    out
}

/// Build the `CF_HDROP` payload: a `DROPFILES` header (`pFiles` byte offset
/// to the path list, `pt` origin, `fNC` false, `fWide` true) followed by a
/// double-NUL-terminated UTF-16 list of one absolute path. `fWide` Unicode
/// means the path list is UTF-16, matching `CF_UNICODETEXT`'s encoding.
fn build_hdrop(path: &str) -> Vec<u8> {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL::from(false),
        fWide: BOOL::from(true),
    };
    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0); // NUL-terminate the path
    wide.push(0); // empty entry terminates the list
    let mut out = Vec::with_capacity(
        std::mem::size_of_val(&header) + wide.len() * std::mem::size_of::<u16>(),
    );
    // The DROPFILES struct is `repr(C, packed(1))`: copy it byte-wise, with no
    // padding the writer could misalign on.
    out.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            (&header as *const DROPFILES) as *const u8,
            std::mem::size_of::<DROPFILES>(),
        )
    });
    for unit in &wide {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Publish the full §11 A15 supported set: Unicode, ANSI, OEM, locale, HTML,
/// RTF, DIB, DIBV5, HDROP, the three privacy markers and the probe
/// publication marker. Every payload is deterministic, so a snapshot/restore
/// round-trip compares byte-identical hashes.
pub fn publish_supported_set() -> Result<(), ClipError> {
    const TEXT: &str = "seed alpha beta gamma - probe supported set";
    const HDROP_PATH: &str = "C:\\stet-p0-native\\seed-file.txt";
    let unicode: Vec<u16> = TEXT.encode_utf16().chain(std::iter::once(0)).collect();
    let unicode_raw: Vec<u8> = unicode.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let ansi = build_ansi_text(TEXT);
    let html = build_html_format(TEXT);
    let rtf = build_rtf(TEXT);
    let dib = build_dib();
    let dibv5 = build_dibv5();
    let hdrop = build_hdrop(HDROP_PATH);
    run_on_sta_thread(move |hwnd| unsafe {
        open_clipboard(hwnd)?;
        let result = (|| -> Result<(), ClipError> {
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            let html_id = RegisterClipboardFormatW(w!("HTML Format"));
            let rtf_id = RegisterClipboardFormatW(w!("Rich Text Format"));
            write_blob(CF_UNICODETEXT.0 as u32, &unicode_raw)?;
            write_blob(CF_TEXT.0 as u32, &ansi)?;
            write_blob(CF_OEMTEXT.0 as u32, &ansi)?;
            // `CF_LOCALE`: 4-byte LCID; en-US is the probe's fixed locale,
            // matching what live_publish_text writes.
            write_blob(CF_LOCALE.0 as u32, &0x0409u32.to_le_bytes())?;
            write_blob(html_id, &html)?;
            write_blob(rtf_id, &rtf)?;
            write_blob(CF_DIB.0 as u32, &dib)?;
            write_blob(CF_DIBV5.0 as u32, &dibv5)?;
            write_blob(CF_HDROP.0 as u32, &hdrop)?;
            write_privacy_markers()?;
            write_probe_marker()?;
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    })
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
            write_blob(CF_UNICODETEXT.0 as u32, wide_bytes(&owned))?;
            // `CF_LOCALE`: 4-byte LCID; en-US is the probe's fixed locale.
            write_blob(CF_LOCALE.0 as u32, &0x0409u32.to_le_bytes())?;
            write_privacy_markers()?;
            write_probe_marker()?;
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

/// Put the snapshotted representations back into the *open* clipboard.
///
/// The probe's own marker is re-issued rather than restored, so a marker left
/// over from an earlier publication can never authorize a later restore.
unsafe fn restore_open(snapshot: &Snapshot) -> Result<RestoreDecision, ClipError> {
    unsafe {
        EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
        if !snapshot.empty {
            for blob in &snapshot.blobs {
                if blob.name == MARKER_FORMAT_NAME {
                    continue;
                }
                write_blob(blob.format, &blob.bytes)?;
            }
        }
        Ok(RestoreDecision::Restore)
    }
}

/// §7 L16: restore only while the clipboard still holds exactly what this
/// session left there — the probe marker is present *and* the sequence number
/// is the one this session last caused. A newer copy always wins: the restore
/// is skipped and the snapshot dies with the session.
unsafe fn restore_guarded(
    hwnd: HWND,
    snapshot: &Snapshot,
    expected_seq: u32,
) -> Result<RestoreDecision, ClipError> {
    unsafe {
        let current = GetClipboardSequenceNumber();
        let marker_present = IsClipboardFormatAvailable(marker_id()).is_ok();
        match decide_restore(expected_seq, current, marker_present) {
            RestoreDecision::Restore => {}
            decision => return Ok(decision),
        }
        open_clipboard(hwnd)?;
        // A newer copy may arrive between the first check and obtaining the
        // clipboard lock. Re-check while nobody else can replace its contents.
        let locked_decision = decide_restore(
            expected_seq,
            GetClipboardSequenceNumber(),
            IsClipboardFormatAvailable(marker_id()).is_ok(),
        );
        let result = if locked_decision == RestoreDecision::Restore {
            restore_open(snapshot)
        } else {
            Ok(locked_decision)
        };
        let _ = CloseClipboard();
        result
    }
}

/// Restore `snapshot` only when the live sequence still equals
/// `published_seq` and the probe marker is present; else report
/// `restore_skipped(newer_copy)` via [`RestoreDecision`].
pub fn live_restore(snapshot: &Snapshot, published_seq: u32) -> Result<RestoreDecision, ClipError> {
    let owned = snapshot.clone();
    run_on_sta_thread(move |hwnd| unsafe { restore_guarded(hwnd, &owned, published_seq) })
}

/// The probe's publication marker id. The literal repeats
/// [`MARKER_FORMAT_NAME`] on purpose: `w!` takes a literal, and a name that
/// drifted from the id would make every restore refuse itself.
fn marker_id() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("StetP0NativeProbeMarker")) }
}

/// Write the three §7 privacy markers: presence plus an explicit DWORD 0, so
/// both the "present" and the "zero means excluded" readings hold.
fn write_privacy_markers() -> Result<(), ClipError> {
    let exclude =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    let history = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
    let cloud = unsafe { RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")) };
    write_blob(exclude, &0u32.to_le_bytes())?;
    write_blob(history, &0u32.to_le_bytes())?;
    write_blob(cloud, &0u32.to_le_bytes())?;
    Ok(())
}

/// Write the probe publication marker (§7: restore only while it is present).
/// The payload is the sequence observed immediately before the write, which is
/// the same value every publication has always carried.
fn write_probe_marker() -> Result<(), ClipError> {
    let seq_before = unsafe { GetClipboardSequenceNumber() };
    write_blob(marker_id(), &seq_before.to_le_bytes())
}

/// Wide slice as the bytes `SetClipboardData` takes for a text format.
fn wide_bytes(units: &[u16]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(units.as_ptr() as *const u8, std::mem::size_of_val(units)) }
}

// ---------------------------------------------------------------------------
// Paste transaction: strict snapshot, delayed-render publish, read receipt,
// guarded restore. One chord, no replay, no fallback path.
// ---------------------------------------------------------------------------

/// How long after the last *counted* read the transcript stays on the
/// clipboard before the guarded restore runs. Handy's measured Windows path
/// uses 200 ms, which covers the applications that read the clipboard more
/// than once per paste (a probe, then the real read).
pub const RECEIPT_QUIET_MS: u64 = 200;

/// Hard cap on how long the transcript may occupy the clipboard: long enough
/// that a loaded target always gets to read first, short enough that a lost
/// keystroke does not strand the text there.
pub const MAX_PASTE_MS: u64 = 8_000;

/// Cap for a chord that never landed. No legitimate read can follow a chord
/// that was never sent, so the snapshot goes back promptly instead of waiting
/// out [`MAX_PASTE_MS`].
pub const CHORD_FAILED_MS: u64 = 500;

/// Owner poll interval. The quiet period is only observed this coarsely.
pub const OWNER_TICK_MS: u32 = 25;

const OWNER_TIMER_ID: usize = 1;
const OWNER_CLASS: PCWSTR = w!("StetP0NativePasteOwner");

/// The observations one wait decision is made from. Pure: the owner fills it
/// in from live state, and the boundaries are exercised without a clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WaitInputs {
    /// Since the publication that opened the transaction.
    pub elapsed_since_publish_ms: u64,
    /// Since the last read that counts as evidence. `None` while no counted
    /// read has been seen — including when the only reads so far predate the
    /// chord.
    pub since_last_receipt_ms: Option<u64>,
    /// The chord never landed, so no legitimate read can follow.
    pub chord_failed: bool,
    /// Another process took the clipboard away from this session.
    pub ownership_lost: bool,
    /// The session was dropped without being finished.
    pub cancelled: bool,
}

/// What the owner does at one tick: keep the publication alive, or settle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitDecision {
    KeepWaiting,
    Finish,
}

/// Pure wait decision (§7).
pub fn decide_wait(inputs: WaitInputs) -> WaitDecision {
    // Losing the clipboard is terminal whatever else is true: the publication
    // this transaction is holding is already gone, so there is nothing left to
    // restore over and nothing left to be read.
    if inputs.ownership_lost || inputs.cancelled {
        return WaitDecision::Finish;
    }
    // A counted read that has gone quiet is the point of the wait. Some
    // applications read the clipboard twice per paste, and restoring between
    // the two would hand the second read the user's own clipboard back.
    if let Some(since) = inputs.since_last_receipt_ms
        && since >= RECEIPT_QUIET_MS
    {
        return WaitDecision::Finish;
    }
    // Otherwise the wait is bounded. A chord that never landed cannot be
    // followed by a legitimate read, so it gets the short bound.
    let budget = if inputs.chord_failed {
        CHORD_FAILED_MS
    } else {
        MAX_PASTE_MS
    };
    if inputs.elapsed_since_publish_ms >= budget {
        return WaitDecision::Finish;
    }
    WaitDecision::KeepWaiting
}

/// Live state of one paste transaction, shared between the owner thread and
/// the caller.
#[derive(Debug)]
struct PasteState {
    /// Wall clock at publication. Every bound is measured from here, so the
    /// total time the transcript can occupy the clipboard is capped however
    /// long the caller spends in between.
    published_ms: u64,
    /// Wall clock of `mark_injected`. Only reads at or after this instant are
    /// evidence that the *target* read: a clipboard manager reacting to the
    /// publication is a third party, and counting it would settle the
    /// transaction before the target ever saw the text.
    injected_ms: Option<u64>,
    /// The chord never landed.
    chord_failed: bool,
    /// Wall clocks of every render request this owner answered, counted reads
    /// and eager third parties alike — the filter is `injected_ms`, not this
    /// list.
    receipts: Vec<u64>,
    /// Another process took clipboard ownership.
    ownership_lost: bool,
    /// The session was dropped without being finished.
    cancelled: bool,
}

impl PasteState {
    fn new(published_ms: u64) -> PasteState {
        PasteState {
            published_ms,
            injected_ms: None,
            chord_failed: false,
            receipts: Vec::new(),
            ownership_lost: false,
            cancelled: false,
        }
    }

    fn record_receipt(&mut self, at: u64) {
        self.receipts.push(at);
    }

    /// The most recent read that counts as evidence the target read.
    fn last_counted_receipt(&self) -> Option<u64> {
        let injected = self.injected_ms?;
        self.receipts
            .iter()
            .copied()
            .filter(|at| *at >= injected)
            .max()
    }

    fn has_counted_receipt(&self) -> bool {
        self.last_counted_receipt().is_some()
    }

    fn inputs(&self, now: u64) -> WaitInputs {
        WaitInputs {
            elapsed_since_publish_ms: now.saturating_sub(self.published_ms),
            since_last_receipt_ms: self
                .last_counted_receipt()
                .map(|last| now.saturating_sub(last)),
            chord_failed: self.chord_failed,
            ownership_lost: self.ownership_lost,
            cancelled: self.cancelled,
        }
    }
}

/// Everything the owner thread and the caller share.
struct PasteShared {
    /// The text as it lands in the target, CRLF-normalised. Exposed to the
    /// caller so the read-back is compared against what was actually offered.
    paste_text: String,
    /// The same text as NUL-terminated UTF-16 for `CF_UNICODETEXT`.
    text: Vec<u16>,
    state: Mutex<PasteState>,
    /// The sequence number this session last caused. Rendering a delayed format
    /// is a clipboard write of *ours*, so the restore guard compares against
    /// the value left by the last such write rather than the one from
    /// publication: what it asks is "is the clipboard still exactly what we
    /// left?", not "has anything at all changed since we published?".
    expected_seq: AtomicU32,
    /// The §7 snapshot, held until the transaction settles: every failure
    /// after publication has to be able to put the user's clipboard back.
    snapshot: Mutex<Option<Snapshot>>,
}

/// Lock that recovers from poisoning. A panic elsewhere must not turn into a
/// second failure that strands the clipboard — recovering the guard is always
/// better than refusing to settle.
fn shared_lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Iterate logical text without allocating: CRLF, CR and LF each produce LF.
fn logical_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    let mut chars = text.chars().peekable();
    std::iter::from_fn(move || {
        let ch = chars.next()?;
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            Some('\n')
        } else {
            Some(ch)
        }
    })
}

/// §7: the `CF_UNICODETEXT` representation of `text` — the logical text with
/// every line break written as CRLF.
///
/// A bare LF is not what a Windows text consumer expects, and a target that
/// pastes into a document model re-derives its own line endings, so the
/// clipboard carries the CRLF form. Text that already uses CRLF — the usual
/// captured-document case — comes back byte-identical, so nothing is
/// normalised that did not need it, and a single-line paste is untouched.
///
/// This is the *clipboard* representation only. The `intended` evidence row
/// stays in terms of the logical text, a read-back is compared with
/// [`paste_text_matches`], and the document-length bound is
/// [`newline_penalty_units`].
pub fn clipboard_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in logical_chars(text) {
        if ch == '\n' {
            out.push('\r');
        }
        out.push(ch);
    }
    out
}

/// True when a read-back carries the text the clipboard was asked to paste.
/// Only the line-ending style may differ: the *target* chose that, and §7
/// measures characters, not a target's newline convention. Every other
/// difference — a dropped, duplicated or re-cased unit — still fails.
pub fn paste_text_matches(expected: &str, readback: &str) -> bool {
    expected == readback || logical_chars(expected).eq(logical_chars(readback))
}

/// How many UTF-16 units a paste of `text` can add to the document it lands
/// in: one per line break the clipboard representation had to rewrite, and
/// nothing at all for single-line or already-CRLF text.
///
/// A per-character Unicode injection cannot change the document's length,
/// which is what let the read-back treat "same length" as "the paste
/// completed". A clipboard paste brings its own line endings, so the length
/// may grow by at most this much and by no less than zero — the caller bounds
/// the read-back with it instead of demanding exact equality.
pub fn newline_penalty_units(text: &str) -> usize {
    let mut bytes = text.bytes().peekable();
    let mut count = 0;
    while let Some(byte) = bytes.next() {
        match byte {
            b'\r' if bytes.peek() == Some(&b'\n') => {
                bytes.next();
            }
            b'\r' | b'\n' => count += 1,
            _ => {}
        }
    }
    count
}

/// What the transaction observed. `receipt` is *not* proof that the target
/// edited: it says a consumer read the clipboard after the chord, which is
/// why the UIA read-back is still required for a `verified` verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasteResult {
    /// A consumer read `CF_UNICODETEXT` at or after [`PasteSession::mark_injected`].
    pub receipt: bool,
    /// What the guarded restore did (§7).
    pub restore: RestoreDecision,
}

/// One clipboard paste, from the strict snapshot to the guarded restore.
///
/// The session owns a dedicated thread holding the hidden window that owns the
/// publication, and that thread is the only one that can answer a
/// `WM_RENDERFORMAT` — so the owner stays alive for the whole transaction and
/// pumps messages while the caller is free to do anything else, UIA
/// verification included:
///
/// ```text
/// let session = PasteSession::begin(&transformed)?;   // snapshot + publish
/// session.mark_injected();                            // only now do reads count
/// inject::live_send_paste_chord();                    // exactly one chord
/// ... verify the document over UIA, on the calling thread ...
/// let result = session.finish()?;                     // bounded wait, guarded restore
/// ```
///
/// The publication is a *delayed-render promise*: nothing is on the clipboard
/// yet, so a consumer that never pastes can never observe the text, and one
/// that does sends this owner a render request, which is the read receipt.
/// `receipt` is evidence of a read, never of a successful edit.
pub struct PasteSession {
    shared: Arc<PasteShared>,
    settled: mpsc::Receiver<Result<PasteResult, ClipError>>,
    owner: Option<std::thread::JoinHandle<()>>,
}

impl PasteSession {
    /// Snapshot the clipboard strictly, then publish `text` as a delayed-render
    /// promise with the §7 privacy and publication markers.
    ///
    /// Every present representation is duplicated before anything is mutated,
    /// so a refusal (`unsupported_clipboard_format`, `snapshot_too_large`) is
    /// a refusal to paste with the clipboard exactly as it was. Returns once
    /// the publication is on the clipboard and the owner is pumping.
    pub fn begin(text: &str) -> Result<Self, ClipError> {
        let paste_text = clipboard_text(text);
        let mut units: Vec<u16> = paste_text.encode_utf16().collect();
        units.push(0); // CF_UNICODETEXT is NUL-terminated.
        let shared = Arc::new(PasteShared {
            paste_text,
            text: units,
            state: Mutex::new(PasteState::new(now_ms())),
            expected_seq: AtomicU32::new(0),
            snapshot: Mutex::new(None),
        });
        let (published_tx, published_rx) = mpsc::channel::<Result<(), ClipError>>();
        let (settled_tx, settled_rx) = mpsc::channel::<Result<PasteResult, ClipError>>();
        let owner_shared = Arc::clone(&shared);
        let owner = std::thread::Builder::new()
            .name("stet-paste-owner".into())
            .spawn(move || paste_owner(owner_shared, published_tx, settled_tx))
            .map_err(|err| ClipError::Win32(format!("paste owner thread: {err}")))?;
        let session = PasteSession {
            shared,
            settled: settled_rx,
            owner: Some(owner),
        };
        match published_rx.recv() {
            Ok(Ok(())) => Ok(session),
            // The clipboard was never mutated on either error path, so this is
            // a plain refusal.
            Ok(Err(err)) => Err(err),
            Err(_) => Err(ClipError::Win32(
                "paste owner thread exited before publishing".to_string(),
            )),
        }
    }

    /// Metadata only: never put the snapshotted clipboard's bytes in evidence.
    pub fn snapshot_evidence(&self) -> Option<crate::json::Json> {
        let snapshot = shared_lock(&self.shared.snapshot);
        let snapshot = snapshot.as_ref()?;
        let formats: Vec<_> = snapshot
            .blobs
            .iter()
            .map(|blob| {
                (
                    blob.name.clone(),
                    blob.format,
                    blob.bytes.len(),
                    blob.sha256_hex(),
                    String::new(),
                )
            })
            .collect();
        Some(crate::report::clipboard_line(
            now_ms(),
            "snapshot",
            snapshot.seq,
            &formats,
            "captured",
        ))
    }

    pub fn published_sequence(&self) -> u32 {
        self.shared.expected_seq.load(Ordering::SeqCst)
    }

    /// The text this session actually placed on the clipboard — the CRLF
    /// representation, not the logical text it came from. Compare a read-back
    /// against this with [`paste_text_matches`].
    pub fn expected_paste_text(&self) -> &str {
        &self.shared.paste_text
    }

    /// Start counting reads. Call this immediately before sending the chord:
    /// a target that reads while the chord is still being held is the normal
    /// case, and a read observed before this point is an eager third party
    /// (clipboard manager, antivirus) reacting to the publication itself.
    pub fn mark_injected(&self) {
        shared_lock(&self.shared.state).injected_ms = Some(now_ms());
    }

    /// The chord did not land (`SendInput` inserted fewer events than the four
    /// the paste chord is made of). No legitimate read can follow it, so the
    /// wait drops to [`CHORD_FAILED_MS`] and the user's clipboard comes back
    /// promptly instead of after the full [`MAX_PASTE_MS`].
    pub fn mark_chord_failed(&self) {
        shared_lock(&self.shared.state).chord_failed = true;
    }

    /// Wait for the transaction to settle, then put the clipboard back.
    ///
    /// The wait ends on the first of: a counted read that has been quiet for
    /// [`RECEIPT_QUIET_MS`], the [`MAX_PASTE_MS`] cap from publication, a lost
    /// clipboard, or the short bound after [`Self::mark_chord_failed`]. The
    /// restore then happens only while this session's marker is still on the
    /// clipboard and the sequence number is the one this session last caused;
    /// a newer copy is never overwritten, and is reported as
    /// [`RestoreDecision::SkipNewerCopy`].
    ///
    /// With no receipt at all — the target never read, the chord went
    /// somewhere else — `receipt` is `false` and the restore still runs under
    /// the same guard: the clipboard provably still holds this session's
    /// publication, so restoring it is what returns the user's copy, and the
    /// honest verdict is the missing receipt, not a guessed one. Dropping the
    /// session instead of finishing settles the same way.
    pub fn finish(mut self) -> Result<PasteResult, ClipError> {
        let outcome = self
            .settled
            .recv()
            .map_err(|_| ClipError::Win32("paste owner thread exited before settling".to_string()));
        self.join_owner();
        outcome?
    }

    fn join_owner(&mut self) {
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}

impl Drop for PasteSession {
    fn drop(&mut self) {
        // A session that is dropped instead of finished is a cancel: the owner
        // settles on its next tick and puts the snapshot back. The clipboard
        // is never left holding a promise whose owner has gone.
        shared_lock(&self.shared.state).cancelled = true;
        self.join_owner();
    }
}

/// Body of the owner thread. Every exit answers `settled` exactly once, so a
/// caller blocked in [`PasteSession::finish`] is never left waiting on a
/// thread that has gone.
fn paste_owner(
    shared: Arc<PasteShared>,
    published: mpsc::Sender<Result<(), ClipError>>,
    settled: mpsc::Sender<Result<PasteResult, ClipError>>,
) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        owner_session(&shared, &published)
    }));
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(_) => {
            // A panic must not leave the transcript on the clipboard behind a
            // dead owner: settle from a fresh thread, where the marker and the
            // sequence still prove the publication is the live one.
            let _ = published.send(Err(ClipError::Win32(
                "paste owner thread panicked".to_string(),
            )));
            let recovery = Arc::clone(&shared);
            run_on_sta_thread(move |hwnd| unsafe { settle(hwnd, &recovery) })
        }
    };
    let _ = settled.send(outcome);
}

/// Set up the OLE STA the clipboard owner lives on, run the transaction, and
/// tear the apartment down again.
unsafe fn owner_session(
    shared: &Arc<PasteShared>,
    published: &mpsc::Sender<Result<(), ClipError>>,
) -> Result<PasteResult, ClipError> {
    unsafe {
        let coinited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let oleinited = OleInitialize(None).is_ok();
        let hwnd = paste_owner_window(shared);
        if hwnd.is_invalid() {
            let err = win32_error("CreateWindowEx(paste owner)");
            let _ = published.send(Err(err.clone()));
            if oleinited {
                OleUninitialize();
            }
            if coinited {
                CoUninitialize();
            }
            return Err(err);
        }
        let outcome = transaction_body(shared, hwnd, published);
        // A consumer that asked for the text is blocked on this thread, and
        // once the window is gone that ask can only resolve to "no data".
        drain_messages();
        destroy_owner_window(hwnd);
        if oleinited {
            OleUninitialize();
        }
        if coinited {
            CoUninitialize();
        }
        outcome
    }
}

/// Snapshot, publish, wait, settle. Sends exactly one answer on `published`
/// on every path, so [`PasteSession::begin`] always learns why it did not get
/// a session.
unsafe fn transaction_body(
    shared: &Arc<PasteShared>,
    hwnd: HWND,
    published: &mpsc::Sender<Result<(), ClipError>>,
) -> Result<PasteResult, ClipError> {
    unsafe {
        // §7: the strict snapshot, with the clipboard open and before any
        // mutation. A delayed representation from another process is never
        // materialised here — that is what `unsupported_clipboard_format`
        // means on this path.
        let snapshot = match open_clipboard(hwnd).and_then(|()| {
            let taken = live_snapshot_open(hwnd);
            let _ = CloseClipboard();
            taken
        }) {
            Ok(snapshot) => snapshot,
            Err(err) => {
                let _ = published.send(Err(err.clone()));
                return Err(err);
            }
        };
        *shared_lock(&shared.snapshot) = Some(snapshot);
        let snapshot = shared_lock(&shared.snapshot);
        let published_result = snapshot
            .as_ref()
            .ok_or_else(|| ClipError::Win32("clipboard snapshot missing".to_string()))
            .and_then(|saved| publish_paste_text(hwnd, saved));
        drop(snapshot);
        if let Err(err) = published_result {
            let _ = published.send(Err(err.clone()));
            return Err(err);
        }
        // Read *after* the clipboard is closed: closing and releasing the owner
        // each advance the sequence, so a value read inside publication is
        // already stale and would refuse every later restore as `newer_copy`.
        shared
            .expected_seq
            .store(GetClipboardSequenceNumber(), Ordering::SeqCst);
        shared_lock(&shared.state).published_ms = now_ms();
        let _ = published.send(Ok(()));

        // The owner is the only thread that can answer a render request, so
        // this loop both dispatches messages and watches the clock.
        let timer = SetTimer(Some(hwnd), OWNER_TIMER_ID, OWNER_TICK_MS, None);
        if timer == 0 {
            // No timer means nothing would wake the wait, so poll it directly:
            // a bound is a bound, not a hope.
            while !session_finished(shared) {
                drain_messages();
                std::thread::sleep(Duration::from_millis(u64::from(OWNER_TICK_MS)));
            }
        } else {
            let mut msg = MSG::default();
            // The owner tick posts WM_QUIT once the transaction is done.
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = KillTimer(Some(hwnd), OWNER_TIMER_ID);
        }
        settle(hwnd, shared)
    }
}

/// Publish the session's text as a delayed-render promise plus the §7 privacy
/// and publication markers.
///
/// Nothing else is published: the user's clipboard lives in the snapshot, and
/// publishing fewer representations is what makes the receipt trustworthy —
/// a consumer that pastes asks for `CF_UNICODETEXT`, and Windows answers by
/// sending this owner a `WM_RENDERFORMAT`.
unsafe fn publish_paste_text(hwnd: HWND, snapshot: &Snapshot) -> Result<(), ClipError> {
    unsafe {
        open_clipboard(hwnd)?;
        let mut emptied = false;
        let result = (|| -> Result<(), ClipError> {
            // A newer user copy between snapshot and publication must win.
            if GetClipboardSequenceNumber() != snapshot.seq {
                return Err(ClipError::ClipboardChanged);
            }
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            emptied = true;
            register_delayed_format(CF_UNICODETEXT.0 as u32)?;
            write_privacy_markers()?;
            write_probe_marker()?;
            Ok(())
        })();
        let result = if result.is_err() && emptied {
            // Still holding the clipboard lock: nobody else can have copied
            // over our partial publication. Restore before releasing it.
            restore_open(snapshot).map(|_| ()).and(result)
        } else {
            result
        };
        let _ = CloseClipboard();
        result
    }
}

/// The terminal step: the receipt verdict, then the guarded restore. Runs on
/// the owner thread while its window is still alive, or — after a panic, when
/// that thread is gone — on a fresh STA thread, which the same marker and
/// sequence guard covers.
unsafe fn settle(hwnd: HWND, shared: &PasteShared) -> Result<PasteResult, ClipError> {
    unsafe {
        let receipt = shared_lock(&shared.state).has_counted_receipt();
        let snapshot = shared_lock(&shared.snapshot);
        let Some(snapshot) = snapshot.as_ref() else {
            // Publication never happened, so there is nothing of the user's on
            // the clipboard to put back.
            return Ok(PasteResult {
                receipt,
                restore: RestoreDecision::DeferUnobserved,
            });
        };
        let expected = shared.expected_seq.load(Ordering::SeqCst);
        Ok(PasteResult {
            receipt,
            restore: restore_guarded(hwnd, snapshot, expected)?,
        })
    }
}

/// Whether the wait is over at this instant.
fn session_finished(shared: &PasteShared) -> bool {
    decide_wait(shared_lock(&shared.state).inputs(now_ms())) == WaitDecision::Finish
}

/// Dispatch everything queued, once.
fn drain_messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The owner window's procedure. The window *is* the clipboard owner, so this
/// is where the system reports both a read and the loss of the clipboard.
unsafe extern "system" fn paste_owner_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let shared = paste_owner_shared(hwnd);
        match message {
            WM_RENDERFORMAT => {
                if let Some(shared) = shared {
                    render_request(&shared, wparam.0 as u32);
                }
                LRESULT(0)
            }
            WM_RENDERALLFORMATS => {
                // Sent when the owner window is destroyed while an unrendered
                // promise is still on the clipboard. It is not a consumer read,
                // so it is not a receipt, but the data is rendered anyway so
                // the promise cannot resolve to "no data" for whoever asks
                // next.
                if let Some(shared) = shared
                    && OpenClipboard(Some(hwnd)).is_ok()
                {
                    if GetClipboardOwner()
                        .map(|owner| owner == hwnd)
                        .unwrap_or(false)
                    {
                        let _ = write_blob(CF_UNICODETEXT.0 as u32, wide_bytes(&shared.text));
                        shared
                            .expected_seq
                            .store(GetClipboardSequenceNumber(), Ordering::SeqCst);
                    }
                    let _ = CloseClipboard();
                }
                LRESULT(0)
            }
            WM_DESTROYCLIPBOARD => {
                // Somebody else took the clipboard. The publication is already
                // gone, so there is nothing left to wait for or to restore
                // over.
                if let Some(shared) = shared {
                    shared_lock(&shared.state).ownership_lost = true;
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if let Some(shared) = shared
                    && session_finished(&shared)
                {
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

/// Answer one render request. Windows sends it only when a consumer actually
/// asks for the data, which is the one signal a paste can honestly be timed
/// on — the request itself is the receipt, and the bytes follow.
unsafe fn render_request(shared: &Arc<PasteShared>, format: u32) {
    unsafe {
        shared_lock(&shared.state).record_receipt(now_ms());
        if format != CF_UNICODETEXT.0 as u32 {
            // Only the Unicode text was promised. Answering some other format
            // would be a substitute the consumer never asked to be trusted
            // with.
            return;
        }
        // The clipboard is open — the system opened it on our behalf for this
        // request, which is exactly the delayed-rendering contract.
        if write_blob(CF_UNICODETEXT.0 as u32, wide_bytes(&shared.text)).is_err() {
            // A failed render leaves the format empty. The read still happened,
            // and the transaction still settles on the quiet period or the cap;
            // the caller sees a receipt with no text behind it, which is what
            // it was.
            return;
        }
        // Rendering is a clipboard write of ours, so the guard has to expect
        // the sequence this write produced.
        shared
            .expected_seq
            .store(GetClipboardSequenceNumber(), Ordering::SeqCst);
    }
}

/// The shared state this window owns, if it is still live.
unsafe fn paste_owner_shared(hwnd: HWND) -> Option<Arc<PasteShared>> {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PasteShared;
        if ptr.is_null() {
            return None;
        }
        // The window holds one strong reference for its whole life, so a
        // dispatch always has something to read; taking a reference of its own
        // keeps this honest while the thread is tearing the state down.
        Arc::increment_strong_count(ptr);
        Some(Arc::from_raw(ptr))
    }
}

/// Register the owner window class once per process. Registering twice is not
/// an error worth reporting: the same class serves every transaction.
fn register_paste_owner_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(paste_owner_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: OWNER_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
    });
}

/// The hidden window that owns the publication. A real top-level window, not
/// a message-only one: only a top-level window can own the clipboard, and the
/// owner is who has to be there when a consumer reads.
unsafe fn paste_owner_window(shared: &Arc<PasteShared>) -> HWND {
    unsafe {
        register_paste_owner_class();
        let hwnd = CreateWindowExW(
            Default::default(),
            OWNER_CLASS,
            w!("StetP0NativePasteOwner"),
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
            // One strong reference for the window's whole life, released in
            // `destroy_owner_window`.
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                Arc::into_raw(Arc::clone(shared)) as isize,
            );
        }
        hwnd
    }
}

/// Destroy the owner window and release the reference it held. The state
/// pointer is cleared first, so nothing dispatched while the window dies can
/// reach freed data.
unsafe fn destroy_owner_window(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PasteShared;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        if !ptr.is_null() {
            drop(Arc::from_raw(ptr));
        }
    }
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
        SeedMode::SupportedSet => {
            // Publish the full A15 format set; the sequence is read after the
            // STA call returns, same as live_publish_text, because closing the
            // clipboard and releasing the owner each advance it.
            publish_supported_set()?;
            Ok(sequence_now())
        }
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
        // A bitmap the clipboard synthesised beside a DIB is recognised, not
        // mistaken for an unknown format; the snapshot skips it only when a DIB
        // is actually there to attribute it to.
        assert_eq!(
            classify_format(2, Some("Bitmap"), HTML_ID, RTF_ID, MARKER_ID),
            FormatClass::SynthesisedBitmap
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

    /// The A15 probe text every builder embeds, ASCII so the single-byte
    /// formats carry it verbatim.
    const SUPPORTED_SET_TEXT: &str = "seed alpha beta gamma - probe supported set";
    const SUPPORTED_SET_PATH: &str = "C:\\stet-p0-native\\seed-file.txt";

    /// Read a ten-digit CF_HTML offset field by its label.
    fn html_offset(html: &[u8], label: &str) -> usize {
        let marker = format!("{label}:");
        let start = html
            .windows(marker.len())
            .position(|window| window == marker.as_bytes())
            .expect("offset field present")
            + marker.len();
        std::str::from_utf8(&html[start..start + 10])
            .expect("offset field is ASCII")
            .parse()
            .expect("offset field is a number")
    }

    #[test]
    fn html_offsets_match_the_bytes_written() {
        let html = build_html_format(SUPPORTED_SET_TEXT);
        let start_html = html_offset(&html, "StartHTML");
        let end_html = html_offset(&html, "EndHTML");
        let start_fragment = html_offset(&html, "StartFragment");
        let end_fragment = html_offset(&html, "EndFragment");
        assert!(html.starts_with(b"Version:0.9\r\n"));
        assert_eq!(&html[start_html..start_html + 6], b"<html>");
        // The prefix the builder writes carries the StartFragment marker, so
        // StartFragment is the start of the fragment *contents*.
        assert_eq!(
            start_fragment,
            start_html + "<html><body>\r\n<!--StartFragment-->".len()
        );
        // The conventional CF_HTML layout: `StartFragment` is the first byte of
        // the fragment *content* (just past the `<!--StartFragment-->` marker),
        // `EndFragment` is the byte where `<!--EndFragment-->` starts, and
        // `EndHTML` is the length of the whole payload.
        assert_eq!(
            &html[start_fragment..start_fragment + SUPPORTED_SET_TEXT.len()],
            SUPPORTED_SET_TEXT.as_bytes()
        );
        assert_eq!(end_fragment, start_fragment + SUPPORTED_SET_TEXT.len());
        assert_eq!(
            &html[end_fragment..end_fragment + "<!--EndFragment-->".len()],
            b"<!--EndFragment-->"
        );
        assert_eq!(
            &html[end_html - "</body></html>\r\n".len()..end_html],
            b"</body></html>\r\n"
        );
        assert_eq!(end_html, html.len());
    }

    #[test]
    fn hdrop_offset_points_exactly_at_the_path() {
        let hdrop = build_hdrop(SUPPORTED_SET_PATH);
        let p_files = u32::from_le_bytes(hdrop[0..4].try_into().expect("pFiles field")) as usize;
        assert_eq!(p_files, std::mem::size_of::<DROPFILES>());
        assert_eq!(&hdrop[4..12], &[0u8; 8], "pt origin is zero");
        assert_eq!(
            u32::from_le_bytes(hdrop[16..20].try_into().expect("fWide field")),
            1,
            "fWide selects the UTF-16 path list"
        );
        // The file list is double NUL terminated: the path's own terminator, then
        // the list terminator the contract requires.
        assert_eq!(&hdrop[hdrop.len() - 4..], &[0u8; 4]);
        let units: Vec<u16> = hdrop[p_files..]
            .chunks(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        assert_eq!(units.len(), SUPPORTED_SET_PATH.encode_utf16().count() + 2);
        assert_eq!(
            String::from_utf16(&units[..units.len() - 2]).expect("path is UTF-16"),
            SUPPORTED_SET_PATH
        );
        assert_eq!(&units[units.len() - 2..], &[0, 0], "double NUL terminator");
    }

    #[test]
    fn bitmap_headers_match_their_documented_sizes() {
        let dib = build_dib();
        assert_eq!(dib.len(), 40 + PROBE_PIXELS.len());
        assert_eq!(
            u32::from_le_bytes(dib[0..4].try_into().expect("biSize")),
            40
        );
        assert_eq!(&dib[40..], &PROBE_PIXELS);

        let dibv5 = build_dibv5();
        assert_eq!(dibv5.len(), 124 + PROBE_PIXELS.len());
        assert_eq!(
            u32::from_le_bytes(dibv5[0..4].try_into().expect("bV5Size")),
            124
        );
        assert_eq!(&dibv5[124..], &PROBE_PIXELS);
    }

    #[test]
    fn single_byte_payload_is_the_ascii_text_plus_one_nul() {
        let ansi = build_ansi_text(SUPPORTED_SET_TEXT);
        assert_eq!(
            &ansi[..ansi.len() - 1],
            SUPPORTED_SET_TEXT.as_bytes(),
            "ASCII bytes are identical under the ANSI and OEM codepages"
        );
        assert_eq!(ansi[ansi.len() - 1], 0);
    }

    #[test]
    fn rtf_document_wraps_the_probe_text() {
        let mut expected = b"{\\rtf1\\ansi{\\b ".to_vec();
        expected.extend_from_slice(SUPPORTED_SET_TEXT.as_bytes());
        expected.extend_from_slice(b"}}\r\n");
        assert_eq!(build_rtf(SUPPORTED_SET_TEXT), expected);
    }

    #[test]
    fn payload_builders_are_deterministic() {
        assert_eq!(
            build_ansi_text(SUPPORTED_SET_TEXT),
            build_ansi_text(SUPPORTED_SET_TEXT)
        );
        assert_eq!(
            build_html_format(SUPPORTED_SET_TEXT),
            build_html_format(SUPPORTED_SET_TEXT)
        );
        assert_eq!(build_rtf(SUPPORTED_SET_TEXT), build_rtf(SUPPORTED_SET_TEXT));
        assert_eq!(build_dib(), build_dib());
        assert_eq!(build_dibv5(), build_dibv5());
        assert_eq!(
            build_hdrop(SUPPORTED_SET_PATH),
            build_hdrop(SUPPORTED_SET_PATH)
        );
        // The A15 comparison is per-format sha256: pin that the two bitmap
        // payloads differ only in their header, never in the pixels.
        assert_eq!(fingerprint(&build_dib()[40..]), fingerprint(&PROBE_PIXELS));
        assert_eq!(
            fingerprint(&build_dibv5()[124..]),
            fingerprint(&PROBE_PIXELS)
        );
    }

    #[test]
    fn the_wait_ends_on_a_quiet_read_not_earlier() {
        let fresh = WaitInputs::default();
        assert_eq!(decide_wait(fresh), WaitDecision::KeepWaiting);
        // A read that has been quiet for one tick less than the period keeps
        // the publication: some targets read twice per paste.
        assert_eq!(
            decide_wait(WaitInputs {
                since_last_receipt_ms: Some(RECEIPT_QUIET_MS - 1),
                ..fresh
            }),
            WaitDecision::KeepWaiting
        );
        assert_eq!(
            decide_wait(WaitInputs {
                since_last_receipt_ms: Some(RECEIPT_QUIET_MS),
                ..fresh
            }),
            WaitDecision::Finish
        );
    }

    #[test]
    fn the_wait_is_capped_and_a_dead_chord_caps_it_early() {
        let fresh = WaitInputs::default();
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: MAX_PASTE_MS - 1,
                ..fresh
            }),
            WaitDecision::KeepWaiting
        );
        // The cap is what stops a lost keystroke from stranding the text.
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: MAX_PASTE_MS,
                ..fresh
            }),
            WaitDecision::Finish
        );
        // A chord that never landed cannot be followed by a legitimate read.
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: CHORD_FAILED_MS,
                chord_failed: true,
                ..fresh
            }),
            WaitDecision::Finish
        );
        // The same elapsed time with a live chord is still a slow target, not
        // a lost one.
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: CHORD_FAILED_MS,
                ..fresh
            }),
            WaitDecision::KeepWaiting
        );
    }

    #[test]
    fn a_lost_clipboard_or_a_dropped_session_ends_the_wait_at_once() {
        let fresh = WaitInputs::default();
        assert_eq!(
            decide_wait(WaitInputs {
                ownership_lost: true,
                ..fresh
            }),
            WaitDecision::Finish
        );
        assert_eq!(
            decide_wait(WaitInputs {
                cancelled: true,
                ..fresh
            }),
            WaitDecision::Finish
        );
    }

    #[test]
    fn a_read_before_the_chord_is_a_third_party_and_never_a_receipt() {
        let mut state = PasteState::new(1_000);
        // A clipboard manager reacting to the publication itself.
        state.record_receipt(1_100);
        assert!(!state.has_counted_receipt());
        assert_eq!(state.inputs(1_200).since_last_receipt_ms, None);
        // And it must not settle the transaction early either: the target has
        // not had its turn yet.
        assert_eq!(decide_wait(state.inputs(1_200)), WaitDecision::KeepWaiting);

        state.injected_ms = Some(1_500);
        state.record_receipt(1_600);
        assert!(state.has_counted_receipt());
        assert_eq!(state.inputs(1_600).since_last_receipt_ms, Some(0));
        // The quiet period is measured from the last counted read, so an
        // eager third party cannot keep the transaction alive past the cap.
        assert_eq!(
            decide_wait(state.inputs(1_600 + RECEIPT_QUIET_MS)),
            WaitDecision::Finish
        );
    }

    #[test]
    fn clipboard_text_writes_crlf_and_changes_nothing_else() {
        assert_eq!(clipboard_text(""), "");
        assert_eq!(clipboard_text("single line"), "single line");
        assert_eq!(clipboard_text("a\nb"), "a\r\nb");
        assert_eq!(clipboard_text("a\rb"), "a\r\nb");
        assert_eq!(clipboard_text("a\n\nb"), "a\r\n\r\nb");
        // A CRLF pair is one line break, not two.
        assert_eq!(clipboard_text("a\r\nb"), "a\r\nb");
        // Text that is already Windows-native comes back byte-identical, so
        // the usual captured-document case never diverges from the logical
        // text and normalising it again is a no-op.
        assert_eq!(clipboard_text(&clipboard_text("a\r\nb")), "a\r\nb");
    }

    #[test]
    fn readback_comparison_tolerates_only_the_newline_style() {
        assert!(paste_text_matches("HELLO", "HELLO"));
        assert!(paste_text_matches("a\r\nb", "a\nb"));
        assert!(paste_text_matches("a\nb", "a\r\nb"));
        // Every other difference is still a mismatch: the read-back has to
        // carry the characters, not merely something that looks like them.
        assert!(!paste_text_matches("HELLO", "HELL"));
        assert!(!paste_text_matches("a\r\nb", "a\r\nb\r\n"));
        assert!(!paste_text_matches("a\r\nb", "A\r\nB"));
    }

    #[test]
    fn the_paste_can_only_grow_the_document_by_the_normalised_breaks() {
        assert_eq!(newline_penalty_units("single line"), 0);
        assert_eq!(newline_penalty_units("already\r\nwindows"), 0);
        assert_eq!(newline_penalty_units("one\nbreak"), 1);
        assert_eq!(newline_penalty_units("three\nline\nbreaks"), 2);
        // The bound is an upper bound on the growth a paste can cause, which
        // is what the read-back's document-length check has to allow.
        assert_eq!(
            clipboard_text("three\nline\nbreaks").encode_utf16().count()
                - "three\nline\nbreaks".encode_utf16().count(),
            newline_penalty_units("three\nline\nbreaks")
        );
    }
}
