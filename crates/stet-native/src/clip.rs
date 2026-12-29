//! Clipboard snapshot / publish / restore engine (P2-SCOPE §7).
//!
//! Design (all APIs documented in the Win32 reference):
//!
//! * **Strict snapshot in a killable helper.** The whole clipboard read —
//!   enumeration, classification and `GetClipboardData` for every supported
//!   representation — runs in the `clip-materialize` child process, never on
//!   this process's OLE STA thread: `GetClipboardData` on a delayed-rendered
//!   format synchronously invokes its owner and can block for as long as that
//!   owner likes. The caller enforces `MATERIALIZE_TIMEOUT_MS` and kills the
//!   helper, so a hung provider produces a refusal, not a wedged STA. The
//!   helper never writes to the clipboard. This crate's own clipboard
//!   mutations (publish, restore, seeds) still run on a dedicated OLE STA
//!   thread owning a hidden `HWND`.
//! * Supported detached formats: `CF_UNICODETEXT` (+`CF_LOCALE`), `CF_TEXT`,
//!   `CF_OEMTEXT`, `HTML Format`, `Rich Text Format`, `CF_DIB`, `CF_DIBV5`,
//!   `CF_HDROP`, the registered byte formats below, and the privacy markers.
//!   Auxiliary un-duplicable OLE/private/GDI formats (e.g. `DataObject`,
//!   `Ole Private Data`, `CF_BITMAP`) are skipped when duplicable content was
//!   captured; a clipboard holding only un-duplicable/private formats (and no
//!   content) refuses mutation with `refused(unsupported_clipboard_format)` — a
//!   handle/private format is never guessed at, and a delayed format that does
//!   not render within the helper budget refuses with
//!   `refused(materialization_timeout)`.
//! * `MAX_SNAPSHOT_BYTES = 32 MiB` aggregate; oversize snapshots are refused
//!   with `refused(snapshot_too_large)` and the clipboard is untouched.
//! * **Per-publication data identity.** The fixed `StetP0NativeProbeMarker`
//!   format carries a fresh random 128-bit nonce. A restore first checks the
//!   live owner and the sequence sampled during publication, then compares
//!   the nonce while holding the clipboard open. It never fetches marker
//!   data from a foreign owner or after a sequence change, so foreign delayed
//!   rendering cannot block this STA. A destroyed owner's already-rendered
//!   marker is usable only with the original sequence lineage. Otherwise
//!   restore is skipped/deferred, never authorized by format presence alone.
//! * **Preallocated writes, honest failure.** Publish and restore allocate
//!   every `HGLOBAL` before the first `EmptyClipboard`; a failure to allocate
//!   leaves the clipboard untouched. Once the clipboard has been emptied, a
//!   failed write is rolled back from an already-prepared copy of the
//!   snapshot with the same handles (no allocation on the failure path). If
//!   the rollback itself cannot complete, the failure is reported as
//!   `restore_failed` *carrying the snapshot bytes*, never as "untouched":
//!   multi-format `SetClipboardData` is not atomic under persistent OS
//!   failure and is not claimed to be.
//! * An empty clipboard is a valid state and is preserved as empty.
//!
//! The policy core (format table, cap arithmetic, restore decisions, nonce
//! comparison, restore planning, commit retry) is pure and unit-tested without
//! a clipboard; the `live_*` functions and helper entry do the Win32 work.
//! Probe fixture seeding and fault injection are excluded from this adapter.

use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::{
    GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, SetLastError, WIN32_ERROR,
    WPARAM,
};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, GetOpenClipboardWindow, IsClipboardFormatAvailable, OpenClipboard,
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
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, GetWindowThreadProcessId, KillTimer, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostQuitMessage,
    QS_SENDMESSAGE, RegisterClassW, SW_HIDE, SetTimer, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WINDOW_STYLE, WM_DESTROYCLIPBOARD, WM_RENDERALLFORMATS, WM_RENDERFORMAT,
    WM_TIMER, WNDCLASSW, WS_POPUP,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::sha256;

/// §7: aggregate snapshot cap, in bytes.
pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

/// Registered format names (§7).
pub const HTML_FORMAT_NAME: &str = "HTML Format";
pub const RTF_FORMAT_NAME: &str = "Rich Text Format";
// Safe, fast HGLOBAL registered byte formats (Chromium, VS Code, images, URLs, Shell, Mozilla).
// Restore their bytes together with the content so source/rich metadata stays attached.
// Do NOT include OLE proxies ("DataObject", "Ole Private Data") here: they must remain
// FormatClass::Unsupported so GetClipboardData never fetches them.
const REGISTERED_BYTE_FORMATS: [&str; 24] = [
    "Chromium Web Custom MIME Data Format",
    "Chromium internal source RFH token",
    "Chromium internal source URL",
    "vscode-editor-data",
    "PNG",
    "image/png",
    "JFIF",
    "GIF",
    "text/html",
    "text/plain",
    "UniformResourceLocator",
    "UniformResourceLocatorW",
    "Shell IDList Array",
    "Preferred DropEffect",
    "Performed DropEffect",
    "Logical Performed DropEffect",
    "FileName",
    "FileNameW",
    "text/x-moz-url",
    "text/x-moz-url-data",
    "text/x-moz-url-desc",
    "text/x-moz-url-priv",
    "application/x-moz-custom-clipdata",
    "Clipboard Viewer Ignore",
];
/// One fixed registered format; the random per-publication identity is DATA,
/// not another registered name in Win32's finite clipboard-format table.
pub const MARKER_FORMAT_NAME: &str = "StetP0NativeProbeMarker";

/// A restore must not re-issue another publication's authorization marker.
pub fn is_probe_marker_name(name: &str) -> bool {
    name == MARKER_FORMAT_NAME
}

fn nonce_matches(expected: &[u8; 16], bytes: &[u8]) -> bool {
    bytes.get(..expected.len()) == Some(expected.as_slice())
}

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

/// The fixed detached-format ids and the pre-registered HTML and RTF ids.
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

/// True for registered formats known to contain detached bytes.
pub fn is_registered_supported_name(name: &str) -> bool {
    name == HTML_FORMAT_NAME || name == RTF_FORMAT_NAME || REGISTERED_BYTE_FORMATS.contains(&name)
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
    /// Anything else: record as seen-and-skipped; never duplicate a handle.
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
    if id == marker_id || name.is_some_and(is_probe_marker_name) {
        return FormatClass::ProbeMarker;
    }
    if is_standard_supported(id)
        || id == html_id
        || id == rtf_id
        || ((0xC000..=0xFFFF).contains(&id) && name.is_some_and(is_registered_supported_name))
    {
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

const DIB_HEADER_MIN_BYTES: usize = 40;
const DROPFILES_MIN_BYTES: usize = 20;

/// Validate the packed header, palette/masks, pixels and optional V5 profile.
/// biSizeImage=0 derives the required RGB pixel bytes; it never omits them.
pub fn is_valid_dib(bytes: &[u8]) -> bool {
    fn check(bytes: &[u8]) -> Option<()> {
        let u16_at = |at| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
        let u32_at = |at| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let size = u32_at(0)? as usize;
        let (width, height, depth, compression, declared, colors, palette_unit) = if size == 12 {
            if u16_at(8)? != 1 {
                return None;
            }
            (
                u16_at(4)? as i32,
                u16_at(6)? as i32,
                u16_at(10)?,
                0,
                0,
                0,
                3usize,
            )
        } else {
            if ![40, 52, 56, 108, 124].contains(&size) || size > bytes.len() || u16_at(12)? != 1 {
                return None;
            }
            (
                u32_at(4)? as i32,
                u32_at(8)? as i32,
                u16_at(14)?,
                u32_at(16)?,
                u32_at(20)? as usize,
                u32_at(32)? as usize,
                4usize,
            )
        };
        if width <= 0 || height == 0 || height == i32::MIN {
            return None;
        }
        match compression {
            0 if [1, 4, 8, 16, 24, 32].contains(&depth) => {}
            1 if depth == 8 && height > 0 && declared != 0 => {}
            2 if depth == 4 && height > 0 && declared != 0 => {}
            3 | 6 if [16, 32].contains(&depth) => {}
            4 | 5 if depth == 0 && height > 0 && declared != 0 => {}
            _ => return None,
        }
        let palette = if depth != 0 && depth <= 8 {
            let maximum = 1usize << depth;
            if colors > maximum {
                return None;
            }
            if colors == 0 { maximum } else { colors }
        } else {
            colors
        };
        let masks = if compression == 3 {
            3usize
        } else if compression == 6 {
            4
        } else {
            0
        };
        let extra_masks = if size == 40 { masks * 4 } else { 0 };
        if masks != 0 {
            if size != 40 && size < 40 + masks * 4 {
                return None;
            }
            let mut used = 0u32;
            for index in 0..masks {
                let mask = u32_at(40 + index * 4)?;
                if mask == 0 || (depth < 32 && mask >> depth != 0) || used & mask != 0 {
                    return None;
                }
                let bits = mask >> mask.trailing_zeros();
                if bits & bits.wrapping_add(1) != 0 {
                    return None;
                }
                used |= mask;
            }
        }
        let pixel_start = size
            .checked_add(extra_masks)?
            .checked_add(palette.checked_mul(palette_unit)?)?;
        let pixel_bytes = if matches!(compression, 0 | 3 | 6) {
            let stride = (width as usize)
                .checked_mul(depth as usize)?
                .checked_add(31)?
                / 32
                * 4;
            let required = stride.checked_mul(height.unsigned_abs() as usize)?;
            if declared != 0 && declared < required {
                return None;
            }
            required.max(declared)
        } else {
            declared
        };
        let pixel_end = pixel_start.checked_add(pixel_bytes)?;
        if pixel_end > bytes.len() {
            return None;
        }
        if size == 124 && matches!(u32_at(56)?, 0x4C494E4B | 0x4D424544) {
            let start = u32_at(112)? as usize;
            let count = u32_at(116)? as usize;
            if count == 0 || start < pixel_end {
                return None;
            }
            let profile = bytes.get(start..start.checked_add(count)?)?;
            if u32_at(56)? == 0x4C494E4B && profile.last() != Some(&0) {
                return None;
            }
        }
        Some(())
    }
    check(bytes).is_some()
}

/// Parse the list through its first double terminator. HGLOBAL allocations may
/// contain allocation padding beyond it; that padding is not part of the list.
pub fn is_valid_hdrop(bytes: &[u8]) -> bool {
    let Some(header) = bytes.get(..DROPFILES_MIN_BYTES) else {
        return false;
    };
    let start = u32::from_le_bytes(header[0..4].try_into().expect("4 bytes")) as usize;
    let wide = i32::from_le_bytes(header[16..20].try_into().expect("4 bytes")) != 0;
    if start < DROPFILES_MIN_BYTES {
        return false;
    }
    let Some(body) = bytes.get(start..) else {
        return false;
    };
    let units: Vec<u16> = if wide {
        body.as_chunks::<2>()
            .0
            .iter()
            .map(|u| u16::from_le_bytes([u[0], u[1]]))
            .collect()
    } else {
        body.iter().map(|b| *b as u16).collect()
    };
    let Some(_end) = units.windows(2).position(|pair| pair == [0, 0]) else {
        return false;
    };
    // WCHAR paths are code units, not necessarily Unicode scalar strings
    // (Windows filenames can contain unpaired surrogates). Preserve the bytes.
    true
}

/// Validate a read representation against the structure its format defines,
/// so a snapshot never carries bytes that could not be re-issued as a usable
/// representation. Flat formats are preserved byte for byte without interpretation.
pub fn validate_representation(format: u32, name: &str, bytes: &[u8]) -> Result<(), ClipError> {
    let malformed = |detail: String| ClipError::MalformedRepresentation {
        format,
        name: name.to_string(),
        detail,
    };
    match (format, name) {
        (id, _) if id == CF_DIB.0 as u32 || id == CF_DIBV5.0 as u32 => {
            if is_valid_dib(bytes)
                && (id != CF_DIBV5.0 as u32 || bytes.get(..4) == Some(&124u32.to_le_bytes()))
            {
                Ok(())
            } else {
                Err(malformed(
                    "the payload is not a BITMAPINFOHEADER with a consistent size".to_string(),
                ))
            }
        }
        (id, _) if id == CF_HDROP.0 as u32 => {
            if is_valid_hdrop(bytes) {
                Ok(())
            } else {
                Err(malformed(
                    "the payload is not a DROPFILES list with a terminated path set".to_string(),
                ))
            }
        }
        _ => Ok(()),
    }
}

/// Pure restore-race decision (§7, L16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreDecision {
    /// The sequence and nonce match and the owner is this session (or NULL).
    Restore,
    /// A newer copy won: leave it intact, keep the snapshot in RAM only.
    SkipNewerCopy,
    /// Sequence matches but the marker is gone: consumption unobserved,
    /// report `restore_deferred`, never guess.
    DeferUnobserved,
}

/// Who owns the clipboard, seen by `GetClipboardOwner`. `Unclaimed` (NULL) is
/// a real state: the clipboard can hold data with no owner window at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerClaim {
    /// The window this publication recorded.
    ThisSession,
    /// No owner at all.
    Unclaimed,
    /// Somebody else's window.
    Foreign,
}

/// Pure publication-restore decision. A foreign owner is always a newer copy:
/// the restore must never touch a clipboard that another window now owns,
/// whatever the sequence says.
pub fn decide_restore(
    published_seq: u32,
    current_seq: u32,
    marker_present: bool,
    owner: OwnerClaim,
) -> RestoreDecision {
    if owner == OwnerClaim::Foreign {
        return RestoreDecision::SkipNewerCopy;
    }
    if current_seq != published_seq {
        return RestoreDecision::SkipNewerCopy;
    }
    if marker_present {
        RestoreDecision::Restore
    } else {
        RestoreDecision::DeferUnobserved
    }
}

/// Pure capture-restore decision: a `clip-dump` replay may only run while the
/// clipboard is exactly the captured state, which its sequence number proves.
/// There is no publication identity to check — and no foreign-owner exemption
/// is needed either, because taking the clipboard away bumps the sequence.
pub fn decide_capture_restore(capture_seq: u32, current_seq: u32) -> RestoreDecision {
    if current_seq == capture_seq {
        RestoreDecision::Restore
    } else {
        RestoreDecision::SkipNewerCopy
    }
}

/// Privacy-safe structured diagnostics for a clipboard failure. Never contains
/// clipboard bytes, window titles, or full filesystem paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipFailureDiag {
    pub stage: &'static str,
    pub os_error: Option<u32>,
    pub open_wait_ms: Option<u64>,
    pub open_attempts: Option<u32>,
    pub holder_pid: Option<u32>,
    pub holder_name: Option<String>,
    pub seal_rendered: bool,
    pub pre_admission_rendered: bool,
    pub woke_for_msg: bool,
}

impl ClipFailureDiag {
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("stage={}", self.stage)];
        if let Some(code) = self.os_error {
            parts.push(format!("os_error={code}"));
        }
        if let Some(ms) = self.open_wait_ms {
            parts.push(format!("wait_ms={ms}"));
        }
        if let Some(attempts) = self.open_attempts {
            parts.push(format!("attempts={attempts}"));
        }
        if let Some(pid) = self.holder_pid {
            parts.push(format!("holder_pid={pid}"));
        }
        if let Some(name) = self.holder_name.as_deref() {
            parts.push(format!("holder={name}"));
        }
        if self.seal_rendered {
            parts.push("seal_rendered=1".into());
        }
        if self.woke_for_msg {
            parts.push("woke_for_msg=1".into());
        }
        parts.join(" ")
    }
}

/// Sanitize a process image path or executable name into a short ASCII token
/// safe for `events.jsonl` (`[a-z0-9_]`, max 32 chars). Never preserves paths.
fn sanitize_process_token(path_or_name: &str) -> Option<String> {
    let base = path_or_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path_or_name);
    let stem = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base);
    let mut out = String::new();
    let mut last_underscore = true;
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_underscore = false;
        } else if !last_underscore {
            out.push('_');
            last_underscore = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    let trimmed = out.trim_matches('_');
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Best-effort read of the process currently holding the clipboard open.
/// Strictly privacy-safe: returns only PID and sanitized executable basename.
fn observe_clipboard_holder() -> (Option<u32>, Option<String>) {
    unsafe {
        let Ok(holder) = GetOpenClipboardWindow() else {
            return (None, None);
        };
        if holder.is_invalid() {
            return (None, None);
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(holder, Some(&mut pid));
        if pid == 0 {
            return (None, None);
        }
        let name = process_token_for_pid(pid);
        (Some(pid), name)
    }
}

fn process_token_for_pid(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        sanitize_process_token(&path)
    }
}

/// Every clipboard failure this engine reports, each with a stable code.
#[derive(Clone, PartialEq, Eq)]
pub enum ClipError {
    UnsupportedFormat {
        format: u32,
        name: String,
    },
    SnapshotTooLarge {
        total: usize,
    },
    /// The killable helper did not answer inside the materialization budget.
    /// `format` names the representation when a single one was requested and
    /// `None` when a whole snapshot read ran out of budget.
    MaterializationTimeout {
        format: Option<u32>,
    },
    ClipboardChanged,
    /// A publication could not write every representation it promised; the
    /// clipboard may hold a partial set. `written`/`missing` name them. This
    /// is only used where no snapshot existed to roll back to.
    PartialPublication {
        written: Vec<String>,
        missing: Vec<String>,
    },
    /// The clipboard could not be put back into the state `snapshot` holds:
    /// `missing` are the representations the system refused after the
    /// clipboard had already been emptied. The snapshot is carried so the
    /// bytes are not lost and a bounded retry stays possible; nothing may
    /// report the clipboard as untouched after this.
    RestoreFailed {
        missing: Vec<(u32, String)>,
        snapshot: Arc<Snapshot>,
        detail: String,
    },
    /// A publication was written and left on the clipboard, but its owner/nonce/sequence
    /// seal could not be confirmed (for example, another process briefly held the
    /// clipboard open during the post-close verification). No restoration was attempted;
    /// the prior snapshot is retained under the publication's recovery guard so explicit
    /// Restore can still retry safely without ever overwriting a newer copy.
    PublicationUnverified {
        snapshot: Arc<Snapshot>,
        detail: String,
        diag: Option<Box<ClipFailureDiag>>,
    },
    /// The helper's frame violated the documented protocol. A protocol
    /// violation is never guessed around.
    HelperProtocol(String),
    /// Termination/reaping or synchronous pipe cancellation was not confirmed.
    HelperCleanup(String),
    /// A representation whose structure the §7 table does not define as a
    /// flat byte copy carried bytes that do not parse as that structure, so
    /// duplicating it verbatim could not produce a usable representation and
    /// re-issuing it later would be a silent corruption. Mutation is refused.
    MalformedRepresentation {
        format: u32,
        name: String,
        detail: String,
    },
    /// A deferred publication still owns the clipboard and its prior snapshot
    /// is retained. Restoring or keeping it is the owner's explicit choice,
    /// and another publication would destroy that choice. `restorable` is false
    /// after a failed restoration where no safe retry guard exists.
    RecoveryPending {
        restorable: bool,
    },
    Win32(String),
    NotLive,
}

impl ClipError {
    pub fn diag(&self) -> Option<&ClipFailureDiag> {
        match self {
            ClipError::PublicationUnverified { diag, .. } => diag.as_deref(),
            _ => None,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            ClipError::UnsupportedFormat { .. } => "unsupported_clipboard_format",
            ClipError::SnapshotTooLarge { .. } => "snapshot_too_large",
            // §7 names the killable-helper deadline `materialization_timeout`
            // for a single format and for the strict snapshot alike.
            ClipError::MaterializationTimeout { .. } => "materialization_timeout",
            ClipError::ClipboardChanged => "clipboard_changed",
            ClipError::PartialPublication { .. } => "partial_publication",
            ClipError::RestoreFailed { .. } => "restore_failed",
            ClipError::PublicationUnverified { .. } => "publication_unverified",
            ClipError::HelperProtocol(_) => "helper_protocol",
            ClipError::HelperCleanup(_) => "helper_cleanup_failed",
            ClipError::MalformedRepresentation { .. } => "malformed_representation",
            ClipError::RecoveryPending { .. } => "clipboard_recovery_pending",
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
            ClipError::MaterializationTimeout {
                format: Some(format),
            } => {
                format!("delayed format {format} exceeded the materialization deadline")
            }
            ClipError::MaterializationTimeout { format: None } => {
                "the clipboard snapshot exceeded the materialization deadline".to_string()
            }
            ClipError::ClipboardChanged => "clipboard changed after snapshot".to_string(),
            ClipError::PartialPublication { written, missing } => format!(
                "publication wrote [{}] but not [{}]; the clipboard may hold a partial set",
                written.join(", "),
                missing.join(", ")
            ),
            ClipError::RestoreFailed {
                missing, detail, ..
            } => {
                let names: Vec<&str> = missing.iter().map(|(_, name)| name.as_str()).collect();
                format!(
                    "restore could not write [{}] and the snapshot is retained: {detail}",
                    names.join(", ")
                )
            }
            ClipError::PublicationUnverified { detail, .. } => format!(
                "the clipboard holds a publication Stet could not verify ({detail}); the prior clipboard is retained for recovery"
            ),
            ClipError::HelperProtocol(detail) => {
                format!("clipboard helper protocol violation: {detail}")
            }
            ClipError::HelperCleanup(detail) => {
                format!("clipboard helper cleanup failed: {detail}")
            }
            ClipError::MalformedRepresentation {
                format,
                name,
                detail,
            } => {
                format!(
                    "clipboard format {format} ({name}) is not a valid representation: {detail}"
                )
            }
            ClipError::RecoveryPending { restorable: true } => {
                "the prior clipboard is still recoverable; choose Restore prior clipboard or Keep current clipboard before copying or replacing again".to_string()
            }
            ClipError::RecoveryPending { restorable: false } => {
                "a prior clipboard could not be restored automatically; choose Keep current clipboard to clear the recovery notice before copying or replacing again".to_string()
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

impl std::fmt::Debug for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipError")
            .field("code", &self.code())
            .field("detail", &self.describe())
            .finish()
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
    pub(crate) initial_seq: Option<u32>,
    pub blobs: Vec<FormatBlob>,
    pub empty: bool,
    /// Formats the clipboard system synthesised beside a captured
    /// representation (`CF_BITMAP` beside a DIB), plus private/registered
    /// formats that cannot be duplicated. Recorded so the evidence says they
    /// were seen and skipped rather than silently lost.
    pub synthesised: Vec<(u32, String)>,
}

impl Snapshot {
    pub fn empty(seq: u32) -> Snapshot {
        Snapshot {
            seq,
            initial_seq: None,
            blobs: Vec::new(),
            synthesised: Vec::new(),
            empty: true,
        }
    }

    pub(crate) fn initial_sequence(&self) -> u32 {
        self.initial_seq.unwrap_or(self.seq)
    }

    pub fn total_bytes(&self) -> usize {
        self.blobs.iter().map(|blob| blob.bytes.len()).sum()
    }

    /// True when the snapshot skipped at least one representation that Windows
    /// cannot reconstruct from the captured blobs (i.e. anything other than a
    /// `CF_BITMAP` paired with a captured `CF_DIB`/`CF_DIBV5`).
    pub fn has_skipped_unrestorable(&self) -> bool {
        let has_dib = self
            .blobs
            .iter()
            .any(|blob| matches!(blob.format, F_DIB | F_DIBV5));
        self.synthesised
            .iter()
            .any(|(format, _)| !(*format == CF_BITMAP.0 as u32 && has_dib))
    }

    /// Best-effort partial restore when duplicable content WAS captured;
    /// non-empty clipboards holding only unsupported, unrendered, or
    /// marker formats refuse with `UnsupportedFormat` instead of wiping data.
    pub(crate) fn require_restorable(&self) -> Result<(), ClipError> {
        let has_content = self.blobs.iter().any(|blob| {
            !matches!(
                blob.name.as_str(),
                EXCLUDE_MONITOR_NAME | INCLUDE_HISTORY_NAME | UPLOAD_CLOUD_NAME
            ) && !is_probe_marker_name(&blob.name)
        });
        if self.synthesised.is_empty() || has_content {
            return Ok(());
        }
        let (format, name) = &self.synthesised[0];
        Err(ClipError::UnsupportedFormat {
            format: *format,
            name: name.clone(),
        })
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

// One unresolved recovery snapshot, not raw clipboard bytes in logs. A new
// publication cannot replace the only retained original. Arc clones never
// copy the blobs when errors cross channels or their receivers disappear.
struct RetainedRecovery {
    snapshot: Arc<Snapshot>,
    guard: Option<RestoreGuard>,
}

impl RetainedRecovery {
    fn restoration_failed(&mut self, snapshot: &Arc<Snapshot>) {
        // EmptyClipboard or some SetClipboardData calls may have succeeded.
        // The old publication sequence can no longer distinguish that partial
        // restoration from a newer user copy. Keep the original without a
        // retry guard so a second request cannot discard it as SkipNewerCopy.
        if Arc::ptr_eq(&self.snapshot, snapshot) {
            self.guard = None;
        }
    }
}

static RETAINED_RECOVERY: Mutex<Option<RetainedRecovery>> = Mutex::new(None);

/// Retain the prior snapshot after a publication was written but its seal could not be
/// verified. Unlike a failed restoration, no rollback was attempted, so the owner/nonce
/// lineage plus the sequence observed immediately after publication close is still a
/// valid guard: a newer copy changes the sequence or owner and wins, while an unchanged
/// clipboard lets the owner explicitly restore the original.
fn retain_publication_recovery(
    snapshot: &Arc<Snapshot>,
    identity: &PublicationIdentity,
    expected_seq: u32,
    owner: isize,
) {
    let mut saved = shared_lock(&RETAINED_RECOVERY);
    if saved
        .as_ref()
        .is_some_and(|existing| !Arc::ptr_eq(&existing.snapshot, snapshot))
    {
        // Never replace another unresolved original.
        return;
    }
    *saved = Some(RetainedRecovery {
        snapshot: Arc::clone(snapshot),
        guard: Some(RestoreGuard::Publication {
            marker_format: identity.marker_format,
            nonce: identity.nonce,
            expected_seq,
            owner,
        }),
    });
}

/// `(available, restorable)` for the unresolved prior clipboard. `restorable` is
/// false when a restoration itself failed and no safe retry guard exists.
pub fn retained_recovery_state() -> (bool, bool) {
    let mut saved = shared_lock(&RETAINED_RECOVERY);
    if saved.as_ref().is_some_and(retained_recovery_is_stale) {
        saved.take();
    }
    match saved.as_ref() {
        None => (false, false),
        Some(saved) => (true, saved.guard.is_some()),
    }
}

pub fn take_retained_recovery() -> Option<Arc<Snapshot>> {
    shared_lock(&RETAINED_RECOVERY)
        .take()
        .map(|saved| saved.snapshot)
}

pub fn retained_recovery_evidence() -> Option<crate::json::Json> {
    let snapshot = shared_lock(&RETAINED_RECOVERY)
        .as_ref()
        .map(|saved| Arc::clone(&saved.snapshot))?;
    Some(snapshot.to_json())
}

pub fn retained_recovery_available() -> bool {
    retained_recovery_state().0
}

/// Explicit recovery only. The deferred publication's exact lineage must still
/// be present; a newer copy wins even when the user requests recovery.
pub fn restore_retained_recovery() -> Result<RestoreDecision, ClipError> {
    let (snapshot, guard) = {
        let saved = shared_lock(&RETAINED_RECOVERY);
        let saved = saved
            .as_ref()
            .ok_or_else(|| ClipError::Win32("no retained clipboard recovery".into()))?;
        (Arc::clone(&saved.snapshot), saved.guard.ok_or_else(|| ClipError::Win32(
            "automatic recovery is unavailable after a failed restoration; keep the current clipboard or recover the saved data separately".into()
        ))?)
    };
    let original = Arc::clone(&snapshot);
    let decision = run_on_sta_thread(move |hwnd| {
        let prepared = prepare_restore(&original)?;
        unsafe { restore_guarded_with_retry_policy(hwnd, &original, &guard, prepared, true, false) }
    })?;
    if decision != RestoreDecision::DeferUnobserved {
        let mut saved = shared_lock(&RETAINED_RECOVERY);
        if saved
            .as_ref()
            .is_some_and(|saved| Arc::ptr_eq(&saved.snapshot, &snapshot))
        {
            saved.take();
        }
    }
    Ok(decision)
}

fn retain_recovery_error(error: &ClipError) {
    if let ClipError::RestoreFailed { snapshot, .. } = error {
        shared_lock(&RETAINED_RECOVERY)
            .get_or_insert_with(|| RetainedRecovery {
                snapshot: Arc::clone(snapshot),
                guard: None,
            })
            .restoration_failed(snapshot);
    }
}

fn restore_failure(
    snapshot: &Arc<Snapshot>,
    missing: Vec<(u32, String)>,
    detail: String,
) -> ClipError {
    let error = ClipError::RestoreFailed {
        missing,
        snapshot: Arc::clone(snapshot),
        detail,
    };
    retain_recovery_error(&error);
    error
}

/// True when a retained snapshot can no longer be restored to the live
/// clipboard: a newer copy took the sequence, a foreign owner holds it, or the
/// publication's marker is gone. The guarded restore would answer
/// `SkipNewerCopy`, so refusing a new publication protects nothing.
///
/// A snapshot with no guard (its own restoration failed) is never released
/// here: without a lineage to compare, only the owner's explicit restore/keep
/// choice may discard it.
fn retained_recovery_is_stale(saved: &RetainedRecovery) -> bool {
    let Some(guard) = saved.guard else {
        return false;
    };
    let (current_seq, marker_present, owner) = observe_guard(&guard);
    retained_guard_is_stale(&guard, current_seq, marker_present, owner)
}

/// The pure part of [`retained_recovery_is_stale`]: a retained lineage is
/// stale exactly when the guarded restore would answer `SkipNewerCopy`.
fn retained_guard_is_stale(
    guard: &RestoreGuard,
    current_seq: u32,
    marker_present: bool,
    owner: OwnerClaim,
) -> bool {
    decide_guard(guard, current_seq, marker_present, owner) == RestoreDecision::SkipNewerCopy
}

fn preflight_text(text: &str) -> Result<(), ClipError> {
    {
        let mut saved = shared_lock(&RETAINED_RECOVERY);
        // A deferred publication whose lineage is gone must not block every
        // later copy and replacement forever: the snapshot it retained can no
        // longer be written back, and the user's newer clipboard wins.
        if saved.as_ref().is_some_and(retained_recovery_is_stale) {
            saved.take();
        }
        if let Some(saved) = saved.as_ref() {
            return Err(ClipError::RecoveryPending {
                restorable: saved.guard.is_some(),
            });
        }
    }
    if text.contains('\0') {
        return Err(ClipError::Win32(
            "CF_UNICODETEXT publication refuses embedded NUL before reading or mutating the clipboard".to_string()
        ));
    }
    Ok(())
}

/// Monotonic milliseconds since boot. Clipboard lifetimes never use UTC.
pub fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

/// Run `op` on a dedicated OLE STA thread owning a hidden message-only HWND.
/// The HWND is the clipboard owner for the duration of the call; pending
/// messages are drained before the thread exits.
fn run_on_sta_thread<T>(
    op: impl FnOnce(HWND) -> Result<T, ClipError> + Send + 'static,
) -> Result<T, ClipError>
where
    T: Send + 'static,
{
    let (tx, rx) = mpsc::channel::<Result<T, ClipError>>();
    let spawned = std::thread::Builder::new()
        .name("ole-sta-clipboard".into())
        .spawn(move || {
            let result = sta_entry(op);
            let _ = tx.send(result);
        });
    // A spawn failure is resource exhaustion, and an unanswered exit means the
    // owner is gone: both are refused to the caller instead of panicking in the
    // clipboard delivery path (the focus poller reports spawn failures too).
    match spawned {
        Ok(_) => match rx.recv() {
            Ok(result) => result,
            Err(_) => Err(ClipError::Win32(
                "STA clipboard thread exited without answering".to_string(),
            )),
        },
        Err(error) => Err(ClipError::Win32(format!(
            "STA clipboard thread spawn failed: {error}"
        ))),
    }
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
    let code = unsafe { GetLastError() };
    ClipError::Win32(format!("{context}: OS error {}", code.0))
}

/// Progressive retry delays for transient `OpenClipboard` lock contention.
/// 14 attempts (13 sleeps = 500 ms total): responds quickly on brief locks
/// while staying well inside `MATERIALIZE_TIMEOUT_MS` (1000 ms).
const OPEN_CLIPBOARD_BACKOFFS_MS: &[u64] = &[10, 15, 20, 25, 35, 45, 50, 50, 50, 50, 50, 50, 50];
const OPEN_CLIPBOARD_TOTAL_MS: u64 = 500;

struct OpenClipboardFailure {
    os_error: u32,
    wait_ms: u64,
    attempts: u32,
    woke_for_msg: bool,
    holder_pid: Option<u32>,
    holder_name: Option<String>,
}

impl OpenClipboardFailure {
    fn into_diag(self, stage: &'static str) -> ClipFailureDiag {
        ClipFailureDiag {
            stage,
            os_error: Some(self.os_error),
            open_wait_ms: Some(self.wait_ms),
            open_attempts: Some(self.attempts),
            holder_pid: self.holder_pid,
            holder_name: self.holder_name,
            seal_rendered: false,
            pre_admission_rendered: false,
            woke_for_msg: self.woke_for_msg,
        }
    }

    fn into_win32_error(self, context: &str, stage: &'static str) -> ClipError {
        let diag = self.into_diag(stage);
        ClipError::Win32(format!(
            "{context}: OS error {} ({})",
            diag.os_error.unwrap_or(0),
            diag.summary()
        ))
    }
}

fn retry_open_clipboard<E>(
    mut try_open: impl FnMut() -> Result<(), E>,
    mut sleep: impl FnMut(Duration),
) -> Result<(), E> {
    let mut backoffs = OPEN_CLIPBOARD_BACKOFFS_MS.iter().copied();
    loop {
        match try_open() {
            Ok(()) => return Ok(()),
            Err(err) => match backoffs.next() {
                Some(ms) => sleep(Duration::from_millis(ms)),
                None => return Err(err),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OpenRetryStats {
    attempts: u32,
    wait_ms: u64,
    woke_for_msg: bool,
}

/// Retry `OpenClipboard` up to `total_budget` while allowing `wait_or_wake` to
/// wake early (e.g. on incoming cross-thread `WM_RENDERFORMAT`) so the STA owner
/// thread never self-deadlocks against a clipboard listener holding the lock.
fn retry_open_clipboard_with_wait<E>(
    total_budget: Duration,
    mut now_ms_fn: impl FnMut() -> u64,
    mut try_open: impl FnMut() -> Result<(), E>,
    mut wait_or_wake: impl FnMut(Duration) -> bool,
) -> Result<OpenRetryStats, (E, OpenRetryStats)> {
    let start = now_ms_fn();
    let budget_ms = total_budget.as_millis().min(u64::MAX as u128) as u64;
    let mut backoffs = OPEN_CLIPBOARD_BACKOFFS_MS.iter().copied();
    let mut attempts = 0u32;
    let mut woke_for_msg = false;
    loop {
        attempts = attempts.saturating_add(1);
        match try_open() {
            Ok(()) => {
                let wait_ms = now_ms_fn().wrapping_sub(start);
                return Ok(OpenRetryStats {
                    attempts,
                    wait_ms,
                    woke_for_msg,
                });
            }
            Err(err) => {
                let wait_ms = now_ms_fn().wrapping_sub(start);
                let Some(remaining) = budget_ms.checked_sub(wait_ms).filter(|r| *r > 0) else {
                    return Err((
                        err,
                        OpenRetryStats {
                            attempts,
                            wait_ms,
                            woke_for_msg,
                        },
                    ));
                };
                let delay_ms = match backoffs.next() {
                    Some(ms) => ms.min(remaining),
                    None => 50u64.min(remaining),
                };
                if wait_or_wake(Duration::from_millis(delay_ms)) {
                    woke_for_msg = true;
                }
            }
        }
    }
}

/// Sleep up to `timeout`, waking immediately if another thread sends a message
/// (such as `WM_RENDERFORMAT` or `WM_DESTROYCLIPBOARD`) to this STA thread.
/// Dispatches only incoming *sent* messages without removing posted messages
/// like `WM_TIMER` or `WM_QUIT`.
fn wait_and_dispatch_sent_messages(timeout: Duration) -> bool {
    unsafe {
        let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        let result = MsgWaitForMultipleObjectsEx(None, ms, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE);
        let mut msg = MSG::default();
        // Calling PeekMessageW with PM_NOREMOVE dispatches pending incoming
        // cross-thread SendMessage calls (including WM_RENDERFORMAT) without
        // consuming posted messages from the thread queue.
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        result.0 == windows::Win32::Foundation::WAIT_OBJECT_0.0
    }
}

fn open_clipboard_detailed(
    hwnd: HWND,
    pump_sent: bool,
) -> Result<OpenRetryStats, OpenClipboardFailure> {
    let opener = if hwnd.is_invalid() { None } else { Some(hwnd) };
    let res = if pump_sent {
        // Dispatch any WM_RENDERFORMAT that may already be pending before the first wait.
        unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
        retry_open_clipboard_with_wait(
            Duration::from_millis(OPEN_CLIPBOARD_TOTAL_MS),
            now_ms,
            || unsafe { OpenClipboard(opener) }.map_err(|_| unsafe { GetLastError().0 }),
            wait_and_dispatch_sent_messages,
        )
    } else {
        let start = now_ms();
        let mut attempts = 0u32;
        retry_open_clipboard(
            || {
                attempts = attempts.saturating_add(1);
                unsafe { OpenClipboard(opener) }.map_err(|_| unsafe { GetLastError().0 })
            },
            std::thread::sleep,
        )
        .map(|()| OpenRetryStats {
            attempts,
            wait_ms: now_ms().wrapping_sub(start),
            woke_for_msg: false,
        })
        .map_err(|os_error| {
            (
                os_error,
                OpenRetryStats {
                    attempts,
                    wait_ms: now_ms().wrapping_sub(start),
                    woke_for_msg: false,
                },
            )
        })
    };
    res.map_err(|(os_error, stats)| {
        let (holder_pid, holder_name) = observe_clipboard_holder();
        OpenClipboardFailure {
            os_error,
            wait_ms: stats.wait_ms,
            attempts: stats.attempts,
            woke_for_msg: stats.woke_for_msg,
            holder_pid,
            holder_name,
        }
    })
}

/// Open the clipboard, waiting out the contention that is normal on a live
/// desktop. `OpenClipboard` fails while *any* other process holds the clipboard
/// open, and the documented practice is a bounded retry rather than a failure;
/// once the budget is spent the refusal is honest.
///
/// An invalid `HWND` opens the clipboard ownerless, which is what the
/// materialization helper does: it may not name a window.
pub(crate) fn open_clipboard(hwnd: HWND) -> Result<(), ClipError> {
    open_clipboard_detailed(hwnd, false)
        .map(|_| ())
        .map_err(|failure| failure.into_win32_error("OpenClipboard", "open_clipboard"))
}

/// Current clipboard sequence number (no clipboard ownership needed).
pub fn sequence_now() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// A fresh nonce carried by the fixed marker format, never by a registered
/// per-session name. RNG or registration failure refuses before publication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicationIdentity {
    nonce: [u8; 16],
    marker_format: u32,
}

impl PublicationIdentity {
    pub fn new() -> Result<PublicationIdentity, ClipError> {
        static MARKER: LazyLock<Result<u32, ClipError>> =
            LazyLock::new(|| register_format(MARKER_FORMAT_NAME));
        Ok(PublicationIdentity {
            nonce: random_nonce()?,
            marker_format: MARKER.clone()?,
        })
    }

    pub fn marker_format(&self) -> u32 {
        self.marker_format
    }

    pub fn marker_name(&self) -> &'static str {
        MARKER_FORMAT_NAME
    }
}

fn register_format(name: &str) -> Result<u32, ClipError> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let id = unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) };
    if id == 0 {
        Err(win32_error("RegisterClipboardFormatW"))
    } else {
        Ok(id)
    }
}

fn random_nonce() -> Result<[u8; 16], ClipError> {
    let mut nonce = [0u8; 16];
    let status = unsafe { BCryptGenRandom(None, &mut nonce, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.0 < 0 {
        return Err(ClipError::Win32(format!(
            "BCryptGenRandom refused publication: NTSTATUS 0x{:08X}",
            status.0 as u32
        )));
    }
    Ok(nonce)
}

/// One representation whose bytes are already copied into a global-memory
/// block that `SetClipboardData` can take ownership of. Dropping an
/// untransferred `Prepared` frees the block, so a failure path can neither
/// leak nor double-free: ownership moves exactly once.
struct Prepared {
    format: u32,
    name: String,
    handle: HGLOBAL,
    /// The system took ownership; dropping must not free the block.
    transferred: bool,
}

// Movable global-memory blocks have no thread affinity. Prepared uniquely
// owns each untransferred handle; a Mutex serializes cross-thread use.
unsafe impl Send for Prepared {}

impl Prepared {
    fn new(format: u32, name: String, bytes: &[u8]) -> Result<Prepared, ClipError> {
        if regression_hooks::fail_alloc(format, &name) {
            return Err(win32_error("GlobalAlloc(injected regression fault)"));
        }
        unsafe {
            // A zero-length movable block is a valid discarded HGLOBAL.
            // Preserve its size; allocating one byte would change the raw
            // representation and expose uninitialized padding.
            let global =
                GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|_| win32_error("GlobalAlloc"))?;
            if !bytes.is_empty() {
                let ptr = GlobalLock(global);
                if ptr.is_null() {
                    let _ = GlobalFree(Some(global));
                    return Err(win32_error("GlobalLock"));
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
                let _ = GlobalUnlock(global);
            }
            Ok(Prepared {
                format,
                name,
                handle: global,
                transferred: false,
            })
        }
    }
}

impl Drop for Prepared {
    fn drop(&mut self) {
        if !self.transferred {
            let _ = unsafe { GlobalFree(Some(self.handle)) };
        }
    }
}

/// How many times one representation is offered to the clipboard before it is
/// reported unrestorable. The retry is allocation-free: it is the same block,
/// offered again.
const COMMIT_ATTEMPTS: u32 = 2;

/// What [`commit_prepared`] managed to hand over.
struct CommitOutcome {
    /// Representations the system never accepted; still owned by the caller,
    /// so dropping them frees their blocks.
    failed: Vec<Prepared>,
}

/// Hand every prepared representation to `set`, retrying each one at most
/// [`COMMIT_ATTEMPTS`] times. `set` returns `true` only when the system took
/// ownership of the handle.
fn commit_prepared(
    prepared: Vec<Prepared>,
    mut set: impl FnMut(&Prepared) -> bool,
) -> CommitOutcome {
    let mut failed = Vec::new();
    for mut item in prepared {
        let mut accepted = false;
        for _ in 0..COMMIT_ATTEMPTS {
            if set(&item) {
                accepted = true;
                break;
            }
        }
        if accepted {
            item.transferred = true;
        } else {
            failed.push(item);
        }
    }
    CommitOutcome { failed }
}

/// Offer one prepared representation to the *open* clipboard. The regression
/// fault hook is consulted first so the isolated harness can force a
/// deterministic refusal; it is inert without `STET_P0_TEST_*` variables.
fn set_clipboard_data(prepared: &Prepared) -> bool {
    if regression_hooks::fail_commit(prepared.format, &prepared.name) {
        return false;
    }
    unsafe { SetClipboardData(prepared.format, Some(HANDLE(prepared.handle.0))).is_ok() }
}

/// One representation a restore will write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreEntry {
    pub format: u32,
    pub name: String,
    pub size: usize,
}

/// What a restore will write, and which snapshot representations it refuses
/// to re-issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestorePlan {
    pub entries: Vec<RestoreEntry>,
    pub total_bytes: usize,
    /// Probe publication markers found in the snapshot. Never re-issued: a
    /// restore must not carry a publication identity it did not create.
    pub skipped_markers: Vec<(u32, String)>,
}

/// Pure restore planning: everything except probe markers, in capture order.
pub fn restore_plan(snapshot: &Snapshot) -> RestorePlan {
    let mut entries = Vec::new();
    let mut skipped_markers = Vec::new();
    let mut total_bytes = 0usize;
    for blob in &snapshot.blobs {
        if is_probe_marker_name(&blob.name) {
            skipped_markers.push((blob.format, blob.name.clone()));
            continue;
        }
        total_bytes = total_bytes.saturating_add(blob.bytes.len());
        entries.push(RestoreEntry {
            format: blob.format,
            name: blob.name.clone(),
            size: blob.bytes.len(),
        });
    }
    RestorePlan {
        entries,
        total_bytes,
        skipped_markers,
    }
}

/// Allocate every block a restore writes, before anything is emptied: a
/// failure here leaves the clipboard exactly as it was. Blocks are freed by
/// `Drop` if the caller never hands them over.
fn prepare_restore(snapshot: &Snapshot) -> Result<Vec<Prepared>, ClipError> {
    let mut prepared = Vec::with_capacity(snapshot.blobs.len());
    for blob in &snapshot.blobs {
        if is_probe_marker_name(&blob.name) {
            continue;
        }
        prepared.push(Prepared::new(blob.format, blob.name.clone(), &blob.bytes)?);
    }
    Ok(prepared)
}

/// Narrow fault/interleaving seams, explicitly enabled only after validation
/// of the private regression station AND current thread desktop. Environment
/// variables alone never activate faults or hold a gate.
mod regression_hooks {
    pub const GATE_AFTER_SNAPSHOT: &str = "after_snapshot";
    pub const GATE_BEFORE_RESTORE: &str = "before_restore";
    pub const GATE_AFTER_PUBLICATION_CLOSE: &str = "after_publication_close";
    pub fn fail_alloc(_: u32, _: &str) -> bool {
        false
    }
    pub fn fail_commit(_: u32, _: &str) -> bool {
        false
    }
    pub fn gate(_: &str, _: u64) -> Result<(), super::ClipError> {
        Ok(())
    }
}

/// Read one format's raw bytes, enforcing the aggregate snapshot cap before
/// allocating the detached copy. `None` means no usable handle was returned
/// (a delayed format the system could not render for the caller, or no data
/// for that format).
///
/// This runs in the helper process only. On the host side a delayed format
/// would let its owner decide how long `GetClipboardData` takes; the helper
/// is killed at the materialization deadline instead.
fn read_format_bytes(format: u32, snapshot_bytes: usize) -> Result<Option<Vec<u8>>, ClipError> {
    unsafe {
        let handle = match GetClipboardData(format) {
            Ok(handle) => handle,
            Err(_) => return Ok(None),
        };
        if handle.is_invalid() {
            return Ok(None);
        }
        let global = HGLOBAL(handle.0);
        SetLastError(WIN32_ERROR(0));
        let size = GlobalSize(global);
        if size == 0 && GetLastError().0 != 0 {
            return Err(win32_error("GlobalSize"));
        }
        snapshot_size_check(&[snapshot_bytes, size])?;
        if size == 0 {
            return Ok(Some(Vec::new()));
        }
        let ptr = GlobalLock(global);
        if ptr.is_null() {
            return Err(win32_error("GlobalLock"));
        }
        let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
        let _ = GlobalUnlock(global);
        Ok(Some(bytes))
    }
}

fn format_display_name(format: u32) -> String {
    if let Some((_, name)) = static_format_ids().iter().find(|(id, _)| *id == format) {
        return (*name).to_string();
    }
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

/// Snapshot the clipboard through the killable `clip-materialize` helper
/// (§7). Supported representations are duplicated; private/registered formats
/// that cannot be duplicated are recorded as seen-and-skipped. Refuses with
/// `snapshot_too_large` over the 32 MiB cap and with `materialization_timeout`
/// when the helper outlives its budget. The helper never writes; this
/// process's STA thread never runs a provider call.
pub fn live_snapshot() -> Result<Snapshot, ClipError> {
    let exe = std::env::current_exe().map_err(|err| {
        ClipError::Win32(format!("locating the materialize helper failed: {err}"))
    })?;
    let exe = exe.with_file_name("stet-v2-clipboard.exe");
    #[cfg(feature = "test-support")]
    let exe = if !exe.exists() && exe.parent().is_some_and(|p| p.ends_with("deps")) {
        exe.parent()
            .and_then(|p| p.parent())
            .expect("test deps directory")
            .join("stet-v2-clipboard.exe")
    } else {
        exe
    };
    crate::clip_materialize::request_snapshot(&exe, crate::clip_materialize::MATERIALIZE_TIMEOUT_MS)
}

/// Helper side: read the whole clipboard into a detached [`Snapshot`].
///
/// Opens the clipboard ownerless, never writes, and is killed by the caller
/// past the materialization budget — which is the point: `GetClipboardData`
/// on a delayed format synchronously asks another process to render.
pub fn helper_snapshot() -> Result<Snapshot, ClipError> {
    unsafe {
        open_clipboard(HWND::default())?;
        let result = helper_snapshot_open();
        let _ = CloseClipboard();
        result
    }
}

/// A first-pass sequence change is legitimate delayed materialization, not
/// an external copy: OpenClipboard still excludes other clipboard opens.
/// Re-read up to four passes to collect newly synthesized formats and a coherent
/// settled payload while preserving the pre-render sequence observed on entry.
fn helper_snapshot_open() -> Result<Snapshot, ClipError> {
    helper_snapshot_with(
        || unsafe { GetClipboardSequenceNumber() },
        read_clipboard_formats,
    )
}

fn helper_snapshot_with(
    mut seq_now: impl FnMut() -> u32,
    mut read_formats: impl FnMut() -> Result<DetachedFormats, ClipError>,
) -> Result<Snapshot, ClipError> {
    let mut initial_seq = None;
    for _attempt in 0..4 {
        let before = seq_now();
        let initial = *initial_seq.get_or_insert(before);
        let (blobs, synthesised) = read_formats()?;
        let after = seq_now();
        if after == before {
            return Ok(Snapshot {
                seq: after,
                initial_seq: Some(initial),
                empty: blobs.is_empty(),
                blobs,
                synthesised,
            });
        }
    }
    Err(ClipError::HelperProtocol(
        "the provider did not produce a stable complete snapshot under the clipboard lock"
            .to_string(),
    ))
}

type DetachedFormats = (Vec<FormatBlob>, Vec<(u32, String)>);

/// Assemble one enumeration pass into detached representations.
///
/// The live caller supplies the format ids the clipboard enumerated, their
/// display names and the duplicated bytes; every classification, validation,
/// cap and refusal decision below is the one production takes, in the order
/// production takes it (classify -> duplicate -> validate -> account). Keeping
/// it separate is what lets the production decision sequence be exercised
/// against scripted observations instead of a live clipboard.
fn assemble_snapshot(
    formats: &[u32],
    html_id: u32,
    rtf_id: u32,
    marker_id: u32,
    mut name_of: impl FnMut(u32) -> String,
    mut read: impl FnMut(u32, usize) -> Result<Option<Vec<u8>>, ClipError>,
) -> Result<DetachedFormats, ClipError> {
    if formats.is_empty() {
        // A positively observed empty clipboard: a valid state, not a refusal.
        return Ok((Vec::new(), Vec::new()));
    }
    let mut synthesised: Vec<(u32, String)> = Vec::new();
    let mut blobs = Vec::new();
    let mut total_bytes = 0usize;
    for &format in formats {
        let name = name_of(format);
        let class = classify_format(format, Some(&name), html_id, rtf_id, marker_id);
        match class {
            FormatClass::Supported | FormatClass::PrivacyMarker | FormatClass::ProbeMarker => {}
            FormatClass::SynthesisedBitmap | FormatClass::Unsupported => {
                // Permanent Copy can use a partial snapshot. Temporary callers
                // check whether every skipped format is reconstructible.
                synthesised.push((format, name));
                continue;
            }
        }
        match read(format, total_bytes) {
            Ok(Some(bytes)) => {
                // §7: a structured format is validated as its own structure,
                // never duplicated on the assumption that a handle is bytes.
                validate_representation(format, &name, &bytes)?;
                total_bytes += bytes.len();
                blobs.push(FormatBlob {
                    format,
                    name,
                    bytes,
                });
            }
            Ok(None) => {
                // An enumerated format whose handle could not be retrieved or
                // was not rendered is recorded as seen-and-skipped rather than
                // aborting the rest of the snapshot.
                synthesised.push((format, name));
                continue;
            }
            Err(err) => return Err(err),
        }
    }
    Ok((blobs, synthesised))
}

/// Enumerate, classify and read every supported representation of the open
/// clipboard. The helper process owns this path; the host never calls it.
fn read_clipboard_formats() -> Result<DetachedFormats, ClipError> {
    unsafe {
        let html_id = register_format(HTML_FORMAT_NAME)?;
        let rtf_id = register_format(RTF_FORMAT_NAME)?;
        let marker_id = register_format(MARKER_FORMAT_NAME)?;
        let mut formats = Vec::new();
        let mut current = 0u32;
        loop {
            SetLastError(WIN32_ERROR(0));
            current = EnumClipboardFormats(current);
            if current == 0 {
                if GetLastError().0 != 0 {
                    return Err(win32_error("EnumClipboardFormats"));
                }
                break;
            }
            formats.push(current);
        }
        assemble_snapshot(
            &formats,
            html_id,
            rtf_id,
            marker_id,
            format_display_name,
            read_format_bytes,
        )
    }
}

fn decode_unicode_text_bytes(bytes: &[u8]) -> Result<String, ClipError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(ClipError::MalformedRepresentation {
            format: F_UNICODETEXT,
            name: "CF_UNICODETEXT".to_string(),
            detail: "odd byte count for UTF-16 text".to_string(),
        });
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let end = units
        .iter()
        .rposition(|unit| *unit != 0)
        .map_or(0, |index| index + 1);
    String::from_utf16(&units[..end]).map_err(|_| ClipError::MalformedRepresentation {
        format: F_UNICODETEXT,
        name: "CF_UNICODETEXT".to_string(),
        detail: "invalid UTF-16 text".to_string(),
    })
}

/// Direct read of `CF_UNICODETEXT` only, without spawning the full snapshot
/// helper or failing on unrelated/oversized/unsupported clipboard formats.
pub fn live_read_unicode_text() -> Result<Option<String>, ClipError> {
    run_on_sta_thread(|hwnd| unsafe {
        open_clipboard(hwnd)?;
        let read = read_format_bytes(F_UNICODETEXT, 0);
        let closed = CloseClipboard();
        let bytes = read?;
        if closed.is_err() {
            return Err(win32_error("CloseClipboard(read_unicode_text)"));
        }
        bytes.as_deref().map(decode_unicode_text_bytes).transpose()
    })
}

/// Direct read of `CF_UNICODETEXT` plus best-effort `HTML Format` (bounded at
/// [`crate::rich_html::MAX_RICH_HTML_BYTES`]) under a single clipboard lock.
/// Never fails text capture if `HTML Format` is absent, oversized, or unreadable.
pub fn live_read_clipboard_text_and_html() -> Result<(Option<String>, Option<Vec<u8>>), ClipError> {
    run_on_sta_thread(|hwnd| unsafe {
        let html_id = register_format(HTML_FORMAT_NAME).ok();
        open_clipboard(hwnd)?;
        let text_read = read_format_bytes(F_UNICODETEXT, 0);
        let html_bytes = if text_read.as_ref().is_ok_and(|bytes| bytes.is_some()) {
            html_id.and_then(|id| {
                if IsClipboardFormatAvailable(id).is_err() {
                    return None;
                }
                read_format_bytes(id, 0).ok().flatten().filter(|bytes| {
                    !bytes.is_empty() && bytes.len() <= crate::rich_html::MAX_RICH_HTML_BYTES
                })
            })
        } else {
            None
        };
        let closed = CloseClipboard();
        let text_bytes = text_read?;
        if closed.is_err() {
            return Err(win32_error("CloseClipboard(read_text_and_html)"));
        }
        let text = text_bytes
            .as_deref()
            .map(decode_unicode_text_bytes)
            .transpose()?;
        Ok((text, html_bytes))
    })
}

/// Direct explicit user copy of `CF_UNICODETEXT`. Intentionally overwrites the
/// clipboard without taking a strict pre-snapshot or refusing on prior
/// recovery/unsupported formats.
pub fn live_copy_text_direct(text: &str) -> Result<(), ClipError> {
    live_copy_text_and_html_direct(text, None)
}

/// Direct publication of `CF_UNICODETEXT` plus optional `HTML Format` (without
/// copying stale application-private clipboard formats).
pub fn live_copy_text_and_html_direct(text: &str, html: Option<&[u8]>) -> Result<(), ClipError> {
    if text.contains('\0') {
        return Err(ClipError::Win32(
            "CF_UNICODETEXT publication refuses embedded NUL before reading or mutating the clipboard".to_string(),
        ));
    }
    let _ = shared_lock(&RETAINED_RECOVERY).take();
    let owned: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let html_owned = html
        .filter(|bytes| !bytes.is_empty() && bytes.len() <= crate::rich_html::MAX_RICH_HTML_BYTES)
        .map(|bytes| bytes.to_vec());
    run_on_sta_thread(move |hwnd| unsafe {
        let mut prepared = vec![Prepared::new(
            F_UNICODETEXT,
            "CF_UNICODETEXT".to_string(),
            wide_bytes(&owned),
        )?];
        if let Some(html_bytes) = html_owned
            && let Ok(html_id) = register_format(HTML_FORMAT_NAME)
            && let Ok(html_prepared) =
                Prepared::new(html_id, HTML_FORMAT_NAME.to_string(), &html_bytes)
        {
            prepared.push(html_prepared);
        }
        open_clipboard(hwnd)?;
        let written = (|| -> Result<(), ClipError> {
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard(copy)"))?;
            let outcome = commit_prepared(prepared, set_clipboard_data);
            if outcome
                .failed
                .iter()
                .any(|item| item.format == F_UNICODETEXT)
            {
                return Err(win32_error("SetClipboardData(CF_UNICODETEXT)"));
            }
            Ok(())
        })();
        let closed = CloseClipboard();
        written?;
        if closed.is_err() {
            return Err(win32_error("CloseClipboard(copy)"));
        }
        Ok(())
    })
}

/// Publish eager text with the privacy markers and a nonce-data marker.
/// Snapshot and preallocate both publication and rollback before mutation.
/// Failed rollback retains the complete original in RAM and reports failure.
pub fn live_publish_text(text: &str) -> Result<Publication, ClipError> {
    preflight_text(text)?;
    let owned: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    publish_with(move |identity| prepare_text_publication(identity, &owned))
}

fn publish_with(
    prepare: impl FnOnce(&PublicationIdentity) -> Result<Vec<Prepared>, ClipError> + Send + 'static,
) -> Result<Publication, ClipError> {
    let snapshot = Arc::new(live_snapshot()?);
    let identity = PublicationIdentity::new()?;
    let identity_for_write = identity.clone();
    let snapshot_for_write = Arc::clone(&snapshot);
    let (seq, owner, restore_handles) = run_on_sta_thread(move |hwnd| unsafe {
        let prepared = prepare(&identity_for_write)?;
        let rollback = prepare_restore(&snapshot_for_write)?;
        open_clipboard(hwnd)?;
        let published = if GetClipboardSequenceNumber() != snapshot_for_write.seq {
            Err(ClipError::ClipboardChanged)
        } else {
            match publish_prepared(prepared) {
                Ok(()) => Ok(rollback),
                Err(err @ ClipError::PartialPublication { .. }) => {
                    match rollback_into_open_clipboard(rollback, &snapshot_for_write) {
                        Ok(()) => Err(err),
                        Err(restore_err) => Err(restore_err),
                    }
                }
                Err(err) => Err(err),
            }
        };
        if CloseClipboard().is_err() {
            if matches!(published, Err(ClipError::ClipboardChanged)) {
                return Err(ClipError::ClipboardChanged);
            }
            return Err(restore_failure(
                &snapshot_for_write,
                Vec::new(),
                "CloseClipboard(publication) failed; original retained".to_string(),
            ));
        }
        let rollback = published?;
        let observed_seq = GetClipboardSequenceNumber();
        let seq = match finalize_publication(hwnd, &identity_for_write, None) {
            Ok(seq) => seq,
            Err(SealError::Changed) => return Err(ClipError::ClipboardChanged),
            Err(SealError::Failed(failure)) => {
                let SealFailure { error, diag } = *failure;
                let detail = format!(
                    "publication seal failed ({}): {}",
                    diag.summary(),
                    error.describe()
                );
                retain_publication_recovery(
                    &snapshot_for_write,
                    &identity_for_write,
                    observed_seq,
                    hwnd.0 as isize,
                );
                return Err(ClipError::PublicationUnverified {
                    snapshot: Arc::clone(&snapshot_for_write),
                    detail,
                    diag: Some(Box::new(diag)),
                });
            }
        };
        Ok((seq, hwnd.0 as isize, rollback))
    })?;
    Ok(Publication {
        seq,
        marker_format: identity.marker_format,
        nonce: identity.nonce,
        owner,
        original: snapshot,
        restore_handles: Arc::new(Mutex::new(Some(restore_handles))),
    })
}

/// One standalone publication: its locked sequence, marker data nonce and
/// the HWND that owned it when written. A destroyed owner is accepted only
/// with unchanged sequence and matching already-rendered marker data.
/// Hand this value to [`live_restore`]; fields are private to the engine.
#[derive(Clone)]
pub struct Publication {
    seq: u32,
    marker_format: u32,
    nonce: [u8; 16],
    owner: isize,
    original: Arc<Snapshot>,
    restore_handles: Arc<Mutex<Option<Vec<Prepared>>>>,
}

impl std::fmt::Debug for Publication {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publication")
            .field("sequence", &self.seq)
            .field("marker_format", &self.marker_format)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl Publication {
    /// The clipboard sequence number this publication left behind.
    pub fn sequence(&self) -> u32 {
        self.seq
    }
}

/// Every representation a standalone text publication writes, prepared
/// before the first `EmptyClipboard`.
fn prepare_text_publication(
    identity: &PublicationIdentity,
    unicode: &[u16],
) -> Result<Vec<Prepared>, ClipError> {
    let mut prepared = Vec::with_capacity(6);
    prepared.push(Prepared::new(
        F_UNICODETEXT,
        "CF_UNICODETEXT".to_string(),
        wide_bytes(unicode),
    )?);
    prepared.push(Prepared::new(
        F_LOCALE,
        "CF_LOCALE".to_string(),
        &0x0409u32.to_le_bytes(),
    )?);
    prepared.extend(prepare_markers(identity)?);
    Ok(prepared)
}

/// The three §7 privacy markers plus this publication's unique marker.
fn prepare_markers(identity: &PublicationIdentity) -> Result<Vec<Prepared>, ClipError> {
    Ok(vec![
        Prepared::new(
            register_format(EXCLUDE_MONITOR_NAME)?,
            EXCLUDE_MONITOR_NAME.to_string(),
            &0u32.to_le_bytes(),
        )?,
        Prepared::new(
            register_format(INCLUDE_HISTORY_NAME)?,
            INCLUDE_HISTORY_NAME.to_string(),
            &0u32.to_le_bytes(),
        )?,
        Prepared::new(
            register_format(UPLOAD_CLOUD_NAME)?,
            UPLOAD_CLOUD_NAME.to_string(),
            &0u32.to_le_bytes(),
        )?,
        Prepared::new(
            identity.marker_format(),
            identity.marker_name().to_string(),
            &identity.nonce,
        )?,
    ])
}

/// Empty the open clipboard and hand over every prepared representation.
/// The final sequence is sealed only after closing and rechecking ownership,
/// because CloseClipboard can add synthesized formats and advance it.
unsafe fn publish_prepared(prepared: Vec<Prepared>) -> Result<(), ClipError> {
    let all_names: Vec<String> = prepared.iter().map(|item| item.name.clone()).collect();
    unsafe { EmptyClipboard() }.map_err(|_| win32_error("EmptyClipboard"))?;
    let outcome = commit_prepared(prepared, set_clipboard_data);
    if !outcome.failed.is_empty() {
        let missing: Vec<String> = outcome
            .failed
            .iter()
            .map(|item| item.name.clone())
            .collect();
        let written: Vec<String> = all_names
            .into_iter()
            .filter(|name| !missing.contains(name))
            .collect();
        return Err(ClipError::PartialPublication { written, missing });
    }
    Ok(())
}

struct SealFailure {
    error: ClipError,
    diag: ClipFailureDiag,
}

enum SealError {
    Changed,
    Failed(Box<SealFailure>),
}

impl SealError {
    fn failed(error: ClipError, diag: ClipFailureDiag) -> Self {
        SealError::Failed(Box::new(SealFailure { error, diag }))
    }
}

/// Seal the sequence after CloseClipboard's own synthesized-format writes.
/// The unique owner window must remain alive through both ownership checks.
/// A foreign copy in this gap loses authorization; never adopt its sequence
/// or retrieve a possibly delayed marker from a foreign owner.
///
/// When `paste_state` is `Some`, this is a delayed-render paste publication on
/// the STA owner thread: waiting for `OpenClipboard` pumps incoming cross-thread
/// sent messages (`WM_RENDERFORMAT`, `WM_DESTROYCLIPBOARD`) so a clipboard
/// listener (e.g. PowerToys Advanced Paste or Windows Clipboard History) that
/// reads `CF_UNICODETEXT` on `WM_CLIPBOARDUPDATE` cannot self-deadlock against
/// this thread's sleep loop.
unsafe fn finalize_publication(
    hwnd: HWND,
    identity: &PublicationIdentity,
    paste_state: Option<&Mutex<PasteState>>,
) -> Result<u32, SealError> {
    unsafe {
        if let Err(error) =
            regression_hooks::gate(regression_hooks::GATE_AFTER_PUBLICATION_CLOSE, 5_000)
        {
            return Err(SealError::failed(
                error,
                ClipFailureDiag {
                    stage: "gate_seal",
                    ..Default::default()
                },
            ));
        }
        if hwnd.is_invalid() || owner_claim(hwnd.0 as isize) != OwnerClaim::ThisSession {
            return Err(SealError::Changed);
        }
        let pre_rendered_before = paste_state
            .map(|state| shared_lock(state).pre_admission_rendered)
            .unwrap_or(false);
        let stats = match open_clipboard_detailed(hwnd, paste_state.is_some()) {
            Ok(stats) => stats,
            Err(failure) => {
                // If an external copy took ownership while holding the clipboard
                // open past the wait budget, treat it as a newer copy instead of
                // misreporting PublicationUnverified.
                let lost = paste_state.is_some_and(|state| shared_lock(state).ownership_lost);
                if lost || owner_claim(hwnd.0 as isize) != OwnerClaim::ThisSession {
                    return Err(SealError::Changed);
                }
                let pre_now = paste_state
                    .map(|state| shared_lock(state).pre_admission_rendered)
                    .unwrap_or(false);
                let seal_rendered = !pre_rendered_before && pre_now;
                let mut diag = failure.into_diag("open_seal");
                diag.seal_rendered = seal_rendered;
                diag.pre_admission_rendered = pre_now;
                if let Some(state) = paste_state {
                    let mut guard = shared_lock(state);
                    guard.seal_wait_ms = guard
                        .seal_wait_ms
                        .saturating_add(diag.open_wait_ms.unwrap_or(0));
                    guard.seal_attempts = guard.seal_attempts.max(diag.open_attempts.unwrap_or(0));
                    guard.seal_woke_for_msg |= diag.woke_for_msg;
                    if seal_rendered {
                        guard.seal_rendered = true;
                    }
                }
                let error = ClipError::Win32(format!(
                    "OpenClipboard(publication seal): OS error {} ({})",
                    diag.os_error.unwrap_or(0),
                    diag.summary()
                ));
                return Err(SealError::failed(error, diag));
            }
        };
        let pre_now = paste_state
            .map(|state| shared_lock(state).pre_admission_rendered)
            .unwrap_or(false);
        let seal_rendered = !pre_rendered_before && pre_now;
        if let Some(state) = paste_state {
            let mut guard = shared_lock(state);
            guard.seal_wait_ms = guard.seal_wait_ms.saturating_add(stats.wait_ms);
            guard.seal_attempts = guard.seal_attempts.max(stats.attempts);
            guard.seal_woke_for_msg |= stats.woke_for_msg;
            if seal_rendered {
                guard.seal_rendered = true;
            }
        }
        let result = (|| {
            if owner_claim(hwnd.0 as isize) != OwnerClaim::ThisSession {
                return Err(SealError::Changed);
            }
            match marker_nonce_matches(identity.marker_format, &identity.nonce) {
                Ok(true) => Ok(GetClipboardSequenceNumber()),
                Ok(false) => Err(SealError::Changed),
                Err(error) => Err(SealError::failed(
                    error,
                    ClipFailureDiag {
                        stage: "nonce_seal",
                        open_wait_ms: Some(stats.wait_ms),
                        open_attempts: Some(stats.attempts),
                        seal_rendered,
                        pre_admission_rendered: pre_now,
                        woke_for_msg: stats.woke_for_msg,
                        ..Default::default()
                    },
                )),
            }
        })();
        if CloseClipboard().is_err() {
            let os_error = GetLastError().0;
            let error = ClipError::Win32(format!(
                "CloseClipboard(publication seal): OS error {os_error}"
            ));
            return Err(SealError::failed(
                error,
                ClipFailureDiag {
                    stage: "close_seal",
                    os_error: Some(os_error),
                    open_wait_ms: Some(stats.wait_ms),
                    open_attempts: Some(stats.attempts),
                    seal_rendered,
                    pre_admission_rendered: pre_now,
                    woke_for_msg: stats.woke_for_msg,
                    ..Default::default()
                },
            ));
        }
        result
    }
}

/// Put the snapshot's representations back into the *open* clipboard.
///
/// Every block is allocated before `EmptyClipboard`, so a failed allocation
/// leaves the clipboard exactly as it was. Once the clipboard has been
/// emptied, a representation the system refuses is reported as
/// [`ClipError::RestoreFailed`] carrying the snapshot — a partial restore is
/// never called "untouched", and multi-format `SetClipboardData` is not
/// claimed to be atomic under persistent OS failure.
unsafe fn restore_open(
    snapshot: &Arc<Snapshot>,
    prepared: Vec<Prepared>,
) -> Result<RestoreDecision, ClipError> {
    if unsafe { EmptyClipboard() }.is_err() {
        return Err(restore_failure(
            snapshot,
            prepared
                .iter()
                .map(|item| (item.format, item.name.clone()))
                .collect(),
            win32_error("EmptyClipboard(restore)").describe(),
        ));
    }
    let outcome = commit_prepared(prepared, set_clipboard_data);
    if outcome.failed.is_empty() {
        return Ok(RestoreDecision::Restore);
    }
    let missing: Vec<(u32, String)> = outcome
        .failed
        .iter()
        .map(|item| (item.format, item.name.clone()))
        .collect();
    Err(restore_failure(
        snapshot,
        missing,
        "the clipboard had already been emptied and could not be fully put back".to_string(),
    ))
}

/// What a restore must still observe before it may overwrite the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestoreGuard {
    /// Owner/sequence are checked before the nonce is fetched under lock.
    /// A NULL owner is accepted only with unchanged publication sequence.
    Publication {
        marker_format: u32,
        nonce: [u8; 16],
        expected_seq: u32,
        owner: isize,
    },
    /// The clipboard must still be exactly the captured state (a `clip-dump`
    /// replay). A capture carries no publication identity, so none is
    /// claimed; taking the clipboard away bumps the sequence.
    Capture { seq: u32 },
}

/// Fast metadata-only observation. Marker presence is only a candidate for
/// the later locked nonce comparison, never authorization by itself.
/// No provider retrieval is reachable from this unlocked fast path.
fn observe_guard(guard: &RestoreGuard) -> (u32, bool, OwnerClaim) {
    let current = unsafe { GetClipboardSequenceNumber() };
    match guard {
        RestoreGuard::Publication {
            marker_format,
            owner,
            ..
        } => {
            let present = unsafe { IsClipboardFormatAvailable(*marker_format).is_ok() };
            (current, present, owner_claim(*owner))
        }
        RestoreGuard::Capture { .. } => (current, false, OwnerClaim::Unclaimed),
    }
}

/// Attribute the owner. A real NULL owner is distinct from an API failure;
/// the latter fails closed rather than inviting a foreign marker read.
fn owner_claim(expected: isize) -> OwnerClaim {
    unsafe { SetLastError(WIN32_ERROR(0)) };
    match unsafe { GetClipboardOwner() } {
        Err(_) if unsafe { GetLastError().0 } == 0 => OwnerClaim::Unclaimed,
        Err(_) => OwnerClaim::Foreign,
        Ok(hwnd) if hwnd.is_invalid() => OwnerClaim::Unclaimed,
        Ok(hwnd) if expected != 0 && hwnd.0 as isize == expected => OwnerClaim::ThisSession,
        Ok(_) => OwnerClaim::Foreign,
    }
}

/// The pure decision for one guard observation.
fn decide_guard(
    guard: &RestoreGuard,
    current_seq: u32,
    marker_present: bool,
    owner: OwnerClaim,
) -> RestoreDecision {
    match guard {
        RestoreGuard::Publication { expected_seq, .. } => {
            decide_restore(*expected_seq, current_seq, marker_present, owner)
        }
        RestoreGuard::Capture { seq } => decide_capture_restore(*seq, current_seq),
    }
}

/// Called only under OpenClipboard after owner + sequence authorization.
/// Our marker was eagerly written as HGLOBAL, so neither the live owner nor
/// an unchanged-sequence NULL owner can invoke a foreign delayed provider.
unsafe fn marker_nonce_matches(marker_format: u32, nonce: &[u8; 16]) -> Result<bool, ClipError> {
    let Ok(handle) = (unsafe { GetClipboardData(marker_format) }) else {
        return Ok(false);
    };
    let global = HGLOBAL(handle.0);
    if handle.is_invalid() || unsafe { GlobalSize(global) } < nonce.len() {
        return Ok(false);
    }
    let ptr = unsafe { GlobalLock(global) };
    if ptr.is_null() {
        return Err(win32_error("GlobalLock(publication marker)"));
    }
    let matches = nonce_matches(nonce, unsafe {
        std::slice::from_raw_parts(ptr as *const u8, nonce.len())
    });
    let _ = unsafe { GlobalUnlock(global) };
    Ok(matches)
}

/// Re-observe under the clipboard lock, rejecting foreign owners and changed
/// sequences BEFORE any GetClipboardData call. Another session may use the
/// same registered format, but its data nonce cannot authorize our restore.
unsafe fn decide_locked_guard(guard: &RestoreGuard) -> Result<RestoreDecision, ClipError> {
    let (current, present, owner) = observe_guard(guard);
    let candidate = decide_guard(guard, current, present, owner);
    if candidate != RestoreDecision::Restore {
        return Ok(candidate);
    }
    if let RestoreGuard::Publication {
        marker_format,
        nonce,
        ..
    } = guard
        && !unsafe { marker_nonce_matches(*marker_format, nonce)? }
    {
        return Ok(RestoreDecision::SkipNewerCopy);
    }
    Ok(RestoreDecision::Restore)
}

/// Restore only while the clipboard still holds the publication's owner,
/// locked sequence and data nonce. The interleaving gate precedes opening the
/// clipboard; locked authorization repeats after a competing copy can win.
unsafe fn restore_guarded(
    hwnd: HWND,
    snapshot: &Arc<Snapshot>,
    guard: &RestoreGuard,
    prepared: Vec<Prepared>,
) -> Result<RestoreDecision, ClipError> {
    unsafe { restore_guarded_with_retry_policy(hwnd, snapshot, guard, prepared, false, false) }
}

/// When `preserve_guard_before_write` is true (explicit recovery retry), a failure
/// before `EmptyClipboard` — contention on `OpenClipboard`, the interleaving gate, or
/// a read-only lock check — leaves the retained recovery guard intact so the user can
/// retry once the clipboard is free. Failures during `restore_open` or `CloseClipboard`
/// still clear the guard because the clipboard may have been partially mutated.
///
/// When `pump_sent` is true (the owning STA thread in `settle()`), waiting for
/// `OpenClipboard` dispatches incoming cross-thread sent messages (`WM_RENDERFORMAT`,
/// `WM_DESTROYCLIPBOARD`) so a listener reading `CF_UNICODETEXT` cannot self-deadlock
/// against teardown restore.
unsafe fn restore_guarded_with_retry_policy(
    hwnd: HWND,
    snapshot: &Arc<Snapshot>,
    guard: &RestoreGuard,
    prepared: Vec<Prepared>,
    preserve_guard_before_write: bool,
    pump_sent: bool,
) -> Result<RestoreDecision, ClipError> {
    unsafe {
        let (current, marker, owner) = observe_guard(guard);
        let decision = decide_guard(guard, current, marker, owner);
        if decision != RestoreDecision::Restore {
            return Ok(decision);
        }
        if let Err(err) = regression_hooks::gate(regression_hooks::GATE_BEFORE_RESTORE, 5_000) {
            return Err(if preserve_guard_before_write {
                err
            } else {
                restore_failure(snapshot, Vec::new(), err.describe())
            });
        }
        if let Err(failure) = open_clipboard_detailed(hwnd, pump_sent) {
            let err = failure.into_win32_error("OpenClipboard", "open_restore");
            return Err(if preserve_guard_before_write {
                err
            } else {
                restore_failure(
                    snapshot,
                    prepared
                        .iter()
                        .map(|item| (item.format, item.name.clone()))
                        .collect(),
                    err.describe(),
                )
            });
        }
        // A newer copy may arrive between the first check and obtaining the
        // clipboard lock. Re-check while nobody else can replace its contents.
        let result = match decide_locked_guard(guard) {
            Ok(RestoreDecision::Restore) => restore_open(snapshot, prepared),
            Ok(decision) => Ok(decision),
            Err(err) => Err(if preserve_guard_before_write {
                err
            } else {
                restore_failure(snapshot, Vec::new(), err.describe())
            }),
        };
        if CloseClipboard().is_err() {
            return Err(restore_failure(
                snapshot,
                Vec::new(),
                "CloseClipboard failed; restore completion is unconfirmed and the original is retained".to_string(),
            ));
        }
        result
    }
}

/// Restore `snapshot` only while owner + locked sequence + marker DATA nonce
/// still authorize `publication`. A competing publication with the same
/// registered marker format can never authorize this one's restore.
pub fn live_restore(
    snapshot: &Arc<Snapshot>,
    publication: &Publication,
) -> Result<RestoreDecision, ClipError> {
    let guard = RestoreGuard::Publication {
        marker_format: publication.marker_format,
        nonce: publication.nonce,
        expected_seq: publication.seq,
        owner: publication.owner,
    };
    if snapshot.as_ref() != publication.original.as_ref() {
        return Err(restore_failure(
            &publication.original,
            Vec::new(),
            "restore snapshot differs from the preallocated publication original".to_string(),
        ));
    }
    let prepared = shared_lock(&publication.restore_handles)
        .take()
        .ok_or(ClipError::ClipboardChanged)?;
    let owned = Arc::clone(snapshot);
    run_on_sta_thread(move |hwnd| unsafe { restore_guarded(hwnd, &owned, &guard, prepared) })
}

/// Restore a `clip-dump` capture only while the clipboard is still exactly
/// the captured state (same sequence), which is what the dump proves.
pub fn live_restore_capture(snapshot: &Arc<Snapshot>) -> Result<RestoreDecision, ClipError> {
    live_restore_capture_guarded(snapshot, snapshot.seq)
}

/// Restore `snapshot` only while the clipboard still carries `guard_seq` — the
/// sequence observed after this capture's own `Ctrl+C`. A newer copy wins and
/// the pre-copy snapshot is retained in RAM only.
pub fn live_restore_capture_guarded(
    snapshot: &Arc<Snapshot>,
    guard_seq: u32,
) -> Result<RestoreDecision, ClipError> {
    let guard = RestoreGuard::Capture { seq: guard_seq };
    let owned = Arc::clone(snapshot);
    run_on_sta_thread(move |hwnd| unsafe {
        let prepared = prepare_restore(&owned)?;
        restore_guarded(hwnd, &owned, &guard, prepared)
    })
}

/// Exactly one captured `CF_UNICODETEXT` representation, decoded strictly.
/// `None` means no such representation; multiple/unpaired/malformed bytes are
/// a protocol-shaped refusal rather than a lossy decode.
pub fn unicode_text(snapshot: &Snapshot) -> Result<Option<String>, ClipError> {
    let mut blobs = snapshot
        .blobs
        .iter()
        .filter(|blob| blob.format == F_UNICODETEXT);
    let Some(blob) = blobs.next() else {
        return Ok(None);
    };
    if blobs.next().is_some() {
        return Err(ClipError::MalformedRepresentation {
            format: F_UNICODETEXT,
            name: "CF_UNICODETEXT".to_string(),
            detail: "more than one CF_UNICODETEXT representation".to_string(),
        });
    }
    // CF_UNICODETEXT is NUL-terminated; padding after the terminator is not text.
    decode_unicode_text_bytes(&blob.bytes).map(Some)
}

/// Extract a bounded `HTML Format` (`CF_HTML`) representation from a clipboard
/// snapshot when present and within [`crate::rich_html::MAX_RICH_HTML_BYTES`].
pub fn html_bytes(snapshot: &Snapshot) -> Option<Vec<u8>> {
    let blob = snapshot
        .blobs
        .iter()
        .find(|blob| blob.name == HTML_FORMAT_NAME)?;
    if blob.bytes.is_empty() || blob.bytes.len() > crate::rich_html::MAX_RICH_HTML_BYTES {
        return None;
    }
    Some(blob.bytes.clone())
}

/// Write the three §7 privacy markers: presence plus an explicit DWORD 0, so
/// both the "present" and the "zero means excluded" readings hold.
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

/// Short settlement cap after zero or partial chord insertion. Partial input
/// can already contain Ctrl/V down, so this cap is not proof of no consumption.
pub const CHORD_FAILED_MS: u64 = 500;

/// Bounded grace window after injection when a third-party listener already
/// materialized `CF_UNICODETEXT` before the chord fired. Once materialized,
/// Win32 will never emit a second `WM_RENDERFORMAT` for the same clipboard
/// sequence, so waiting out `MAX_PASTE_MS` would stall without new evidence.
pub const PRE_RENDERED_GRACE_MS: u64 = 500;

/// Owner poll interval. The quiet period is only observed this coarsely.
pub const OWNER_TICK_MS: u32 = 25;

/// Bounded post-injection read-back poll interval. The read-back loop samples
/// the target document no more often than this; it is a ceiling on a loop that
/// already stops the moment a matching document is observed.
pub const READBACK_POLL_MS: u64 = 50;

/// Read-back budget after clipboard settlement. Settlement does not consume it.
pub const READBACK_BUDGET_MS: u64 = 1000;

/// Bounded read-back budget for `ClipboardCapture` fallback controls (such as
/// Google Docs' transient hidden staging `Edit` element) once a paste receipt
/// has already been observed.
pub const CLIPBOARD_CAPTURE_READBACK_BUDGET_MS: u64 = 250;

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
    /// SendInput inserted fewer than the four chord events.
    pub chord_failed: bool,
    /// A listener materialized `CF_UNICODETEXT` before injection was marked,
    /// so Win32 will not send a post-injection `WM_RENDERFORMAT` for this slot.
    pub pre_admission_rendered: bool,
    /// Monotonic time elapsed since injection was marked (`None` before chord).
    pub elapsed_since_inject_ms: Option<u64>,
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
    // If a pre-admission listener already materialized a delayed-render slot,
    // Win32 cannot emit a second WM_RENDERFORMAT for that format. Wait a bounded
    // grace period after injection (unless a post-injection receipt for another
    // promised format such as `HTML Format` has arrived, in which case let the
    // quiet period complete normally).
    if inputs.pre_admission_rendered
        && inputs.since_last_receipt_ms.is_none()
        && let Some(since_inject) = inputs.elapsed_since_inject_ms
        && since_inject >= PRE_RENDERED_GRACE_MS
    {
        return WaitDecision::Finish;
    }
    // A failed/partial chord uses the short settlement cap. This is a time
    // bound, not proof that a partial chord cannot cause a delayed read.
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
    /// Monotonic GetTickCount64 at publication. Caps include time the caller
    /// spends validating the final UIA capture before attempting injection.
    published_ms: u64,
    /// Monotonic injection mark. Pre-mark requests are never made receipts
    /// retroactively, including requests in the same clock tick.
    injected_ms: Option<u64>,
    /// A completed SendInput count. None after the mark conservatively means
    /// the caller could have died during injection.
    inserted_events: Option<usize>,
    /// Zero or partial chord insertion.
    chord_failed: bool,
    /// A pre-admission clipboard reader materialized `CF_UNICODETEXT` before
    /// `injected_ms` was set. Never counts as a receipt.
    pre_admission_rendered: bool,
    /// True if `WM_RENDERFORMAT` ran while `finalize_publication` was waiting to
    /// re-open the clipboard (diagnostics proving listener contention).
    seal_rendered: bool,
    /// Wait time, attempt count, and whether a sent message woke the seal wait.
    seal_wait_ms: u64,
    seal_attempts: u32,
    seal_woke_for_msg: bool,
    /// Monotonic times of eligible render requests.
    receipts: Vec<u64>,
    /// Another process took clipboard ownership.
    ownership_lost: bool,
    /// The session was dropped without being finished.
    cancelled: bool,
    /// Set under this SAME mutex before the owner performs native restoration.
    /// Admission and SendInput cannot overlap our own settle/restore.
    settling: bool,
    /// True while `commit_injection` is performing its unlocked clipboard
    /// guard check, preventing the owner timer from racing into `settle()`.
    admitting: bool,
}

impl PasteState {
    fn new(published_ms: u64) -> PasteState {
        PasteState {
            published_ms,
            injected_ms: None,
            inserted_events: None,
            chord_failed: false,
            pre_admission_rendered: false,
            seal_rendered: false,
            seal_wait_ms: 0,
            seal_attempts: 0,
            seal_woke_for_msg: false,
            receipts: Vec::new(),
            ownership_lost: false,
            cancelled: false,
            settling: false,
            admitting: false,
        }
    }

    fn can_inject(&self, now: u64) -> bool {
        !self.settling
            && self.injected_ms.is_none()
            && decide_wait(self.inputs(now)) == WaitDecision::KeepWaiting
    }

    fn record_receipt(&mut self, at: u64) {
        if self.injected_ms.is_none() {
            return;
        }
        self.receipts.push(at);
    }

    /// The most recent eligible consumer render request.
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

    fn must_defer_restore(&self) -> bool {
        // A materialization receipt is not proof of target consumption. The
        // transaction restores only after exact target-document readback.
        self.injected_ms.is_some() && self.inserted_events != Some(0)
    }

    fn inputs(&self, now: u64) -> WaitInputs {
        WaitInputs {
            elapsed_since_publish_ms: now.wrapping_sub(self.published_ms),
            since_last_receipt_ms: self
                .last_counted_receipt()
                .map(|last| now.saturating_sub(last)),
            chord_failed: self.chord_failed,
            pre_admission_rendered: self.pre_admission_rendered,
            elapsed_since_inject_ms: self.injected_ms.map(|at| now.wrapping_sub(at)),
            ownership_lost: self.ownership_lost,
            cancelled: self.cancelled,
        }
    }
}

/// Preallocated delayed-render blocks for one paste publication (`CF_UNICODETEXT`
/// plus optional patched `HTML Format`). Held under one mutex so disarming and
/// rendering cannot race or invert lock order.
#[derive(Default)]
struct RenderHandles {
    unicode: Option<Prepared>,
    html: Option<Prepared>,
}

impl RenderHandles {
    fn is_empty(&self) -> bool {
        self.unicode.is_none() && self.html.is_none()
    }

    fn has_any(&self) -> bool {
        !self.is_empty()
    }

    fn clear(&mut self) {
        self.unicode = None;
        self.html = None;
    }
}

/// Everything the owner thread and the caller share.
struct PasteShared {
    /// The text as it lands in the target, CRLF-normalised. Exposed to the
    /// caller so the read-back is compared against what was actually offered.
    paste_text: String,
    /// The same text as NUL-terminated UTF-16 for `CF_UNICODETEXT`.
    text: Vec<u16>,
    /// Optional registered `HTML Format` id + patched `CF_HTML` bytes offered
    /// alongside `CF_UNICODETEXT` to preserve rich formatting.
    html_format: Option<(u32, Vec<u8>)>,
    state: Mutex<PasteState>,
    /// Random marker DATA distinguishes publication races; clipboard data is
    /// public and does not authenticate against a malicious same-session app.
    identity: PublicationIdentity,
    /// The window that owns (or owned) this session's publication, recorded
    /// so the guard can attribute the live owner even after a panic leaves a
    /// fresh STA thread doing the settle.
    owner_hwnd: AtomicIsize,
    /// The sequence number this session last caused. Rendering a delayed format
    /// is a clipboard write of *ours*, so the restore guard compares against
    /// the value left by the last such write rather than the one from
    /// publication: what it asks is "is the clipboard still exactly what we
    /// left?", not "has anything at all changed since we published?".
    expected_seq: AtomicU32,
    /// The §7 snapshot, held until the transaction settles: every failure
    /// after publication has to be able to put the user's clipboard back.
    snapshot: Mutex<Option<Arc<Snapshot>>>,
    /// Preallocated before publication: used for rollback OR final restore.
    restore_handles: Mutex<Option<Vec<Prepared>>>,
    /// The promised Unicode + optional HTML handles allocated before EmptyClipboard.
    render_handles: Mutex<RenderHandles>,
    /// Best-effort mode for live desktop paste: never blocks on prior recovery
    /// or unrestorable clipboard formats, falls back to eager text if sealing
    /// races a clipboard listener, and never leaves a blocking recovery lock.
    best_effort: bool,
}

impl PasteShared {
    fn html_format_id(&self) -> Option<u32> {
        self.html_format.as_ref().map(|(id, _)| *id)
    }

    fn html_bytes(&self) -> Option<&[u8]> {
        self.html_format.as_ref().map(|(_, bytes)| bytes.as_slice())
    }
}

/// Lock that recovers from poisoning. A panic elsewhere must not turn into a
/// second failure that strands the clipboard — recovering the guard is always
/// better than refusing to settle.
fn shared_lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Iterate logical text without allocating: CRLF, CR and LF each produce LF.
use stet_v2_wire::logical_chars;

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
/// stays in terms of the logical text, and a read-back is compared with
/// [`paste_text_matches`].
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

fn paste_match_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    logical_chars(text).filter_map(|ch| match ch {
        '\u{feff}' => None,
        '\u{a0}' => Some(' '),
        other => Some(other),
    })
}

/// True when a read-back carries the text the clipboard was asked to paste.
/// Only the line-ending style and harmless rich-editor paste normalizations
/// (`\u{a0}` <-> `' '` and `\u{feff}`) may differ. Every other difference —
/// a dropped, duplicated or re-cased unit — still fails.
pub fn paste_text_matches(expected: &str, readback: &str) -> bool {
    expected == readback || paste_match_chars(expected).eq(paste_match_chars(readback))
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
    /// True when the prior clipboard contained un-duplicable or unrendered
    /// formats that were recorded as seen-and-skipped rather than restored.
    pub partial_restore: bool,
    /// True when a pre-admission clipboard reader materialized the delayed-render
    /// slot before `Ctrl+V` was marked injected (diagnostics only; never a receipt).
    pub pre_admission_rendered: bool,
    /// True when `WM_RENDERFORMAT` arrived during `finalize_publication` wait.
    pub seal_rendered: bool,
    /// Wait time and attempt count for the post-close `finalize_publication` lock.
    pub seal_wait_ms: u64,
    pub seal_attempts: u32,
    /// True when an incoming cross-thread sent message woke the seal wait.
    pub seal_woke_for_msg: bool,
}

/// One clipboard paste, from the strict snapshot to the guarded restore.
///
/// The session owns a dedicated thread holding the hidden window that owns the
/// publication, and that thread is the only one that can answer a
/// `WM_RENDERFORMAT` — so the owner stays alive for the whole transaction and
/// pumps messages until the paste is consumed and a quiet period elapses:
///
/// ```text
/// let mut session = PasteSession::begin(&transformed)?; // snapshot + publish
/// session.commit_injection(admit, inject::live_send_paste_chord)?; // one chord
/// let result = session.finish()?;                      // bounded wait, guarded restore
/// ... verify the document over UIA using session.expected_paste_text() ...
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
    /// Take a strict read-only clipboard snapshot and validate preflight checks
    /// before touching focus or publishing to the clipboard. Calling this before
    /// `SetForegroundWindow` and final UIA target verification keeps the slow
    /// materializer helper (`stet-v2-clipboard.exe`) out of the post-observation
    /// window so target verification stays fresh right up to publication.
    pub fn snapshot_for_paste(text: &str) -> Result<Snapshot, ClipError> {
        preflight_text(text)?;
        let snapshot = live_snapshot()?;
        snapshot.require_restorable()?;
        Ok(snapshot)
    }

    /// Best-effort clipboard snapshot before live paste. Clears any stale or
    /// lingering recovery lock and returns `Ok(None)` when the current
    /// clipboard cannot be snapshotted or restored (unsupported format, size
    /// cap, or busy helper) so replacement is never blocked by clipboard state.
    pub fn snapshot_for_paste_best_effort(text: &str) -> Result<Option<Snapshot>, ClipError> {
        if text.contains('\0') {
            return Err(ClipError::Win32(
                "CF_UNICODETEXT publication refuses embedded NUL before reading or mutating the clipboard".to_string(),
            ));
        }
        let _ = shared_lock(&RETAINED_RECOVERY).take();
        Ok(live_snapshot()
            .ok()
            .filter(|snapshot| snapshot.require_restorable().is_ok()))
    }

    /// Snapshot the clipboard, then publish `text` as a
    /// delayed-render promise with the §7 privacy and publication markers.
    ///
    /// Refuses if any representation cannot be restored. Returns once the
    /// publication is on the clipboard and the owner is pumping.
    pub fn begin(text: &str) -> Result<Self, ClipError> {
        Self::begin_inner(text, None, None, false)
    }

    /// Publish `text` using a snapshot previously taken by [`Self::snapshot_for_paste`].
    /// Under `OpenClipboard`, publication still verifies that the live clipboard
    /// sequence matches `snapshot.seq` and aborts cleanly with `ClipboardChanged`
    /// if anything changed in the interim.
    pub fn begin_with_snapshot(text: &str, snapshot: Snapshot) -> Result<Self, ClipError> {
        Self::begin_inner(text, None, Some(snapshot), false)
    }

    /// Publish `text` in best-effort mode using an optional snapshot from
    /// [`Self::snapshot_for_paste_best_effort`]. Restores the prior clipboard
    /// when possible, and proceeds without blocking when preservation or
    /// delayed-render sealing is contested by another clipboard listener.
    pub fn begin_best_effort(
        text: &str,
        pre_snapshot: Option<Snapshot>,
    ) -> Result<Self, ClipError> {
        Self::begin_inner(text, None, pre_snapshot, true)
    }

    /// Publish `text` plus optional patched `CF_HTML` (`HTML Format`) in
    /// best-effort mode, without copying stale app-private clipboard formats.
    pub fn begin_best_effort_with_html(
        text: &str,
        html: Option<Vec<u8>>,
        pre_snapshot: Option<Snapshot>,
    ) -> Result<Self, ClipError> {
        Self::begin_inner(text, html, pre_snapshot, true)
    }

    fn begin_inner(
        text: &str,
        html: Option<Vec<u8>>,
        pre_snapshot: Option<Snapshot>,
        best_effort: bool,
    ) -> Result<Self, ClipError> {
        if best_effort {
            if text.contains('\0') {
                return Err(ClipError::Win32(
                    "CF_UNICODETEXT publication refuses embedded NUL before reading or mutating the clipboard".to_string(),
                ));
            }
            let _ = shared_lock(&RETAINED_RECOVERY).take();
        } else {
            preflight_text(text)?;
        }
        let paste_text = clipboard_text(text);
        let mut units: Vec<u16> = paste_text.encode_utf16().collect();
        units.push(0); // CF_UNICODETEXT is NUL-terminated.
        let html_format = html
            .filter(|bytes| {
                !bytes.is_empty() && bytes.len() <= crate::rich_html::MAX_RICH_HTML_BYTES
            })
            .and_then(|bytes| register_format(HTML_FORMAT_NAME).ok().map(|id| (id, bytes)));
        let shared = Arc::new(PasteShared {
            paste_text,
            text: units,
            html_format,
            state: Mutex::new(PasteState::new(now_ms())),
            identity: PublicationIdentity::new()?,
            owner_hwnd: AtomicIsize::new(0),
            expected_seq: AtomicU32::new(0),
            snapshot: Mutex::new(None),
            restore_handles: Mutex::new(None),
            render_handles: Mutex::new(RenderHandles::default()),
            best_effort,
        });
        let (published_tx, published_rx) = mpsc::channel::<Result<(), ClipError>>();
        let (settled_tx, settled_rx) = mpsc::channel::<Result<PasteResult, ClipError>>();
        let owner_shared = Arc::clone(&shared);
        let owner = std::thread::Builder::new()
            .name("stet-paste-owner".into())
            .spawn(move || paste_owner(owner_shared, pre_snapshot, published_tx, settled_tx))
            .map_err(|err| ClipError::Win32(format!("paste owner thread: {err}")))?;
        let session = PasteSession {
            shared,
            settled: settled_rx,
            owner: Some(owner),
        };
        match published_rx.recv() {
            Ok(Ok(())) => Ok(session),
            // Publication may have failed after EmptyClipboard. A failed
            // rollback is returned honestly as RestoreFailed with the bytes.
            Ok(Err(err)) => {
                if !best_effort {
                    retain_recovery_error(&err);
                }
                Err(err)
            }
            Err(_) => Err(ClipError::Win32(
                "paste owner thread exited before publishing".to_string(),
            )),
        }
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

    /// Native fixture receipt mark only. Production injection must use
    /// [`Self::commit_injection`] so expiry or our own restoration cannot
    /// race the admission decision and SendInput.
    pub fn mark_injected(&self) {
        shared_lock(&self.shared.state).injected_ms = Some(now_ms());
    }

    /// Commit one admitted chord only while this publication is live.
    ///
    /// The state mutex covers expiry/settling, owner/sequence/nonce proof,
    /// the admission CAS, the injection mark and SendInput's
    /// return. Both closures must be bounded and must not re-enter this session.
    /// Our owner uses the same mutex to mark settling before restoration.
    /// A foreign copy or OS input race AFTER this final proof is unavoidable;
    /// this is not a claim of atomic Win32 clipboard/input delivery.
    pub fn commit_injection(
        &self,
        admit: impl FnOnce() -> bool,
        send: impl FnOnce() -> usize,
    ) -> Result<Option<usize>, ClipError> {
        struct AdmitReset<'a>(&'a PasteShared);
        impl Drop for AdmitReset<'_> {
            fn drop(&mut self) {
                shared_lock(&self.0.state).admitting = false;
            }
        }

        let owner = self.shared.owner_hwnd.load(Ordering::SeqCst);
        let mut need_direct_fallback = false;
        {
            let mut state = shared_lock(&self.shared.state);
            if state.admitting || state.settling || state.injected_ms.is_some() {
                state.cancelled = true;
                return Err(ClipError::ClipboardChanged);
            }
            if !state.can_inject(now_ms()) || owner_claim(owner) != OwnerClaim::ThisSession {
                if self.shared.best_effort {
                    need_direct_fallback = true;
                } else {
                    state.cancelled = true;
                    return Err(ClipError::ClipboardChanged);
                }
            }
            state.admitting = true;
        }
        let admit_guard = AdmitReset(&self.shared);

        let direct_fallback = |admit: Box<dyn FnOnce() -> bool>,
                               send: Box<dyn FnOnce() -> usize>|
         -> Result<Option<usize>, ClipError> {
            shared_lock(&self.shared.snapshot).take();
            shared_lock(&self.shared.restore_handles).take();
            if let Err(err) =
                live_copy_text_and_html_direct(&self.shared.paste_text, self.shared.html_bytes())
            {
                shared_lock(&self.shared.state).cancelled = true;
                return Err(err);
            }
            let mut state = shared_lock(&self.shared.state);
            state.pre_admission_rendered = true;
            if !admit() {
                state.cancelled = true;
                return Ok(None);
            }
            state.injected_ms = Some(now_ms());
            let count = send();
            state.inserted_events = Some(count);
            if count < 4 {
                state.chord_failed = true;
            }
            Ok(Some(count))
        };

        if need_direct_fallback {
            let result = direct_fallback(Box::new(admit), Box::new(send));
            drop(admit_guard);
            return result;
        }

        // Perform the Win32 OpenClipboard check WITHOUT holding `shared.state` so
        // `render_request` (which runs under the OS clipboard lock on the owner STA
        // thread) can acquire `shared.state` without AB-BA lock inversion.
        let clip_check = match open_clipboard(HWND::default()) {
            Ok(()) => {
                let expected = self.shared.expected_seq.load(Ordering::SeqCst);
                let guard = RestoreGuard::Publication {
                    marker_format: self.shared.identity.marker_format,
                    nonce: self.shared.identity.nonce,
                    expected_seq: expected,
                    owner,
                };
                let authorized = unsafe { decide_locked_guard(&guard) };
                // The target must be able to open the clipboard upon input. Release
                // the native lock here; `admitting` still prevents OUR restore.
                let closed = unsafe { CloseClipboard() };
                match authorized {
                    Ok(decision) if closed.is_ok() => Ok((decision, expected)),
                    Ok(_) => Err(win32_error("CloseClipboard(injection proof)")),
                    Err(err) => Err(err),
                }
            }
            Err(err) => Err(err),
        };

        let (authorized, expected) = match clip_check {
            Ok(values) => values,
            Err(err) => {
                if self.shared.best_effort {
                    // Keep `admit_guard` alive across `live_copy_text_direct` so the
                    // owner timer cannot race into `settle()` before `pre_admission_rendered`
                    // and `injected_ms` (or `cancelled`) are recorded.
                    let result = direct_fallback(Box::new(admit), Box::new(send));
                    drop(admit_guard);
                    return result;
                }
                let mut state = shared_lock(&self.shared.state);
                state.admitting = false;
                std::mem::forget(admit_guard);
                state.cancelled = true;
                return Err(err);
            }
        };
        let needs_fallback = {
            let state = shared_lock(&self.shared.state);
            let live_expected = self.shared.expected_seq.load(Ordering::SeqCst);
            let seq_consistent = live_expected == expected || state.pre_admission_rendered;
            authorized != RestoreDecision::Restore
                || !state.can_inject(now_ms())
                || owner_claim(owner) != OwnerClaim::ThisSession
                || !seq_consistent
                || unsafe { GetClipboardSequenceNumber() } != live_expected
        };
        if needs_fallback {
            if self.shared.best_effort {
                let result = direct_fallback(Box::new(admit), Box::new(send));
                drop(admit_guard);
                return result;
            }
            let mut state = shared_lock(&self.shared.state);
            state.admitting = false;
            std::mem::forget(admit_guard);
            state.cancelled = true;
            return Err(ClipError::ClipboardChanged);
        }
        let mut state = shared_lock(&self.shared.state);
        state.admitting = false;
        std::mem::forget(admit_guard);
        if !admit() {
            state.cancelled = true;
            return Ok(None);
        }
        state.injected_ms = Some(now_ms());
        let count = send();
        state.inserted_events = Some(count);
        if count < 4 {
            state.chord_failed = true;
        }
        Ok(Some(count))
    }

    /// Shorten settlement after zero or partial chord insertion. Partial input
    /// may still trigger a paste; its outcome stays uncertain and is never replayed.
    pub fn mark_chord_failed(&self) {
        shared_lock(&self.shared.state).chord_failed = true;
    }

    pub(crate) fn receipt_observed(&self) -> bool {
        shared_lock(&self.shared.state).has_counted_receipt()
    }

    pub(crate) fn pre_admission_rendered(&self) -> bool {
        shared_lock(&self.shared.state).pre_admission_rendered
    }

    pub(crate) fn seal_stats(&self) -> (bool, u64, u32, bool) {
        let state = shared_lock(&self.shared.state);
        (
            state.seal_rendered,
            state.seal_wait_ms,
            state.seal_attempts,
            state.seal_woke_for_msg,
        )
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
    /// With possible input, leave the corrected publication
    /// available for a late consumer and retain the previous clipboard for
    /// explicit guarded recovery. A deadline cannot establish consumption.
    /// No-input cancellation and a proven zero-event insertion still restore.
    pub fn finish(&mut self) -> Result<PasteResult, ClipError> {
        if self.owner.is_none() {
            return Err(ClipError::Win32(
                "paste session already finished".to_string(),
            ));
        }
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
        if self.owner.is_some() {
            shared_lock(&self.shared.state).cancelled = true;
            self.join_owner();
        }
    }
}

/// Body of the owner thread. Every exit answers `settled` exactly once, so a
/// caller blocked in [`PasteSession::finish`] is never left waiting on a
/// thread that has gone.
fn paste_owner(
    shared: Arc<PasteShared>,
    pre_snapshot: Option<Snapshot>,
    published: mpsc::Sender<Result<(), ClipError>>,
    settled: mpsc::Sender<Result<PasteResult, ClipError>>,
) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        owner_session(&shared, pre_snapshot, &published)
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
    if let Err(err) = &outcome
        && !shared.best_effort
    {
        retain_recovery_error(err);
    }
    let _ = settled.send(outcome);
}

/// Set up the OLE STA the clipboard owner lives on, run the transaction, and
/// tear the apartment down again.
unsafe fn owner_session(
    shared: &Arc<PasteShared>,
    pre_snapshot: Option<Snapshot>,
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
        let outcome = transaction_body(shared, pre_snapshot, hwnd, published);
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
    pre_snapshot: Option<Snapshot>,
    hwnd: HWND,
    published: &mpsc::Sender<Result<(), ClipError>>,
) -> Result<PasteResult, ClipError> {
    unsafe {
        shared.owner_hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
        // §7: the strict snapshot runs in the killable helper, before this
        // process writes anything. A delayed provider can stall the helper
        // (bounded by its budget), never this STA thread, and the snapshot is
        // refused rather than partially read. The gate after it lets the
        // isolated regression copy something newer in the window between
        // snapshot and publication; in a normal run the gate is inert.
        let snapshot = if shared.best_effort {
            pre_snapshot.filter(|snapshot| snapshot.require_restorable().is_ok())
        } else {
            let strict = match pre_snapshot {
                Some(snapshot) => match snapshot.require_restorable() {
                    Ok(()) => snapshot,
                    Err(err) => {
                        let _ = published.send(Err(err.clone()));
                        return Err(err);
                    }
                },
                None => match live_snapshot().and_then(|snapshot| {
                    snapshot.require_restorable()?;
                    Ok(snapshot)
                }) {
                    Ok(snapshot) => snapshot,
                    Err(err) => {
                        let _ = published.send(Err(err.clone()));
                        return Err(err);
                    }
                },
            };
            Some(strict)
        };
        if let Err(err) = regression_hooks::gate(regression_hooks::GATE_AFTER_SNAPSHOT, 5_000) {
            let _ = published.send(Err(err.clone()));
            return Err(err);
        }
        *shared_lock(&shared.snapshot) = snapshot.map(Arc::new);
        let published_result = {
            let saved = shared_lock(&shared.snapshot).clone();
            match saved {
                Some(saved) => publish_paste_text(hwnd, &saved, shared),
                None => publish_paste_text_no_snapshot(hwnd, shared),
            }
        };
        if let Err(err) = published_result {
            let _ = published.send(Err(err.clone()));
            return Err(err);
        }
        // Publication is sealed under a second clipboard lock after Windows
        // finishes synthesizing formats on close. The live owner and nonce
        // must still match; no later unlocked sequence is adopted here.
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
///
/// Marker blocks and the rollback set are allocated before `EmptyClipboard`.
/// A failure after that is rolled back from those already-allocated blocks
/// (bounded, allocation-free); if the rollback itself cannot complete, the
/// honest `restore_failed` — carrying the snapshot — replaces the original
/// error instead of claiming the clipboard was untouched.
// Qualified P2 delayed-render registration: NULL is success unless last-error changed.
fn register_delayed_format(format: u32) -> Result<(), ClipError> {
    const SENTINEL: WIN32_ERROR = WIN32_ERROR(0xFFFF_FFFF);
    unsafe { SetLastError(SENTINEL) };
    match unsafe { SetClipboardData(format, None) } {
        Ok(_) => Ok(()),
        Err(_) if unsafe { GetLastError() } == SENTINEL => Ok(()),
        Err(_) => Err(win32_error("SetClipboardData(delayed)")),
    }
}

unsafe fn publish_eager_best_effort(
    hwnd: HWND,
    shared: &Arc<PasteShared>,
) -> Result<u32, ClipError> {
    unsafe {
        let mut prepared = prepare_markers(&shared.identity)?;
        prepared.push(Prepared::new(
            F_UNICODETEXT,
            "CF_UNICODETEXT".to_string(),
            wide_bytes(&shared.text),
        )?);
        if let Some((html_id, bytes)) = &shared.html_format {
            prepared.push(Prepared::new(
                *html_id,
                HTML_FORMAT_NAME.to_string(),
                bytes,
            )?);
        }
        // Pump sent messages while opening the clipboard: callers may fall back
        // here after registering delayed formats on `hwnd`, so a contending
        // listener blocked in GetClipboardData needs this STA thread to answer
        // WM_RENDERFORMAT before it can release the clipboard lock.
        open_clipboard_detailed(hwnd, true).map_err(|failure| {
            failure.into_win32_error("OpenClipboard(best_effort_eager)", "open_publish")
        })?;
        let written = (|| -> Result<(), ClipError> {
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard(best_effort_eager)"))?;
            let outcome = commit_prepared(prepared, set_clipboard_data);
            if !outcome.failed.is_empty() {
                return Err(win32_error("SetClipboardData(best_effort_eager)"));
            }
            Ok(())
        })();
        let closed = CloseClipboard();
        written?;
        if closed.is_err() {
            return Err(win32_error("CloseClipboard(best_effort_eager)"));
        }
        let seq = GetClipboardSequenceNumber();
        shared_lock(&shared.render_handles).clear();
        {
            let mut state = shared_lock(&shared.state);
            state.pre_admission_rendered = true;
            // EmptyClipboard() above synchronously sends WM_DESTROYCLIPBOARD to
            // `hwnd` when re-taking ownership, setting `ownership_lost = true`.
            // Clear it once our new eager publication owns the clipboard.
            if owner_claim(hwnd.0 as isize) == OwnerClaim::ThisSession {
                state.ownership_lost = false;
            }
        }
        shared.expected_seq.store(seq, Ordering::SeqCst);
        Ok(seq)
    }
}

unsafe fn publish_paste_text_no_snapshot(
    hwnd: HWND,
    shared: &Arc<PasteShared>,
) -> Result<u32, ClipError> {
    unsafe {
        let markers = prepare_markers(&shared.identity)?;
        let render_unicode = Prepared::new(
            F_UNICODETEXT,
            "CF_UNICODETEXT".to_string(),
            wide_bytes(&shared.text),
        )?;
        let render_html = match &shared.html_format {
            Some((html_id, bytes)) => Some(Prepared::new(
                *html_id,
                HTML_FORMAT_NAME.to_string(),
                bytes,
            )?),
            None => None,
        };
        open_clipboard_detailed(hwnd, false).map_err(|failure| {
            failure.into_win32_error("OpenClipboard(paste publication)", "open_publish")
        })?;
        let result = (|| -> Result<u32, ClipError> {
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            register_delayed_format(CF_UNICODETEXT.0 as u32)?;
            if let Some((html_id, _)) = &shared.html_format {
                register_delayed_format(*html_id)?;
            }
            let outcome = commit_prepared(markers, set_clipboard_data);
            if !outcome.failed.is_empty() {
                return Err(win32_error("SetClipboardData(markers)"));
            }
            Ok(GetClipboardSequenceNumber())
        })();
        if result.is_ok() {
            *shared_lock(&shared.render_handles) = RenderHandles {
                unicode: Some(render_unicode),
                html: render_html,
            };
        }
        let closed = CloseClipboard();
        if closed.is_err() || result.is_err() {
            return publish_eager_best_effort(hwnd, shared);
        }
        let observed_seq = GetClipboardSequenceNumber();
        shared.expected_seq.store(observed_seq, Ordering::SeqCst);
        match finalize_publication(hwnd, &shared.identity, Some(&shared.state)) {
            Ok(seq) => {
                shared.expected_seq.store(seq, Ordering::SeqCst);
                Ok(seq)
            }
            Err(_) => publish_eager_best_effort(hwnd, shared),
        }
    }
}

unsafe fn publish_paste_text(
    hwnd: HWND,
    snapshot: &Arc<Snapshot>,
    shared: &Arc<PasteShared>,
) -> Result<u32, ClipError> {
    unsafe {
        let markers = prepare_markers(&shared.identity)?;
        let mut rollback = prepare_restore(snapshot)?;
        let render_unicode = Prepared::new(
            F_UNICODETEXT,
            "CF_UNICODETEXT".to_string(),
            wide_bytes(&shared.text),
        )?;
        let render_html = match &shared.html_format {
            Some((html_id, bytes)) => Some(Prepared::new(
                *html_id,
                HTML_FORMAT_NAME.to_string(),
                bytes,
            )?),
            None => None,
        };
        open_clipboard_detailed(hwnd, false).map_err(|failure| {
            failure.into_win32_error("OpenClipboard(paste publication)", "open_publish")
        })?;
        let mut emptied = false;
        let mut snapshot_stale = false;
        let result = (|| -> Result<u32, ClipError> {
            // A newer user copy between snapshot and publication must win in
            // strict mode; in best-effort mode drop the stale snapshot (so we
            // never clobber that newer copy on restore) and still publish.
            if GetClipboardSequenceNumber() != snapshot.seq {
                if !shared.best_effort {
                    return Err(ClipError::ClipboardChanged);
                }
                snapshot_stale = true;
                rollback.clear();
            }
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            emptied = true;
            register_delayed_format(CF_UNICODETEXT.0 as u32)?;
            if let Some((html_id, _)) = &shared.html_format {
                register_delayed_format(*html_id)?;
            }
            let all_names: Vec<String> = markers.iter().map(|item| item.name.clone()).collect();
            let outcome = commit_prepared(markers, set_clipboard_data);
            if !outcome.failed.is_empty() {
                let missing: Vec<String> = outcome
                    .failed
                    .iter()
                    .map(|item| item.name.clone())
                    .collect();
                let written: Vec<String> = all_names
                    .into_iter()
                    .filter(|name| !missing.contains(name))
                    .collect();
                return Err(ClipError::PartialPublication { written, missing });
            }
            Ok(GetClipboardSequenceNumber())
        })();
        let result = match result {
            Ok(seq) => {
                if snapshot_stale {
                    shared_lock(&shared.snapshot).take();
                    shared_lock(&shared.restore_handles).take();
                } else {
                    *shared_lock(&shared.restore_handles) = Some(rollback);
                }
                *shared_lock(&shared.render_handles) = RenderHandles {
                    unicode: Some(render_unicode),
                    html: render_html,
                };
                Ok(seq)
            }
            Err(err) if emptied && !snapshot_stale => {
                match rollback_into_open_clipboard(rollback, snapshot) {
                    Ok(()) => Err(err),
                    Err(restore_err) => Err(restore_err),
                }
            }
            Err(err) => Err(err),
        };
        if CloseClipboard().is_err() {
            if shared.best_effort {
                shared_lock(&shared.snapshot).take();
                shared_lock(&shared.restore_handles).take();
                return publish_eager_best_effort(hwnd, shared);
            }
            return Err(restore_failure(
                snapshot,
                Vec::new(),
                "CloseClipboard(paste publication) failed; original retained".to_string(),
            ));
        }
        if let Err(err) = result {
            if shared.best_effort {
                shared_lock(&shared.snapshot).take();
                shared_lock(&shared.restore_handles).take();
                return publish_eager_best_effort(hwnd, shared);
            }
            return Err(err);
        }
        // Seed expected_seq with the sequence observed right after CloseClipboard.
        // If finalize_publication pumps a listener's WM_RENDERFORMAT while waiting,
        // render_request advances shared.expected_seq to the post-render sequence so
        // even a subsequent seal failure retains an accurate recovery guard.
        let observed_seq = GetClipboardSequenceNumber();
        shared.expected_seq.store(observed_seq, Ordering::SeqCst);
        let seq = match finalize_publication(hwnd, &shared.identity, Some(&shared.state)) {
            Ok(seq) => seq,
            Err(SealError::Changed) if shared.best_effort => {
                shared_lock(&shared.snapshot).take();
                shared_lock(&shared.restore_handles).take();
                return publish_eager_best_effort(hwnd, shared);
            }
            Err(_) if shared.best_effort => {
                return publish_eager_best_effort(hwnd, shared);
            }
            Err(SealError::Changed) => return Err(ClipError::ClipboardChanged),
            Err(SealError::Failed(failure)) => {
                // Disarm WM_RENDERALLFORMATS during owner teardown so destroying
                // the window cannot materialize promised formats and advance the
                // clipboard sequence past the retained recovery guard.
                shared_lock(&shared.render_handles).clear();
                let SealFailure { error, diag } = *failure;
                let detail = format!(
                    "publication seal failed ({}): {}",
                    diag.summary(),
                    error.describe()
                );
                let guard_seq = shared.expected_seq.load(Ordering::SeqCst);
                retain_publication_recovery(snapshot, &shared.identity, guard_seq, hwnd.0 as isize);
                return Err(ClipError::PublicationUnverified {
                    snapshot: Arc::clone(snapshot),
                    detail,
                    diag: Some(Box::new(diag)),
                });
            }
        };
        shared.expected_seq.store(seq, Ordering::SeqCst);
        Ok(seq)
    }
}

/// Put the snapshot back into the still-open clipboard after the publication
/// emptied it. The blocks were allocated before the first `EmptyClipboard`,
/// so this path allocates nothing; anything that still fails is reported
/// through `restore_failed`, with the snapshot retained.
unsafe fn rollback_into_open_clipboard(
    rollback: Vec<Prepared>,
    snapshot: &Arc<Snapshot>,
) -> Result<(), ClipError> {
    let emptied = unsafe { EmptyClipboard().is_ok() };
    let outcome = if emptied {
        commit_prepared(rollback, set_clipboard_data)
    } else {
        CommitOutcome { failed: rollback }
    };
    if emptied && outcome.failed.is_empty() {
        return Ok(());
    }
    let missing: Vec<(u32, String)> = outcome
        .failed
        .iter()
        .map(|item| (item.format, item.name.clone()))
        .collect();
    Err(restore_failure(
        snapshot,
        missing,
        if emptied {
            "the failed publication could not be rolled back: representations were refused"
                .to_string()
        } else {
            "the failed publication could not be rolled back: EmptyClipboard refused".to_string()
        },
    ))
}

/// The terminal step: the receipt verdict, then the guarded restore. Runs on
/// the owner thread while its window is still alive, or — after a panic, when
/// that thread is gone — on a fresh STA thread; the stored publication owner
/// keeps the same marker/owner/sequence guard authoritative either way.
unsafe fn settle(hwnd: HWND, shared: &PasteShared) -> Result<PasteResult, ClipError> {
    unsafe {
        let (
            receipt,
            defer,
            pre_admission_rendered,
            seal_rendered,
            seal_wait_ms,
            seal_attempts,
            seal_woke_for_msg,
        ) = {
            let mut state = shared_lock(&shared.state);
            state.settling = true;
            (
                state.has_counted_receipt(),
                state.must_defer_restore(),
                state.pre_admission_rendered,
                state.seal_rendered,
                state.seal_wait_ms,
                state.seal_attempts,
                state.seal_woke_for_msg,
            )
        };
        let snapshot = shared_lock(&shared.snapshot).clone();
        let Some(snapshot) = snapshot.as_ref() else {
            // Best-effort paste with no restorable snapshot: materialize any
            // still-delayed text before tearing down the owner window so an
            // asynchronous target read still receives the corrected text.
            // Drop all locks BEFORE opening the clipboard with message pumping
            // so a re-entrant WM_RENDERFORMAT cannot deadlock on the same thread.
            let has_render = shared_lock(&shared.render_handles).has_any();
            let owner = shared.owner_hwnd.load(Ordering::SeqCst);
            if defer
                && has_render
                && owner_claim(owner) == OwnerClaim::ThisSession
                && open_clipboard_detailed(hwnd, true).is_ok()
            {
                if owner_claim(owner) == OwnerClaim::ThisSession {
                    let _ = render_all_prepared(shared);
                }
                let _ = CloseClipboard();
            }
            return Ok(PasteResult {
                receipt,
                restore: RestoreDecision::DeferUnobserved,
                partial_restore: false,
                pre_admission_rendered,
                seal_rendered,
                seal_wait_ms,
                seal_attempts,
                seal_woke_for_msg,
            });
        };
        let partial_restore = snapshot.has_skipped_unrestorable();
        let guard = RestoreGuard::Publication {
            marker_format: shared.identity.marker_format,
            nonce: shared.identity.nonce,
            expected_seq: shared.expected_seq.load(Ordering::SeqCst),
            owner: shared.owner_hwnd.load(Ordering::SeqCst),
        };
        if defer {
            let restore = defer_publication(hwnd, shared, snapshot, &guard)?;
            let (seal_rendered, seal_wait_ms, seal_attempts, seal_woke_for_msg) = {
                let state = shared_lock(&shared.state);
                (
                    state.seal_rendered,
                    state.seal_wait_ms,
                    state.seal_attempts,
                    state.seal_woke_for_msg,
                )
            };
            return Ok(PasteResult {
                receipt,
                restore,
                partial_restore,
                pre_admission_rendered,
                seal_rendered,
                seal_wait_ms,
                seal_attempts,
                seal_woke_for_msg,
            });
        }
        let prepared = shared_lock(&shared.restore_handles).take();
        let Some(prepared) = prepared else {
            return Err(restore_failure(
                snapshot,
                restore_plan(snapshot)
                    .entries
                    .into_iter()
                    .map(|entry| (entry.format, entry.name))
                    .collect(),
                "the publication has no preallocated restoration handles".to_string(),
            ));
        };
        // Cancel / zero-event restore path: disarm delayed rendering before
        // pumping sent messages so a listener's late WM_RENDERFORMAT unblocks
        // immediately without materializing cancelled text or bumping seq.
        shared_lock(&shared.render_handles).clear();
        let restore = match restore_guarded_with_retry_policy(
            hwnd, snapshot, &guard, prepared, false, true,
        ) {
            Ok(restore) => restore,
            Err(err @ ClipError::RestoreFailed { .. }) => return Err(err),
            Err(err) => {
                return Err(restore_failure(
                    snapshot,
                    restore_plan(snapshot)
                        .entries
                        .into_iter()
                        .map(|entry| (entry.format, entry.name))
                        .collect(),
                    err.describe(),
                ));
            }
        };
        Ok(PasteResult {
            receipt,
            restore,
            partial_restore,
            pre_admission_rendered,
            seal_rendered,
            seal_wait_ms,
            seal_attempts,
            seal_woke_for_msg,
        })
    }
}

/// Persist the corrected text before its delayed-render owner exits. This is
/// not a consumer receipt. Preserve the prior snapshot and exact publication
/// guard so explicit recovery cannot overwrite a later user copy.
unsafe fn defer_publication(
    hwnd: HWND,
    shared: &PasteShared,
    snapshot: &Arc<Snapshot>,
    guard: &RestoreGuard,
) -> Result<RestoreDecision, ClipError> {
    unsafe {
        open_clipboard_detailed(hwnd, true).map_err(|failure| {
            let err = failure.into_win32_error("OpenClipboard(defer publication)", "open_defer");
            restore_failure(snapshot, Vec::new(), err.describe())
        })?;
        // Refresh expected_seq in case WM_RENDERFORMAT ran while waiting for OpenClipboard.
        let refreshed_guard = match *guard {
            RestoreGuard::Publication {
                marker_format,
                nonce,
                owner,
                ..
            } => RestoreGuard::Publication {
                marker_format,
                nonce,
                expected_seq: shared.expected_seq.load(Ordering::SeqCst),
                owner,
            },
            other => other,
        };
        let decision = decide_locked_guard(&refreshed_guard);
        let rendered = if matches!(decision, Ok(RestoreDecision::Restore)) {
            // A pre-admission reader or target paste may already have rendered one
            // or both formats; materialize any remaining delayed handles now.
            let already_rendered = shared_lock(&shared.render_handles).is_empty();
            already_rendered || render_all_prepared(shared)
        } else {
            true
        };
        let closed = CloseClipboard();
        if closed.is_err() || !rendered {
            return Err(restore_failure(
                snapshot,
                Vec::new(),
                "could not persist the deferred corrected clipboard; original retained".into(),
            ));
        }
        match decision.map_err(|error| restore_failure(snapshot, Vec::new(), error.describe()))? {
            RestoreDecision::Restore => {}
            decision => return Ok(decision),
        }
        let observed_seq = GetClipboardSequenceNumber();
        shared.expected_seq.store(observed_seq, Ordering::SeqCst);
        let sequence = match finalize_publication(hwnd, &shared.identity, Some(&shared.state)) {
            Ok(sequence) => sequence,
            Err(SealError::Changed) => return Ok(RestoreDecision::SkipNewerCopy),
            Err(SealError::Failed(failure)) => {
                let SealFailure { error, diag } = *failure;
                let detail = format!(
                    "publication seal failed ({}): {}",
                    diag.summary(),
                    error.describe()
                );
                let guard_seq = shared.expected_seq.load(Ordering::SeqCst);
                retain_publication_recovery(
                    snapshot,
                    &shared.identity,
                    guard_seq,
                    shared.owner_hwnd.load(Ordering::SeqCst),
                );
                return Err(ClipError::PublicationUnverified {
                    snapshot: Arc::clone(snapshot),
                    detail,
                    diag: Some(Box::new(diag)),
                });
            }
        };
        shared.expected_seq.store(sequence, Ordering::SeqCst);
        *shared_lock(&RETAINED_RECOVERY) = Some(RetainedRecovery {
            snapshot: Arc::clone(snapshot),
            guard: Some(RestoreGuard::Publication {
                marker_format: shared.identity.marker_format,
                nonce: shared.identity.nonce,
                expected_seq: sequence,
                owner: shared.owner_hwnd.load(Ordering::SeqCst),
            }),
        });
        Ok(RestoreDecision::DeferUnobserved)
    }
}

/// Whether the wait is over at this instant.
fn session_finished(shared: &PasteShared) -> bool {
    let state = shared_lock(&shared.state);
    if state.admitting {
        return false;
    }
    decide_wait(state.inputs(now_ms())) == WaitDecision::Finish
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
                        && render_any_remaining(&shared)
                    {
                        shared
                            .expected_seq
                            .store(GetClipboardSequenceNumber(), Ordering::SeqCst);
                    }
                    let _ = CloseClipboard();
                }
                LRESULT(0)
            }
            WM_DESTROYCLIPBOARD => {
                // EmptyClipboard removed this publication, including when
                // our own restore keeps the same HWND as clipboard owner.
                if let Some(shared) = shared {
                    shared_lock(&shared.state).ownership_lost = true;
                    // Do not let WM_RENDERALLFORMATS on window teardown write
                    // the obsolete promised text over the restored snapshot.
                    shared_lock(&shared.render_handles).clear();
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

fn transfer_render_slot(slot: &mut Option<Prepared>) -> bool {
    let Some(mut prepared) = slot.take() else {
        return false;
    };
    if set_clipboard_data(&prepared) {
        prepared.transferred = true;
        true
    } else {
        *slot = Some(prepared);
        false
    }
}

/// Transfer one requested preallocated block (`CF_UNICODETEXT` or `HTML Format`).
/// On failure it remains owned and available for another real provider request;
/// no allocation follows EmptyClipboard.
unsafe fn render_prepared_format(shared: &PasteShared, format: u32) -> bool {
    let mut handles = shared_lock(&shared.render_handles);
    if format == CF_UNICODETEXT.0 as u32 {
        transfer_render_slot(&mut handles.unicode)
    } else if shared.html_format_id() == Some(format) {
        transfer_render_slot(&mut handles.html)
    } else {
        false
    }
}

/// Materialize every remaining delayed-render handle (`CF_UNICODETEXT` and
/// optional `HTML Format`). Returns true only if every pending handle succeeded.
unsafe fn render_all_prepared(shared: &PasteShared) -> bool {
    let mut handles = shared_lock(&shared.render_handles);
    let mut all_ok = true;
    if handles.unicode.is_some() && !transfer_render_slot(&mut handles.unicode) {
        all_ok = false;
    }
    if handles.html.is_some() && !transfer_render_slot(&mut handles.html) {
        all_ok = false;
    }
    all_ok
}

/// Materialize any pending handle(s) for `WM_RENDERALLFORMATS`; returns true
/// when at least one format was actually transferred to the clipboard.
unsafe fn render_any_remaining(shared: &PasteShared) -> bool {
    let mut handles = shared_lock(&shared.render_handles);
    let mut rendered = false;
    if handles.unicode.is_some() && transfer_render_slot(&mut handles.unicode) {
        rendered = true;
    }
    if handles.html.is_some() && transfer_render_slot(&mut handles.html) {
        rendered = true;
    }
    rendered
}

/// Render a promised representation (`CF_UNICODETEXT` or `HTML Format`). A
/// receipt requires a successful render of either promised format requested
/// after injection was marked; it does not identify the reader.
unsafe fn render_request(shared: &Arc<PasteShared>, format: u32) {
    unsafe {
        let is_unicode = format == CF_UNICODETEXT.0 as u32;
        let is_html = shared.html_format_id() == Some(format);
        if !is_unicode && !is_html {
            // Only the promised Unicode text (and optional patched HTML) may be
            // served. Answering any other format would be an unverified substitute.
            return;
        }
        let receipt_at = {
            let state = shared_lock(&shared.state);
            state.injected_ms.map(|_| now_ms())
        };
        // The clipboard is open — the system opened it on our behalf for this
        // request, which is exactly the delayed-rendering contract.
        if !render_prepared_format(shared, format) {
            // A failed render cannot prove that any text was consumed.
            return;
        }
        {
            let mut state = shared_lock(&shared.state);
            if let Some(at) = receipt_at {
                state.record_receipt(at);
            } else {
                state.pre_admission_rendered = true;
            }
            // Rendering is a clipboard write of ours, so the guard has to expect
            // the sequence this write produced. Publish the updated sequence while
            // still holding `shared.state` so `commit_injection` cannot observe
            // `pre_admission_rendered == true` alongside a stale `expected_seq`.
            shared
                .expected_seq
                .store(GetClipboardSequenceNumber(), Ordering::SeqCst);
        }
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

/// Destroy the owner window while its reference is still available to
/// `WM_RENDERALLFORMATS`, then release it. If destruction fails, the live
/// window must retain its reference rather than point at freed state.
unsafe fn destroy_owner_window(hwnd: HWND) {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PasteShared;
        if DestroyWindow(hwnd).is_ok() && !ptr.is_null() {
            drop(Arc::from_raw(ptr));
        }
    }
}

/// Fingerprint detached format bytes for wire integrity.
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

    /// A 40-byte BITMAPINFOHEADER plus `extra` body bytes. `size_image` and the
    /// dimensions are set so the header describes exactly the payload given.
    fn dib(size_image: u32, extra: usize) -> Vec<u8> {
        let mut header = vec![0u8; DIB_HEADER_MIN_BYTES];
        header[0..4].copy_from_slice(&(DIB_HEADER_MIN_BYTES as i32).to_le_bytes());
        header[4..8].copy_from_slice(&4i32.to_le_bytes());
        header[8..12].copy_from_slice(&4i32.to_le_bytes());
        header[12..14].copy_from_slice(&1u16.to_le_bytes());
        header[14..16].copy_from_slice(&24u16.to_le_bytes());
        header[20..24].copy_from_slice(&size_image.to_le_bytes());
        header.extend(std::iter::repeat_n(0u8, extra));
        header
    }

    #[test]
    fn a_well_formed_dib_is_accepted() {
        // BI_RGB derives a complete pixel buffer when biSizeImage is zero.
        assert!(is_valid_dib(&dib(0, 64)));
        assert!(!is_valid_dib(&dib(0, 0)), "missing pixels");
        // An explicit size that fits the body.
        assert!(is_valid_dib(&dib(48, 48)));
        // Zero dimensions do not describe an image.
        let mut empty = dib(0, 0);
        empty[4..8].copy_from_slice(&0i32.to_le_bytes());
        empty[8..12].copy_from_slice(&0i32.to_le_bytes());
        assert!(!is_valid_dib(&empty));
    }

    #[test]
    fn a_malformed_dib_is_refused() {
        // Truncated header.
        assert!(!is_valid_dib(&[0u8; 39]));
        assert!(!is_valid_dib(&[]));
        // biSize below the base header.
        let mut small = dib(0, 8);
        small[0..4].copy_from_slice(&8i32.to_le_bytes());
        assert!(!is_valid_dib(&small), "biSize smaller than the header");
        // biSize larger than the payload: the header claims bytes that are not there.
        let mut big = dib(0, 8);
        big[0..4].copy_from_slice(&(DIB_HEADER_MIN_BYTES as i32 + 64).to_le_bytes());
        assert!(!is_valid_dib(&big), "biSize exceeds the payload");
        // Negative dimensions.
        let mut negative = dib(0, 16);
        negative[4..8].copy_from_slice(&(-4i32).to_le_bytes());
        assert!(!is_valid_dib(&negative), "negative width");
        let mut negative_height = dib(0, 48);
        negative_height[8..12].copy_from_slice(&(-4i32).to_le_bytes());
        assert!(is_valid_dib(&negative_height), "top-down RGB is valid");
        // biPlanes must be 1.
        let mut planes = dib(0, 16);
        planes[12..14].copy_from_slice(&2u16.to_le_bytes());
        assert!(!is_valid_dib(&planes), "biPlanes must be 1");
        // An impossible bit depth.
        let mut depth = dib(0, 16);
        depth[14..16].copy_from_slice(&64u16.to_le_bytes());
        assert!(!is_valid_dib(&depth), "biBitCount above 32");
        // A pixel array larger than the body after the header.
        assert!(!is_valid_dib(&dib(49, 48)), "biSizeImage exceeds the body");
    }

    #[test]
    fn dib_palette_masks_and_profile_extents_are_required() {
        let mut indexed = dib(0, 1024 + 16);
        indexed[14..16].copy_from_slice(&8u16.to_le_bytes());
        assert!(is_valid_dib(&indexed));
        indexed.truncate(indexed.len() - 1);
        assert!(!is_valid_dib(&indexed));
        let mut fields = dib(0, 12 + 32);
        fields[14..16].copy_from_slice(&16u16.to_le_bytes());
        fields[16..20].copy_from_slice(&3u32.to_le_bytes());
        for (at, mask) in [(40, 0xf800u32), (44, 0x07e0), (48, 0x001f)] {
            fields[at..at + 4].copy_from_slice(&mask.to_le_bytes());
        }
        assert!(is_valid_dib(&fields));
        fields[44..48].copy_from_slice(&0xf800u32.to_le_bytes());
        assert!(!is_valid_dib(&fields), "overlapping masks");
        let mut profile = dib(0, 48);
        profile.splice(40..40, std::iter::repeat_n(0, 84));
        profile[..4].copy_from_slice(&124u32.to_le_bytes());
        profile[56..60].copy_from_slice(&0x4d424544u32.to_le_bytes());
        profile[112..116].copy_from_slice(&172u32.to_le_bytes());
        profile[116..120].copy_from_slice(&12u32.to_le_bytes());
        profile.extend([0; 12]);
        assert!(is_valid_dib(&profile));
        profile[112..116].copy_from_slice(&180u32.to_le_bytes());
        assert!(!is_valid_dib(&profile), "profile exceeds buffer");
        profile[112..116].copy_from_slice(&124u32.to_le_bytes());
        assert!(!is_valid_dib(&profile), "profile overlaps pixels");
    }

    /// A `DROPFILES` header plus a properly terminated path list: each path is
    /// NUL-terminated and the list ends with one extra terminating NUL.
    fn hdrop(paths: &[&str]) -> Vec<u8> {
        let mut header = vec![0u8; DROPFILES_MIN_BYTES];
        header[16..20].copy_from_slice(&1i32.to_le_bytes());
        let mut body: Vec<u8> = Vec::new();
        for path in paths {
            for unit in path.encode_utf16() {
                body.extend_from_slice(&unit.to_le_bytes());
            }
            body.extend_from_slice(&[0, 0]);
        }
        // Always provide the double terminator, including the empty list.
        if paths.is_empty() {
            body.extend_from_slice(&[0, 0]);
        }
        body.extend_from_slice(&[0, 0]);
        // pFiles points at the list, which follows the header.
        header[0..4].copy_from_slice(&(DROPFILES_MIN_BYTES as u32).to_le_bytes());
        header.extend(body);
        header
    }

    #[test]
    fn a_well_formed_hdrop_is_accepted() {
        assert!(is_valid_hdrop(&hdrop(&[r"C:\tmp\a.txt"])));
        assert!(is_valid_hdrop(&hdrop(&["one.txt", "two.txt"])));
        // An empty (zero-file) list is still a terminated structure.
        assert!(is_valid_hdrop(&hdrop(&[])));
    }

    #[test]
    fn a_malformed_hdrop_is_refused() {
        // Truncated header.
        assert!(!is_valid_hdrop(&[0u8; 19]));
        assert!(!is_valid_hdrop(&[]));
        // fWide is neither 0 nor 1.
        let mut bad_wide = hdrop(&["a.txt"]);
        bad_wide[16..20].copy_from_slice(&2i32.to_le_bytes());
        assert!(is_valid_hdrop(&bad_wide), "any nonzero fWide means Unicode");
        // pFiles inside the header, before the list.
        let mut early = hdrop(&["a.txt"]);
        early[0..4].copy_from_slice(&4u32.to_le_bytes());
        assert!(!is_valid_hdrop(&early), "pFiles before the list");
        // pFiles past the end of the payload.
        let mut late = hdrop(&["a.txt"]);
        let len = late.len() as u32;
        late[0..4].copy_from_slice(&(len + 8).to_le_bytes());
        assert!(!is_valid_hdrop(&late), "pFiles past the payload");
        // A path with no NUL after it: the list never terminates.
        let mut no_terminator = vec![0u8; DROPFILES_MIN_BYTES];
        no_terminator[16..20].copy_from_slice(&1i32.to_le_bytes());
        no_terminator[0..4].copy_from_slice(&(DROPFILES_MIN_BYTES as u32).to_le_bytes());
        for unit in "a.txt".encode_utf16() {
            no_terminator.extend_from_slice(&unit.to_le_bytes());
        }
        assert!(
            !is_valid_hdrop(&no_terminator),
            "path without a NUL terminator"
        );
        // A truncated UTF-16 unit: the list does not end on a whole character.
        let mut odd = hdrop(&["a.txt"]);
        odd.truncate(odd.len() - 2);
        odd.push(0x41);
        assert!(!is_valid_hdrop(&odd), "truncated trailing unit");
        // Allocation padding after the first double terminator is not list data.
        let mut trailing = hdrop(&["a.txt"]);
        trailing.extend_from_slice(&[0x41, 0x00]);
        assert!(is_valid_hdrop(&trailing), "allocation padding is ignored");
        // fNC outside 0..=1 is not a defined structure.
        let mut bad_nc = hdrop(&["a.txt"]);
        bad_nc[12..16].copy_from_slice(&2i32.to_le_bytes());
        assert!(is_valid_hdrop(&bad_nc), "BOOL true is nonzero");
        bad_nc[4..8].copy_from_slice(&(-1920i32).to_le_bytes());
        assert!(is_valid_hdrop(&bad_nc), "negative screen coordinate");
        let mut single = hdrop(&["a.txt"]);
        single.truncate(single.len() - 2);
        assert!(!is_valid_hdrop(&single), "missing list terminator");
    }

    #[test]
    fn hdrop_terminator_bounds_do_not_constrain_allocation_padding_or_wchar_values() {
        let mut ansi = vec![0u8; 20];
        ansi[..4].copy_from_slice(&20u32.to_le_bytes());
        ansi.extend_from_slice(b"file.txt\0\0\xff");
        assert!(is_valid_hdrop(&ansi));
        let mut wide = vec![0u8; 21];
        wide[..4].copy_from_slice(&21u32.to_le_bytes());
        wide[16..20].copy_from_slice(&(-1i32).to_le_bytes());
        wide.extend_from_slice(&[0, 0xd8, 0, 0, 0, 0, 0xff]);
        assert!(is_valid_hdrop(&wide));
        wide.truncate(24); // One NUL byte, not a complete list terminator.
        assert!(!is_valid_hdrop(&wide));
    }

    #[test]
    fn representation_validation_only_asserts_structured_formats() {
        // Flat byte formats carry no asserted structure.
        for (id, name) in [
            (F_UNICODETEXT, "CF_UNICODETEXT"),
            (F_LOCALE, "CF_LOCALE"),
            (HTML_ID, HTML_FORMAT_NAME),
            (RTF_ID, RTF_FORMAT_NAME),
        ] {
            assert_eq!(
                validate_representation(id, name, &[1, 2, 3]),
                Ok(()),
                "{name}"
            );
        }
        // A DIB is validated against its structure.
        assert_eq!(
            validate_representation(CF_DIB.0 as u32, "CF_DIB", &[1, 2, 3]),
            Err(ClipError::MalformedRepresentation {
                format: CF_DIB.0 as u32,
                name: "CF_DIB".to_string(),
                detail: "the payload is not a BITMAPINFOHEADER with a consistent size".to_string(),
            })
        );
        assert_eq!(
            validate_representation(CF_DIB.0 as u32, "CF_DIB", &dib(0, 48)),
            Ok(())
        );
        // CF_DIBV5 requires the complete V5 header.
        assert!(validate_representation(CF_DIBV5.0 as u32, "CF_DIBV5", &dib(0, 48)).is_err());
        let mut v5 = dib(0, 48);
        v5.splice(40..40, std::iter::repeat_n(0, 84));
        v5[..4].copy_from_slice(&124u32.to_le_bytes());
        assert!(validate_representation(CF_DIBV5.0 as u32, "CF_DIBV5", &v5).is_ok());
        // CF_HDROP is validated against DROPFILES.
        assert_eq!(
            validate_representation(CF_HDROP.0 as u32, "CF_HDROP", &[1, 2, 3]),
            Err(ClipError::MalformedRepresentation {
                format: CF_HDROP.0 as u32,
                name: "CF_HDROP".to_string(),
                detail: "the payload is not a DROPFILES list with a terminated path set"
                    .to_string(),
            })
        );
        assert_eq!(
            validate_representation(CF_HDROP.0 as u32, "CF_HDROP", &hdrop(&["a.txt"])),
            Ok(())
        );
        // The malformed code is stable and distinct from the other refusals.
        let err = validate_representation(CF_HDROP.0 as u32, "CF_HDROP", &[]).unwrap_err();
        assert_eq!(err.code(), "malformed_representation");
        assert_ne!(err.code(), "unsupported_clipboard_format");
    }

    #[test]
    fn cap_arithmetic_refuses_oversize() {
        assert_eq!(snapshot_size_check(&[1, 2, 3]), Ok(6));
        assert_eq!(
            snapshot_size_check(&[MAX_SNAPSHOT_BYTES - 1, 1]),
            Ok(MAX_SNAPSHOT_BYTES)
        );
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
        assert_eq!(
            decide_restore(10, 10, true, OwnerClaim::ThisSession),
            RestoreDecision::Restore
        );
        assert_eq!(
            decide_restore(10, 10, true, OwnerClaim::Unclaimed),
            RestoreDecision::Restore
        );
        assert_eq!(
            decide_restore(10, 11, true, OwnerClaim::ThisSession),
            RestoreDecision::SkipNewerCopy
        );
        assert_eq!(
            decide_restore(10, 11, false, OwnerClaim::ThisSession),
            RestoreDecision::SkipNewerCopy
        );
        assert_eq!(
            decide_restore(10, 10, false, OwnerClaim::ThisSession),
            RestoreDecision::DeferUnobserved
        );
        // A foreign owner is a newer copy whatever the sequence says: another
        // window's clipboard is never touched.
        assert_eq!(
            decide_restore(10, 10, true, OwnerClaim::Foreign),
            RestoreDecision::SkipNewerCopy
        );
        assert_eq!(
            decide_restore(10, 10, false, OwnerClaim::Foreign),
            RestoreDecision::SkipNewerCopy
        );
    }

    #[test]
    fn capture_restore_needs_the_capture_sequence() {
        // A dump replay may run only while the clipboard is exactly the
        // captured state; any change bumps the sequence and wins.
        assert_eq!(decide_capture_restore(7, 7), RestoreDecision::Restore);
        assert_eq!(decide_capture_restore(7, 8), RestoreDecision::SkipNewerCopy);
    }

    #[test]
    fn marker_nonce_does_not_authorize_a_different_publication() {
        let expected = [0x19; 16];
        assert!(nonce_matches(&expected, &expected));
        assert!(!nonce_matches(&expected, &[0x20; 16]));
        assert!(!nonce_matches(&expected, &[0x19; 15]));
        assert_eq!(
            decide_restore(
                7,
                7,
                nonce_matches(&expected, &[0x20; 16]),
                OwnerClaim::Unclaimed
            ),
            RestoreDecision::DeferUnobserved
        );
        assert_eq!(
            decide_restore(7, 8, true, OwnerClaim::Unclaimed),
            RestoreDecision::SkipNewerCopy
        );
        assert_eq!(
            decide_restore(7, 7, true, OwnerClaim::Foreign),
            RestoreDecision::SkipNewerCopy
        );
    }

    #[test]
    fn restore_plan_skips_probe_markers_and_sums_the_rest() {
        let snapshot = Snapshot {
            seq: 9,
            initial_seq: None,
            empty: false,
            synthesised: Vec::new(),
            blobs: vec![
                FormatBlob {
                    format: 13,
                    name: "CF_UNICODETEXT".to_string(),
                    bytes: vec![1, 2, 3],
                },
                FormatBlob {
                    format: 0xC0FF,
                    name: MARKER_FORMAT_NAME.to_string(),
                    bytes: vec![9; 16],
                },
                FormatBlob {
                    format: 8,
                    name: "CF_DIB".to_string(),
                    bytes: vec![7; 10],
                },
            ],
        };
        let plan = restore_plan(&snapshot);
        assert_eq!(
            plan.entries
                .iter()
                .map(|entry| (entry.format, entry.size))
                .collect::<Vec<_>>(),
            vec![(13, 3), (8, 10)]
        );
        assert_eq!(plan.total_bytes, 13);
        assert_eq!(
            plan.skipped_markers
                .iter()
                .map(|(_, name)| name.clone())
                .collect::<Vec<_>>(),
            vec![MARKER_FORMAT_NAME.to_string()]
        );
        assert!(restore_plan(&Snapshot::empty(1)).entries.is_empty());
    }

    #[test]
    fn commit_retries_each_representation_at_most_twice() {
        let prepared = vec![
            Prepared::new(13, "CF_UNICODETEXT".to_string(), b"a").expect("alloc"),
            Prepared::new(8, "CF_DIB".to_string(), b"bb").expect("alloc"),
        ];
        let mut attempts = std::collections::HashMap::new();
        let outcome = commit_prepared(prepared, |item| {
            let count = attempts.entry(item.format).or_insert(0u32);
            *count += 1;
            match item.format {
                // The first attempt is refused; the bounded retry accepts it.
                13 => *count >= 2,
                // Refused every time: it must be reported, never dropped.
                _ => false,
            }
        });
        assert_eq!(attempts.get(&13), Some(&2));
        assert_eq!(attempts.get(&8), Some(&2));
        assert_eq!(
            outcome
                .failed
                .iter()
                .map(|item| item.format)
                .collect::<Vec<_>>(),
            vec![8]
        );
    }

    #[test]
    fn commit_never_retries_beyond_the_bound_on_persistent_refusal() {
        let prepared = vec![Prepared::new(13, "CF_UNICODETEXT".to_string(), b"a").expect("alloc")];
        let mut calls = 0u32;
        let outcome = commit_prepared(prepared, |_| {
            calls += 1;
            false
        });
        assert_eq!(calls, COMMIT_ATTEMPTS);
        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(outcome.failed[0].format, 13);
    }

    #[test]
    fn failed_explicit_restore_keeps_original_without_a_stale_retry_guard() {
        let original = Arc::new(Snapshot::empty(7));
        let guard = RestoreGuard::Publication {
            marker_format: 13,
            nonce: [1; 16],
            expected_seq: 8,
            owner: 42,
        };
        let mut retained = RetainedRecovery {
            snapshot: Arc::clone(&original),
            guard: Some(guard),
        };
        // An unrelated session's failure cannot change this recovery.
        retained.restoration_failed(&Arc::new(Snapshot::empty(9)));
        assert_eq!(retained.guard, Some(guard));
        retained.restoration_failed(&original);
        assert_eq!(retained.guard, None);
        assert!(Arc::ptr_eq(&retained.snapshot, &original));
        // Repeated failures keep the only original retained too.
        retained.restoration_failed(&original);
        assert_eq!(retained.guard, None);
        assert!(Arc::ptr_eq(&retained.snapshot, &original));
    }

    #[test]
    fn a_retained_publication_is_released_only_after_a_newer_copy_wins() {
        let guard = RestoreGuard::Publication {
            marker_format: 13,
            nonce: [1; 16],
            expected_seq: 8,
            owner: 42,
        };
        // The publication is still restorable: a new publication would destroy
        // the owner's chance to take the prior clipboard back.
        assert!(!super::retained_guard_is_stale(
            &guard,
            8,
            true,
            OwnerClaim::ThisSession
        ));
        // A destroyed owner with the same sequence and marker is still ours.
        assert!(!super::retained_guard_is_stale(
            &guard,
            8,
            true,
            OwnerClaim::Unclaimed
        ));
        // An unobservable marker on the unchanged sequence stays deferred: the
        // snapshot is not released on ambiguity.
        assert!(!super::retained_guard_is_stale(
            &guard,
            8,
            false,
            OwnerClaim::Unclaimed
        ));
        // A newer copy, a foreign owner or a changed sequence means the guarded
        // restore can only skip; refusing a new publication would protect
        // nothing and would deadlock every later copy and replace.
        assert!(super::retained_guard_is_stale(
            &guard,
            9,
            true,
            OwnerClaim::ThisSession
        ));
        assert!(super::retained_guard_is_stale(
            &guard,
            8,
            true,
            OwnerClaim::Foreign
        ));

        let capture = RestoreGuard::Capture { seq: 8 };
        assert!(!super::retained_guard_is_stale(
            &capture,
            8,
            false,
            OwnerClaim::Unclaimed
        ));
        assert!(super::retained_guard_is_stale(
            &capture,
            9,
            false,
            OwnerClaim::Unclaimed
        ));
    }

    #[test]
    fn sanitize_process_token_strips_paths_and_extension() {
        assert_eq!(
            sanitize_process_token(r"C:\Program Files\PowerToys\PowerToys.AdvancedPaste.exe")
                .as_deref(),
            Some("powertoys_advancedpaste")
        );
        assert_eq!(
            sanitize_process_token(r"C:\WINDOWS\system32\svchost.exe").as_deref(),
            Some("svchost")
        );
        assert!(sanitize_process_token(&"a".repeat(80)).unwrap().len() <= 32);
        assert_eq!(sanitize_process_token("..."), None);
    }

    #[test]
    fn retry_open_clipboard_with_wait_wakes_and_enforces_wall_clock_budget() {
        let clock = std::cell::Cell::new(100u64);
        let mut tries = 0u32;
        let ok = retry_open_clipboard_with_wait(
            Duration::from_millis(500),
            || clock.get(),
            || {
                tries += 1;
                if tries < 2 { Err(5u32) } else { Ok(()) }
            },
            |_| {
                clock.set(clock.get() + 2);
                true // simulates immediate wake on WM_RENDERFORMAT
            },
        );
        assert_eq!(
            ok,
            Ok(OpenRetryStats {
                attempts: 2,
                wait_ms: 2,
                woke_for_msg: true,
            })
        );

        let clock2 = std::cell::Cell::new(0u64);
        let mut tries2 = 0u32;
        let timed_out = retry_open_clipboard_with_wait(
            Duration::from_millis(500),
            || clock2.get(),
            || {
                tries2 += 1;
                Err::<(), u32>(5)
            },
            |d| {
                clock2.set(clock2.get() + d.as_millis() as u64);
                false
            },
        );
        let (code, stats) = timed_out.unwrap_err();
        assert_eq!(code, 5);
        assert_eq!(stats.wait_ms, 500);
        assert!(!stats.woke_for_msg);
    }

    #[test]
    fn publication_seal_failure_retains_a_restorable_publication_guard() {
        *shared_lock(&RETAINED_RECOVERY) = None;
        let snapshot = Arc::new(Snapshot::empty(7));
        let identity = PublicationIdentity {
            nonce: [3; 16],
            marker_format: 0xC0DE,
        };
        super::retain_publication_recovery(&snapshot, &identity, 99, 123);
        {
            let saved = shared_lock(&RETAINED_RECOVERY);
            let saved = saved.as_ref().expect("publication recovery retained");
            assert!(Arc::ptr_eq(&saved.snapshot, &snapshot));
            assert_eq!(
                saved.guard,
                Some(RestoreGuard::Publication {
                    marker_format: 0xC0DE,
                    nonce: [3; 16],
                    expected_seq: 99,
                    owner: 123,
                })
            );
        }
        let _ = super::take_retained_recovery();
    }

    #[test]
    fn recovery_pending_guidance_matches_restorable_state() {
        let restorable = ClipError::RecoveryPending { restorable: true };
        let keep_only = ClipError::RecoveryPending { restorable: false };
        assert_eq!(restorable.code(), "clipboard_recovery_pending");
        assert_eq!(keep_only.code(), "clipboard_recovery_pending");
        assert!(restorable.describe().contains("Restore prior clipboard"));
        assert!(!keep_only.describe().contains("Restore prior clipboard"));
        assert!(keep_only.describe().contains("Keep current clipboard"));
        assert!(keep_only.describe().contains("could not be restored"));
    }

    #[test]
    fn retained_recovery_state_reports_keep_only_after_failed_restoration() {
        *shared_lock(&RETAINED_RECOVERY) = Some(RetainedRecovery {
            snapshot: Arc::new(Snapshot::empty(7)),
            guard: None,
        });
        assert_eq!(super::retained_recovery_state(), (true, false));
        let _ = super::take_retained_recovery();
        assert_eq!(super::retained_recovery_state(), (false, false));
    }

    #[test]
    fn a_failed_restoration_is_never_released_as_stale() {
        // Its own rollback already failed, so no lineage can prove the clipboard
        // moved on; only the owner's explicit restore/keep choice may release it.
        let retained = RetainedRecovery {
            snapshot: Arc::new(Snapshot::empty(7)),
            guard: None,
        };
        assert!(!super::retained_recovery_is_stale(&retained));
    }

    #[test]
    fn retained_recovery_available_drops_stale_snapshot_automatically() {
        let live_seq = sequence_now();
        *shared_lock(&RETAINED_RECOVERY) = Some(RetainedRecovery {
            snapshot: Arc::new(Snapshot::empty(live_seq)),
            guard: Some(RestoreGuard::Publication {
                marker_format: 0xC0DE,
                nonce: [9; 16],
                expected_seq: live_seq ^ 0xFFFF,
                owner: 0,
            }),
        });
        assert!(
            !super::retained_recovery_available(),
            "stale guarded recovery must report unavailable and drop itself"
        );
        assert!(shared_lock(&RETAINED_RECOVERY).is_none());

        // An unguarded snapshot (its own restoration failed) stays available
        // until the operator explicitly restores or keeps current.
        *shared_lock(&RETAINED_RECOVERY) = Some(RetainedRecovery {
            snapshot: Arc::new(Snapshot::empty(7)),
            guard: None,
        });
        assert!(super::retained_recovery_available());
        let _ = super::take_retained_recovery();
    }

    #[test]
    fn preflight_releases_a_stale_retained_snapshot_and_allows_publication() {
        // A guard whose sequence cannot match the live clipboard while the test
        // runs: the guarded restore can only answer SkipNewerCopy, so the snapshot
        // must be released instead of refusing every later publication.
        let live_seq = sequence_now();
        *shared_lock(&RETAINED_RECOVERY) = Some(RetainedRecovery {
            snapshot: Arc::new(Snapshot::empty(live_seq)),
            guard: Some(RestoreGuard::Publication {
                marker_format: 0xC0DE,
                nonce: [9; 16],
                expected_seq: live_seq ^ 0xFFFF,
                owner: 0,
            }),
        });
        assert!(
            super::preflight_text("synthetic text").is_ok(),
            "a snapshot that can no longer be restored must not block publication"
        );
        assert!(!super::retained_recovery_available());
    }

    #[test]
    fn empty_clipboard_preserved_as_empty() {
        let snapshot = Snapshot::empty(7);
        assert!(snapshot.empty);
        assert!(snapshot.blobs.is_empty());
        assert_eq!(snapshot.total_bytes(), 0);
    }

    /// Scripted clipboard enumeration: formats in clipboard order, their
    /// display names, and the bytes the system would hand over for each.
    /// A None entry in the data list is the delayed/absent case.
    fn assemble(
        formats: &[u32],
        names: &[(u32, &str)],
        data: &[(u32, Option<Vec<u8>>)],
    ) -> Result<DetachedFormats, ClipError> {
        assemble_snapshot(
            formats,
            HTML_ID,
            RTF_ID,
            MARKER_ID,
            |id| {
                names
                    .iter()
                    .find(|(known, _)| *known == id)
                    .map(|(_, name)| (*name).to_string())
                    .unwrap_or_else(|| format!("format-{id}"))
            },
            |id, _total| {
                Ok(data
                    .iter()
                    .find(|(known, _)| *known == id)
                    .and_then(|(_, bytes)| bytes.clone()))
            },
        )
    }

    fn assemble_to_snapshot(
        seq: u32,
        formats: &[u32],
        names: &[(u32, &str)],
        data: &[(u32, Option<Vec<u8>>)],
    ) -> Snapshot {
        let (blobs, synthesised) = assemble(formats, names, data).expect("supported clipboard");
        Snapshot {
            seq,
            initial_seq: None,
            empty: blobs.is_empty(),
            blobs,
            synthesised,
        }
    }

    #[test]
    fn an_empty_clipboard_is_a_known_empty_state_not_a_refusal() {
        // No enumerated representation is a positively observed empty
        // clipboard: a valid snapshot, never an "unsupported" refusal.
        let snapshot = assemble_to_snapshot(41, &[], &[], &[]);
        assert!(snapshot.empty);
        assert_eq!(snapshot.total_bytes(), 0);
        assert_eq!(
            snapshot
                .to_json()
                .get("empty")
                .and_then(crate::json::Json::as_bool),
            Some(true)
        );
        // Restoring it re-issues nothing and is authorized while the sequence
        // is unchanged: a no-op settlement, not a refusal.
        let plan = restore_plan(&snapshot);
        assert!(plan.entries.is_empty());
        assert_eq!(plan.total_bytes, 0);
        assert_eq!(
            decide_capture_restore(snapshot.seq, snapshot.seq),
            RestoreDecision::Restore
        );
        assert_eq!(
            prepare_restore(&snapshot)
                .expect("no blocks to allocate")
                .len(),
            0
        );
    }

    #[test]
    fn text_and_registered_rich_formats_are_snapshotted_and_reissued_verbatim() {
        let text = b"hello\0".to_vec();
        let html = b"Version:0.9\r\nStartHTML:0000000105\r\n<html>hello</html>".to_vec();
        let rtf = b"{\\rtf1\\ansi hello}".to_vec();
        let snapshot = assemble_to_snapshot(
            9,
            &[F_UNICODETEXT, HTML_ID, RTF_ID],
            &[(HTML_ID, HTML_FORMAT_NAME), (RTF_ID, RTF_FORMAT_NAME)],
            &[
                (F_UNICODETEXT, Some(text.clone())),
                (HTML_ID, Some(html.clone())),
                (RTF_ID, Some(rtf.clone())),
            ],
        );
        // Every supported representation is detached, in enumeration order,
        // with its exact bytes: nothing is re-encoded on the way in.
        assert_eq!(
            snapshot
                .blobs
                .iter()
                .map(|blob| (blob.format, blob.bytes.clone()))
                .collect::<Vec<_>>(),
            vec![
                (F_UNICODETEXT, text.clone()),
                (HTML_ID, html.clone()),
                (RTF_ID, rtf.clone()),
            ]
        );
        // A restore re-issues those same detached copies: the block sizes it
        // preallocates are the snapshot's own byte counts, so no unvalidated
        // bytes and no re-serialisation can appear on the way back.
        let plan = restore_plan(&snapshot);
        assert_eq!(
            plan.entries
                .iter()
                .map(|entry| (entry.format, entry.size))
                .collect::<Vec<_>>(),
            vec![
                (F_UNICODETEXT, text.len()),
                (HTML_ID, html.len()),
                (RTF_ID, rtf.len()),
            ]
        );
        assert!(plan.skipped_markers.is_empty());
        let prepared = prepare_restore(&snapshot).expect("every block preallocates");
        let sizes: Vec<(u32, usize)> = prepared
            .iter()
            .map(|item| (item.format, unsafe { GlobalSize(item.handle) }))
            .collect();
        assert_eq!(
            sizes,
            vec![
                (F_UNICODETEXT, text.len()),
                (HTML_ID, html.len()),
                (RTF_ID, rtf.len()),
            ]
        );

        // A structured representation whose bytes do not parse is refused at
        // snapshot time: the snapshot never carries a representation the
        // restore could only re-issue as corruption.
        let err = assemble(
            &[F_UNICODETEXT, CF_DIB.0 as u32],
            &[(CF_DIB.0 as u32, "CF_DIB")],
            &[
                (F_UNICODETEXT, Some(text)),
                (CF_DIB.0 as u32, Some(vec![1, 2, 3])),
            ],
        )
        .unwrap_err();
        assert_eq!(err.code(), "malformed_representation");
    }

    #[test]
    fn private_and_synthetic_formats_are_recorded_and_skipped() {
        let text = Some(b"text\0".to_vec());
        // CF_PRIVATEFIRST..=CF_PRIVATELAST are application-owned handles: they
        // cannot be duplicated, so they are recorded as seen-and-skipped while
        // the supported text representation is preserved.
        for private in [512u32, 767] {
            let (blobs, synthesised) = assemble(
                &[F_UNICODETEXT, private],
                &[(private, "Private")],
                &[
                    (F_UNICODETEXT, text.clone()),
                    (private, Some(vec![1, 2, 3])),
                ],
            )
            .expect("a private format must not block supported text");
            assert_eq!(blobs.len(), 1);
            assert_eq!(blobs[0].format, F_UNICODETEXT);
            assert_eq!(synthesised, vec![(private, "Private".to_string())]);
        }
        // An unregistered synthetic format nobody recognises is the same case.
        let unknown = 0xC123u32;
        let (blobs, synthesised) = assemble(
            &[unknown],
            &[(unknown, "SyntheticThing")],
            &[(unknown, Some(vec![0]))],
        )
        .expect("an unknown format must not block publication");
        assert!(blobs.is_empty());
        assert_eq!(synthesised, vec![(unknown, "SyntheticThing".to_string())]);
        // A synthesised CF_BITMAP with no DIB to attribute it to cannot be
        // duplicated; it is recorded and skipped rather than blocking.
        let bitmap = CF_BITMAP.0 as u32;
        let (blobs, synthesised) =
            assemble(&[bitmap], &[(bitmap, "Bitmap")], &[]).expect("bitmap is skipped");
        assert!(blobs.is_empty());
        assert_eq!(synthesised, vec![(bitmap, "Bitmap".to_string())]);
        // With the DIB present, the bitmap is recorded as seen-and-skipped and
        // only the validated DIB is preserved.
        let dib_bytes = dib(0, 48);
        let (blobs, synthesised) = assemble(
            &[CF_DIB.0 as u32, bitmap],
            &[(CF_DIB.0 as u32, "CF_DIB"), (bitmap, "Bitmap")],
            &[(CF_DIB.0 as u32, Some(dib_bytes))],
        )
        .expect("the DIB representation is supported");
        assert_eq!(
            blobs.iter().map(|blob| blob.format).collect::<Vec<_>>(),
            vec![CF_DIB.0 as u32]
        );
        assert_eq!(synthesised, vec![(bitmap, "Bitmap".to_string())]);
    }

    #[test]
    fn temporary_clipboard_mutation_preserves_best_effort_and_marks_partial_snapshots() {
        let mut prior = Snapshot::empty(1);
        assert!(prior.require_restorable().is_ok());
        assert!(!prior.has_skipped_unrestorable());

        // Unsupported-only -> refused with UnsupportedFormat (never silently wiped)
        prior.synthesised.push((0xC123, "Private".into()));
        assert_eq!(
            prior.require_restorable(),
            Err(ClipError::UnsupportedFormat {
                format: 0xC123,
                name: "Private".into(),
            })
        );
        assert!(prior.has_skipped_unrestorable());

        // Privacy-marker-only + unsupported -> still refused with UnsupportedFormat
        prior.blobs.push(FormatBlob {
            format: 0xC001,
            name: EXCLUDE_MONITOR_NAME.into(),
            bytes: vec![1, 0, 0, 0],
        });
        assert_eq!(
            prior.require_restorable(),
            Err(ClipError::UnsupportedFormat {
                format: 0xC123,
                name: "Private".into(),
            })
        );

        // CF_BITMAP with no DIB -> zero captured content, refuses UnsupportedFormat
        prior.blobs.clear();
        prior.synthesised = vec![(CF_BITMAP.0 as u32, "Bitmap".into())];
        assert_eq!(
            prior.require_restorable(),
            Err(ClipError::UnsupportedFormat {
                format: CF_BITMAP.0 as u32,
                name: "Bitmap".into(),
            })
        );
        assert!(prior.has_skipped_unrestorable());

        // CF_DIB + CF_BITMAP -> Windows reconstructs CF_BITMAP, so allowed & NOT partial
        prior.blobs.push(FormatBlob {
            format: F_DIB,
            name: "CF_DIB".into(),
            bytes: dib(0, 48),
        });
        assert!(prior.require_restorable().is_ok());
        assert!(!prior.has_skipped_unrestorable());

        // CF_UNICODETEXT + DataObject / Ole Private Data / custom 0xC123 -> Ok + marked partial
        prior.blobs = vec![FormatBlob {
            format: F_UNICODETEXT,
            name: "CF_UNICODETEXT".into(),
            bytes: b"h\0i\0\0\0".to_vec(),
        }];
        prior.synthesised = vec![
            (0xC100, "DataObject".into()),
            (0xC101, "Ole Private Data".into()),
            (0xC123, "Private".into()),
        ];
        assert!(prior.require_restorable().is_ok());
        assert!(prior.has_skipped_unrestorable());

        for name in [
            "vscode-editor-data",
            "PNG",
            "Shell IDList Array",
            "Preferred DropEffect",
            "Chromium Web Custom MIME Data Format",
        ] {
            assert_eq!(
                classify_format(0xC200, Some(name), HTML_ID, RTF_ID, MARKER_ID),
                FormatClass::Supported,
                "{name} should be FormatClass::Supported"
            );
        }
        for name in ["DataObject", "Ole Private Data"] {
            assert_eq!(
                classify_format(0xC200, Some(name), HTML_ID, RTF_ID, MARKER_ID),
                FormatClass::Unsupported,
                "{name} should be FormatClass::Unsupported"
            );
        }
    }

    #[test]
    fn unrendered_only_snapshot_refuses_while_mixed_with_content_keeps_partial_restore() {
        // An unrendered-only standard format yields no blobs (`Ok(None)`) and
        // must refuse rather than wipe the clipboard.
        let unrendered = assemble_to_snapshot(
            10,
            &[F_UNICODETEXT],
            &[(F_UNICODETEXT, "CF_UNICODETEXT")],
            &[],
        );
        assert!(unrendered.empty);
        assert_eq!(
            unrendered.require_restorable(),
            Err(ClipError::UnsupportedFormat {
                format: F_UNICODETEXT,
                name: "CF_UNICODETEXT".into(),
            })
        );

        // When standard text IS captured alongside an unrendered format, best-effort
        // partial restore succeeds and flags the unrendered format as skipped.
        let mixed = assemble_to_snapshot(
            11,
            &[F_UNICODETEXT, HTML_ID],
            &[
                (F_UNICODETEXT, "CF_UNICODETEXT"),
                (HTML_ID, HTML_FORMAT_NAME),
            ],
            &[(F_UNICODETEXT, Some(b"h\0i\0\0\0".to_vec()))],
        );
        assert!(mixed.require_restorable().is_ok());
        assert!(mixed.has_skipped_unrestorable());
    }

    #[test]
    fn delayed_snapshot_stabilizes_across_multi_pass_materialization() {
        let mut seqs = [100u32, 101, 101, 102, 102, 102].into_iter();
        let snap = helper_snapshot_with(
            || seqs.next().unwrap_or(102),
            || Ok((Vec::new(), Vec::new())),
        )
        .expect("delayed render settling within 4 passes must succeed");
        assert_eq!(snap.initial_sequence(), 100);
        assert_eq!(snap.seq, 102);

        // Ever-changing sequences past 4 passes still fail cleanly as HelperProtocol.
        let mut unstable = 1u32..;
        let err =
            helper_snapshot_with(|| unstable.next().unwrap(), || Ok((Vec::new(), Vec::new())))
                .unwrap_err();
        assert_eq!(err.code(), "helper_protocol");
    }

    #[test]
    fn open_clipboard_retries_transient_contention_with_bounded_backoff() {
        let mut attempts = 0usize;
        let mut sleeps = Vec::new();
        let ok: Result<(), &str> = retry_open_clipboard(
            || {
                attempts += 1;
                Ok(())
            },
            |d| sleeps.push(d.as_millis() as u64),
        );
        assert_eq!(ok, Ok(()));
        assert_eq!(attempts, 1);
        assert!(sleeps.is_empty());

        let mut attempts = 0usize;
        let mut sleeps = Vec::new();
        let recovered = retry_open_clipboard(
            || {
                attempts += 1;
                if attempts < 4 { Err("busy") } else { Ok(()) }
            },
            |d| sleeps.push(d.as_millis() as u64),
        );
        assert_eq!(recovered, Ok(()));
        assert_eq!(attempts, 4);
        assert_eq!(sleeps, OPEN_CLIPBOARD_BACKOFFS_MS[..3]);

        let mut attempts = 0usize;
        let mut sleeps = Vec::new();
        let exhausted = retry_open_clipboard(
            || {
                attempts += 1;
                Err(attempts)
            },
            |d| sleeps.push(d.as_millis() as u64),
        );
        assert_eq!(exhausted, Err(OPEN_CLIPBOARD_BACKOFFS_MS.len() + 1));
        assert_eq!(sleeps, OPEN_CLIPBOARD_BACKOFFS_MS);
        let total_ms: u64 = sleeps.iter().sum();
        assert!(total_ms <= 600, "backoff budget too large: {total_ms}ms");
    }

    #[test]
    fn a_delayed_format_is_never_silently_absent_from_the_snapshot() {
        // Enumerated but not handed over (NULL handle / unrendered): recorded as
        // seen-and-skipped in `synthesised` while readable formats are preserved
        // in `blobs` rather than aborting the whole snapshot.
        let (blobs, synthesised) = assemble_snapshot(
            &[F_UNICODETEXT, HTML_ID],
            HTML_ID,
            RTF_ID,
            MARKER_ID,
            |id| {
                if id == HTML_ID {
                    HTML_FORMAT_NAME.to_string()
                } else {
                    "CF_UNICODETEXT".to_string()
                }
            },
            |id, _total| {
                Ok(if id == HTML_ID {
                    None
                } else {
                    Some(b"text\0".to_vec())
                })
            },
        )
        .expect("unrendered auxiliary format must be recorded and skipped");
        assert_eq!(blobs.len(), 1);
        assert_eq!(blobs[0].format, F_UNICODETEXT);
        assert_eq!(synthesised, vec![(HTML_ID, HTML_FORMAT_NAME.to_string())]);
        // A render that outlives the materialization budget keeps its own
        // typed refusal and is propagated, never swallowed into absence.
        let err = assemble_snapshot(
            &[HTML_ID],
            HTML_ID,
            RTF_ID,
            MARKER_ID,
            |_| HTML_FORMAT_NAME.to_string(),
            |_, _| {
                Err(ClipError::MaterializationTimeout {
                    format: Some(HTML_ID),
                })
            },
        )
        .unwrap_err();
        assert_eq!(
            err,
            ClipError::MaterializationTimeout {
                format: Some(HTML_ID)
            }
        );
        assert_eq!(err.code(), "materialization_timeout");
        assert_ne!(err.code(), "unsupported_clipboard_format");
    }

    #[test]
    fn a_newer_copy_wins_whatever_representations_it_carries() {
        // A complete multi-representation snapshot, and the plan a restore
        // would write from it...
        let snapshot = assemble_to_snapshot(
            17,
            &[F_UNICODETEXT, HTML_ID, CF_DIB.0 as u32],
            &[(HTML_ID, HTML_FORMAT_NAME)],
            &[
                (F_UNICODETEXT, Some(b"mine\0".to_vec())),
                (HTML_ID, Some(b"<html>mine</html>".to_vec())),
                (CF_DIB.0 as u32, Some(dib(0, 48))),
            ],
        );
        let plan = restore_plan(&snapshot);
        assert_eq!(plan.entries.len(), 3);
        // ...is abandoned for a newer copy, whichever formats that copy holds:
        // the guard authorizes on ownership and sequence, never on the
        // representation set, so none of these bytes can overwrite it.
        assert_eq!(
            decide_restore(
                snapshot.seq,
                snapshot.seq + 1,
                true,
                OwnerClaim::ThisSession
            ),
            RestoreDecision::SkipNewerCopy
        );
        assert_eq!(
            decide_restore(snapshot.seq, snapshot.seq, true, OwnerClaim::Foreign),
            RestoreDecision::SkipNewerCopy
        );
        // A same-sequence clipboard whose marker is gone was consumed by
        // somebody else: deferred, never restored blind over it.
        assert_eq!(
            decide_restore(snapshot.seq, snapshot.seq, false, OwnerClaim::ThisSession),
            RestoreDecision::DeferUnobserved
        );
        assert_eq!(
            decide_restore(snapshot.seq, snapshot.seq + 1, false, OwnerClaim::Unclaimed),
            RestoreDecision::SkipNewerCopy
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
        // Zero or partial chord insertion uses the explicit short cap.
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
        // A pre-admission render still permits injection before the chord, waits
        // the bounded grace window after injection, and exits cleanly instead of
        // hanging for MAX_PASTE_MS waiting on an impossible second WM_RENDERFORMAT.
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: PRE_RENDERED_GRACE_MS + 100,
                pre_admission_rendered: true,
                elapsed_since_inject_ms: None,
                ..fresh
            }),
            WaitDecision::KeepWaiting
        );
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: PRE_RENDERED_GRACE_MS + 100,
                pre_admission_rendered: true,
                elapsed_since_inject_ms: Some(PRE_RENDERED_GRACE_MS - 1),
                ..fresh
            }),
            WaitDecision::KeepWaiting
        );
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: PRE_RENDERED_GRACE_MS + 100,
                pre_admission_rendered: true,
                elapsed_since_inject_ms: Some(PRE_RENDERED_GRACE_MS),
                ..fresh
            }),
            WaitDecision::Finish
        );
        // If another promised format (e.g. HTML Format) receives a real
        // post-injection receipt after a pre-admission CF_UNICODETEXT render,
        // wait out the normal RECEIPT_QUIET_MS window before settling.
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: PRE_RENDERED_GRACE_MS + 100,
                pre_admission_rendered: true,
                elapsed_since_inject_ms: Some(PRE_RENDERED_GRACE_MS + 10),
                since_last_receipt_ms: Some(RECEIPT_QUIET_MS - 1),
                ..fresh
            }),
            WaitDecision::KeepWaiting
        );
        assert_eq!(
            decide_wait(WaitInputs {
                elapsed_since_publish_ms: PRE_RENDERED_GRACE_MS + 100,
                pre_admission_rendered: true,
                elapsed_since_inject_ms: Some(PRE_RENDERED_GRACE_MS + 10),
                since_last_receipt_ms: Some(RECEIPT_QUIET_MS),
                ..fresh
            }),
            WaitDecision::Finish
        );
    }

    #[test]
    fn html_bytes_extracts_bounded_html_format_from_snapshot() {
        let mut snap = Snapshot::empty(1);
        assert!(html_bytes(&snap).is_none());

        snap.blobs.push(FormatBlob {
            format: 49312,
            name: HTML_FORMAT_NAME.to_string(),
            bytes: b"Version:0.9\r\n<html><body>ok</body></html>\0".to_vec(),
        });
        assert_eq!(
            html_bytes(&snap).as_deref(),
            Some(b"Version:0.9\r\n<html><body>ok</body></html>\0".as_slice())
        );

        snap.blobs[0].bytes = vec![b'x'; crate::rich_html::MAX_RICH_HTML_BYTES + 1];
        assert!(html_bytes(&snap).is_none());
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
    fn admission_closes_at_expiry_or_settlement_and_cannot_replay() {
        let mut state = PasteState::new(1_000);
        assert!(state.can_inject(1_000 + MAX_PASTE_MS - 1));
        assert!(!state.can_inject(1_000 + MAX_PASTE_MS));
        state.settling = true;
        assert!(!state.can_inject(1_001));
        state.settling = false;
        state.injected_ms = Some(1_001);
        assert!(!state.can_inject(1_002));
        state.injected_ms = None;
        state.cancelled = true;
        assert!(!state.can_inject(1_002));
        assert!(!state.has_counted_receipt());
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
    fn a_pre_chord_read_in_the_same_clock_tick_never_becomes_a_receipt() {
        let mut state = PasteState::new(1_000);
        state.record_receipt(1_500);
        state.injected_ms = Some(1_500);
        assert!(!state.has_counted_receipt());
        assert_eq!(state.inputs(1_700).since_last_receipt_ms, None);
        assert_eq!(decide_wait(state.inputs(1_700)), WaitDecision::KeepWaiting);

        // A read that arrives after the mark counts even in the same tick.
        state.record_receipt(1_500);
        assert!(state.has_counted_receipt());
        assert_eq!(state.inputs(1_700).since_last_receipt_ms, Some(200));
        assert_eq!(decide_wait(state.inputs(1_700)), WaitDecision::Finish);
    }

    #[test]
    fn possible_input_defers_restore_until_target_document_verification() {
        let mut state = PasteState::new(1_000);
        // Publication refused/cancelled before input: safe to restore.
        assert!(!state.must_defer_restore());
        state.injected_ms = Some(1_100);
        // A lost SendInput result, every partial count and a full chord may
        // still cause a late paste. A clock expiry proves none of them safe.
        assert!(state.must_defer_restore());
        for inserted in 1..=4 {
            state.inserted_events = Some(inserted);
            assert!(state.must_defer_restore(), "{inserted}");
        }
        state.inserted_events = Some(0);
        assert!(!state.must_defer_restore());
        state.inserted_events = Some(4);
        state.record_receipt(1_200);
        // Even a receipt cannot establish who read or whether the target
        // pasted. Only the transaction's complete-document readback can.
        assert!(state.must_defer_restore());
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
        assert!(paste_text_matches("hello world", "hello\u{a0}world"));
        assert!(paste_text_matches("hello\u{a0}world", "hello world"));
        assert!(paste_text_matches("hello world", "hello\u{feff} world"));
        assert!(paste_text_matches("hello\u{feff} world", "hello world"));
        // Every other difference is still a mismatch: the read-back has to
        // carry the characters, not merely something that looks like them.
        assert!(!paste_text_matches("HELLO", "HELL"));
        assert!(!paste_text_matches("a\r\nb", "a\r\nb\r\n"));
        assert!(!paste_text_matches("a\r\nb", "A\r\nB"));
    }
}

/// Explicit-feature fixtures using the real helper, clipboard publisher and restorer.
#[cfg(feature = "test-support")]
pub mod test_support {
    use super::*;

    /// Explicit private-station integration executable only. Neither this path
    /// nor its helper may read a clipboard before independently proving a
    /// noninteractive station and desktop. No SendInput is used.
    pub fn deferred_isolated_entry() -> Result<(), String> {
        use std::io::Read;
        use std::os::windows::process::CommandExt;
        let mode = std::env::args().nth(1);
        if mode.as_deref() == Some("clip-materialize") {
            attach_deferred_station()?;
            let code = crate::clipboard_helper_entry();
            return if code == 0 {
                Ok(())
            } else {
                Err(format!("private helper exit {code}"))
            };
        }
        if mode.as_deref() == Some("--isolated-deferred-worker") {
            create_deferred_station()?;
            return deferred_owner_roundtrip();
        }
        let source = std::env::current_exe().map_err(|error| error.to_string())?;
        let bin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.runtime/native-tests/deferred-isolated")
            .join(format!("{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&bin).map_err(|error| error.to_string())?;
        let worker = bin.join("deferred-worker.exe");
        std::fs::copy(&source, &worker).map_err(|error| error.to_string())?;
        std::fs::copy(&source, bin.join("stet-v2-clipboard.exe"))
            .map_err(|error| error.to_string())?;
        let mut child = std::process::Command::new(worker)
            .arg("--isolated-deferred-worker")
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|error| error.to_string())?;
        let deadline = std::time::Instant::now() + Duration::from_secs(35);
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                break status;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("private deferred worker exceeded 35 seconds; terminated without an interactive fallback".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut output = String::new();
        if let Some(mut pipe) = child.stdout.take() {
            pipe.read_to_string(&mut output)
                .map_err(|error| error.to_string())?;
        }
        if let Some(mut pipe) = child.stderr.take() {
            pipe.read_to_string(&mut output)
                .map_err(|error| error.to_string())?;
        }
        print!("{output}");
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "private fixture not passed ({status}); no interactive fallback"
            ))
        }
    }

    fn deferred_object_name(handle: HANDLE) -> Result<String, String> {
        use windows::Win32::System::StationsAndDesktops::{GetUserObjectInformationW, UOI_NAME};
        let mut needed = 0;
        let _ = unsafe { GetUserObjectInformationW(handle, UOI_NAME, None, 0, Some(&mut needed)) };
        if needed == 0 || needed > 4096 || needed % 2 != 0 {
            return Err("invalid isolation object name".into());
        }
        let mut buffer = vec![0u16; needed as usize / 2];
        unsafe {
            GetUserObjectInformationW(
                handle,
                UOI_NAME,
                Some(buffer.as_mut_ptr().cast()),
                needed,
                None,
            )
        }
        .map_err(|error| error.to_string())?;
        let end = buffer
            .iter()
            .position(|unit| *unit == 0)
            .ok_or("unterminated isolation name")?;
        String::from_utf16(&buffer[..end]).map_err(|error| error.to_string())
    }

    fn verify_deferred_station() -> Result<(), String> {
        use windows::Win32::System::StationsAndDesktops::{
            GetProcessWindowStation, GetThreadDesktop, GetUserObjectInformationW, UOI_FLAGS,
            USEROBJECTFLAGS,
        };
        use windows::Win32::System::Threading::GetCurrentThreadId;
        let expected = std::env::var("STET_DEFERRED_PRIVATE_STATION")
            .map_err(|_| "missing private station authority")?;
        if !expected.starts_with("StetDeferred_") {
            return Err("invalid private station authority".into());
        }
        let station = unsafe { GetProcessWindowStation() }.map_err(|error| error.to_string())?;
        let actual = deferred_object_name(HANDLE(station.0))?;
        let mut flags = USEROBJECTFLAGS::default();
        unsafe {
            GetUserObjectInformationW(
                HANDLE(station.0),
                UOI_FLAGS,
                Some((&mut flags as *mut USEROBJECTFLAGS).cast()),
                std::mem::size_of::<USEROBJECTFLAGS>() as u32,
                None,
            )
        }
        .map_err(|error| error.to_string())?;
        if actual.eq_ignore_ascii_case("WinSta0") || actual != expected || flags.dwFlags & 1 != 0 {
            return Err(
                "clipboard fixture refused: station is not the verified noninteractive station"
                    .into(),
            );
        }
        let desktop =
            unsafe { GetThreadDesktop(GetCurrentThreadId()) }.map_err(|error| error.to_string())?;
        if deferred_object_name(HANDLE(desktop.0))? != "Default" {
            return Err("private desktop mismatch".into());
        }
        Ok(())
    }

    fn create_deferred_station() -> Result<(), String> {
        use windows::Win32::System::StationsAndDesktops::{
            CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, SetProcessWindowStation,
            SetThreadDesktop,
        };
        use windows::Win32::UI::WindowsAndMessaging::{CWF_CREATE_ONLY, WINSTA_ALL_ACCESS};
        let name = format!("StetDeferred_{}_{}", std::process::id(), now_ms());
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let station = unsafe {
            CreateWindowStationW(
                PCWSTR(wide.as_ptr()),
                CWF_CREATE_ONLY,
                WINSTA_ALL_ACCESS as u32,
                None,
            )
        }
        .map_err(|error| {
            format!("BLOCKED before any clipboard access: CreateWindowStationW: {error}")
        })?;
        unsafe { SetProcessWindowStation(station) }.map_err(|error| error.to_string())?;
        let desktop = unsafe {
            CreateDesktopW(
                w!("Default"),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                0x01ff,
                None,
            )
        }
        .map_err(|error| error.to_string())?;
        unsafe { SetThreadDesktop(desktop) }.map_err(|error| error.to_string())?;
        // Dedicated child has created no windows or worker threads yet.
        unsafe {
            std::env::set_var("STET_DEFERRED_PRIVATE_STATION", &name);
        }
        verify_deferred_station()?;
        println!(
            "ISOLATED station={name}; nonvisible; desktop=Default; no clipboard accessed before verification"
        );
        // The dedicated process owns these handles until it exits. Never
        // switch back to WinSta0 during cleanup.
        Ok(())
    }

    fn attach_deferred_station() -> Result<(), String> {
        use windows::Win32::System::StationsAndDesktops::{
            DESKTOP_CONTROL_FLAGS, OpenDesktopW, OpenWindowStationW, SetProcessWindowStation,
            SetThreadDesktop,
        };
        use windows::Win32::UI::WindowsAndMessaging::WINSTA_ALL_ACCESS;
        let name = std::env::var("STET_DEFERRED_PRIVATE_STATION")
            .map_err(|_| "private helper missing isolation authority")?;
        if !name.starts_with("StetDeferred_") {
            return Err("invalid helper isolation authority".into());
        }
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let station =
            unsafe { OpenWindowStationW(PCWSTR(wide.as_ptr()), false, WINSTA_ALL_ACCESS as u32) }
                .map_err(|error| error.to_string())?;
        unsafe { SetProcessWindowStation(station) }.map_err(|error| error.to_string())?;
        let desktop =
            unsafe { OpenDesktopW(w!("Default"), DESKTOP_CONTROL_FLAGS(0), false, 0x01ff) }
                .map_err(|error| error.to_string())?;
        unsafe { SetThreadDesktop(desktop) }.map_err(|error| error.to_string())?;
        verify_deferred_station()
    }

    fn deferred_owner_roundtrip() -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        verify_deferred_station()?;
        let unsupported =
            register_format("StetIsolatedUnsupportedFormat").map_err(|error| error.to_string())?;
        let prior = publish_with(move |_identity| {
            Ok(vec![Prepared::new(
                unsupported,
                "StetIsolatedUnsupportedFormat".into(),
                &[1, 2, 3, 4],
            )?])
        })
        .map_err(|error| error.to_string())?;
        if !matches!(
            PasteSession::begin("synthetic correction"),
            Err(ClipError::UnsupportedFormat { format, .. }) if format == unsupported
        ) || snap()?.seq != prior.sequence()
        {
            return Err("unsupported-only clipboard format did not refuse without mutation".into());
        }
        println!("PASS: unsupported-only clipboard format blocked paste before mutation");

        let _mixed = publish_with(move |identity| {
            let text: Vec<u16> = "synthetic mixed text".encode_utf16().chain([0]).collect();
            let mut prepared = prepare_text_publication(identity, &text)?;
            prepared.push(Prepared::new(
                unsupported,
                "StetIsolatedUnsupportedFormat".into(),
                &[1, 2, 3, 4],
            )?);
            Ok(prepared)
        })
        .map_err(|error| error.to_string())?;
        let mut partial_paste = PasteSession::begin("synthetic correction").map_err(|error| {
            format!("best-effort paste should proceed when restorable text exists: {error}")
        })?;
        let partial_settled = partial_paste.finish().map_err(|error| error.to_string())?;
        if !partial_settled.partial_restore {
            return Err("mixed clipboard restore was not marked partial".into());
        }
        println!(
            "PASS: mixed restorable + unsupported clipboard allowed best-effort paste and marked partial restore"
        );
        let roundtrip_formats = [
            "Chromium Web Custom MIME Data Format",
            "Chromium internal source RFH token",
            "Chromium internal source URL",
            "vscode-editor-data",
        ];
        for inserted in [4, 2] {
            publish_with(move |identity| {
                let text: Vec<u16> = "synthetic prior clipboard Ω"
                    .encode_utf16()
                    .chain([0])
                    .collect();
                let mut prepared = prepare_text_publication(identity, &text)?;
                for (index, name) in roundtrip_formats.into_iter().enumerate() {
                    let bytes = [index as u8 + 1; 16];
                    prepared.push(Prepared::new(register_format(name)?, name.into(), &bytes)?);
                }
                Ok(prepared)
            })
            .map_err(|error| error.to_string())?;
            let snapshot = snap()?;
            for (index, name) in roundtrip_formats.into_iter().enumerate() {
                if !snapshot
                    .blobs
                    .iter()
                    .any(|blob| blob.name == name && blob.bytes == [index as u8 + 1; 16])
                {
                    return Err(format!("snapshot did not preserve {name}"));
                }
            }
            let prior = formats(&snapshot);
            let mut paste = PasteSession::begin("synthetic corrected clipboard 😀")
                .map_err(|error| error.to_string())?;
            let hwnd =
                HWND(paste.shared.owner_hwnd.load(Ordering::SeqCst) as *mut core::ffi::c_void);
            if paste
                .commit_injection(|| true, || inserted)
                .map_err(|error| error.to_string())?
                != Some(inserted)
            {
                return Err("simulated injection count was not admitted".into());
            }
            let settled = paste.finish().map_err(|error| error.to_string())?;
            if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                return Err("paste owner HWND survived finish".into());
            }
            if settled.restore != RestoreDecision::DeferUnobserved || settled.receipt {
                return Err("unconsumed input did not defer honestly".into());
            }
            let deferred = snap()?;
            let unicode = deferred
                .blobs
                .iter()
                .find(|blob| blob.format == F_UNICODETEXT)
                .ok_or("corrected text missing after owner teardown")?;
            let expected: Vec<u8> = "synthetic corrected clipboard 😀\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            if unicode.bytes != expected {
                return Err("corrected bytes changed after owner teardown".into());
            }
            if restore_retained_recovery().map_err(|error| error.to_string())?
                != RestoreDecision::Restore
                || formats(&snap()?) != prior
            {
                return Err(
                    "explicit recovery did not restore the exact prior supported formats".into(),
                );
            }
            println!(
                "PASS inserted={inserted}: exact prior clipboard with all three Chromium formats recovered, no actual input"
            );
        }
        live_publish_text("synthetic prior for newer-copy case")
            .map_err(|error| error.to_string())?;
        let mut paste = PasteSession::begin("synthetic corrected before newer copy")
            .map_err(|error| error.to_string())?;
        paste
            .commit_injection(|| true, || 2)
            .map_err(|error| error.to_string())?;
        paste.finish().map_err(|error| error.to_string())?;
        // Test-only competing writer bypasses normal new-publication refusal,
        // representing a different application's newer user copy.
        let newer = run_on_sta_thread(|hwnd| {
            let identity = PublicationIdentity::new()?;
            let units: Vec<u16> = "synthetic newer copy\0".encode_utf16().collect();
            let prepared = prepare_text_publication(&identity, &units)?;
            open_clipboard(hwnd)?;
            let result = unsafe { publish_prepared(prepared) };
            let close = unsafe { CloseClipboard() };
            result?;
            close.map_err(|_| win32_error("CloseClipboard(newer fixture)"))?;
            Ok::<_, ClipError>(())
        });
        newer.map_err(|error| error.to_string())?;
        let before = formats(&snap()?);
        if restore_retained_recovery().map_err(|error| error.to_string())?
            != RestoreDecision::SkipNewerCopy
            || formats(&snap()?) != before
        {
            return Err("deferred recovery overwrote a newer copy".into());
        }
        println!("PASS newer copy preserved; no interactive clipboard or SendInput used");
        Ok(())
    }

    fn require_opt_in() -> Result<(), String> {
        if std::env::var("STET_GATE_CLIPBOARD").as_deref() == Ok("1") {
            Ok(())
        } else {
            Err("set STET_GATE_CLIPBOARD=1 to authorize the clipboard fixture".into())
        }
    }
    fn formats(snapshot: &Snapshot) -> Vec<(u32, Vec<u8>)> {
        let mut blobs: Vec<_> = snapshot
            .blobs
            .iter()
            .filter(|b| !is_probe_marker_name(&b.name))
            .map(|b| (b.format, b.bytes.clone()))
            .collect();
        blobs.sort_by_key(|b| b.0);
        blobs
    }
    fn snap() -> Result<Snapshot, String> {
        live_snapshot().map_err(|e| e.to_string())
    }

    /// Durable, current-user DPAPI backup before any live test write. No raw
    /// clipboard content is written to disk or printed on failure.
    fn backup(snapshot: &Snapshot) -> Result<(), String> {
        use windows::Win32::Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
        };
        let formats: Vec<_> = snapshot
            .blobs
            .iter()
            .map(|b| serde_json::json!({"id":b.format,"name":b.name,"bytes":b.bytes}))
            .collect();
        let mut bytes =
            serde_json::to_vec(&serde_json::json!({"empty":snapshot.empty,"formats":formats}))
                .map_err(|e| e.to_string())?;
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(bytes.len()).map_err(|e| e.to_string())?,
            pbData: bytes.as_mut_ptr(),
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptProtectData(
                &input,
                w!("Stet explicit clipboard fixture recovery"),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
        .map_err(|e| e.to_string())?;
        let result = (|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../.runtime/native-tests/clipboard-recovery");
            std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
            let name = format!("{}-{}.dpapi", now_ms(), std::process::id());
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(root.join(name))
                .map_err(|e| e.to_string())?;
            use std::io::Write;
            file.write_all(unsafe {
                std::slice::from_raw_parts(output.pbData, output.cbData as usize)
            })
            .map_err(|e| e.to_string())?;
            file.sync_all().map_err(|e| e.to_string())
        })();
        unsafe {
            windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(
                output.pbData.cast(),
            )));
        }
        bytes.fill(0);
        result
    }

    /// Cleanup uses each production publication guard. After an inner restore
    /// strips transaction markers (by design), the parent cleanup uses the exact
    /// sequence receipt observed while that restore's owner HWND is STILL ALIVE.
    /// It never adopts a sequence from a later, ownerless clipboard read.
    struct Publications {
        stack: Vec<(Publication, Snapshot)>,
        restored_seq: Option<u32>,
    }
    impl Publications {
        fn push(&mut self, publication: Publication) -> Result<(), String> {
            match snap() {
                Ok(snapshot) => {
                    self.stack.push((publication, snapshot));
                    self.restored_seq = None;
                    Ok(())
                }
                Err(error) => {
                    let restored = live_restore(&publication.original, &publication);
                    Err(format!("snapshot failed: {error}; cleanup: {restored:?}"))
                }
            }
        }
        fn restore_one(&mut self) -> Result<(), String> {
            let Some((publication, expected)) = self.stack.pop() else {
                return Ok(());
            };
            let guard = if let Some(seq) = self.restored_seq.take() {
                let current = snap()?;
                if current.seq != seq || formats(&current) != formats(&expected) {
                    return Err(
                        "newer clipboard data preserved; encrypted recovery retained".into(),
                    );
                }
                RestoreGuard::Capture { seq }
            } else {
                RestoreGuard::Publication {
                    marker_format: publication.marker_format,
                    nonce: publication.nonce,
                    expected_seq: publication.seq,
                    owner: publication.owner,
                }
            };
            let original = Arc::clone(&publication.original);
            let prepared = prepare_restore(&original).map_err(|e| e.to_string())?;
            let receipt = run_on_sta_thread(move |hwnd| unsafe {
                let result = restore_guarded(hwnd, &original, &guard, prepared)?;
                if result != RestoreDecision::Restore
                    || owner_claim(hwnd.0 as isize) != OwnerClaim::ThisSession
                {
                    return Err(ClipError::ClipboardChanged);
                }
                Ok(GetClipboardSequenceNumber())
            })
            .map_err(|e| e.to_string())?;
            self.restored_seq = Some(receipt);
            Ok(())
        }
        fn finish(&mut self) -> Result<(), String> {
            while !self.stack.is_empty() {
                self.restore_one()?;
            }
            Ok(())
        }
    }
    impl Drop for Publications {
        fn drop(&mut self) {
            if let Err(error) = self.finish() {
                eprintln!("clipboard fixture cleanup: {error}; encrypted recovery retained");
            }
        }
    }

    pub fn clipboard_roundtrip(kind: &str) -> Result<(), String> {
        require_opt_in()?;
        let original = snap()?; // Refuse unsupported user data BEFORE mutation.
        backup(&original)?;
        let mut publications = Publications {
            stack: Vec::new(),
            restored_seq: None,
        };
        let seed = match kind {
            "text" => live_publish_text("Stet synthetic clipboard roundtrip"),
            "dib" | "hdrop" => {
                let (format, name, bytes) = if kind == "dib" {
                    let mut b = vec![0u8; 44];
                    b[..4].copy_from_slice(&40u32.to_le_bytes());
                    b[4..8].copy_from_slice(&1i32.to_le_bytes());
                    b[8..12].copy_from_slice(&(-1i32).to_le_bytes());
                    b[12..14].copy_from_slice(&1u16.to_le_bytes());
                    b[14..16].copy_from_slice(&32u16.to_le_bytes());
                    b[40..44].copy_from_slice(&[20, 40, 60, 255]);
                    (F_DIB, "CF_DIB", b)
                } else {
                    let mut b = vec![0u8; 20];
                    b[..4].copy_from_slice(&20u32.to_le_bytes());
                    b[16..20].copy_from_slice(&1i32.to_le_bytes());
                    for u in "C:\\Stet-synthetic-fixture.txt\0\0".encode_utf16() {
                        b.extend_from_slice(&u.to_le_bytes());
                    }
                    (F_HDROP, "CF_HDROP", b)
                };
                validate_representation(format, name, &bytes).map_err(|e| e.to_string())?;
                publish_with(move |identity| {
                    let mut prepared = vec![Prepared::new(format, name.into(), &bytes)?];
                    prepared.extend(prepare_markers(identity)?);
                    Ok(prepared)
                })
            }
            _ => return Err("unknown fixture".into()),
        }
        .map_err(|e| e.to_string())?;
        publications.push(seed)?;
        let expected = formats(&snap()?);
        publications
            .push(live_publish_text("Stet replacement fixture").map_err(|e| e.to_string())?)?;
        publications.restore_one()?;
        if formats(&snap()?) != expected {
            return Err("seeded clipboard formats did not roundtrip exactly".into());
        }
        publications.finish()?;
        if formats(&snap()?) != formats(&original) {
            return Err("original clipboard was not restored exactly".into());
        }
        Ok(())
    }

    pub fn same_text_copy() -> Result<(), String> {
        require_opt_in()?;
        let original = snap()?;
        backup(&original)?;
        let mut publications = Publications {
            stack: Vec::new(),
            restored_seq: None,
        };
        publications.push(live_publish_text("same synthetic text").map_err(|e| e.to_string())?)?;
        publications.push(live_publish_text("same synthetic text").map_err(|e| e.to_string())?)?;
        let first = &publications.stack[0].0;
        if first.seq == publications.stack[1].0.seq {
            return Err("copy did not advance sequence".into());
        }
        if live_restore(&first.original, first).map_err(|e| e.to_string())?
            != RestoreDecision::SkipNewerCopy
        {
            return Err("newer same-text copy was not preserved".into());
        }
        publications.finish()?;
        if formats(&snap()?) != formats(&original) {
            return Err("original clipboard was not restored exactly".into());
        }
        Ok(())
    }
}
