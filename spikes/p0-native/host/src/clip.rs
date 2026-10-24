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
//!   `CF_HDROP`, plus recognition of the privacy markers. Every present
//!   representation must be duplicable, else mutation is refused with
//!   `refused(unsupported_clipboard_format)` — a handle/private format is
//!   never guessed at, and a delayed format that does not render within the
//!   helper budget refuses with `refused(materialization_timeout)`.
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
//! The `regression_hooks` module exposes scoped faults/event rendezvous only
//! after independent validation of the isolated private station and desktop.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::{
    GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, SetLastError,
    WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER, BITMAPV5HEADER};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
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
    if id == marker_id || name.is_some_and(is_probe_marker_name) {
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
    /// The helper's frame violated the documented protocol. A protocol
    /// violation is never guessed around.
    HelperProtocol(String),
    /// Termination/reaping or synchronous pipe cancellation was not confirmed.
    HelperCleanup(String),
    Win32(String),
    NotLive,
}

impl ClipError {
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
            ClipError::HelperProtocol(_) => "helper_protocol",
            ClipError::HelperCleanup(_) => "helper_cleanup_failed",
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
            ClipError::HelperProtocol(detail) => {
                format!("clipboard helper protocol violation: {detail}")
            }
            ClipError::HelperCleanup(detail) => {
                format!("clipboard helper cleanup failed: {detail}")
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

// One unresolved recovery snapshot, not raw clipboard bytes in logs. A new
// publication cannot replace the only retained original. Arc clones never
// copy the blobs when errors cross channels or their receivers disappear.
static RETAINED_RECOVERY: Mutex<Option<Arc<Snapshot>>> = Mutex::new(None);

pub fn take_retained_recovery() -> Option<Arc<Snapshot>> {
    shared_lock(&RETAINED_RECOVERY).take()
}

pub fn retained_recovery_evidence() -> Option<crate::json::Json> {
    let snapshot = shared_lock(&RETAINED_RECOVERY).as_ref().map(Arc::clone)?;
    Some(snapshot.to_json())
}

fn retain_recovery_error(error: &ClipError) {
    if let ClipError::RestoreFailed { snapshot, .. } = error {
        shared_lock(&RETAINED_RECOVERY).get_or_insert_with(|| Arc::clone(snapshot));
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

fn preflight_text(text: &str) -> Result<(), ClipError> {
    if shared_lock(&RETAINED_RECOVERY).is_some() {
        return Err(ClipError::Win32(
            "an unresolved clipboard recovery snapshot is retained; take it before another publication".to_string()
        ));
    }
    if text.contains('\0') {
        return Err(ClipError::Win32(
            "CF_UNICODETEXT publication refuses embedded NUL before reading or mutating the clipboard".to_string()
        ));
    }
    Ok(())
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

/// Monotonic milliseconds since boot. Clipboard lifetimes never use UTC.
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
    let code = unsafe { GetLastError() };
    ClipError::Win32(format!("{context}: OS error {}", code.0))
}

/// Open the clipboard, waiting out the contention that is normal on a live
/// desktop. `OpenClipboard` fails while *any* other process holds the clipboard
/// open, and the documented practice is a bounded retry rather than a failure;
/// once the budget is spent the refusal is honest.
///
/// An invalid `HWND` opens the clipboard ownerless, which is what the
/// materialization helper does: it may not name a window.
fn open_clipboard(hwnd: HWND) -> Result<(), ClipError> {
    const ATTEMPTS: u32 = 12;
    const BACKOFF: Duration = Duration::from_millis(25);
    let opener = if hwnd.is_invalid() { None } else { Some(hwnd) };
    for attempt in 1..=ATTEMPTS {
        match unsafe { OpenClipboard(opener) } {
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
pub mod regression_hooks {
    use super::*;
    use windows::Win32::Foundation::{
        CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, WAIT_OBJECT_0,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, SetEvent};
    use windows::Win32::UI::WindowsAndMessaging::{
        MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT,
    };

    pub const GATE_AFTER_SNAPSHOT: &str = "after_snapshot";
    pub const GATE_BEFORE_RESTORE: &str = "before_restore";
    pub const GATE_AFTER_PUBLICATION_CLOSE: &str = "after_publication_close";
    static ENABLED: AtomicBool = AtomicBool::new(false);
    static LAST_HELPER_PID: AtomicU32 = AtomicU32::new(0);

    fn validate_private_station() -> Result<(), ClipError> {
        if !std::env::var("STET_EXPECTED_WINDOW_STATION").is_ok_and(|name| !name.trim().is_empty())
        {
            return Err(ClipError::Win32(
                "regression hooks require an explicit private window station".to_string(),
            ));
        }
        crate::regression::validate_helper_station().map_err(ClipError::Win32)
    }

    pub fn enable_for_regression() -> Result<(), ClipError> {
        validate_private_station()?;
        ENABLED.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn enabled() -> bool {
        ENABLED.load(Ordering::SeqCst) && validate_private_station().is_ok()
    }

    fn require_enabled() -> Result<(), ClipError> {
        if !ENABLED.load(Ordering::SeqCst) {
            return Err(ClipError::Win32(
                "regression hooks were not enabled".to_string(),
            ));
        }
        validate_private_station()
    }

    /// Observed immediately from a successfully spawned std::process::Child.
    /// Not production telemetry: no state is recorded unless hooks are enabled
    /// on the independently validated private regression station/desktop.
    pub fn note_helper_spawn(pid: u32) {
        if enabled() {
            LAST_HELPER_PID.store(pid, Ordering::SeqCst);
        }
    }

    pub fn last_helper_pid() -> Option<u32> {
        if !enabled() {
            return None;
        }
        let pid = LAST_HELPER_PID.load(Ordering::SeqCst);
        (pid != 0).then_some(pid)
    }

    struct FaultRule {
        matcher: Matcher,
        remaining: Option<u32>,
    }

    enum Matcher {
        Id(u32),
        Name(String),
        Prefix(String),
    }

    impl Matcher {
        fn matches(&self, format: u32, name: &str) -> bool {
            match self {
                Matcher::Id(id) => *id == format,
                Matcher::Name(want) => want == name,
                Matcher::Prefix(prefix) => name.starts_with(prefix),
            }
        }
    }

    struct Faults {
        active: bool,
        allocation: Vec<FaultRule>,
        commit: Vec<FaultRule>,
    }

    static FAULTS: Mutex<Faults> = Mutex::new(Faults {
        active: false,
        allocation: Vec::new(),
        commit: Vec::new(),
    });

    /// Drop clears faults; install only AFTER deterministic initial seeding.
    pub struct FaultScope {
        _private: (),
    }

    impl Drop for FaultScope {
        fn drop(&mut self) {
            let mut faults = shared_lock(&FAULTS);
            faults.allocation.clear();
            faults.commit.clear();
            faults.active = false;
        }
    }

    pub fn set_faults(allocation: &str, commit: &str) -> Result<FaultScope, ClipError> {
        require_enabled()?;
        let allocation = parse_rules(allocation)?;
        let commit = parse_rules(commit)?;
        let mut faults = shared_lock(&FAULTS);
        if faults.active {
            return Err(ClipError::Win32(
                "a regression fault scope is already active".to_string(),
            ));
        }
        *faults = Faults {
            active: true,
            allocation,
            commit,
        };
        Ok(FaultScope { _private: () })
    }

    fn parse_rules(raw: &str) -> Result<Vec<FaultRule>, ClipError> {
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        raw.split(',')
            .map(|spec| {
                parse_rule(spec.trim()).ok_or_else(|| {
                    ClipError::Win32(format!("invalid clipboard regression fault rule `{spec}`"))
                })
            })
            .collect()
    }

    /// Exact id/name or fault-selector prefix*, with @once/@always.
    fn parse_rule(spec: &str) -> Option<FaultRule> {
        let (body, remaining) = match spec.rsplit_once('@') {
            Some((body, "once")) => (body, Some(1)),
            Some((body, "always")) => (body, None),
            Some(_) => return None,
            None => (spec, None),
        };
        if body.is_empty() {
            return None;
        }
        let matcher = if let Ok(id) = body.parse::<u32>() {
            if id == 0 {
                return None;
            }
            Matcher::Id(id)
        } else if let Some(prefix) = body.strip_suffix('*') {
            if prefix.is_empty() {
                return None;
            }
            Matcher::Prefix(prefix.to_string())
        } else {
            Matcher::Name(body.to_string())
        };
        Some(FaultRule { matcher, remaining })
    }

    fn fires(rules: &mut [FaultRule], format: u32, name: &str) -> bool {
        for rule in rules {
            if !rule.matcher.matches(format, name) {
                continue;
            }
            match &mut rule.remaining {
                Some(0) => continue,
                Some(left) => {
                    *left -= 1;
                    return true;
                }
                None => return true,
            }
        }
        false
    }

    pub fn fail_alloc(format: u32, name: &str) -> bool {
        enabled() && fires(&mut shared_lock(&FAULTS).allocation, format, name)
    }

    pub fn fail_commit(format: u32, name: &str) -> bool {
        enabled() && fires(&mut shared_lock(&FAULTS).commit, format, name)
    }

    struct EventHandle(usize);

    impl EventHandle {
        fn duplicate(handle: HANDLE) -> Result<Self, ClipError> {
            let mut duplicate = HANDLE::default();
            unsafe {
                DuplicateHandle(
                    GetCurrentProcess(),
                    handle,
                    GetCurrentProcess(),
                    &mut duplicate,
                    0,
                    false,
                    DUPLICATE_SAME_ACCESS,
                )
                .map_err(|_| win32_error("DuplicateHandle(regression event)"))?;
            }
            Ok(Self(duplicate.0 as usize))
        }

        fn raw(&self) -> HANDLE {
            HANDLE(self.0 as *mut _)
        }
    }

    impl Drop for EventHandle {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.raw()) };
        }
    }

    struct EventGate {
        entered: EventHandle,
        release: EventHandle,
    }

    static AFTER_SNAPSHOT: Mutex<Option<Arc<EventGate>>> = Mutex::new(None);
    static BEFORE_RESTORE: Mutex<Option<Arc<EventGate>>> = Mutex::new(None);
    static AFTER_PUBLICATION_CLOSE: Mutex<Option<Arc<EventGate>>> = Mutex::new(None);

    fn gate_slot(name: &str) -> Result<&'static Mutex<Option<Arc<EventGate>>>, ClipError> {
        match name {
            GATE_AFTER_SNAPSHOT => Ok(&AFTER_SNAPSHOT),
            GATE_BEFORE_RESTORE => Ok(&BEFORE_RESTORE),
            GATE_AFTER_PUBLICATION_CLOSE => Ok(&AFTER_PUBLICATION_CLOSE),
            _ => Err(ClipError::Win32(format!(
                "unknown clipboard regression gate `{name}`"
            ))),
        }
    }

    pub struct GateScope {
        slot: &'static Mutex<Option<Arc<EventGate>>>,
    }

    impl Drop for GateScope {
        fn drop(&mut self) {
            if let Some(value) = shared_lock(self.slot).take() {
                // Abort/early-return cleanup releases an already waiting hook.
                // Its Arc keeps the duplicate HANDLEs alive through the wait.
                let _ = unsafe { SetEvent(value.release.raw()) };
            }
        }
    }

    /// The gate owns duplicate HANDLEs through any in-flight hook. Signal
    /// `entered`, perform the interleaving, then signal `release`.
    pub fn set_gate(name: &str, entered: HANDLE, release: HANDLE) -> Result<GateScope, ClipError> {
        require_enabled()?;
        if entered.is_invalid() || release.is_invalid() {
            return Err(ClipError::Win32(
                "regression gate requires two event handles".to_string(),
            ));
        }
        let slot = gate_slot(name)?;
        let mut value = shared_lock(slot);
        if value.is_some() {
            return Err(ClipError::Win32(
                "a regression gate scope is already active".to_string(),
            ));
        }
        *value = Some(Arc::new(EventGate {
            entered: EventHandle::duplicate(entered)?,
            release: EventHandle::duplicate(release)?,
        }));
        Ok(GateScope { slot })
    }

    pub fn gate(name: &str, budget_ms: u64) -> Result<(), ClipError> {
        if !ENABLED.load(Ordering::SeqCst) {
            return Ok(());
        }
        validate_private_station()?;
        let value = shared_lock(gate_slot(name)?).as_ref().map(Arc::clone);
        let Some(value) = value else {
            return Ok(());
        };
        unsafe {
            SetEvent(value.entered.raw())
                .map_err(|_| win32_error("SetEvent(regression gate entered)"))?;
            let started = now_ms();
            loop {
                let remaining = budget_ms.saturating_sub(now_ms().wrapping_sub(started));
                let result = MsgWaitForMultipleObjectsEx(
                    Some(&[value.release.raw()]),
                    remaining.min(u64::from(u32::MAX - 1)) as u32,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                if result == WAIT_OBJECT_0 {
                    break;
                }
                if result.0 == WAIT_OBJECT_0.0 + 1 && remaining != 0 {
                    // EmptyClipboard synchronously notifies the live owner.
                    // The rendezvous must service that message while another
                    // fixture writes, without extending its original budget.
                    drain_messages();
                    continue;
                }
                return Err(ClipError::Win32(format!(
                    "regression gate `{name}` did not release within {budget_ms} ms (wait {})",
                    result.0
                )));
            }
        }
        Ok(())
    }

    /// Advance this session to its exact lifetime boundary without sleeping.
    /// Wrapping arithmetic also works on a fresh-boot small GetTickCount64.
    pub fn expire_session(session: &PasteSession) -> Result<(), ClipError> {
        require_enabled()?;
        shared_lock(&session.shared.state).published_ms = now_ms().wrapping_sub(MAX_PASTE_MS);
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn invalid_fault_rules_are_errors_not_silently_skipped() {
            for raw in ["*", "0", "13,", "13@sometimes", ",CF_UNICODETEXT"] {
                assert!(parse_rules(raw).is_err(), "invalid rule accepted: {raw}");
            }
        }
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
/// (§7). Refuses with `unsupported_clipboard_format` when any present
/// representation cannot be duplicated (including a delayed format that
/// cannot render), with `snapshot_too_large` over the 32 MiB cap, and with
/// `materialization_timeout` when the helper outlives its budget. The helper
/// never writes; this process's STA thread never runs a provider call.
pub fn live_snapshot() -> Result<Snapshot, ClipError> {
    let exe = std::env::current_exe().map_err(|err| {
        ClipError::Win32(format!("locating the materialize helper failed: {err}"))
    })?;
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
/// Re-read once to collect newly synthesized formats and a coherent settled
/// payload. Every returned sequence is sampled AFTER retrieval while locked.
fn helper_snapshot_open() -> Result<Snapshot, ClipError> {
    for _attempt in 0..2 {
        let before = unsafe { GetClipboardSequenceNumber() };
        let (blobs, synthesised) = read_clipboard_formats()?;
        let after = unsafe { GetClipboardSequenceNumber() };
        if after == before {
            return Ok(Snapshot {
                seq: after,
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
        if formats.is_empty() {
            return Ok((Vec::new(), Vec::new()));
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
        let mut total_bytes = 0usize;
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
            match read_format_bytes(format, total_bytes) {
                Ok(Some(bytes)) => {
                    total_bytes += bytes.len();
                    blobs.push(FormatBlob {
                        format,
                        name,
                        bytes,
                    });
                }
                Ok(None) => {
                    // The system would not hand over a handle for this
                    // representation (a delayed format that did not render,
                    // or no data): never guess at it.
                    return Err(ClipError::UnsupportedFormat { format, name });
                }
                Err(err) => return Err(err),
            }
        }
        Ok((blobs, synthesised))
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
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    })
}

/// Publish eager text with the privacy markers and a nonce-data marker.
/// Snapshot and preallocate both publication and rollback before mutation.
/// Failed rollback retains the complete original in RAM and reports failure.
pub fn live_publish_text(text: &str) -> Result<Publication, ClipError> {
    preflight_text(text)?;
    let snapshot = Arc::new(live_snapshot()?);
    let identity = PublicationIdentity::new()?;
    let owned: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let identity_for_write = identity.clone();
    let snapshot_for_write = Arc::clone(&snapshot);
    let (seq, owner, restore_handles) = run_on_sta_thread(move |hwnd| unsafe {
        let prepared = prepare_text_publication(&identity_for_write, &owned)?;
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
            return Err(restore_failure(
                &snapshot_for_write,
                Vec::new(),
                "CloseClipboard(publication) failed; original retained".to_string(),
            ));
        }
        let rollback = published?;
        let seq = finalize_publication(hwnd, &identity_for_write, &snapshot_for_write)?;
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

/// Seal the sequence after CloseClipboard's own synthesized-format writes.
/// The unique owner window must remain alive through both ownership checks.
/// A foreign copy in this gap loses authorization; never adopt its sequence
/// or retrieve a possibly delayed marker from a foreign owner.
unsafe fn finalize_publication(
    hwnd: HWND,
    identity: &PublicationIdentity,
    snapshot: &Arc<Snapshot>,
) -> Result<u32, ClipError> {
    unsafe {
        regression_hooks::gate(regression_hooks::GATE_AFTER_PUBLICATION_CLOSE, 5_000)
            .map_err(|err| restore_failure(snapshot, Vec::new(), err.describe()))?;
        if hwnd.is_invalid() || owner_claim(hwnd.0 as isize) != OwnerClaim::ThisSession {
            return Err(ClipError::ClipboardChanged);
        }
        open_clipboard(hwnd)
            .map_err(|err| restore_failure(snapshot, Vec::new(), err.describe()))?;
        let result = (|| {
            if owner_claim(hwnd.0 as isize) != OwnerClaim::ThisSession
                || !marker_nonce_matches(identity.marker_format, &identity.nonce)?
            {
                Err(ClipError::ClipboardChanged)
            } else {
                Ok(GetClipboardSequenceNumber())
            }
        })();
        if CloseClipboard().is_err() {
            return Err(restore_failure(
                snapshot,
                Vec::new(),
                "CloseClipboard(publication seal) failed; original retained".to_string(),
            ));
        }
        result.map_err(|err| match err {
            ClipError::ClipboardChanged => err,
            _ => restore_failure(snapshot, Vec::new(), err.describe()),
        })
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
    unsafe {
        let (current, marker, owner) = observe_guard(guard);
        let decision = decide_guard(guard, current, marker, owner);
        if decision != RestoreDecision::Restore {
            return Ok(decision);
        }
        regression_hooks::gate(regression_hooks::GATE_BEFORE_RESTORE, 5_000)
            .map_err(|err| restore_failure(snapshot, Vec::new(), err.describe()))?;
        open_clipboard(hwnd).map_err(|err| {
            restore_failure(
                snapshot,
                prepared
                    .iter()
                    .map(|item| (item.format, item.name.clone()))
                    .collect(),
                err.describe(),
            )
        })?;
        // A newer copy may arrive between the first check and obtaining the
        // clipboard lock. Re-check while nobody else can replace its contents.
        let result = match decide_locked_guard(guard) {
            Ok(RestoreDecision::Restore) => restore_open(snapshot, prepared),
            Ok(decision) => Ok(decision),
            Err(err) => Err(restore_failure(snapshot, Vec::new(), err.describe())),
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
    let guard = RestoreGuard::Capture { seq: snapshot.seq };
    let owned = Arc::clone(snapshot);
    run_on_sta_thread(move |hwnd| unsafe {
        let prepared = prepare_restore(&owned)?;
        restore_guarded(hwnd, &owned, &guard, prepared)
    })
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

/// Short settlement cap after zero or partial chord insertion. Partial input
/// can already contain Ctrl/V down, so this cap is not proof of no consumption.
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
    /// SendInput inserted fewer than the four chord events.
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
    /// Zero or partial chord insertion.
    chord_failed: bool,
    /// Monotonic times of eligible render requests.
    receipts: Vec<u64>,
    /// Another process took clipboard ownership.
    ownership_lost: bool,
    /// The session was dropped without being finished.
    cancelled: bool,
    /// Set under this SAME mutex before the owner performs native restoration.
    /// Admission and SendInput cannot overlap our own settle/restore.
    settling: bool,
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
            settling: false,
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

    fn inputs(&self, now: u64) -> WaitInputs {
        WaitInputs {
            elapsed_since_publish_ms: now.wrapping_sub(self.published_ms),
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
    /// The promised Unicode handle is allocated before the initial empty.
    render_handle: Mutex<Option<Prepared>>,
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
    /// Snapshot the clipboard strictly, then publish `text` as a delayed-render
    /// promise with the §7 privacy and publication markers.
    ///
    /// Every present representation is duplicated before anything is mutated,
    /// so a refusal (`unsupported_clipboard_format`, `snapshot_too_large`) is
    /// a refusal to paste with the clipboard exactly as it was. Returns once
    /// the publication is on the clipboard and the owner is pumping.
    pub fn begin(text: &str) -> Result<Self, ClipError> {
        preflight_text(text)?;
        let paste_text = clipboard_text(text);
        let mut units: Vec<u16> = paste_text.encode_utf16().collect();
        units.push(0); // CF_UNICODETEXT is NUL-terminated.
        let shared = Arc::new(PasteShared {
            paste_text,
            text: units,
            state: Mutex::new(PasteState::new(now_ms())),
            identity: PublicationIdentity::new()?,
            owner_hwnd: AtomicIsize::new(0),
            expected_seq: AtomicU32::new(0),
            snapshot: Mutex::new(None),
            restore_handles: Mutex::new(None),
            render_handle: Mutex::new(None),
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
            // Publication may have failed after EmptyClipboard. A failed
            // rollback is returned honestly as RestoreFailed with the bytes.
            Ok(Err(err)) => {
                retain_recovery_error(&err);
                Err(err)
            }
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
        let mut state = shared_lock(&self.shared.state);
        let expected = self.shared.expected_seq.load(Ordering::SeqCst);
        let owner = self.shared.owner_hwnd.load(Ordering::SeqCst);
        if !state.can_inject(now_ms()) || owner_claim(owner) != OwnerClaim::ThisSession {
            state.cancelled = true;
            return Err(ClipError::ClipboardChanged);
        }
        let guard = RestoreGuard::Publication {
            marker_format: self.shared.identity.marker_format,
            nonce: self.shared.identity.nonce,
            expected_seq: expected,
            owner,
        };
        if let Err(err) = open_clipboard(HWND::default()) {
            state.cancelled = true;
            return Err(err);
        }
        let authorized = unsafe { decide_locked_guard(&guard) };
        // The target must be able to open the clipboard upon input. Release
        // the native lock here; the state mutex still prevents OUR restore.
        let closed = unsafe { CloseClipboard() };
        let authorized = match authorized {
            Ok(decision) => decision,
            Err(err) => {
                state.cancelled = true;
                return Err(err);
            }
        };
        if closed.is_err() {
            state.cancelled = true;
            return Err(win32_error("CloseClipboard(injection proof)"));
        }
        if authorized != RestoreDecision::Restore
            || !state.can_inject(now_ms())
            || owner_claim(owner) != OwnerClaim::ThisSession
            || unsafe { GetClipboardSequenceNumber() } != expected
        {
            state.cancelled = true;
            return Err(ClipError::ClipboardChanged);
        }
        if !admit() {
            state.cancelled = true;
            return Ok(None);
        }
        state.injected_ms = Some(now_ms());
        let count = send();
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
    if let Err(err) = &outcome {
        retain_recovery_error(err);
    }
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
        shared.owner_hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
        // §7: the strict snapshot runs in the killable helper, before this
        // process writes anything. A delayed provider can stall the helper
        // (bounded by its budget), never this STA thread, and the snapshot is
        // refused rather than partially read. The gate after it lets the
        // isolated regression copy something newer in the window between
        // snapshot and publication; in a normal run the gate is inert.
        let snapshot = match live_snapshot() {
            Ok(snapshot) => snapshot,
            Err(err) => {
                let _ = published.send(Err(err.clone()));
                return Err(err);
            }
        };
        if let Err(err) = regression_hooks::gate(regression_hooks::GATE_AFTER_SNAPSHOT, 5_000) {
            let _ = published.send(Err(err.clone()));
            return Err(err);
        }
        *shared_lock(&shared.snapshot) = Some(Arc::new(snapshot));
        let snapshot = shared_lock(&shared.snapshot);
        let published_result = snapshot
            .as_ref()
            .ok_or_else(|| ClipError::Win32("clipboard snapshot missing".to_string()))
            .and_then(|saved| publish_paste_text(hwnd, saved, shared));
        drop(snapshot);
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
unsafe fn publish_paste_text(
    hwnd: HWND,
    snapshot: &Arc<Snapshot>,
    shared: &PasteShared,
) -> Result<u32, ClipError> {
    unsafe {
        let markers = prepare_markers(&shared.identity)?;
        let rollback = prepare_restore(snapshot)?;
        let render = Prepared::new(
            F_UNICODETEXT,
            "CF_UNICODETEXT".to_string(),
            wide_bytes(&shared.text),
        )?;
        open_clipboard(hwnd)?;
        let mut emptied = false;
        let result = (|| -> Result<u32, ClipError> {
            // A newer user copy between snapshot and publication must win.
            // Checked while the clipboard is held open, so nothing can slip
            // between this check and the mutation it guards.
            if GetClipboardSequenceNumber() != snapshot.seq {
                return Err(ClipError::ClipboardChanged);
            }
            EmptyClipboard().map_err(|_| win32_error("EmptyClipboard"))?;
            emptied = true;
            register_delayed_format(CF_UNICODETEXT.0 as u32)?;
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
                *shared_lock(&shared.restore_handles) = Some(rollback);
                *shared_lock(&shared.render_handle) = Some(render);
                Ok(seq)
            }
            Err(err) if emptied => match rollback_into_open_clipboard(rollback, snapshot) {
                Ok(()) => Err(err),
                Err(restore_err) => Err(restore_err),
            },
            Err(err) => Err(err),
        };
        if CloseClipboard().is_err() {
            return Err(restore_failure(
                snapshot,
                Vec::new(),
                "CloseClipboard(paste publication) failed; original retained".to_string(),
            ));
        }
        result?;
        let seq = finalize_publication(hwnd, &shared.identity, snapshot)?;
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
        let receipt = {
            let mut state = shared_lock(&shared.state);
            state.settling = true;
            state.has_counted_receipt()
        };
        let snapshot = shared_lock(&shared.snapshot);
        let Some(snapshot) = snapshot.as_ref() else {
            // Publication never happened, so there is nothing of the user's on
            // the clipboard to put back.
            return Ok(PasteResult {
                receipt,
                restore: RestoreDecision::DeferUnobserved,
            });
        };
        let guard = RestoreGuard::Publication {
            marker_format: shared.identity.marker_format,
            nonce: shared.identity.nonce,
            expected_seq: shared.expected_seq.load(Ordering::SeqCst),
            owner: shared.owner_hwnd.load(Ordering::SeqCst),
        };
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
        let restore = match restore_guarded(hwnd, snapshot, &guard, prepared) {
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
        Ok(PasteResult { receipt, restore })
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
                        && render_prepared(&shared)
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
                    shared_lock(&shared.render_handle).take();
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

/// Transfer the preallocated promised block. On failure it remains owned and
/// available for another real provider request; no allocation follows Empty.
unsafe fn render_prepared(shared: &PasteShared) -> bool {
    let mut slot = shared_lock(&shared.render_handle);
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

/// Render the promised Unicode representation. A receipt requires a successful
/// render requested after injection was marked; it does not identify the reader.
unsafe fn render_request(shared: &Arc<PasteShared>, format: u32) {
    unsafe {
        if format != CF_UNICODETEXT.0 as u32 {
            // Only the Unicode text was promised. Answering some other format
            // would be a substitute the consumer never asked to be trusted
            // with.
            return;
        }
        let receipt_at = {
            let state = shared_lock(&shared.state);
            state.injected_ms.map(|_| now_ms())
        };
        // The clipboard is open — the system opened it on our behalf for this
        // request, which is exactly the delayed-rendering contract.
        if !render_prepared(shared) {
            // A failed render cannot prove that any text was consumed.
            return;
        }
        if let Some(at) = receipt_at {
            shared_lock(&shared.state).record_receipt(at);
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
