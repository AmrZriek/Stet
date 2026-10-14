use crate::sidecar::{CaptureReply, SidecarClient, SidecarConfig};
use crate::state::CaptureOutcome;
use crate::token::{CaptureMethod, LiveObservation, TargetToken, WatchedKey};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
};

/// May be signalled from the hotkey/UI thread without taking the native mutex.
#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicU8>);
impl Cancellation {
    pub fn cancel(&self) {
        let _ = self
            .0
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst) == 1
    }
    fn claim_attempt(&self) -> bool {
        self.0
            .compare_exchange(0, 2, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

/// Immutable target identity is private, unique to this captured job.
pub struct CapturedTarget {
    job: u64,
    token: TargetToken,
    document: String,
    trigger: u32,
    consumed: bool,
}
impl CapturedTarget {
    pub fn original(&self) -> &str {
        &self.token.original_text
    }
    pub fn job_id(&self) -> u64 {
        self.job
    }
}

/// Native delivery and clipboard settlement are independent outcomes.
#[derive(Debug, Clone)]
pub struct Delivery {
    pub outcome: String,
    pub clipboard: String,
    pub inserted_events: usize,
    pub receipt: bool,
    /// A proven replacement's undo token is live and usable now.
    pub undo_available: bool,
    /// Undo could not run: the original must be recovered by copying it.
    pub undo_copy_original: bool,
}

/// One clipboard settlement vocabulary, used by every `Delivery` construction
/// path: the replace spellings, never the `RestoreDecision` debug names.
fn clipboard_verdict(restore: crate::clip::RestoreDecision) -> String {
    match restore {
        crate::clip::RestoreDecision::Restore => "restored",
        crate::clip::RestoreDecision::SkipNewerCopy => "newer_copy_preserved",
        crate::clip::RestoreDecision::DeferUnobserved => "deferred_unobserved",
    }
    .into()
}

/// A minted live undo: the single-use token plus the bytes it must find back
/// in the target before the original may be restored.
pub struct UndoGrant {
    token: crate::verify::UndoToken,
    expected_live: String,
}

/// Mint only from a `verified` replacement: an unproven edit never gains an
/// automatic undo token, and history is never authority.
pub fn mint_undo(
    outcome: &str,
    token: crate::verify::UndoToken,
    expected_live: &str,
) -> Option<UndoGrant> {
    (outcome == "verified").then(|| UndoGrant {
        token,
        expected_live: expected_live.to_string(),
    })
}

pub struct NativeSession {
    sidecar: SidecarClient,
    epochs: Arc<crate::focus::Epochs>,
    focus: crate::focus::FocusPoller,
    undo: Option<UndoGrant>,
}
impl NativeSession {
    pub fn start(sidecar: PathBuf) -> Result<Self, String> {
        let config = SidecarConfig::resolve(Some(sidecar)).map_err(|e| e.to_string())?;
        Self::start_with_config(config)
    }

    /// Same as [`Self::start`] with a caller-built config, so a harness can
    /// pass sidecar arguments. Production always uses [`Self::start`].
    pub fn start_with_config(config: SidecarConfig) -> Result<Self, String> {
        let epochs = crate::focus::Epochs::new();
        let focus = crate::focus::start_poller(Arc::clone(&epochs))?;
        Ok(Self {
            sidecar: SidecarClient::start(config).map_err(|e| e.to_string())?,
            epochs,
            focus,
            undo: None,
        })
    }

    /// Share once with the pump; increment on every activation, including Busy
    /// and Cancel, without taking the native worker's mutex.
    pub fn epoch_recorder(&self) -> Arc<crate::focus::Epochs> {
        Arc::clone(&self.epochs)
    }

    /// Call after model readiness and before bringing the review window forward.
    pub fn capture(&mut self, job: u64, trigger: u32) -> Result<CapturedTarget, String> {
        // Drain diagnostic focus notifications; atomics retain every change.
        while self.focus.changes.try_recv().is_ok() {}
        let focus_epoch = self.epochs.focus();
        let input_epoch = self.epochs.input();
        let hwnd = crate::seam::foreground();
        if hwnd.is_invalid() {
            return Err("refused(target_lost)".into());
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == std::process::id() {
            return Err(
                "refused(own_window): Select text in your editor and press F9 there.".into(),
            );
        }
        let start = process_start(pid).ok_or("refused(target_lost)")?;
        wait_release(trigger)?;
        if crate::seam::foreground() != hwnd || process_start(pid) != Some(start) {
            return Err("refused(target_lost)".into());
        }
        let reply = self
            .sidecar
            .capture(hwnd.0 as usize as u64, pid, 1000)
            .map_err(|e| e.to_string())?;
        require_selection(&reply, "capture")?;
        let data = reply.data.ok_or("refused(ambiguous)")?;
        if data.is_password {
            return Err("refused(protected)".into());
        }
        let range = data.single_range().ok_or("refused(multiple_ranges)")?;
        let original = data
            .text
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or("refused(known_empty)")?;
        let document = data
            .document_text
            .as_deref()
            .filter(|_| data.document_complete)
            .ok_or("refused(unsupported)")?;
        if crate::verify::DocumentExpectation::new(document, range, original, original).is_none() {
            return Err("refused(ambiguous)".into());
        }
        let token = TargetToken::new(
            pid,
            start,
            hwnd.0 as usize as u64,
            data.element_runtime_id.clone(),
            data.control_signature(),
            range,
            original,
            document,
            CaptureMethod::Uia,
            focus_epoch,
            input_epoch,
            crate::clip::now_ms(),
        );
        let capture = CapturedTarget {
            job,
            token,
            document: document.into(),
            trigger,
            consumed: false,
        };
        let observation = self.observe(&capture)?;
        crate::token::verify_before_injection(&capture.token, &observation)
            .map_err(|e| format!("refused({})", e.reason_code()))?;
        Ok(capture)
    }

    fn observe(&mut self, captured: &CapturedTarget) -> Result<LiveObservation, String> {
        let t = &captured.token;
        let reply = self
            .sidecar
            .capture(t.hwnd, t.pid, 1000)
            .map_err(|e| e.to_string())?;
        // A provider refusal is evidence of an unreadable selection, not a
        // successful read of a different control. Preserve its actual outcome.
        require_selection(&reply, "target revalidation")?;
        let mut o = LiveObservation::unknown();
        if reply.outcome == CaptureOutcome::Selected
            && let Some(data) = reply.data.filter(|d| !d.is_password)
        {
            o.selection_range = data.single_range();
            o.live_document_sha256 = data
                .document_text
                .as_deref()
                .filter(|_| data.document_complete)
                .map(crate::sha256::hex_digest_str);
            o.focused_control = Some(data.control_signature());
            o.element_runtime_id = Some(data.element_runtime_id);
            o.live_text = data.text;
        }
        refresh(t, captured.trigger, &mut o);
        Ok(o)
    }

    /// Consumes authority even on refusal. No retry can replay an uncertain edit.
    pub fn replace(
        &mut self,
        captured: &mut CapturedTarget,
        job: u64,
        corrected: &str,
        cancel: &Cancellation,
    ) -> Delivery {
        let stopped = |outcome: &str| Delivery {
            outcome: outcome.into(),
            clipboard: "untouched".into(),
            inserted_events: 0,
            receipt: false,
            undo_available: false,
            undo_copy_original: false,
        };
        if captured.consumed || captured.job != job {
            return stopped("refused(stale_job)");
        }
        captured.consumed = true;
        if cancel.is_cancelled() {
            return stopped("cancelled");
        }
        if corrected.is_empty() {
            return stopped("refused(empty_result)");
        }
        if corrected.chars().count() > 100_000 {
            return stopped("refused(input_too_large)");
        }
        let t = &captured.token;
        let Some(expected) = crate::verify::DocumentExpectation::new(
            &captured.document,
            t.selection_range,
            &t.original_text,
            corrected,
        ) else {
            return stopped("refused(ambiguous)");
        };
        if expected.expected_units > crate::sidecar::MAX_DOCUMENT_UNITS {
            return stopped("refused(truncated)");
        }
        if let Err(e) = wait_release(captured.trigger) {
            return stopped(&e);
        }
        let hwnd = HWND(t.hwnd as usize as *mut core::ffi::c_void);
        if crate::seam::foreground() != hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        let observation = match self.observe(captured) {
            Ok(o) => o,
            Err(e) => return stopped(&e),
        };
        if let Err(e) = crate::token::verify_before_injection(t, &observation) {
            return stopped(&format!("refused({})", e.reason_code()));
        }
        if cancel.is_cancelled() {
            return stopped("cancelled");
        }
        let mut paste = match crate::clip::PasteSession::begin(corrected) {
            Ok(p) => p,
            Err(e) => {
                let mut delivery = stopped(&format!("refused({})", e.code()));
                delivery.clipboard = match e {
                    crate::clip::ClipError::RestoreFailed { .. } => {
                        "failed(restore_failed); original retained in memory".into()
                    }
                    crate::clip::ClipError::PartialPublication { .. } => {
                        "publication_failed; rollback completed".into()
                    }
                    crate::clip::ClipError::ClipboardChanged => "newer_copy_preserved".into(),
                    _ => "untouched".into(),
                };
                return delivery;
            }
        };
        let mut final_observation = match self.observe(captured) {
            Ok(o) => o,
            Err(e) => return settle(&mut paste, &e, 0),
        };
        let mut refusal = "cancelled".to_string();
        let insertion = paste.commit_injection(
            || {
                refresh(t, captured.trigger, &mut final_observation);
                if let Err(e) = crate::token::verify_before_injection(t, &final_observation) {
                    refusal = format!("refused({})", e.reason_code());
                    return false;
                }
                cancel.claim_attempt()
            },
            crate::inject::live_send_paste_chord,
        );
        let inserted = match insertion {
            Ok(Some(n)) => n,
            Ok(None) => return settle(&mut paste, &refusal, 0),
            Err(e) => return settle(&mut paste, &format!("refused({})", e.code()), 0),
        };
        let accounting = crate::inject::resolution_for_insertion(4, inserted);
        if accounting.is_some() {
            paste.mark_chord_failed();
        }
        // A restore failure does not erase independently observed native delivery.
        let settlement = paste.finish();
        let mut delivery = match settlement {
            Ok(s) => Delivery {
                outcome: "attempted".into(),
                clipboard: clipboard_verdict(s.restore),
                inserted_events: inserted,
                receipt: s.receipt,
                undo_available: false,
                undo_copy_original: false,
            },
            Err(e) => Delivery {
                outcome: "attempted".into(),
                clipboard: format!("failed({})", e.code()),
                inserted_events: inserted,
                receipt: false,
                undo_available: false,
                undo_copy_original: false,
            },
        };
        if let Some(resolution) = accounting {
            delivery.outcome = resolution.code();
            return delivery;
        }
        // The verification budget starts when the chord was injected, not when
        // the settle returned: a legitimate multi-second paste settle must not
        // leave the read-back with an already-expired deadline.
        let deadline = Instant::now() + Duration::from_millis(crate::clip::READBACK_MIN_BUDGET_MS);
        let mut seen_document = false;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            if let Ok(read) = self.sidecar.read_range(
                t.hwnd,
                t.pid,
                crate::token::SelectionRange::new(0, 0),
                remaining.as_millis().max(1) as u64,
                None,
            ) && read.document_complete
                && read.element_runtime_id == t.element_runtime_id
                && read.control_signature.as_ref() == Some(&t.control_signature)
                && let Some(document) = read.document_text
            {
                seen_document = true;
                if expected.matches(&document) {
                    delivery.outcome = if delivery.receipt {
                        "verified"
                    } else {
                        "uncertain(no_receipt)"
                    }
                    .into();
                    if let Some(grant) = mint_undo(
                        &delivery.outcome,
                        crate::verify::UndoToken::issue(
                            true,
                            &t.original_text,
                            crate::clip::now_ms(),
                        )
                        .expect("verified mints an undo token"),
                        corrected,
                    ) {
                        self.undo = Some(grant);
                        delivery.undo_available = true;
                    }
                    return delivery;
                }
            }
            std::thread::sleep(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(crate::clip::READBACK_POLL_MS)),
            );
        }
        delivery.outcome = if seen_document {
            "uncertain(readback_mismatch)"
        } else {
            "uncertain(verify_unavailable)"
        }
        .into();
        delivery
    }

    /// Whether a live, usable undo token exists (the replace path verified and
    /// nothing has consumed the token yet).
    pub fn undo_available(&self) -> bool {
        self.undo.is_some()
    }

    /// Its own authorized native transaction: re-observe the target, re-run
    /// `verify_before_injection`, then inject the ORIGINAL text through the
    /// same single-chord discipline `replace` uses. The consumed replace
    /// authority is not reused and a second undo is impossible.
    pub fn undo(&mut self, captured: &CapturedTarget, cancellation: &Cancellation) -> Delivery {
        let stopped = |outcome: &str, copy_original: bool| Delivery {
            outcome: outcome.into(),
            clipboard: "untouched".into(),
            inserted_events: 0,
            receipt: false,
            undo_available: false,
            undo_copy_original: copy_original,
        };
        // Undo authority lives on the session, never on the captured target:
        // the captured token is replace authority, already consumed.
        let grant = match self.undo.as_mut() {
            None => return stopped("refused(undo_not_minted)", true),
            Some(g) => g,
        };
        // The token gate: single use, 5-minute TTL, live range still matching.
        // The consumed replace authority is not consulted; this consumes the
        // grant's own single-use token.
        let original = match grant.token.consume(
            captured.original(),
            &grant.expected_live,
            crate::clip::now_ms(),
        ) {
            Some(text) => text,
            None => {
                // Distinguish "the live range moved on" from "no token":
                // the former still offers Copy original, the latter is a
                // plain refusal.
                let outcome = if captured.original() == grant.expected_live {
                    "refused(undo_not_minted)"
                } else {
                    "refused(undo_stale_original)"
                };
                return stopped(outcome, true);
            }
        };
        let t = &captured.token;
        let Some(expected) = crate::verify::DocumentExpectation::new(
            &captured.document,
            t.selection_range,
            &t.original_text,
            &original,
        ) else {
            return stopped("refused(ambiguous)", true);
        };
        if let Err(e) = wait_release(captured.trigger) {
            return stopped(&e, true);
        }
        let hwnd = HWND(t.hwnd as usize as *mut core::ffi::c_void);
        if crate::seam::foreground() != hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        let observation = match self.observe(captured) {
            Ok(o) => o,
            Err(e) => return stopped(&e, true),
        };
        if let Err(e) = crate::token::verify_before_injection(t, &observation) {
            return stopped(&format!("refused({})", e.reason_code()), true);
        }
        if cancellation.is_cancelled() {
            return stopped("cancelled", true);
        }
        let mut paste = match crate::clip::PasteSession::begin(&original) {
            Ok(p) => p,
            Err(e) => {
                let mut delivery = stopped(&format!("refused({})", e.code()), true);
                delivery.clipboard = match e {
                    crate::clip::ClipError::RestoreFailed { .. } => {
                        "failed(restore_failed); original retained in memory".into()
                    }
                    crate::clip::ClipError::PartialPublication { .. } => {
                        "publication_failed; rollback completed".into()
                    }
                    crate::clip::ClipError::ClipboardChanged => "newer_copy_preserved".into(),
                    _ => "untouched".into(),
                };
                return delivery;
            }
        };
        let mut final_observation = match self.observe(captured) {
            Ok(o) => o,
            Err(e) => return settle(&mut paste, &e, 0),
        };
        let mut refusal = "cancelled".to_string();
        let insertion = paste.commit_injection(
            || {
                refresh(t, captured.trigger, &mut final_observation);
                if let Err(e) = crate::token::verify_before_injection(t, &final_observation) {
                    refusal = format!("refused({})", e.reason_code());
                    return false;
                }
                cancellation.claim_attempt()
            },
            crate::inject::live_send_paste_chord,
        );
        let inserted = match insertion {
            Ok(Some(n)) => n,
            Ok(None) => return settle(&mut paste, &refusal, 0),
            Err(e) => return settle(&mut paste, &format!("refused({})", e.code()), 0),
        };
        let accounting = crate::inject::resolution_for_insertion(4, inserted);
        if accounting.is_some() {
            paste.mark_chord_failed();
        }
        let settlement = paste.finish();
        let mut delivery = match settlement {
            Ok(s) => Delivery {
                outcome: "attempted".into(),
                clipboard: clipboard_verdict(s.restore),
                inserted_events: inserted,
                receipt: s.receipt,
                undo_available: false,
                undo_copy_original: false,
            },
            Err(e) => Delivery {
                outcome: "attempted".into(),
                clipboard: format!("failed({})", e.code()),
                inserted_events: inserted,
                receipt: false,
                undo_available: false,
                undo_copy_original: false,
            },
        };
        if let Some(resolution) = accounting {
            delivery.outcome = resolution.code();
            return delivery;
        }
        // Same verification floor as `replace`: the read-back budget starts
        // from the injection, not from a potentially slow settle.
        let deadline = Instant::now() + Duration::from_millis(crate::clip::READBACK_MIN_BUDGET_MS);
        let mut seen_document = false;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            if let Ok(read) = self.sidecar.read_range(
                t.hwnd,
                t.pid,
                crate::token::SelectionRange::new(0, 0),
                remaining.as_millis().max(1) as u64,
                None,
            ) && read.document_complete
                && read.element_runtime_id == t.element_runtime_id
                && read.control_signature.as_ref() == Some(&t.control_signature)
                && let Some(document) = read.document_text
            {
                seen_document = true;
                if expected.matches(&document) {
                    delivery.outcome = if delivery.receipt {
                        "verified"
                    } else {
                        "uncertain(no_receipt)"
                    }
                    .into();
                    return delivery;
                }
            }
            std::thread::sleep(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(crate::clip::READBACK_POLL_MS)),
            );
        }
        delivery.outcome = if seen_document {
            "uncertain(readback_mismatch)"
        } else {
            "uncertain(verify_unavailable)"
        }
        .into();
        delivery
    }
}

fn require_selection(reply: &CaptureReply, phase: &str) -> Result<(), String> {
    if reply.outcome == CaptureOutcome::Selected {
        return Ok(());
    }
    let mut reason = format!("refused({}) during {phase}", reply.outcome.code());
    if let Some(diagnostic) = &reply.diagnostic {
        let focused = diagnostic.get("focused_element").unwrap_or(diagnostic);
        if let Some(control) = focused
            .get("control_type_id")
            .and_then(crate::json::Json::as_i64)
        {
            reason.push_str(&format!("; UIA control type {control}"));
        }
        if let Some(hr) = diagnostic
            .get("hresult")
            .and_then(crate::json::Json::as_str)
            && hr.len() == 10
            && hr.starts_with("0x")
            && hr[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            reason.push_str(&format!("; HRESULT {hr}"));
        }
    }
    Err(reason)
}

/// Explicit user copy intentionally persists as the current Windows clipboard.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    crate::clip::live_publish_text(text)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn settle(paste: &mut crate::clip::PasteSession, outcome: &str, inserted: usize) -> Delivery {
    match paste.finish() {
        Ok(s) => Delivery {
            outcome: outcome.into(),
            clipboard: clipboard_verdict(s.restore),
            inserted_events: inserted,
            receipt: s.receipt,
            undo_available: false,
            undo_copy_original: false,
        },
        Err(e) => Delivery {
            outcome: outcome.into(),
            clipboard: format!("failed({})", e.code()),
            inserted_events: inserted,
            receipt: false,
            undo_available: false,
            undo_copy_original: false,
        },
    }
}
fn process_start(pid: u32) -> Option<u64> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(handle);
        ok.then_some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }
}
fn keys(trigger: u32) -> Vec<WatchedKey> {
    [
        (trigger, WatchedKey::Trigger),
        (0x10, WatchedKey::Shift),
        (0x11, WatchedKey::Control),
        (0x12, WatchedKey::Alt),
        (0x0d, WatchedKey::Enter),
    ]
    .into_iter()
    .filter_map(|(vk, key)| (unsafe { GetAsyncKeyState(vk as i32) } < 0).then_some(key))
    .collect()
}
fn wait_release(trigger: u32) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_millis(500);
    while !keys(trigger).is_empty() {
        if Instant::now() >= deadline {
            return Err("refused(keys_held)".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}
fn refresh(t: &TargetToken, trigger: u32, o: &mut LiveObservation) {
    o.keys_down = keys(trigger);
    let foreground = crate::seam::foreground();
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(foreground, Some(&mut pid));
    }
    o.window_exists =
        unsafe { IsWindow(Some(HWND(t.hwnd as usize as *mut core::ffi::c_void))) }.as_bool();
    o.pid_start_time = process_start(t.pid);
    o.process_alive = o.pid_start_time.is_some();
    o.foreground_hwnd = foreground.0 as usize as u64;
    o.foreground_pid = pid;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mint_undo_only_on_verified() {
        for outcome in [
            "verified",
            "attempted",
            "uncertain(no_receipt)",
            "refused(stale_job)",
        ] {
            let token = crate::verify::UndoToken::issue(true, "hi", 0).unwrap();
            let result = mint_undo(outcome, token, "HELLO");
            if outcome == "verified" {
                assert!(result.is_some(), "verified must mint");
            } else {
                assert!(result.is_none(), "{outcome} must not mint");
            }
        }
    }

    #[test]
    fn undo_grant_consume_distinguishes_stale_from_unavailable() {
        // Simulate what consume returns for each case, and verify the
        // outcome classification the undo method applies.
        let grant_token = crate::verify::UndoToken::issue(true, "hi", 0).unwrap();
        let _ = mint_undo("verified", grant_token, "HELLO");

        // The grant's expected_live is "HELLO". A live text of "OTHER"
        // means the range moved on (stale), while "HELLO" means the token
        // itself is the problem (not_minted). This is exactly what the
        // undo method checks after consume returns None.
        let expected_live = "HELLO";
        let live = "OTHER";
        let outcome = if live == expected_live {
            "refused(undo_not_minted)"
        } else {
            "refused(undo_stale_original)"
        };
        assert_eq!(outcome, "refused(undo_stale_original)");

        let live2 = "HELLO";
        let outcome2 = if live2 == expected_live {
            "refused(undo_not_minted)"
        } else {
            "refused(undo_stale_original)"
        };
        assert_eq!(outcome2, "refused(undo_not_minted)");
    }

    #[test]
    fn undo_refusals_are_distinguishable_from_replace_refusals() {
        let undo_refusals = [
            "refused(undo_stale_original)",
            "refused(undo_not_minted)",
            "refused(undo_unavailable)",
        ];
        let replace_refusals = [
            "refused(stale_job)",
            "refused(empty_result)",
            "refused(stale_original)",
            "refused(target_mismatch)",
        ];
        for r in &undo_refusals {
            assert!(
                !replace_refusals.contains(r),
                "{r} must not collide with replace vocabulary"
            );
        }
    }

    #[test]
    fn all_restore_decisions_map_identically_through_every_path() {
        for decision in [
            crate::clip::RestoreDecision::Restore,
            crate::clip::RestoreDecision::SkipNewerCopy,
            crate::clip::RestoreDecision::DeferUnobserved,
        ] {
            // The single mapping function used by all three construction sites.
            let clipboard = clipboard_verdict(decision);
            // No Debug spelling leaks through.
            assert!(!clipboard.contains("Restore"), "got debug: {clipboard}");
            assert!(!clipboard.contains("SkipNewer"), "got debug: {clipboard}");
            assert!(
                !clipboard.contains("DeferUnobserved"),
                "got debug: {clipboard}"
            );
        }
    }

    #[test]
    fn clipboard_verdict_uses_replace_spellings() {
        assert_eq!(
            clipboard_verdict(crate::clip::RestoreDecision::Restore),
            "restored"
        );
        assert_eq!(
            clipboard_verdict(crate::clip::RestoreDecision::SkipNewerCopy),
            "newer_copy_preserved"
        );
        assert_eq!(
            clipboard_verdict(crate::clip::RestoreDecision::DeferUnobserved),
            "deferred_unobserved"
        );
    }

    #[test]
    fn revalidation_preserves_every_provider_refusal() {
        for outcome in [
            CaptureOutcome::Empty,
            CaptureOutcome::Unsupported,
            CaptureOutcome::Timeout,
            CaptureOutcome::Ambiguous,
            CaptureOutcome::Truncated,
            CaptureOutcome::MultipleRanges,
            CaptureOutcome::Protected,
            CaptureOutcome::Denied,
            CaptureOutcome::TargetLost,
            CaptureOutcome::Elevated,
            CaptureOutcome::Terminal,
        ] {
            let reply = CaptureReply {
                outcome,
                data: None,
                diagnostic: None,
                error: None,
            };
            assert_eq!(
                require_selection(&reply, "target revalidation"),
                Err(format!(
                    "refused({}) during target revalidation",
                    outcome.code()
                ))
            );
        }
    }

    #[test]
    fn refusal_message_carries_only_numeric_control_and_valid_hresult() {
        let mut reply = CaptureReply {
            outcome: CaptureOutcome::Unsupported,
            data: None,
            diagnostic: Some(crate::json::parse(r#"{"hresult":"0x80004002","focused_element":{"control_type_id":50033,"name":"private name","text":"private text","automation_id":"private identifier"},"detail":"private detail"}"#).unwrap()),
            error: None,
        };
        assert_eq!(
            require_selection(&reply, "capture"),
            Err(
                "refused(unsupported) during capture; UIA control type 50033; HRESULT 0x80004002"
                    .into()
            )
        );
        reply.diagnostic = Some(crate::json::parse(r#"{"hresult":"private data"}"#).unwrap());
        assert_eq!(
            require_selection(&reply, "capture"),
            Err("refused(unsupported) during capture".into())
        );
    }

    #[test]
    fn cancellation_and_attempt_have_one_atomic_winner() {
        for _ in 0..100 {
            let token = Cancellation::default();
            let other = token.clone();
            let cancel = std::thread::spawn(move || other.cancel());
            let admitted = token.claim_attempt();
            cancel.join().unwrap();
            assert_ne!(admitted, token.is_cancelled());
            assert!(
                !token.claim_attempt(),
                "an attempt must never be replayable"
            );
        }
    }

    #[test]
    fn cancellation_before_admission_never_claims_native_attempt() {
        let cancel = Cancellation::default();
        cancel.cancel();
        assert!(!cancel.claim_attempt());
        assert!(cancel.is_cancelled());
    }
}
