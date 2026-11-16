use crate::sidecar::{
    CaptureReply, SidecarClient, SidecarConfig, SidecarError, outcome_for_error_code,
};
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
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;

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

/// The final paste authorization: expiry cannot be extended by snapshot or UIA work.
fn admit_paste(
    cancel: &Cancellation,
    expires_at: Option<u64>,
    now_ms: u64,
) -> Result<(), &'static str> {
    if expires_at.is_some_and(|expires| now_ms > expires) {
        return Err("refused(undo_not_minted)");
    }
    if !cancel.claim_attempt() {
        return Err("cancelled");
    }
    Ok(())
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

    /// How this target's text was obtained (UIA or the clipboard fallback).
    pub fn capture_method(&self) -> CaptureMethod {
        self.token.capture_method
    }

    /// Non-content provenance summary for UI diagnostics (how and from what
    /// control signature the selection was captured).
    pub fn provenance_summary(&self) -> serde_json::Value {
        serde_json::json!({
            "method": self.token.capture_method.code(),
            "controlType": self.token.control_signature.control_type,
            "className": self.token.control_signature.class_name,
            "selectionUnits": self.token.selection_range.len_units(),
        })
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

/// The terminal verdict for a chord that did not insert every event.
///
/// `None` means the full four-event chord was inserted, which is still only
/// `attempted`: the document read-back has to prove anything more. A zero or
/// partial insertion settles immediately and never reaches the read-back, so
/// a target that accepted only part of the text can never be reported as a
/// complete replacement — even if its document later happens to look right.
fn short_chord_resolution(inserted: usize) -> Option<crate::state::Resolution> {
    crate::inject::resolution_for_insertion(crate::inject::expected_paste_event_count(), inserted)
}

/// The honest verdict for one settled paste's bounded read-back.
///
/// `matched` is only ever set from a complete document that carried the
/// expected replacement; `receipt` is a counted post-injection clipboard read.
/// A target that had not consumed the paste by the deadline is `uncertain`,
/// never `verified` — and matching text without a counted read is
/// `uncertain(no_receipt)`, because the read-back alone does not prove the
/// consumer took this publication. The same predicate decides whether an undo
/// grant may be minted.
fn readback_outcome(receipt: bool, seen_document: bool, matched: bool) -> &'static str {
    if matched {
        return if receipt {
            "verified"
        } else {
            "uncertain(no_receipt)"
        };
    }
    if seen_document {
        "uncertain(readback_mismatch)"
    } else {
        "uncertain(verify_unavailable)"
    }
}

/// Undo authority is bound to the observed POST-replacement document/range.
struct UndoGrant {
    token: crate::verify::UndoToken,
    target: CapturedTarget,
}

fn mint_undo(
    captured: &CapturedTarget,
    expected: &crate::verify::DocumentExpectation<'_>,
    observed: &str,
    now_ms: u64,
) -> Option<UndoGrant> {
    if !expected.matches(observed) {
        return None;
    }
    let live_text = expected.replacement_in(observed)?;
    let mut token = captured.token.clone();
    token.selection_range.end = token
        .selection_range
        .start
        .checked_add(i32::try_from(live_text.encode_utf16().count()).ok()?)?;
    token.original_text = live_text.to_owned();
    token.original_sha256 = crate::sha256::hex_digest_str(live_text);
    token.original_document_sha256 = crate::sha256::hex_digest_str(observed);
    token.captured_at_ms = now_ms;
    Some(UndoGrant {
        token: crate::verify::UndoToken::issue(true, captured.original(), now_ms)?,
        target: CapturedTarget {
            job: captured.job,
            token,
            document: observed.to_owned(),
            trigger: captured.trigger,
            consumed: false,
        },
    })
}

const CAPTURE_COPY_BUDGET_MS: u64 = 1_000;
const CAPTURE_COPY_POLL_MS: u64 = 25;

/// The clipboard side of §6's single fallback. Production uses the live
/// clipboard; a test-support script replaces every observation and action so
/// no test touches the real clipboard.
struct CaptureClipboard {
    scripted: Option<ScriptedClipboard>,
}

struct ScriptedClipboard {
    readiness: String,
    pre: Arc<crate::clip::Snapshot>,
    post: Option<Arc<crate::clip::Snapshot>>,
    inserted: usize,
    change_during_post: bool,
    newer_before_restore: bool,
    snapshots: usize,
    copied: bool,
}

impl CaptureClipboard {
    fn live() -> Self {
        Self { scripted: None }
    }

    #[cfg(feature = "test-support")]
    fn scripted(lines: &[&str]) -> Self {
        if lines.is_empty() {
            return Self { scripted: None };
        }
        let mut script = ScriptedClipboard {
            readiness: "snapshotted".to_string(),
            pre: Arc::new(crate::clip::Snapshot::empty(1)),
            post: None,
            inserted: 4,
            change_during_post: false,
            newer_before_restore: false,
            snapshots: 0,
            copied: false,
        };
        for line in lines {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "readiness" => script.readiness = value.to_string(),
                "pre" => script.pre = Arc::new(script_text_snapshot(1, value)),
                "copy" => script.post = Some(Arc::new(script_text_snapshot(2, value))),
                "inserted" => script.inserted = value.parse().unwrap_or(4),
                "change_during_post" => script.change_during_post = value == "true",
                "newer_before_restore" => script.newer_before_restore = value == "true",
                _ => {}
            }
        }
        Self {
            scripted: Some(script),
        }
    }

    #[cfg(feature = "test-support")]
    fn is_scripted(&self) -> bool {
        self.scripted.is_some()
    }

    fn snapshot(&mut self) -> Result<crate::clip::Snapshot, crate::clip::ClipError> {
        let Some(script) = self.scripted.as_mut() else {
            return crate::clip::live_snapshot();
        };
        match script.readiness.as_str() {
            "unsupported" => {
                return Err(crate::clip::ClipError::UnsupportedFormat {
                    format: 0,
                    name: "scripted".to_string(),
                });
            }
            "too_large" => {
                return Err(crate::clip::ClipError::SnapshotTooLarge { total: usize::MAX });
            }
            "unreadable" => {
                return Err(crate::clip::ClipError::Win32(
                    "scripted unreadable".to_string(),
                ));
            }
            _ => {}
        }
        let index = script.snapshots;
        script.snapshots += 1;
        if index == 0 {
            Ok((*script.pre).clone())
        } else {
            match &script.post {
                Some(post) if !script.change_during_post => Ok((**post).clone()),
                Some(post) => {
                    let mut changed = (**post).clone();
                    changed.seq = changed.seq.wrapping_add(1);
                    Ok(changed)
                }
                None => Err(crate::clip::ClipError::Win32(
                    "scripted copy snapshot missing".to_string(),
                )),
            }
        }
    }

    fn sequence(&self) -> u32 {
        match self.scripted.as_ref() {
            None => crate::clip::sequence_now(),
            Some(script) if !script.copied => script.pre.seq,
            Some(script) => script
                .post
                .as_ref()
                .map(|post| post.seq)
                .unwrap_or(script.pre.seq),
        }
    }

    fn send_copy(&mut self) -> usize {
        match self.scripted.as_mut() {
            None => crate::inject::live_send_copy_chord(),
            Some(script) => {
                script.copied = true;
                script.inserted
            }
        }
    }

    fn restore(
        &mut self,
        _pre: &Arc<crate::clip::Snapshot>,
        guard_seq: u32,
    ) -> Result<crate::clip::RestoreDecision, crate::clip::ClipError> {
        match self.scripted.as_ref() {
            None => crate::clip::live_restore_capture_guarded(_pre, guard_seq),
            Some(script) if script.newer_before_restore => {
                Ok(crate::clip::RestoreDecision::SkipNewerCopy)
            }
            Some(_) => Ok(crate::clip::RestoreDecision::Restore),
        }
    }
}

#[cfg(feature = "test-support")]
fn script_text_snapshot(seq: u32, text: &str) -> crate::clip::Snapshot {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.push(0);
    let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    crate::clip::Snapshot {
        seq,
        blobs: vec![crate::clip::FormatBlob {
            format: crate::clip::F_UNICODETEXT,
            name: "CF_UNICODETEXT".to_string(),
            bytes,
        }],
        empty: text.is_empty(),
        synthesised: Vec::new(),
    }
}

fn witnessed_slice(document: &str, range: crate::token::SelectionRange) -> Option<String> {
    let units: Vec<u16> = document.encode_utf16().collect();
    let start = usize::try_from(range.start).ok()?;
    let end = usize::try_from(range.end).ok()?;
    if start > end || end > units.len() {
        return None;
    }
    String::from_utf16(&units[start..end]).ok()
}

struct ValidatedCapture<'a> {
    data: &'a crate::sidecar::CaptureData,
    range: crate::token::SelectionRange,
    selection: std::borrow::Cow<'a, str>,
    document: &'a str,
}

fn validate_capture_data<'a>(
    data: Option<&'a crate::sidecar::CaptureData>,
    expected_pid: Option<u32>,
    copied: Option<&str>,
) -> Result<ValidatedCapture<'a>, String> {
    let data = data.ok_or("refused(ambiguous)")?;
    if data.is_password {
        return Err("refused(protected)".into());
    }
    if let Some(pid) = expected_pid
        && data.pid != pid
    {
        return Err("refused(target_mismatch)".into());
    }
    let range = data.single_range().ok_or("refused(multiple_ranges)")?;
    let selected_text = if copied.is_none() {
        Some(
            data.text
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or("refused(known_empty)")?,
        )
    } else {
        None
    };
    let document = data
        .document_text
        .as_deref()
        .filter(|_| data.document_complete)
        .ok_or("refused(unsupported)")?;
    let selection = match selected_text {
        Some(text) => std::borrow::Cow::Borrowed(text),
        None => {
            std::borrow::Cow::Owned(witnessed_slice(document, range).ok_or("refused(ambiguous)")?)
        }
    };
    if crate::verify::DocumentExpectation::new(document, range, &selection, &selection).is_none() {
        return Err("refused(ambiguous)".into());
    }
    if let Some(copied) = copied {
        if !crate::clip::paste_text_matches(&selection, copied) {
            return Err("refused(ambiguous)".into());
        }
        if data.element_runtime_id.is_empty() {
            return Err("refused(target_mismatch)".into());
        }
    }
    Ok(ValidatedCapture {
        data,
        range,
        selection,
        document,
    })
}

/// What a clipboard-captured token could still re-read about its target before injection.
enum FallbackSource {
    /// The provider answered: range, selection, document and control identity were compared.
    ReadBack,
    /// The control answers no text pattern at all. Only the window and the process could be
    /// read; the range, the selection and the document are carried from the capture. The
    /// `focused_identity` comparison is present only when UIA identity existed at capture.
    WindowOnly {
        focused_identity: Option<(bool, bool)>,
    },
}

fn target_check(token: &TargetToken, observed: &LiveObservation) -> serde_json::Value {
    serde_json::json!({"phase":"before_paste",
        "window_exists":observed.window_exists,
        "process_alive":observed.process_alive,
        "process_lifetime_matches":observed.pid_start_time == Some(token.pid_start_time),
        "foreground_window_matches":observed.foreground_hwnd == token.hwnd,
        "foreground_process_matches":observed.foreground_pid == token.pid,
        "control_signature_matches":observed.focused_control.as_ref() == Some(&token.control_signature),
        "runtime_identity_matches":observed.element_runtime_id.as_deref() == Some(token.element_runtime_id.as_slice()),
        "selection_range_matches":observed.selection_range == Some(token.selection_range),
        "selected_text_matches":observed.live_text.as_deref() == Some(token.original_text.as_str()),
        "document_matches":observed.live_document_sha256.as_deref() == Some(token.original_document_sha256.as_str())})
}

pub struct NativeSession {
    replacement_check: serde_json::Value,
    sidecar: SidecarClient,
    epochs: Arc<crate::focus::Epochs>,
    focus: crate::focus::FocusPoller,
    undo: Option<UndoGrant>,
    platform: crate::seam::Platform,
    capture_clipboard: CaptureClipboard,
    /// The capture-side clipboard verdict (`untouched` until a fallback runs).
    capture_verdict: String,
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
            replacement_check: serde_json::Value::Null,
            sidecar: SidecarClient::start(config).map_err(|e| e.to_string())?,
            epochs,
            focus,
            undo: None,
            platform: crate::seam::Platform::default(),
            capture_clipboard: CaptureClipboard::live(),
            capture_verdict: "untouched".to_string(),
        })
    }

    #[cfg(feature = "test-support")]
    pub fn start_for_test(
        config: SidecarConfig,
        window: std::sync::Arc<std::sync::Mutex<crate::seam::TestWindow>>,
    ) -> Result<Self, String> {
        Self::start_for_test_with_clipboard(config, window, &[])
    }

    /// A simulated session with an explicit capture-clipboard script. The
    /// script is `key=value` lines (`readiness`, `pre`, `copy`, `inserted`,
    /// `change_during_post`, `newer_before_restore`); without one the fallback
    /// refuses instead of touching the real clipboard.
    #[cfg(feature = "test-support")]
    pub fn start_for_test_with_clipboard(
        config: SidecarConfig,
        window: std::sync::Arc<std::sync::Mutex<crate::seam::TestWindow>>,
        script: &[&str],
    ) -> Result<Self, String> {
        let mut session = Self::start_with_config(config)?;
        session.platform.fixture = Some(window);
        session.capture_clipboard = CaptureClipboard::scripted(script);
        Ok(session)
    }

    /// Seed a verified post-state only in an explicitly simulated session, so
    /// integration tests can drive undo up to its disabled injection boundary.
    #[cfg(feature = "test-support")]
    pub fn seed_verified_undo_for_test(
        &mut self,
        original: &str,
    ) -> Result<CapturedTarget, String> {
        if !self.platform.simulated() {
            return Err("requires a simulated session".into());
        }
        let post = self.capture(1, 0x78)?;
        let reverse = crate::verify::DocumentExpectation::new(
            &post.document,
            post.token.selection_range,
            post.original(),
            original,
        )
        .ok_or("invalid fixture")?;
        let pre_document = reverse.expected_document();
        let mut token = post.token.clone();
        token.selection_range.end = token.selection_range.start
            + i32::try_from(original.encode_utf16().count()).map_err(|e| e.to_string())?;
        token.original_text = original.into();
        token.original_sha256 = crate::sha256::hex_digest_str(original);
        token.original_document_sha256 = crate::sha256::hex_digest_str(&pre_document);
        let pre = CapturedTarget {
            job: post.job,
            token,
            document: pre_document,
            trigger: post.trigger,
            consumed: true,
        };
        let expected = crate::verify::DocumentExpectation::new(
            &pre.document,
            pre.token.selection_range,
            pre.original(),
            post.original(),
        )
        .ok_or("invalid fixture")?;
        self.undo = mint_undo(&pre, &expected, &post.document, crate::clip::now_ms());
        if self.undo.is_none() {
            return Err("post-state did not verify".into());
        }
        Ok(pre)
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
        let hwnd = self.platform.foreground();
        if hwnd.is_invalid() {
            return Err("refused(target_lost)".into());
        }
        let pid = self.platform.pid(hwnd);
        if pid == std::process::id() {
            return Err(
                "refused(own_window): Select text in your editor and press F9 there.".into(),
            );
        }
        let start = self
            .platform
            .process_start(pid)
            .ok_or("refused(target_lost)")?;
        self.await_key_release(trigger)?;
        if self.platform.foreground() != hwnd || self.platform.process_start(pid) != Some(start) {
            return Err("refused(target_lost)".into());
        }
        let mut checks = 0;
        let capture = loop {
            checks += 1;
            let reply = self
                .sidecar
                .capture(hwnd.0 as usize as u64, pid, 1000)
                .map_err(|e| e.to_string())?;
            if reply.outcome == CaptureOutcome::Unsupported {
                return self.capture_via_clipboard(
                    job,
                    trigger,
                    hwnd,
                    pid,
                    start,
                    focus_epoch,
                    input_epoch,
                    &reply,
                );
            }
            require_selection(&reply, "capture")?;
            let validated = validate_capture_data(reply.data.as_ref(), None, None)?;
            let token = TargetToken::new(
                pid,
                start,
                hwnd.0 as usize as u64,
                validated.data.element_runtime_id.clone(),
                validated.data.control_signature(),
                validated.range,
                validated.selection.into_owned(),
                validated.document,
                CaptureMethod::Uia,
                focus_epoch,
                input_epoch,
                crate::clip::now_ms(),
            );
            let capture = CapturedTarget {
                job,
                token,
                document: validated.document.into(),
                trigger,
                consumed: false,
            };
            let observation = self.observe(&capture)?;
            match crate::token::verify_before_injection(&capture.token, &observation) {
                Ok(()) => break capture,
                Err(crate::token::PreInjectionRefusal::TargetMismatch)
                    if !self.platform.simulated()
                        && crate::token::retry_allowed(checks)
                        && self.platform.foreground() == hwnd
                        && self.platform.process_start(pid) == Some(start)
                        && self.epochs.focus() == focus_epoch
                        && self.epochs.input() == input_epoch =>
                {
                    let backoff_ms = (checks as u64) * 15 + 10;
                    std::thread::sleep(Duration::from_millis(backoff_ms));
                }
                Err(e) => return Err(format!("refused({})", e.reason_code())),
            }
        };
        self.undo = None;
        Ok(capture)
    }

    /// §6's single clipboard fallback, entered only on a UIA `unsupported`.
    /// Every step is fail-closed: one snapshot, one Ctrl+C, one post-copy
    /// snapshot, one independent witness; the copied text is never authority.
    #[allow(clippy::too_many_arguments)]
    fn capture_via_clipboard(
        &mut self,
        job: u64,
        trigger: u32,
        hwnd: HWND,
        pid: u32,
        start: u64,
        focus_epoch: u64,
        input_epoch: u64,
        reply: &CaptureReply,
    ) -> Result<CapturedTarget, String> {
        let protected = reply
            .diagnostic
            .as_ref()
            .and_then(|diagnostic| {
                let focused = diagnostic.get("focused_element").unwrap_or(diagnostic);
                focused
                    .get("is_password")
                    .and_then(crate::json::Json::as_bool)
            })
            .unwrap_or(false);
        #[cfg(feature = "test-support")]
        if self.platform.simulated() && !self.capture_clipboard.is_scripted() {
            // A simulated session must never fall through to the live clipboard.
            return Err("refused(unsupported)".into());
        }
        let snapshot = self.capture_clipboard.snapshot();
        let (pre, readiness) = match snapshot {
            Ok(snapshot) => (
                Some(Arc::new(snapshot)),
                crate::state::ClipboardSnapshotReadiness::Snapshotted,
            ),
            Err(error) => {
                use crate::clip::ClipError;
                let readiness = match error {
                    ClipError::UnsupportedFormat { .. } => {
                        crate::state::ClipboardSnapshotReadiness::UnsupportedFormat
                    }
                    ClipError::SnapshotTooLarge { .. } => {
                        crate::state::ClipboardSnapshotReadiness::TooLarge
                    }
                    _ => crate::state::ClipboardSnapshotReadiness::Unreadable,
                };
                (None, readiness)
            }
        };
        let facts = crate::state::ClipboardFallbackFacts {
            outcome: CaptureOutcome::Unsupported,
            protected_field: protected,
            // `unsupported` is emitted only after the child's terminal and
            // integrity preflight, which report those as their own outcomes.
            target_integrity: crate::state::TargetIntegrity::SameOrLower,
            terminal_window: false,
            clipboard: readiness,
        };
        let method = match crate::state::decide_clipboard_fallback(facts) {
            crate::state::ClipboardFallbackDecision::Permitted(method) => method,
            crate::state::ClipboardFallbackDecision::Refused(reason) => {
                return Err(format!("refused({})", reason.code()));
            }
            crate::state::ClipboardFallbackDecision::NotNeeded => {
                return Err("refused(unsupported)".into());
            }
        };
        let pre = pre.ok_or("refused(unsupported_clipboard_format)")?;
        if self.platform.foreground() != hwnd || self.platform.process_start(pid) != Some(start) {
            return Err("refused(target_lost)".into());
        }
        self.await_key_release(trigger)?;
        let inserted = self.capture_clipboard.send_copy();
        if let Some(resolution) = crate::inject::resolution_for_insertion(
            crate::inject::expected_copy_event_count(),
            inserted,
        ) {
            // A partial chord can still have copied; settle only while the
            // clipboard is untouched, never over a newer copy.
            self.settle_capture_restore(&pre, pre.seq);
            return Err(resolution.code());
        }
        let deadline = Instant::now() + Duration::from_millis(CAPTURE_COPY_BUDGET_MS);
        let copy_seq = loop {
            let now = self.capture_clipboard.sequence();
            if now != pre.seq {
                break now;
            }
            if Instant::now() >= deadline {
                self.settle_capture_restore(&pre, pre.seq);
                return Err("refused(timeout)".into());
            }
            std::thread::sleep(Duration::from_millis(CAPTURE_COPY_POLL_MS));
        };
        let post = match self.capture_clipboard.snapshot() {
            Ok(post) => post,
            Err(error) => {
                self.settle_capture_restore(&pre, copy_seq);
                return Err(format!("refused({})", error.code()));
            }
        };
        let copied = match crate::clip::unicode_text(&post) {
            Ok(Some(text)) if !text.is_empty() => text,
            Ok(Some(_)) => {
                self.settle_capture_restore(&pre, copy_seq);
                return Err("refused(known_empty)".into());
            }
            _ => {
                self.settle_capture_restore(&pre, copy_seq);
                return Err("refused(unsupported_clipboard_format)".into());
            }
        };
        let witness = self.sidecar.witness(hwnd.0 as usize as u64, pid, 1000);
        self.settle_capture_restore(&pre, copy_seq);
        // The snapshot's own sequence must be the one this copy produced;
        // an external copy in between makes attribution ambiguous.
        if post.seq != copy_seq {
            return Err("refused(ambiguous)".into());
        }
        let witness = match witness {
            Ok(witness) => witness,
            Err(error) => return Err(format!("refused({})", error.code())),
        };
        if witness.outcome != CaptureOutcome::Selected
            && witness.outcome != CaptureOutcome::Unsupported
        {
            return Err(format!("refused({})", witness.outcome.code()));
        }
        let (element_runtime_id, control_signature, range, slice, document) = if witness.outcome
            == CaptureOutcome::Selected
            && witness
                .data
                .as_ref()
                .is_some_and(|d| d.document_complete && d.document_text.is_some())
        {
            // `data.hwnd` is `CurrentNativeWindowHandle().unwrap_or(0)`, which is 0
            // for windowless UIA elements (Chromium, Electron, WebView2, WPF) and a
            // child HWND for nested Win32 controls. `resolve_capture_element` in the
            // sidecar has already verified that the focused element belongs to `pid`
            // and is a descendant of `hwnd`; matching `pid` here keeps the fallback
            // aligned with the primary UIA path while Binding the token to `hwnd`.
            let validated = validate_capture_data(witness.data.as_ref(), Some(pid), Some(&copied))?;
            (
                validated.data.element_runtime_id.clone(),
                validated.data.control_signature(),
                validated.range,
                validated.selection.into_owned(),
                validated.document.to_string(),
            )
        } else if witness.outcome == CaptureOutcome::Unsupported
            || witness
                .data
                .as_ref()
                .is_none_or(|d| !d.document_complete || d.document_text.is_none())
        {
            if let Some(data) = &witness.data {
                if data.is_password {
                    return Err("refused(protected)".into());
                }
                if data.pid != pid {
                    return Err("refused(target_mismatch)".into());
                }
            }
            let range = crate::token::SelectionRange::new(0, copied.encode_utf16().count() as i32);
            let runtime_id = witness
                .data
                .as_ref()
                .filter(|d| !d.element_runtime_id.is_empty())
                .map(|d| d.element_runtime_id.clone())
                .unwrap_or_else(|| vec![hwnd.0 as usize as i32]);
            let signature = witness
                .data
                .as_ref()
                .map(|d| d.control_signature())
                .unwrap_or_else(|| {
                    crate::token::ControlSignature::new(
                        "NonUia".to_string(),
                        "Window".to_string(),
                        String::new(),
                    )
                });
            (runtime_id, signature, range, copied.clone(), copied.clone())
        } else {
            return Err(format!("refused({})", witness.outcome.code()));
        };
        if self.platform.foreground() != hwnd || self.platform.process_start(pid) != Some(start) {
            return Err("refused(target_lost)".into());
        }
        if element_runtime_id.is_empty() {
            return Err("refused(target_mismatch)".into());
        }
        let token = TargetToken::new(
            pid,
            start,
            hwnd.0 as usize as u64,
            element_runtime_id,
            control_signature,
            range,
            &slice,
            &document,
            method,
            focus_epoch,
            input_epoch,
            crate::clip::now_ms(),
        );
        let capture = CapturedTarget {
            job,
            token,
            document,
            trigger,
            consumed: false,
        };
        let mut checks = 0;
        loop {
            checks += 1;
            match self.observe(&capture) {
                Ok(observation) => {
                    match crate::token::verify_before_injection(&capture.token, &observation) {
                        Ok(()) => break,
                        Err(e) => return Err(format!("refused({})", e.reason_code())),
                    }
                }
                Err(e)
                    if !self.platform.simulated()
                        && crate::token::retry_allowed(checks)
                        && e == "refused(target_mismatch)"
                        && self.platform.foreground() == hwnd
                        && self.platform.process_start(pid) == Some(start) =>
                {
                    let backoff_ms = (checks as u64) * 15 + 10;
                    std::thread::sleep(Duration::from_millis(backoff_ms));
                }
                Err(e) => return Err(e),
            }
        }
        self.undo = None;
        Ok(capture)
    }

    fn settle_capture_restore(&mut self, pre: &Arc<crate::clip::Snapshot>, guard_seq: u32) {
        self.capture_verdict = match self.capture_clipboard.restore(pre, guard_seq) {
            Ok(decision) => clipboard_verdict(decision),
            Err(_) => "failed(restore_failed); original retained in memory".to_string(),
        };
    }

    /// The capture-side clipboard verdict of the last fallback attempt.
    pub fn capture_clipboard_verdict(&self) -> &str {
        &self.capture_verdict
    }

    fn observe(&mut self, captured: &CapturedTarget) -> Result<LiveObservation, String> {
        if captured.token.capture_method.is_fallback() {
            return self.observe_fallback(captured);
        }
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
        self.refresh(t, captured.trigger, &mut o);
        self.replacement_check = target_check(t, &o);
        Ok(o)
    }

    /// Revalidation for a clipboard-captured token: the independent
    /// `read_range` and focused identity must still agree with the token. The
    /// clipboard is not consulted again, and `verify_before_injection` remains
    /// unchanged.
    fn observe_fallback(&mut self, captured: &CapturedTarget) -> Result<LiveObservation, String> {
        let t = &captured.token;
        let read = self.sidecar.read_range(
            t.hwnd,
            t.pid,
            t.selection_range,
            1000,
            Some(&t.original_sha256),
        );
        let (document, live_text, element_runtime_id, control_signature, source) = match read {
            Ok(read) if read.document_complete && read.document_text.is_some() => {
                let doc = read
                    .document_text
                    .as_deref()
                    .ok_or("refused(ambiguous)")?
                    .to_string();
                self.replacement_check = serde_json::json!({"phase":"fallback_range",
                        "selected_text_matches":read.text.as_deref() == Some(t.original_text.as_str()),
                        "runtime_identity_matches":read.element_runtime_id == t.element_runtime_id,
                        "control_signature_matches":read.control_signature.as_ref() == Some(&t.control_signature)});
                if read.text.as_deref() != Some(t.original_text.as_str())
                    || read.element_runtime_id != t.element_runtime_id
                    || read.control_signature.as_ref() != Some(&t.control_signature)
                {
                    return Err("refused(target_mismatch)".into());
                }
                let identity = self
                    .sidecar
                    .focused_signature(t.hwnd, t.pid, 1000)
                    .ok_or("refused(target_mismatch)")?;
                self.replacement_check["phase"] = "fallback_focus".into();
                self.replacement_check["focused_runtime_identity_matches"] =
                    (identity.element_runtime_id == t.element_runtime_id).into();
                self.replacement_check["focused_control_signature_matches"] =
                    (identity.signature == t.control_signature).into();
                if identity.element_runtime_id != t.element_runtime_id
                    || identity.signature != t.control_signature
                {
                    return Err("refused(target_mismatch)".into());
                }
                (
                    doc,
                    read.text,
                    identity.element_runtime_id,
                    identity.signature,
                    FallbackSource::ReadBack,
                )
            }
            Ok(_) => {
                return Err("refused(ambiguous)".into());
            }
            Err(SidecarError::Remote { code, detail }) => match outcome_for_error_code(&code) {
                Some(CaptureOutcome::Unsupported) => {
                    let hwnd = HWND(t.hwnd as usize as *mut core::ffi::c_void);
                    let foreground_matches = self.platform.foreground() == hwnd;
                    let process_lifetime_matches =
                        self.platform.process_start(t.pid) == Some(t.pid_start_time);
                    let record_mismatch =
                        |this: &mut Self, runtime_ok: Option<bool>, sig_ok: Option<bool>| {
                            let mut check = serde_json::json!({
                                "phase": "fallback_non_uia",
                                "foreground_window_matches": foreground_matches,
                                "process_lifetime_matches": process_lifetime_matches,
                                "selection_reread": false,
                                "document_reread": false,
                                "content_carried_from_capture": true,
                                "admitted_on_window_only": false,
                            });
                            if let Some(ok) = runtime_ok {
                                check["focused_runtime_identity_matches"] = ok.into();
                            }
                            if let Some(ok) = sig_ok {
                                check["focused_control_signature_matches"] = ok.into();
                            }
                            this.replacement_check = check;
                        };
                    if !foreground_matches || !process_lifetime_matches {
                        record_mismatch(self, None, None);
                        return Err("refused(target_mismatch)".into());
                    }
                    // Re-verify focused control identity when UIA identity was captured alongside
                    // Unsupported TextPattern. Pure NonUia/Window fallback tokens have no prior
                    // UIA identity to match against (real UIA hosts may still report a root/widget
                    // element for focused_signature), so they rely on foreground + pid start checks.
                    let had_uia_identity = t.control_signature
                        != crate::token::ControlSignature::new("NonUia", "Window", "");
                    let mut focused_identity = None;
                    if had_uia_identity {
                        let Some(identity) = self.sidecar.focused_signature(t.hwnd, t.pid, 1000)
                        else {
                            record_mismatch(self, Some(false), Some(false));
                            return Err("refused(target_mismatch)".into());
                        };
                        let runtime_ok = identity.element_runtime_id == t.element_runtime_id;
                        let sig_ok = identity.signature == t.control_signature;
                        focused_identity = Some((runtime_ok, sig_ok));
                        if !runtime_ok || !sig_ok {
                            record_mismatch(self, Some(runtime_ok), Some(sig_ok));
                            return Err("refused(target_mismatch)".into());
                        }
                    }
                    (
                        captured.document.clone(),
                        Some(t.original_text.clone()),
                        t.element_runtime_id.clone(),
                        t.control_signature.clone(),
                        FallbackSource::WindowOnly { focused_identity },
                    )
                }
                Some(outcome) => return Err(format!("refused({})", outcome.code())),
                None => return Err(SidecarError::Remote { code, detail }.to_string()),
            },
            Err(err) => return Err(err.to_string()),
        };
        let mut observation = LiveObservation::unknown();
        observation.selection_range = Some(t.selection_range);
        observation.live_document_sha256 = Some(crate::sha256::hex_digest_str(&document));
        observation.focused_control = Some(control_signature);
        observation.element_runtime_id = Some(element_runtime_id);
        observation.live_text = live_text;
        self.refresh(t, captured.trigger, &mut observation);
        // Only a control that answered the provider records a full comparison. A window-only
        // control cannot report its range, selection or document, so the values the injection
        // gate compares against are the captured ones; record that instead of presenting them
        // as freshly observed matches.
        self.replacement_check = match source {
            FallbackSource::ReadBack => target_check(t, &observation),
            FallbackSource::WindowOnly { focused_identity } => {
                let mut check = serde_json::json!({
                    "phase": "fallback_non_uia",
                    "window_exists": observation.window_exists,
                    "process_alive": observation.process_alive,
                    "process_lifetime_matches": observation.pid_start_time == Some(t.pid_start_time),
                    "foreground_window_matches": observation.foreground_hwnd == t.hwnd,
                    "foreground_process_matches": observation.foreground_pid == t.pid,
                    "selection_reread": false,
                    "document_reread": false,
                    "content_carried_from_capture": true,
                    "admitted_on_window_only": true,
                });
                if let Some((runtime_ok, signature_ok)) = focused_identity {
                    check["focused_runtime_identity_matches"] = runtime_ok.into();
                    check["focused_control_signature_matches"] = signature_ok.into();
                }
                check
            }
        };
        Ok(observation)
    }

    /// Content-free comparison facts; never includes either editor's text or identity values.
    pub fn replacement_check(&self) -> serde_json::Value {
        self.replacement_check.clone()
    }

    /// Consumes authority even on refusal. No retry can replay an uncertain edit.
    pub fn replace(
        &mut self,
        captured: &mut CapturedTarget,
        job: u64,
        corrected: &str,
        cancel: &Cancellation,
    ) -> Delivery {
        self.replace_authorized(captured, job, corrected, cancel, true, None)
    }

    fn replace_authorized(
        &mut self,
        captured: &mut CapturedTarget,
        job: u64,
        corrected: &str,
        cancel: &Cancellation,
        restore_focus: bool,
        undo_expires_at: Option<u64>,
    ) -> Delivery {
        self.replacement_check = serde_json::Value::Null;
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
        if let Err(e) = self.await_key_release(captured.trigger) {
            return stopped(&e);
        }
        let hwnd = HWND(t.hwnd as usize as *mut core::ffi::c_void);
        if restore_focus && self.platform.foreground() != hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        let mut checks = 0;
        loop {
            checks += 1;
            if cancel.is_cancelled() {
                return stopped("cancelled");
            }
            let observation = match self.observe(captured) {
                Ok(o) => o,
                Err(e)
                    if !self.platform.simulated()
                        && crate::token::retry_allowed(checks)
                        && e == "refused(target_mismatch)" =>
                {
                    std::thread::sleep(Duration::from_millis(25));
                    continue;
                }
                Err(e) => return stopped(&e),
            };
            match crate::token::verify_before_injection(&captured.token, &observation) {
                Ok(()) => break,
                Err(
                    crate::token::PreInjectionRefusal::TargetMismatch
                    | crate::token::PreInjectionRefusal::FocusLost,
                ) if !self.platform.simulated() && crate::token::retry_allowed(checks) => {
                    if restore_focus && self.platform.foreground() != hwnd {
                        unsafe {
                            let _ = SetForegroundWindow(hwnd);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return stopped(&format!("refused({})", e.reason_code())),
            }
        }
        if cancel.is_cancelled() {
            return stopped("cancelled");
        }
        if self.platform.simulated() {
            return stopped("refused(test_injection_disabled)");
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
                self.refresh(t, captured.trigger, &mut final_observation);
                if let Err(e) = crate::token::verify_before_injection(t, &final_observation) {
                    refusal = format!("refused({})", e.reason_code());
                    return false;
                }
                match admit_paste(cancel, undo_expires_at, crate::clip::now_ms()) {
                    Ok(()) => true,
                    Err(reason) => {
                        refusal = reason.into();
                        false
                    }
                }
            },
            crate::inject::live_send_paste_chord,
        );
        let inserted = match insertion {
            Ok(Some(n)) => n,
            Ok(None) => return settle(&mut paste, &refusal, 0),
            Err(e) => return settle(&mut paste, &format!("refused({})", e.code()), 0),
        };
        let accounting = short_chord_resolution(inserted);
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
                receipt: paste.receipt_observed(),
                undo_available: false,
                undo_copy_original: false,
            },
        };
        if let Some(resolution) = accounting {
            delivery.outcome = resolution.code();
            return delivery;
        }
        // Start the bounded verification budget after clipboard settlement.
        let deadline = Instant::now() + Duration::from_millis(crate::clip::READBACK_BUDGET_MS);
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
                    delivery.outcome = readback_outcome(delivery.receipt, true, true).into();
                    if delivery.outcome == "verified" && delivery.clipboard == "deferred_unobserved"
                    {
                        // A quiet render alone cannot prove consumption. Only
                        // restore after the exact target document is observed;
                        // errors remain separate from verified native delivery.
                        delivery.clipboard = match crate::clip::restore_retained_recovery() {
                            Ok(restored) => clipboard_verdict(restored),
                            Err(error) => format!("failed({})", error.code()),
                        };
                    }
                    // A grant exists only for the proven replacement, and the
                    // session holds exactly one: a second mint replaces it.
                    if delivery.outcome == "verified"
                        && let Some(grant) =
                            mint_undo(captured, &expected, &document, crate::clip::now_ms())
                    {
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
        delivery.outcome = readback_outcome(delivery.receipt, seen_document, false).into();
        delivery
    }

    pub fn clear_undo(&mut self) {
        self.undo = None;
    }

    pub fn undo_available(&self) -> bool {
        self.undo
            .as_ref()
            .is_some_and(|grant| grant.token.is_live(crate::clip::now_ms()))
    }
    pub fn undo_expires_at_ms(&self) -> Option<u64> {
        self.undo
            .as_ref()
            .filter(|g| g.token.is_live(crate::clip::now_ms()))
            .map(|g| g.token.expires_at_ms())
    }

    /// Consume the verified grant once, observe its range, select only that
    /// digest-bound range, then run the usual one-attempt replacement path.
    pub fn undo(&mut self, captured: &CapturedTarget, cancellation: &Cancellation) -> Delivery {
        let stopped = |outcome: &str| Delivery {
            outcome: outcome.into(),
            clipboard: "untouched".into(),
            inserted_events: 0,
            receipt: false,
            undo_available: false,
            undo_copy_original: true,
        };
        let Some(mut grant) = self.undo.take() else {
            return stopped("refused(undo_not_minted)");
        };
        if grant.target.job != captured.job || !grant.token.is_live(crate::clip::now_ms()) {
            return stopped("refused(undo_not_minted)");
        }
        if cancellation.is_cancelled() {
            return stopped("cancelled");
        }
        let t = &grant.target.token;
        if let Err(e) = self.await_key_release(grant.target.trigger) {
            return stopped(&e);
        }
        let hwnd = HWND(t.hwnd as usize as *mut core::ffi::c_void);
        if self.platform.foreground() != hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        let read = match self
            .sidecar
            .read_range(t.hwnd, t.pid, t.selection_range, 1000, None)
        {
            Ok(read) => read,
            Err(e) => return stopped(&format!("refused({})", e.code())),
        };
        if !read.document_complete
            || read.document_text.as_deref() != Some(&grant.target.document)
            || read.text.as_deref() != Some(&t.original_text)
            || read.element_runtime_id != t.element_runtime_id
            || read.control_signature.as_ref() != Some(&t.control_signature)
        {
            return stopped("refused(undo_stale_original)");
        }
        // This first check validates the explicit range read, before any selection
        // change. The second uses the actual UIA selection after select_range.
        let mut observed = LiveObservation::unknown();
        observed.selection_range = Some(t.selection_range);
        observed.live_text = read.text;
        observed.live_document_sha256 = read
            .document_text
            .as_deref()
            .map(crate::sha256::hex_digest_str);
        observed.element_runtime_id = Some(read.element_runtime_id);
        observed.focused_control = read.control_signature;
        self.refresh(t, grant.target.trigger, &mut observed);
        if let Err(e) = crate::token::verify_before_injection(t, &observed) {
            return stopped(&format!("refused({})", e.reason_code()));
        }
        if cancellation.is_cancelled() {
            return stopped("cancelled");
        }
        match self.sidecar.select_range(t, 1000) {
            Ok(reply) => {
                if let Err(e) = require_selection(&reply, "undo range") {
                    return stopped(&e);
                }
            }
            Err(e) => return stopped(&format!("refused({})", e.code())),
        }
        let observation = match self.observe(&grant.target) {
            Ok(o) => o,
            Err(e) => return stopped(&e),
        };
        if let Err(e) = crate::token::verify_before_injection(t, &observation) {
            return stopped(&format!("refused({})", e.reason_code()));
        }
        let Some(original) = grant.token.consume(
            observation.live_text.as_deref().unwrap_or_default(),
            &t.original_text,
            crate::clip::now_ms(),
        ) else {
            return stopped("refused(undo_not_minted)");
        };
        let job = grant.target.job;
        // Focus was restored once above. A later foreground change must refuse,
        // and expiry is checked again at the final paste-admission boundary.
        let mut delivery = self.replace_authorized(
            &mut grant.target,
            job,
            &original,
            cancellation,
            false,
            Some(grant.token.expires_at_ms()),
        );
        // Undo is single-use, never a redo grant.
        self.undo = None;
        delivery.undo_available = false;
        delivery.undo_copy_original = delivery.outcome != "verified";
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
            receipt: paste.receipt_observed(),
            undo_available: false,
            undo_copy_original: false,
        },
    }
}
pub(crate) fn process_start(pid: u32) -> Option<u64> {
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
    keys_with(trigger, |vk| unsafe { GetAsyncKeyState(vk as i32) } < 0)
}
fn keys_with(trigger: u32, mut is_down: impl FnMut(u32) -> bool) -> Vec<WatchedKey> {
    [
        (trigger, WatchedKey::Trigger),
        (0x10, WatchedKey::Shift),
        (0x11, WatchedKey::Control),
        (0x12, WatchedKey::Alt),
        (0x0d, WatchedKey::Enter),
        (0x5b, WatchedKey::LeftWindows),
        (0x5c, WatchedKey::RightWindows),
    ]
    .into_iter()
    .filter_map(|(vk, key)| is_down(vk).then_some(key))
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
impl NativeSession {
    /// A simulated session is a scripted window/clipboard transaction; reading the
    /// developer's physical keyboard there would turn any held modifier into a spurious
    /// `keys_held` refusal. The live path keeps the observation and its bounded wait.
    fn observed_keys(&self, trigger: u32) -> Vec<WatchedKey> {
        if self.platform.simulated() {
            Vec::new()
        } else {
            keys(trigger)
        }
    }
    fn await_key_release(&self, trigger: u32) -> Result<(), String> {
        if self.platform.simulated() {
            Ok(())
        } else {
            wait_release(trigger)
        }
    }
    fn refresh(&self, t: &TargetToken, trigger: u32, o: &mut LiveObservation) {
        o.keys_down = self.observed_keys(trigger);
        let foreground = self.platform.foreground();
        o.window_exists = self.platform.exists(t.hwnd);
        o.pid_start_time = self.platform.process_start(t.pid);
        o.process_alive = o.pid_start_time.is_some();
        o.foreground_hwnd = foreground.0 as usize as u64;
        o.foreground_pid = self.platform.pid(foreground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_check_distinguishes_identity_failures_without_exposing_text() {
        let token = TargetToken::new(
            42,
            100,
            123,
            vec![1, 2],
            crate::token::ControlSignature::new("Edit", "Edit", "main"),
            crate::token::SelectionRange::new(0, 7),
            "private",
            "private document",
            CaptureMethod::Uia,
            0,
            0,
            0,
        );
        let mut observed = LiveObservation::unknown();
        observed.focused_control = Some(token.control_signature.clone());
        observed.element_runtime_id = Some(vec![1, 3]);
        observed.live_text = Some(token.original_text.clone());
        let check = target_check(&token, &observed);
        assert_eq!(check["control_signature_matches"], true);
        assert_eq!(check["runtime_identity_matches"], false);
        assert_eq!(check["selected_text_matches"], true);
        assert!(!check.to_string().contains("private"));
        assert_eq!(
            crate::token::verify_before_injection(&token, &observed)
                .unwrap_err()
                .reason_code(),
            "target_lost"
        );
    }

    #[test]
    fn windows_keys_block_injection_and_reach_the_release_deadline() {
        let down = keys_with(0x78, |vk| matches!(vk, 0x5b | 0x5c));
        assert_eq!(down.len(), 2);
        assert!(matches!(
            crate::token::ReleaseWait::new().verdict(&down, 500),
            crate::token::KeyWaitVerdict::KeysHeld(_)
        ));
    }

    #[test]
    fn paste_admission_checks_undo_expiry_before_consuming_the_attempt() {
        let cancel = Cancellation::default();
        assert_eq!(
            admit_paste(&cancel, Some(100), 101),
            Err("refused(undo_not_minted)")
        );
        assert_eq!(cancel.0.load(Ordering::SeqCst), 0);
        assert_eq!(admit_paste(&cancel, Some(100), 100), Ok(()));
        assert_eq!(admit_paste(&cancel, None, 100), Err("cancelled"));
    }

    #[test]
    fn a_paste_consumed_after_the_readback_window_is_uncertain_never_verified() {
        // The target had not pasted by the deadline: the live document was
        // readable but did not carry the replacement.
        assert_eq!(
            readback_outcome(false, true, false),
            "uncertain(readback_mismatch)"
        );
        // The provider went away before the deadline.
        assert_eq!(
            readback_outcome(false, false, false),
            "uncertain(verify_unavailable)"
        );
        // Only a full chord, a counted post-injection read and a matching
        // document reach verified.
        assert_eq!(readback_outcome(true, true, true), "verified");
        // Matching text with no counted read is not proof the consumer took
        // this publication.
        assert_eq!(readback_outcome(false, true, true), "uncertain(no_receipt)");
    }

    #[test]
    fn a_short_chord_is_never_a_complete_replacement() {
        // Zero inserted events is a failure, not an empty edit.
        assert_eq!(
            short_chord_resolution(0).map(|resolution| resolution.code()),
            Some("failed(no_input_events)".to_string())
        );
        // A target that accepted only part of the chord may be partially
        // edited: the verdict is uncertain and the bounded read-back is never
        // reached, so matching document text cannot promote it to verified.
        for inserted in 1..4 {
            assert_eq!(
                short_chord_resolution(inserted).map(|resolution| resolution.code()),
                Some("uncertain(partial_input)".to_string())
            );
        }
        // Only the full four-event chord proceeds to document verification,
        // which is still only attempted until the read-back proves it.
        assert_eq!(short_chord_resolution(4), None);
        assert_eq!(
            readback_outcome(false, true, false),
            "uncertain(readback_mismatch)"
        );
    }

    #[test]
    fn a_verified_replacement_mints_exactly_one_single_use_undo_grant() {
        let original = "a teh cat z";
        let range = crate::token::SelectionRange::new(2, 9);
        let captured = CapturedTarget {
            job: 1,
            document: original.into(),
            trigger: 0x78,
            consumed: true,
            token: TargetToken::new(
                42,
                100,
                123,
                vec![1, 2],
                crate::token::ControlSignature::new("Edit", "Edit", "main"),
                range,
                "teh cat",
                original,
                CaptureMethod::Uia,
                0,
                0,
                0,
            ),
        };
        let expected =
            crate::verify::DocumentExpectation::new(original, range, "teh cat", "the cat").unwrap();
        let changed = "a the cat z";
        assert_eq!(readback_outcome(true, true, true), "verified");
        let mut grant = mint_undo(&captured, &expected, changed, 1).expect("verified post-state");
        // The grant carries the original that undo puts back.
        assert_eq!(
            grant.token.consume("the cat", "the cat", 2),
            Some("teh cat".into())
        );
        // Single use: a consumed grant is dead and a second consumption fails.
        assert!(!grant.token.is_live(2));
        assert_eq!(grant.token.consume("the cat", "the cat", 3), None);
        // Expiry: past the five-minute TTL the same grant is unusable.
        let mut stale = mint_undo(&captured, &expected, changed, 0).expect("verified post-state");
        assert!(!stale.token.is_live(crate::verify::UNDO_TTL_MS + 1));
        assert_eq!(
            stale
                .token
                .consume("the cat", "the cat", crate::verify::UNDO_TTL_MS + 1),
            None
        );
        // An unproven document mints no undo authority at all.
        assert!(mint_undo(&captured, &expected, original, 1).is_none());
    }

    #[test]
    fn undo_binds_verified_post_state_and_actual_utf16_replacement_width() {
        let original = "a teh cat z";
        let range = crate::token::SelectionRange::new(2, 9);
        let captured = CapturedTarget {
            job: 1,
            document: original.into(),
            trigger: 0x78,
            consumed: true,
            token: TargetToken::new(
                42,
                100,
                123,
                vec![1, 2],
                crate::token::ControlSignature::new("Edit", "Edit", "main"),
                range,
                "teh cat",
                original,
                CaptureMethod::Uia,
                0,
                0,
                0,
            ),
        };
        let expected =
            crate::verify::DocumentExpectation::new(original, range, "teh cat", "the big 😀 cat")
                .unwrap();
        assert!(mint_undo(&captured, &expected, original, 0).is_none());
        let changed = "a the big 😀 cat z";
        let mut grant = mint_undo(&captured, &expected, changed, 0).unwrap();
        assert_eq!(grant.target.document, changed);
        assert_eq!(
            grant.target.token.original_document_sha256,
            crate::sha256::hex_digest_str(changed)
        );
        assert_eq!(
            grant.target.token.selection_range,
            crate::token::SelectionRange::new(2, 16)
        );
        let inverse = crate::verify::DocumentExpectation::new(
            changed,
            grant.target.token.selection_range,
            grant.target.original(),
            "teh cat",
        )
        .unwrap();
        assert!(inverse.matches(original));
        let live = grant.target.original().to_owned();
        assert_eq!(grant.token.consume(&live, &live, 1), Some("teh cat".into()));
        assert_eq!(grant.token.consume(&live, &live, 2), None);
        assert!(!grant.token.is_live(2));
        let expired = mint_undo(&captured, &expected, changed, 0).unwrap();
        assert!(!expired.token.is_live(crate::verify::UNDO_TTL_MS + 1));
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

#[cfg(test)]
mod clipboard_fallback_tests {
    use super::*;

    #[test]
    fn witnessed_slice_uses_utf16_offsets() {
        let document = "A😀BC";
        let range = crate::token::SelectionRange { start: 1, end: 3 };
        assert_eq!(witnessed_slice(document, range).as_deref(), Some("😀"));
        assert_eq!(
            witnessed_slice(document, crate::token::SelectionRange { start: 3, end: 1 }),
            None
        );
        assert_eq!(
            witnessed_slice(document, crate::token::SelectionRange { start: 0, end: 99 }),
            None
        );
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn scripted_capture_sequence_and_guarded_restore_are_deterministic() {
        let mut clipboard = CaptureClipboard::scripted(&[
            "pre=Old",
            "copy=New",
            "newer_before_restore=true",
            "inserted=4",
        ]);
        assert!(clipboard.is_scripted());
        let pre = std::sync::Arc::new(clipboard.snapshot().unwrap());
        assert_eq!(
            crate::clip::unicode_text(&pre).unwrap().as_deref(),
            Some("Old")
        );
        assert_eq!(clipboard.sequence(), pre.seq);
        assert_eq!(clipboard.send_copy(), 4);
        assert_eq!(clipboard.sequence(), 2);
        let post = clipboard.snapshot().unwrap();
        assert_eq!(
            crate::clip::unicode_text(&post).unwrap().as_deref(),
            Some("New")
        );
        assert_eq!(
            clipboard.restore(&pre, post.seq).unwrap(),
            crate::clip::RestoreDecision::SkipNewerCopy
        );
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn scripted_readiness_refusals_are_fail_closed() {
        for script in [
            "readiness=unsupported",
            "readiness=too_large",
            "readiness=unreadable",
        ] {
            let mut clipboard = CaptureClipboard::scripted(&[script]);
            assert!(clipboard.snapshot().is_err(), "{script}");
        }
    }
}
