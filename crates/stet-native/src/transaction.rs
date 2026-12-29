use crate::sidecar::{CaptureReply, SidecarClient, SidecarConfig};
use crate::state::CaptureOutcome;
use crate::token::{CaptureMethod, LiveObservation, TargetToken, WatchedKey};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, FILETIME, HWND};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows::core::PWSTR;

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
    captured_html: Option<Vec<u8>>,
    trigger: u32,
    consumed: bool,
    selection_proven: bool,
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

    /// Whether UIA proved the live selection and complete document at capture.
    /// `false` denotes a bounded `WindowOnly` clipboard capture.
    pub fn selection_proven(&self) -> bool {
        self.selection_proven
    }

    /// Whether a bounded `CF_HTML` (`HTML Format`) payload was captured
    /// alongside the plain text selection.
    pub fn has_rich_html(&self) -> bool {
        self.captured_html.is_some()
    }

    /// UIA programmatic control-type name recorded at capture (e.g. `Edit`).
    pub fn control_type(&self) -> &str {
        &self.token.control_signature.control_type
    }

    /// Captured selection length in UTF-16 code units.
    pub fn selection_units(&self) -> u64 {
        self.token.selection_range.len_units().max(0) as u64
    }

    /// Non-content provenance summary for UI diagnostics (how and from what
    /// control signature the selection was captured).
    pub fn provenance_summary(&self) -> serde_json::Value {
        serde_json::json!({
            "method": self.token.capture_method.code(),
            "controlType": self.token.control_signature.control_type,
            "className": self.token.control_signature.class_name,
            "replaceable": true,
            "selectionVerified": self.selection_proven,
            "verificationMode": if self.selection_proven { "uia_readback" } else { "window_only" },
            "selectionUnits": self.token.selection_range.len_units(),
            "richHtmlCaptured": self.captured_html.is_some(),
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
    /// Authoritative consumption state of `CapturedTarget` (`true` iff the
    /// job's single-use proof was consumed and cannot be retried or re-replaced).
    pub proof_consumed: bool,
    /// A proven replacement's undo token is live and usable now.
    pub undo_available: bool,
    /// Undo could not run: the original must be recovered by copying it.
    pub undo_copy_original: bool,
    /// True when the prior clipboard contained un-duplicable/unrendered formats
    /// that were recorded as seen-and-skipped during best-effort restore.
    pub partial_clipboard_restore: bool,
}

impl Delivery {
    /// Replace ended without inserting a single input event into the target,
    /// so the document was not edited and the proof stays replaceable. Every
    /// clipboard refusal — preflight, snapshot, publication rollback — lands
    /// here: the clipboard may have been snapshotted, but nothing was pasted.
    pub fn inserted_nothing(&self) -> bool {
        self.inserted_events == 0
    }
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
/// - `"verified"`: full 4-event chord, clipboard read receipt, AND complete UIA
///   document readback matches byte-for-byte (only this state mints UIA undo).
/// - `"applied"`: full 4-event chord, clipboard read receipt, and target window
///   foreground/alive at commit when UIA readback is unavailable (`WindowOnly`)
///   OR when a `ClipboardCapture` staging element cleared/disappeared after paste.
/// - `"uncertain(...)"`: reserved for zero receipt, direct UIA readback
///   mismatches / unavailability, or non-degenerate fallback mismatches.
fn readback_outcome(
    receipt: bool,
    selection_proven: bool,
    is_fallback_capture: bool,
    seen_document: bool,
    matched: bool,
    cleared_staging: bool,
) -> &'static str {
    if matched {
        return if receipt {
            "verified"
        } else {
            "uncertain(no_receipt)"
        };
    }
    if !selection_proven {
        return if receipt {
            "applied"
        } else {
            "uncertain(no_receipt)"
        };
    }
    if is_fallback_capture && receipt && (!seen_document || cleared_staging) {
        return "applied";
    }
    if seen_document {
        "uncertain(readback_mismatch)"
    } else {
        "uncertain(verify_unavailable)"
    }
}

/// True when a `ClipboardCapture` staging element (such as Google Docs' hidden
/// `Edit` box) visibly cleared or collapsed to `<= 2` units after `Ctrl+V`.
fn is_cleared_staging_readback(
    diag: crate::verify::ReadbackDiagnostic,
    observed: &str,
    expected_units: usize,
) -> bool {
    diag.doc_changed_from_original
        && !diag.middle_matched
        && (observed.trim().is_empty() || (diag.observed_units <= 2 && expected_units > 2))
}

/// Restore the user's prior clipboard immediately once a replacement settles to
/// `"verified"` or `"applied"`, without leaving a sticky recovery state.
fn finish_settled_clipboard_restore(delivery: &mut Delivery) {
    if delivery.clipboard == "deferred_unobserved" {
        if crate::clip::retained_recovery_available() {
            delivery.clipboard = match crate::clip::restore_retained_recovery() {
                Ok(restored) => clipboard_verdict(restored),
                Err(error) => format!("failed({})", error.code()),
            };
        } else {
            delivery.clipboard = "not_restorable".into();
        }
    }
    let _ = crate::clip::take_retained_recovery();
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
            captured_html: None,
            trigger: captured.trigger,
            consumed: false,
            selection_proven: true,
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
        initial_seq: None,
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

/// True when a UIA capture reads a Chromium-hosted `Edit` whose entire text is
/// the selection: the signature of a rich web editor's hidden staging box
/// (Google Docs), where only clipboard capture yields formatting (`HTML Format`).
fn is_rich_staging_selection(
    window_class: &str,
    control_type: &str,
    document: &str,
    selection: &str,
) -> bool {
    fn trim(s: &str) -> &str {
        s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
    }
    window_class.starts_with("Chrome_WidgetWin")
        && control_type.eq_ignore_ascii_case("edit")
        && !trim(selection).is_empty()
        && trim(document) == trim(selection)
}

struct ValidatedCapture<'a> {
    data: &'a crate::sidecar::CaptureData,
    range: crate::token::SelectionRange,
    selection: std::borrow::Cow<'a, str>,
    document: &'a str,
}

fn validate_capture_data<'a>(
    data: Option<&'a crate::sidecar::CaptureData>,
    window_pid: u32,
    copied: Option<&str>,
) -> Result<ValidatedCapture<'a>, String> {
    let data = data.ok_or("refused(ambiguous)")?;
    if data.is_password {
        return Err("refused(protected)".into());
    }
    if data.window_pid != window_pid {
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

fn target_check(token: &TargetToken, observed: &LiveObservation) -> serde_json::Value {
    let runtime_matches = !token.element_runtime_id.is_empty()
        && observed.element_runtime_id.as_deref() == Some(token.element_runtime_id.as_slice());
    let control_signature_matches = observed.focused_control.as_ref().is_some_and(|sig| {
        if runtime_matches {
            sig.matches_same_runtime_element(&token.control_signature)
        } else {
            *sig == token.control_signature
        }
    });
    serde_json::json!({"phase":"before_paste",
        "window_exists":observed.window_exists,
        "process_alive":observed.process_alive,
        "process_lifetime_matches":observed.pid_start_time == Some(token.pid_start_time),
        "foreground_window_matches":observed.foreground_hwnd == token.hwnd,
        "foreground_process_matches":observed.foreground_pid == token.pid,
        "control_signature_matches":control_signature_matches,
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
            captured_html: None,
            trigger: post.trigger,
            consumed: true,
            selection_proven: true,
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
        self.capture_from(job, trigger, None)
    }

    /// Bind shortcut capture to the top-level foreground window and process
    /// observed by the hotkey pump. Child `focus_hwnd` may flicker in Chromium
    /// and WebView2 hosts and is intentionally excluded from the origin match.
    pub fn capture_from(
        &mut self,
        job: u64,
        trigger: u32,
        origin: Option<(u64, u32, u64)>,
    ) -> Result<CapturedTarget, String> {
        let check_origin = || {
            if let Some(expected) = origin
                && !crate::focus::poll_focus().is_some_and(|focus| origin_matches(expected, focus))
            {
                return Err("refused(shortcut_target_changed)".into());
            }
            Ok(())
        };
        check_origin()?;
        let captured = self.capture_target(job, trigger, check_origin)?;
        check_origin()?;
        Ok(captured)
    }

    fn capture_target(
        &mut self,
        job: u64,
        trigger: u32,
        check_origin: impl Fn() -> Result<(), String>,
    ) -> Result<CapturedTarget, String> {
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
        check_origin()?;
        if self.platform.foreground() != hwnd || self.platform.process_start(pid) != Some(start) {
            return Err("refused(target_lost)".into());
        }
        let mut checks = 0;
        let mut timeout_retried = false;
        let mut ambiguous_retried = false;
        let capture = loop {
            checks += 1;
            let reply =
                match self
                    .sidecar
                    .capture(hwnd.0 as usize as u64, pid, CAPTURE_SIDECAR_BUDGET_MS)
                {
                    Ok(reply) => reply,
                    Err(error)
                        if should_retry_capture_timeout(
                            &error,
                            timeout_retried,
                            self.platform.foreground() == hwnd,
                            self.platform.process_start(pid) == Some(start),
                            self.epochs.focus() == focus_epoch,
                            self.epochs.input() == input_epoch,
                        ) =>
                    {
                        check_origin()?;
                        timeout_retried = true;
                        checks -= 1;
                        continue;
                    }
                    Err(e) => return Err(e.to_string()),
                };
            if reply.outcome == CaptureOutcome::Unsupported
                || (!self.platform.simulated()
                    && matches!(
                        reply.outcome,
                        CaptureOutcome::Empty | CaptureOutcome::Truncated
                    ))
            {
                return self.capture_via_clipboard(
                    job,
                    trigger,
                    hwnd,
                    pid,
                    start,
                    focus_epoch,
                    input_epoch,
                    Some(&reply),
                    reply.outcome,
                    &check_origin,
                );
            }
            let retry_ambiguous = |this: &Self, retried: bool| -> Result<bool, String> {
                if !should_retry_capture_ambiguous(
                    retried,
                    this.platform.foreground() == hwnd,
                    this.platform.process_start(pid) == Some(start),
                    this.epochs.focus() == focus_epoch,
                    this.epochs.input() == input_epoch,
                ) {
                    return Ok(false);
                }
                check_origin()?;
                std::thread::sleep(Duration::from_millis(CAPTURE_AMBIGUOUS_SETTLE_MS));
                check_origin()?;
                if this.platform.foreground() != hwnd
                    || this.platform.process_start(pid) != Some(start)
                {
                    return Err("refused(target_lost)".into());
                }
                Ok(true)
            };
            if reply.outcome == CaptureOutcome::Ambiguous {
                if retry_ambiguous(self, ambiguous_retried)? {
                    ambiguous_retried = true;
                    checks -= 1;
                    continue;
                }
                if !self.platform.simulated() {
                    return self.capture_via_clipboard(
                        job,
                        trigger,
                        hwnd,
                        pid,
                        start,
                        focus_epoch,
                        input_epoch,
                        Some(&reply),
                        CaptureOutcome::Ambiguous,
                        &check_origin,
                    );
                }
            }
            require_selection(&reply, "capture")?;
            let is_hard_safety_refusal = |err: &str| {
                err.starts_with("refused(protected)")
                    || err.starts_with("refused(terminal)")
                    || err.starts_with("refused(elevated)")
                    || err.starts_with("refused(denied)")
                    || err.starts_with("refused(target_lost)")
                    || err.starts_with("refused(target_mismatch)")
            };
            let validated = match validate_capture_data(reply.data.as_ref(), pid, None) {
                Ok(validated) => validated,
                Err(err)
                    if err == "refused(ambiguous)" && retry_ambiguous(self, ambiguous_retried)? =>
                {
                    ambiguous_retried = true;
                    checks -= 1;
                    continue;
                }
                Err(err) if !self.platform.simulated() && !is_hard_safety_refusal(&err) => {
                    return self.capture_via_clipboard(
                        job,
                        trigger,
                        hwnd,
                        pid,
                        start,
                        focus_epoch,
                        input_epoch,
                        Some(&reply),
                        reply.outcome,
                        &check_origin,
                    );
                }
                Err(err) => return Err(err),
            };
            // Rich editors (Chromium/Electron/WebView2/RichEdit) can expose a 1-unit
            // whitespace artifact via UIA TextPattern while real text is visually
            // selected. Fall back to Ctrl+C clipboard capture instead of failing
            // downstream with `admission_empty_selection`.
            if !self.platform.simulated() && validated.selection.trim().is_empty() {
                return self.capture_via_clipboard(
                    job,
                    trigger,
                    hwnd,
                    pid,
                    start,
                    focus_epoch,
                    input_epoch,
                    Some(&reply),
                    CaptureOutcome::Empty,
                    &check_origin,
                );
            }
            // Google Docs mirrors the active selection into a hidden Chromium
            // `Edit` staging control. UIA can read that plain text, but replacing
            // from it pastes `CF_UNICODETEXT` only, which resets line spacing,
            // indents and italics. Upgrade to clipboard capture so the copied
            // `HTML Format` is available for the rich patch-and-paste path.
            if !self.platform.simulated()
                && is_rich_staging_selection(
                    &crate::focus::class_name_of(hwnd),
                    &validated.data.control_signature().control_type,
                    validated.document,
                    &validated.selection,
                )
            {
                return self.capture_via_clipboard(
                    job,
                    trigger,
                    hwnd,
                    pid,
                    start,
                    focus_epoch,
                    input_epoch,
                    Some(&reply),
                    reply.outcome,
                    &check_origin,
                );
            }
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
                captured_html: None,
                trigger,
                consumed: false,
                selection_proven: true,
            };
            let mut observation = match self.observe(&capture) {
                Ok(observation) => observation,
                Err(err)
                    if err.starts_with("refused(ambiguous)")
                        && retry_ambiguous(self, ambiguous_retried)? =>
                {
                    ambiguous_retried = true;
                    checks -= 1;
                    continue;
                }
                Err(err) if !self.platform.simulated() && !is_hard_safety_refusal(&err) => {
                    return self.capture_via_clipboard(
                        job,
                        trigger,
                        hwnd,
                        pid,
                        start,
                        focus_epoch,
                        input_epoch,
                        Some(&reply),
                        reply.outcome,
                        &check_origin,
                    );
                }
                Err(err) => return Err(err),
            };
            // Capture is read-only (no SendInput): ignore held modifier/trigger
            // keys on this post-capture stability check so rapid shortcut taps
            // do not fail with 0ms keys_held.
            observation.keys_down.clear();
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
                Err(crate::token::PreInjectionRefusal::TargetMismatch)
                    if !self.platform.simulated() =>
                {
                    return self.capture_via_clipboard(
                        job,
                        trigger,
                        hwnd,
                        pid,
                        start,
                        focus_epoch,
                        input_epoch,
                        Some(&reply),
                        reply.outcome,
                        &check_origin,
                    );
                }
                Err(e) => return Err(format!("refused({})", e.reason_code())),
            }
        };
        self.undo = None;
        Ok(capture)
    }

    /// Clipboard fallback capture. In simulated test runs, enforces the strict
    /// §6 scripted contract; on live Windows sessions, uses best-effort
    /// clipboard preservation and falls back cleanly to WindowOnly when UIA
    /// disagrees with the copied selection.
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
        reply: Option<&CaptureReply>,
        fallback_origin: CaptureOutcome,
        check_origin: &impl Fn() -> Result<(), String>,
    ) -> Result<CapturedTarget, String> {
        let protected_from_diag = reply
            .and_then(|reply| reply.diagnostic.as_ref())
            .and_then(|diagnostic| {
                let focused = diagnostic.get("focused_element").unwrap_or(diagnostic);
                focused
                    .get("is_password")
                    .and_then(crate::json::Json::as_bool)
            })
            .unwrap_or(false);
        let protected_from_data = reply
            .and_then(|reply| reply.data.as_ref())
            .is_some_and(|data| data.is_password);
        let protected = protected_from_diag || protected_from_data;
        if protected {
            return Err("refused(protected)".into());
        }
        if let Some(data) = reply.and_then(|reply| reply.data.as_ref()) {
            let sig = data.control_signature();
            if is_terminal_element(&sig.class_name, &sig.automation_id) {
                return Err("refused(terminal)".into());
            }
        }
        #[cfg(feature = "test-support")]
        if self.platform.simulated() && !self.capture_clipboard.is_scripted() {
            // A simulated session must never fall through to the live clipboard.
            return Err("refused(unsupported)".into());
        }
        if !self.platform.simulated() {
            match check_terminal_process(pid) {
                ProcessImageCheck::Terminal(true) => return Err("refused(terminal)".into()),
                ProcessImageCheck::Terminal(false) => {}
                ProcessImageCheck::AccessDenied => return Err("refused(denied)".into()),
                ProcessImageCheck::Lost => return Err("refused(target_lost)".into()),
            }
        }
        if is_terminal_diagnostic(reply.and_then(|reply| reply.diagnostic.as_ref())) {
            return Err("refused(terminal)".into());
        }
        let live = !self.platform.simulated();
        let (pre, method) = if live {
            let pre = self
                .capture_clipboard
                .snapshot()
                .ok()
                .filter(|snapshot| snapshot.require_restorable().is_ok())
                .map(Arc::new);
            (pre, CaptureMethod::ClipboardCapture)
        } else {
            let snapshot = self.capture_clipboard.snapshot().and_then(|snapshot| {
                snapshot.require_restorable()?;
                Ok(snapshot)
            });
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
            (Some(pre), method)
        };
        if self.platform.foreground() != hwnd || self.platform.process_start(pid) != Some(start) {
            return Err("refused(target_lost)".into());
        }
        self.await_key_release(trigger)?;
        check_origin()?;
        let pre_seq = if live {
            self.capture_clipboard.sequence()
        } else {
            let pre_snap = pre.as_ref().expect("simulated path always has pre");
            if self.capture_clipboard.sequence() != pre_snap.seq {
                return Err("refused(clipboard_changed)".into());
            }
            pre_snap.seq
        };
        // If clipboard changed after best-effort snapshot on live, drop pre so
        // we never overwrite a newer user copy when restoring.
        let pre = if live {
            pre.filter(|snap| snap.seq == pre_seq)
        } else {
            pre
        };
        let inserted = self.capture_clipboard.send_copy();
        if let Some(resolution) = crate::inject::resolution_for_insertion(
            crate::inject::expected_copy_event_count(),
            inserted,
        ) {
            // A partial chord can still have copied; settle only while the
            // clipboard is untouched, never over a newer copy.
            if let Some(pre) = &pre {
                self.settle_capture_restore(pre, pre_seq);
            }
            return Err(resolution.code());
        }
        let deadline = Instant::now() + Duration::from_millis(CAPTURE_COPY_BUDGET_MS);
        let copy_seq = loop {
            let now = self.capture_clipboard.sequence();
            if now != pre_seq {
                break now;
            }
            if Instant::now() >= deadline {
                if self.capture_clipboard.sequence() == pre_seq {
                    self.capture_verdict = "untouched".to_string();
                } else if let Some(pre) = &pre {
                    self.settle_capture_restore(pre, pre_seq);
                }
                if live && fallback_origin == CaptureOutcome::Empty {
                    return Err("refused(empty)".into());
                }
                return Err("refused(timeout)".into());
            }
            std::thread::sleep(Duration::from_millis(CAPTURE_COPY_POLL_MS));
        };
        let (copied, captured_html, guard_seq, settle_seq) = if live {
            match self.capture_clipboard.snapshot() {
                Ok(post) => {
                    let live_seq_after_snapshot = self.capture_clipboard.sequence();
                    let guard_seq = reconcile_capture_copy_sequence(
                        copy_seq,
                        post.initial_sequence(),
                        post.seq,
                        live_seq_after_snapshot,
                    );
                    let settle_seq = guard_seq.unwrap_or(copy_seq);
                    let (text, html) = match crate::clip::unicode_text(&post) {
                        Ok(Some(text)) => (Ok(Some(text)), crate::clip::html_bytes(&post)),
                        _ => match crate::clip::live_read_clipboard_text_and_html() {
                            Ok((text, html)) => (Ok(text), html),
                            Err(err) => (Err(err), None),
                        },
                    };
                    (text, html, guard_seq.or(Some(settle_seq)), settle_seq)
                }
                Err(error) => {
                    // Never call in-process GetClipboardData after a helper
                    // MaterializationTimeout: a hung delayed-render owner would
                    // wedge this process's STA thread. For non-timeout snapshot
                    // errors (e.g., SnapshotTooLarge from rich HTML/images), read
                    // CF_UNICODETEXT + bounded HTML Format directly so capture
                    // still succeeds.
                    if matches!(error, crate::clip::ClipError::MaterializationTimeout { .. }) {
                        if let Some(pre) = &pre {
                            self.settle_capture_restore(pre, copy_seq);
                        }
                        return Err(format!("refused({})", error.code()));
                    }
                    let (text, html) = match crate::clip::live_read_clipboard_text_and_html() {
                        Ok((text, html)) => (Ok(text), html),
                        Err(err) => (Err(err), None),
                    };
                    let settle_seq = self.capture_clipboard.sequence();
                    (text, html, Some(settle_seq), settle_seq)
                }
            }
        } else {
            let post = match self.capture_clipboard.snapshot() {
                Ok(post) => post,
                Err(error) => {
                    if let Some(pre) = &pre {
                        self.settle_capture_restore(pre, copy_seq);
                    }
                    return Err(format!("refused({})", error.code()));
                }
            };
            let live_seq_after_snapshot = self.capture_clipboard.sequence();
            let guard_seq = reconcile_capture_copy_sequence(
                copy_seq,
                post.initial_sequence(),
                post.seq,
                live_seq_after_snapshot,
            );
            let settle_seq = guard_seq.unwrap_or(copy_seq);
            let text = crate::clip::unicode_text(&post);
            let html = crate::clip::html_bytes(&post);
            (text, html, guard_seq, settle_seq)
        };
        let copied = match copied {
            Ok(Some(text)) if !text.is_empty() && (!live || !text.trim().is_empty()) => text,
            Ok(Some(_)) => {
                if let Some(pre) = &pre {
                    self.settle_capture_restore(pre, settle_seq);
                }
                return Err(if live {
                    "refused(empty)".into()
                } else {
                    "refused(known_empty)".into()
                });
            }
            _ => {
                if let Some(pre) = &pre {
                    self.settle_capture_restore(pre, settle_seq);
                }
                return Err(if live {
                    "refused(empty)".into()
                } else {
                    "refused(unsupported_clipboard_format)".into()
                });
            }
        };
        if let Some(pre) = &pre {
            self.settle_capture_restore(pre, settle_seq);
        }
        let witness = self
            .sidecar
            .witness(hwnd.0 as usize as u64, pid, CAPTURE_SIDECAR_BUDGET_MS);
        // The snapshot's own sequence must match `copy_seq` (or delayed render
        // materialization that began at `copy_seq` under the snapshot lock).
        if !live && guard_seq.is_none() {
            return Err("refused(ambiguous)".into());
        }
        let witness = match witness {
            Ok(witness) => Some(witness),
            Err(_) if live => None,
            Err(error) => return Err(format!("refused({})", error.code())),
        };
        if let Some(witness) = &witness {
            if matches!(
                witness.outcome,
                CaptureOutcome::Protected | CaptureOutcome::Terminal | CaptureOutcome::Elevated
            ) {
                return Err(format!("refused({})", witness.outcome.code()));
            }
            if !live
                && witness.outcome != CaptureOutcome::Selected
                && witness.outcome != CaptureOutcome::Unsupported
            {
                return Err(format!("refused({})", witness.outcome.code()));
            }
        }
        let mut selection_proven = witness.as_ref().is_some_and(|witness| {
            witness.outcome == CaptureOutcome::Selected
                && witness
                    .data
                    .as_ref()
                    .is_some_and(|d| d.document_complete && d.document_text.is_some())
        });
        let window_only_provenance = |witness: Option<&CaptureReply>| {
            if let Some(data) = witness.and_then(|w| w.data.as_ref()) {
                if data.is_password {
                    return Err("refused(protected)".to_string());
                }
                let sig = data.control_signature();
                if is_terminal_element(&sig.class_name, &sig.automation_id) {
                    return Err("refused(terminal)".to_string());
                }
                if data.window_pid != pid {
                    return Err("refused(target_mismatch)".to_string());
                }
            }
            let range = crate::token::SelectionRange::new(0, copied.encode_utf16().count() as i32);
            let runtime_id = witness
                .and_then(|w| w.data.as_ref())
                .filter(|d| !d.element_runtime_id.is_empty())
                .map(|d| d.element_runtime_id.clone())
                .unwrap_or_else(|| vec![hwnd.0 as usize as i32]);
            let signature = witness
                .and_then(|w| w.data.as_ref())
                .map(|d| d.control_signature())
                .unwrap_or_else(|| {
                    crate::token::ControlSignature::new(
                        "NonUia".to_string(),
                        "Window".to_string(),
                        String::new(),
                    )
                });
            Ok((runtime_id, signature, range, copied.clone(), copied.clone()))
        };
        let (element_runtime_id, control_signature, range, slice, document) = if selection_proven {
            let witness_ref = witness.as_ref().expect("selection_proven implies witness");
            match validate_capture_data(witness_ref.data.as_ref(), pid, Some(&copied)) {
                Ok(validated) => (
                    validated.data.element_runtime_id.clone(),
                    validated.data.control_signature(),
                    validated.range,
                    validated.selection.into_owned(),
                    validated.document.to_string(),
                ),
                Err(_) if live => {
                    selection_proven = false;
                    window_only_provenance(witness.as_ref())?
                }
                Err(err) => return Err(err),
            }
        } else if live
            || witness.as_ref().is_some_and(|witness| {
                witness.outcome == CaptureOutcome::Unsupported
                    || witness
                        .data
                        .as_ref()
                        .is_none_or(|d| !d.document_complete || d.document_text.is_none())
            })
        {
            window_only_provenance(witness.as_ref())?
        } else {
            let code = witness.as_ref().map_or("unsupported", |w| w.outcome.code());
            return Err(format!("refused({code})"));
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
            captured_html,
            trigger,
            consumed: false,
            selection_proven,
        };
        let mut checks = 0;
        if selection_proven {
            loop {
                checks += 1;
                match self.observe(&capture) {
                    Ok(mut observation) => {
                        observation.keys_down.clear();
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
        if !captured.selection_proven {
            return self.observe_window_only(captured);
        }
        let t = &captured.token;
        let reply = if t.capture_method.is_fallback() {
            self.sidecar
                .witness(t.hwnd, t.pid, CAPTURE_SIDECAR_BUDGET_MS)
        } else {
            self.sidecar
                .capture(t.hwnd, t.pid, CAPTURE_SIDECAR_BUDGET_MS)
        }
        .map_err(|e| normalize_sidecar_error(&e))?;
        // A provider refusal is evidence of an unreadable selection, not a
        // successful read of a different control. Preserve its actual outcome.
        require_selection(&reply, "target revalidation")?;
        let mut o = LiveObservation::unknown();
        if reply.outcome == CaptureOutcome::Selected
            && let Some(data) = reply
                .data
                .filter(|d| !d.is_password && d.window_pid == t.pid)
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

    /// Bounded target revalidation for a clipboard capture whose control
    /// could not prove a live UIA selection or complete document.
    ///
    /// Verifies window liveness, process lifetime, foreground ownership, and —
    /// when UIA control identity existed at capture — re-checks focused runtime
    /// identity while allowing DOM class-name drift within the same element.
    fn observe_window_only(
        &mut self,
        captured: &CapturedTarget,
    ) -> Result<LiveObservation, String> {
        let t = &captured.token;
        let mut observation = LiveObservation::unknown();
        observation.selection_range = Some(t.selection_range);
        observation.live_document_sha256 = Some(crate::sha256::hex_digest_str(&captured.document));
        observation.focused_control = Some(t.control_signature.clone());
        observation.element_runtime_id = Some(t.element_runtime_id.clone());
        observation.live_text = Some(t.original_text.clone());
        self.refresh(t, captured.trigger, &mut observation);

        let process_lifetime_matches = observation.pid_start_time == Some(t.pid_start_time);
        let foreground_window_matches = observation.foreground_hwnd == t.hwnd;
        let foreground_process_matches = observation.foreground_pid == t.pid;

        let record_check =
            |this: &mut Self, focused_identity: Option<(bool, bool)>, admitted: bool| {
                let mut check = serde_json::json!({
                    "phase": "fallback_non_uia",
                    "window_exists": observation.window_exists,
                    "process_alive": observation.process_alive,
                    "process_lifetime_matches": process_lifetime_matches,
                    "foreground_window_matches": foreground_window_matches,
                    "foreground_process_matches": foreground_process_matches,
                    "selection_reread": false,
                    "document_reread": false,
                    "content_carried_from_capture": true,
                    "admitted_on_window_only": admitted,
                });
                if let Some((runtime_ok, signature_ok)) = focused_identity {
                    check["focused_runtime_identity_matches"] = runtime_ok.into();
                    check["focused_control_signature_matches"] = signature_ok.into();
                }
                this.replacement_check = check;
            };

        if !observation.window_exists || !observation.process_alive || !process_lifetime_matches {
            record_check(self, None, false);
            return Ok(observation);
        }
        if !foreground_window_matches || !foreground_process_matches {
            record_check(self, None, false);
            return Ok(observation);
        }

        let had_uia_identity =
            t.control_signature != crate::token::ControlSignature::new("NonUia", "Window", "");
        let mut focused_identity = None;
        if had_uia_identity {
            let identity = match self.sidecar.focused_signature_checked(
                t.hwnd,
                t.pid,
                CAPTURE_SIDECAR_BUDGET_MS,
            ) {
                Ok(Some(identity)) => identity,
                Ok(None) => {
                    record_check(self, Some((false, false)), false);
                    return Err("refused(target_mismatch)".into());
                }
                Err(error) => {
                    record_check(self, Some((false, false)), false);
                    return Err(normalize_sidecar_error(&error));
                }
            };
            if is_terminal_element(
                &identity.signature.class_name,
                &identity.signature.automation_id,
            ) {
                record_check(self, Some((false, false)), false);
                return Err("refused(terminal)".into());
            }
            let runtime_ok = identity.element_runtime_id == t.element_runtime_id;
            let sig_ok = if runtime_ok {
                identity
                    .signature
                    .matches_same_runtime_element(&t.control_signature)
            } else {
                identity.signature == t.control_signature
            };
            focused_identity = Some((runtime_ok, sig_ok));
            if !runtime_ok || !sig_ok {
                record_check(self, focused_identity, false);
                return Err("refused(target_mismatch)".into());
            }
            observation.focused_control = Some(identity.signature);
            observation.element_runtime_id = Some(identity.element_runtime_id);
        }

        record_check(self, focused_identity, true);
        Ok(observation)
    }

    pub fn replacement_check(&self) -> serde_json::Value {
        self.replacement_check.clone()
    }

    /// Consumes authority unless a read-only clipboard snapshot refused the paste.
    /// Every invocation validates the target before any publication or injection.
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
        let replace_started = Instant::now();
        let meta_job = captured.job;
        let meta_method = captured.token.capture_method.code();
        let meta_proven = captured.selection_proven;
        let meta_units = captured.selection_units();
        let meta_ctrl = captured.token.control_signature.control_type.clone();
        let mut observe_checks: u32 = 0;
        let mut focus_wait_ms: u64 = 0;
        let seed_meta = |check: &mut serde_json::Value,
                         stop_phase: &str,
                         proof_consumed: bool,
                         observe_checks: u32,
                         focus_wait_ms: u64| {
            if !check.is_object() {
                *check = serde_json::json!({});
            }
            check["job"] = serde_json::json!(meta_job);
            check["capture_method"] = serde_json::json!(meta_method);
            check["paste_selection_proven"] = serde_json::json!(meta_proven);
            check["selection_units"] = serde_json::json!(meta_units);
            check["control_type"] = serde_json::json!(&meta_ctrl);
            check["stop_phase"] = serde_json::json!(stop_phase);
            check["proof_consumed"] = serde_json::json!(proof_consumed);
            check["observe_checks"] = serde_json::json!(u64::from(observe_checks));
            check["focus_wait_ms"] = serde_json::json!(focus_wait_ms);
            check["elapsed_ms"] = serde_json::json!(
                replace_started.elapsed().as_millis().min(u64::MAX as u128) as u64
            );
        };
        let stop_at = |check: &mut serde_json::Value,
                       stop_phase: &str,
                       outcome: &str,
                       proof_consumed: bool,
                       observe_checks: u32,
                       focus_wait_ms: u64| {
            seed_meta(
                check,
                stop_phase,
                proof_consumed,
                observe_checks,
                focus_wait_ms,
            );
            Delivery {
                outcome: outcome.into(),
                clipboard: "untouched".into(),
                inserted_events: 0,
                receipt: false,
                proof_consumed,
                undo_available: false,
                undo_copy_original: false,
                partial_clipboard_restore: false,
            }
        };
        if captured.consumed || captured.job != job {
            return stop_at(
                &mut self.replacement_check,
                "preflight",
                "refused(stale_job)",
                captured.consumed,
                observe_checks,
                focus_wait_ms,
            );
        }
        captured.consumed = true;
        if cancel.is_cancelled() {
            return stop_at(
                &mut self.replacement_check,
                "preflight",
                "cancelled",
                true,
                observe_checks,
                focus_wait_ms,
            );
        }
        if corrected.is_empty() {
            return stop_at(
                &mut self.replacement_check,
                "preflight",
                "refused(empty_result)",
                true,
                observe_checks,
                focus_wait_ms,
            );
        }
        if corrected.chars().count() > 100_000 {
            return stop_at(
                &mut self.replacement_check,
                "preflight",
                "refused(input_too_large)",
                true,
                observe_checks,
                focus_wait_ms,
            );
        }
        let t = &captured.token;
        let Some(expected) = crate::verify::DocumentExpectation::new(
            &captured.document,
            t.selection_range,
            &t.original_text,
            corrected,
        ) else {
            return stop_at(
                &mut self.replacement_check,
                "preflight",
                "refused(ambiguous)",
                true,
                observe_checks,
                focus_wait_ms,
            );
        };
        if expected.expected_units > crate::sidecar::MAX_DOCUMENT_UNITS {
            return stop_at(
                &mut self.replacement_check,
                "preflight",
                "refused(truncated)",
                true,
                observe_checks,
                focus_wait_ms,
            );
        }
        if let Err(e) = self.await_key_release(captured.trigger) {
            return stop_at(
                &mut self.replacement_check,
                "key_release",
                &e,
                true,
                observe_checks,
                focus_wait_ms,
            );
        }
        // Take a best-effort clipboard snapshot before activating the target
        // window or running final UIA verification: if the current clipboard
        // holds an unsupported/oversized format or a prior recovery lock,
        // replacement still proceeds without blocking.
        let pre_snapshot = if !self.platform.simulated() {
            match crate::clip::PasteSession::snapshot_for_paste_best_effort(corrected) {
                Ok(snapshot) => snapshot,
                Err(e) => {
                    let delivery = self.handle_paste_begin_error(captured, &e);
                    seed_meta(
                        &mut self.replacement_check,
                        "pre_snapshot",
                        delivery.proof_consumed,
                        observe_checks,
                        focus_wait_ms,
                    );
                    return delivery;
                }
            }
        } else {
            None
        };
        const FOCUS_RESTORE_WAIT_MS: u64 = 150;
        const FOCUS_RESTORE_POLL_MS: u64 = 10;
        const FOCUS_RESTORE_SETTLE_MS: u64 = 50;

        let hwnd = HWND(t.hwnd as usize as *mut core::ffi::c_void);
        if restore_focus && self.platform.foreground() != hwnd {
            let focus_started = Instant::now();
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            if !self.platform.simulated() {
                // Switching focus back from Stet's Review window delivers WM_ACTIVATE /
                // WM_SETFOCUS asynchronously to the target process. Wait briefly for the
                // target window (and its inner Chromium/Electron/WinUI editor widget) to
                // become active before observing and firing Ctrl+V.
                let focus_deadline = Instant::now() + Duration::from_millis(FOCUS_RESTORE_WAIT_MS);
                while self.platform.foreground() != hwnd && Instant::now() < focus_deadline {
                    if cancel.is_cancelled() {
                        focus_wait_ms =
                            focus_started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                        return stop_at(
                            &mut self.replacement_check,
                            "focus_restore",
                            "cancelled",
                            true,
                            observe_checks,
                            focus_wait_ms,
                        );
                    }
                    std::thread::sleep(Duration::from_millis(FOCUS_RESTORE_POLL_MS));
                }
                if self.platform.foreground() == hwnd && !cancel.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(FOCUS_RESTORE_SETTLE_MS));
                }
            }
            focus_wait_ms = focus_started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        }
        let mut final_observation = loop {
            observe_checks += 1;
            let checks = observe_checks;
            if cancel.is_cancelled() {
                return stop_at(
                    &mut self.replacement_check,
                    "target_revalidation",
                    "cancelled",
                    true,
                    observe_checks,
                    focus_wait_ms,
                );
            }
            let observation = match self.observe(captured) {
                Ok(o) => o,
                Err(e)
                    if should_retry_observe_error(
                        &e,
                        checks,
                        self.platform.foreground() == hwnd
                            && self.platform.process_start(t.pid) == Some(t.pid_start_time),
                        self.platform.simulated(),
                    ) =>
                {
                    if restore_focus && self.platform.foreground() != hwnd {
                        unsafe {
                            let _ = SetForegroundWindow(hwnd);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(u64::from(checks) * 25));
                    continue;
                }
                Err(e) => {
                    return stop_at(
                        &mut self.replacement_check,
                        "target_revalidation",
                        &e,
                        true,
                        observe_checks,
                        focus_wait_ms,
                    );
                }
            };
            match crate::token::verify_before_injection(&captured.token, &observation) {
                Ok(()) => break observation,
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
                Err(e) => {
                    return stop_at(
                        &mut self.replacement_check,
                        "target_revalidation",
                        &format!("refused({})", e.reason_code()),
                        true,
                        observe_checks,
                        focus_wait_ms,
                    );
                }
            }
        };
        if cancel.is_cancelled() {
            return stop_at(
                &mut self.replacement_check,
                "target_revalidation",
                "cancelled",
                true,
                observe_checks,
                focus_wait_ms,
            );
        }
        if self.platform.simulated() {
            return stop_at(
                &mut self.replacement_check,
                "simulated",
                "refused(test_injection_disabled)",
                true,
                observe_checks,
                focus_wait_ms,
            );
        }
        // Patch captured CF_HTML in place (fail-closed to plain CF_UNICODETEXT).
        let patched_html = captured
            .captured_html
            .as_deref()
            .and_then(|raw| crate::rich_html::patch_cf_html(raw, &t.original_text, corrected));
        if self.replacement_check.is_object() {
            self.replacement_check["rich_html_captured"] =
                serde_json::json!(captured.captured_html.is_some());
            self.replacement_check["rich_html_patched"] = serde_json::json!(patched_html.is_some());
        }
        // Publish in best-effort mode with the optional pre-taken snapshot
        // immediately after fresh UIA verification, then commit injection.
        let mut paste = match crate::clip::PasteSession::begin_best_effort_with_html(
            corrected,
            patched_html,
            pre_snapshot,
        ) {
            Ok(p) => p,
            Err(e) => {
                let _ = crate::clip::take_retained_recovery();
                let delivery = self.handle_paste_begin_error(captured, &e);
                seed_meta(
                    &mut self.replacement_check,
                    "begin_paste",
                    delivery.proof_consumed,
                    observe_checks,
                    focus_wait_ms,
                );
                return delivery;
            }
        };
        let mut refusal = "cancelled".to_string();
        let mut refreshed_check: Option<serde_json::Value> = None;
        let insertion = paste.commit_injection(
            || {
                self.refresh(t, captured.trigger, &mut final_observation);
                if let Err(e) = crate::token::verify_before_injection(t, &final_observation) {
                    refusal = format!("refused({})", e.reason_code());
                    if captured.selection_proven {
                        refreshed_check = Some(target_check(t, &final_observation));
                    } else if self.replacement_check.is_object() {
                        let mut updated = self.replacement_check.clone();
                        updated["window_exists"] = final_observation.window_exists.into();
                        updated["process_alive"] = final_observation.process_alive.into();
                        updated["process_lifetime_matches"] =
                            (final_observation.pid_start_time == Some(t.pid_start_time)).into();
                        updated["foreground_window_matches"] =
                            (final_observation.foreground_hwnd == t.hwnd).into();
                        updated["foreground_process_matches"] =
                            (final_observation.foreground_pid == t.pid).into();
                        updated["admitted_on_window_only"] = false.into();
                        refreshed_check = Some(updated);
                    }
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
        if let Some(check) = refreshed_check {
            self.replacement_check = check;
        }
        let inserted = match insertion {
            Ok(Some(n)) => n,
            Ok(None) => {
                let delivery = settle(&mut paste, &refusal, 0);
                let _ = crate::clip::take_retained_recovery();
                seed_meta(
                    &mut self.replacement_check,
                    "commit_injection",
                    delivery.proof_consumed,
                    observe_checks,
                    focus_wait_ms,
                );
                return delivery;
            }
            Err(e) => {
                let delivery = settle(&mut paste, &format!("refused({})", e.code()), 0);
                let _ = crate::clip::take_retained_recovery();
                seed_meta(
                    &mut self.replacement_check,
                    "commit_injection",
                    delivery.proof_consumed,
                    observe_checks,
                    focus_wait_ms,
                );
                return delivery;
            }
        };
        let accounting = short_chord_resolution(inserted);
        if accounting.is_some() {
            paste.mark_chord_failed();
        }
        // A restore failure does not erase independently observed native delivery.
        let settlement = paste.finish();
        let (mut delivery, pre_admission_rendered, seal_stats) = match settlement {
            Ok(s) => {
                if s.partial_restore && self.replacement_check.is_object() {
                    self.replacement_check["clipboard_partial_restore"] = serde_json::json!(true);
                }
                (
                    Delivery {
                        outcome: "attempted".into(),
                        clipboard: clipboard_verdict(s.restore),
                        inserted_events: inserted,
                        receipt: s.receipt,
                        proof_consumed: true,
                        undo_available: false,
                        undo_copy_original: false,
                        partial_clipboard_restore: s.partial_restore,
                    },
                    s.pre_admission_rendered,
                    (
                        s.seal_rendered,
                        s.seal_wait_ms,
                        s.seal_attempts,
                        s.seal_woke_for_msg,
                    ),
                )
            }
            Err(e) => {
                record_clip_diag(&mut self.replacement_check, &e);
                (
                    Delivery {
                        outcome: "attempted".into(),
                        clipboard: format!("failed({})", e.code()),
                        inserted_events: inserted,
                        receipt: paste.receipt_observed(),
                        proof_consumed: true,
                        undo_available: false,
                        undo_copy_original: false,
                        partial_clipboard_restore: false,
                    },
                    paste.pre_admission_rendered(),
                    paste.seal_stats(),
                )
            }
        };
        if self.replacement_check.is_object() {
            self.replacement_check["paste_inserted_events"] = serde_json::json!(inserted);
            self.replacement_check["paste_receipt"] = serde_json::json!(delivery.receipt);
            self.replacement_check["paste_selection_proven"] =
                serde_json::json!(captured.selection_proven);
            if pre_admission_rendered {
                self.replacement_check["clipboard_pre_admission_rendered"] =
                    serde_json::json!(true);
            }
            // Always record the seal statistics, including the zero/one values of
            // an uncontended open, so every paste row from a build carrying the
            // pumped seal is distinguishable from an older build's row.
            let (seal_rendered, seal_wait_ms, seal_attempts, seal_woke_for_msg) = seal_stats;
            self.replacement_check["clip_seal_rendered"] = serde_json::json!(seal_rendered);
            self.replacement_check["clip_woke_for_msg"] = serde_json::json!(seal_woke_for_msg);
            self.replacement_check["clip_open_wait_ms"] = serde_json::json!(seal_wait_ms);
            self.replacement_check["clip_open_attempts"] = serde_json::json!(seal_attempts);
        }
        if let Some(resolution) = accounting {
            let _ = crate::clip::take_retained_recovery();
            delivery.outcome = resolution.code();
            seed_meta(
                &mut self.replacement_check,
                "short_chord",
                delivery.proof_consumed,
                observe_checks,
                focus_wait_ms,
            );
            return delivery;
        }
        // `pre_admission_rendered` is never a receipt on its own: use it only
        // when corroborated by UIA observation (exact match or cleared staging
        // box). Unobserved WindowOnly / `!seen_document` paths require an actual
        // post-injection clipboard read receipt (`delivery.receipt`).
        let corroborated_receipt = delivery.receipt || pre_admission_rendered;
        let is_fallback_capture = captured.capture_method().is_fallback();
        if !captured.selection_proven {
            // A WindowOnly fallback control cannot be read back over UIA:
            // once the full chord and post-injection clipboard read receipt
            // completed, treat the replacement as cleanly applied and restore
            // the prior clipboard.
            delivery.outcome = readback_outcome(
                delivery.receipt,
                false,
                is_fallback_capture,
                false,
                false,
                false,
            )
            .into();
            if delivery.outcome == "applied" {
                finish_settled_clipboard_restore(&mut delivery);
            } else {
                let _ = crate::clip::take_retained_recovery();
            }
            seed_meta(
                &mut self.replacement_check,
                "window_only_done",
                delivery.proof_consumed,
                observe_checks,
                focus_wait_ms,
            );
            return delivery;
        }
        // Start the bounded verification budget after clipboard settlement.
        // Fallback clipboard captures (such as Google Docs' transient hidden
        // Edit staging box) use a short bounded check and early-exit to
        // `applied` once the staging box clears after a confirmed paste receipt.
        let readback_budget_ms = if is_fallback_capture && corroborated_receipt {
            crate::clip::CLIPBOARD_CAPTURE_READBACK_BUDGET_MS
        } else {
            crate::clip::READBACK_BUDGET_MS
        };
        let deadline = Instant::now() + Duration::from_millis(readback_budget_ms);
        let mut seen_document = false;
        let mut last_diag = None;
        let mut cleared_staging_polls: u32 = 0;
        let mut cleared_staging = false;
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
                && read
                    .control_signature
                    .as_ref()
                    .is_some_and(|sig| sig.matches_same_runtime_element(&t.control_signature))
                && let Some(document) = read.document_text
            {
                seen_document = true;
                if expected.matches(&document) {
                    // When a clipboard listener materialized our delayed format before
                    // Ctrl+V (`pre_admission_rendered`), Win32 will not send a second
                    // `WM_RENDERFORMAT` on paste, so `delivery.receipt` stays false even
                    // though our verified publication was rendered and injected. Once UIA
                    // read-back confirms the exact post-replacement document on the same
                    // runtime element, treat that publication as verified and release the
                    // retained clipboard recovery immediately.
                    delivery.outcome = readback_outcome(
                        corroborated_receipt,
                        true,
                        is_fallback_capture,
                        true,
                        true,
                        false,
                    )
                    .into();
                    if delivery.outcome == "verified" {
                        finish_settled_clipboard_restore(&mut delivery);
                    } else {
                        let _ = crate::clip::take_retained_recovery();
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
                    seed_meta(
                        &mut self.replacement_check,
                        "readback_verified",
                        delivery.proof_consumed,
                        observe_checks,
                        focus_wait_ms,
                    );
                    return delivery;
                }
                let diag = expected.diagnose(&document);
                let staging_now = is_fallback_capture
                    && corroborated_receipt
                    && is_cleared_staging_readback(diag, &document, expected.expected_units);
                last_diag = Some(diag);
                if staging_now {
                    cleared_staging = true;
                    cleared_staging_polls += 1;
                    if cleared_staging_polls >= 2 {
                        break;
                    }
                } else {
                    cleared_staging = false;
                    cleared_staging_polls = 0;
                }
            }
            std::thread::sleep(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(crate::clip::READBACK_POLL_MS)),
            );
        }
        let post_loop_receipt = if cleared_staging {
            corroborated_receipt
        } else {
            delivery.receipt
        };
        delivery.outcome = readback_outcome(
            post_loop_receipt,
            true,
            is_fallback_capture,
            seen_document,
            false,
            cleared_staging,
        )
        .into();
        if delivery.outcome == "applied" {
            finish_settled_clipboard_restore(&mut delivery);
            if self.replacement_check.is_object() {
                if cleared_staging {
                    self.replacement_check["readback_cleared_staging"] = serde_json::json!(true);
                }
                if let Some(diag) = last_diag {
                    record_readback_diagnostics(&mut self.replacement_check, diag);
                }
            }
            seed_meta(
                &mut self.replacement_check,
                "readback_applied",
                delivery.proof_consumed,
                observe_checks,
                focus_wait_ms,
            );
            return delivery;
        }
        let _ = crate::clip::take_retained_recovery();
        if delivery.outcome == "uncertain(readback_mismatch)"
            && let Some(diag) = last_diag
        {
            record_readback_diagnostics(&mut self.replacement_check, diag);
        }
        seed_meta(
            &mut self.replacement_check,
            "readback",
            delivery.proof_consumed,
            observe_checks,
            focus_wait_ms,
        );
        delivery
    }

    fn handle_paste_begin_error(
        &mut self,
        captured: &mut CapturedTarget,
        e: &crate::clip::ClipError,
    ) -> Delivery {
        apply_paste_begin_error(&mut self.replacement_check, captured, e)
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
            proof_consumed: false,
            undo_available: false,
            undo_copy_original: true,
            partial_clipboard_restore: false,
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
        let read = match self.sidecar.read_range(
            t.hwnd,
            t.pid,
            t.selection_range,
            CAPTURE_SIDECAR_BUDGET_MS,
            None,
        ) {
            Ok(read) => read,
            Err(e) => return stopped(&normalize_sidecar_error(&e)),
        };
        if !read.document_complete
            || read.document_text.as_deref() != Some(&grant.target.document)
            || read.text.as_deref() != Some(&t.original_text)
            || read.element_runtime_id != t.element_runtime_id
            || read
                .control_signature
                .as_ref()
                .is_none_or(|sig| !sig.matches_same_runtime_element(&t.control_signature))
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
        match self.sidecar.select_range(t, CAPTURE_SIDECAR_BUDGET_MS) {
            Ok(reply) => {
                if let Err(e) = require_selection(&reply, "undo range") {
                    return stopped(&e);
                }
            }
            Err(e) => return stopped(&normalize_sidecar_error(&e)),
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
        delivery.undo_copy_original =
            delivery.outcome != "verified" && delivery.outcome != "applied";
        delivery
    }
}

fn is_safe_stage_code(stage: &str) -> bool {
    !stage.is_empty()
        && stage.len() <= 48
        && stage
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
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
        if let Some(stage) = diagnostic
            .get("stage")
            .or_else(|| focused.get("stage"))
            .and_then(crate::json::Json::as_str)
            .filter(|stage| is_safe_stage_code(stage))
        {
            reason.push_str(&format!("; stage {stage}"));
        }
    }
    Err(reason)
}

/// Explicit user copy intentionally persists as the current Windows clipboard.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    crate::clip::live_copy_text_direct(text).map_err(|e| e.to_string())
}

const CAPTURE_SIDECAR_BUDGET_MS: u64 = 2_500;
const CAPTURE_AMBIGUOUS_SETTLE_MS: u64 = 35;

fn origin_matches(expected: (u64, u32, u64), observed: crate::focus::FocusSnapshot) -> bool {
    (observed.foreground_hwnd, observed.foreground_pid) == (expected.0, expected.1)
}

fn should_retry_capture_timeout(
    error: &crate::sidecar::SidecarError,
    already_retried: bool,
    foreground_matches: bool,
    process_matches: bool,
    focus_unchanged: bool,
    input_unchanged: bool,
) -> bool {
    !already_retried
        && matches!(error, crate::sidecar::SidecarError::Timeout { .. })
        && foreground_matches
        && process_matches
        && focus_unchanged
        && input_unchanged
}

fn should_retry_capture_ambiguous(
    already_retried: bool,
    foreground_matches: bool,
    process_matches: bool,
    focus_unchanged: bool,
    input_unchanged: bool,
) -> bool {
    !already_retried && foreground_matches && process_matches && focus_unchanged && input_unchanged
}

/// Bounded pre-paste revalidation retry for transient UIA states right after
/// `SetForegroundWindow` (e.g., Chromium/Electron briefly reporting `unsupported`,
/// `empty`, or `target_mismatch` while restoring child editor focus).
/// Strictly fail-closed: only exact transient codes, only while the exact same
/// foreground window and process lifetime remain active, and bounded by `MAX_VERIFY_CHECKS`.
fn should_retry_observe_error(
    error: &str,
    checks_done: u32,
    same_window_and_process: bool,
    simulated: bool,
) -> bool {
    if simulated || !same_window_and_process || !crate::token::retry_allowed(checks_done) {
        return false;
    }
    let Some(code) = error
        .strip_prefix("refused(")
        .and_then(|rest| rest.split_once(')').map(|(code, _)| code))
    else {
        return false;
    };
    matches!(
        code,
        "target_mismatch" | "unsupported" | "empty" | "known_empty"
    )
}

fn normalize_sidecar_error(error: &crate::sidecar::SidecarError) -> String {
    if let crate::sidecar::SidecarError::Remote { code, .. } = error
        && let Some(outcome) = crate::sidecar::outcome_for_error_code(code)
    {
        return format!("refused({})", outcome.code());
    }
    format!("refused({})", error.code())
}

fn apply_paste_begin_error(
    replacement_check: &mut serde_json::Value,
    captured: &mut CapturedTarget,
    e: &crate::clip::ClipError,
) -> Delivery {
    // Nothing was injected into the target; keep the capture proof usable
    // after all clipboard preflight / snapshot / rollback failures so the
    // user can resolve clipboard state (or retry) without capturing again.
    captured.consumed = false;
    if let crate::clip::ClipError::UnsupportedFormat { format, .. } = e {
        // This error comes from the read-only snapshot, before any clipboard write.
        if !replacement_check.is_object() {
            *replacement_check = serde_json::json!({});
        }
        replacement_check["clipboard_format_id"] = serde_json::Value::from(*format);
    }
    record_clip_diag(replacement_check, e);
    let clipboard = match e {
        crate::clip::ClipError::RestoreFailed { .. } => {
            "failed(restore_failed); original retained in memory".into()
        }
        crate::clip::ClipError::PublicationUnverified { .. } => {
            "failed(publication_unverified); original retained in memory".into()
        }
        crate::clip::ClipError::PartialPublication { .. } => {
            "publication_failed; rollback completed".into()
        }
        crate::clip::ClipError::ClipboardChanged => "newer_copy_preserved".into(),
        _ => "untouched".into(),
    };
    Delivery {
        outcome: format!("refused({})", e.code()),
        clipboard,
        inserted_events: 0,
        receipt: false,
        proof_consumed: false,
        undo_available: false,
        undo_copy_original: false,
        partial_clipboard_restore: false,
    }
}

fn record_clip_diag(replacement_check: &mut serde_json::Value, e: &crate::clip::ClipError) {
    let Some(diag) = e.diag() else {
        return;
    };
    if !replacement_check.is_object() {
        *replacement_check = serde_json::json!({});
    }
    replacement_check["clip_stage"] = serde_json::Value::from(diag.stage);
    if let Some(code) = diag.os_error {
        replacement_check["clip_os_error"] = serde_json::Value::from(code);
    }
    if let Some(wait_ms) = diag.open_wait_ms {
        replacement_check["clip_open_wait_ms"] = serde_json::Value::from(wait_ms);
    }
    if let Some(attempts) = diag.open_attempts {
        replacement_check["clip_open_attempts"] = serde_json::Value::from(attempts);
    }
    if let Some(pid) = diag.holder_pid {
        replacement_check["clip_holder_pid"] = serde_json::Value::from(pid);
    }
    if let Some(name) = diag.holder_name.as_deref() {
        replacement_check["clip_holder_name"] = serde_json::Value::from(name);
    }
    if diag.seal_rendered {
        replacement_check["clip_seal_rendered"] = serde_json::json!(true);
    }
    if diag.pre_admission_rendered {
        replacement_check["clipboard_pre_admission_rendered"] = serde_json::json!(true);
    }
    if diag.woke_for_msg {
        replacement_check["clip_woke_for_msg"] = serde_json::json!(true);
    }
}

fn record_readback_diagnostics(
    check: &mut serde_json::Value,
    diag: crate::verify::ReadbackDiagnostic,
) {
    if !check.is_object() {
        *check = serde_json::json!({});
    }
    check["readback_seen_document"] = serde_json::json!(true);
    check["readback_prefix_matched"] = serde_json::json!(diag.prefix_matched);
    check["readback_suffix_matched"] = serde_json::json!(diag.suffix_matched);
    check["readback_middle_matched"] = serde_json::json!(diag.middle_matched);
    check["readback_doc_changed_from_original"] = serde_json::json!(diag.doc_changed_from_original);
    check["readback_observed_units"] = serde_json::json!(diag.observed_units);
}

fn reconcile_capture_copy_sequence(
    copy_seq: u32,
    snapshot_initial_seq: u32,
    snapshot_seq: u32,
    live_seq_after_snapshot: u32,
) -> Option<u32> {
    if snapshot_seq == copy_seq && live_seq_after_snapshot == copy_seq {
        Some(copy_seq)
    } else if snapshot_initial_seq == copy_seq
        && snapshot_seq != copy_seq
        && live_seq_after_snapshot == snapshot_seq
    {
        Some(snapshot_seq)
    } else {
        None
    }
}

/// Focused UIA element markers that identify an embedded terminal control
/// inside a shared host window (such as VS Code's integrated xterm.js panel)
/// without matching code editors in the same window.
fn is_terminal_element(class_name: &str, automation_id: &str) -> bool {
    let class = class_name.to_ascii_lowercase();
    let auto_id = automation_id.to_ascii_lowercase();
    class.contains("xterm")
        || class.contains("terminal-input")
        || class.contains("terminal-wrapper")
        || class.contains("terminal-outer-container")
        || class.contains("terminal-canvas")
        || class.contains("integrated-terminal")
        || class.contains("jediterm")
        || auto_id.contains("workbench.panel.terminal")
        || auto_id.contains("workbench.view.terminal")
        || auto_id.contains("terminal.integrated")
        || auto_id.contains("xterm")
        || auto_id.contains("jediterm")
}

fn is_terminal_diagnostic(diagnostic: Option<&crate::json::Json>) -> bool {
    let Some(diagnostic) = diagnostic else {
        return false;
    };
    let focused = diagnostic.get("focused_element").unwrap_or(diagnostic);
    let class_name = focused
        .get("class_name")
        .and_then(crate::json::Json::as_str)
        .unwrap_or("");
    let automation_id = focused
        .get("automation_id")
        .and_then(crate::json::Json::as_str)
        .unwrap_or("");
    is_terminal_element(class_name, automation_id)
}

fn settle(paste: &mut crate::clip::PasteSession, outcome: &str, inserted: usize) -> Delivery {
    match paste.finish() {
        Ok(s) => Delivery {
            outcome: outcome.into(),
            clipboard: clipboard_verdict(s.restore),
            inserted_events: inserted,
            receipt: s.receipt,
            proof_consumed: true,
            undo_available: false,
            undo_copy_original: false,
            partial_clipboard_restore: s.partial_restore,
        },
        Err(e) => Delivery {
            outcome: outcome.into(),
            clipboard: format!("failed({})", e.code()),
            inserted_events: inserted,
            receipt: paste.receipt_observed(),
            proof_consumed: true,
            undo_available: false,
            undo_copy_original: false,
            partial_clipboard_restore: false,
        },
    }
}

enum ProcessImageCheck {
    Terminal(bool),
    AccessDenied,
    Lost,
}

fn check_terminal_process(pid: u32) -> ProcessImageCheck {
    let access_denied = windows::core::HRESULT::from_win32(ERROR_ACCESS_DENIED.0);
    let handle = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(handle) => handle,
        Err(error) if error.code() == access_denied => return ProcessImageCheck::AccessDenied,
        Err(_) => return ProcessImageCheck::Lost,
    };
    let mut path = vec![0; 32_768];
    let mut length = path.len() as u32;
    let result = unsafe {
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        result
    };
    match result {
        Ok(()) => {
            let path = String::from_utf16_lossy(&path[..length as usize]);
            ProcessImageCheck::Terminal(terminal_image(&path))
        }
        Err(error) if error.code() == access_denied => ProcessImageCheck::AccessDenied,
        Err(_) => ProcessImageCheck::Lost,
    }
}

fn terminal_image(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    // Dedicated terminal emulators are refused at process level before Ctrl+C.
    // Shared editor/terminal hosts such as VS Code rely on focused UIA element
    // inspection (`is_terminal_element`) so code editors remain usable.
    matches!(
        name.to_ascii_lowercase().as_str(),
        "windowsterminal.exe"
            | "conhost.exe"
            | "openconsole.exe"
            | "mintty.exe"
            | "putty.exe"
            | "conemu.exe"
            | "conemu64.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "tabby.exe"
            | "hyper.exe"
            | "ghostty.exe"
            | "kitty.exe"
            | "warp.exe"
            | "rio.exe"
    )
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
    #[test]
    fn copy_fallback_refuses_terminal_images_without_matching_similar_names() {
        assert!(super::terminal_image(r"C:\Tools\WezTerm\WEZTERM-GUI.EXE"));
        assert!(super::terminal_image(
            r"C:\Program Files\WindowsApps\WindowsTerminal.exe"
        ));
        assert!(super::terminal_image(r"C:\Windows\System32\conhost.exe"));
        assert!(super::terminal_image(
            r"C:\Program Files\Ghostty\ghostty.exe"
        ));
        assert!(super::terminal_image(r"C:\Tools\kitty\kitty.exe"));
        assert!(super::terminal_image(r"C:\Program Files\Warp\warp.exe"));
        assert!(super::terminal_image(r"C:\Tools\Rio\rio.exe"));
        assert!(!super::terminal_image("C:/Tools/Code/Code.exe"));
        assert!(!super::terminal_image("C:/Tools/Code/Code - Insiders.exe"));
        assert!(!super::terminal_image("C:/Tools/VSCodium/VSCodium.exe"));
        assert!(!super::terminal_image("C:/Tools/Code/CodeEditor.exe"));
        assert!(!super::terminal_image("C:/Tools/putty/notepad.exe"));
    }

    #[test]
    fn copy_fallback_refuses_focused_terminal_elements_but_allows_code_editors() {
        let xterm_diag = crate::json::Json::object(vec![(
            "focused_element",
            crate::json::Json::object(vec![
                (
                    "class_name",
                    crate::json::Json::string("xterm-helper-textarea"),
                ),
                ("automation_id", crate::json::Json::string("")),
            ]),
        )]);
        assert!(super::is_terminal_diagnostic(Some(&xterm_diag)));

        let panel_diag = crate::json::Json::object(vec![
            ("class_name", crate::json::Json::string("")),
            (
                "automation_id",
                crate::json::Json::string("workbench.panel.terminal"),
            ),
        ]);
        assert!(super::is_terminal_diagnostic(Some(&panel_diag)));

        let monaco_diag = crate::json::Json::object(vec![(
            "focused_element",
            crate::json::Json::object(vec![
                (
                    "class_name",
                    crate::json::Json::string("inputarea monaco-mouse-cursor-text"),
                ),
                (
                    "automation_id",
                    crate::json::Json::string("workbench.parts.editor"),
                ),
            ]),
        )]);
        assert!(!super::is_terminal_diagnostic(Some(&monaco_diag)));
        assert!(!super::is_terminal_diagnostic(None));
    }

    #[test]
    fn origin_matches_ignores_child_focus_hwnd_flicker() {
        let origin = (0x1000, 4242, 0x2001);
        assert!(super::origin_matches(
            origin,
            crate::focus::FocusSnapshot {
                foreground_hwnd: 0x1000,
                foreground_pid: 4242,
                focus_hwnd: 0x2001,
                focus_class: String::new(),
            }
        ));
        assert!(super::origin_matches(
            origin,
            crate::focus::FocusSnapshot {
                foreground_hwnd: 0x1000,
                foreground_pid: 4242,
                focus_hwnd: 0x9999,
                focus_class: String::new(),
            }
        ));
        assert!(!super::origin_matches(
            origin,
            crate::focus::FocusSnapshot {
                foreground_hwnd: 0x1001,
                foreground_pid: 4242,
                focus_hwnd: 0x2001,
                focus_class: String::new(),
            }
        ));
        assert!(!super::origin_matches(
            origin,
            crate::focus::FocusSnapshot {
                foreground_hwnd: 0x1000,
                foreground_pid: 9999,
                focus_hwnd: 0x2001,
                focus_class: String::new(),
            }
        ));
    }

    #[test]
    fn capture_timeout_retries_once_only_when_target_stays_stable() {
        assert_eq!(super::CAPTURE_SIDECAR_BUDGET_MS, 2_500);
        let timeout = crate::sidecar::SidecarError::Timeout {
            op: "capture".into(),
            budget_ms: super::CAPTURE_SIDECAR_BUDGET_MS,
        };
        assert!(super::should_retry_capture_timeout(
            &timeout, false, true, true, true, true
        ));
        assert!(!super::should_retry_capture_timeout(
            &timeout, true, true, true, true, true
        ));
        assert!(!super::should_retry_capture_timeout(
            &timeout, false, false, true, true, true
        ));
        assert!(!super::should_retry_capture_timeout(
            &timeout, false, true, false, true, true
        ));
        assert!(!super::should_retry_capture_timeout(
            &timeout, false, true, true, false, true
        ));
        assert!(!super::should_retry_capture_timeout(
            &timeout, false, true, true, true, false
        ));
        let hung = crate::sidecar::SidecarError::HungBroker { restarts: 3 };
        assert!(!super::should_retry_capture_timeout(
            &hung, false, true, true, true, true
        ));
        let io_err = crate::sidecar::SidecarError::Io("broken pipe".into());
        assert!(!super::should_retry_capture_timeout(
            &io_err, false, true, true, true, true
        ));
    }

    #[test]
    fn window_only_provenance_is_replaceable_and_marks_unverified_mode() {
        let make = |method: CaptureMethod, proven: bool| CapturedTarget {
            job: 7,
            document: "hello".into(),
            captured_html: None,
            trigger: 0x78,
            consumed: false,
            selection_proven: proven,
            token: TargetToken::new(
                42,
                100,
                123,
                vec![123],
                crate::token::ControlSignature::new("NonUia", "Window", ""),
                crate::token::SelectionRange::new(0, 5),
                "hello",
                "hello",
                method,
                0,
                0,
                0,
            ),
        };
        let window_only = make(CaptureMethod::ClipboardCapture, false);
        assert!(!window_only.selection_proven());
        let summary = window_only.provenance_summary();
        assert_eq!(summary["replaceable"], serde_json::json!(true));
        assert_eq!(summary["selectionVerified"], serde_json::json!(false));
        assert_eq!(
            summary["verificationMode"],
            serde_json::json!("window_only")
        );

        let uia = make(CaptureMethod::Uia, true);
        assert!(uia.selection_proven());
        let summary = uia.provenance_summary();
        assert_eq!(summary["replaceable"], serde_json::json!(true));
        assert_eq!(summary["selectionVerified"], serde_json::json!(true));
        assert_eq!(
            summary["verificationMode"],
            serde_json::json!("uia_readback")
        );
    }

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
        // Direct UIA control: target had not pasted by the deadline.
        assert_eq!(
            readback_outcome(false, true, false, true, false, false),
            "uncertain(readback_mismatch)"
        );
        assert_eq!(
            readback_outcome(true, true, false, true, false, true),
            "uncertain(readback_mismatch)"
        );
        // Direct UIA control: provider went away before the deadline.
        assert_eq!(
            readback_outcome(false, true, false, false, false, false),
            "uncertain(verify_unavailable)"
        );
        assert_eq!(
            readback_outcome(true, true, false, false, false, false),
            "uncertain(verify_unavailable)"
        );
        // Only a full chord, a counted post-injection read and a matching
        // document reach verified.
        assert_eq!(
            readback_outcome(true, true, false, true, true, false),
            "verified"
        );
        assert_eq!(
            readback_outcome(true, true, true, true, true, false),
            "verified"
        );
        // Matching text with no counted read is not proof the consumer took
        // this publication.
        assert_eq!(
            readback_outcome(false, true, false, true, true, false),
            "uncertain(no_receipt)"
        );
        // WindowOnly fallback with receipt settles cleanly as applied; zero
        // receipt stays uncertain(no_receipt).
        assert_eq!(
            readback_outcome(true, false, true, false, false, false),
            "applied"
        );
        assert_eq!(
            readback_outcome(false, false, true, false, false, false),
            "uncertain(no_receipt)"
        );
        // ClipboardCapture staging box (Google Docs hidden Edit) settles to
        // applied once receipt is observed and the staging box clears or
        // disappears, but stays uncertain if the original text is unchanged
        // or no receipt arrived.
        assert_eq!(
            readback_outcome(true, true, true, true, false, true),
            "applied"
        );
        assert_eq!(
            readback_outcome(true, true, true, false, false, false),
            "applied"
        );
        assert_eq!(
            readback_outcome(true, true, true, true, false, false),
            "uncertain(readback_mismatch)"
        );
        assert_eq!(
            readback_outcome(false, true, true, true, false, true),
            "uncertain(readback_mismatch)"
        );
    }

    #[test]
    fn cleared_staging_readback_detects_google_docs_hidden_edit_reset() {
        let cleared = crate::verify::ReadbackDiagnostic {
            prefix_matched: false,
            suffix_matched: false,
            middle_matched: false,
            doc_changed_from_original: true,
            observed_units: 1,
        };
        assert!(is_cleared_staging_readback(cleared, "\u{a0}", 773));
        assert!(is_cleared_staging_readback(cleared, " ", 773));

        // Unchanged original is never treated as a cleared staging box.
        let unchanged = crate::verify::ReadbackDiagnostic {
            doc_changed_from_original: false,
            ..cleared
        };
        assert!(!is_cleared_staging_readback(unchanged, "x", 773));

        // Non-degenerate document mismatch (> 2 units, non-empty) stays mismatch.
        let mismatch = crate::verify::ReadbackDiagnostic {
            observed_units: 750,
            ..cleared
        };
        assert!(!is_cleared_staging_readback(
            mismatch,
            "corrupted body",
            773
        ));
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
            readback_outcome(false, true, false, true, false, false),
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
            captured_html: None,
            trigger: 0x78,
            consumed: true,
            selection_proven: true,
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
        assert_eq!(
            readback_outcome(true, true, false, true, true, false),
            "verified"
        );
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
            captured_html: None,
            trigger: 0x78,
            consumed: true,
            selection_proven: true,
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

    #[test]
    fn rich_staging_selection_upgrades_only_whole_chromium_edit_selections() {
        let para = "Beitz (2003) rejects natural-rights theory.\r\nIt grounds rights.";
        // Docs staging box: whole Edit text is the selection (trailing newline tolerated).
        assert!(is_rich_staging_selection(
            "Chrome_WidgetWin_1",
            "Edit",
            &format!("{para}\r\n"),
            para
        ));
        // Partial selection inside a browser textarea stays on UIA.
        assert!(!is_rich_staging_selection(
            "Chrome_WidgetWin_1",
            "edit",
            &format!("Intro. {para}"),
            para
        ));
        // Non-Chromium hosts and non-Edit controls stay on UIA.
        assert!(!is_rich_staging_selection("Notepad", "Edit", para, para));
        assert!(!is_rich_staging_selection(
            "Chrome_WidgetWin_1",
            "Document",
            para,
            para
        ));
        assert!(!is_rich_staging_selection(
            "Chrome_WidgetWin_1",
            "Edit",
            " ",
            " "
        ));
    }

    #[test]
    fn target_check_allows_class_name_drift_only_when_runtime_id_matches() {
        let tok = TargetToken::new(
            4242,
            133_000_000_000_000_000,
            0x0000_0000_0012_3456,
            vec![42, 7],
            crate::token::ControlSignature::new("Document", "ProseMirror", "editor"),
            crate::token::SelectionRange::new(0, 5),
            "hello",
            "hello",
            crate::token::CaptureMethod::Uia,
            1,
            1,
            1_700_000_000_000,
        );
        let mut obs = LiveObservation::unknown();
        obs.element_runtime_id = Some(vec![42, 7]);
        obs.focused_control = Some(crate::token::ControlSignature::new(
            "Document",
            "ProseMirror ProseMirror-focused",
            "editor",
        ));
        assert_eq!(
            target_check(&tok, &obs)["control_signature_matches"],
            serde_json::json!(true)
        );

        obs.focused_control = Some(crate::token::ControlSignature::new(
            "Text",
            "ProseMirror ProseMirror-focused",
            "editor",
        ));
        assert_eq!(
            target_check(&tok, &obs)["control_signature_matches"],
            serde_json::json!(false)
        );

        obs.focused_control = Some(crate::token::ControlSignature::new(
            "Document",
            "ProseMirror ProseMirror-focused",
            "other-editor",
        ));
        assert_eq!(
            target_check(&tok, &obs)["control_signature_matches"],
            serde_json::json!(false)
        );

        obs.element_runtime_id = Some(vec![42, 8]);
        obs.focused_control = Some(crate::token::ControlSignature::new(
            "Document",
            "ProseMirror ProseMirror-focused",
            "editor",
        ));
        assert_eq!(
            target_check(&tok, &obs)["control_signature_matches"],
            serde_json::json!(false)
        );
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

    #[test]
    fn reconcile_capture_copy_sequence_handles_delayed_render_and_external_copy() {
        // Exact sequence match passes directly.
        assert_eq!(reconcile_capture_copy_sequence(10, 10, 10, 10), Some(10));
        // Delayed render started from copy_seq inside the snapshot lock and settled cleanly.
        assert_eq!(reconcile_capture_copy_sequence(10, 10, 12, 12), Some(12));
        // External copy happened before the snapshot opened the clipboard.
        assert_eq!(reconcile_capture_copy_sequence(10, 11, 11, 11), None);
        // External copy happened after the snapshot completed.
        assert_eq!(reconcile_capture_copy_sequence(10, 10, 12, 13), None);
    }

    #[test]
    fn capture_ambiguous_retry_predicate_respects_stability() {
        assert_eq!(CAPTURE_AMBIGUOUS_SETTLE_MS, 35);
        assert!(should_retry_capture_ambiguous(
            false, true, true, true, true
        ));
        assert!(!should_retry_capture_ambiguous(
            true, true, true, true, true
        ));
        assert!(!should_retry_capture_ambiguous(
            false, false, true, true, true
        ));
        assert!(!should_retry_capture_ambiguous(
            false, true, false, true, true
        ));
        assert!(!should_retry_capture_ambiguous(
            false, true, true, false, true
        ));
        assert!(!should_retry_capture_ambiguous(
            false, true, true, true, false
        ));
    }

    #[test]
    fn sidecar_error_normalization_maps_remote_codes_and_transport_codes() {
        assert_eq!(
            normalize_sidecar_error(&crate::sidecar::SidecarError::Timeout {
                op: "capture".into(),
                budget_ms: 2500,
            }),
            "refused(timeout)"
        );
        assert_eq!(
            normalize_sidecar_error(&crate::sidecar::SidecarError::HungBroker { restarts: 3 }),
            "refused(hung_broker)"
        );
        assert_eq!(
            normalize_sidecar_error(&crate::sidecar::SidecarError::Remote {
                code: "E_ELEVATED_TARGET".into(),
                detail: None,
            }),
            "refused(elevated)"
        );
        assert_eq!(
            normalize_sidecar_error(&crate::sidecar::SidecarError::Remote {
                code: "E_UNKNOWN_CUSTOM".into(),
                detail: None,
            }),
            "refused(remote_error)"
        );
    }

    #[test]
    fn paste_begin_error_resets_consumed_and_proof_consumed_flag() {
        let token = TargetToken::new(
            42,
            100,
            0x1234,
            vec![1, 2],
            crate::token::ControlSignature::new("Edit", "Edit", "edit"),
            crate::token::SelectionRange::new(0, 5),
            "hello",
            "hello world",
            crate::token::CaptureMethod::Uia,
            1,
            1,
            1_000,
        );
        for (err, expected_outcome, expected_clip) in [
            (
                crate::clip::ClipError::RecoveryPending { restorable: true },
                "refused(clipboard_recovery_pending)",
                "untouched",
            ),
            (
                crate::clip::ClipError::UnsupportedFormat {
                    format: 0xC123,
                    name: "Private".into(),
                },
                "refused(unsupported_clipboard_format)",
                "untouched",
            ),
            (
                crate::clip::ClipError::ClipboardChanged,
                "refused(clipboard_changed)",
                "newer_copy_preserved",
            ),
            (
                crate::clip::ClipError::SnapshotTooLarge { total: 40_000_000 },
                "refused(snapshot_too_large)",
                "untouched",
            ),
            (
                crate::clip::ClipError::MaterializationTimeout { format: None },
                "refused(materialization_timeout)",
                "untouched",
            ),
            (
                crate::clip::ClipError::Win32("OpenClipboard failed".into()),
                "refused(clipboard_error)",
                "untouched",
            ),
            (
                crate::clip::ClipError::PartialPublication {
                    written: vec!["a".into()],
                    missing: vec!["b".into()],
                },
                "refused(partial_publication)",
                "publication_failed; rollback completed",
            ),
        ] {
            let mut captured = CapturedTarget {
                job: 7,
                token: token.clone(),
                document: "hello world".into(),
                captured_html: None,
                trigger: 0x78,
                consumed: true,
                selection_proven: true,
            };
            let mut check = serde_json::json!({ "phase": "before_paste" });
            let delivery = apply_paste_begin_error(&mut check, &mut captured, &err);
            assert_eq!(delivery.outcome, expected_outcome);
            assert_eq!(delivery.clipboard, expected_clip);
            assert!(!captured.consumed);
            assert!(!delivery.proof_consumed);
            assert_eq!(delivery.proof_consumed, captured.consumed);
            if let crate::clip::ClipError::UnsupportedFormat { format, .. } = err {
                assert_eq!(check["clipboard_format_id"], serde_json::json!(format));
            }
        }
    }

    #[test]
    fn readback_mismatch_records_content_free_diagnostics() {
        let mut check = serde_json::json!({ "phase": "before_paste" });
        record_readback_diagnostics(
            &mut check,
            crate::verify::ReadbackDiagnostic {
                prefix_matched: true,
                suffix_matched: false,
                middle_matched: false,
                doc_changed_from_original: true,
                observed_units: 42,
            },
        );
        assert_eq!(check["readback_seen_document"], serde_json::json!(true));
        assert_eq!(check["readback_prefix_matched"], serde_json::json!(true));
        assert_eq!(check["readback_suffix_matched"], serde_json::json!(false));
        assert_eq!(check["readback_middle_matched"], serde_json::json!(false));
        assert_eq!(
            check["readback_doc_changed_from_original"],
            serde_json::json!(true)
        );
        assert_eq!(check["readback_observed_units"], serde_json::json!(42));
    }

    #[test]
    fn require_selection_forwards_valid_stage_and_ignores_invalid_stage() {
        let valid_reply = CaptureReply {
            outcome: CaptureOutcome::Ambiguous,
            data: None,
            diagnostic: Some(crate::json::Json::Object(vec![
                ("control_type_id".into(), crate::json::Json::Int(50004)),
                (
                    "stage".into(),
                    crate::json::Json::Str("text_pattern_ambiguous_repeated".into()),
                ),
            ])),
            error: None,
        };
        let valid_err = require_selection(&valid_reply, "capture").unwrap_err();
        assert_eq!(
            valid_err,
            "refused(ambiguous) during capture; UIA control type 50004; stage text_pattern_ambiguous_repeated"
        );

        for bad_stage in ["Has Uppercase", "too-many;delims", &"x".repeat(49), ""] {
            let reply = CaptureReply {
                outcome: CaptureOutcome::Ambiguous,
                data: None,
                diagnostic: Some(crate::json::Json::Object(vec![(
                    "stage".into(),
                    crate::json::Json::Str(bad_stage.into()),
                )])),
                error: None,
            };
            let err = require_selection(&reply, "capture").unwrap_err();
            assert_eq!(err, "refused(ambiguous) during capture");
        }
    }

    #[test]
    fn observe_retry_allows_only_transient_codes_on_same_window_within_budget() {
        assert!(should_retry_observe_error(
            "refused(unsupported) during target revalidation; UIA control type 50004; stage em_getsel_unsupported",
            1,
            true,
            false,
        ));
        assert!(should_retry_observe_error(
            "refused(target_mismatch) during target revalidation",
            2,
            true,
            false,
        ));
        assert!(should_retry_observe_error(
            "refused(empty) during target revalidation",
            3,
            true,
            false,
        ));
        assert!(should_retry_observe_error(
            "refused(known_empty) during target revalidation",
            1,
            true,
            false,
        ));
        // Exhausted retry budget or window/process change or simulated mode must fail closed.
        assert!(!should_retry_observe_error(
            "refused(unsupported)",
            crate::token::MAX_VERIFY_CHECKS,
            true,
            false,
        ));
        assert!(!should_retry_observe_error(
            "refused(unsupported)",
            1,
            false,
            false,
        ));
        assert!(!should_retry_observe_error(
            "refused(unsupported)",
            1,
            true,
            true,
        ));
        // Non-transient codes (and prefix lookalikes) must never retry.
        for non_retry in [
            "refused(unsupported_clipboard_format)",
            "refused(protected)",
            "refused(terminal)",
            "refused(elevated)",
            "refused(ambiguous)",
            "refused(multiple_ranges)",
            "refused(truncated)",
            "refused(stale_original)",
            "cancelled",
        ] {
            assert!(
                !should_retry_observe_error(non_retry, 1, true, false),
                "{non_retry} must not retry"
            );
        }
    }
}
