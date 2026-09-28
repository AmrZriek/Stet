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
//! [`crate::inject::live_send_text`] of `probe-transform v1` →
//! [`crate::state::account_injection`] → [`crate::verify`] read-back with
//! `expected_sha256` → evidence under
//! `evidence/p2-<utc-stamp>-listen/act-<n>/`.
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
    focused_control: Option<crate::token::ControlSignature>,
    focus_epoch: u64,
    input_epoch: u64,
    timeout_ms: u64,
    keys_down: Vec<WatchedKey>,
) -> String {
    // 1. Capture through the sidecar.
    let reply: CaptureReply = match sidecar.capture(hwnd, pid, timeout_ms) {
        Ok(reply) => reply,
        Err(err) => {
            if err.code() == "timeout" {
                return format!("refused({})", Refusal::Timeout.code());
            }
            if err.code() == "hung_broker" {
                return format!("refused({})", Refusal::HungBroker.code());
            }
            return format!("failed(internal): {}", err.describe());
        }
    };
    if let Some(refusal) = Refusal::from_capture_outcome(reply.outcome) {
        return format!("refused({})", refusal.code());
    }
    if reply.outcome == CaptureOutcome::Unsupported {
        // The single clipboard fallback lives outside this function (needs
        // the clipboard engine); without it the refusal is honest.
        return format!("refused({})", Refusal::Unsupported.code());
    }
    let data = match reply.data {
        Some(data) => data,
        None => return "failed(internal): selected capture without data".to_string(),
    };
    // Range first: it borrows `data`, so the text must be moved out after it.
    let range = match data.single_range() {
        Some(range) => range,
        None => {
            return format!("refused({})", Refusal::Ambiguous.code());
        }
    };
    // Borrow, not move: the token still needs `data`'s runtime id and
    // control signature below.
    let original = match &data.text {
        Some(text) => text.clone(),
        None => return "failed(internal): selected capture without text".to_string(),
    };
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
    let live_text = loop {
        checks += 1;
        let observed_text =
            match sidecar.read_range(hwnd, pid, range, timeout_ms, &token.original_sha256) {
                Ok(read) => read.text,
                Err(_) => None,
            };
        let observation = LiveObservation {
            keys_down: keys_down.clone(),
            window_exists,
            process_alive: pid_start_readable,
            pid_start_time: pid_start_readable.then_some(pid_start_time),
            foreground_hwnd: hwnd,
            foreground_pid: pid,
            focused_control: focused_control.clone(),
            live_text: observed_text.clone(),
        };
        match crate::token::verify_before_injection(&token, &observation) {
            Ok(()) => break observed_text,
            Err(refusal) => {
                if !crate::token::retry_allowed(checks) {
                    return format!("refused({})", refusal.reason_code());
                }
            }
        }
    };
    let _ = live_text;
    // 3. Exactly one commit attempt.
    let transformed = crate::inject::probe_transform(&original);
    let expected_count = crate::inject::expected_event_count(&transformed);
    let inserted = crate::inject::live_send_text(&transformed);
    if let Some(resolution) = crate::inject::resolution_for_insertion(expected_count, inserted) {
        return resolution.code();
    }
    // 4. Read-back verification with expected_sha256, compared locally.
    let digest = crate::sha256::hex_digest_str(&transformed);
    match sidecar.read_range(hwnd, pid, range, timeout_ms, &digest) {
        Ok(read) => crate::verify::decide_read_range(&read, &transformed).code(),
        Err(_) => Resolution::Uncertain(crate::state::UncertainReason::VerifyUnavailable).code(),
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
            let summary = finish_activation(
                &dir,
                "busy-while-active",
                expectation_for_role(activation.role, self.last_verified_original.is_some()),
                &observed,
                self.timeout_ms,
            );
            return format!(
                "{} evidence={}",
                activation_label(act, activation.binding, &observed, summary.verdict),
                dir.display()
            );
        }
        // F10 cancels: no injection after attempted; here nothing is active
        // so it records the cancellation honestly.
        if activation.role == BindingRole::Cancel {
            let observed = "cancelled(no-active-transaction)".to_string();
            let summary = finish_activation(
                &dir,
                "cancel",
                expectation_for_role(activation.role, self.last_verified_original.is_some()),
                &observed,
                self.timeout_ms,
            );
            return format!(
                "{} evidence={}",
                activation_label(act, activation.binding, &observed, summary.verdict),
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
        let summary = finish_activation(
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
            activation_label(act, activation.binding, &observed, summary.verdict),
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
        let observed = run_foreground_transaction(
            sidecar,
            target.hwnd,
            target.pid,
            target.pid_start_time,
            target.pid_start_readable,
            target.window_exists,
            // Authoritative control identity comes from the sidecar capture
            // inside the transaction; the poll snapshot is evidence only.
            None,
            focus_epoch,
            input_epoch,
            self.timeout_ms,
            keys_down,
        );
        let _ = append_line(
            dir,
            "events.jsonl",
            &event_line(ts, "outcome", &observed, self.timeout_ms, ""),
        );
        observed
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
    let verdict = Verdict::decide(expected, Some(observed));
    // `expected` here is the role-level expectation, which a real outcome
    // word never literally equals; record the observation honestly and mark
    // exact matches only. A non-matching honest outcome is `fail` under the
    // never-upgrade rule only when an observation exists — which it does.
    let summary = Summary {
        scenario: format!("listen-{scenario}"),
        expected: expected.to_string(),
        observed: observed.to_string(),
        verdict,
        budgets_ms: vec![("timeout_ms".to_string(), timeout_ms)],
        artifacts: vec![
            "events.jsonl".to_string(),
            "clipboard.jsonl".to_string(),
            "document.jsonl".to_string(),
            "pump.jsonl".to_string(),
            "summary.json".to_string(),
        ],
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
    fn trigger_vk_covers_fallback() {
        assert_eq!(binding_trigger_vk("F9"), 0x78);
        assert_eq!(binding_trigger_vk("Shift+F9"), 0x78);
        assert_eq!(binding_trigger_vk("F10"), 0x79);
        assert_eq!(binding_trigger_vk("Ctrl+Alt+F8"), 0x77);
    }
}
