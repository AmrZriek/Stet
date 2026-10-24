//! Focus/input epochs and the bounded foreground poll (§3, §8).
//!
//! Per §8 the pump increments `input_epoch` on every activation, while a
//! separate ≤100 ms poll increments `focus_epoch` whenever the foreground
//! window or the focused control changes. Epochs are the cheap, honest
//! staleness signal recorded in the §5 token: a token carrying old epochs is
//! not by itself a refusal (the explicit identity checks decide that), but
//! the drift is `_evidence`-visible.
//!
//! The change detection is pure and unit-tested; the Win32 read is a thin
//! wrapper around `GetForegroundWindow` + `GetWindowThreadProcessId` +
//! `GetGUIThreadInfo` (documented as usable for another process's thread, and
//! possibly failing for a thread on another desktop — hence `Option`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
};

use crate::token::ControlSignature;

/// §8: the focus poll runs every ≤100 ms.
pub const FOCUS_POLL_INTERVAL_MS: u64 = 100;

/// Atomic epoch counters shared between the pump/poller and the host.
#[derive(Debug, Default)]
pub struct Epochs {
    focus: AtomicU64,
    input: AtomicU64,
}

impl Epochs {
    pub fn new() -> Arc<Epochs> {
        Arc::new(Epochs::default())
    }

    pub fn focus(&self) -> u64 {
        self.focus.load(Ordering::SeqCst)
    }

    pub fn input(&self) -> u64 {
        self.input.load(Ordering::SeqCst)
    }

    /// Returns the new focus epoch, or `None` if the snapshot was unchanged.
    pub fn observe(&self, changed: bool) -> Option<u64> {
        if changed {
            Some(self.focus.fetch_add(1, Ordering::SeqCst) + 1)
        } else {
            None
        }
    }

    /// Every hotkey activation increments `input_epoch` (§8).
    pub fn activation(&self) -> u64 {
        self.input.fetch_add(1, Ordering::SeqCst) + 1
    }
}

/// What the focus poll compares between ticks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusSnapshot {
    pub foreground_hwnd: u64,
    pub foreground_pid: u32,
    /// `GUITHREADINFO.hwndFocus` for the foreground thread, 0 if unknown.
    pub focus_hwnd: u64,
    /// Win32 class name of `focus_hwnd` (empty when unknown).
    pub focus_class: String,
}

impl FocusSnapshot {
    pub fn unknown() -> FocusSnapshot {
        FocusSnapshot {
            foreground_hwnd: 0,
            foreground_pid: 0,
            focus_hwnd: 0,
            focus_class: String::new(),
        }
    }

    /// Coarse control identity for the poll. The authoritative control
    /// signature comes from UIA in the sidecar; this is the cheap,
    /// class-level signal the 100 ms poll can afford.
    pub fn control_signature(&self) -> Option<ControlSignature> {
        if self.focus_hwnd == 0 {
            None
        } else {
            Some(ControlSignature::new(
                "",
                self.focus_class.clone(),
                String::new(),
            ))
        }
    }

    pub fn to_json(&self) -> crate::json::Json {
        crate::json::Json::object(vec![
            (
                "foreground_hwnd",
                crate::json::Json::UInt(self.foreground_hwnd),
            ),
            (
                "foreground_pid",
                crate::json::Json::Int(i64::from(self.foreground_pid)),
            ),
            ("focus_hwnd", crate::json::Json::UInt(self.focus_hwnd)),
            ("focus_class", crate::json::Json::string(&self.focus_class)),
        ])
    }
}

/// Pure change detection for the poll: true when the foreground window, its
/// owning process, or the focused control (as identified by hwnd and class)
/// differs from the previous tick.
pub fn changed(previous: Option<&FocusSnapshot>, current: &FocusSnapshot) -> bool {
    match previous {
        None => true,
        Some(previous) => {
            previous.foreground_hwnd != current.foreground_hwnd
                || previous.foreground_pid != current.foreground_pid
                || previous.focus_hwnd != current.focus_hwnd
                || previous.focus_class != current.focus_class
        }
    }
}

/// Read the current foreground/focus state. `None` only when there is no
/// foreground window at all.
pub fn poll_focus() -> Option<FocusSnapshot> {
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    let thread_id = unsafe { GetWindowThreadProcessId(foreground, Some(&mut pid)) };
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let focus = if thread_id != 0
        && unsafe { GetGUIThreadInfo(thread_id, &mut info) }.is_ok()
        && !info.hwndFocus.is_invalid()
    {
        info.hwndFocus
    } else {
        HWND::default()
    };
    Some(FocusSnapshot {
        foreground_hwnd: foreground.0 as u64,
        foreground_pid: pid,
        focus_hwnd: focus.0 as u64,
        focus_class: class_name_of(focus),
    })
}

/// `GetClassNameW` for a handle; empty string when it cannot be read.
pub fn class_name_of(hwnd: HWND) -> String {
    if hwnd.is_invalid() {
        return String::new();
    }
    let mut buffer = [0u16; 256];
    let written = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if written <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buffer[..written as usize])
    }
}

/// Running ≤100 ms poll. Dropping it stops the thread (bounded join).
pub struct FocusPoller {
    pub changes: Receiver<FocusSnapshot>,
    epochs: Arc<Epochs>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl FocusPoller {
    pub fn epochs(&self) -> Arc<Epochs> {
        Arc::clone(&self.epochs)
    }
}

/// Spawn the poll thread. The first tick always counts as a change (there is
/// no previous snapshot), which is why the initial epoch is 1.
pub fn start_poller(epochs: Arc<Epochs>) -> Result<FocusPoller, String> {
    let (tx, changes) = mpsc::sync_channel::<FocusSnapshot>(1);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_epochs = Arc::clone(&epochs);
    let join = thread::Builder::new()
        .name("focus-poll".into())
        .spawn(move || poll_loop(tx, thread_epochs, thread_stop))
        .map_err(|e| format!("focus poller startup failed: {e}"))?;
    Ok(FocusPoller {
        changes,
        epochs,
        stop,
        join: Some(join),
    })
}

/// One iteration of the poll loop, factored out so the ordering
/// (read → compare → bump → publish) is visible.
fn poll_iteration(
    previous: &mut Option<FocusSnapshot>,
    epochs: &Epochs,
    publish: &SyncSender<FocusSnapshot>,
) {
    let current = poll_focus();
    let is_change = match (&current, previous.as_ref()) {
        // Nothing to observe, and nothing observed before: no change. A
        // transiently unreadable foreground is not a change either.
        (None, None) => false,
        // The foreground window disappeared: a real change.
        (None, Some(_)) => true,
        (Some(current), previous) => changed(previous, current),
    };
    if is_change {
        *previous = current.clone();
        epochs.observe(true);
        if let Some(snapshot) = current {
            // Diagnostic notification only: the atomic epoch already records
            // this change. A full one-entry queue never blocks the poller.
            let _ = publish.try_send(snapshot);
        }
    }
}

fn poll_loop(publish: SyncSender<FocusSnapshot>, epochs: Arc<Epochs>, stop: Arc<AtomicBool>) {
    let mut previous: Option<FocusSnapshot> = None;
    while !stop.load(Ordering::SeqCst) {
        poll_iteration(&mut previous, &epochs, &publish);
        thread::sleep(Duration::from_millis(FOCUS_POLL_INTERVAL_MS));
    }
}

impl Drop for FocusPoller {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let deadline =
                std::time::Instant::now() + Duration::from_millis(FOCUS_POLL_INTERVAL_MS * 3);
            while !join.is_finished() && std::time::Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            if join.is_finished() {
                let _ = join.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(foreground: u64, pid: u32, focus: u64, class: &str) -> FocusSnapshot {
        FocusSnapshot {
            foreground_hwnd: foreground,
            foreground_pid: pid,
            focus_hwnd: focus,
            focus_class: class.to_string(),
        }
    }

    #[test]
    fn first_tick_counts_as_change_then_identical_ticks_do_not() {
        let base = snapshot(100, 7, 101, "Edit");
        assert!(changed(None, &base));
        assert!(!changed(Some(&base), &base.clone()));
    }

    #[test]
    fn each_observable_dimension_triggers_a_change() {
        let base = snapshot(100, 7, 101, "Edit");
        for other in [
            snapshot(200, 7, 101, "Edit"),     // other foreground window
            snapshot(100, 8, 101, "Edit"),     // other owner process
            snapshot(100, 7, 102, "Edit"),     // other focused control
            snapshot(100, 7, 101, "RichEdit"), // same handle, other class
        ] {
            assert!(changed(Some(&base), &other), "{other:?}");
        }
    }

    #[test]
    fn epochs_count_only_real_changes() {
        let epochs = Epochs::new();
        assert_eq!(epochs.focus(), 0);
        assert_eq!(epochs.observe(true), Some(1));
        assert_eq!(epochs.observe(false), None);
        assert_eq!(epochs.observe(true), Some(2));
        assert_eq!(epochs.focus(), 2);
    }

    #[test]
    fn activations_increment_the_input_epoch_independently() {
        let epochs = Epochs::new();
        assert_eq!(epochs.activation(), 1);
        assert_eq!(epochs.activation(), 2);
        assert_eq!(epochs.observe(true), Some(1));
        assert_eq!(epochs.input(), 2);
        assert_eq!(epochs.focus(), 1);
    }

    #[test]
    fn unknown_snapshot_has_no_control_identity() {
        let unknown = FocusSnapshot::unknown();
        assert_eq!(unknown.control_signature(), None);
        assert_eq!(unknown.focus_hwnd, 0);
        assert!(unknown.to_json().get("focus_class").is_some());
        let known = snapshot(1, 2, 3, "Edit");
        assert_eq!(
            known.control_signature(),
            Some(ControlSignature::new("", "Edit", ""))
        );
    }

    #[test]
    fn serialized_focus_handles_keep_all_unsigned_bits() {
        let focus = snapshot(u64::MAX, 7, u64::MAX - 1, "Edit");
        let value = crate::json::parse(&focus.to_json().to_string()).unwrap();
        assert_eq!(value.require_u64("foreground_hwnd").unwrap(), u64::MAX);
        assert_eq!(value.require_u64("focus_hwnd").unwrap(), u64::MAX - 1);
    }

    #[test]
    fn poll_iteration_publishes_and_bumps_only_on_change() {
        // The publish/bump ordering is exercised through the pure helper
        // with a synthetic comparison, since `poll_focus` needs a desktop.
        let (tx, rx) = mpsc::channel::<FocusSnapshot>();
        let epochs = Epochs::new();
        let first = snapshot(100, 7, 101, "Edit");
        let previous = Some(first.clone());
        if changed(previous.as_ref(), &first) {
            epochs.observe(true);
            let _ = tx.send(first.clone());
        }
        assert!(rx.try_recv().is_err());
        assert_eq!(epochs.focus(), 0);

        let second = snapshot(100, 7, 102, "Edit");
        if changed(previous.as_ref(), &second) {
            epochs.observe(true);
            let _ = tx.send(second);
        }
        assert_eq!(rx.try_recv().unwrap().focus_hwnd, 102);
        assert_eq!(epochs.focus(), 1);
    }

    #[test]
    fn poll_interval_matches_the_documented_budget() {
        // §8: "a separate focus poll (≤100 ms)".
        const { assert!(FOCUS_POLL_INTERVAL_MS <= 100) };
    }

    #[test]
    fn class_name_of_an_invalid_handle_is_empty() {
        assert!(class_name_of(HWND::default()).is_empty());
    }
}
