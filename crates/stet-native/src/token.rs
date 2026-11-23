//! Target token (§5) and the pre-injection verification decision.
//!
//! §5 fixes the recorded field set and the verification order; the decision
//! function here is pure so every refusal path is testable without a
//! desktop. The orchestrator performs the *observations* (physical key
//! state, foreground window, focused control, live selected text) and this
//! module judges them.
//!
//! Deliberate choices, both documented rather than guessed:
//!
//! * Runtime IDs are not persistent across jobs. Within this frozen job a
//!   different or missing runtime ID cannot prove the same focused element;
//!   conservative refusal beats equating two nonunique signatures.
//! * A live range that cannot be read back is judged `stale_original`: an
//!   un-readable range cannot be *shown* to still contain the captured
//!   original, and the probe never edits what it could not re-read.

use crate::json::Json;
use crate::sha256;

/// How the text was obtained, per §5 (`uia` | `clipboard_capture`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMethod {
    /// UIA text/selection pattern answered directly.
    Uia,
    /// The single §4 fallback: snapshot + `Ctrl+C` + attributable sequence
    /// change.
    ClipboardCapture,
}

impl CaptureMethod {
    pub fn code(self) -> &'static str {
        match self {
            CaptureMethod::Uia => "uia",
            CaptureMethod::ClipboardCapture => "clipboard_capture",
        }
    }

    pub fn parse(word: &str) -> Option<CaptureMethod> {
        match word {
            "uia" => Some(CaptureMethod::Uia),
            "clipboard_capture" => Some(CaptureMethod::ClipboardCapture),
            _ => None,
        }
    }

    /// Whether the text came from §6's single clipboard fallback rather
    /// than a direct accessibility read. A `ClipboardCapture` token proves
    /// only how the text was obtained, never that a replacement was
    /// authorised: the range and the whole document still have to be
    /// verified before injection. A control that answers no text pattern at
    /// all is the one case where they cannot be read, so that path is
    /// admitted on the window and process identity alone and records
    /// `admitted_on_window_only` instead of reporting comparisons it never
    /// made.
    pub fn is_fallback(self) -> bool {
        matches!(self, CaptureMethod::ClipboardCapture)
    }
}

/// A half-open UTF-16 selection range, as UIA reports it. UIA text ranges
/// are expressed in *characters* (UTF-16 code units for the native text
/// pattern); the probe records them verbatim and never reinterprets them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionRange {
    pub start: i32,
    pub end: i32,
}

impl SelectionRange {
    pub fn new(start: i32, end: i32) -> SelectionRange {
        SelectionRange { start, end }
    }
    pub fn len_units(self) -> i64 {
        i64::from(self.end) - i64::from(self.start)
    }

    /// A positive zero-length range is the `empty` outcome's evidence (§4).
    pub fn is_empty(self) -> bool {
        self.len_units() == 0
    }

    pub fn contains(self, other: SelectionRange) -> bool {
        self.start <= other.start && other.end <= self.end
    }
}

/// Control identity used for the `target_mismatch` decision: control type +
/// class name + automation id. Mirrors the §9.1 `data` fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ControlSignature {
    /// UIA programmatic control-type name, e.g. `Edit`.
    pub control_type: String,
    /// Win32 class name of the element's window, e.g. `Edit`.
    pub class_name: String,
    /// UIA `AutomationId`; frequently empty for Win32 controls, which is
    /// why it is only one third of the signature.
    pub automation_id: String,
}

impl ControlSignature {
    pub fn new(
        control_type: impl Into<String>,
        class_name: impl Into<String>,
        automation_id: impl Into<String>,
    ) -> ControlSignature {
        ControlSignature {
            control_type: control_type.into(),
            class_name: class_name.into(),
            automation_id: automation_id.into(),
        }
    }

    /// Matches control identity within a verified UIA runtime element.
    /// Web/Electron hosts expose live DOM CSS classes through `class_name`,
    /// which can toggle focus classes (e.g. `ProseMirror-focused`) when
    /// focus shifts; `control_type` and `automation_id` remain invariant for
    /// the same `element_runtime_id`.
    pub fn matches_same_runtime_element(&self, other: &ControlSignature) -> bool {
        self.control_type == other.control_type && self.automation_id == other.automation_id
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("control_type", Json::string(&self.control_type)),
            ("class_name", Json::string(&self.class_name)),
            ("automation_id", Json::string(&self.automation_id)),
        ])
    }

    pub fn from_json(value: &Json) -> Result<ControlSignature, String> {
        Ok(ControlSignature {
            control_type: value.require_str("control_type")?.to_string(),
            class_name: value.require_str("class_name")?.to_string(),
            automation_id: value.require_str("automation_id")?.to_string(),
        })
    }

    /// Human-readable form for evidence notes.
    pub fn describe(&self) -> String {
        format!(
            "{}|{}|{}",
            self.control_type, self.class_name, self.automation_id
        )
    }
}

/// The §5 per-job token. Constructed once at capture time and never
/// mutated: it is the authority every later check is judged against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetToken {
    pub pid: u32,
    /// Process creation time (`GetProcessTimes`), in 100 ns FILETIME ticks.
    /// Detectes pid reuse: same pid, different lifetime ⇒ `target_lost`.
    pub pid_start_time: u64,
    pub hwnd: u64,
    /// Must match this job; not a persistent identity across jobs.
    pub element_runtime_id: Vec<i32>,
    pub control_signature: ControlSignature,
    pub selection_range: SelectionRange,
    pub original_text: String,
    /// Lowercase hex SHA-256 of `original_text`'s UTF-8 bytes.
    pub original_sha256: String,
    /// Hash of the complete original document; raw document stays in capture RAM.
    pub original_document_sha256: String,
    pub capture_method: CaptureMethod,
    pub focus_epoch: u64,
    pub input_epoch: u64,
    /// Wall-clock milliseconds since the UNIX epoch, for evidence ordering.
    pub captured_at_ms: u64,
}

impl TargetToken {
    /// Build a token, deriving `original_sha256` from `original_text` so the
    /// fingerprint can never disagree with the text.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pid: u32,
        pid_start_time: u64,
        hwnd: u64,
        element_runtime_id: Vec<i32>,
        control_signature: ControlSignature,
        selection_range: SelectionRange,
        original_text: impl Into<String>,
        original_document: &str,
        capture_method: CaptureMethod,
        focus_epoch: u64,
        input_epoch: u64,
        captured_at_ms: u64,
    ) -> TargetToken {
        let original_text = original_text.into();
        let original_sha256 = sha256::hex_digest_str(&original_text);
        let original_document_sha256 = sha256::hex_digest_str(original_document);
        TargetToken {
            pid,
            pid_start_time,
            hwnd,
            element_runtime_id,
            control_signature,
            selection_range,
            original_text,
            original_sha256,
            original_document_sha256,
            capture_method,
            focus_epoch,
            input_epoch,
            captured_at_ms,
        }
    }

    /// Does this token's fingerprint still describe its own text?
    pub fn fingerprint_consistent(&self) -> bool {
        self.original_sha256 == sha256::hex_digest_str(&self.original_text)
    }

    /// UTF-16 code-unit length of the captured text: what UIA's `end - start`
    /// should equal for a native edit control.
    pub fn utf16_units(&self) -> usize {
        self.original_text.encode_utf16().count()
    }

    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("pid", Json::Int(i64::from(self.pid))),
            ("pid_start_time", Json::UInt(self.pid_start_time)),
            ("hwnd", Json::UInt(self.hwnd)),
            (
                "element_runtime_id",
                Json::Array(
                    self.element_runtime_id
                        .iter()
                        .map(|id| Json::Int(i64::from(*id)))
                        .collect(),
                ),
            ),
            ("control_signature", self.control_signature.to_json()),
            (
                "selection_range",
                Json::object(vec![
                    ("start", Json::Int(i64::from(self.selection_range.start))),
                    ("end", Json::Int(i64::from(self.selection_range.end))),
                ]),
            ),
            ("original_text", Json::string(&self.original_text)),
            ("original_sha256", Json::string(&self.original_sha256)),
            (
                "original_document_sha256",
                Json::string(&self.original_document_sha256),
            ),
            ("capture_method", Json::string(self.capture_method.code())),
            ("focus_epoch", Json::UInt(self.focus_epoch)),
            ("input_epoch", Json::UInt(self.input_epoch)),
            ("captured_at_ms", Json::UInt(self.captured_at_ms)),
        ])
    }

    pub fn from_json(value: &Json) -> Result<TargetToken, String> {
        let element_runtime_id = match value.get("element_runtime_id") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => items
                .iter()
                .map(|item| {
                    item.as_i64()
                        .and_then(|i| i32::try_from(i).ok())
                        .ok_or_else(|| "element_runtime_id entry is not an i32".to_string())
                })
                .collect::<Result<Vec<i32>, String>>()?,
            Some(_) => return Err("field `element_runtime_id` is not an array".to_string()),
        };
        let selection_range = SelectionRange::new(
            i32::try_from(
                value
                    .require("selection_range")?
                    .require("start")?
                    .as_i64()
                    .ok_or("selection_range.start is not an integer")?,
            )
            .map_err(|_| "selection_range.start out of i32 range".to_string())?,
            i32::try_from(
                value
                    .require("selection_range")?
                    .require("end")?
                    .as_i64()
                    .ok_or("selection_range.end is not an integer")?,
            )
            .map_err(|_| "selection_range.end out of i32 range".to_string())?,
        );
        let capture_method = CaptureMethod::parse(value.require_str("capture_method")?)
            .ok_or_else(|| "unknown capture_method".to_string())?;
        Ok(TargetToken {
            pid: value.require_u32("pid")?,
            pid_start_time: value.require_u64("pid_start_time")?,
            original_document_sha256: value.require_str("original_document_sha256")?.to_string(),
            hwnd: value.require_u64("hwnd")?,
            element_runtime_id,
            control_signature: ControlSignature::from_json(value.require("control_signature")?)?,
            selection_range,
            original_text: value.require_str("original_text")?.to_string(),
            original_sha256: value.require_str("original_sha256")?.to_string(),
            capture_method,
            focus_epoch: value.require_u64("focus_epoch")?,
            input_epoch: value.require_u64("input_epoch")?,
            captured_at_ms: value.require_u64("captured_at_ms")?,
        })
    }
}

/// Physical keys that must be released before injection (§5). A held
/// modifier would change the injected chord, including Windows shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchedKey {
    Trigger,
    Shift,
    Control,
    Alt,
    Enter,
    LeftWindows,
    RightWindows,
}

impl WatchedKey {
    pub fn code(self) -> &'static str {
        match self {
            WatchedKey::Trigger => "trigger",
            WatchedKey::Shift => "shift",
            WatchedKey::Control => "control",
            WatchedKey::Alt => "alt",
            WatchedKey::Enter => "enter",
            WatchedKey::LeftWindows => "left_windows",
            WatchedKey::RightWindows => "right_windows",
        }
    }

    /// Every watched key, including both Windows modifiers.
    pub const ALL: [WatchedKey; 7] = [
        WatchedKey::Trigger,
        WatchedKey::Shift,
        WatchedKey::Control,
        WatchedKey::Alt,
        WatchedKey::Enter,
        WatchedKey::LeftWindows,
        WatchedKey::RightWindows,
    ];
}

/// One live observation, taken immediately before injection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveObservation {
    /// Watched keys still down after the bounded release wait. Anything but
    /// an empty vector is `keys_held`.
    pub keys_down: Vec<WatchedKey>,
    /// `IsWindow(token.hwnd)`.
    pub window_exists: bool,
    /// `OpenProcess`/`GetProcessTimes` succeeded (process still alive).
    pub process_alive: bool,
    /// Creation time of `token.pid`'s process now, `None` if unreadable.
    pub pid_start_time: Option<u64>,
    /// `GetForegroundWindow()`.
    pub foreground_hwnd: u64,
    /// Owner pid of `foreground_hwnd` (0 if unreadable).
    pub foreground_pid: u32,
    /// Signature of the focused control inside `foreground_hwnd`.
    pub focused_control: Option<ControlSignature>,
    /// Live text of `token.selection_range`, re-read from the target;
    pub element_runtime_id: Option<Vec<i32>>,
    pub selection_range: Option<SelectionRange>,
    pub live_document_sha256: Option<String>,
    /// `None` when the range could not be read back.
    pub live_text: Option<String>,
}

impl LiveObservation {
    /// A placeholder for evidence construction before the real observation
    /// lands; deliberately all-negative so it can never be mistaken for a
    /// successful observation.
    pub fn unknown() -> LiveObservation {
        LiveObservation {
            keys_down: Vec::new(),
            window_exists: false,
            process_alive: false,
            pid_start_time: None,
            foreground_hwnd: 0,
            foreground_pid: 0,
            focused_control: None,
            live_text: None,
            element_runtime_id: None,
            selection_range: None,
            live_document_sha256: None,
        }
    }
}

/// Bound on the physical-release wait (§5): poll for up to 500 ms, then
/// `refused(keys_held)`.
pub const KEYS_RELEASE_WAIT_MS: u64 = 500;

/// "≤3 retries of the *check* only" (§5): the observation/decision sequence
/// runs at most four times, and retries never re-inject.
pub const MAX_VERIFY_CHECKS: u32 = 4;

/// Physical-release polling policy, pure and clock-free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseWait {
    /// Milliseconds elapsed since the release wait began.
    pub waited_ms: u64,
}

impl Default for ReleaseWait {
    fn default() -> Self {
        Self::new()
    }
}

impl ReleaseWait {
    pub fn new() -> ReleaseWait {
        ReleaseWait { waited_ms: 0 }
    }

    /// Whether another poll is allowed to happen at `elapsed_ms`.
    pub fn still_waiting(elapsed_ms: u64) -> bool {
        elapsed_ms < KEYS_RELEASE_WAIT_MS
    }

    /// Verdict of one poll.
    pub fn verdict(&self, keys_down: &[WatchedKey], elapsed_ms: u64) -> KeyWaitVerdict {
        if keys_down.is_empty() {
            KeyWaitVerdict::Released
        } else if Self::still_waiting(elapsed_ms) {
            KeyWaitVerdict::KeepWaiting
        } else {
            KeyWaitVerdict::KeysHeld(keys_down.to_vec())
        }
    }
}

/// Outcome of one physical-key poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyWaitVerdict {
    /// All watched keys are up; proceed.
    Released,
    /// Still down, within the 500 ms budget.
    KeepWaiting,
    /// Still down when the budget expired ⇒ `refused(keys_held)`.
    KeysHeld(Vec<WatchedKey>),
}

/// Judge an observation against the token, returning the specific §5
/// refusal when the probe must not inject.
///
/// Order is deliberate and documented on each branch; in particular a
/// vanished target is reported `target_lost` rather than `focus_lost`, and
/// a different control inside the *correct* foreground window is
/// `target_mismatch` (scenario A8) while a different foreground window is
/// `focus_lost` (scenario A9).
pub fn verify_before_injection(
    token: &TargetToken,
    observed: &LiveObservation,
) -> Result<(), PreInjectionRefusal> {
    // 1. Physical keys: injecting while a modifier is held would corrupt the
    //    text, so this is checked first (§5).
    if !observed.keys_down.is_empty() {
        return Err(PreInjectionRefusal::KeysHeld(observed.keys_down.clone()));
    }
    // 2. Target liveness before identity: a destroyed window or a dead
    //    process is `target_lost`, not a mismatch.
    if !observed.window_exists || !observed.process_alive {
        return Err(PreInjectionRefusal::TargetLost(
            "window or process no longer exists",
        ));
    }
    // 3. Process lifetime: the same pid with a different creation time is a
    //    reused pid, i.e. the captured process is gone.
    match observed.pid_start_time {
        Some(start) if start == token.pid_start_time => {}
        Some(_) => {
            return Err(PreInjectionRefusal::TargetLost(
                "process lifetime changed (pid reused)",
            ));
        }
        None => {
            return Err(PreInjectionRefusal::TargetLost(
                "process lifetime unreadable",
            ));
        }
    }
    // 4. Foreground window: the caller attempts `SetForegroundWindow` once
    //    before re-checking; if the capture window still is not foreground,
    //    the probe refuses rather than stealing focus repeatedly.
    if observed.foreground_hwnd != token.hwnd {
        return Err(PreInjectionRefusal::FocusLost);
    }
    // 5. The foreground window must still belong to the captured process
    //    (a reused hwnd for another process is a lost target).
    if observed.foreground_pid != token.pid {
        return Err(PreInjectionRefusal::TargetLost(
            "foreground window belongs to another process",
        ));
    }
    // 6. This job's runtime identity and focused control signature must match.
    if token.element_runtime_id.is_empty()
        || observed.element_runtime_id.as_deref() != Some(token.element_runtime_id.as_slice())
    {
        return Err(PreInjectionRefusal::TargetMismatch);
    }
    match &observed.focused_control {
        Some(signature) if signature.matches_same_runtime_element(&token.control_signature) => {}
        Some(_) => return Err(PreInjectionRefusal::TargetMismatch),
        None => return Err(PreInjectionRefusal::TargetMismatch),
    }
    // 7. The range, selected text and whole-document hash must still match.
    if observed.selection_range != Some(token.selection_range) {
        return Err(PreInjectionRefusal::StaleOriginal);
    }
    //    An unreadable range is treated as not-equal (see module doc).
    match &observed.live_text {
        Some(text) if *text == token.original_text => {}
        Some(_) => return Err(PreInjectionRefusal::StaleOriginal),
        None => return Err(PreInjectionRefusal::StaleOriginal),
    }
    if observed.live_document_sha256.as_deref() != Some(token.original_document_sha256.as_str()) {
        return Err(PreInjectionRefusal::StaleOriginal);
    }
    Ok(())
}

/// The §5 refusal, carrying the keys that were held where relevant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreInjectionRefusal {
    KeysHeld(Vec<WatchedKey>),
    FocusLost,
    TargetLost(&'static str),
    TargetMismatch,
    StaleOriginal,
}

impl PreInjectionRefusal {
    /// Maps onto the orchestrator's [`crate::state::Refusal`] code.
    pub fn reason_code(&self) -> &'static str {
        match self {
            PreInjectionRefusal::KeysHeld(_) => "keys_held",
            PreInjectionRefusal::FocusLost => "focus_lost",
            PreInjectionRefusal::TargetLost(_) => "target_lost",
            PreInjectionRefusal::TargetMismatch => "target_mismatch",
            PreInjectionRefusal::StaleOriginal => "stale_original",
        }
    }

    pub fn as_refusal(&self) -> crate::state::Refusal {
        match self {
            PreInjectionRefusal::KeysHeld(_) => crate::state::Refusal::KeysHeld,
            PreInjectionRefusal::FocusLost => crate::state::Refusal::FocusLost,
            PreInjectionRefusal::TargetLost(_) => crate::state::Refusal::TargetLost,
            PreInjectionRefusal::TargetMismatch => crate::state::Refusal::TargetMismatch,
            PreInjectionRefusal::StaleOriginal => crate::state::Refusal::StaleOriginal,
        }
    }

    /// One-line detail for `events.jsonl`.
    pub fn detail(&self) -> String {
        match self {
            PreInjectionRefusal::KeysHeld(keys) => {
                let names: Vec<&str> = keys.iter().map(|key| key.code()).collect();
                format!("physical keys still down: {}", names.join(","))
            }
            PreInjectionRefusal::FocusLost => "captured window is not foreground".to_string(),
            PreInjectionRefusal::TargetLost(why) => (*why).to_string(),
            PreInjectionRefusal::TargetMismatch => "focused control identity differs".to_string(),
            PreInjectionRefusal::StaleOriginal => {
                "live selection or document no longer equals the capture".to_string()
            }
        }
    }
}

/// Truth table used by the retry policy: whether a failed check may be
/// repeated. Only the *check* is repeatable, and only once.
pub fn retry_allowed(checks_done: u32) -> bool {
    checks_done < MAX_VERIFY_CHECKS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token() -> TargetToken {
        TargetToken::new(
            4242,
            133_000_000_000_000_000,
            0x0000_0000_0012_3456,
            vec![42, 7],
            ControlSignature::new("Edit", "Edit", "edit-main"),
            SelectionRange::new(10, 21),
            "Hello world",
            "0123456789Hello world",
            CaptureMethod::Uia,
            3,
            5,
            1_700_000_000_000,
        )
    }

    fn good_observation() -> LiveObservation {
        LiveObservation {
            keys_down: Vec::new(),
            window_exists: true,
            process_alive: true,
            pid_start_time: Some(133_000_000_000_000_000),
            foreground_hwnd: 0x0000_0000_0012_3456,
            foreground_pid: 4242,
            focused_control: Some(ControlSignature::new("Edit", "Edit", "edit-main")),
            live_text: Some("Hello world".to_string()),
            element_runtime_id: Some(vec![42, 7]),
            selection_range: Some(SelectionRange::new(10, 21)),
            live_document_sha256: Some(sha256::hex_digest_str("0123456789Hello world")),
        }
    }

    #[test]
    fn accepts_a_fully_matching_observation() {
        assert_eq!(
            verify_before_injection(&token(), &good_observation()),
            Ok(())
        );
    }

    #[test]
    fn equal_signature_cannot_authorize_a_different_live_element() {
        let mut observed = good_observation();
        observed.element_runtime_id = Some(vec![42, 8]);
        assert_eq!(
            verify_before_injection(&token(), &observed),
            Err(PreInjectionRefusal::TargetMismatch)
        );
        observed.element_runtime_id = None;
        assert_eq!(
            verify_before_injection(&token(), &observed),
            Err(PreInjectionRefusal::TargetMismatch)
        );
    }

    #[test]
    fn moved_selection_and_same_length_context_edit_refuse_unchanged_selected_text() {
        let mut observed = good_observation();
        observed.selection_range = Some(SelectionRange::new(9, 20));
        assert_eq!(
            verify_before_injection(&token(), &observed),
            Err(PreInjectionRefusal::StaleOriginal)
        );
        observed = good_observation();
        observed.live_document_sha256 = Some(sha256::hex_digest_str("XXXXXXXXXXHello world"));
        assert_eq!(
            verify_before_injection(&token(), &observed),
            Err(PreInjectionRefusal::StaleOriginal)
        );
    }

    #[test]
    fn refuses_keys_held_before_anything_else() {
        let mut observed = good_observation();
        observed.keys_down = vec![WatchedKey::Shift, WatchedKey::Trigger];
        // Even with a broken target, the key check wins (it is first).
        observed.window_exists = false;
        let refusal = verify_before_injection(&token(), &observed).unwrap_err();
        assert_eq!(refusal.reason_code(), "keys_held");
        assert_eq!(refusal.as_refusal(), crate::state::Refusal::KeysHeld);
        assert_eq!(refusal.detail(), "physical keys still down: shift,trigger");
    }

    #[test]
    fn either_windows_modifier_refuses_the_injection_precheck() {
        for key in [WatchedKey::LeftWindows, WatchedKey::RightWindows] {
            let mut observed = good_observation();
            observed.keys_down = vec![key];
            assert_eq!(
                verify_before_injection(&token(), &observed),
                Err(PreInjectionRefusal::KeysHeld(vec![key]))
            );
        }
    }

    #[test]
    fn refuses_target_lost_for_dead_window_or_process() {
        let mut observed = good_observation();
        observed.window_exists = false;
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "target_lost"
        );
        let mut observed = good_observation();
        observed.process_alive = false;
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "target_lost"
        );
        // pid reuse: same pid, new creation time.
        let mut observed = good_observation();
        observed.pid_start_time = Some(133_000_000_000_000_001);
        let refusal = verify_before_injection(&token(), &observed).unwrap_err();
        assert_eq!(refusal.reason_code(), "target_lost");
        assert_eq!(refusal.detail(), "process lifetime changed (pid reused)");
        // Lifetime unreadable is also not a licence to edit.
        let mut observed = good_observation();
        observed.pid_start_time = None;
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "target_lost"
        );
    }

    #[test]
    fn refuses_focus_lost_when_another_window_is_foreground() {
        let mut observed = good_observation();
        observed.foreground_hwnd = 0x0000_0000_00AB_CDEF;
        observed.focused_control = None;
        let refusal = verify_before_injection(&token(), &observed).unwrap_err();
        assert_eq!(refusal.reason_code(), "focus_lost");
        assert_eq!(refusal.as_refusal(), crate::state::Refusal::FocusLost);
    }

    #[test]
    fn refuses_target_lost_when_the_hwnd_was_reused_by_another_process() {
        let mut observed = good_observation();
        observed.foreground_pid = 9999;
        observed.focused_control = None;
        let refusal = verify_before_injection(&token(), &observed).unwrap_err();
        assert_eq!(refusal.reason_code(), "target_lost");
        assert_eq!(
            refusal.detail(),
            "foreground window belongs to another process"
        );
    }

    #[test]
    fn refuses_target_mismatch_for_same_process_other_control() {
        // Scenario A8: focus moved to `edit-second` inside the same process.
        let mut observed = good_observation();
        observed.focused_control = Some(ControlSignature::new("Edit", "Edit", "edit-second"));
        let refusal = verify_before_injection(&token(), &observed).unwrap_err();
        assert_eq!(refusal.reason_code(), "target_mismatch");
        assert_eq!(refusal.as_refusal(), crate::state::Refusal::TargetMismatch);
        // An unreadable focused control is not a licence to edit either.
        let mut observed = good_observation();
        observed.focused_control = None;
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "target_mismatch"
        );
    }

    #[test]
    fn refuses_stale_original_for_changed_or_unreadable_text() {
        let mut observed = good_observation();
        observed.live_text = Some("Hello there".to_string());
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "stale_original"
        );
        // Case differs -> stale (case-sensitive comparison, ASCII transform).
        let mut observed = good_observation();
        observed.live_text = Some("hello world".to_string());
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "stale_original"
        );
        let mut observed = good_observation();
        observed.live_text = None;
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "stale_original"
        );
    }

    #[test]
    fn unknown_observation_is_all_negative() {
        let observed = LiveObservation::unknown();
        assert_eq!(
            verify_before_injection(&token(), &observed)
                .unwrap_err()
                .reason_code(),
            "target_lost"
        );
    }

    #[test]
    fn release_wait_arithmetic() {
        let wait = ReleaseWait::new();
        assert_eq!(wait.verdict(&[], 0), KeyWaitVerdict::Released);
        assert_eq!(
            wait.verdict(&[WatchedKey::Shift], 499),
            KeyWaitVerdict::KeepWaiting
        );
        assert_eq!(
            wait.verdict(&[WatchedKey::Shift], 500),
            KeyWaitVerdict::KeysHeld(vec![WatchedKey::Shift])
        );
        assert!(!ReleaseWait::still_waiting(KEYS_RELEASE_WAIT_MS));
        assert!(ReleaseWait::still_waiting(KEYS_RELEASE_WAIT_MS - 1));
        // Released wins even at/after the budget.
        assert_eq!(wait.verdict(&[], 10_000), KeyWaitVerdict::Released);
    }

    #[test]
    fn check_retry_is_bounded_to_three() {
        assert!(retry_allowed(0));
        assert!(retry_allowed(1));
        assert!(retry_allowed(2));
        assert!(retry_allowed(3));
        assert!(!retry_allowed(4));
        assert_eq!(MAX_VERIFY_CHECKS, 4);
    }

    #[test]
    fn token_computes_its_own_fingerprint() {
        let token = token();
        assert_eq!(token.original_sha256, sha256::hex_digest_str("Hello world"));
        assert!(token.fingerprint_consistent());
        assert_eq!(token.utf16_units(), 11);
        assert_eq!(token.selection_range.len_units(), 11);
        assert!(SelectionRange::new(4, 4).is_empty());
    }

    #[test]
    fn token_json_round_trips_every_field() {
        let original = token();
        let value = original.to_json();
        assert_eq!(value.to_string().matches("original_sha256").count(), 1);
        assert_eq!(TargetToken::from_json(&value).unwrap(), original);
        // Every §5 field name is present.
        for field in [
            "pid",
            "pid_start_time",
            "hwnd",
            "element_runtime_id",
            "control_signature",
            "selection_range",
            "original_text",
            "original_sha256",
            "capture_method",
            "focus_epoch",
            "input_epoch",
            "captured_at_ms",
        ] {
            assert!(value.get(field).is_some(), "missing {field}");
        }
        // Strict: an unknown capture method is an error, not a default.
        let mut broken = value.clone();
        if let Json::Object(entries) = &mut broken {
            for (key, item) in entries.iter_mut() {
                if key == "capture_method" {
                    *item = Json::string("telepathy");
                }
            }
        }
        assert!(TargetToken::from_json(&broken).is_err());
    }

    #[test]
    fn token_json_preserves_unsigned_identity_and_epoch_values() {
        let mut original = token();
        original.hwnd = u64::MAX;
        original.pid_start_time = u64::MAX - 1;
        original.focus_epoch = u64::MAX - 2;
        original.input_epoch = u64::MAX - 3;
        original.captured_at_ms = u64::MAX - 4;
        let value = crate::json::parse(&original.to_json().to_string()).unwrap();
        assert_eq!(TargetToken::from_json(&value).unwrap(), original);
    }

    #[test]
    fn capture_methods_round_trip_on_the_wire() {
        assert_eq!(CaptureMethod::Uia.code(), "uia");
        assert_eq!(CaptureMethod::ClipboardCapture.code(), "clipboard_capture");
        for method in [CaptureMethod::Uia, CaptureMethod::ClipboardCapture] {
            assert_eq!(CaptureMethod::parse(method.code()), Some(method));
        }
        assert!(!CaptureMethod::Uia.is_fallback());
        assert!(CaptureMethod::ClipboardCapture.is_fallback());
        // Strict: near-misses are errors, never a defaulted method.
        for word in ["Uia", "clipboard", "", "clipboardCapture"] {
            assert_eq!(CaptureMethod::parse(word), None, "{word}");
        }
    }

    #[test]
    fn a_clipboard_capture_token_survives_json_and_stays_distinguishable() {
        let fallback = TargetToken {
            capture_method: CaptureMethod::ClipboardCapture,
            ..token()
        };
        assert!(fallback.capture_method.is_fallback());
        let value = fallback.to_json();
        assert_eq!(
            value
                .get("capture_method")
                .and_then(|method| method.as_str()),
            Some("clipboard_capture")
        );
        assert_eq!(TargetToken::from_json(&value).unwrap(), fallback);
    }

    #[test]
    fn selection_range_containment() {
        assert!(SelectionRange::new(0, 20).contains(SelectionRange::new(5, 10)));
        assert!(!SelectionRange::new(0, 20).contains(SelectionRange::new(19, 21)));
    }

    #[test]
    fn allows_class_name_drift_within_same_runtime_element() {
        let mut tok = token();
        tok.control_signature = ControlSignature::new("Document", "ProseMirror", "editor");
        let mut observed = good_observation();
        observed.focused_control = Some(ControlSignature::new(
            "Document",
            "ProseMirror ProseMirror-focused",
            "editor",
        ));
        assert_eq!(verify_before_injection(&tok, &observed), Ok(()));
    }

    #[test]
    fn refuses_control_type_or_automation_id_change_even_with_same_runtime_id() {
        let tok = token();
        let mut diff_type = good_observation();
        diff_type.focused_control = Some(ControlSignature::new("Text", "Edit", "edit-main"));
        assert_eq!(
            verify_before_injection(&tok, &diff_type),
            Err(PreInjectionRefusal::TargetMismatch)
        );

        let mut diff_auto = good_observation();
        diff_auto.focused_control = Some(ControlSignature::new("Edit", "Edit", "edit-other"));
        assert_eq!(
            verify_before_injection(&tok, &diff_auto),
            Err(PreInjectionRefusal::TargetMismatch)
        );
    }

    #[test]
    fn refuses_empty_or_different_runtime_id_even_with_identical_signature() {
        let mut empty_tok = token();
        empty_tok.element_runtime_id.clear();
        let mut empty_obs = good_observation();
        empty_obs.element_runtime_id = Some(Vec::new());
        assert_eq!(
            verify_before_injection(&empty_tok, &empty_obs),
            Err(PreInjectionRefusal::TargetMismatch)
        );

        let mut diff_obs = good_observation();
        diff_obs.element_runtime_id = Some(vec![99, 1]);
        assert_eq!(
            verify_before_injection(&token(), &diff_obs),
            Err(PreInjectionRefusal::TargetMismatch)
        );
    }
}
