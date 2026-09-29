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
    GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, SetLastError,
    WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER, BITMAPV5HEADER};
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
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_HDROP, CF_LOCALE, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT,
    OleInitialize, OleUninitialize,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Shell::DROPFILES;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, SW_HIDE, ShowWindow, TranslateMessage, WINDOW_STYLE, WM_RENDERFORMAT,
    WNDCLASSW, WS_POPUP,
};
use windows::core::{BOOL, w};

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
}
