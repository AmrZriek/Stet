//! UIA element resolution and text capture for the probe (P2-SCOPE §4, §9.1).
//!
//! Every call here is a documented UI Automation client call. Two rules from the issued
//! contract drive the shape of this module:
//!
//! * the sidecar never guesses a range — an unresolved range is `ambiguous`, a control
//!   without a usable text/selection pattern is `unsupported`;
//! * the sidecar never touches the clipboard and never sends input, so the console-host
//!   refusal (`terminal`) is reported, never acted on.

use core::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{
    SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationCondition, IUIAutomationElement, IUIAutomationSelectionPattern,
    IUIAutomationTextPattern, IUIAutomationTextRange, IUIAutomationValuePattern,
    SupportedTextSelection_None, TextPatternRangeEndpoint, TextPatternRangeEndpoint_End,
    TextPatternRangeEndpoint_Start, TreeScope_Children, UIA_ListControlTypeId,
    UIA_ListItemControlTypeId, UIA_SelectionPatternId, UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::Controls::{EM_GETSEL, EM_SETSEL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsChild, IsWindow,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW,
};

use crate::outcomes::{self, ErrorCode, Outcome};
use crate::proto::{
    Answer, CaptureArgs, Deadline, DumpArgs, Json, ReadRangeArgs, jarr, jbool, jint, jobj, jstr,
    juint,
};
use crate::sha256;

/// Largest tree serialized for `dump_element`: bounds both recursion and node count so a
/// hostile tree cannot exhaust the response budget.
pub const MAX_DUMP_DEPTH: u32 = 8;
pub const MAX_DUMP_NODES: usize = 512;

/// Identity of a resolved element: the observable parts of the §7 target token.
pub struct Identity {
    pub pid: u32,
    pub hwnd: u64,
    pub runtime_id: Vec<i32>,
    pub control_type_id: i32,
    pub class_name: String,
    pub name: String,
    pub automation_id: String,
    pub is_password: bool,
}

impl Identity {
    pub fn to_pairs(&self) -> Vec<(&'static str, Json)> {
        vec![
            ("pid", juint(self.pid as u64)),
            ("hwnd", juint(self.hwnd)),
            (
                "element_runtime_id",
                jarr(
                    self.runtime_id
                        .iter()
                        .map(|value| jint(*value as i64))
                        .collect(),
                ),
            ),
            (
                "control_type",
                jstr(outcomes::control_type_name(self.control_type_id)),
            ),
            ("control_type_id", jint(self.control_type_id as i64)),
            ("class_name", jstr(&self.class_name)),
            ("name", jstr(&self.name)),
            ("automation_id", jstr(&self.automation_id)),
            ("is_password", jbool(self.is_password)),
        ]
    }
}

fn hwnd_from_u64(value: u64) -> HWND {
    HWND(value as usize as *mut c_void)
}

fn hwnd_to_u64(hwnd: HWND) -> u64 {
    hwnd.0 as usize as u64
}

fn bstr_text(value: windows::core::BSTR) -> String {
    value.to_string()
}

/// Window class name of `hwnd` (`GetClassNameW`); `None` when the call reports failure.
pub fn window_class(hwnd: HWND) -> Option<String> {
    let mut buffer = [0u16; 256];
    let written = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if written <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..written as usize]))
}

/// Owning process of `hwnd`; `None` when the thread id or process id is unavailable,
/// which means the window is gone.
pub fn window_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0u32;
    let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if thread == 0 || pid == 0 {
        None
    } else {
        Some(pid)
    }
}

/// Result of reading a process token's mandatory label.
enum Integrity {
    Rid(u32),
    Denied,
    Unknown,
}

/// `OpenProcess` + `OpenProcessToken` for the target process. `PROCESS_QUERY_LIMITED_INFORMATION`
/// is the documented minimal right and is granted across integrity levels, so a denial here
/// is a real access denial, not an artefact of asking for too much.
fn process_integrity(pid: u32) -> Integrity {
    let process = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(handle) => handle,
        Err(_) => return Integrity::Denied,
    };
    let result = token_integrity(process);
    let _ = unsafe { CloseHandle(process) };
    result
}

fn token_integrity(process: HANDLE) -> Integrity {
    let mut token = HANDLE::default();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.is_err() {
        return Integrity::Denied;
    }
    let mut buffer = [0u8; 256];
    let mut returned = 0u32;
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr() as *mut c_void),
            buffer.len() as u32,
            &mut returned,
        )
    }
    .is_ok();
    let _ = unsafe { CloseHandle(token) };
    if !ok || (returned as usize) < core::mem::size_of::<TOKEN_MANDATORY_LABEL>() {
        return Integrity::Unknown;
    }
    // TOKEN_MANDATORY_LABEL begins with a SID_AND_ATTRIBUTES; the buffer is byte-aligned,
    // so the read is unaligned by construction.
    let label: TOKEN_MANDATORY_LABEL =
        unsafe { core::ptr::read_unaligned(buffer.as_ptr() as *const TOKEN_MANDATORY_LABEL) };
    if label.Label.Sid.0.is_null() {
        return Integrity::Unknown;
    }
    let count = unsafe { GetSidSubAuthorityCount(label.Label.Sid) };
    if count.is_null() {
        return Integrity::Unknown;
    }
    // A mandatory label SID carries the integrity RID as its last subauthority.
    let count = unsafe { *count };
    if count == 0 {
        return Integrity::Unknown;
    }
    let rid = unsafe { GetSidSubAuthority(label.Label.Sid, (count - 1) as u32) };
    if rid.is_null() {
        return Integrity::Unknown;
    }
    Integrity::Rid(unsafe { *rid })
}

/// Integrity level of the sidecar itself, used as the comparison baseline for `elevated`.
fn self_integrity() -> Integrity {
    token_integrity(unsafe { GetCurrentProcess() })
}

/// Runtime id of the element (`GetRuntimeId`), freed with `SafeArrayDestroy` as the
/// documented contract requires.
fn runtime_id_of(element: &IUIAutomationElement) -> windows::core::Result<Vec<i32>> {
    let array = unsafe { element.GetRuntimeId() }?;
    if array.is_null() {
        return Ok(Vec::new());
    }
    let values = unsafe { read_int_safearray(array) };
    let _ = unsafe { SafeArrayDestroy(array) };
    values
}

fn bounded_safearray_count(low: i32, high: i32) -> usize {
    (i64::from(high) - i64::from(low) + 1).clamp(0, 64) as usize
}

/// Reads a 1-based `VT_I4` SAFEARRAY. The length is capped so a malformed array cannot
/// allocate without bound. Negative lower bounds are legal.
unsafe fn read_int_safearray(array: *const SAFEARRAY) -> windows::core::Result<Vec<i32>> {
    let low = unsafe { SafeArrayGetLBound(array, 1) }?;
    let high = unsafe { SafeArrayGetUBound(array, 1) }?;
    let mut values = Vec::new();
    let count = bounded_safearray_count(low, high);
    for offset in 0..count {
        let index = low + offset as i32;
        let mut value: i32 = 0;
        unsafe { SafeArrayGetElement(array, &index, &mut value as *mut i32 as *mut c_void) }?;
        values.push(value);
    }
    Ok(values)
}

fn identity_of(element: &IUIAutomationElement) -> windows::core::Result<Identity> {
    let pid = unsafe { element.CurrentProcessId() }? as u32;
    let control_type = unsafe { element.CurrentControlType() }?;
    // Identity and protection checks must be readable; empty strings returned
    // successfully by the provider remain valid, but failed reads are not proof.
    let class_name = bstr_text(unsafe { element.CurrentClassName() }?);
    let name = unsafe { element.CurrentName() }
        .map(bstr_text)
        .unwrap_or_default();
    let automation_id = bstr_text(unsafe { element.CurrentAutomationId() }?);
    let is_password = unsafe { element.CurrentIsPassword() }?.as_bool();
    let hwnd = unsafe { element.CurrentNativeWindowHandle() }
        .map(hwnd_to_u64)
        .unwrap_or(0);
    let runtime_id = runtime_id_of(element).unwrap_or_default();
    Ok(Identity {
        pid,
        hwnd,
        runtime_id,
        control_type_id: control_type.0,
        class_name,
        name,
        automation_id,
        is_password,
    })
}

fn hresult_text(error: &windows::core::Error) -> String {
    format!("0x{:08x}", error.code().0 as u32)
}

fn failure_pairs(
    hwnd: HWND,
    pid: u32,
    error: &windows::core::Error,
    detail: &str,
) -> Vec<(&'static str, Json)> {
    vec![
        ("hwnd", juint(hwnd_to_u64(hwnd))),
        ("pid", juint(pid as u64)),
        ("hresult", jstr(hresult_text(error))),
        ("detail", jstr(detail)),
    ]
}

/// Turns a failed element-scoped call into the documented outcome where one is fixed,
/// and into a typed transport failure otherwise.
fn answer_from_error(error: &windows::core::Error, hwnd: HWND, pid: u32, detail: &str) -> Answer {
    let code = outcomes::classify_hresult(error.code().0);
    let data = jobj(failure_pairs(hwnd, pid, error, detail));
    match code {
        ErrorCode::AccessDenied => Answer::captured(Outcome::Denied, data),
        ErrorCode::TargetLost => Answer::captured(Outcome::TargetLost, data),
        // Pattern absence is meaningful only for a pattern query. An invalid
        // argument in a property or range read must not authorize clipboard fallback.
        ErrorCode::NoTextPattern => Answer::failed(ErrorCode::UiaError, Some(data)),
        other => Answer::failed(other, Some(data)),
    }
}

fn timeout_answer(hwnd: u64, pid: u32, deadline: &Deadline, stage: &'static str) -> Answer {
    Answer::captured(
        Outcome::Timeout,
        jobj(vec![
            ("hwnd", juint(hwnd)),
            ("pid", juint(pid as u64)),
            ("deadline_remaining_ms", juint(deadline.remaining_ms())),
            ("stage", jstr(stage)),
        ]),
    )
}

/// Window-level checks shared by every capture-shaped request: existence, console-host
/// class, process identity and integrity level. All of them are documented Win32 queries;
/// no synthetic input or clipboard access happens anywhere in this module.
fn preflight_window(
    hwnd_value: u64,
    pid: u32,
    deadline: &Deadline,
) -> Result<(HWND, String), Answer> {
    if deadline.expired() {
        return Err(timeout_answer(
            hwnd_value,
            pid,
            deadline,
            "before_window_checks",
        ));
    }
    let hwnd = hwnd_from_u64(hwnd_value);
    if hwnd.is_invalid() {
        return Err(Answer::failed(
            ErrorCode::InvalidArg,
            Some(jobj(vec![("detail", jstr("hwnd is null"))])),
        ));
    }
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err(Answer::captured(
            Outcome::TargetLost,
            jobj(vec![
                ("hwnd", juint(hwnd_to_u64(hwnd))),
                ("pid", juint(pid as u64)),
                (
                    "detail",
                    jstr("IsWindow reports that the window no longer exists"),
                ),
            ]),
        ));
    }
    let class_name = window_class(hwnd).unwrap_or_default();
    if outcomes::is_terminal_window_class(&class_name) {
        return Err(Answer::captured(
            Outcome::Terminal,
            jobj(vec![
                ("hwnd", juint(hwnd_to_u64(hwnd))),
                ("pid", juint(pid as u64)),
                ("class_name", jstr(&class_name)),
                (
                    "detail",
                    jstr("console host window class; refused before any Ctrl+C is sent"),
                ),
            ]),
        ));
    }
    match window_pid(hwnd) {
        Some(owner) if owner == pid => {}
        Some(other) => {
            return Err(Answer::captured(
                Outcome::TargetLost,
                jobj(vec![
                    ("hwnd", juint(hwnd_to_u64(hwnd))),
                    ("pid", juint(pid as u64)),
                    ("window_pid", juint(other as u64)),
                    (
                        "detail",
                        jstr("the window now belongs to a different process"),
                    ),
                ]),
            ));
        }
        None => {
            return Err(Answer::captured(
                Outcome::TargetLost,
                jobj(vec![
                    ("hwnd", juint(hwnd_to_u64(hwnd))),
                    ("pid", juint(pid as u64)),
                    (
                        "detail",
                        jstr("the window's owning process could not be read"),
                    ),
                ]),
            ));
        }
    }
    // Integrity comparison: the probe refuses when the target runs above its own level.
    match process_integrity(pid) {
        Integrity::Rid(target) => {
            if let Integrity::Rid(own) = self_integrity()
                && outcomes::integrity_is_higher(target, own)
            {
                return Err(Answer::captured(
                    Outcome::Elevated,
                    jobj(vec![
                        ("hwnd", juint(hwnd_to_u64(hwnd))),
                        ("pid", juint(pid as u64)),
                        ("target_integrity_rid", juint(target as u64)),
                        ("target_integrity", jstr(outcomes::integrity_label(target))),
                        ("probe_integrity_rid", juint(own as u64)),
                        ("probe_integrity", jstr(outcomes::integrity_label(own))),
                    ]),
                ));
            }
        }
        Integrity::Denied => {
            return Err(Answer::captured(
                Outcome::Denied,
                jobj(vec![
                    ("hwnd", juint(hwnd_to_u64(hwnd))),
                    ("pid", juint(pid as u64)),
                    (
                        "detail",
                        jstr("OpenProcess or OpenProcessToken was denied for the target"),
                    ),
                ]),
            ));
        }
        Integrity::Unknown => {
            return Err(Answer::failed(
                ErrorCode::UiaError,
                Some(jobj(vec![
                    ("hwnd", juint(hwnd_to_u64(hwnd))),
                    ("pid", juint(pid as u64)),
                    (
                        "reason",
                        jstr("the target integrity level could not be read"),
                    ),
                ])),
            ));
        }
    }
    if deadline.expired() {
        return Err(timeout_answer(
            hwnd_value,
            pid,
            deadline,
            "after_window_checks",
        ));
    }
    Ok((hwnd, class_name))
}

/// Resolves the window's UIA element and re-checks the process identity through UIA
/// itself (`CurrentProcessId`), which is the token's second independent source.
fn resolve_element(
    automation: &IUIAutomation,
    hwnd: HWND,
    pid: u32,
) -> Result<IUIAutomationElement, Answer> {
    let element = match unsafe { automation.ElementFromHandle(hwnd) } {
        Ok(element) => element,
        Err(error) => {
            return Err(answer_from_error(
                &error,
                hwnd,
                pid,
                "ElementFromHandle failed",
            ));
        }
    };
    match unsafe { element.CurrentProcessId() } {
        Ok(element_pid) if element_pid as u32 == pid => Ok(element),
        Ok(other) => Err(Answer::captured(
            Outcome::TargetLost,
            jobj(vec![
                ("hwnd", juint(hwnd_to_u64(hwnd))),
                ("pid", juint(pid as u64)),
                ("element_pid", juint(other as u32 as u64)),
                (
                    "detail",
                    jstr("the element's process no longer matches the request"),
                ),
            ]),
        )),
        Err(error) => Err(answer_from_error(
            &error,
            hwnd,
            pid,
            "CurrentProcessId failed",
        )),
    }
}

/// Obtains the TextPattern. A control without one is `unsupported` — the only outcome the
/// host may answer with a clipboard capture.
///
/// A control that does not support the pattern is not always reported through a
/// failure HRESULT: this build's list control answers `GetCurrentPattern` with
/// success and no pattern object, which the binding surfaces as an error whose
/// HRESULT is `S_OK`. "The call succeeded and there is nothing to bind to" is
/// exactly what *unsupported* means, so that case is a domain answer. Every
/// other failure HRESULT keeps its own outcome, so a provider that is broken
/// rather than incapable still reads as a transport failure.
fn text_pattern(
    element: &IUIAutomationElement,
    hwnd: HWND,
    pid: u32,
) -> Result<IUIAutomationTextPattern, Answer> {
    unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }
        .map_err(|error| answer_from_pattern_error(&error, hwnd, pid))
}

fn answer_from_pattern_error(error: &windows::core::Error, hwnd: HWND, pid: u32) -> Answer {
    let detail = "no usable text/selection pattern";
    if outcomes::is_absent_pattern(error.code().0)
        || outcomes::classify_hresult(error.code().0) == ErrorCode::NoTextPattern
    {
        Answer::captured(
            Outcome::Unsupported,
            jobj(failure_pairs(hwnd, pid, error, detail)),
        )
    } else {
        answer_from_error(error, hwnd, pid, detail)
    }
}

fn identity_pairs(
    identity: &Identity,
    window_class_name: &str,
    window_pid: u32,
    deadline: &Deadline,
) -> Vec<(&'static str, Json)> {
    let mut pairs = identity.to_pairs();
    pairs.push(("window_pid", juint(window_pid as u64)));
    pairs.push(("window_class", jstr(window_class_name)));
    pairs.push(("deadline_remaining_ms", juint(deadline.remaining_ms())));
    pairs
}

fn with_detail(mut pairs: Vec<(&'static str, Json)>, detail: &str) -> Vec<(&'static str, Json)> {
    pairs.push(("detail", jstr(detail)));
    pairs
}

/// Attach already-read metadata to a refusal without changing its classification.
fn with_capture_diagnostic(mut answer: Answer, key: &str, diagnostic: Json) -> Answer {
    if answer.outcome == Some(Outcome::Selected) {
        return answer;
    }
    match &mut answer.data {
        Some(Json::Obj(pairs)) => pairs.push((key.to_string(), diagnostic)),
        None => answer.data = Some(jobj(vec![(key, diagnostic)])),
        _ => {}
    }
    answer
}

fn range_json(start: i32, end: i32) -> Json {
    jobj(vec![
        ("start", jint(start as i64)),
        ("end", jint(end as i64)),
    ])
}

fn selection_support_name(value: i32) -> &'static str {
    match value {
        1 => "Single",
        2 => "Multiple",
        _ => "None",
    }
}

fn empty_selection_array_outcome(control_type_id: i32, supported_selection: i32) -> Outcome {
    if supported_selection == SupportedTextSelection_None.0
        || matches!(control_type_id, 50030 | 50032)
    {
        Outcome::Unsupported
    } else {
        Outcome::Empty
    }
}

/// Reads bounded provider text without replacing malformed UTF-16. Prefix
/// lengths come from the actual returned BSTR units, not lossy re-encoding.
fn read_range_text_capped(
    range: &IUIAutomationTextRange,
    max_units: i32,
) -> windows::core::Result<(String, usize)> {
    let raw = unsafe { range.GetText(max_units) }?;
    let units = raw.len();
    let text = strict_provider_text(&raw)?;
    Ok((text, units))
}

fn strict_provider_text(units: &[u16]) -> windows::core::Result<String> {
    String::from_utf16(units).map_err(|_| {
        windows::core::Error::from_hresult(windows::core::HRESULT(outcomes::E_INVALIDARG_HR))
    })
}

/// Reads a selection range, bounded by the capture cap.
fn read_range_text(range: &IUIAutomationTextRange) -> windows::core::Result<(String, usize)> {
    read_range_text_capped(range, outcomes::MAX_CAPTURE_UNITS)
}

/// Largest document (in UTF-16 code units) the probe reads whole.
///
/// Offsets are only resolved from a document that was obtained whole, and the
/// document travels in the same ≤1 MiB response frame as the selection: with
/// worst-case JSON escaping at six bytes per unit, one document at this bound
/// plus one selection at the capture cap still fits the frame. A longer
/// document is refused as a whole-read truncation, never read as its first
/// units and never reported complete.
pub const MAX_DOCUMENT_UNITS: usize = 65536;

/// One bounded whole-document read.
#[derive(Debug, PartialEq, Eq)]
pub struct DocumentRead {
    /// The whole document text; `None` exactly when it exceeds the bound.
    pub text: Option<String>,
    /// UTF-16 units the provider returned for the read.
    pub units: usize,
    /// True only when the whole document was obtained.
    pub complete: bool,
}

impl DocumentRead {
    /// Classify one `GetText(MAX_DOCUMENT_UNITS + 1)` result. The extra
    /// requested unit is the sentinel: receiving it proves the document
    /// continues past the bound, so the read is incomplete and its text is
    /// dropped rather than shipped as an apparent whole. A provider that
    /// returns more than it was asked for is also incomplete, never trimmed
    /// into an apparent whole.
    pub fn from_units(text: String, returned_units: usize) -> DocumentRead {
        if returned_units > MAX_DOCUMENT_UNITS {
            DocumentRead {
                text: None,
                units: returned_units,
                complete: false,
            }
        } else {
            DocumentRead {
                text: Some(text),
                units: returned_units,
                complete: true,
            }
        }
    }
}

fn read_document(document: &IUIAutomationTextRange) -> windows::core::Result<DocumentRead> {
    let (text, units) = read_range_text_capped(document, MAX_DOCUMENT_UNITS as i32 + 1)?;
    Ok(DocumentRead::from_units(text, units))
}

/// UTF-16 units from the document start to one endpoint of `selection`.
///
/// The measure is a provider length, not arithmetic on endpoint comparison:
/// a document clone is collapsed onto the document start, its end is moved
/// onto the selection endpoint (`MoveEndpointByRange` moves an endpoint onto
/// another endpoint's position), and the clone's own `GetText` length is
/// taken. No text search and no endpoint-distance assumption is involved, so
/// repeated text cannot make a real selection ambiguous.
fn endpoint_prefix_units(
    document: &IUIAutomationTextRange,
    selection: &IUIAutomationTextRange,
    endpoint: TextPatternRangeEndpoint,
) -> windows::core::Result<usize> {
    let prefix = unsafe { document.Clone() }?;
    unsafe { prefix.MoveEndpointByRange(TextPatternRangeEndpoint_End, selection, endpoint) }?;
    let (_text, units) = read_range_text_capped(&prefix, MAX_DOCUMENT_UNITS as i32 + 1)?;
    Ok(units)
}

/// Where a selection sits in its document, in UTF-16 code units.
#[derive(Debug, PartialEq, Eq)]
pub enum SelectionOffsets {
    /// One forward range.
    Range { start: i32, end: i32 },
    /// The selection does not pin a single position. Never guessed.
    Ambiguous(String),
}

/// Pure: resolve the two measured document-prefix lengths into one contiguous
/// selection range.
///
/// The document slice between the measured endpoints must equal the selected
/// text exactly in UTF-16 units. Equal prefixes, a prefix past the document,
/// or a slice that does not equal the selection are all `ambiguous`: the
/// measured endpoints could not be validated, and a text search is never the
/// fallback.
pub fn resolve_endpoint_offsets(
    document: &[u16],
    first_prefix_units: usize,
    second_prefix_units: usize,
    selected: &[u16],
) -> SelectionOffsets {
    if selected.is_empty() {
        return SelectionOffsets::Ambiguous("a zero-length selection has no range".to_string());
    }
    if first_prefix_units > second_prefix_units {
        return SelectionOffsets::Ambiguous("selection endpoints were reversed".to_string());
    }
    let low = first_prefix_units;
    let high = second_prefix_units;
    let (Ok(low_i32), Ok(high_i32)) = (i32::try_from(low), i32::try_from(high)) else {
        return SelectionOffsets::Ambiguous(format!(
            "measured endpoint {high} exceeds the UIA character range"
        ));
    };
    if !range_matches_text(document, low_i32, high_i32, selected) {
        return SelectionOffsets::Ambiguous(format!(
            "the document does not hold the selected text between the measured endpoints {low}..{high}"
        ));
    }
    SelectionOffsets::Range {
        start: low_i32,
        end: high_i32,
    }
}

/// Classification when a provider's `TextPattern` endpoint measurement disagrees
/// with `DocumentRange.GetText()`.
#[derive(Debug, PartialEq, Eq)]
pub enum TextPatternMismatch {
    /// `selected` occurs at exactly one UTF-16 slice in `document`, so its
    /// range is uniquely determined even when `MoveEndpointByRange` drifted.
    UniqueMatch { start: i32, end: i32 },
    /// The provider's `DocumentRange` / endpoint API cannot map its own
    /// non-empty selection; route to `Outcome::Unsupported` so the host's
    /// guarded clipboard fallback can run instead of dead-ending on `ambiguous`.
    UnusablePattern { stage: &'static str, detail: String },
    /// `selected` occurs multiple times and the provider's endpoints could
    /// not pick one; never guess between repeated occurrences.
    Ambiguous { stage: &'static str, detail: String },
}

/// Pure: classify a `TextPattern` endpoint mismatch without guessing among
/// repeated occurrences.
pub fn classify_text_pattern_mismatch(
    document: &[u16],
    start_prefix: usize,
    end_prefix: usize,
    selected: &[u16],
    primary_reason: &str,
) -> TextPatternMismatch {
    if selected.is_empty() {
        return TextPatternMismatch::Ambiguous {
            stage: "text_pattern_empty_selection",
            detail: primary_reason.to_string(),
        };
    }
    let mut match_pos: Option<usize> = None;
    let mut multiple = false;
    if selected.len() <= document.len() {
        for (pos, window) in document.windows(selected.len()).enumerate() {
            if window == selected {
                if match_pos.is_some() {
                    multiple = true;
                    break;
                }
                match_pos = Some(pos);
            }
        }
    }
    match (match_pos, multiple) {
        (None, _) => TextPatternMismatch::UnusablePattern {
            stage: "text_pattern_document_mismatch",
            detail: format!("{primary_reason}; selected text does not appear in DocumentRange"),
        },
        (Some(pos), false) => {
            if let (Ok(start), Ok(end)) = (i32::try_from(pos), i32::try_from(pos + selected.len()))
            {
                TextPatternMismatch::UniqueMatch { start, end }
            } else {
                TextPatternMismatch::Ambiguous {
                    stage: "text_pattern_range_overflow",
                    detail: primary_reason.to_string(),
                }
            }
        }
        (Some(_), true) => {
            if start_prefix == 0 && end_prefix == 0 {
                TextPatternMismatch::UnusablePattern {
                    stage: "text_pattern_endpoints_unusable",
                    detail: format!(
                        "{primary_reason}; provider returned zero prefix for both endpoints of a non-empty selection"
                    ),
                }
            } else {
                TextPatternMismatch::Ambiguous {
                    stage: "text_pattern_ambiguous_repeated",
                    detail: format!("{primary_reason} (offsets_source=document_prefix)"),
                }
            }
        }
    }
}

/// Pure: does `document[start..end]` hold exactly `selected`? Out-of-bounds,
/// reversed and negative bounds are all a mismatch, never a clipped read.
pub fn range_matches_text(document: &[u16], start: i32, end: i32, selected: &[u16]) -> bool {
    if start < 0 || end < start {
        return false;
    }
    let (Ok(start), Ok(end)) = (usize::try_from(start), usize::try_from(end)) else {
        return false;
    };
    document.get(start..end) == Some(selected)
}

/// Bounds a value control reports, resolved against its current value.
#[derive(Debug, PartialEq, Eq)]
pub enum ValueRange {
    /// A caret with no selection: §4's positively `empty`.
    Empty(i32),
    /// A forward range in UTF-16 code units.
    Selected(i32, i32),
    /// Bounds the value cannot account for. Never guessed into a read.
    Ambiguous(String),
}

/// Pure: `EM_GETSEL` documents its second bound as -1 for "to the end of the
/// text". Every other bound must fall inside the current value, otherwise the
/// result is `ambiguous` — a shortened read is never reported as the selection.
pub fn resolve_value_range(raw_start: i32, raw_end: i32, total: i32) -> ValueRange {
    let end = if raw_end == -1 { total } else { raw_end };
    if raw_start < 0 || end < raw_start || end > total {
        return ValueRange::Ambiguous(format!(
            "selection [{raw_start}, {raw_end}) does not fit a value of {total} UTF-16 units"
        ));
    }
    if raw_start == end {
        return ValueRange::Empty(raw_start);
    }
    ValueRange::Selected(raw_start, end)
}

/// Pure: slice a UTF-16 buffer by resolved unit bounds, refusing bounds that
/// are out of range or that split a surrogate pair. `from_utf16` is strict,
/// so a boundary that is not a character boundary is `None`, never a lossy
/// replacement character.
pub fn slice_utf16_units(units: &[u16], start: usize, end: usize) -> Option<String> {
    let window = units.get(start..end)?;
    String::from_utf16(window).ok()
}

/// Pure: validate `read_range`'s requested offsets before any provider call.
/// Negative, reversed or beyond-the-UIA-range bounds are refused, so no
/// request value is converted to `usize` unchecked.
pub fn requested_utf16_bounds(start: i64, end: i64) -> Option<(usize, usize)> {
    if start < 0 || end < start || end > i32::MAX as i64 {
        None
    } else {
        Some((start as usize, end as usize))
    }
}

fn value_pattern(
    element: &IUIAutomationElement,
    hwnd: HWND,
    pid: u32,
) -> Result<IUIAutomationValuePattern, Answer> {
    unsafe { element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }
        .map_err(|error| answer_from_pattern_error(&error, hwnd, pid))
}

fn native_window(element: &IUIAutomationElement) -> Option<HWND> {
    let hwnd = unsafe { element.CurrentNativeWindowHandle() }.ok()?;
    if hwnd.is_invalid() { None } else { Some(hwnd) }
}

/// Pure: classify raw `EM_GETSEL` output. Both sentinels remaining untouched
/// (`u32::MAX`) indicates the native window did not answer `EM_GETSEL` at all.
pub fn classify_em_getsel(start: u32, end: u32) -> Option<(i32, i32)> {
    if start == u32::MAX && end == u32::MAX {
        None
    } else {
        Some((start as i32, end as i32))
    }
}

/// `EM_GETSEL` writes the start and end of the selection to separate DWORD
/// pointers in `wParam` and `lParam`. UIA's ValuePattern exposes the value but no selection, so this
/// documented control message is where a plain Win32 edit's range comes from.
fn em_getsel(control: HWND) -> Option<(i32, i32)> {
    let mut start = u32::MAX;
    let mut end = u32::MAX;
    let mut result = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            control,
            EM_GETSEL,
            WPARAM((&mut start as *mut u32) as usize),
            LPARAM((&mut end as *mut u32) as isize),
            SMTO_ABORTIFHUNG,
            250,
            Some(&mut result),
        )
    };
    if sent.0 == 0 {
        return None;
    }
    classify_em_getsel(start, end)
}

/// Resolve the actual focused control, proving both process and requested-window
/// membership. A missing focus is not permission to pick the first text control.
fn resolve_capture_element(
    automation: &IUIAutomation,
    hwnd: HWND,
    pid: u32,
) -> Result<IUIAutomationElement, Answer> {
    let window = resolve_element(automation, hwnd, pid)?;
    let focused = unsafe { automation.GetFocusedElement() }
        .map_err(|error| answer_from_error(&error, hwnd, pid, "GetFocusedElement failed"))?;
    let focused_pid = unsafe { focused.CurrentProcessId() }
        .map_err(|error| answer_from_error(&error, hwnd, pid, "focused CurrentProcessId failed"))?;
    // WebView2 exposes windowless editor elements from its browser process. Require
    // an OS-owned child HWND on that element's UIA ancestry before trusting it.
    let embedded = focused_pid as u32 != pid;
    let mut provider_window_proven = !embedded;
    let walker = unsafe { automation.RawViewWalker() }
        .map_err(|error| answer_from_error(&error, hwnd, pid, "RawViewWalker failed"))?;
    let mut ancestor = focused.clone();
    const MAX_ANCESTOR_HOPS: usize = 128;
    for _ in 0..MAX_ANCESTOR_HOPS {
        let same = unsafe { automation.CompareElements(&ancestor, &window) }
            .map_err(|error| answer_from_error(&error, hwnd, pid, "CompareElements failed"))?;
        if same.as_bool() {
            if !provider_window_proven {
                return Err(Answer::captured(Outcome::TargetLost, jobj(vec![])));
            }
            if embedded {
                match (process_integrity(focused_pid as u32), self_integrity()) {
                    (Integrity::Rid(provider), Integrity::Rid(own)) if provider <= own => {}
                    (Integrity::Rid(_), Integrity::Rid(_)) => {
                        return Err(Answer::captured(Outcome::Elevated, jobj(vec![])));
                    }
                    _ => return Err(Answer::captured(Outcome::Denied, jobj(vec![]))),
                }
            }
            return Ok(focused);
        }
        if !provider_window_proven
            && let Some(child) = native_window(&ancestor)
            && window_pid(child) == Some(focused_pid as u32)
            && unsafe { IsChild(hwnd, child) }.as_bool()
        {
            provider_window_proven = true;
        }
        ancestor = unsafe { walker.GetParentElement(&ancestor) }
            .map_err(|error| answer_from_error(&error, hwnd, pid, "focused ancestry unreadable"))?;
    }
    Err(Answer::captured(
        Outcome::Ambiguous,
        jobj(vec![
            ("hwnd", juint(hwnd_to_u64(hwnd))),
            ("pid", juint(pid as u64)),
            ("stage", jstr("ancestry_depth")),
            (
                "detail",
                jstr("focused element membership could not be proved within the tree bound"),
            ),
        ]),
    ))
}

/// ValuePattern capture for a plain Win32 edit control: UIA reports the value,
/// `EM_GETSEL` reports the selection. A control that exposes neither, or whose
/// bounds the value cannot account for, is refused rather than approximated.
fn value_capture(
    element: &IUIAutomationElement,
    hwnd: HWND,
    pid: u32,
    mut data: Vec<(&'static str, Json)>,
) -> Answer {
    let pattern = match value_pattern(element, hwnd, pid) {
        Ok(pattern) => pattern,
        Err(answer) => return with_capture_diagnostic(answer, "focused_element", jobj(data)),
    };
    let value =
        match unsafe { pattern.CurrentValue() }.and_then(|value| strict_provider_text(&value)) {
            Ok(value) => value,
            Err(error) => {
                return answer_from_error(&error, hwnd, pid, "ValuePattern.CurrentValue failed");
            }
        };
    let Some(control) = native_window(element) else {
        return Answer::captured(
            Outcome::Unsupported,
            jobj(with_detail(
                data,
                "a ValuePattern element without a native window handle cannot report a selection",
            )),
        );
    };
    data.push(("selection_source", jstr("value_pattern")));
    let Some((raw_start, raw_end)) = em_getsel(control) else {
        data.push(("stage", jstr("em_getsel_unsupported")));
        return Answer::captured(
            Outcome::Unsupported,
            jobj(with_detail(
                data,
                "a ValuePattern element's native window did not answer EM_GETSEL",
            )),
        );
    };
    let units: Vec<u16> = value.encode_utf16().collect();
    match resolve_value_range(raw_start, raw_end, units.len() as i32) {
        ValueRange::Ambiguous(detail) => {
            data.push(("stage", jstr("value_bounds_invalid")));
            Answer::captured(Outcome::Ambiguous, jobj(with_detail(data, &detail)))
        }
        ValueRange::Empty(at) => {
            data.push(("selection_ranges", jarr(vec![range_json(at, at)])));
            data.push(("text", jstr("")));
            data.push(("text_utf8_len", juint(0)));
            Answer::captured(Outcome::Empty, jobj(data))
        }
        ValueRange::Selected(start, end) => {
            data.push(("selection_ranges", jarr(vec![range_json(start, end)])));
            let Some(selected) = slice_utf16_units(&units, start as usize, end as usize) else {
                data.push(("stage", jstr("value_surrogate_split")));
                return Answer::captured(
                    Outcome::Ambiguous,
                    jobj(with_detail(
                        data,
                        "the selection bounds split a UTF-16 surrogate pair",
                    )),
                );
            };
            let bytes = selected.len();
            if outcomes::exceeds_capture_cap((end - start) as usize, bytes) {
                data.push(("truncated", jbool(true)));
                data.push(("limit_bytes", juint(outcomes::MAX_CAPTURE_BYTES as u64)));
                data.push(("text_utf8_len", juint(bytes as u64)));
                return Answer::captured(Outcome::Truncated, jobj(data));
            }
            // The value is this control's whole document: it ships for the
            // host's unchanged-prefix/suffix proof only when it fits the
            // bounded whole-document read.
            if units.len() > MAX_DOCUMENT_UNITS {
                data.push(("document_complete", jbool(false)));
                data.push(("document_limit_units", juint(MAX_DOCUMENT_UNITS as u64)));
                data.push(("document_units_total", juint(units.len() as u64)));
                return Answer::captured(
                    Outcome::Truncated,
                    jobj(with_detail(
                        data,
                        "the value exceeds the probe's bounded whole-document read",
                    )),
                );
            }
            data.push(("text", jstr(&selected)));
            data.push(("text_utf8_len", juint(bytes as u64)));
            data.push((
                "text_sha256",
                jstr(sha256::to_hex(sha256::digest(selected.as_bytes()))),
            ));
            data.push(("document_text", jstr(&value)));
            data.push(("document_complete", jbool(true)));
            data.push(("document_units_total", juint(units.len() as u64)));
            data.push(("capture_method", jstr("uia")));
            Answer::captured(Outcome::Selected, jobj(data))
        }
    }
}

/// ValuePattern counterpart of `read_range`: slices the current value by the
/// requested UTF-16 indices so post-injection verification reads the same
/// control the capture came from.
fn value_read_range(
    element: &IUIAutomationElement,
    hwnd: HWND,
    pid: u32,
    args: &ReadRangeArgs,
    mut data: Vec<(&'static str, Json)>,
) -> Answer {
    let pattern = match value_pattern(element, hwnd, pid) {
        Ok(pattern) => pattern,
        Err(answer) => return answer,
    };
    let value =
        match unsafe { pattern.CurrentValue() }.and_then(|value| strict_provider_text(&value)) {
            Ok(value) => value,
            Err(error) => {
                return answer_from_error(&error, hwnd, pid, "ValuePattern.CurrentValue failed");
            }
        };
    let units: Vec<u16> = value.encode_utf16().collect();
    let total = units.len() as i64;
    data.push(("selection_source", jstr("value_pattern")));
    data.push((
        "requested_range",
        range_json(args.start as i32, args.end as i32),
    ));
    if args.start < 0 || args.end < args.start || args.end > total {
        return Answer::captured(
            Outcome::Ambiguous,
            jobj(with_detail(
                data,
                &format!("the requested range does not exist in a value of {total} UTF-16 units"),
            )),
        );
    }
    data.push((
        "resolved_range",
        range_json(args.start as i32, args.end as i32),
    ));
    data.push((
        "selection_ranges",
        jarr(vec![range_json(args.start as i32, args.end as i32)]),
    ));
    let Some(text) = slice_utf16_units(&units, args.start as usize, args.end as usize) else {
        return Answer::captured(
            Outcome::Ambiguous,
            jobj(with_detail(
                data,
                "the requested offsets split a UTF-16 surrogate pair",
            )),
        );
    };
    let bytes = text.len();
    if outcomes::exceeds_capture_cap((args.end - args.start) as usize, bytes) {
        data.push(("truncated", jbool(true)));
        data.push(("limit_bytes", juint(outcomes::MAX_CAPTURE_BYTES as u64)));
        data.push(("text_utf8_len", juint(bytes as u64)));
        return Answer::captured(Outcome::Truncated, jobj(data));
    }
    // The value is this control's whole document: the read is answered from
    // it only when it fits the bounded whole-document read.
    if units.len() > MAX_DOCUMENT_UNITS {
        data.push(("document_complete", jbool(false)));
        data.push(("document_limit_units", juint(MAX_DOCUMENT_UNITS as u64)));
        data.push(("document_units_total", juint(units.len() as u64)));
        return Answer::captured(
            Outcome::Truncated,
            jobj(with_detail(
                data,
                "the value exceeds the probe's bounded whole-document read",
            )),
        );
    }
    let digest = sha256::digest(text.as_bytes());
    let matches = match (args.expected_sha256, args.expected_text.as_deref()) {
        (Some(expected), _) => Some(expected == digest),
        (None, Some(expected)) => Some(sha256::digest(expected.as_bytes()) == digest),
        (None, None) => None,
    };
    data.push(("text", jstr(&text)));
    data.push(("text_utf8_len", juint(bytes as u64)));
    data.push(("text_sha256", jstr(sha256::to_hex(digest))));
    data.push(("document_text", jstr(&value)));
    data.push(("document_complete", jbool(true)));
    data.push(("document_units_total", juint(units.len() as u64)));
    if let Some(expected) = args.expected_sha256 {
        data.push(("expected_sha256", jstr(sha256::to_hex(expected))));
    }
    if args.expected_sha256.is_none() && args.expected_text.is_some() {
        data.push(("expected_from", jstr("expected_text")));
    }
    data.push(("matches_expected", matches.map(jbool).unwrap_or(Json::Null)));
    data.push(("capture_method", jstr("uia")));
    if args.start == args.end {
        return Answer::captured(Outcome::Empty, jobj(data));
    }
    Answer::captured(Outcome::Selected, jobj(data))
}

#[cfg(test)]
mod value_pattern_tests {
    use super::*;

    #[test]
    fn a_caret_is_empty_not_a_range() {
        assert_eq!(resolve_value_range(3, 3, 11), ValueRange::Empty(3));
        assert_eq!(resolve_value_range(0, 0, 0), ValueRange::Empty(0));
    }

    #[test]
    fn minus_one_end_runs_to_the_end_of_the_value() {
        assert_eq!(resolve_value_range(6, -1, 11), ValueRange::Selected(6, 11));
    }

    #[test]
    fn a_forward_range_is_selected() {
        assert_eq!(resolve_value_range(0, 5, 11), ValueRange::Selected(0, 5));
    }

    #[test]
    fn bounds_the_value_cannot_account_for_are_ambiguous() {
        assert!(matches!(
            resolve_value_range(0, 12, 11),
            ValueRange::Ambiguous(_)
        ));
        assert!(matches!(
            resolve_value_range(7, 3, 11),
            ValueRange::Ambiguous(_)
        ));
        assert!(matches!(
            resolve_value_range(-1, 3, 11),
            ValueRange::Ambiguous(_)
        ));
    }

    #[test]
    fn slicing_is_by_utf16_units_not_bytes() {
        // "naïve 😀" is 8 UTF-16 units: 5 for "naïve", one space, and the
        // emoji is a surrogate pair — slicing must never assume one unit per
        // character, or it would split the pair and corrupt the text.
        let text = "naïve 😀";
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(units.len(), 8);
        assert_eq!(slice_utf16_units(&units, 0, 5).as_deref(), Some("naïve"));
        assert_eq!(slice_utf16_units(&units, 6, 8).as_deref(), Some("😀"));
        // The emoji's two units are one character: a one-unit slice of it is
        // refused rather than replaced with a lossy scalar.
        assert_eq!(slice_utf16_units(&units, 6, 7), None);
    }

    #[test]
    fn classify_em_getsel_distinguishes_unanswered_sentinels_from_bounds() {
        assert_eq!(classify_em_getsel(u32::MAX, u32::MAX), None);
        assert_eq!(classify_em_getsel(0, 0), Some((0, 0)));
        assert_eq!(classify_em_getsel(3, 7), Some((3, 7)));
        let partial = classify_em_getsel(u32::MAX, 3).expect("partial sentinel keeps bounds");
        assert_eq!(partial, (-1, 3));
        assert!(matches!(
            resolve_value_range(partial.0, partial.1, 11),
            ValueRange::Ambiguous(_)
        ));
    }
}

/// `capture` (P2-SCOPE §4, §9.1).
pub fn capture(automation: &IUIAutomation, args: &CaptureArgs) -> Answer {
    let (hwnd, class_name) = match preflight_window(args.hwnd, args.pid, &args.deadline) {
        Ok(value) => value,
        Err(answer) => return answer,
    };
    let element = match resolve_capture_element(automation, hwnd, args.pid) {
        Ok(element) => element,
        Err(answer) => return answer,
    };
    let identity = match identity_of(&element) {
        Ok(identity) => identity,
        Err(error) => {
            return answer_from_error(
                &error,
                hwnd,
                args.pid,
                "element properties could not be read",
            );
        }
    };
    let data = identity_pairs(&identity, &class_name, args.pid, &args.deadline);
    if identity.is_password {
        return Answer::captured(
            Outcome::Protected,
            jobj(with_detail(
                data,
                "UIA reports a protected field (IsPassword)",
            )),
        );
    }
    if outcomes::is_terminal_element(&identity.class_name, &identity.automation_id) {
        return Answer::captured(
            Outcome::Terminal,
            jobj(with_detail(
                data,
                "focused UIA element is a terminal surface; refused before any Ctrl+C is sent",
            )),
        );
    }
    if args.deadline.expired() {
        return timeout_answer(args.hwnd, args.pid, &args.deadline, "before_text_pattern");
    }
    // A multi-selection is refused before any text is read: reducing several
    // selected regions to one would be a wrong edit, not a shorter one (§4).
    if let Some(count) = selected_range_count(automation, &element)
        && count > 1
    {
        return Answer::captured(
            Outcome::MultipleRanges,
            jobj(with_detail(
                data,
                &format!("UIA reports {count} selected ranges"),
            )),
        );
    }
    // A control with no TextPattern may still expose ValuePattern (a plain
    // Win32 edit does), so try that before answering: §4's `unsupported` is
    // for a control that can report neither.
    let pattern = match text_pattern(&element, hwnd, args.pid) {
        Ok(pattern) => pattern,
        Err(answer) => {
            if answer.outcome == Some(Outcome::Unsupported) {
                let value_answer = value_capture(&element, hwnd, args.pid, data);
                return match answer.data {
                    Some(error) => {
                        with_capture_diagnostic(value_answer, "text_pattern_error", error)
                    }
                    None => value_answer,
                };
            }
            return with_capture_diagnostic(answer, "focused_element", jobj(data));
        }
    };
    let support = match unsafe { pattern.SupportedTextSelection() } {
        Ok(value) => value.0,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "SupportedTextSelection failed");
        }
    };
    let ranges = match unsafe { pattern.GetSelection() } {
        Ok(ranges) => ranges,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "GetSelection failed"),
    };
    let count = match unsafe { ranges.Length() } {
        Ok(count) => count,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "TextRangeArray.Length failed");
        }
    };
    let mut data = data;
    data.push(("supported_selection", jstr(selection_support_name(support))));
    if count <= 0 {
        if empty_selection_array_outcome(identity.control_type_id, support) == Outcome::Unsupported
        {
            // Witness mode must exhaust the ValuePattern/EM_GETSEL route before
            // claiming unsupported: that route is the clipboard fallback's only
            // independent source of an exact range and a complete document.
            if args.witness {
                return value_capture(&element, hwnd, args.pid, data);
            }
            let detail = if support == SupportedTextSelection_None.0 {
                "UIA reports no selection support and no selected range"
            } else {
                "Document or Window TextPattern returned zero selection ranges"
            };
            return Answer::captured(Outcome::Unsupported, jobj(with_detail(data, detail)));
        }
        data.push(("selection_ranges", jarr(Vec::new())));
        data.push(("text", jstr("")));
        data.push(("text_utf8_len", juint(0)));
        return Answer::captured(Outcome::Empty, jobj(data));
    }
    if count > 1 {
        // Positive multi-range result: a multi-selection refusal, never a guess at one range.
        return Answer::captured(
            Outcome::MultipleRanges,
            jobj(with_detail(
                data,
                "UIA reports more than one selected range",
            )),
        );
    }
    let range = match unsafe { ranges.GetElement(0) } {
        Ok(range) => range,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "GetElement(0) failed"),
    };
    let document = match unsafe { pattern.DocumentRange() } {
        Ok(document) => document,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "DocumentRange failed"),
    };
    let (text, units) = match read_range_text(&range) {
        Ok(value) => value,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "TextRange.GetText failed"),
    };
    let bytes = text.len();
    if outcomes::exceeds_capture_cap(units, bytes) {
        data.push(("truncated", jbool(true)));
        data.push(("limit_bytes", juint(outcomes::MAX_CAPTURE_BYTES as u64)));
        data.push(("text_utf8_len", juint(bytes as u64)));
        return Answer::captured(Outcome::Truncated, jobj(data));
    }
    let selected: Vec<u16> = text.encode_utf16().collect();
    if selected.is_empty() {
        // A caret: the child can report that there is no selection, but not
        // where it sits, so no range is claimed.
        data.push(("selection_ranges", jarr(Vec::new())));
        data.push(("text", jstr("")));
        data.push(("text_utf8_len", juint(0)));
        return Answer::captured(Outcome::Empty, jobj(data));
    }
    // Whole-document proof: offsets are only resolved from a document read
    // whole. An unreadable document is a transport failure; one past the
    // bounded read is refused, never treated as a capped prefix.
    let document_read = match read_document(&document) {
        Ok(read) => read,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "DocumentRange.GetText failed");
        }
    };
    if !document_read.complete {
        data.push(("document_complete", jbool(false)));
        data.push(("document_limit_units", juint(MAX_DOCUMENT_UNITS as u64)));
        data.push(("document_units_returned", juint(document_read.units as u64)));
        return Answer::captured(
            Outcome::Truncated,
            jobj(with_detail(
                data,
                "the document exceeds the probe's bounded whole-document read",
            )),
        );
    }
    let document_text = document_read
        .text
        .expect("a complete read carries its text");
    let document_units: Vec<u16> = document_text.encode_utf16().collect();
    // Endpoint positions are provider-measured document prefixes, not
    // endpoint arithmetic and not a text search: repeated text cannot make a
    // real selection ambiguous, and the slice check below catches endpoints
    // that do not line up with the provider's own document text.
    let start_prefix =
        match endpoint_prefix_units(&document, &range, TextPatternRangeEndpoint_Start) {
            Ok(units) => units,
            Err(error) => {
                return answer_from_error(&error, hwnd, args.pid, "selection start prefix failed");
            }
        };
    let end_prefix = match endpoint_prefix_units(&document, &range, TextPatternRangeEndpoint_End) {
        Ok(units) => units,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "selection end prefix failed");
        }
    };
    data.push(("start_prefix_units", juint(start_prefix as u64)));
    data.push(("end_prefix_units", juint(end_prefix as u64)));
    let (start, end, offsets_source) =
        match resolve_endpoint_offsets(&document_units, start_prefix, end_prefix, &selected) {
            SelectionOffsets::Range { start, end } => (start, end, "document_prefix"),
            SelectionOffsets::Ambiguous(reason) => {
                match classify_text_pattern_mismatch(
                    &document_units,
                    start_prefix,
                    end_prefix,
                    &selected,
                    &reason,
                ) {
                    TextPatternMismatch::UniqueMatch { start, end } => {
                        (start, end, "unique_document_match")
                    }
                    TextPatternMismatch::UnusablePattern { stage, detail } => {
                        data.push(("stage", jstr(stage)));
                        return Answer::captured(
                            Outcome::Unsupported,
                            jobj(with_detail(data, &detail)),
                        );
                    }
                    TextPatternMismatch::Ambiguous { stage, detail } => {
                        data.push(("stage", jstr(stage)));
                        return Answer::captured(
                            Outcome::Ambiguous,
                            jobj(with_detail(data, &detail)),
                        );
                    }
                }
            }
        };
    data.push(("offsets_source", jstr(offsets_source)));
    data.push(("selection_ranges", jarr(vec![range_json(start, end)])));
    data.push(("document_text", jstr(&document_text)));
    data.push(("document_complete", jbool(true)));
    data.push(("document_units_total", juint(document_units.len() as u64)));
    data.push(("text", jstr(&text)));
    data.push(("text_utf8_len", juint(bytes as u64)));
    data.push((
        "text_sha256",
        jstr(sha256::to_hex(sha256::digest(text.as_bytes()))),
    ));
    data.push(("capture_method", jstr("uia")));
    Answer::captured(Outcome::Selected, jobj(data))
}

/// `focused_signature`: the identity of the element that currently holds focus
/// inside the target window (§5's pre-injection check).
///
/// The pre-injection check compares the captured control against the live one,
/// so both identities must come from the same authority. The focus watcher can
/// only see a window class; only UIA reports the control type and automation id
/// that tell two controls in one window apart (scenario A8). This is the same
/// resolution the capture uses, so the comparison is on like with like.
pub fn focused_signature(automation: &IUIAutomation, args: &CaptureArgs) -> Answer {
    let (hwnd, class_name) = match preflight_window(args.hwnd, args.pid, &args.deadline) {
        Ok(value) => value,
        Err(answer) => return answer,
    };
    let element = match resolve_capture_element(automation, hwnd, args.pid) {
        Ok(element) => element,
        Err(answer) => return answer,
    };
    let identity = match identity_of(&element) {
        Ok(identity) => identity,
        Err(error) => {
            return answer_from_error(
                &error,
                hwnd,
                args.pid,
                "element properties could not be read",
            );
        }
    };
    Answer::info(jobj(identity_pairs(
        &identity,
        &class_name,
        args.pid,
        &args.deadline,
    )))
}

/// How many ranges UIA reports as selected for this element.
///
/// `SelectionPattern` is how a list-style control reports its selection, and a
/// selection of several regions is refused before any text is read: reducing
/// several selected regions to one would be a wrong edit, not a shorter one (§4).
/// A focused list item reports only itself, so when it reports nothing the
/// containing control is asked — the multi-selection belongs to the container.
fn selected_range_count(automation: &IUIAutomation, element: &IUIAutomationElement) -> Option<i32> {
    if let Some(count) = selection_count_of(element) {
        return Some(count);
    }
    // Only a list item defers to a container: it reports itself as the
    // selection, and the multi-selection belongs to the list around it.
    if unsafe { element.CurrentControlType() }.ok()? != UIA_ListItemControlTypeId {
        return None;
    }
    let walker = unsafe { automation.ControlViewWalker() }.ok()?;
    let parent = unsafe { walker.GetParentElement(element) }.ok()?;
    if unsafe { parent.CurrentControlType() }.ok()? != UIA_ListControlTypeId {
        return None;
    }
    selection_count_of(&parent)
}

fn selection_count_of(element: &IUIAutomationElement) -> Option<i32> {
    let pattern = unsafe {
        element.GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
    }
    .ok()?;
    let selection = unsafe { pattern.GetCurrentSelection() }.ok()?;
    unsafe { selection.Length() }.ok()
}

/// Select only the verified undo range. FindText locates document PREFIXES;
/// provider-measured endpoints must prove both positions, including repeated text
/// and surrogate pairs. Never move Character units as though they were UTF-16.
pub fn select_range(
    automation: &IUIAutomation,
    args: &ReadRangeArgs,
    runtime_id: &[i32],
) -> Answer {
    let read = read_range(automation, args);
    if read.outcome != Some(Outcome::Selected) {
        return read;
    }
    let Some(data) = read.data.as_ref() else {
        return Answer::failed(ErrorCode::InvalidArg, None);
    };
    let Some(document) = data.get("document_text").and_then(Json::as_str) else {
        return Answer::failed(ErrorCode::InvalidArg, None);
    };
    if args.expected_sha256 != Some(sha256::digest(document.as_bytes()))
        || data.get("text").and_then(Json::as_str) != args.expected_text.as_deref()
    {
        return Answer::failed(ErrorCode::InvalidArg, None);
    }
    let (hwnd, _) = match preflight_window(args.hwnd, args.pid, &args.deadline) {
        Ok(v) => v,
        Err(a) => return a,
    };
    let element = match resolve_capture_element(automation, hwnd, args.pid) {
        Ok(v) => v,
        Err(a) => return a,
    };
    let identity = match identity_of(&element) {
        Ok(v) => v,
        Err(e) => return answer_from_error(&e, hwnd, args.pid, "undo identity unavailable"),
    };
    if identity.is_password
        || identity.runtime_id != runtime_id
        || unsafe { GetForegroundWindow() } != hwnd
    {
        return Answer::failed(ErrorCode::InvalidArg, None);
    }
    let pattern = match text_pattern(&element, hwnd, args.pid) {
        Ok(pattern) => Some(pattern),
        Err(answer) if answer.outcome == Some(Outcome::Unsupported) => None,
        Err(answer) => return answer,
    };
    let selected = (|| -> windows::core::Result<()> {
        match pattern {
            Some(pattern) => {
                let doc = unsafe { pattern.DocumentRange() }?;
                let current = read_document(&doc)?;
                if !current.complete || current.text.as_deref() != Some(document) {
                    return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                        0x80070057u32 as i32,
                    )));
                }
                let units: Vec<u16> = document.encode_utf16().collect();
                let endpoint = |offset: usize| -> windows::core::Result<IUIAutomationTextRange> {
                    let range = unsafe { doc.Clone() }?;
                    if offset == 0 {
                        unsafe {
                            range.MoveEndpointByRange(
                                TextPatternRangeEndpoint_End,
                                &doc,
                                TextPatternRangeEndpoint_Start,
                            )
                        }?;
                        return Ok(range);
                    }
                    let prefix = slice_utf16_units(&units, 0, offset).ok_or_else(|| {
                        windows::core::Error::from_hresult(windows::core::HRESULT(
                            0x80070057u32 as i32,
                        ))
                    })?;
                    let prefix = windows::core::BSTR::from(prefix);
                    let found = unsafe { doc.FindText(&prefix, false, false) }?;
                    if endpoint_prefix_units(&doc, &found, TextPatternRangeEndpoint_Start)? != 0
                        || endpoint_prefix_units(&doc, &found, TextPatternRangeEndpoint_End)?
                            != offset
                    {
                        return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                            0x80070057u32 as i32,
                        )));
                    }
                    Ok(found)
                };
                let start = endpoint(args.start as usize)?;
                let end = endpoint(args.end as usize)?;
                let range = unsafe { doc.Clone() }?;
                unsafe {
                    range.MoveEndpointByRange(
                        TextPatternRangeEndpoint_End,
                        &end,
                        TextPatternRangeEndpoint_End,
                    )?;
                    range.MoveEndpointByRange(
                        TextPatternRangeEndpoint_Start,
                        &start,
                        TextPatternRangeEndpoint_End,
                    )?;
                }
                if read_range_text(&range)?.0 != args.expected_text.as_deref().unwrap_or_default()
                    || args.deadline.expired()
                    || unsafe { GetForegroundWindow() } != hwnd
                {
                    return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                        0x80070057u32 as i32,
                    )));
                }
                unsafe { range.Select() }
            }
            None => {
                // This is the existing native ValuePattern/Edit fallback, not a
                // synthetic key sequence. Re-read and verify the whole value.
                let invalid_arg = || {
                    windows::core::Error::from_hresult(windows::core::HRESULT(0x80070057u32 as i32))
                };
                let pattern = value_pattern(&element, hwnd, args.pid).map_err(|_| invalid_arg())?;
                let value =
                    unsafe { pattern.CurrentValue() }.and_then(|v| strict_provider_text(&v))?;
                let control = native_window(&element).ok_or_else(invalid_arg)?;
                if value != document
                    || args.deadline.expired()
                    || unsafe { GetForegroundWindow() } != hwnd
                {
                    return Err(invalid_arg());
                }
                let mut result = 0usize;
                let sent = unsafe {
                    SendMessageTimeoutW(
                        control,
                        EM_SETSEL,
                        WPARAM(args.start as usize),
                        LPARAM(args.end as isize),
                        SMTO_ABORTIFHUNG,
                        250,
                        Some(&mut result),
                    )
                };
                if sent.0 == 0 {
                    return Err(windows::core::Error::from_win32());
                }
                Ok(())
            }
        }
    })();
    if let Err(error) = selected {
        return answer_from_error(&error, hwnd, args.pid, "undo range selection refused");
    }
    capture(
        automation,
        &CaptureArgs {
            hwnd: args.hwnd,
            pid: args.pid,
            deadline: args.deadline,
            witness: false,
        },
    )
}

/// `read_range` (P2-SCOPE §9.1): re-reads an explicit character range for verification.
pub fn read_range(automation: &IUIAutomation, args: &ReadRangeArgs) -> Answer {
    let (hwnd, class_name) = match preflight_window(args.hwnd, args.pid, &args.deadline) {
        Ok(value) => value,
        Err(answer) => return answer,
    };
    let element = match resolve_capture_element(automation, hwnd, args.pid) {
        Ok(element) => element,
        Err(answer) => return answer,
    };
    let identity = match identity_of(&element) {
        Ok(identity) => identity,
        Err(error) => {
            return answer_from_error(
                &error,
                hwnd,
                args.pid,
                "element properties could not be read",
            );
        }
    };
    let mut data = identity_pairs(&identity, &class_name, args.pid, &args.deadline);
    if identity.is_password {
        return Answer::captured(
            Outcome::Protected,
            jobj(with_detail(
                data,
                "UIA reports a protected field (IsPassword)",
            )),
        );
    }
    if outcomes::is_terminal_element(&identity.class_name, &identity.automation_id) {
        return Answer::captured(
            Outcome::Terminal,
            jobj(with_detail(
                data,
                "focused UIA element is a terminal surface; refused before any Ctrl+C is sent",
            )),
        );
    }
    let Some((wanted_start, wanted_end)) = requested_utf16_bounds(args.start, args.end) else {
        return Answer::failed(
            ErrorCode::InvalidArg,
            Some(jobj(vec![(
                "detail",
                jstr("range offsets are negative, reversed, or exceed the UIA character range"),
            )])),
        );
    };
    if args.deadline.expired() {
        return timeout_answer(args.hwnd, args.pid, &args.deadline, "before_text_pattern");
    }
    // Verification must read the same control the capture came from, so the
    // ValuePattern path is available here too.
    let pattern = match text_pattern(&element, hwnd, args.pid) {
        Ok(pattern) => pattern,
        Err(answer) => {
            if answer.outcome == Some(Outcome::Unsupported) {
                return value_read_range(&element, hwnd, args.pid, args, data);
            }
            return answer;
        }
    };
    let document = match unsafe { pattern.DocumentRange() } {
        Ok(document) => document,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "DocumentRange failed"),
    };
    // Whole-document proof: the read is answered from a document obtained
    // whole, never from provider Character-unit endpoint movement.
    let document_read = match read_document(&document) {
        Ok(read) => read,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "DocumentRange.GetText failed");
        }
    };
    if !document_read.complete {
        data.push(("document_complete", jbool(false)));
        data.push(("document_limit_units", juint(MAX_DOCUMENT_UNITS as u64)));
        data.push(("document_units_returned", juint(document_read.units as u64)));
        return Answer::captured(
            Outcome::Truncated,
            jobj(with_detail(
                data,
                "the document exceeds the probe's bounded whole-document read",
            )),
        );
    }
    let document_text = document_read
        .text
        .expect("a complete read carries its text");
    let document_units: Vec<u16> = document_text.encode_utf16().collect();
    let document_total_units = document_units.len();
    data.push((
        "requested_range",
        range_json(wanted_start as i32, wanted_end as i32),
    ));
    // Range offsets are answered from the whole document text, so a read of
    // the exact UTF-16 slice cannot silently come from a capped prefix.
    let (low, high) = (wanted_start, wanted_end);
    let text = match slice_utf16_units(&document_units, low, high) {
        Some(text) => text,
        None if high > document_total_units => {
            return Answer::captured(
                Outcome::Ambiguous,
                jobj(with_detail(
                    data,
                    &format!(
                        "the requested range does not exist in a document of {document_total_units} UTF-16 units"
                    ),
                )),
            );
        }
        None => {
            return Answer::captured(
                Outcome::Ambiguous,
                jobj(with_detail(
                    data,
                    "the requested offsets split a UTF-16 surrogate pair",
                )),
            );
        }
    };
    let units = text.encode_utf16().count();
    // Offsets are UTF-16 units and `text_utf8_len` is UTF-8 bytes. A read of 33
    // units that contains multi-byte characters is legitimately more than 33
    // bytes, so both counts are recorded together: comparing a byte count
    // against a unit count is what makes a correct read look like a wrong span.
    data.push(("read_source", jstr("document_slice")));
    data.push(("text_units", juint(units as u64)));
    data.push(("document_units_total", juint(document_total_units as u64)));
    data.push(("document_text", jstr(&document_text)));
    data.push(("document_complete", jbool(true)));
    let bytes = text.len();
    // The cap applies to what is actually answered for: the document was read
    // whole, and an over-cap slice is refused rather than compared against an
    // expectation.
    if outcomes::exceeds_capture_cap(units, bytes) {
        data.push(("truncated", jbool(true)));
        data.push(("limit_bytes", juint(outcomes::MAX_CAPTURE_BYTES as u64)));
        data.push(("text_utf8_len", juint(bytes as u64)));
        return Answer::captured(Outcome::Truncated, jobj(data));
    }
    let digest = sha256::digest(text.as_bytes());
    let matches = match (args.expected_sha256, args.expected_text.as_deref()) {
        (Some(expected), _) => Some(expected == digest),
        (None, Some(expected)) => Some(sha256::digest(expected.as_bytes()) == digest),
        (None, None) => None,
    };
    data.push(("text", jstr(&text)));
    data.push(("text_utf8_len", juint(bytes as u64)));
    data.push(("text_sha256", jstr(sha256::to_hex(digest))));
    if let Some(expected) = args.expected_sha256 {
        data.push(("expected_sha256", jstr(sha256::to_hex(expected))));
    }
    if args.expected_sha256.is_none() && args.expected_text.is_some() {
        data.push(("expected_from", jstr("expected_text")));
    }
    data.push(("matches_expected", matches.map(jbool).unwrap_or(Json::Null)));
    data.push(("capture_method", jstr("uia")));
    if wanted_start == wanted_end {
        return Answer::captured(Outcome::Empty, jobj(data));
    }
    Answer::captured(Outcome::Selected, jobj(data))
}

/// One node of a depth-limited tree walk.
fn dump_node(
    element: &IUIAutomationElement,
    condition: &IUIAutomationCondition,
    depth_left: u32,
    budget: &mut usize,
    deadline: &Deadline,
) -> Json {
    let mut pairs = match identity_of(element) {
        Ok(identity) => identity.to_pairs(),
        Err(_) => vec![("unavailable", jbool(true))],
    };
    if depth_left == 0 || *budget == 0 || deadline.expired() {
        return jobj(pairs);
    }
    let children = match unsafe { element.FindAll(TreeScope_Children, condition) } {
        Ok(array) => {
            let count = unsafe { array.Length() }.unwrap_or(0).max(0) as usize;
            let mut items = Vec::new();
            for index in 0..count {
                if *budget == 0 {
                    break;
                }
                *budget -= 1;
                match unsafe { array.GetElement(index as i32) } {
                    Ok(child) => items.push(dump_node(
                        &child,
                        condition,
                        depth_left - 1,
                        budget,
                        deadline,
                    )),
                    Err(_) => items.push(jobj(vec![("unavailable", jbool(true))])),
                }
            }
            items
        }
        Err(_) => Vec::new(),
    };
    pairs.push(("children", jarr(children)));
    jobj(pairs)
}

fn focused_summary(automation: &IUIAutomation) -> Json {
    let element = match unsafe { automation.GetFocusedElement() } {
        Ok(element) => element,
        Err(_) => return Json::Null,
    };
    match identity_of(&element) {
        Ok(identity) => jobj(vec![
            (
                "element_runtime_id",
                jarr(
                    identity
                        .runtime_id
                        .iter()
                        .map(|value| jint(*value as i64))
                        .collect(),
                ),
            ),
            (
                "control_type",
                jstr(outcomes::control_type_name(identity.control_type_id)),
            ),
            ("control_type_id", jint(identity.control_type_id as i64)),
            ("class_name", jstr(&identity.class_name)),
            ("name", jstr(&identity.name)),
            ("automation_id", jstr(&identity.automation_id)),
            ("pid", juint(identity.pid as u64)),
        ]),
        Err(_) => Json::Null,
    }
}

/// `dump_element` (P2-SCOPE §9.1): a bounded tree walk used as evidence when a capture
/// outcome has to be explained.
pub fn dump_element(automation: &IUIAutomation, args: &DumpArgs) -> Answer {
    let (hwnd, class_name) = match preflight_window(args.hwnd, args.pid, &args.deadline) {
        Ok(value) => value,
        Err(answer) => return answer,
    };
    let element = match resolve_element(automation, hwnd, args.pid) {
        Ok(element) => element,
        Err(answer) => return answer,
    };
    if args.deadline.expired() {
        return timeout_answer(args.hwnd, args.pid, &args.deadline, "before_tree_walk");
    }
    let condition = match unsafe { automation.CreateTrueCondition() } {
        Ok(condition) => condition,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "CreateTrueCondition failed");
        }
    };
    let depth = args.depth.min(MAX_DUMP_DEPTH);
    let mut budget = MAX_DUMP_NODES;
    let tree = dump_node(&element, &condition, depth, &mut budget, &args.deadline);
    Answer::info(jobj(vec![
        ("hwnd", juint(hwnd_to_u64(hwnd))),
        ("pid", juint(args.pid as u64)),
        ("window_class", jstr(&class_name)),
        ("depth", juint(depth as u64)),
        ("node_budget", juint(MAX_DUMP_NODES as u64)),
        ("nodes_remaining", juint(budget as u64)),
        ("focused", focused_summary(automation)),
        ("element", tree),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safearray_bounds_do_not_overflow_before_the_allocation_cap() {
        assert_eq!(bounded_safearray_count(i32::MIN, i32::MAX), 64);
        assert_eq!(bounded_safearray_count(0, i32::MAX), 64);
        assert_eq!(bounded_safearray_count(i32::MAX - 1, i32::MAX), 2);
        assert_eq!(bounded_safearray_count(i32::MIN, i32::MIN), 1);
        assert_eq!(bounded_safearray_count(1, 0), 0);
    }

    #[test]
    fn selection_support_is_reported_from_the_documented_values_only() {
        // SupportedTextSelection: None=0, Single=1, Multiple=2 (uiautomationcore.h).
        assert_eq!(selection_support_name(0), "None");
        assert_eq!(selection_support_name(1), "Single");
        assert_eq!(selection_support_name(2), "Multiple");
        // A provider value outside the documented set is reported as None-like
        // rather than guessed into a multi-selection claim.
        for unknown in [-1, 3, i32::MAX] {
            assert_eq!(selection_support_name(unknown), "None", "{unknown}");
        }
        // The wire word and error code for the multi-range refusal are the
        // documented ones, so an unrelated outcome cannot borrow them.
        assert_eq!(Outcome::MultipleRanges.as_str(), "multiple_ranges");
        assert_eq!(
            ErrorCode::for_outcome(Outcome::MultipleRanges)
                .expect("multi-range carries a code")
                .as_str(),
            "E_MULTIPLE_RANGES"
        );
    }

    #[test]
    fn reversed_endpoint_measurements_are_not_normalized_into_a_selection() {
        let document: Vec<u16> = "abcdef".encode_utf16().collect();
        let selected: Vec<u16> = "bc".encode_utf16().collect();
        assert!(matches!(
            resolve_endpoint_offsets(&document, 3, 1, &selected),
            SelectionOffsets::Ambiguous(_)
        ));
    }

    #[test]
    fn only_pattern_queries_can_classify_invalid_arguments_as_unsupported() {
        let hwnd = hwnd_from_u64(0x1234);
        for code in [outcomes::E_INVALIDARG_HR, outcomes::E_NOINTERFACE_HR] {
            let error = windows::core::Error::from_hresult(windows::core::HRESULT(code));
            let answer = answer_from_error(&error, hwnd, 7, "range/property read failed");
            assert!(!answer.ok);
            assert_eq!(answer.outcome, None);
            assert_eq!(answer.error, Some(ErrorCode::UiaError));
            assert_eq!(
                answer_from_pattern_error(&error, hwnd, 7).outcome,
                Some(Outcome::Unsupported)
            );
        }
    }

    #[test]
    fn hwnd_round_trip_through_the_wire_representation() {
        for value in [0u64, 1, 0x0000_0000_0001_2345, i64::MAX as u64, u64::MAX] {
            let hwnd = hwnd_from_u64(value);
            assert_eq!(hwnd_to_u64(hwnd), value as usize as u64);
        }
        assert!(hwnd_from_u64(0).is_invalid());
        assert!(!hwnd_from_u64(1).is_invalid());
    }

    #[test]
    fn repeated_text_resolves_by_measured_endpoints() {
        // "to be" occurs twice; the measured prefix lengths, not a search,
        // decide which one is selected.
        let document: Vec<u16> = "to be, or not to be".encode_utf16().collect();
        let selected: Vec<u16> = "to be".encode_utf16().collect();
        assert_eq!(
            resolve_endpoint_offsets(&document, 0, 5, &selected),
            SelectionOffsets::Range { start: 0, end: 5 }
        );
        assert_eq!(
            resolve_endpoint_offsets(&document, 14, 19, &selected),
            SelectionOffsets::Range { start: 14, end: 19 }
        );
    }

    #[test]
    fn endpoints_that_do_not_match_the_document_slice_are_ambiguous() {
        let document: Vec<u16> = "Hello world".encode_utf16().collect();
        let selected: Vec<u16> = "Hello".encode_utf16().collect();
        // A slice that does not equal the selection, a prefix past the
        // document, equal prefixes for a non-empty selection, and an empty
        // selection are all refusals, never a clipped read or a guess.
        assert!(matches!(
            resolve_endpoint_offsets(&document, 1, 6, &selected),
            SelectionOffsets::Ambiguous(_)
        ));
        assert!(matches!(
            resolve_endpoint_offsets(&document, 7, 99, &selected),
            SelectionOffsets::Ambiguous(_)
        ));
        assert!(matches!(
            resolve_endpoint_offsets(&document, 3, 3, &selected),
            SelectionOffsets::Ambiguous(_)
        ));
        assert!(matches!(
            resolve_endpoint_offsets(&document, 0, 0, &[]),
            SelectionOffsets::Ambiguous(_)
        ));
    }

    #[test]
    fn astral_combining_and_crlf_selections_are_resolved_in_units() {
        // "a😀b\r\n" in UTF-16 units: a(0) high(1) low(2) b(3) CR(4) LF(5).
        let document: Vec<u16> = "a😀b\r\n".encode_utf16().collect();
        assert_eq!(document.len(), 6);
        let emoji: Vec<u16> = "😀".encode_utf16().collect();
        assert_eq!(
            resolve_endpoint_offsets(&document, 1, 3, &emoji),
            SelectionOffsets::Range { start: 1, end: 3 }
        );
        let crlf: Vec<u16> = "\r\n".encode_utf16().collect();
        assert_eq!(
            resolve_endpoint_offsets(&document, 4, 6, &crlf),
            SelectionOffsets::Range { start: 4, end: 6 }
        );
        let combining: Vec<u16> = "e\u{301}".encode_utf16().collect();
        assert_eq!(
            resolve_endpoint_offsets(&combining, 0, combining.len(), &combining),
            SelectionOffsets::Range { start: 0, end: 2 }
        );
    }

    #[test]
    fn malformed_provider_utf16_is_refused_instead_of_replaced() {
        for units in [&[0xD800][..], &[0xDC00][..], &[0xD800, 0x0041][..]] {
            let err = strict_provider_text(units).expect_err("invalid UTF-16 must refuse");
            assert_eq!(err.code().0, outcomes::E_INVALIDARG_HR);
        }
        assert_eq!(strict_provider_text(&[0xD83D, 0xDE00]).unwrap(), "😀");
    }

    #[test]
    fn document_read_completeness_uses_the_extra_unit_sentinel() {
        let exact = "x".repeat(MAX_DOCUMENT_UNITS);
        let read = DocumentRead::from_units(exact.clone(), MAX_DOCUMENT_UNITS);
        assert!(read.complete);
        assert_eq!(read.units, MAX_DOCUMENT_UNITS);
        assert_eq!(read.text.as_deref(), Some(exact.as_str()));
        // One unit past the bound: the sentinel was returned, so the read is
        // incomplete and its text is dropped rather than shipped as a whole.
        let read =
            DocumentRead::from_units("y".repeat(MAX_DOCUMENT_UNITS + 1), MAX_DOCUMENT_UNITS + 1);
        assert!(!read.complete);
        assert_eq!(read.units, MAX_DOCUMENT_UNITS + 1);
        assert_eq!(read.text, None);
        // An empty document is complete.
        let read = DocumentRead::from_units(String::new(), 0);
        assert!(read.complete);
        assert_eq!(read.text.as_deref(), Some(""));
    }

    #[test]
    fn strict_slices_refuse_split_surrogates_and_out_of_range_bounds() {
        let units: Vec<u16> = "a😀b".encode_utf16().collect();
        assert_eq!(units.len(), 4);
        assert_eq!(slice_utf16_units(&units, 0, 1).as_deref(), Some("a"));
        assert_eq!(slice_utf16_units(&units, 1, 3).as_deref(), Some("😀"));
        assert_eq!(slice_utf16_units(&units, 3, 4).as_deref(), Some("b"));
        assert_eq!(slice_utf16_units(&units, 4, 4).as_deref(), Some(""));
        // A lone high or low surrogate is not the emoji and not valid UTF-16.
        assert_eq!(slice_utf16_units(&units, 1, 2), None);
        assert_eq!(slice_utf16_units(&units, 2, 4), None);
        assert_eq!(slice_utf16_units(&units, 0, 5), None);
        assert_eq!(slice_utf16_units(&units, 3, 2), None);
    }

    #[test]
    fn requested_bounds_reject_negative_reversed_and_oversize() {
        assert_eq!(requested_utf16_bounds(0, 5), Some((0, 5)));
        assert_eq!(requested_utf16_bounds(3, 3), Some((3, 3)));
        assert_eq!(
            requested_utf16_bounds(0, i32::MAX as i64),
            Some((0, i32::MAX as usize))
        );
        assert_eq!(requested_utf16_bounds(-1, 5), None);
        assert_eq!(requested_utf16_bounds(5, 4), None);
        assert_eq!(requested_utf16_bounds(0, i32::MAX as i64 + 1), None);
    }

    #[test]
    fn offsets_are_confirmed_against_the_document_text() {
        let document: Vec<u16> = "Hello world".encode_utf16().collect();
        let selected: Vec<u16> = "Hello".encode_utf16().collect();
        assert!(range_matches_text(&document, 0, 5, &selected));
        // Off by one in either direction, a reversed pair, a negative bound and
        // an out-of-bounds end are all a mismatch rather than a clipped read.
        assert!(!range_matches_text(&document, 0, 4, &selected));
        assert!(!range_matches_text(&document, 1, 6, &selected));
        assert!(!range_matches_text(&document, 5, 0, &selected));
        assert!(!range_matches_text(&document, -1, 4, &selected));
        assert!(!range_matches_text(&document, 0, 99, &selected));
        // The provider's own text for that range is what is compared, so a
        // different selection at the same offsets is caught.
        assert!(!range_matches_text(
            &document,
            6,
            11,
            &"Hello".encode_utf16().collect::<Vec<u16>>()
        ));
    }

    #[test]
    fn timeout_answers_name_the_stage_and_the_remaining_budget() {
        let deadline = Deadline::from_ms(0);
        let answer = timeout_answer(0x1234, 42, &deadline, "before_text_pattern");
        assert!(answer.ok);
        assert_eq!(answer.outcome, Some(Outcome::Timeout));
        assert_eq!(answer.error, Some(ErrorCode::DeadlineExceeded));
        let data = answer.data.expect("timeout carries data");
        assert_eq!(
            data.get("stage").and_then(Json::as_str),
            Some("before_text_pattern")
        );
        assert_eq!(data.get("pid").and_then(Json::as_u64), Some(42));
        assert_eq!(data.get("hwnd").and_then(Json::as_u64), Some(0x1234));
        assert_eq!(
            data.get("deadline_remaining_ms").and_then(Json::as_u64),
            Some(0)
        );
    }

    #[test]
    fn identity_pairs_carry_every_documented_field() {
        let identity = Identity {
            pid: 7,
            hwnd: 0x99,
            runtime_id: vec![42, 12345],
            control_type_id: 50004,
            class_name: "Edit".to_string(),
            name: "main".to_string(),
            automation_id: "edit-main".to_string(),
            is_password: false,
        };
        let deadline = Deadline::from_ms(250);
        let value = jobj(identity_pairs(&identity, "EditorHost", 42, &deadline));
        assert_eq!(value.get("pid").and_then(Json::as_u64), Some(7));
        assert_eq!(value.get("window_pid").and_then(Json::as_u64), Some(42));
        assert_eq!(value.get("hwnd").and_then(Json::as_u64), Some(0x99));
        assert_eq!(
            value.get("control_type").and_then(Json::as_str),
            Some("Edit")
        );
        assert_eq!(
            value.get("control_type_id").and_then(Json::as_i64),
            Some(50004)
        );
        assert_eq!(value.get("class_name").and_then(Json::as_str), Some("Edit"));
        assert_eq!(
            value.get("automation_id").and_then(Json::as_str),
            Some("edit-main")
        );
        assert_eq!(value.get("is_password"), Some(&Json::Bool(false)));
        assert_eq!(
            value.get("window_class").and_then(Json::as_str),
            Some("EditorHost")
        );
        let Some(Json::Arr(runtime)) = value.get("element_runtime_id") else {
            panic!("runtime id must be a JSON array");
        };
        assert_eq!(runtime.len(), 2);
        assert_eq!(runtime[1].as_i64(), Some(12345));
        assert!(
            value
                .get("deadline_remaining_ms")
                .and_then(Json::as_u64)
                .is_some()
        );
    }

    #[test]
    fn pattern_failure_keeps_requested_window_and_already_read_focused_identity() {
        let original = answer_from_pattern_error(
            &windows::core::Error::from_hresult(windows::core::HRESULT(outcomes::E_NOINTERFACE_HR)),
            hwnd_from_u64(7),
            42,
        );
        let focused = jobj(vec![
            ("hwnd", juint(0)),
            ("pid", juint(42)),
            ("element_runtime_id", jarr(vec![jint(1), jint(2)])),
        ]);
        for original in [
            original.clone(),
            Answer::failed(ErrorCode::NoTextPattern, original.data),
        ] {
            let reply =
                with_capture_diagnostic(original.clone(), "focused_element", focused.clone());
            assert_eq!(reply.ok, original.ok);
            assert_eq!(reply.outcome, original.outcome);
            assert_eq!(reply.error, original.error);
            let data = reply.data.unwrap();
            assert_eq!(data.get("hwnd").and_then(Json::as_u64), Some(7));
            assert_eq!(
                data.get("hresult").and_then(Json::as_str),
                Some("0x80004002")
            );
            assert_eq!(data.get("focused_element"), Some(&focused));
        }
        let selected = Answer::captured(Outcome::Selected, jobj(vec![("text", jstr("Hello"))]));
        assert_eq!(
            with_capture_diagnostic(selected.clone(), "focused_element", focused),
            selected
        );
    }

    #[test]
    fn empty_selection_array_routes_document_and_window_to_clipboard_fallback() {
        let none = SupportedTextSelection_None.0;
        assert_eq!(
            empty_selection_array_outcome(50030, 1),
            Outcome::Unsupported
        );
        assert_eq!(
            empty_selection_array_outcome(50032, 1),
            Outcome::Unsupported
        );
        assert_eq!(
            empty_selection_array_outcome(50030, 2),
            Outcome::Unsupported
        );
        assert_eq!(
            empty_selection_array_outcome(50032, 2),
            Outcome::Unsupported
        );
        // Edit controls with selection support still distinguish zero-range empty
        // from unsupported controls without selection support.
        assert_eq!(empty_selection_array_outcome(50004, 1), Outcome::Empty);
        assert_eq!(
            empty_selection_array_outcome(50004, none),
            Outcome::Unsupported
        );
    }

    #[test]
    fn text_pattern_mismatch_classifies_unique_unusable_and_repeated_cases() {
        let doc: Vec<u16> = "Hello world\nUnique phrase here".encode_utf16().collect();
        let unique: Vec<u16> = "Unique phrase".encode_utf16().collect();
        // Drifted prefix offsets (off by one from block/newline accounting) resolve uniquely.
        assert_eq!(
            classify_text_pattern_mismatch(&doc, 11, 24, &unique, "drifted"),
            TextPatternMismatch::UniqueMatch { start: 12, end: 25 }
        );
        // Reversed prefix offsets still resolve when the selection occurs once.
        assert_eq!(
            classify_text_pattern_mismatch(&doc, 25, 12, &unique, "reversed"),
            TextPatternMismatch::UniqueMatch { start: 12, end: 25 }
        );

        // Formatting divergence (e.g. \r\n in GetSelection vs \n or \u{FFFC} in DocumentRange)
        // cannot be mapped in UIA and routes to Unsupported for clipboard fallback.
        let crlf_selected: Vec<u16> = "world\r\nUnique".encode_utf16().collect();
        assert!(matches!(
            classify_text_pattern_mismatch(&doc, 6, 19, &crlf_selected, "mismatch"),
            TextPatternMismatch::UnusablePattern {
                stage: "text_pattern_document_mismatch",
                ..
            }
        ));

        // Repeated selection with collapsed (0, 0) endpoints routes to Unsupported.
        let repeated_doc: Vec<u16> = "repeat and repeat".encode_utf16().collect();
        let repeated: Vec<u16> = "repeat".encode_utf16().collect();
        assert!(matches!(
            classify_text_pattern_mismatch(&repeated_doc, 0, 0, &repeated, "collapsed"),
            TextPatternMismatch::UnusablePattern {
                stage: "text_pattern_endpoints_unusable",
                ..
            }
        ));

        // Repeated selection with non-zero mismatched endpoints remains Ambiguous.
        assert!(matches!(
            classify_text_pattern_mismatch(&repeated_doc, 1, 7, &repeated, "mismatch"),
            TextPatternMismatch::Ambiguous {
                stage: "text_pattern_ambiguous_repeated",
                ..
            }
        ));

        // Empty selection remains Ambiguous.
        assert!(matches!(
            classify_text_pattern_mismatch(&doc, 0, 0, &[], "empty"),
            TextPatternMismatch::Ambiguous {
                stage: "text_pattern_empty_selection",
                ..
            }
        ));
    }
}
