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
    SupportedTextSelection_None, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start,
    TextUnit_Character, TreeScope_Children, UIA_ListControlTypeId, UIA_ListItemControlTypeId,
    UIA_SelectionPatternId, UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::Controls::EM_GETSEL;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetWindowThreadProcessId, IsWindow, SendMessageW,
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

fn hwnd_from_i64(value: i64) -> HWND {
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
    if !ok {
        return Integrity::Unknown;
    }
    // TOKEN_MANDATORY_LABEL begins with a SID_AND_ATTRIBUTES; the buffer is byte-aligned,
    // so the read is unaligned by construction.
    let label: TOKEN_MANDATORY_LABEL =
        unsafe { core::ptr::read_unaligned(buffer.as_ptr() as *const TOKEN_MANDATORY_LABEL) };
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

/// Reads a 1-based `VT_I4` SAFEARRAY. The length is capped so a malformed array cannot
/// allocate without bound.
unsafe fn read_int_safearray(array: *const SAFEARRAY) -> windows::core::Result<Vec<i32>> {
    let low = unsafe { SafeArrayGetLBound(array, 1) }?;
    let high = unsafe { SafeArrayGetUBound(array, 1) }?;
    let mut values = Vec::new();
    if high < low {
        return Ok(values);
    }
    let count = ((high - low + 1) as usize).min(64);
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
    // Individual property reads can fail when an element disappears mid-query; a missing
    // string is recorded as empty rather than guessed.
    let class_name = unsafe { element.CurrentClassName() }
        .map(bstr_text)
        .unwrap_or_default();
    let name = unsafe { element.CurrentName() }
        .map(bstr_text)
        .unwrap_or_default();
    let automation_id = unsafe { element.CurrentAutomationId() }
        .map(bstr_text)
        .unwrap_or_default();
    let is_password = unsafe { element.CurrentIsPassword() }
        .map(|value| value.as_bool())
        .unwrap_or(false);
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
        other => Answer::failed(other, Some(data)),
    }
}

fn timeout_answer(hwnd: i64, pid: u32, deadline: &Deadline, stage: &'static str) -> Answer {
    Answer::captured(
        Outcome::Timeout,
        jobj(vec![
            ("hwnd", juint(hwnd.max(0) as u64)),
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
    hwnd_value: i64,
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
    let hwnd = hwnd_from_i64(hwnd_value);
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
    match unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) } {
        Ok(pattern) => Ok(pattern),
        Err(error) => {
            let code = outcomes::classify_hresult(error.code().0);
            let data = jobj(failure_pairs(
                hwnd,
                pid,
                &error,
                "no usable text/selection pattern",
            ));
            match code {
                // A success HRESULT with no pattern object is how this build's
                // providers say "this control does not support the pattern".
                ErrorCode::UiaError if outcomes::is_absent_pattern(error.code().0) => {
                    Err(Answer::captured(Outcome::Unsupported, data))
                }
                ErrorCode::NoTextPattern => Err(Answer::captured(Outcome::Unsupported, data)),
                ErrorCode::AccessDenied => Err(Answer::captured(Outcome::Denied, data)),
                ErrorCode::TargetLost => Err(Answer::captured(Outcome::TargetLost, data)),
                other => Err(Answer::failed(other, Some(data))),
            }
        }
    }
}

fn identity_pairs(
    identity: &Identity,
    window_class_name: &str,
    deadline: &Deadline,
) -> Vec<(&'static str, Json)> {
    let mut pairs = identity.to_pairs();
    pairs.push(("window_class", jstr(window_class_name)));
    pairs.push(("deadline_remaining_ms", juint(deadline.remaining_ms())));
    pairs
}

fn with_detail(mut pairs: Vec<(&'static str, Json)>, detail: &str) -> Vec<(&'static str, Json)> {
    pairs.push(("detail", jstr(detail)));
    pairs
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

/// Reads the whole range, bounded by the capture cap. `GetText` counts characters
/// (UTF-16 code units); the returned unit count is the true provider length.
fn read_range_text(range: &IUIAutomationTextRange) -> windows::core::Result<(String, usize)> {
    let raw = unsafe { range.GetText(outcomes::MAX_CAPTURE_UNITS) }?;
    let text = bstr_text(raw);
    let units = text.encode_utf16().count();
    Ok((text, units))
}

/// Character offsets of a selection range inside the document range. `CompareEndpoints`
/// reports the signed distance between two endpoints, and the document range starts at
/// the document's first character, so the distances are absolute offsets.
fn range_offsets(
    document: &IUIAutomationTextRange,
    range: &IUIAutomationTextRange,
) -> windows::core::Result<(i32, i32)> {
    let start = unsafe {
        document.CompareEndpoints(
            TextPatternRangeEndpoint_Start,
            range,
            TextPatternRangeEndpoint_Start,
        )
    }?;
    let end = unsafe {
        document.CompareEndpoints(
            TextPatternRangeEndpoint_Start,
            range,
            TextPatternRangeEndpoint_End,
        )
    }?;
    Ok((start, end))
}

/// The document's characters, for a text-confirmed offset check. An unreadable
/// document yields an empty slice, which makes every check fail rather than pass.
fn document_units(document: &IUIAutomationTextRange) -> Vec<u16> {
    match read_range_text(document) {
        Ok((text, _)) => text.encode_utf16().collect(),
        Err(_) => Vec::new(),
    }
}

/// Where a selection sits in its document, in UTF-16 code units.
#[derive(Debug, PartialEq, Eq)]
pub enum SelectionOffsets {
    /// One forward range.
    Range { start: i32, end: i32 },
    /// The selection does not pin a single position. Never guessed.
    Ambiguous(String),
}

impl SelectionOffsets {
    /// Pure: the offsets of `selected` inside `document`.
    ///
    /// Some providers report selection endpoints that do not resolve against
    /// their own `DocumentRange`, so the document text is the only source that
    /// can be trusted: exactly one occurrence of the selected text *is* that
    /// selection, and zero or several occurrences are refused rather than
    /// guessed. Overlapping occurrences count separately, so a repeated run of
    /// characters cannot pass as unique.
    pub fn locate(document: &[u16], selected: &[u16]) -> SelectionOffsets {
        let mut found: Option<(i32, i32)> = None;
        let mut occurrences = 0usize;
        if !selected.is_empty() {
            let last = document.len().saturating_sub(selected.len());
            for index in 0..=last {
                if &document[index..index + selected.len()] == selected {
                    occurrences += 1;
                    if found.is_none() {
                        found = Some((
                            i32::try_from(index).unwrap_or(i32::MAX),
                            i32::try_from(index + selected.len()).unwrap_or(i32::MAX),
                        ));
                    }
                }
            }
        }
        match (occurrences, found) {
            (1, Some((start, end))) => SelectionOffsets::Range { start, end },
            (0, _) => SelectionOffsets::Ambiguous(
                "the selected text does not occur in the document text".to_string(),
            ),
            (many, _) => SelectionOffsets::Ambiguous(format!(
                "the selected text occurs {many} times in the document text"
            )),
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

/// Pure: slice a UTF-16 buffer by already-resolved bounds.
pub fn slice_units(units: &[u16], start: i32, end: i32) -> String {
    String::from_utf16_lossy(&units[start as usize..end as usize])
}

fn has_text_pattern(element: &IUIAutomationElement) -> bool {
    unsafe { element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }.is_ok()
}

fn value_pattern(element: &IUIAutomationElement) -> Option<IUIAutomationValuePattern> {
    unsafe { element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }.ok()
}

fn native_window(element: &IUIAutomationElement) -> Option<HWND> {
    let hwnd = unsafe { element.CurrentNativeWindowHandle() }.ok()?;
    if hwnd.is_invalid() { None } else { Some(hwnd) }
}

/// `EM_GETSEL` writes the start and end of the selection as DWORDs into the
/// message parameter; the end is (DWORD)-1 when the selection runs to the end
/// of the text. UIA's ValuePattern exposes the value but no selection, so this
/// documented control message is where a plain Win32 edit's range comes from.
fn em_getsel(control: HWND) -> (i32, i32) {
    let mut selection: [u32; 2] = [0, 0];
    unsafe {
        let _ = SendMessageW(
            control,
            EM_GETSEL,
            Some(WPARAM(0)),
            Some(LPARAM(selection.as_mut_ptr() as isize)),
        );
    }
    (selection[0] as i32, selection[1] as i32)
}

/// Resolves the element that can actually report the selection. A top-level
/// window normally exposes neither TextPattern nor ValuePattern — the control
/// inside it does — so the focused element is preferred when it belongs to the
/// requested process, with a bounded descendant search as the fallback. The
/// window element is returned when nothing better exists, so the caller can
/// still answer `unsupported` honestly instead of guessing a range.
fn resolve_capture_element(
    automation: &IUIAutomation,
    hwnd: HWND,
    pid: u32,
) -> Result<IUIAutomationElement, Answer> {
    let window = resolve_element(automation, hwnd, pid)?;
    if let Ok(focused) = unsafe { automation.GetFocusedElement() }
        && let Ok(focused_pid) = unsafe { focused.CurrentProcessId() }
        && focused_pid as u32 == pid
    {
        return Ok(focused);
    }
    match find_pattern_element(automation, &window) {
        Some(found) => Ok(found),
        None => Ok(window),
    }
}

/// Bounded breadth-first search for the first descendant that can report text:
/// TextPattern first, then ValuePattern. Bounds keep a hostile tree cheap.
fn find_pattern_element(
    automation: &IUIAutomation,
    window: &IUIAutomationElement,
) -> Option<IUIAutomationElement> {
    const MAX_SEARCH_DEPTH: u32 = 4;
    const MAX_SEARCH_NODES: usize = 64;
    let walker = unsafe { automation.RawViewWalker() }.ok()?;
    let mut queue: std::collections::VecDeque<(IUIAutomationElement, u32)> =
        std::collections::VecDeque::new();
    queue.push_back((window.clone(), 0));
    let mut visited = 0usize;
    while let Some((element, depth)) = queue.pop_front() {
        visited += 1;
        if visited > MAX_SEARCH_NODES {
            return None;
        }
        if depth > 0 {
            if has_text_pattern(&element) {
                return Some(element);
            }
            if value_pattern(&element).is_some() {
                return Some(element);
            }
        }
        if depth >= MAX_SEARCH_DEPTH {
            continue;
        }
        let mut child = unsafe { walker.GetFirstChildElement(&element) }.ok();
        while let Some(node) = child {
            queue.push_back((node.clone(), depth + 1));
            child = unsafe { walker.GetNextSiblingElement(&node) }.ok();
        }
    }
    None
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
    let Some(pattern) = value_pattern(element) else {
        return Answer::captured(
            Outcome::Unsupported,
            jobj(with_detail(
                data,
                "the element exposes neither TextPattern nor ValuePattern",
            )),
        );
    };
    let value = match unsafe { pattern.CurrentValue() } {
        Ok(value) => bstr_text(value),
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
    // A standard edit control reports no UIA TextPattern and, on this build,
    // `EM_GETSEL` writes only the end position — so a range it cannot account
    // for is refused rather than approximated.
    let (raw_start, raw_end) = em_getsel(control);
    data.push(("selection_source", jstr("value_pattern")));
    let units: Vec<u16> = value.encode_utf16().collect();
    match resolve_value_range(raw_start, raw_end, units.len() as i32) {
        ValueRange::Ambiguous(detail) => {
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
            let selected = slice_units(&units, start, end);
            let bytes = selected.len();
            if outcomes::exceeds_capture_cap((end - start) as usize, bytes) {
                data.push(("truncated", jbool(true)));
                data.push(("limit_bytes", juint(outcomes::MAX_CAPTURE_BYTES as u64)));
                data.push(("text_utf8_len", juint(bytes as u64)));
                return Answer::captured(Outcome::Truncated, jobj(data));
            }
            data.push(("text", jstr(&selected)));
            data.push(("text_utf8_len", juint(bytes as u64)));
            data.push((
                "text_sha256",
                jstr(sha256::to_hex(sha256::digest(selected.as_bytes()))),
            ));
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
    let Some(pattern) = value_pattern(element) else {
        return Answer::captured(
            Outcome::Unsupported,
            jobj(with_detail(
                data,
                "the element exposes neither TextPattern nor ValuePattern",
            )),
        );
    };
    let value = match unsafe { pattern.CurrentValue() } {
        Ok(value) => bstr_text(value),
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
    let text = slice_units(&units, args.start as i32, args.end as i32);
    let bytes = text.len();
    if outcomes::exceeds_capture_cap((args.end - args.start) as usize, bytes) {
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
        assert_eq!(slice_units(&units, 0, 5), "naïve");
        assert_eq!(slice_units(&units, 6, 8), "😀");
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
    let data = identity_pairs(&identity, &class_name, &args.deadline);
    if identity.is_password {
        return Answer::captured(
            Outcome::Protected,
            jobj(with_detail(
                data,
                "UIA reports a protected field (IsPassword)",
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
            if value_pattern(&element).is_some() {
                return value_capture(&element, hwnd, args.pid, data);
            }
            return answer;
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
        if support == SupportedTextSelection_None.0 {
            // No selection support and nothing selected: the contract's `unsupported`.
            return Answer::captured(
                Outcome::Unsupported,
                jobj(with_detail(
                    data,
                    "UIA reports no selection support and no selected range",
                )),
            );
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
    // Offsets come from the provider's own endpoint arithmetic when the
    // document text confirms it. Some providers report endpoints that do not
    // resolve against their own `DocumentRange` (a negative `CompareEndpoints`
    // distance for a range plainly inside the text); there the document text is
    // the only trustworthy source. Either way the child never invents a range.
    let (offsets, source, raw_endpoints) = match range_offsets(&document, &range) {
        Ok((first, second)) => {
            let (low, high) = (first.min(second), first.max(second));
            let text_units = document_units(&document);
            let offsets = if range_matches_text(&text_units, low, high, &selected) {
                SelectionOffsets::Range {
                    start: low,
                    end: high,
                }
            } else {
                SelectionOffsets::locate(&text_units, &selected)
            };
            (offsets, "compare_endpoints", Some((low, high)))
        }
        Err(_) => (
            SelectionOffsets::locate(&document_units(&document), &selected),
            "document_text",
            None,
        ),
    };
    if let Some((first, second)) = raw_endpoints {
        data.push(("endpoints_raw", range_json(first, second)));
    }
    let (start, end) = match offsets {
        SelectionOffsets::Range { start, end } => (start, end),
        SelectionOffsets::Ambiguous(reason) => {
            return Answer::captured(
                Outcome::Ambiguous,
                jobj(with_detail(
                    data,
                    &format!("{reason} (offsets_source={source})"),
                )),
            );
        }
    };
    data.push(("offsets_source", jstr(source)));
    data.push(("selection_ranges", jarr(vec![range_json(start, end)])));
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
    Answer::info(jobj(identity_pairs(&identity, &class_name, &args.deadline)))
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
    let mut data = identity_pairs(&identity, &class_name, &args.deadline);
    if identity.is_password {
        return Answer::captured(
            Outcome::Protected,
            jobj(with_detail(
                data,
                "UIA reports a protected field (IsPassword)",
            )),
        );
    }
    if args.start > i32::MAX as i64 || args.end > i32::MAX as i64 {
        return Answer::failed(
            ErrorCode::InvalidArg,
            Some(jobj(vec![(
                "detail",
                jstr("range offsets exceed the UIA character range"),
            )])),
        );
    }
    if args.deadline.expired() {
        return timeout_answer(args.hwnd, args.pid, &args.deadline, "before_text_pattern");
    }
    // Verification must read the same control the capture came from, so the
    // ValuePattern path is available here too.
    let pattern = match text_pattern(&element, hwnd, args.pid) {
        Ok(pattern) => pattern,
        Err(answer) => {
            if value_pattern(&element).is_some() {
                return value_read_range(&element, hwnd, args.pid, args, data);
            }
            return answer;
        }
    };
    let document = match unsafe { pattern.DocumentRange() } {
        Ok(document) => document,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "DocumentRange failed"),
    };
    let range = match unsafe { document.Clone() } {
        Ok(range) => range,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "TextRange.Clone failed"),
    };
    // Collapse the clone onto the document start, then move End and Start forward by the
    // requested character counts. A short document moves an endpoint less than asked,
    // which is reported as `ambiguous` instead of a silently shorter read.
    let collapsed = unsafe {
        range.MoveEndpointByRange(
            TextPatternRangeEndpoint_End,
            &document,
            TextPatternRangeEndpoint_Start,
        )
    };
    if let Err(error) = collapsed {
        return answer_from_error(&error, hwnd, args.pid, "MoveEndpointByRange failed");
    }
    let wanted_start = args.start as i32;
    let wanted_end = args.end as i32;
    let moved_end = match unsafe {
        range.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, wanted_end)
    } {
        Ok(moved) => moved,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "MoveEndpointByUnit(End) failed");
        }
    };
    let moved_start = match unsafe {
        range.MoveEndpointByUnit(
            TextPatternRangeEndpoint_Start,
            TextUnit_Character,
            wanted_start,
        )
    } {
        Ok(moved) => moved,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "MoveEndpointByUnit(Start) failed");
        }
    };
    data.push(("requested_range", range_json(wanted_start, wanted_end)));
    if moved_start != wanted_start || moved_end != wanted_end {
        let mut unresolved = data;
        unresolved.push(("resolved_range", range_json(moved_start, moved_end)));
        return Answer::captured(
            Outcome::Ambiguous,
            jobj(with_detail(
                unresolved,
                "the requested character range does not exist in the document",
            )),
        );
    }
    data.push(("resolved_range", range_json(wanted_start, wanted_end)));
    data.push((
        "selection_ranges",
        jarr(vec![range_json(wanted_start, wanted_end)]),
    ));
    let (range_text, _units) = match read_range_text(&range) {
        Ok(value) => value,
        Err(error) => return answer_from_error(&error, hwnd, args.pid, "TextRange.GetText failed"),
    };
    // A provider's endpoints are a claim, not a fact: this build's Notepad
    // control reports the move it was asked for and then hands back text from
    // the start offset to the end of the document. The document text is what
    // the offsets *mean*, so the slice is the answer and the provider's own
    // read is kept as the cross-check that says which path was taken.
    let document_text = match read_range_text(&document) {
        Ok((text, _)) => text,
        Err(error) => {
            return answer_from_error(&error, hwnd, args.pid, "DocumentRange.GetText failed");
        }
    };
    let document_units: Vec<u16> = document_text.encode_utf16().collect();
    let document_total_units = document_units.len();
    let (low, high) = (wanted_start as usize, wanted_end as usize);
    let (text, units, source) = match document_units.get(low..high) {
        Some(window) => {
            let slice = String::from_utf16_lossy(window);
            let source = if slice == range_text {
                "range_matches_document"
            } else {
                "document_text"
            };
            let units = slice.encode_utf16().count();
            (slice, units, source)
        }
        None => {
            // The requested characters do not exist in the document text even
            // though the provider claimed a range.
            let mut unresolved = data;
            unresolved.push(("provider_text_len", juint(range_text.len() as u64)));
            return Answer::captured(
                Outcome::Ambiguous,
                jobj(with_detail(
                    unresolved,
                    "the requested character range is not present in the document text",
                )),
            );
        }
    };
    data.push(("read_source", jstr(source)));
    data.push(("provider_text_len", juint(range_text.len() as u64)));
    // Offsets are UTF-16 units and `text_utf8_len` is UTF-8 bytes. A read of 33
    // units that contains multi-byte characters is legitimately more than 33
    // bytes, so both counts are recorded together: comparing a byte count
    // against a unit count is what makes a correct read look like a wrong span.
    data.push(("text_units", juint(units as u64)));
    data.push(("document_units_total", juint(document_total_units as u64)));
    data.push((
        "provider_text_units",
        juint(range_text.encode_utf16().count() as u64),
    ));
    let bytes = text.len();
    // The cap applies to what is actually read back: a provider that ignores
    // the endpoint move can hand back a whole document, and that must be
    // refused as `truncated` rather than compared against an expectation.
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
    fn hwnd_round_trip_through_the_wire_representation() {
        for value in [0i64, 1, 0x0000_0000_0001_2345, i64::MAX] {
            let hwnd = hwnd_from_i64(value);
            assert_eq!(hwnd_to_u64(hwnd), value as usize as u64);
        }
        assert!(hwnd_from_i64(0).is_invalid());
        assert!(!hwnd_from_i64(1).is_invalid());
    }

    #[test]
    fn a_unique_occurrence_locates_the_selection() {
        let document: Vec<u16> = "Hello world".encode_utf16().collect();
        let selected: Vec<u16> = "Hello".encode_utf16().collect();
        assert_eq!(
            SelectionOffsets::locate(&document, &selected),
            SelectionOffsets::Range { start: 0, end: 5 }
        );
        let selected: Vec<u16> = "world".encode_utf16().collect();
        assert_eq!(
            SelectionOffsets::locate(&document, &selected),
            SelectionOffsets::Range { start: 6, end: 11 }
        );
    }

    #[test]
    fn a_repeated_occurrence_is_ambiguous_never_the_first_match() {
        // "to be" occurs twice; reporting the first would be a guess.
        let document: Vec<u16> = "to be, or not to be".encode_utf16().collect();
        let selected: Vec<u16> = "to be".encode_utf16().collect();
        assert!(matches!(
            SelectionOffsets::locate(&document, &selected),
            SelectionOffsets::Ambiguous(reason) if reason.contains("occurs 2 times")
        ));
        // Overlapping occurrences count separately.
        let document: Vec<u16> = "aaaa".encode_utf16().collect();
        let selected: Vec<u16> = "aa".encode_utf16().collect();
        assert!(matches!(
            SelectionOffsets::locate(&document, &selected),
            SelectionOffsets::Ambiguous(_)
        ));
        // Text the document does not contain is a refusal, not offset 0.
        assert!(matches!(
            SelectionOffsets::locate(&document, &"zz".encode_utf16().collect::<Vec<u16>>()),
            SelectionOffsets::Ambiguous(_)
        ));
        assert!(matches!(
            SelectionOffsets::locate(&document, &Vec::new()),
            SelectionOffsets::Ambiguous(_)
        ));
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
    fn selection_support_names_are_the_documented_enumeration() {
        assert_eq!(
            selection_support_name(SupportedTextSelection_None.0),
            "None"
        );
        assert_eq!(selection_support_name(1), "Single");
        assert_eq!(selection_support_name(2), "Multiple");
        assert_eq!(selection_support_name(99), "None");
    }

    #[test]
    fn range_json_uses_character_offsets() {
        let value = range_json(3, 11);
        assert_eq!(value.get("start").and_then(Json::as_i64), Some(3));
        assert_eq!(value.get("end").and_then(Json::as_i64), Some(11));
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
        let value = jobj(identity_pairs(&identity, "Notepad", &deadline));
        assert_eq!(value.get("pid").and_then(Json::as_u64), Some(7));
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
            Some("Notepad")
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
}
