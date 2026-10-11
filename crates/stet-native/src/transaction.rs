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
    GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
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
}

pub struct NativeSession {
    sidecar: SidecarClient,
    epochs: Arc<crate::focus::Epochs>,
    focus: crate::focus::FocusPoller,
}
impl NativeSession {
    pub fn start(sidecar: PathBuf) -> Result<Self, String> {
        let config = SidecarConfig::resolve(Some(sidecar)).map_err(|e| e.to_string())?;
        let epochs = crate::focus::Epochs::new();
        let focus = crate::focus::start_poller(Arc::clone(&epochs))?;
        Ok(Self {
            sidecar: SidecarClient::start(config).map_err(|e| e.to_string())?,
            epochs,
            focus,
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
        let hwnd = unsafe { GetForegroundWindow() };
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
        if unsafe { GetForegroundWindow() } != hwnd || process_start(pid) != Some(start) {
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
        if unsafe { GetForegroundWindow() } != hwnd {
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
                clipboard: match s.restore {
                    crate::clip::RestoreDecision::Restore => "restored",
                    crate::clip::RestoreDecision::SkipNewerCopy => "newer_copy_preserved",
                    crate::clip::RestoreDecision::DeferUnobserved => "deferred_unobserved",
                }
                .into(),
                inserted_events: inserted,
                receipt: s.receipt,
            },
            Err(e) => Delivery {
                outcome: "attempted".into(),
                clipboard: format!("failed({})", e.code()),
                inserted_events: inserted,
                receipt: false,
            },
        };
        if let Some(resolution) = accounting {
            delivery.outcome = resolution.code();
            return delivery;
        }
        let deadline = Instant::now() + Duration::from_millis(1000);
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
                    .min(Duration::from_millis(50)),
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
            clipboard: format!("{:?}", s.restore),
            inserted_events: inserted,
            receipt: s.receipt,
        },
        Err(e) => Delivery {
            outcome: outcome.into(),
            clipboard: format!("failed({})", e.code()),
            inserted_events: inserted,
            receipt: false,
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
    let foreground = unsafe { GetForegroundWindow() };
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
