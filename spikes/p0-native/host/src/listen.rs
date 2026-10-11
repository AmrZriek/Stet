//! Hotkey-listening probe entry (`listen`, owner cases B1–B8).
//!
//! The listener registers the existing [`crate::hotkey`] pump (F9 /
//! Shift+F9 / F10 with the documented fallback), the [`crate::focus`]
//! poller, and one [`crate::sidecar`] client. No fake target is involved:
//! the target is whatever is foreground when the key arrives.
//!
//! Per activation, in order: pump activation → foreground snapshot →
//! sidecar `capture` → [`crate::token::TargetToken`] →
//! [`crate::token::verify_before_injection`] →
//! snapshot & publish through [`crate::clip::PasteSession`] →
//! [`crate::clip::PasteSession::mark_injected`] →
//! [`crate::inject::live_send_paste_chord`] (Ctrl+V) →
//! bounded clipboard receipt/quiet wait + guarded restore →
//! UIA read-back verification →
//! evidence under `evidence/p2-<utc-stamp>-listen/act-<n>/`.
//!
//! Roles: F9 runs the full transaction; Shift+F9 repeats only when a fresh
//! capture equals the saved original of the last verified job, else
//! `refused(stale_original)`; F10 cancels the active transaction and never
//! injects after `attempted`. An activation arriving while a transaction is
//! active is `Busy`: reported, never a second capture or injection.
//!
//! The transaction core lives in [`run_foreground_transaction`] so the A1
//! scenario arm and `listen` share one implementation; the pure policy
//! (role→expectation, label formatting, directory naming, busy mapping) is
//! unit-tested without a desktop.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
};

use crate::hotkey::{Activation, Admission, BindingRole, TransactionControl};
use crate::report::{Summary, Verdict, append_line, event_line, write_summary};
use crate::sidecar::{CaptureReply, SidecarClient, SidecarConfig, SidecarError};
use crate::state::{CaptureOutcome, Refusal, Resolution};
use crate::token::{CaptureMethod, LiveObservation, TargetToken, WatchedKey};

/// What the listener stops for: activation count, wall-clock budget, or
/// operator cancellation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListenLimits {
    pub max_activations: Option<u64>,
    pub seconds: Option<u64>,
}

impl ListenLimits {
    pub fn unbounded() -> ListenLimits {
        ListenLimits {
            max_activations: None,
            seconds: None,
        }
    }
}

/// Snapshot of the foreground target at activation time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForegroundTarget {
    pub hwnd: u64,
    pub pid: u32,
    /// `GetProcessTimes` creation time in 100 ns FILETIME ticks; 0 when
    /// unreadable (the §5 check then refuses as `target_lost`, never guesses).
    pub pid_start_time: u64,
    pub pid_start_readable: bool,
    pub window_exists: bool,
}

/// Pure: role → documented expectation word for `summary.json`.
pub fn expectation_for_role(role: BindingRole, has_verified_original: bool) -> &'static str {
    match role {
        BindingRole::Capture => "verified-or-documented-refusal",
        BindingRole::Repeat if has_verified_original => "verified-or-refused(stale_original)",
        BindingRole::Repeat => "refused(stale_original)",
        BindingRole::Cancel => "cancelled-before-inject",
    }
}

/// Pure: one owner-readable line per activation.
pub fn activation_label(act: u64, binding: &str, observed: &str, verdict: Verdict) -> String {
    format!("act-{act} {binding} {observed} verdict={}", verdict.code())
}

/// The listener's owner-facing and evidence-summary verdict.
///
/// A real session has no single scenario expectation, so the outcome class *is*
/// the result: `verified` passes; refusal, cancellation and uncertainty are
/// unverified. The scenario runner's strict expected/observed comparison does
/// not apply to the listener's role-level expectation.
pub fn live_verdict(observed: &str) -> Verdict {
    if observed == "verified" {
        return Verdict::Pass;
    }
    if ["refused(", "cancelled(", "uncertain(", "busy"]
        .iter()
        .any(|prefix| observed.starts_with(prefix))
    {
        return Verdict::Unverified;
    }
    Verdict::Fail
}

/// Pure: the per-activation evidence directory `p2-<stamp>-listen/act-<n>`.
/// One listen session shares one stamp; each key press gets its own leaf so
/// no activation can overwrite another's artifacts.
pub fn activation_dir(root: &Path, stamp_secs: u64, act: u64) -> PathBuf {
    crate::report::evidence_dir(root, "listen", stamp_secs).join(format!("act-{act}"))
}

/// Live foreground snapshot. `None` only when there is no foreground
/// window at all.
pub fn snapshot_foreground() -> Option<ForegroundTarget> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let window_exists = IsWindow(Some(hwnd)).as_bool();
        let (start, readable) = process_start_time(pid);
        Some(ForegroundTarget {
            hwnd: hwnd.0 as usize as u64,
            pid,
            pid_start_time: start,
            pid_start_readable: readable,
            window_exists,
        })
    }
}

/// Creation time of `pid` via `GetProcessTimes`, in 100 ns FILETIME ticks.
/// Returns `(0, false)` when unreadable: the §5 check then refuses as
/// `target_lost` rather than guessing. Shared with the A1 scenario arm so
/// both use one implementation.
pub fn process_start_time(pid: u32) -> (u64, bool) {
    unsafe {
        let handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => handle,
            Err(_) => return (0, false),
        };
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return (0, false);
        }
        let ticks = ((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64;
        (ticks, true)
    }
}

/// Wait for physical trigger/Shift/Ctrl/Alt release (§5: ≤500 ms poll of
/// `GetAsyncKeyState`, else `refused(keys_held)`). Returns the keys still
/// down after the wait.
pub fn wait_for_release(trigger_vk: u32) -> Vec<WatchedKey> {
    let deadline =
        std::time::Instant::now() + Duration::from_millis(crate::token::KEYS_RELEASE_WAIT_MS);
    loop {
        let down = pressed_watched_keys(trigger_vk);
        if down.is_empty() {
            return down;
        }
        if std::time::Instant::now() >= deadline {
            return down;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn pressed_watched_keys(trigger_vk: u32) -> Vec<WatchedKey> {
    unsafe {
        let down = |vk: i32| GetAsyncKeyState(vk) < 0;
        let mut keys = Vec::new();
        if down(trigger_vk as i32) {
            keys.push(WatchedKey::Trigger);
        }
        if down(0x10) {
            keys.push(WatchedKey::Shift);
        }
        if down(0x11) {
            keys.push(WatchedKey::Control);
        }
        if down(0x12) {
            keys.push(WatchedKey::Alt);
        }
        keys
    }
}

/// Restore the captured focus once (§5: one `SetForegroundWindow`, no
/// `AttachThreadInput` default). Returns whether the captured window is
/// foreground afterwards.
pub fn restore_focus_once(hwnd_raw: u64) -> bool {
    unsafe {
        let hwnd = HWND(hwnd_raw as usize as *mut core::ffi::c_void);
        let _ = SetForegroundWindow(hwnd);
        std::thread::sleep(Duration::from_millis(50));
        let current = GetForegroundWindow();
        !current.is_invalid() && current.0 as usize as u64 == hwnd_raw
    }
}

/// The shared capture → verify → inject → verify transaction. `hwnd`/`pid`
/// identify the live target (foreground window for `listen`, fake-target
/// window for A1); `focus_epoch`/`input_epoch` are the current counters.
/// What one foreground transaction produced: the owner-visible verdict plus the
/// §10 evidence rows it generated. Both callers persist the rows, so a hotkey
/// activation and a scenario arm leave the same record — a verdict without its
/// evidence would be an unprovable claim.
pub struct TransactionOutcome {
    pub verdict: String,
    pub rows: Vec<(&'static str, crate::json::Json)>,
    pub verified_original: Option<String>,
}

impl TransactionOutcome {
    fn refused(reason: &str, rows: Vec<(&'static str, crate::json::Json)>) -> TransactionOutcome {
        TransactionOutcome {
            verdict: format!("refused({reason})"),
            rows,
            verified_original: None,
        }
    }

    fn failed(detail: String, rows: Vec<(&'static str, crate::json::Json)>) -> TransactionOutcome {
        TransactionOutcome {
            verdict: format!("failed(internal): {detail}"),
            rows,
            verified_original: None,
        }
    }

    /// Append this outcome's rows to an evidence directory.
    pub fn persist(&self, dir: &Path) {
        for (file, row) in &self.rows {
            let _ = append_line(dir, file, row);
        }
    }
}

fn cancelled(rows: Vec<(&'static str, crate::json::Json)>) -> TransactionOutcome {
    TransactionOutcome {
        verdict: "cancelled(before-inject)".to_string(),
        rows,
        verified_original: None,
    }
}

fn push_event(rows: &mut Vec<(&'static str, crate::json::Json)>, stage: &str, detail: String) {
    let ts = crate::clip::now_ms();
    rows.push((
        "events.jsonl",
        crate::report::event_line(ts, stage, &detail, 0, ""),
    ));
}

fn push_clipboard(
    rows: &mut Vec<(&'static str, crate::json::Json)>,
    phase: &str,
    seq: u32,
    formats: &[(String, u32, usize, String, String)],
    outcome: &str,
) {
    rows.push((
        "clipboard.jsonl",
        crate::report::clipboard_line(crate::clip::now_ms(), phase, seq, formats, outcome),
    ));
}

/// One `document.jsonl` row. `matched` is the caller's own comparison, so a
/// row never claims a match the probe did not verify.
fn push_document(
    rows: &mut Vec<(&'static str, crate::json::Json)>,
    phase: &str,
    source: &str,
    text: &str,
    expected_sha256: &str,
    matched: bool,
) {
    let ts = crate::clip::now_ms();
    let sha = crate::sha256::hex_digest_str(text);
    rows.push((
        "document.jsonl",
        crate::report::document_line(
            ts,
            phase,
            source,
            text.len(),
            &sha,
            expected_sha256,
            matched,
        ),
    ));
}

/// A short, quoted, printable form of a text for an evidence line.
///
/// The head is what turns a mismatch into a diagnosable fact: a digest says two
/// texts differ, the head says what actually landed. Line breaks are marked so
/// one row stays one row.
fn text_head(text: &str) -> String {
    let mut chars = text.chars();
    let mut head = String::new();
    for ch in chars.by_ref().take(96) {
        match ch {
            '\n' => head.push_str("↵\\n"),
            '\r' => {}
            '\t' => head.push_str("\\t"),
            other => head.push(other),
        }
    }
    if chars.next().is_some() {
        head.push('…');
    }
    head
}

/// Transient reads may precede paste consumption. Only a complete matching
/// document can verify; matching replacement bytes cannot hide context edits.
#[derive(Debug, PartialEq, Eq)]
enum ReadbackStep {
    Pending,
    Done(Resolution),
}

fn readback_step(
    expected: &crate::verify::DocumentExpectation<'_>,
    observed: Option<&str>,
    saw_partial: &mut bool,
) -> ReadbackStep {
    let Some(observed) = observed else {
        return ReadbackStep::Pending;
    };
    if expected.matches(observed) {
        if observed == expected.original && !*saw_partial {
            return ReadbackStep::Pending;
        }
        return ReadbackStep::Done(Resolution::Verified);
    }
    if observed == expected.original || observed.encode_utf16().count() < expected.original_units {
        *saw_partial |= observed != expected.original;
        return ReadbackStep::Pending;
    }
    ReadbackStep::Done(Resolution::Uncertain(
        crate::state::UncertainReason::ReadbackMismatch,
    ))
}

fn refresh_native_observation(
    token: &TargetToken,
    observation: &mut LiveObservation,
    forced_keys: &[WatchedKey],
    trigger_vk: u32,
) {
    observation.keys_down = crate::hotkey::snapshot_keys(trigger_vk);
    for key in forced_keys {
        if !observation.keys_down.contains(key) {
            observation.keys_down.push(*key);
        }
    }
    let foreground = unsafe { GetForegroundWindow() };
    let mut foreground_pid = 0;
    if !foreground.is_invalid() {
        unsafe { GetWindowThreadProcessId(foreground, Some(&mut foreground_pid)) };
    }
    let (start, readable) = process_start_time(token.pid);
    observation.window_exists =
        unsafe { IsWindow(Some(HWND(token.hwnd as usize as *mut core::ffi::c_void))) }.as_bool();
    observation.process_alive = readable;
    observation.pid_start_time = readable.then_some(start);
    observation.foreground_hwnd = foreground.0 as usize as u64;
    observation.foreground_pid = foreground_pid;
}

fn observe_current_selection(
    sidecar: &mut SidecarClient,
    token: &TargetToken,
    timeout_ms: u64,
    forced_keys: &[WatchedKey],
    trigger_vk: u32,
) -> Result<LiveObservation, SidecarError> {
    let reply = sidecar.capture(token.hwnd, token.pid, timeout_ms)?;
    let mut observed = LiveObservation::unknown();
    if let Some(data) = reply
        .data
        .filter(|data| reply.outcome == CaptureOutcome::Selected && !data.is_password)
    {
        observed.selection_range = data.single_range();
        observed.live_document_sha256 = data
            .document_text
            .as_deref()
            .filter(|_| data.document_complete)
            .map(crate::sha256::hex_digest_str);
        observed.focused_control = Some(crate::token::ControlSignature::new(
            data.control_type,
            data.class_name,
            data.automation_id,
        ));
        observed.element_runtime_id = Some(data.element_runtime_id);
        observed.live_text = data.text;
    }
    refresh_native_observation(token, &mut observed, forced_keys, trigger_vk);
    Ok(observed)
}

fn capture_transport_failure(
    error: SidecarError,
    mut rows: Vec<(&'static str, crate::json::Json)>,
    phase: &str,
) -> TransactionOutcome {
    push_event(
        &mut rows,
        phase,
        format!("transport failure: {}", error.describe()),
    );
    match error.code() {
        "timeout" => TransactionOutcome::refused(Refusal::Timeout.code(), rows),
        "hung_broker" => TransactionOutcome::refused(Refusal::HungBroker.code(), rows),
        _ => TransactionOutcome::failed(error.describe(), rows),
    }
}

/// Finish once and record the same restore evidence on every injection path.
fn finish_paste(
    session: &mut crate::clip::PasteSession,
    rows: &mut Vec<(&'static str, crate::json::Json)>,
) -> Result<crate::clip::PasteResult, crate::clip::ClipError> {
    let published_seq = session.published_sequence();
    match session.finish() {
        Ok(result) => {
            let restore_desc = match result.restore {
                crate::clip::RestoreDecision::Restore => "restored",
                crate::clip::RestoreDecision::SkipNewerCopy => "restore_skipped(newer_copy)",
                crate::clip::RestoreDecision::DeferUnobserved => "restore_deferred(unobserved)",
            };
            push_event(
                rows,
                "restore",
                format!("receipt={} restore={restore_desc}", result.receipt),
            );
            push_clipboard(
                rows,
                "restore",
                published_seq,
                &[],
                &format!("{restore_desc}; receipt={}", result.receipt),
            );
            Ok(result)
        }
        Err(err) => {
            push_event(rows, "restore", format!("error={}", err.describe()));
            push_clipboard(
                rows,
                "restore",
                published_seq,
                &[],
                &format!("error: {}", err.describe()),
            );
            Err(err)
        }
    }
}

fn settled_outcome(
    session: &mut crate::clip::PasteSession,
    mut outcome: TransactionOutcome,
) -> TransactionOutcome {
    match finish_paste(session, &mut outcome.rows) {
        Ok(_) => outcome,
        Err(error) => TransactionOutcome::failed(
            format!("clipboard settlement failed: {}", error.describe()),
            outcome.rows,
        ),
    }
}

/// One foreground capture → check → inject → verify cycle.
///
/// Every outcome word is real: capture refusals, pre-injection refusals,
/// injection accounting, and read-back verification. Exactly one commit
/// attempt; never a replay, never a paste fallback.
#[allow(clippy::too_many_arguments)]
pub fn run_foreground_transaction(
    sidecar: &mut SidecarClient,
    hwnd: u64,
    pid: u32,
    pid_start_time: u64,
    pid_start_readable: bool,
    window_exists: bool,
    focus_epoch: u64,
    input_epoch: u64,
    timeout_ms: u64,
    keys_down: Vec<WatchedKey>,
    trigger_vk: u32,
    repeat_original: Option<&str>,
    control: Option<&TransactionControl>,
) -> TransactionOutcome {
    let mut rows: Vec<(&'static str, crate::json::Json)> = Vec::new();
    if control.is_some_and(TransactionControl::is_cancelled) {
        return cancelled(rows);
    }
    if !window_exists || !pid_start_readable {
        return TransactionOutcome::refused(Refusal::TargetLost.code(), rows);
    }
    // 1. Capture through the sidecar.
    let reply: CaptureReply = match sidecar.capture(hwnd, pid, timeout_ms) {
        Ok(reply) => reply,
        Err(error) => return capture_transport_failure(error, rows, "capture"),
    };
    if let Some(diagnostic) = &reply.diagnostic {
        push_event(&mut rows, "capture_diagnostic", diagnostic.to_string());
    }
    if control.is_some_and(TransactionControl::is_cancelled) {
        return cancelled(rows);
    }
    if let Some(refusal) = Refusal::from_capture_outcome(reply.outcome) {
        push_event(
            &mut rows,
            "capture",
            format!("refused({}) from the child's outcome", refusal.code()),
        );
        return TransactionOutcome::refused(refusal.code(), rows);
    }
    if reply.outcome == CaptureOutcome::Unsupported {
        // The single clipboard fallback lives outside this function (needs
        // the clipboard engine); without it the refusal is honest.
        push_event(
            &mut rows,
            "capture",
            "refused(unsupported): the clipboard fallback is not wired in this path".to_string(),
        );
        return TransactionOutcome::refused(Refusal::Unsupported.code(), rows);
    }
    let data = match reply.data {
        Some(data) => data,
        None => {
            return TransactionOutcome::failed("selected capture without data".to_string(), rows);
        }
    };
    if data.is_password {
        return TransactionOutcome::refused(Refusal::Protected.code(), rows);
    }
    // Resolve the selected range before borrowing the captured text.
    let range = match data.single_range() {
        Some(range) => range,
        None => {
            push_event(
                &mut rows,
                "capture",
                "the capture reported more than one range".to_string(),
            );
            return TransactionOutcome::refused(Refusal::Ambiguous.code(), rows);
        }
    };
    let original = match data.text.as_deref() {
        Some(text) => text,
        None => {
            return TransactionOutcome::failed("selected capture without text".to_string(), rows);
        }
    };
    if repeat_original.is_some_and(|saved| saved != original) {
        return TransactionOutcome::refused(Refusal::StaleOriginal.code(), rows);
    }
    let Some(original_document) = data
        .document_text
        .as_deref()
        .filter(|_| data.document_complete)
    else {
        push_event(
            &mut rows,
            "capture",
            "complete document unavailable".to_string(),
        );
        return TransactionOutcome::refused(Refusal::Unsupported.code(), rows);
    };
    let transformed = crate::inject::probe_transform(original);
    let Some(document_expectation) =
        crate::verify::DocumentExpectation::new(original_document, range, original, &transformed)
    else {
        return TransactionOutcome::refused(Refusal::Ambiguous.code(), rows);
    };
    if document_expectation.original_units > crate::sidecar::MAX_DOCUMENT_UNITS
        || document_expectation.expected_units > crate::sidecar::MAX_DOCUMENT_UNITS
    {
        push_event(
            &mut rows,
            "capture",
            "document exceeds complete evidence limit".to_string(),
        );
        return TransactionOutcome::refused(Refusal::Truncated.code(), rows);
    }
    let original_sha256 = crate::sha256::hex_digest_str(original);
    push_event(
        &mut rows,
        "capture",
        format!(
            "selected range={}..{} bytes={} sha256={} control={}/{}",
            range.start,
            range.end,
            original.len(),
            original_sha256,
            data.class_name,
            data.automation_id
        ),
    );
    push_document(&mut rows, "before", "uia", original, &original_sha256, true);
    let token = TargetToken::new(
        pid,
        pid_start_time,
        hwnd,
        data.element_runtime_id.clone(),
        data.control_signature(),
        range,
        original.to_string(),
        original_document,
        CaptureMethod::Uia,
        focus_epoch,
        input_epoch,
        crate::clip::now_ms(),
    );
    // 2. Pre-injection verification: the check may be retried once
    // (`retry_allowed`), the second refusal stands. The live range is
    // re-read on each attempt, so an edit made between attempts is seen.
    let mut checks = 0u32;
    loop {
        if control.is_some_and(TransactionControl::is_cancelled) {
            return cancelled(rows);
        }
        checks += 1;
        let observation =
            match observe_current_selection(sidecar, &token, timeout_ms, &keys_down, trigger_vk) {
                Ok(observation) => observation,
                Err(error) => return capture_transport_failure(error, rows, "check"),
            };
        match crate::token::verify_before_injection(&token, &observation) {
            Ok(()) => {
                push_event(
                    &mut rows,
                    "check",
                    format!(
                        "attempts={checks} passed focus_epoch={focus_epoch} input_epoch={input_epoch}"
                    ),
                );
                break;
            }
            Err(refusal) => {
                push_event(
                    &mut rows,
                    "check",
                    format!("attempts={checks} refused={}", refusal.reason_code(),),
                );
                if !crate::token::retry_allowed(checks) {
                    return TransactionOutcome::refused(refusal.reason_code(), rows);
                }
            }
        }
    }
    if control.is_some_and(TransactionControl::is_cancelled) {
        return cancelled(rows);
    }
    // 3. Exactly one commit attempt via safe clipboard paste (§6a).
    let intended_sha256 = crate::sha256::hex_digest_str(&transformed);
    push_document(
        &mut rows,
        "intended",
        "probe_transform",
        &transformed,
        &intended_sha256,
        true,
    );

    // Strictly snapshot prior clipboard and publish transformed text before chord.
    // If strict snapshot refuses, no clipboard mutation occurs.
    let mut session = match crate::clip::PasteSession::begin(&transformed) {
        Ok(session) => {
            push_event(
                &mut rows,
                "publish",
                format!(
                    "published bytes={} sha256={intended_sha256}",
                    transformed.len()
                ),
            );
            session
        }
        Err(err) => {
            push_event(
                &mut rows,
                "publish",
                format!("refused({}): {}", err.code(), err.describe()),
            );
            let refusal_code = match err.code() {
                "unsupported_clipboard_format" => {
                    crate::state::Refusal::UnsupportedClipboardFormat.code()
                }
                "snapshot_too_large" => crate::state::Refusal::SnapshotTooLarge.code(),
                "clipboard_changed" => crate::state::Refusal::ClipboardChanged.code(),
                "materialization_timeout" => crate::state::Refusal::MaterializationTimeout.code(),
                _ => {
                    return TransactionOutcome::failed(
                        format!("clipboard session failed: {}", err.describe()),
                        rows,
                    );
                }
            };
            return TransactionOutcome::refused(refusal_code, rows);
        }
    };
    if let Some(row) = session.snapshot_evidence() {
        rows.push(("clipboard.jsonl", row));
    }
    let published_seq = session.published_sequence();
    push_clipboard(&mut rows, "publish", published_seq, &[], "published");

    // Long clipboard preparation is behind us. Re-prove every captured field.
    if control.is_some_and(TransactionControl::is_cancelled) {
        return settled_outcome(&mut session, cancelled(rows));
    }
    let mut final_observation =
        match observe_current_selection(sidecar, &token, timeout_ms, &keys_down, trigger_vk) {
            Ok(observation) => observation,
            Err(error) => {
                return settled_outcome(
                    &mut session,
                    capture_transport_failure(error, rows, "final_check"),
                );
            }
        };
    // Provider proof is complete; native observations are refreshed again
    // inside the admission closure, after the clipboard ownership proof.
    if let Err(refusal) = crate::token::verify_before_injection(&token, &final_observation) {
        push_event(
            &mut rows,
            "final_check",
            format!("refused({}): {}", refusal.reason_code(), refusal.detail(),),
        );
        return settled_outcome(
            &mut session,
            TransactionOutcome::refused(refusal.reason_code(), rows),
        );
    }
    let expected_count = crate::inject::expected_paste_event_count();
    let mut commit_refusal = None;
    let inserted = match session.commit_injection(
        || {
            refresh_native_observation(&token, &mut final_observation, &keys_down, trigger_vk);
            if let Err(refusal) = crate::token::verify_before_injection(&token, &final_observation)
            {
                commit_refusal = Some(refusal);
                return false;
            }
            control.is_none_or(TransactionControl::claim_injection)
        },
        crate::inject::live_send_paste_chord,
    ) {
        Ok(Some(inserted)) => inserted,
        Ok(None) => {
            if let Some(refusal) = commit_refusal {
                push_event(
                    &mut rows,
                    "final_check",
                    format!("refused({}): {}", refusal.reason_code(), refusal.detail(),),
                );
                return settled_outcome(
                    &mut session,
                    TransactionOutcome::refused(refusal.reason_code(), rows),
                );
            }
            return settled_outcome(&mut session, cancelled(rows));
        }
        Err(error) => {
            push_event(
                &mut rows,
                "final_check",
                format!("publication unavailable at commit: {}", error.describe(),),
            );
            return settled_outcome(
                &mut session,
                TransactionOutcome::refused(Refusal::ClipboardChanged.code(), rows),
            );
        }
    };
    if let Some(resolution) = crate::inject::resolution_for_insertion(expected_count, inserted) {
        session.mark_chord_failed();
        push_event(
            &mut rows,
            "inject",
            format!(
                "expected_events={expected_count} inserted={inserted} {}",
                resolution.code()
            ),
        );
        return settled_outcome(
            &mut session,
            TransactionOutcome {
                verdict: resolution.code(),
                rows,
                verified_original: None,
            },
        );
    }
    push_event(
        &mut rows,
        "inject",
        format!("expected_events={expected_count} inserted={inserted} attempted"),
    );

    // 4. Wait for the clipboard read and quiet period before UIA read-back:
    // Edge can still expose the original selection immediately after SendInput.
    // Restore remains guarded so a newer user copy wins.
    let paste_result = match finish_paste(&mut session, &mut rows) {
        Ok(result) => result,
        Err(error) => {
            return TransactionOutcome::failed(
                format!("clipboard settlement failed: {}", error.describe()),
                rows,
            );
        }
    };
    // Read the complete document, not the old selected span. Unicode expansion
    // and target line endings can change replacement length without changing
    // the immutable surrounding text.
    let expected_document = document_expectation.expected_document();
    let expected_document_sha256 = crate::sha256::hex_digest_str(&expected_document);
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    let mut read: Option<crate::sidecar::ReadRangeReply> = None;
    let mut saw_partial = false;
    let mut reads = 0u32;
    let verified_document = |reply: &crate::sidecar::ReadRangeReply| {
        reply.document_complete
            && reply.element_runtime_id == token.element_runtime_id
            && reply.control_signature.as_ref() == Some(&token.control_signature)
    };
    let resolution = loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break if read
                .as_ref()
                .filter(|reply| verified_document(reply))
                .and_then(|reply| reply.document_text.as_deref())
                .is_some()
            {
                Resolution::Uncertain(crate::state::UncertainReason::ReadbackMismatch)
            } else {
                Resolution::Uncertain(crate::state::UncertainReason::VerifyUnavailable)
            };
        }
        let next = match sidecar.read_range(
            hwnd,
            pid,
            crate::token::SelectionRange::new(0, 0),
            remaining.as_millis().max(1) as u64,
            None,
        ) {
            Ok(next) => Some(next),
            Err(error) => {
                push_event(&mut rows, "verify_read", error.describe());
                None
            }
        };
        reads += 1;
        let observed = next
            .as_ref()
            .filter(|reply| verified_document(reply))
            .and_then(|reply| reply.document_text.as_deref());
        let step = readback_step(&document_expectation, observed, &mut saw_partial);
        read = next;
        if let ReadbackStep::Done(outcome) = step {
            break outcome;
        }
        std::thread::sleep(
            deadline
                .saturating_duration_since(std::time::Instant::now())
                .min(Duration::from_millis(50)),
        );
    };

    let observed = read
        .as_ref()
        .filter(|reply| verified_document(reply))
        .and_then(|reply| reply.document_text.as_deref());
    if let Some(read) = read.as_ref()
        && resolution != Resolution::Verified
    {
        push_event(
            &mut rows,
            "verify_read",
            format!(
                "read_source={} observed_document_bytes={} complete={} document_units={} \
                 reads={} before_document_units={}",
                read.read_source.as_deref().unwrap_or("unreported"),
                read.document_text.as_deref().map_or(0, str::len),
                read.document_complete,
                read.document_units_total.map_or(-1, |units| units as i64),
                reads,
                document_expectation.original_units,
            ),
        );
    }
    match observed {
        Some(text) => push_document(
            &mut rows,
            "after",
            "uia",
            text,
            &expected_document_sha256,
            resolution == Resolution::Verified,
        ),
        None => push_event(
            &mut rows,
            "document",
            "read-back unavailable: no observed text to record".to_string(),
        ),
    }
    if let Some(text) = observed
        && !document_expectation.matches(text)
    {
        push_event(
            &mut rows,
            "verify_text",
            format!(
                "intended={:?} observed={:?}",
                text_head(&expected_document),
                text_head(text)
            ),
        );
    }

    let expected_document_len = expected_document.len();

    // Exact UIA readback is necessary for verified, but clipboard read receipt
    // never by itself qualifies Verified. If no receipt, do not claim Verified
    // even if transient UIA text matches: report uncertain.
    let has_receipt = paste_result.receipt;
    let final_verdict = if resolution == Resolution::Verified {
        if has_receipt {
            "verified".to_string()
        } else {
            push_event(
                &mut rows,
                "verify",
                "missing read receipt: verified downgraded to uncertain".to_string(),
            );
            "uncertain(no_receipt)".to_string()
        }
    } else {
        resolution.code()
    };

    push_event(
        &mut rows,
        "verify",
        format!(
            "{final_verdict} expected_bytes={} observed_bytes={} reads={reads} receipt={has_receipt}",
            expected_document_len,
            observed.map_or(0, str::len)
        ),
    );
    TransactionOutcome {
        verified_original: if final_verdict == "verified" {
            data.text
        } else {
            None
        },
        verdict: final_verdict,
        rows,
    }
}

/// Listener state across activations: the verified repeat original and evidence.
pub struct Listener {
    pub last_verified_original: Option<String>,
    pub activations: u64,
    pub evidence_root: PathBuf,
    pub stamp_secs: u64,
    pub timeout_ms: u64,
}

impl Listener {
    pub fn new(evidence_root: PathBuf, stamp_secs: u64, timeout_ms: u64) -> Listener {
        Listener {
            last_verified_original: None,
            activations: 0,
            evidence_root,
            stamp_secs,
            timeout_ms,
        }
    }

    /// Handle one pump activation. Returns the owner-readable line. Live
    /// desktop/sidecar work happens here; admission was already fixed by the
    /// pump, so queued Busy/cancel reports never become another transaction.
    pub fn handle_activation(
        &mut self,
        activation: &Activation,
        epochs: &crate::focus::Epochs,
        sidecar: &mut SidecarClient,
        control: &TransactionControl,
    ) -> String {
        self.activations += 1;
        let act = self.activations;
        let dir = activation_dir(&self.evidence_root, self.stamp_secs, act);
        let ts = crate::clip::now_ms();
        let _ = append_line(
            &dir,
            "events.jsonl",
            &event_line(
                ts,
                "hotkey",
                &format!(
                    "{} {} tick={} keys={:?}",
                    activation.role.code(),
                    activation.binding,
                    activation.tick_ms,
                    activation
                        .keys_down
                        .iter()
                        .map(|key| key.code())
                        .collect::<Vec<_>>(),
                ),
                0,
                "",
            ),
        );
        if activation.admission == Admission::Busy {
            let observed = "busy".to_string();
            finish_activation(
                &dir,
                "busy-while-active",
                expectation_for_role(activation.role, self.last_verified_original.is_some()),
                &observed,
                self.timeout_ms,
            );
            return format!(
                "{} evidence={}",
                activation_label(act, activation.binding, &observed, live_verdict(&observed)),
                dir.display()
            );
        }
        if activation.role == BindingRole::Cancel {
            let observed = match activation.admission {
                Admission::Cancelled => "cancelled(before-inject)",
                Admission::CancelTooLate => "cancelled(too-late)",
                _ => "cancelled(no-active-transaction)",
            }
            .to_string();
            finish_activation(
                &dir,
                "cancel",
                expectation_for_role(activation.role, self.last_verified_original.is_some()),
                &observed,
                self.timeout_ms,
            );
            return format!(
                "{} evidence={}",
                activation_label(act, activation.binding, &observed, live_verdict(&observed)),
                dir.display()
            );
        }
        let input_epoch = epochs.activation();
        let observed =
            self.run_transaction(activation, epochs, input_epoch, sidecar, &dir, control);
        control.finish();
        finish_activation(
            &dir,
            match activation.role {
                BindingRole::Capture => "capture",
                BindingRole::Repeat => "repeat",
                BindingRole::Cancel => "cancel",
            },
            expectation_for_role(activation.role, self.last_verified_original.is_some()),
            &observed,
            self.timeout_ms,
        );
        format!(
            "{} evidence={}",
            activation_label(act, activation.binding, &observed, live_verdict(&observed)),
            dir.display()
        )
    }

    fn run_transaction(
        &mut self,
        activation: &Activation,
        epochs: &crate::focus::Epochs,
        input_epoch: u64,
        sidecar: &mut SidecarClient,
        dir: &Path,
        control: &TransactionControl,
    ) -> String {
        if control.is_cancelled() {
            return "cancelled(before-inject)".to_string();
        }
        let ts = crate::clip::now_ms();
        // Foreground snapshot.
        let target = match snapshot_foreground() {
            Some(target) => target,
            None => return "refused(target_lost)".to_string(),
        };
        let _ = append_line(
            dir,
            "events.jsonl",
            &event_line(
                ts,
                "snapshot",
                &format!("foreground hwnd={} pid={}", target.hwnd, target.pid),
                0,
                "",
            ),
        );
        // Physical release wait (§5).
        let trigger_vk = activation.trigger_vk;
        let keys_down = wait_for_release(trigger_vk);
        // Restore captured focus once when it drifted.
        let current = snapshot_foreground()
            .map(|snapshot| snapshot.hwnd)
            .unwrap_or(0);
        if current != target.hwnd {
            restore_focus_once(target.hwnd);
        }
        // Judge repeat against the same capture that will be used to inject.
        if activation.role == BindingRole::Repeat && self.last_verified_original.is_none() {
            return format!("refused({})", Refusal::StaleOriginal.code());
        }
        let focus_epoch = epochs.focus();
        let outcome = run_foreground_transaction(
            sidecar,
            target.hwnd,
            target.pid,
            target.pid_start_time,
            target.pid_start_readable,
            target.window_exists,
            // The focused-control identity is re-read live inside the
            // transaction, from the sidecar itself; the poll snapshot stays
            // evidence only.
            focus_epoch,
            input_epoch,
            self.timeout_ms,
            keys_down,
            trigger_vk,
            if activation.role == BindingRole::Repeat {
                self.last_verified_original.as_deref()
            } else {
                None
            },
            Some(control),
        );
        outcome.persist(dir);
        let _ = append_line(
            dir,
            "events.jsonl",
            &event_line(ts, "outcome", &outcome.verdict, self.timeout_ms, ""),
        );
        if let Some(original) = outcome.verified_original {
            self.last_verified_original = Some(original);
        }
        outcome.verdict
    }
}

fn finish_activation(
    dir: &Path,
    scenario: &str,
    expected: &str,
    observed: &str,
    timeout_ms: u64,
) -> Summary {
    // The role-level expectation is a set of acceptable outcomes, not a
    // literal outcome word. Keep the persisted verdict equal to the console.
    let verdict = live_verdict(observed);
    let summary = Summary {
        scenario: format!("listen-{scenario}"),
        expected: expected.to_string(),
        observed: observed.to_string(),
        verdict,
        budgets_ms: vec![("timeout_ms".to_string(), timeout_ms)],
        artifacts: crate::report::artifacts_present(dir),
    };
    let _ = write_summary(dir, &summary);
    summary
}

/// Entry for `stet-p0-native listen`. Starts the pump (registration status
/// printed first), the focus poller, and one sidecar client, then serves
/// activations until the limits or Ctrl-C. Returns the process exit code.
pub fn listen_entry(
    sidecar_exe: Option<PathBuf>,
    evidence_dir: PathBuf,
    timeout_ms: u64,
    limits: ListenLimits,
) -> i32 {
    use crate::scenario::sibling_exe;
    let exe = match sibling_exe(sidecar_exe.as_deref(), "stet-p0-native-uia") {
        Ok(exe) => exe,
        Err(detail) => {
            eprintln!("stet-p0-native: {detail}");
            return 1;
        }
    };
    let pump = crate::hotkey::start();
    println!("hotkey: {}", pump.status.describe());
    if pump.is_dead() {
        eprintln!("stet-p0-native: no hotkey binding registered; aborting listen");
        return 1;
    }
    let epochs = crate::focus::Epochs::new();
    let _focus = crate::focus::start_poller(Arc::clone(&epochs));
    let config = SidecarConfig {
        exe,
        args: Vec::new(),
        first_response_budget_ms: crate::sidecar::FIRST_RESPONSE_BUDGET_MS,
    };
    let mut sidecar = match SidecarClient::start(config) {
        Ok(client) => client,
        Err(err) => {
            eprintln!("stet-p0-native: {}", err.describe());
            return 1;
        }
    };
    let stamp = crate::report::stamp_secs();
    let mut listener = Listener::new(evidence_dir, stamp, timeout_ms);
    let started = std::time::Instant::now();
    loop {
        if let Some(max) = limits.max_activations
            && listener.activations >= max
        {
            break;
        }
        if let Some(secs) = limits.seconds
            && started.elapsed() >= Duration::from_secs(secs)
        {
            break;
        }
        let remaining = limits
            .seconds
            .map(|secs| Duration::from_secs(secs).saturating_sub(started.elapsed()));
        let activation = match remaining {
            Some(left) if left.is_zero() => break,
            Some(left) => pump.receiver.recv_timeout(left),
            None => pump
                .receiver
                .recv()
                .map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected),
        };
        match activation {
            Ok(activation) => {
                pump.activation_consumed();
                let line =
                    listener.handle_activation(&activation, &epochs, &mut sidecar, &pump.control);
                println!("{line}");
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_documented_refusal_is_not_reported_as_a_failure() {
        // What the owner saw: F9 in a terminal window printed
        // `refused(terminal) verdict=fail`, which reads as the probe breaking
        // when it was refusing a console window exactly as specified.
        assert_eq!(live_verdict("verified"), Verdict::Pass);
        for refusal in [
            "refused(terminal)",
            "refused(keys_held)",
            "refused(elevated)",
            "cancelled(no-active-transaction)",
            "uncertain(readback_mismatch)",
            "busy",
        ] {
            assert_eq!(
                live_verdict(refusal),
                Verdict::Unverified,
                "{refusal} is a documented outcome, not a failure"
            );
        }
        // A broken or unexpected outcome is still a failure.
        for other in ["failed(internal): boom", ""] {
            assert_eq!(live_verdict(other), Verdict::Fail);
        }
    }

    #[test]
    fn listener_summary_reports_verified_and_uncertain_consistently() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/listener-summary-verdict-test");
        for (observed, expected_verdict) in [
            ("verified", Verdict::Pass),
            ("uncertain(readback_mismatch)", Verdict::Unverified),
        ] {
            let summary = finish_activation(
                &dir,
                "capture",
                expectation_for_role(BindingRole::Capture, false),
                observed,
                1000,
            );
            let saved = std::fs::read_to_string(dir.join("summary.json")).expect("summary saved");
            let parsed = Summary::parse(&crate::json::parse(&saved).expect("valid JSON"))
                .expect("valid summary");
            assert_eq!(summary.verdict, expected_verdict);
            assert_eq!(parsed.verdict, expected_verdict);
            assert_eq!(parsed.observed, observed);
        }
    }

    #[test]
    fn partial_document_waits_then_complete_context_verifies() {
        let expected = crate::verify::DocumentExpectation::new(
            "prefix hello suffix",
            crate::token::SelectionRange::new(7, 12),
            "hello",
            "HELLO",
        )
        .unwrap();
        let mut partial = false;
        assert_eq!(
            readback_step(&expected, Some("prefix HE suffix"), &mut partial),
            ReadbackStep::Pending
        );
        assert!(partial);
        assert_eq!(
            readback_step(&expected, Some("prefix HELLO suffix"), &mut partial),
            ReadbackStep::Done(Resolution::Verified)
        );
        assert_eq!(
            readback_step(&expected, Some("PREFIX HELLO suffix"), &mut partial),
            ReadbackStep::Done(Resolution::Uncertain(
                crate::state::UncertainReason::ReadbackMismatch
            ))
        );
    }

    #[test]
    fn unchanged_noop_document_is_not_proof_of_input_consumption() {
        let expected = crate::verify::DocumentExpectation::new(
            "prefix HELLO suffix",
            crate::token::SelectionRange::new(7, 12),
            "HELLO",
            "HELLO",
        )
        .unwrap();
        let mut partial = false;
        assert_eq!(
            readback_step(&expected, None, &mut partial),
            ReadbackStep::Pending
        );
        assert_eq!(
            readback_step(&expected, Some(expected.original), &mut partial),
            ReadbackStep::Pending
        );
        assert_eq!(
            readback_step(&expected, Some("prefix H suffix"), &mut partial),
            ReadbackStep::Pending
        );
        assert_eq!(
            readback_step(&expected, Some(expected.original), &mut partial),
            ReadbackStep::Done(Resolution::Verified)
        );
    }
}
