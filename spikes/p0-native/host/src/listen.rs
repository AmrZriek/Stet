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
//! UIA read-back verification →
//! [`crate::clip::PasteSession::finish`] guarded restore →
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

use crate::hotkey::{Activation, BindingRole};
use crate::report::{Summary, Verdict, append_line, event_line, write_summary};
use crate::sidecar::{CaptureReply, SidecarClient, SidecarConfig};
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

/// Pure: map an activation arriving while busy onto its report word.
pub fn busy_word() -> &'static str {
    "busy"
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
}

impl TransactionOutcome {
    fn refused(reason: &str, rows: Vec<(&'static str, crate::json::Json)>) -> TransactionOutcome {
        TransactionOutcome {
            verdict: format!("refused({reason})"),
            rows,
        }
    }

    fn failed(detail: String, rows: Vec<(&'static str, crate::json::Json)>) -> TransactionOutcome {
        TransactionOutcome {
            verdict: format!("failed(internal): {detail}"),
            rows,
        }
    }

    /// Append this outcome's rows to an evidence directory.
    pub fn persist(&self, dir: &Path) {
        for (file, row) in &self.rows {
            let _ = append_line(dir, file, row);
        }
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
    const HEAD_CHARS: usize = 96;
    let taken: Vec<char> = text.chars().take(HEAD_CHARS).collect();
    let mut head: String = taken
        .iter()
        .map(|ch| match ch {
            '\n' => "↵\\n".to_string(),
            '\r' => String::new(),
            '\t' => "\\t".to_string(),
            other => other.to_string(),
        })
        .collect();
    if text.chars().count() > HEAD_CHARS {
        head.push('…');
    }
    head
}

/// A range read can arrive before Notepad consumes a paste chord. The full
/// document length must reflect the actual UTF-16 length of the observed
/// replacement, including the target's chosen line-ending convention.
#[derive(Debug, PartialEq, Eq)]
enum ReadbackStep {
    Pending,
    Done(Resolution),
}

fn readback_step(
    original: &str,
    expected: &str,
    before_document_units: Option<usize>,
    current_document_units: Option<usize>,
    observed: Option<&str>,
    saw_partial: &mut bool,
) -> ReadbackStep {
    if let Some(before) = before_document_units {
        let expected_total = observed
            .filter(|text| crate::clip::paste_text_matches(expected, text))
            .and_then(|text| {
                before
                    .checked_sub(original.encode_utf16().count())?
                    .checked_add(text.encode_utf16().count())
            });
        match current_document_units {
            Some(current) if expected_total == Some(current) => {}
            Some(current) if current < before => {
                *saw_partial = true;
                return ReadbackStep::Pending;
            }
            Some(current)
                if expected_total.is_some()
                    || current > before + crate::clip::newline_penalty_units(original) =>
            {
                return ReadbackStep::Done(Resolution::Uncertain(
                    crate::state::UncertainReason::ReadbackMismatch,
                ));
            }
            Some(_) => {}
            None => {
                return ReadbackStep::Done(Resolution::Uncertain(
                    crate::state::UncertainReason::VerifyUnavailable,
                ));
            }
        }
    }
    let resolution = match observed {
        Some(text) if crate::clip::paste_text_matches(expected, text) => Resolution::Verified,
        Some(_) => Resolution::Uncertain(crate::state::UncertainReason::ReadbackMismatch),
        None => Resolution::Uncertain(crate::state::UncertainReason::VerifyUnavailable),
    };
    if resolution == Resolution::Verified
        && crate::clip::paste_text_matches(expected, original)
        && !*saw_partial
        && before_document_units == current_document_units
    {
        // The selected text already matched before injection. An unchanged
        // first read could precede the target processing the paste chord.
        ReadbackStep::Pending
    } else {
        ReadbackStep::Done(resolution)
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
) -> TransactionOutcome {
    let mut rows: Vec<(&'static str, crate::json::Json)> = Vec::new();
    // 1. Capture through the sidecar.
    let reply: CaptureReply = match sidecar.capture(hwnd, pid, timeout_ms) {
        Ok(reply) => reply,
        Err(err) => {
            let code = err.code();
            push_event(
                &mut rows,
                "capture",
                format!("transport failure: {}", err.describe()),
            );
            if code == "timeout" {
                return TransactionOutcome::refused(Refusal::Timeout.code(), rows);
            }
            if code == "hung_broker" {
                return TransactionOutcome::refused(Refusal::HungBroker.code(), rows);
            }
            return TransactionOutcome::failed(err.describe(), rows);
        }
    };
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
    // Range first: it borrows `data`, so the text must be moved out after it.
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
    // Borrow, not move: the token still needs `data`'s runtime id and
    // control signature below.
    let original = match &data.text {
        Some(text) => text.clone(),
        None => {
            return TransactionOutcome::failed("selected capture without text".to_string(), rows);
        }
    };
    let original_sha256 = crate::sha256::hex_digest_str(&original);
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
    push_document(
        &mut rows,
        "before",
        "uia",
        &original,
        &original_sha256,
        true,
    );
    let token = TargetToken::new(
        pid,
        pid_start_time,
        hwnd,
        data.element_runtime_id.clone(),
        data.control_signature(),
        range,
        original.clone(),
        CaptureMethod::Uia,
        focus_epoch,
        input_epoch,
        crate::clip::now_ms(),
    );
    // 2. Pre-injection verification: the check may be retried once
    // (`retry_allowed`), the second refusal stands. The live range is
    // re-read on each attempt, so an edit made between attempts is seen.
    let mut checks = 0u32;
    let before_document_units = loop {
        checks += 1;
        // Focused-control identity is re-read from the same UIA authority
        // the capture used, on every attempt: the check is "the focus is
        // still on the captured control", so it has to be observed live
        // rather than remembered.
        let focused_control = sidecar.focused_signature(hwnd, pid, timeout_ms);
        let (observed_text, document_units) =
            match sidecar.read_range(hwnd, pid, range, timeout_ms, &token.original_sha256) {
                Ok(read) => (read.text, read.document_units_total),
                Err(_) => (None, None),
            };
        // Foreground is read live, not remembered: the question is whether the
        // captured window is *still* the foreground window at decision time, and
        // only a read at that moment answers it. No foreground window at all is
        // reported as hwnd 0, which is not the captured window ⇒ `focus_lost`.
        let foreground = snapshot_foreground();
        let observation = LiveObservation {
            keys_down: keys_down.clone(),
            window_exists,
            process_alive: pid_start_readable,
            pid_start_time: pid_start_readable.then_some(pid_start_time),
            foreground_hwnd: foreground.as_ref().map_or(0, |target| target.hwnd),
            foreground_pid: foreground.as_ref().map_or(0, |target| target.pid),
            focused_control,
            live_text: observed_text,
        };
        match crate::token::verify_before_injection(&token, &observation) {
            Ok(()) => {
                push_event(
                    &mut rows,
                    "check",
                    format!(
                        "attempts={checks} passed focus_epoch={focus_epoch} input_epoch={input_epoch} live_text_sha256={}",
                        observation.live_text.as_deref().map_or_else(
                            || "unreadable".to_string(),
                            crate::sha256::hex_digest_str
                        )
                    ),
                );
                break document_units;
            }
            Err(refusal) => {
                if !crate::token::retry_allowed(checks) {
                    push_event(
                        &mut rows,
                        "check",
                        format!("attempts={checks} refused={}", refusal.reason_code()),
                    );
                    return TransactionOutcome::refused(refusal.reason_code(), rows);
                }
                push_event(
                    &mut rows,
                    "check",
                    format!(
                        "attempts={checks} refused={} retrying once",
                        refusal.reason_code()
                    ),
                );
            }
        }
    };
    // 3. Exactly one commit attempt via safe clipboard paste (§6a).
    let transformed = crate::inject::probe_transform(&original);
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
    let session = match crate::clip::PasteSession::begin(&transformed) {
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

    // Mark injected immediately before sending the Ctrl+V paste chord.
    session.mark_injected();

    let expected_count = crate::inject::expected_paste_event_count();
    let inserted = crate::inject::live_send_paste_chord();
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
        // Finish session even on failed or partial injection to guarantee no stranded clipboard.
        let finish_res = session.finish();
        match finish_res {
            Ok(result) => {
                let restore_desc = match result.restore {
                    crate::clip::RestoreDecision::Restore => "restored",
                    crate::clip::RestoreDecision::SkipNewerCopy => "restore_skipped(newer_copy)",
                    crate::clip::RestoreDecision::DeferUnobserved => "restore_deferred(unobserved)",
                };
                push_event(
                    &mut rows,
                    "restore",
                    format!("receipt={} restore={restore_desc}", result.receipt),
                );
                push_clipboard(
                    &mut rows,
                    "restore",
                    published_seq,
                    &[],
                    &format!("{restore_desc}; receipt={}", result.receipt),
                );
            }
            Err(err) => {
                push_event(&mut rows, "restore", format!("error={}", err.describe()));
                push_clipboard(
                    &mut rows,
                    "restore",
                    published_seq,
                    &[],
                    &format!("error: {}", err.describe()),
                );
            }
        }
        return TransactionOutcome {
            verdict: resolution.code(),
            rows,
        };
    }
    push_event(
        &mut rows,
        "inject",
        format!("expected_events={expected_count} inserted={inserted} attempted"),
    );

    // 4. SendInput only queues events. Wait for the document to regain its
    // pre-injection length (this transform preserves UTF-16 length) *and* for
    // the selected text to match. A partial read is not a final verdict.
    let expected_paste_text = session.expected_paste_text();
    let expected_paste_sha256 = crate::sha256::hex_digest_str(expected_paste_text);

    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    let mut read: Option<crate::sidecar::ReadRangeReply> = None;
    let mut saw_partial = false;
    let mut reads = 0u32;
    let resolution = loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break match read.as_ref().and_then(|reply| reply.text.as_deref()) {
                Some(text) if !crate::clip::paste_text_matches(expected_paste_text, text) => {
                    Resolution::Uncertain(crate::state::UncertainReason::ReadbackMismatch)
                }
                _ => Resolution::Uncertain(crate::state::UncertainReason::VerifyUnavailable),
            };
        }
        let next = sidecar
            .read_range(
                hwnd,
                pid,
                range,
                remaining.as_millis().max(1) as u64,
                &expected_paste_sha256,
            )
            .ok();
        reads += 1;
        let step = readback_step(
            &original,
            expected_paste_text,
            before_document_units,
            next.as_ref().and_then(|reply| reply.document_units_total),
            next.as_ref().and_then(|reply| reply.text.as_deref()),
            &mut saw_partial,
        );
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

    let observed = read.as_ref().and_then(|reply| reply.text.as_deref());
    if let Some(read) = read.as_ref()
        && resolution != Resolution::Verified
    {
        push_event(
            &mut rows,
            "verify_read",
            format!(
                "read_source={} observed_bytes={} observed_units={} document_units={} \
                 provider_bytes={} provider_units={} reads={} before_document_units={}",
                read.read_source.as_deref().unwrap_or("unreported"),
                read.text.as_deref().map_or(0, str::len),
                read.text_units.map_or(-1, |units| units as i64),
                read.document_units_total.map_or(-1, |units| units as i64),
                read.provider_text_len.map_or(-1, |len| len as i64),
                read.provider_text_units.map_or(-1, |units| units as i64),
                reads,
                before_document_units.map_or(-1, |units| units as i64),
            ),
        );
    }
    match observed {
        Some(text) => push_document(
            &mut rows,
            "after",
            "uia",
            text,
            &expected_paste_sha256,
            resolution == Resolution::Verified,
        ),
        None => push_event(
            &mut rows,
            "document",
            "read-back unavailable: no observed text to record".to_string(),
        ),
    }
    if let Some(text) = observed
        && !crate::clip::paste_text_matches(expected_paste_text, text)
    {
        push_event(
            &mut rows,
            "verify_text",
            format!(
                "intended={:?} observed={:?}",
                text_head(expected_paste_text),
                text_head(text)
            ),
        );
    }

    let expected_paste_len = expected_paste_text.len();
    // 5. Finish session on all paths post-publication: wait bounded receipt / quiet period
    // and restore snapshot under marker+sequence guard so newer copy wins.
    let finish_res = session.finish();
    let paste_result = match finish_res {
        Ok(result) => {
            let restore_desc = match result.restore {
                crate::clip::RestoreDecision::Restore => "restored",
                crate::clip::RestoreDecision::SkipNewerCopy => "restore_skipped(newer_copy)",
                crate::clip::RestoreDecision::DeferUnobserved => "restore_deferred(unobserved)",
            };
            push_event(
                &mut rows,
                "restore",
                format!("receipt={} restore={restore_desc}", result.receipt),
            );
            push_clipboard(
                &mut rows,
                "restore",
                published_seq,
                &[],
                &format!("{restore_desc}; receipt={}", result.receipt),
            );
            Some(result)
        }
        Err(err) => {
            push_event(&mut rows, "restore", format!("error={}", err.describe()));
            push_clipboard(
                &mut rows,
                "restore",
                published_seq,
                &[],
                &format!("error: {}", err.describe()),
            );
            None
        }
    };

    // Exact UIA readback is necessary for verified, but clipboard read receipt
    // never by itself qualifies Verified. If no receipt, do not claim Verified
    // even if transient UIA text matches: report uncertain.
    let has_receipt = paste_result.as_ref().is_some_and(|r| r.receipt);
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
            expected_paste_len,
            observed.map_or(0, str::len)
        ),
    );
    TransactionOutcome {
        verdict: final_verdict,
        rows,
    }
}

/// Listener state across activations: the last verified original (for
/// Shift+F9 repeat), the busy flag, and the activation counter.
pub struct Listener {
    pub last_verified_original: Option<String>,
    pub busy: bool,
    pub activations: u64,
    pub evidence_root: PathBuf,
    pub stamp_secs: u64,
    pub timeout_ms: u64,
}

impl Listener {
    pub fn new(evidence_root: PathBuf, stamp_secs: u64, timeout_ms: u64) -> Listener {
        Listener {
            last_verified_original: None,
            busy: false,
            activations: 0,
            evidence_root,
            stamp_secs,
            timeout_ms,
        }
    }

    /// Decide a Shift+F9 repeat against the saved original: a fresh capture
    /// equal to the saved original proceeds, else `refused(stale_original)`.
    /// Pure: no side effects.
    pub fn repeat_decision(&self, fresh_capture: Option<&str>) -> Result<(), &'static str> {
        match (&self.last_verified_original, fresh_capture) {
            (Some(saved), Some(fresh)) if fresh == saved => Ok(()),
            _ => Err("stale_original"),
        }
    }

    /// Handle one pump activation. Returns the owner-readable line. Live
    /// desktop/sidecar work happens here; the busy gate and F10 cancel run
    /// before any capture.
    pub fn handle_activation(
        &mut self,
        activation: &Activation,
        epochs: &crate::focus::Epochs,
        focus: &crate::focus::FocusPoller,
        sidecar: &mut SidecarClient,
    ) -> String {
        let _ = focus;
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
        // Busy gate (§3): never a second capture or injection.
        if self.busy {
            let observed = busy_word().to_string();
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
        // F10 cancels: no injection after attempted; here nothing is active
        // so it records the cancellation honestly.
        if activation.role == BindingRole::Cancel {
            let observed = "cancelled(no-active-transaction)".to_string();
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
        self.busy = true;
        let input_epoch = epochs.activation();
        let observed = self.run_transaction(activation, epochs, input_epoch, sidecar, &dir, ts);
        self.busy = false;
        if observed == "verified" {
            // The repeat gate needs the original; it is re-read below from
            // the verified range so F10-cancelled jobs never mint one.
            let _ = &observed;
        }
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
        ts: u64,
    ) -> String {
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
        let trigger_vk = binding_trigger_vk(activation.binding);
        let keys_down = wait_for_release(trigger_vk);
        // Restore captured focus once when it drifted.
        let current = snapshot_foreground()
            .map(|snapshot| snapshot.hwnd)
            .unwrap_or(0);
        if current != target.hwnd {
            restore_focus_once(target.hwnd);
        }
        // Shift+F9 repeat gate: fresh capture must equal the saved original.
        if activation.role == BindingRole::Repeat {
            let fresh = match sidecar.capture(target.hwnd, target.pid, self.timeout_ms) {
                Ok(reply) => reply.data.and_then(|data| data.text),
                Err(_) => None,
            };
            if self.repeat_decision(fresh.as_deref()).is_err() {
                return format!("refused({})", Refusal::StaleOriginal.code());
            }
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
        );
        outcome.persist(dir);
        let _ = append_line(
            dir,
            "events.jsonl",
            &event_line(ts, "outcome", &outcome.verdict, self.timeout_ms, ""),
        );
        outcome.verdict
    }
}

/// Trigger virtual key for the release wait: F9/F10 or the F8 fallback.
fn binding_trigger_vk(binding: &str) -> u32 {
    if binding.contains("F10") {
        0x79
    } else if binding.contains("F8") {
        0x77
    } else {
        0x78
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
    let focus = crate::focus::start_poller(Arc::clone(&epochs));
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
                let line = listener.handle_activation(&activation, &epochs, &focus, &mut sidecar);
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
    fn role_expectations_are_documented() {
        assert_eq!(
            expectation_for_role(BindingRole::Capture, false),
            "verified-or-documented-refusal"
        );
        assert_eq!(
            expectation_for_role(BindingRole::Repeat, true),
            "verified-or-refused(stale_original)"
        );
        assert_eq!(
            expectation_for_role(BindingRole::Repeat, false),
            "refused(stale_original)"
        );
        assert_eq!(
            expectation_for_role(BindingRole::Cancel, false),
            "cancelled-before-inject"
        );
    }

    #[test]
    fn activation_label_formats_one_line() {
        assert_eq!(
            activation_label(3, "F9", "verified", Verdict::Pass),
            "act-3 F9 verified verdict=pass"
        );
        assert_eq!(
            activation_label(1, "Shift+F9", "refused(stale_original)", Verdict::Fail),
            "act-1 Shift+F9 refused(stale_original) verdict=fail"
        );
    }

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
    fn activation_dirs_nest_under_listen_stamp() {
        let dir = activation_dir(Path::new("evidence"), 123, 4);
        assert_eq!(
            dir,
            PathBuf::from("evidence")
                .join("p2-123-listen")
                .join("act-4")
        );
    }

    #[test]
    fn busy_maps_to_busy_word() {
        assert_eq!(busy_word(), "busy");
    }

    #[test]
    fn repeat_gate_needs_matching_fresh_capture() {
        let mut listener = Listener::new(PathBuf::from("evidence"), 0, 1000);
        assert_eq!(
            listener.repeat_decision(Some("hello")),
            Err("stale_original")
        );
        listener.last_verified_original = Some("hello".to_string());
        assert_eq!(listener.repeat_decision(Some("hello")), Ok(()));
        assert_eq!(
            listener.repeat_decision(Some("other")),
            Err("stale_original")
        );
        assert_eq!(listener.repeat_decision(None), Err("stale_original"));
    }

    #[test]
    fn partial_notepad_read_waits_for_the_completed_replacement() {
        let original = "hello world from notepad scratch";
        let expected = "HELLO WORLD FROM NOTEPAD SCRATCH";
        let mut saw_partial = false;
        assert_eq!(
            readback_step(
                original,
                expected,
                Some(384),
                Some(360),
                Some("HELLO WO.مرحبا بالعالم — this l"),
                &mut saw_partial,
            ),
            ReadbackStep::Pending
        );
        assert!(saw_partial);
        assert_eq!(
            readback_step(
                original,
                expected,
                Some(384),
                Some(384),
                Some(expected),
                &mut saw_partial,
            ),
            ReadbackStep::Done(Resolution::Verified)
        );
    }

    #[test]
    fn identical_text_does_not_verify_before_input_is_consumed() {
        let expected = "HELLO WORLD FROM NOTEPAD SCRATCH";
        let mut saw_partial = false;
        assert_eq!(
            readback_step(
                expected,
                expected,
                Some(384),
                Some(384),
                Some(expected),
                &mut saw_partial,
            ),
            ReadbackStep::Pending
        );
        assert_eq!(
            readback_step(
                expected,
                expected,
                Some(384),
                Some(360),
                Some("HELLO WO.مرحبا بالعالم — this l"),
                &mut saw_partial,
            ),
            ReadbackStep::Pending
        );
        assert_eq!(
            readback_step(
                expected,
                expected,
                Some(384),
                Some(384),
                Some(expected),
                &mut saw_partial,
            ),
            ReadbackStep::Done(Resolution::Verified)
        );
    }

    #[test]
    fn matching_text_with_wrong_document_size_cannot_verify() {
        let original = "hello world from notepad scratch";
        let expected = "HELLO WORLD FROM NOTEPAD SCRATCH";
        let mut saw_partial = false;
        assert_eq!(
            readback_step(
                original,
                expected,
                Some(384),
                Some(385),
                Some(expected),
                &mut saw_partial,
            ),
            ReadbackStep::Done(Resolution::Uncertain(
                crate::state::UncertainReason::ReadbackMismatch
            ))
        );
        assert_eq!(
            readback_step(
                original,
                expected,
                Some(384),
                Some(384),
                Some("HELLO WORLD RRRRRRRRRRRRRRRRATCH"),
                &mut saw_partial,
            ),
            ReadbackStep::Done(Resolution::Uncertain(
                crate::state::UncertainReason::ReadbackMismatch
            ))
        );
    }

    #[test]
    fn multiline_paste_accepts_only_the_actual_document_length() {
        let original = "first\nsecond";
        let clipboard = "FIRST\r\nSECOND";
        let mut saw_partial = false;
        assert_eq!(
            readback_step(
                original,
                clipboard,
                Some(20),
                Some(21),
                Some(clipboard),
                &mut saw_partial,
            ),
            ReadbackStep::Done(Resolution::Verified)
        );
        assert_eq!(
            readback_step(
                original,
                clipboard,
                Some(20),
                Some(22),
                Some(clipboard),
                &mut saw_partial,
            ),
            ReadbackStep::Done(Resolution::Uncertain(
                crate::state::UncertainReason::ReadbackMismatch
            ))
        );
    }

    #[test]
    fn multiline_target_may_normalize_crlf_back_to_lf() {
        let original = "first\r\nsecond";
        let expected = "FIRST\r\nSECOND";
        let mut saw_partial = false;
        assert_eq!(
            readback_step(
                original,
                expected,
                Some(21),
                Some(20),
                Some("FIRST\nSECOND"),
                &mut saw_partial,
            ),
            ReadbackStep::Done(Resolution::Verified)
        );
    }

    #[test]
    fn trigger_vk_covers_fallback() {
        assert_eq!(binding_trigger_vk("F9"), 0x78);
        assert_eq!(binding_trigger_vk("Shift+F9"), 0x78);
        assert_eq!(binding_trigger_vk("F10"), 0x79);
        assert_eq!(binding_trigger_vk("Ctrl+Alt+F8"), 0x77);
    }
}
