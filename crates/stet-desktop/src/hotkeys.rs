//! Thread-scoped Win32 pump: one registration per configured binding.
//!
//! Bindings come from the settings document (contract §3 shortcuts) and are registered at
//! launch and changed on the same owner thread. A registration conflict rolls back the
//! previous active bindings and reports their actual status; a
//! product-level duplicate is refused before it is stored. A binding that could not be
//! registered at launch is retried on the pump thread until it succeeds, because a
//! transient conflict used to disable that key for the whole process lifetime. The current
//! registration table is shared so the host can publish a later retry. Cancellation is not
//! a separate global binding: a hotkey pressed while a correction runs cancels that
//! operation in the host, so the review keeps its explicit Cancel button and safety wording.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingRequest {
    pub id: String,
    pub binding: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingStatus {
    pub id: String,
    pub binding: String,
    pub conflict: Option<String>,
}

/// Actual registration state after a proposed change or its rollback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingUpdate {
    pub applied: bool,
    pub status: String,
    pub statuses: Vec<BindingStatus>,
    pub error: Option<String>,
}

#[cfg(any(windows, target_os = "macos", test))]
#[derive(Clone)]
struct Registered {
    slot: i32,
    request: BindingRequest,
    key: crate::shortcuts::Key,
}

#[cfg(any(windows, target_os = "macos", test))]
trait Registrar {
    fn register(&mut self, slot: i32, key: &crate::shortcuts::Key) -> Result<(), String>;
    fn unregister(&mut self, slot: i32) -> Result<(), String>;
}

#[cfg(any(windows, target_os = "macos", test))]
#[derive(Default)]
struct Registrations {
    configured: Vec<BindingRequest>,
    active: Vec<Registered>,
}

#[cfg(any(windows, target_os = "macos", test))]
impl Registrations {
    fn report(&self, applied: bool, error: Option<String>) -> BindingUpdate {
        let statuses: Vec<_> = self
            .configured
            .iter()
            .map(|request| {
                let active = self
                    .active
                    .iter()
                    .any(|registered| registered.request == *request);
                BindingStatus {
                    id: request.id.clone(),
                    binding: request.binding.clone(),
                    conflict: (!active)
                        .then(|| "This binding is not registered; use the in-app control.".into()),
                }
            })
            .collect();
        let count = statuses
            .iter()
            .filter(|status| status.conflict.is_none())
            .count();
        BindingUpdate {
            applied,
            status: format!(
                "active: {count} of {} configured bindings registered",
                statuses.len()
            ),
            statuses,
            error,
        }
    }

    fn planned(requests: &[BindingRequest]) -> Result<Vec<Registered>, String> {
        if requests.len() > crate::shortcuts::MAX_BINDINGS {
            return Err(format!(
                "At most {} shortcuts can be registered.",
                crate::shortcuts::MAX_BINDINGS
            ));
        }
        let mut planned: Vec<Registered> = Vec::new();
        for (index, request) in requests.iter().enumerate() {
            if !crate::shortcuts::IDS.contains(&request.id.as_str())
                && !crate::shortcuts::is_custom_id(&request.id)
            {
                return Err(format!("{} is not a shortcut in this build.", request.id));
            }
            let key = crate::shortcuts::parse(&request.binding)?;
            if planned
                .iter()
                .any(|known| known.request.id == request.id || known.key == key)
            {
                return Err("Duplicate shortcut id or binding; the change was not applied.".into());
            }
            planned.push(Registered {
                slot: (index + 1) as i32,
                request: request.clone(),
                key,
            });
        }
        Ok(planned)
    }

    /// Register one configured request on the pump thread. The id/slot/key checks are the same
    /// ones launch and a later retry must both apply; nothing is guessed.
    fn register_one(
        active: &mut Vec<Registered>,
        slot: i32,
        request: &BindingRequest,
        registrar: &mut impl Registrar,
    ) -> Result<(), String> {
        let key = crate::shortcuts::parse(&request.binding)?;
        if (!crate::shortcuts::IDS.contains(&request.id.as_str())
            && !crate::shortcuts::is_custom_id(&request.id))
            || active.iter().any(|known| known.request.id == request.id)
        {
            return Err("Unknown or duplicate shortcut id.".into());
        }
        if active.iter().any(|known| known.key == key) {
            return Err("This key is already assigned to another configured shortcut.".into());
        }
        if active.iter().any(|known| known.slot == slot) {
            return Err(format!("Registration slot {slot} is still occupied."));
        }
        registrar.register(slot, &key)?;
        active.push(Registered {
            slot,
            request: request.clone(),
            key,
        });
        Ok(())
    }

    /// Launch retains every binding it can register and reports individual failures.
    fn initial(
        &mut self,
        requests: Vec<BindingRequest>,
        registrar: &mut impl Registrar,
    ) -> BindingUpdate {
        if requests.len() > crate::shortcuts::MAX_BINDINGS {
            self.configured = requests;
            return self.report(
                false,
                Some(format!(
                    "At most {} shortcuts can be registered.",
                    crate::shortcuts::MAX_BINDINGS
                )),
            );
        }
        self.configured = requests;
        let mut errors = Vec::new();
        let mut outcomes = Vec::new();
        for (index, request) in self.configured.iter().enumerate() {
            let result =
                Self::register_one(&mut self.active, (index + 1) as i32, request, registrar);
            if let Err(error) = &result {
                errors.push(format!("{}: {error}", request.binding));
            }
            outcomes.push(result.err());
        }
        let mut report = self.report(
            errors.is_empty(),
            (!errors.is_empty()).then(|| errors.join(" ")),
        );
        for (status, outcome) in report.statuses.iter_mut().zip(outcomes) {
            if let Some(error) = outcome {
                status.conflict = Some(error);
            }
        }
        report
    }

    /// True while any configured binding is not registered. A binding that failed at launch is
    /// not permanent: another application holding the key at startup can release it later.
    fn retry_needed(&self) -> bool {
        self.configured.iter().any(|request| {
            !self
                .active
                .iter()
                .any(|active| active.request.id == request.id)
        })
    }

    /// Retry every configured binding that is not registered, on the owning thread. Returns a
    /// report when at least one binding was retried; the caller publishes it only if it changed.
    fn retry_missing(&mut self, registrar: &mut impl Registrar) -> Option<BindingUpdate> {
        let mut attempted = false;
        let mut errors = Vec::new();
        let mut outcomes = Vec::new();
        for (index, request) in self.configured.iter().enumerate() {
            if self
                .active
                .iter()
                .any(|active| active.request.id == request.id)
            {
                outcomes.push(None);
                continue;
            }
            attempted = true;
            match Self::register_one(&mut self.active, (index + 1) as i32, request, registrar) {
                Ok(()) => outcomes.push(None),
                Err(error) => {
                    errors.push(format!("{}: {error}", request.binding));
                    outcomes.push(Some(error));
                }
            }
        }
        if !attempted {
            return None;
        }
        let mut report = self.report(
            errors.is_empty(),
            (!errors.is_empty()).then(|| errors.join(" ")),
        );
        for (status, outcome) in report.statuses.iter_mut().zip(outcomes) {
            if let Some(error) = outcome {
                status.conflict = Some(error);
            }
        }
        Some(report)
    }

    fn remove_active(&mut self, registrar: &mut impl Registrar) -> Vec<String> {
        let mut errors = Vec::new();
        self.active
            .retain(|binding| match registrar.unregister(binding.slot) {
                Ok(()) => false,
                Err(error) => {
                    errors.push(format!(
                        "{} could not be unregistered: {error}",
                        binding.request.binding
                    ));
                    true
                }
            });
        errors
    }

    fn restore(
        &mut self,
        previous: Vec<Registered>,
        registrar: &mut impl Registrar,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        for binding in previous {
            if self
                .active
                .iter()
                .any(|active| active.request == binding.request)
            {
                continue;
            }
            if self.active.iter().any(|active| active.slot == binding.slot) {
                errors.push(format!(
                    "{} could not be restored because its registration slot is still occupied.",
                    binding.request.binding
                ));
                continue;
            }
            match registrar.register(binding.slot, &binding.key) {
                Ok(()) => self.active.push(binding),
                Err(error) => errors.push(format!(
                    "{} could not be restored: {error}",
                    binding.request.binding
                )),
            }
        }
        errors
    }

    fn replace(
        &mut self,
        requests: Vec<BindingRequest>,
        registrar: &mut impl Registrar,
    ) -> BindingUpdate {
        let planned = match Self::planned(&requests) {
            Ok(planned) => planned,
            Err(error) => return self.report(false, Some(error)),
        };
        if self.configured == requests
            && self.active.len() == planned.len()
            && planned.iter().all(|binding| {
                self.active.iter().any(|active| {
                    active.slot == binding.slot
                        && active.request == binding.request
                        && active.key == binding.key
                })
            })
        {
            return self.report(true, None);
        }
        let previous = self.active.clone();
        let mut errors = self.remove_active(registrar);
        if errors.is_empty() {
            for binding in planned {
                match registrar.register(binding.slot, &binding.key) {
                    Ok(()) => self.active.push(binding),
                    Err(error) => {
                        errors.push(format!(
                            "{} could not be registered: {error}; the saved bindings were kept.",
                            binding.request.binding
                        ));
                        break;
                    }
                }
            }
            if errors.is_empty() {
                self.configured = requests;
                return self.report(true, None);
            }
            errors.extend(self.remove_active(registrar));
        }
        errors.extend(self.restore(previous, registrar));
        self.report(false, Some(errors.join(" ")))
    }
}

pub struct HotkeyEvent {
    pub id: String,
    pub binding: String,
    pub origin: Option<stet_v2_native::FocusSnapshot>,
    /// Stamped on the pump thread so a delayed recorded press can never run a correction.
    pub recording: Option<u64>,
}

#[cfg(any(windows, target_os = "macos", test))]
#[derive(Default)]
struct Recording {
    generation: u64,
    active: Option<(u64, usize, u32)>,
    // Only pending registered hotkey presses, never text or general keyboard input.
    pending: Vec<(u32, u32, Option<u64>)>,
    closed: Vec<(u64, u32, u32)>,
}

#[cfg(any(windows, target_os = "macos", test))]
impl Recording {
    fn close(&mut self, now: u32) {
        if let Some((session, _, start)) = self.active.take() {
            self.closed.push((session, start, now));
        }
    }

    fn set(&mut self, session: u64, active: bool, window: usize, now: u32) {
        if active && session > self.generation {
            self.close(now);
            self.generation = session;
            self.active = Some((session, window, now));
        } else if !active && session >= self.generation {
            self.generation = session;
            self.close(now);
        }
    }

    fn stamp(&mut self, time: u32, key: u32, foreground: usize) {
        if self
            .active
            .is_some_and(|(_, window, _)| window != foreground || window == 0)
        {
            self.close(time);
        }
        self.pending
            .push((time, key, self.active.map(|(session, _, _)| session)));
    }

    fn message_session(&mut self, time: u32, key: u32) -> Option<u64> {
        // WM_HOTKEY is posted at the queue head. Match the newest identical input stamp.
        if let Some(index) = self
            .pending
            .iter()
            .rposition(|(pressed_at, pressed_key, _)| *pressed_at == time && *pressed_key == key)
        {
            return self.pending.remove(index).2;
        }
        // Assistive tools can post WM_HOTKEY without a low-level key callback.
        // Unattributed input inside a recording interval must never become capture.
        if let Some((session, _, _)) = self
            .closed
            .iter()
            .rev()
            .find(|(_, start, end)| time.wrapping_sub(*start) <= end.wrapping_sub(*start))
        {
            return Some(*session);
        }
        self.active
            .filter(|(_, _, start)| time.wrapping_sub(*start) < i32::MAX as u32)
            .map(|(session, _, _)| session)
    }
}

#[cfg(test)]
mod recording_tests {
    use super::Recording;

    #[test]
    fn posted_hotkeys_without_a_hook_stamp_cannot_escape_recording() {
        let mut recording = Recording::default();
        recording.set(1, true, 10, 100);
        assert_eq!(recording.message_session(110, 0x7f0000), Some(1));
        recording.set(1, false, 0, 120);
        assert_eq!(recording.message_session(115, 0x7f0000), Some(1));
        assert_eq!(recording.message_session(121, 0x7f0000), None);
        recording.set(2, true, 10, 130);
        recording.stamp(135, 0x7f0000, 20);
        assert_eq!(
            recording.message_session(135, 0x7f0000),
            None,
            "an observed external key is immediately usable"
        );
    }

    #[test]
    fn stopped_or_stale_sessions_cannot_restart_or_stop_a_new_recorder() {
        let mut recording = Recording::default();
        recording.set(2, false, 0, 0);
        recording.set(2, true, 10, 0);
        assert_eq!(recording.active, None);
        recording.set(3, true, 10, 0);
        recording.set(2, false, 0, 0);
        recording.set(1, true, 10, 0);
        assert_eq!(recording.active, Some((3, 10, 0)));
        recording.set(3, false, 0, 0);
        assert_eq!(recording.active, None);
    }

    #[test]
    fn queued_recorded_press_keeps_provenance_after_foreground_changes_before_blur() {
        let mut recording = Recording::default();
        recording.set(1, true, 10, 0);
        recording.stamp(100, 0x780000, 10);
        // The hook sees the next external press before Stop/blur runs.
        recording.stamp(101, 0x780000, 20);
        assert_eq!(recording.active, None);
        assert_eq!(recording.message_session(101, 0x780000), None);
        assert_eq!(recording.message_session(100, 0x780000), Some(1));
    }

    #[test]
    fn stop_retains_only_already_stamped_presses_and_wrap_needs_no_heuristic() {
        let mut recording = Recording::default();
        recording.set(1, true, 10, u32::MAX - 1);
        recording.stamp(u32::MAX, 0x780000, 10);
        recording.set(1, false, 0, u32::MAX);
        recording.set(2, true, 10, 0);
        recording.stamp(0, 0x790002, 10);
        assert_eq!(recording.message_session(u32::MAX, 0x780000), Some(1));
        assert_eq!(recording.message_session(0, 0x790002), Some(2));
        assert_eq!(recording.message_session(0, 0x790002), Some(2));
        assert!(recording.pending.is_empty());
    }

    #[test]
    fn equal_timestamps_keep_key_modifiers_and_newest_queue_order_separate() {
        let mut recording = Recording::default();
        recording.set(1, true, 10, 0);
        recording.stamp(100, 0x780000, 10);
        recording.set(2, true, 10, 100);
        recording.stamp(100, 0x780000, 10);
        recording.stamp(100, 0x780004, 10);
        assert_eq!(recording.message_session(100, 0x780004), Some(2));
        assert_eq!(recording.message_session(100, 0x780000), Some(2));
        assert_eq!(recording.message_session(100, 0x780000), Some(1));
    }
}
#[cfg(windows)]
mod imp {
    use super::{
        BindingRequest, BindingStatus, BindingUpdate, HotkeyEvent, Recording, Registrar,
        Registrations, matches_message,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
        VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, CallNextHookEx, GetForegroundWindow, GetMessageW, HHOOK,
        KBDLLHOOKSTRUCT, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer,
        SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP,
        WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
    };

    /// The last published registration outcome: one status line plus per-binding results.
    type RegistrationReport = (String, Vec<BindingStatus>);
    type SharedReport = Arc<Mutex<RegistrationReport>>;

    pub struct HotkeyPump {
        pub receiver: Receiver<HotkeyEvent>,
        pub status: String,
        pub statuses: Vec<BindingStatus>,
        thread_id: u32,
        join: Option<JoinHandle<()>>,
        controller: HotkeyController,
    }

    #[derive(Clone)]
    pub struct HotkeyController {
        thread_id: u32,
        commands: Sender<Command>,
        report: SharedReport,
    }

    #[derive(Default)]
    struct Completion {
        cancelled: bool,
        result: Option<BindingUpdate>,
        recording_result: Option<Result<(), String>>,
    }

    struct Command {
        bindings: Vec<BindingRequest>,
        completion: Arc<Mutex<Completion>>,
        notify: Sender<()>,
        recording: Option<RecordingChange>,
    }

    #[derive(Clone, Copy)]
    enum RecordingChange {
        Set {
            session: u64,
            active: bool,
            window: usize,
        },
        Clear,
    }

    struct HookInput {
        recording: Rc<RefCell<Recording>>,
        keys: Vec<crate::shortcuts::Key>,
        pressed: [bool; 256],
    }

    thread_local! {
        static HOOK_INPUT: RefCell<Option<HookInput>> = const { RefCell::new(None) };
    }

    // The current key is not a modifier; these held modifiers precede its input event.
    fn held_modifiers() -> u32 {
        let down = |key| unsafe { GetAsyncKeyState(key as i32) } < 0;
        (u32::from(down(VK_MENU)) * crate::shortcuts::MOD_ALT)
            | (u32::from(down(VK_CONTROL)) * crate::shortcuts::MOD_CONTROL)
            | (u32::from(down(VK_SHIFT)) * crate::shortcuts::MOD_SHIFT)
            | (u32::from(down(VK_LWIN) || down(VK_RWIN)) * crate::shortcuts::MOD_WIN)
    }

    unsafe extern "system" fn record_key(code: i32, message: WPARAM, parameter: LPARAM) -> LRESULT {
        if code == 0
            && matches!(
                message as u32,
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
            )
        {
            let key = unsafe { &*(parameter as *const KBDLLHOOKSTRUCT) };
            HOOK_INPUT.with(|input| {
                let mut input = input.borrow_mut();
                let Some(input) = input.as_mut() else {
                    return;
                };
                let index = key.vkCode as usize;
                if index >= input.pressed.len()
                    || !input
                        .keys
                        .iter()
                        .any(|known| known.virtual_key == key.vkCode)
                {
                    return;
                }
                let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if down && !input.pressed[index] {
                    let modifiers = held_modifiers();
                    if input.keys.iter().any(|known| {
                        known.virtual_key == key.vkCode
                            && known.modifiers & !crate::shortcuts::MOD_NOREPEAT == modifiers
                    }) {
                        input.recording.borrow_mut().stamp(
                            key.time,
                            (key.vkCode << 16) | modifiers,
                            unsafe { GetForegroundWindow() } as usize,
                        );
                    }
                }
                input.pressed[index] = down;
            });
        }
        // Recording never consumes input or changes another hook's behavior.
        unsafe { CallNextHookEx(core::ptr::null_mut(), code, message, parameter) }
    }

    #[derive(Default)]
    struct KeyHook {
        handle: HHOOK,
    }

    impl KeyHook {
        fn sync_keys(&self, registered: &Registrations) {
            HOOK_INPUT.with(|input| {
                if let Some(input) = input.borrow_mut().as_mut() {
                    input.keys = registered
                        .active
                        .iter()
                        .map(|entry| entry.key.clone())
                        .collect();
                }
            });
        }

        fn start(
            &mut self,
            recording: Rc<RefCell<Recording>>,
            registered: &Registrations,
        ) -> Result<(), String> {
            if !self.handle.is_null() {
                self.sync_keys(registered);
                return Ok(());
            }
            let mut input = HookInput {
                recording,
                keys: registered
                    .active
                    .iter()
                    .map(|entry| entry.key.clone())
                    .collect(),
                pressed: [false; 256],
            };
            for key in &input.keys {
                input.pressed[key.virtual_key as usize] =
                    unsafe { GetAsyncKeyState(key.virtual_key as i32) } < 0;
            }
            HOOK_INPUT.with(|slot| *slot.borrow_mut() = Some(input));
            self.handle = unsafe {
                SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(record_key),
                    GetModuleHandleW(core::ptr::null()),
                    0,
                )
            };
            if self.handle.is_null() {
                let error = unsafe { GetLastError() };
                HOOK_INPUT.with(|slot| *slot.borrow_mut() = None);
                return Err(format!(
                    "Shortcut recording could not start (Win32 error {error})."
                ));
            }
            Ok(())
        }

        fn stop(&mut self) -> Result<(), String> {
            if !self.handle.is_null() {
                if unsafe { UnhookWindowsHookEx(self.handle) } == 0 {
                    return Err(format!(
                        "Shortcut recording could not stop (Win32 error {}).",
                        unsafe { GetLastError() }
                    ));
                }
                self.handle = core::ptr::null_mut();
            }
            HOOK_INPUT.with(|slot| *slot.borrow_mut() = None);
            Ok(())
        }
    }

    impl Drop for KeyHook {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }

    fn apply_recording_command(
        command: Command,
        registered: &Registrations,
        recording: &Rc<RefCell<Recording>>,
        hook: &mut KeyHook,
    ) {
        if let Ok(mut completion) = command.completion.lock()
            && !completion.cancelled
        {
            let result = (|| {
                match command.recording.expect("recording command") {
                    RecordingChange::Set {
                        session,
                        active: true,
                        window,
                    } => {
                        if session <= recording.borrow().generation {
                            return Ok(());
                        }
                        if window == 0 || unsafe { GetForegroundWindow() } as usize != window {
                            return Err("Focus the Stet window before recording a shortcut.".into());
                        }
                        hook.start(recording.clone(), registered)?;
                        recording.borrow_mut().set(
                            session,
                            true,
                            window,
                            stet_v2_native::monotonic_ms() as u32,
                        );
                    }
                    RecordingChange::Set {
                        session,
                        active: false,
                        ..
                    } => {
                        if session < recording.borrow().generation {
                            return Ok(());
                        }
                        recording.borrow_mut().set(
                            session,
                            false,
                            0,
                            stet_v2_native::monotonic_ms() as u32,
                        );
                        hook.stop()?;
                    }
                    RecordingChange::Clear => {
                        recording
                            .borrow_mut()
                            .close(stet_v2_native::monotonic_ms() as u32);
                        hook.stop()?;
                    }
                }
                Ok(())
            })();
            completion.recording_result = Some(result);
        }
        let _ = command.notify.send(());
    }

    /// Publish a registration outcome to the shared snapshot. An unchanged outcome is not
    /// rewritten, so a retry that keeps failing cannot churn the host's state document.
    fn publish(report: &SharedReport, update: &BindingUpdate) {
        let Ok(mut current) = report.lock() else {
            return;
        };
        if current.0 == update.status && current.1 == update.statuses {
            return;
        }
        *current = (update.status.clone(), update.statuses.clone());
    }

    fn apply_command(
        command: Command,
        registered: &mut Registrations,
        registrar: &mut impl Registrar,
        report: &SharedReport,
    ) {
        let mut update = None;
        if let Ok(mut completion) = command.completion.lock()
            && !completion.cancelled
        {
            let result = registered.replace(command.bindings, registrar);
            update = Some(result.clone());
            completion.result = Some(result);
        }
        if let Some(update) = &update {
            publish(report, update);
        }
        let _ = command.notify.send(());
    }

    const WM_RECONFIGURE: u32 = 0x8000 + 31;
    /// Bounded retry configuration: 5 attempts with exponential backoff (2s, 4s, 8s, 16s, 30s).
    const MAX_HOTKEY_RETRIES: u32 = 5;
    const RETRY_BACKOFF_MS: [u32; 5] = [2_000, 4_000, 8_000, 16_000, 30_000];

    /// A missing binding is not permanent: another application can hold the key at launch and
    /// release it later, so keep a bounded timer armed while any configured binding is
    /// unregistered, stopping after 5 attempts.
    fn arm_retry_timer(
        registered: &Registrations,
        timer: &mut usize,
        attempts: &mut u32,
        report: &SharedReport,
    ) {
        if registered.retry_needed() {
            if *attempts >= MAX_HOTKEY_RETRIES {
                if *timer != 0 {
                    unsafe { KillTimer(core::ptr::null_mut(), *timer) };
                    *timer = 0;
                }
                return;
            }
            let interval = RETRY_BACKOFF_MS[(*attempts as usize).min(RETRY_BACKOFF_MS.len() - 1)];
            if *timer != 0 {
                unsafe { KillTimer(core::ptr::null_mut(), *timer) };
                *timer = 0;
            }
            // A null-window timer receives a Windows-generated ID. Retain that
            // ID for both WM_TIMER dispatch and cancellation.
            *timer = unsafe { SetTimer(core::ptr::null_mut(), 0, interval, None) };
            if *timer == 0
                && let Ok(mut status) = report.lock()
            {
                const RETRY_NOTE: &str =
                    "; automatic retry timer unavailable; save shortcuts to retry registration";
                if !status.0.contains(RETRY_NOTE) {
                    status.0.push_str(RETRY_NOTE);
                }
            }
        } else {
            *attempts = 0;
            if *timer != 0 {
                unsafe { KillTimer(core::ptr::null_mut(), *timer) };
                *timer = 0;
            }
        }
    }

    impl HotkeyPump {
        pub fn controller(&self) -> HotkeyController {
            self.controller.clone()
        }

        /// The most recent registration outcome, including a binding that a later automatic
        /// retry registered. The host publishes this so the shortcut list cannot keep claiming
        /// a failure that no longer exists.
        pub fn registration(&self) -> RegistrationReport {
            self.controller.registration()
        }
    }

    impl HotkeyController {
        pub fn set_recording(
            &self,
            session: u64,
            active: bool,
            window: usize,
        ) -> Result<(), String> {
            if self.thread_id == 0 {
                return Err("The global hotkey pump is unavailable.".into());
            }
            let completion = Arc::new(Mutex::new(Completion::default()));
            let (notify, ready) = mpsc::channel();
            self.commands
                .send(Command {
                    bindings: Vec::new(),
                    recording: Some(RecordingChange::Set {
                        session,
                        active,
                        window,
                    }),
                    completion: completion.clone(),
                    notify,
                })
                .map_err(|_| "Shortcut recording is unavailable.")?;
            if unsafe { PostThreadMessageW(self.thread_id, WM_RECONFIGURE, 0, 0) } != 0 {
                let _ = ready.recv_timeout(READY_TIMEOUT);
            }
            let mut completion = completion
                .lock()
                .map_err(|_| "Shortcut recording failed.")?;
            if let Some(result) = completion.recording_result.take() {
                return result;
            }
            completion.cancelled = true;
            Err("Shortcut recording did not start or stop; try focusing the field again.".into())
        }

        pub fn clear_recording(&self) {
            let (notify, _) = mpsc::channel();
            let _ = self.commands.send(Command {
                bindings: Vec::new(),
                recording: Some(RecordingChange::Clear),
                completion: Arc::new(Mutex::new(Completion::default())),
                notify,
            });
            unsafe { PostThreadMessageW(self.thread_id, WM_RECONFIGURE, 0, 0) };
        }
        /// The current registration outcome, readable from any thread.
        pub fn registration(&self) -> RegistrationReport {
            self.report
                .lock()
                .map(|report| report.clone())
                .unwrap_or_else(|_| {
                    (
                        "error: the hotkey registration state is unavailable".to_string(),
                        Vec::new(),
                    )
                })
        }

        /// Register before saving. A refused update reports the restored binding table.
        /// If a wait expires, the shared completion lock prevents a delayed application.
        pub fn reconfigure(&self, bindings: Vec<BindingRequest>) -> Result<BindingUpdate, String> {
            if self.thread_id == 0 {
                return Err("The global hotkey pump is unavailable.".into());
            }
            let completion = Arc::new(Mutex::new(Completion::default()));
            let (notify, ready) = mpsc::channel();
            self.commands
                .send(Command {
                    bindings,
                    recording: None,
                    completion: completion.clone(),
                    notify,
                })
                .map_err(|_| "The global hotkey pump is busy or stopped.".to_string())?;
            let posted = unsafe { PostThreadMessageW(self.thread_id, WM_RECONFIGURE, 0, 0) } != 0;
            if posted {
                let _ = ready.recv_timeout(READY_TIMEOUT);
            }
            let mut state = completion
                .lock()
                .map_err(|_| "The hotkey update failed.".to_string())?;
            if let Some(result) = state.result.take() {
                return Ok(result);
            }
            state.cancelled = true;
            Err(
                "The global hotkey pump did not apply the change; the saved bindings were kept."
                    .into(),
            )
        }
    }

    /// A raw \`Win32 error 1409\` tells the owner nothing. Windows reserves keys for itself and
    /// every other running application competes for the same combinations, so the two failures
    /// that actually happen are named in plain language.
    fn describe_registration_error(code: u32) -> String {
        match code {
            1409 => "another program already owns this key; Stet keeps retrying, or choose a different key"
                .to_owned(),
            1400 | 87 | 1401 => "Windows refused this combination as invalid".to_owned(),
            other => format!("Windows rejected this key (Win32 error {other})"),
        }
    }

    struct Win32Registrar;
    impl Registrar for Win32Registrar {
        fn register(&mut self, slot: i32, key: &crate::shortcuts::Key) -> Result<(), String> {
            if unsafe {
                RegisterHotKey(core::ptr::null_mut(), slot, key.modifiers, key.virtual_key)
            } != 0
            {
                Ok(())
            } else {
                Err(describe_registration_error(unsafe { GetLastError() }))
            }
        }
        fn unregister(&mut self, slot: i32) -> Result<(), String> {
            if unsafe { UnregisterHotKey(core::ptr::null_mut(), slot) } != 0 {
                Ok(())
            } else {
                Err(format!("Win32 error {}", unsafe { GetLastError() }))
            }
        }
    }

    const READY_TIMEOUT: Duration = Duration::from_secs(2);
    const DROP_JOIN_TIMEOUT: Duration = Duration::from_secs(1);

    /// (pump thread id, optional (status text, per-binding outcomes)).
    type PumpReport = (u32, Option<(String, Vec<BindingStatus>)>);

    pub fn start(bindings: Vec<BindingRequest>) -> HotkeyPump {
        let (event_tx, receiver) = mpsc::channel::<HotkeyEvent>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<PumpReport>(0);
        // Unbounded: a command that could not be delivered must never occupy the only slot and
        // wedge every later shortcut change. A cancelled command is a no-op on the owner thread.
        let (commands, command_rx) = mpsc::channel::<Command>();
        let report = Arc::new(Mutex::new((
            "error: pump thread did not report readiness".to_string(),
            Vec::new(),
        )));
        let pump_report = report.clone();
        let planned = bindings.clone();
        let join = match thread::Builder::new()
            .name("hotkey-pump".into())
            .spawn(move || pump_thread(planned, event_tx, ready_tx, command_rx, pump_report))
        {
            Ok(join) => Some(join),
            Err(error) => {
                let status = format!("error: failed to spawn hotkey pump thread: {error}");
                let statuses: Vec<BindingStatus> = bindings
                    .into_iter()
                    .map(|binding| BindingStatus {
                        id: binding.id,
                        binding: binding.binding,
                        conflict: Some("the hotkey thread could not start".into()),
                    })
                    .collect();
                if let Ok(mut current) = report.lock() {
                    *current = (status.clone(), statuses.clone());
                }
                return HotkeyPump {
                    receiver,
                    status,
                    statuses,
                    thread_id: 0,
                    join: None,
                    controller: HotkeyController {
                        thread_id: 0,
                        commands,
                        report,
                    },
                };
            }
        };
        let mut thread_id = 0;
        if let Ok((id, _)) = ready_rx.recv_timeout(READY_TIMEOUT) {
            thread_id = id;
        }
        let mut status = "error: pump thread did not report readiness".to_string();
        let mut statuses = Vec::new();
        if let Ok((id, reported)) = ready_rx.recv_timeout(READY_TIMEOUT) {
            thread_id = id;
            if let Some((text, reported)) = reported {
                status = text;
                statuses = reported;
            }
        }
        if let Ok(mut current) = report.lock() {
            *current = (status.clone(), statuses.clone());
        }
        HotkeyPump {
            receiver,
            status,
            statuses,
            thread_id,
            join,
            controller: HotkeyController {
                thread_id,
                commands,
                report,
            },
        }
    }

    fn pump_thread(
        bindings: Vec<BindingRequest>,
        event_tx: Sender<HotkeyEvent>,
        ready_tx: SyncSender<PumpReport>,
        commands: Receiver<Command>,
        report: SharedReport,
    ) {
        let thread_id = unsafe { GetCurrentThreadId() };
        if ready_tx.send((thread_id, None)).is_err() {
            return;
        }
        let hwnd: HWND = core::ptr::null_mut();
        let mut registered = Registrations::default();
        let mut registrar = Win32Registrar;
        let initial = registered.initial(bindings, &mut registrar);
        publish(&report, &initial);
        unsafe {
            PeekMessageW(
                &mut MSG::default(),
                core::ptr::null_mut(),
                0,
                0,
                PM_NOREMOVE,
            );
        }
        if ready_tx
            .send((thread_id, Some((initial.status, initial.statuses))))
            .is_err()
        {
            registered.remove_active(&mut registrar);
            return;
        }
        let mut retry_timer = 0;
        let mut retry_attempts: u32 = 0;
        let recording = Rc::new(RefCell::new(Recording::default()));
        let mut key_hook = KeyHook::default();
        arm_retry_timer(&registered, &mut retry_timer, &mut retry_attempts, &report);
        let mut msg = MSG::default();
        loop {
            let got = unsafe { GetMessageW(&mut msg, hwnd, 0, 0) };
            if got <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                let slot = msg.wParam as i32;
                let recorded = recording
                    .borrow_mut()
                    .message_session(msg.time, msg.lParam as u32);
                if let Some(binding) = registered
                    .active
                    .iter()
                    .find(|known| known.slot == slot && matches_message(&known.key, msg.lParam))
                {
                    if recorded.is_none() {
                        // Retain foreground-activation permission across slow UIA/clipboard capture before `show()`.
                        unsafe {
                            AllowSetForegroundWindow(GetCurrentProcessId());
                        }
                    }
                    let _ = event_tx.send(HotkeyEvent {
                        id: binding.request.id.clone(),
                        binding: binding.request.binding.clone(),
                        origin: stet_v2_native::poll_focus(),
                        recording: recorded,
                    });
                }
            } else if msg.message == WM_RECONFIGURE {
                while let Ok(command) = commands.try_recv() {
                    if command.recording.is_some() {
                        apply_recording_command(command, &registered, &recording, &mut key_hook);
                    } else {
                        apply_command(command, &mut registered, &mut registrar, &report);
                        key_hook.sync_keys(&registered);
                        retry_attempts = 0;
                        arm_retry_timer(
                            &registered,
                            &mut retry_timer,
                            &mut retry_attempts,
                            &report,
                        );
                    }
                }
            } else if msg.message == WM_TIMER && retry_timer != 0 && msg.wParam == retry_timer {
                retry_attempts += 1;
                if let Some(update) = registered.retry_missing(&mut registrar) {
                    publish(&report, &update);
                    key_hook.sync_keys(&registered);
                }
                arm_retry_timer(&registered, &mut retry_timer, &mut retry_attempts, &report);
            }
            let mut queued = MSG::default();
            if unsafe { PeekMessageW(&mut queued, hwnd, WM_HOTKEY, WM_HOTKEY, PM_NOREMOVE) } == 0 {
                recording.borrow_mut().closed.clear();
            }
        }
        if retry_timer != 0 {
            unsafe { KillTimer(hwnd, retry_timer) };
        }
        registered.remove_active(&mut registrar);
    }

    impl Drop for HotkeyPump {
        fn drop(&mut self) {
            if self.thread_id != 0 {
                unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
            }
            if let Some(join) = self.join.take() {
                let deadline = Instant::now() + DROP_JOIN_TIMEOUT;
                while !join.is_finished() && Instant::now() < deadline {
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

        #[test]
        fn native_recorder_hook_installs_and_unhooks_without_registering_or_consuming_input() {
            let recording = Rc::new(RefCell::new(Recording::default()));
            let mut hook = KeyHook::default();
            hook.start(recording.clone(), &Registrations::default())
                .unwrap();
            assert!(!hook.handle.is_null());
            assert!(recording.borrow().active.is_none());
            assert!(recording.borrow().pending.is_empty());
            hook.stop().unwrap();
            assert!(hook.handle.is_null());
            HOOK_INPUT.with(|input| assert!(input.borrow().is_none()));
        }

        #[test]
        fn recorder_start_is_refused_without_foreground_and_expired_starts_are_noops() {
            for cancelled in [false, true] {
                let completion = Arc::new(Mutex::new(Completion {
                    cancelled,
                    ..Completion::default()
                }));
                let (notify, ready) = mpsc::channel();
                let command = Command {
                    bindings: Vec::new(),
                    recording: Some(RecordingChange::Set {
                        session: 1,
                        active: true,
                        window: 0,
                    }),
                    completion: completion.clone(),
                    notify,
                };
                let recording = Rc::new(RefCell::new(Recording::default()));
                let mut hook = KeyHook::default();
                apply_recording_command(command, &Registrations::default(), &recording, &mut hook);
                ready.recv().unwrap();
                assert!(hook.handle.is_null());
                assert!(recording.borrow().active.is_none());
                let completion = completion.lock().unwrap();
                if cancelled {
                    assert!(completion.recording_result.is_none());
                } else {
                    assert!(completion.recording_result.as_ref().unwrap().is_err());
                }
            }
        }

        struct NoRegistration;
        impl Registrar for NoRegistration {
            fn register(&mut self, _: i32, _: &crate::shortcuts::Key) -> Result<(), String> {
                panic!("an expired command must never register a hotkey");
            }
            fn unregister(&mut self, _: i32) -> Result<(), String> {
                panic!("an expired command must never unregister a hotkey");
            }
        }

        #[test]
        fn expired_queued_update_cannot_change_registration_later() {
            let completion = Arc::new(Mutex::new(Completion {
                cancelled: true,
                result: None,
                recording_result: None,
            }));
            let (notify, ready) = mpsc::channel();
            let command = Command {
                recording: None,
                bindings: vec![BindingRequest {
                    id: "review".into(),
                    binding: "F11".into(),
                }],
                completion: completion.clone(),
                notify,
            };
            let mut registered = Registrations::default();
            let report = Arc::new(Mutex::new((String::new(), Vec::new())));
            apply_command(command, &mut registered, &mut NoRegistration, &report);
            ready.recv().unwrap();
            assert!(completion.lock().unwrap().result.is_none());
            assert!(registered.configured.is_empty());
            assert!(registered.active.is_empty());
            assert!(
                report.lock().unwrap().0.is_empty(),
                "an expired command must not publish a registration outcome"
            );
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::{BindingRequest, BindingStatus, BindingUpdate, HotkeyEvent};
    use std::sync::mpsc::{self, Receiver};

    pub struct HotkeyPump {
        pub receiver: Receiver<HotkeyEvent>,
        pub status: String,
        pub statuses: Vec<BindingStatus>,
    }

    #[derive(Clone)]
    pub struct HotkeyController;
    impl HotkeyController {
        pub fn set_recording(&self, _: u64, _: bool, _: usize) -> Result<(), String> {
            Err("Global hotkeys require Windows or macOS.".into())
        }
        pub fn clear_recording(&self) {}
        pub fn reconfigure(&self, _: Vec<BindingRequest>) -> Result<BindingUpdate, String> {
            Err("Global hotkeys require Windows or macOS.".into())
        }
        pub fn registration(&self) -> (String, Vec<BindingStatus>) {
            (
                "unavailable: global hotkeys require Windows or macOS; no binding registered"
                    .to_string(),
                Vec::new(),
            )
        }
    }
    impl HotkeyPump {
        pub fn controller(&self) -> HotkeyController {
            HotkeyController
        }
        pub fn registration(&self) -> (String, Vec<BindingStatus>) {
            (self.status.clone(), self.statuses.clone())
        }
    }

    pub fn start(bindings: Vec<BindingRequest>) -> HotkeyPump {
        let (_, receiver) = mpsc::channel::<HotkeyEvent>();
        HotkeyPump {
            receiver,
            status: "unavailable: global hotkeys require Windows or macOS; no binding registered"
                .to_string(),
            statuses: bindings
                .into_iter()
                .map(|binding| BindingStatus {
                    id: binding.id,
                    binding: binding.binding,
                    conflict: Some("global hotkeys require Windows or macOS".into()),
                })
                .collect(),
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{BindingRequest, BindingStatus, BindingUpdate, HotkeyEvent, Registrations};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender, sync_channel};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    type CFMachPortRef = *mut c_void;
    type CFRunLoopSourceRef = *mut c_void;
    type CFRunLoopRef = *mut c_void;
    type CFStringRef = *const c_void;
    type CGEventRef = *mut c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFMachPortCreateRunLoopSource(
            allocator: *const c_void,
            port: CFMachPortRef,
            order: isize,
        ) -> CFRunLoopSourceRef;
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopAddSource(
            run_loop: CFRunLoopRef,
            source: CFRunLoopSourceRef,
            mode: CFStringRef,
        );
        fn CFRunLoopRunInMode(
            mode: CFStringRef,
            seconds: f64,
            return_after_source_handled: u8,
        ) -> i32;
        fn CFRunLoopStop(run_loop: CFRunLoopRef);
        fn CFRelease(value: *const c_void);
        static kCFRunLoopCommonModes: CFStringRef;
        static kCFRunLoopDefaultMode: CFStringRef;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: u64,
            callback: extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef,
            user_info: *mut c_void,
        ) -> CFMachPortRef;
        fn CGEventTapEnable(port: CFMachPortRef, enable: bool);
        fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
        fn CGEventGetFlags(event: CGEventRef) -> u64;
    }

    const CG_EVENT_KEY_DOWN: u32 = 10;
    const CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
    const CG_KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;
    const CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
    const CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

    const CG_FLAG_SHIFT: u64 = 0x0002_0000;
    const CG_FLAG_CONTROL: u64 = 0x0004_0000;
    const CG_FLAG_ALTERNATE: u64 = 0x0008_0000;
    const CG_FLAG_COMMAND: u64 = 0x0010_0000;

    /// macOS virtual keycode -> Windows virtual-key code used by `shortcuts::parse`.
    fn mac_key_to_virtual_key(keycode: u16) -> Option<u32> {
        let fkey = match keycode {
            122 => Some(1),
            120 => Some(2),
            99 => Some(3),
            118 => Some(4),
            96 => Some(5),
            97 => Some(6),
            98 => Some(7),
            100 => Some(8),
            101 => Some(9),
            109 => Some(10),
            103 => Some(11),
            111 => Some(12),
            105 => Some(13),
            107 => Some(14),
            113 => Some(15),
            106 => Some(16),
            64 => Some(17),
            79 => Some(18),
            80 => Some(19),
            90 => Some(20),
            _ => None,
        };
        if let Some(number) = fkey {
            return Some(0x70 + number - 1);
        }
        match keycode {
            0x00 => Some(0x41),
            0x01 => Some(0x53),
            0x02 => Some(0x44),
            0x03 => Some(0x46),
            0x04 => Some(0x48),
            0x05 => Some(0x47),
            0x06 => Some(0x5A),
            0x07 => Some(0x58),
            0x08 => Some(0x43),
            0x09 => Some(0x56),
            0x0B => Some(0x42),
            0x0C => Some(0x51),
            0x0D => Some(0x57),
            0x0E => Some(0x45),
            0x0F => Some(0x52),
            0x10 => Some(0x59),
            0x11 => Some(0x54),
            0x12 => Some(0x31),
            0x13 => Some(0x32),
            0x14 => Some(0x33),
            0x15 => Some(0x34),
            0x16 => Some(0x36),
            0x17 => Some(0x35),
            0x19 => Some(0x39),
            0x1A => Some(0x37),
            0x1C => Some(0x38),
            0x1D => Some(0x30),
            0x1F => Some(0x4F),
            0x20 => Some(0x55),
            0x22 => Some(0x49),
            0x23 => Some(0x50),
            0x25 => Some(0x4C),
            0x26 => Some(0x4A),
            0x28 => Some(0x4B),
            0x2D => Some(0x4E),
            0x2E => Some(0x4D),
            _ => None,
        }
    }

    fn chord_modifiers(flags: u64) -> u32 {
        let mut modifiers = crate::shortcuts::MOD_NOREPEAT;
        if flags & CG_FLAG_CONTROL != 0 {
            modifiers |= crate::shortcuts::MOD_CONTROL;
        }
        if flags & CG_FLAG_ALTERNATE != 0 {
            modifiers |= crate::shortcuts::MOD_ALT;
        }
        if flags & CG_FLAG_SHIFT != 0 {
            modifiers |= crate::shortcuts::MOD_SHIFT;
        }
        if flags & CG_FLAG_COMMAND != 0 {
            modifiers |= crate::shortcuts::MOD_WIN;
        }
        modifiers
    }

    fn canonical_binding(flags: u64, virtual_key: u32) -> String {
        let mut parts: Vec<String> = Vec::new();
        if flags & CG_FLAG_CONTROL != 0 {
            parts.push("Ctrl".into());
        }
        if flags & CG_FLAG_ALTERNATE != 0 {
            parts.push("Alt".into());
        }
        if flags & CG_FLAG_SHIFT != 0 {
            parts.push("Shift".into());
        }
        if flags & CG_FLAG_COMMAND != 0 {
            parts.push(crate::shortcuts::primary_modifier_label().into());
        }
        let name = if (0x70..=0x87).contains(&virtual_key) {
            format!("F{}", virtual_key - 0x70 + 1)
        } else {
            char::from_u32(virtual_key)
                .map(|character| character.to_ascii_uppercase().to_string())
                .unwrap_or_default()
        };
        parts.push(name);
        parts.join("+")
    }

    struct TapState {
        active: Vec<super::Registered>,
        configured: Vec<BindingRequest>,
        recording: Option<u64>,
        armed: bool,
        status: String,
        statuses: Vec<BindingStatus>,
    }

    struct TapContext {
        state: Arc<Mutex<TapState>>,
        sender: Sender<HotkeyEvent>,
        tap: AtomicPtr<c_void>,
    }

    fn statuses_for(
        configured: &[BindingRequest],
        active: &[super::Registered],
    ) -> Vec<BindingStatus> {
        configured
            .iter()
            .map(|request| {
                let registered = active.iter().any(|known| known.request == *request);
                BindingStatus {
                    id: request.id.clone(),
                    binding: request.binding.clone(),
                    conflict: (!registered)
                        .then(|| "This binding is not registered; use the in-app control.".into()),
                }
            })
            .collect()
    }

    fn update_status(state: &mut TapState) {
        let effective: &[super::Registered] = if state.armed { &state.active } else { &[] };
        let active_count = state
            .configured
            .iter()
            .filter(|request| effective.iter().any(|known| known.request == **request))
            .count();
        state.statuses = statuses_for(&state.configured, effective);
        state.status = if state.armed {
            format!(
                "active: {active_count} of {} configured bindings registered",
                state.configured.len()
            )
        } else {
            format!(
                "unavailable: grant Accessibility permission to Stet to enable global shortcuts ({active_count} of {} configured bindings active)",
                state.configured.len()
            )
        };
    }

    extern "C" fn tap_callback(
        _proxy: *mut c_void,
        event_type: u32,
        event: CGEventRef,
        user_info: *mut c_void,
    ) -> CGEventRef {
        let context = unsafe { &*(user_info as *const TapContext) };
        if event_type == CG_EVENT_TAP_DISABLED_BY_TIMEOUT
            || event_type == CG_EVENT_TAP_DISABLED_BY_USER_INPUT
        {
            let port = context.tap.load(Ordering::SeqCst);
            if !port.is_null() {
                unsafe { CGEventTapEnable(port, true) };
            }
            return event;
        }
        if event_type != CG_EVENT_KEY_DOWN {
            return event;
        }
        let autorepeat =
            unsafe { CGEventGetIntegerValueField(event, CG_KEYBOARD_EVENT_AUTOREPEAT) } != 0;
        if autorepeat {
            return event;
        }
        let keycode =
            unsafe { CGEventGetIntegerValueField(event, CG_KEYBOARD_EVENT_KEYCODE) } as u16;
        let flags = unsafe { CGEventGetFlags(event) };
        let Some(virtual_key) = mac_key_to_virtual_key(keycode) else {
            return event;
        };
        let modifiers = chord_modifiers(flags);
        let mut outgoing: Option<HotkeyEvent> = None;
        if let Ok(mut state) = context.state.lock() {
            if let Some(session) = state.recording {
                state.recording = None;
                outgoing = Some(HotkeyEvent {
                    id: "recording".into(),
                    binding: canonical_binding(flags, virtual_key),
                    origin: stet_v2_native::poll_focus(),
                    recording: Some(session),
                });
            } else if let Some(active) = state.active.iter().find(|known| {
                known.key.virtual_key == virtual_key
                    && known.key.modifiers & !crate::shortcuts::MOD_NOREPEAT
                        == modifiers & !crate::shortcuts::MOD_NOREPEAT
            }) {
                outgoing = Some(HotkeyEvent {
                    id: active.request.id.clone(),
                    binding: active.request.binding.clone(),
                    origin: stet_v2_native::poll_focus(),
                    recording: None,
                });
            }
        }
        if let Some(hotkey) = outgoing {
            let _ = context.sender.send(hotkey);
        }
        event
    }

    pub struct HotkeyPump {
        pub receiver: Receiver<HotkeyEvent>,
        pub status: String,
        pub statuses: Vec<BindingStatus>,
        state: Arc<Mutex<TapState>>,
        stop: Arc<AtomicBool>,
        run_loop: Arc<Mutex<Option<usize>>>,
        join: Option<JoinHandle<()>>,
    }

    impl Drop for HotkeyPump {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Ok(guard) = self.run_loop.lock()
                && let Some(run_loop) = *guard
            {
                unsafe { CFRunLoopStop(run_loop as CFRunLoopRef) };
            }
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    #[derive(Clone)]
    pub struct HotkeyController {
        state: Arc<Mutex<TapState>>,
    }

    impl HotkeyController {
        pub fn set_recording(
            &self,
            session: u64,
            active: bool,
            _window: usize,
        ) -> Result<(), String> {
            let Ok(mut state) = self.state.lock() else {
                return Err("Shortcut recorder is unavailable.".into());
            };
            if active && !stet_v2_native::accessibility_trusted(false) {
                return Err(
                    "Shortcuts are unavailable until Accessibility permission is granted.".into(),
                );
            }
            state.recording = active.then_some(session);
            Ok(())
        }
        pub fn clear_recording(&self) {
            if let Ok(mut state) = self.state.lock() {
                state.recording = None;
            }
        }
        pub fn reconfigure(&self, requests: Vec<BindingRequest>) -> Result<BindingUpdate, String> {
            let planned = Registrations::planned(&requests)?;
            let Ok(mut state) = self.state.lock() else {
                return Err("Shortcut state is unavailable.".into());
            };
            state.active = planned;
            state.configured = requests;
            update_status(&mut state);
            let statuses = state.statuses.clone();
            let status = state.status.clone();
            Ok(BindingUpdate {
                applied: true,
                status,
                statuses,
                error: None,
            })
        }
        pub fn registration(&self) -> (String, Vec<BindingStatus>) {
            self.state
                .lock()
                .map(|state| (state.status.clone(), state.statuses.clone()))
                .unwrap_or_else(|_| ("error: shortcut state is unavailable".into(), Vec::new()))
        }
    }

    impl HotkeyPump {
        pub fn controller(&self) -> HotkeyController {
            HotkeyController {
                state: Arc::clone(&self.state),
            }
        }
        pub fn registration(&self) -> (String, Vec<BindingStatus>) {
            self.controller().registration()
        }
    }

    const READY_TIMEOUT: Duration = Duration::from_secs(2);

    pub fn start(bindings: Vec<BindingRequest>) -> HotkeyPump {
        let (event_tx, receiver) = mpsc::channel::<HotkeyEvent>();
        let planned = Registrations::planned(&bindings).unwrap_or_default();
        let (initial_status, initial_statuses) = {
            let active: Vec<BindingStatus> = statuses_for(&bindings, &[]);
            let status = format!(
                "unavailable: grant Accessibility permission to Stet to enable global shortcuts (0 of {} configured bindings active)",
                bindings.len()
            );
            (status, active)
        };
        let state = Arc::new(Mutex::new(TapState {
            active: planned,
            configured: bindings,
            recording: None,
            armed: false,
            status: initial_status.clone(),
            statuses: initial_statuses.clone(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let run_loop_slot = Arc::new(Mutex::new(None));
        let (ready_tx, ready_rx) = sync_channel::<()>(1);
        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let thread_run_loop = Arc::clone(&run_loop_slot);
        let join = thread::Builder::new()
            .name("hotkey-pump".into())
            .spawn(move || {
                // Ask TCC once through the normal prompt so the owner knows why
                // global shortcuts are inactive. TCC is never bypassed.
                if !stet_v2_native::accessibility_trusted(false) {
                    let _ = stet_v2_native::accessibility_trusted(true);
                }
                loop {
                    if thread_stop.load(Ordering::SeqCst) {
                        let _ = ready_tx.send(());
                        return;
                    }
                    if stet_v2_native::accessibility_trusted(false) {
                        break;
                    }
                    let _ = ready_tx.try_send(());
                    thread::sleep(Duration::from_millis(250));
                }
                let mask: u64 = 1 << CG_EVENT_KEY_DOWN;
                let context = Box::new(TapContext {
                    state: Arc::clone(&thread_state),
                    sender: event_tx,
                    tap: AtomicPtr::new(std::ptr::null_mut()),
                });
                let context_ptr = Box::into_raw(context);
                let port = unsafe {
                    let listen =
                        CGEventTapCreate(1, 0, 1, mask, tap_callback, context_ptr as *mut c_void);
                    if listen.is_null() {
                        CGEventTapCreate(1, 0, 0, mask, tap_callback, context_ptr as *mut c_void)
                    } else {
                        listen
                    }
                };
                if port.is_null() {
                    unsafe { drop(Box::from_raw(context_ptr)) };
                    let _ = ready_tx.send(());
                    if let Ok(mut state) = thread_state.lock() {
                        state.armed = false;
                        update_status(&mut state);
                    }
                    return;
                }
                unsafe { (*context_ptr).tap.store(port, Ordering::SeqCst) };
                unsafe {
                    let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
                    let run_loop = CFRunLoopGetCurrent();
                    if let Ok(mut guard) = thread_run_loop.lock() {
                        *guard = Some(run_loop as usize);
                    }
                    if !thread_stop.load(Ordering::SeqCst) {
                        CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
                        CGEventTapEnable(port, true);
                        if let Ok(mut state) = thread_state.lock() {
                            state.armed = true;
                            update_status(&mut state);
                        }
                        let _ = ready_tx.try_send(());
                        while !thread_stop.load(Ordering::SeqCst) {
                            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 0);
                        }
                    } else {
                        let _ = ready_tx.try_send(());
                    }
                    if let Ok(mut guard) = thread_run_loop.lock() {
                        *guard = None;
                    }
                    CFRelease(source as *const c_void);
                    CFRelease(port as *const c_void);
                }
                unsafe { drop(Box::from_raw(context_ptr)) };
            })
            .ok();
        let _ = ready_rx.recv_timeout(READY_TIMEOUT);
        // Re-read the status after readiness; the tap may have armed immediately.
        let (status, statuses) = state
            .lock()
            .map(|state| (state.status.clone(), state.statuses.clone()))
            .unwrap_or((initial_status, initial_statuses));
        HotkeyPump {
            receiver,
            status,
            statuses,
            state,
            stop,
            run_loop: run_loop_slot,
            join,
        }
    }
}

pub use imp::{HotkeyController, HotkeyPump, start};

#[cfg(any(windows, target_os = "macos", test))]
fn matches_message(key: &crate::shortcuts::Key, parameter: isize) -> bool {
    let parameter = parameter as u32;
    let modifiers = parameter & 0xffff;
    let virtual_key = (parameter >> 16) & 0xffff;
    virtual_key == key.virtual_key && modifiers == key.modifiers & !crate::shortcuts::MOD_NOREPEAT
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Default)]
    struct FakeRegistrar {
        active: BTreeMap<i32, (u32, u32)>,
        blocked: BTreeSet<(u32, u32)>,
        unregister_failures: BTreeSet<i32>,
        block_after_failure: Option<(u32, u32)>,
        fail_cleanup_after_failure: Option<i32>,
        calls: usize,
    }
    fn key(binding: &str) -> (u32, u32) {
        let key = crate::shortcuts::parse(binding).unwrap();
        (key.modifiers, key.virtual_key)
    }
    impl Registrar for FakeRegistrar {
        fn register(&mut self, slot: i32, key: &crate::shortcuts::Key) -> Result<(), String> {
            self.calls += 1;
            let key = (key.modifiers, key.virtual_key);
            if self.blocked.contains(&key)
                || self.active.contains_key(&slot)
                || self.active.values().any(|active| *active == key)
            {
                if let Some(blocked) = self.block_after_failure.take() {
                    self.blocked.insert(blocked);
                }
                if let Some(slot) = self.fail_cleanup_after_failure.take() {
                    self.unregister_failures.insert(slot);
                }
                return Err("fixture registration conflict".into());
            }
            self.active.insert(slot, key);
            Ok(())
        }
        fn unregister(&mut self, slot: i32) -> Result<(), String> {
            self.calls += 1;
            if self.unregister_failures.contains(&slot) {
                return Err("fixture unregister failure".into());
            }
            self.active.remove(&slot).ok_or("fixture unknown slot")?;
            Ok(())
        }
    }
    fn requests(keys: [&str; 3]) -> Vec<BindingRequest> {
        crate::shortcuts::IDS
            .iter()
            .zip(keys)
            .map(|(id, binding)| BindingRequest {
                id: (*id).into(),
                binding: binding.into(),
            })
            .collect()
    }
    fn initialized() -> (Registrations, FakeRegistrar) {
        let mut registrations = Registrations::default();
        let mut registrar = FakeRegistrar::default();
        assert!(
            registrations
                .initial(requests(["F9", "F10", "Shift+F9"]), &mut registrar)
                .applied
        );
        (registrations, registrar)
    }

    #[test]
    fn replacement_registers_new_keys_and_removes_old_keys() {
        let (mut registrations, mut registrar) = initialized();
        let requested = requests(["Ctrl+F9", "Alt+F10", "F11"]);
        let update = registrations.replace(requested.clone(), &mut registrar);
        assert!(update.applied);
        assert_eq!(registrations.configured, requested);
        assert_eq!(
            registrar.active.values().copied().collect::<BTreeSet<_>>(),
            [key("Ctrl+F9"), key("Alt+F10"), key("F11")]
                .into_iter()
                .collect()
        );
        assert!(
            update
                .statuses
                .iter()
                .all(|status| status.conflict.is_none())
        );
        assert_eq!(registrations.active[0].request.binding, "Ctrl+F9");
    }

    #[test]
    fn startup_conflicts_or_invalid_keys_keep_other_bindings_available() {
        let mut registrations = Registrations::default();
        let mut registrar = FakeRegistrar::default();
        let report =
            registrations.initial(requests(["F9", "Hyper+F9", "Shift+F9"]), &mut registrar);
        assert!(!report.applied);
        assert_eq!(registrar.active.len(), 2);
        assert!(report.statuses[0].conflict.is_none());
        assert!(
            report.statuses[1]
                .conflict
                .as_ref()
                .unwrap()
                .contains("supported modifier")
        );
        assert!(report.statuses[2].conflict.is_none());
        let mut registrations = Registrations::default();
        let mut registrar = FakeRegistrar::default();
        registrar.blocked.insert(key("F10"));
        let report = registrations.initial(requests(["F9", "F10", "Shift+F9"]), &mut registrar);
        assert_eq!(registrar.active.len(), 2);
        assert!(
            report.statuses[1]
                .conflict
                .as_ref()
                .unwrap()
                .contains("fixture registration conflict")
        );
        let mut registrations = Registrations::default();
        let mut registrar = FakeRegistrar::default();
        let report = registrations.initial(requests(["F9", "F9", "Shift+F9"]), &mut registrar);
        assert_eq!(registrar.active.len(), 2);
        assert!(
            report.statuses[1]
                .conflict
                .as_ref()
                .unwrap()
                .contains("already assigned")
        );
    }

    #[test]
    fn a_binding_that_failed_at_launch_is_registered_by_a_later_retry() {
        let mut registrations = Registrations::default();
        let mut registrar = FakeRegistrar::default();
        registrar.blocked.insert(key("F10"));
        let launch = registrations.initial(requests(["F9", "F10", "Shift+F9"]), &mut registrar);
        assert!(!launch.applied);
        assert_eq!(registrar.active.len(), 2);
        assert!(registrations.retry_needed());
        assert!(
            registrations.retry_missing(&mut registrar).is_some(),
            "a still-failing retry reports the unchanged outcome"
        );
        assert_eq!(
            registrar.active.len(),
            2,
            "a failed retry registers nothing"
        );
        registrar.blocked.remove(&key("F10"));
        let update = registrations
            .retry_missing(&mut registrar)
            .expect("a successful retry publishes its outcome");
        assert!(update.applied);
        assert!(!registrations.retry_needed());
        assert_eq!(
            registrar.active.values().copied().collect::<BTreeSet<_>>(),
            [key("F9"), key("F10"), key("Shift+F9")]
                .into_iter()
                .collect()
        );
        assert!(
            update
                .statuses
                .iter()
                .all(|status| status.conflict.is_none())
        );
        assert!(update.status.starts_with("active: 3 of 3"));
        assert!(
            registrations.retry_missing(&mut registrar).is_none(),
            "a fully registered table has nothing to retry"
        );
    }

    #[test]
    fn a_retry_reuses_the_failed_launch_slot_and_reports_only_that_binding() {
        let mut registrations = Registrations::default();
        let mut registrar = FakeRegistrar::default();
        registrar.blocked.insert(key("F9"));
        assert!(
            !registrations
                .initial(requests(["F9", "F10", "Shift+F9"]), &mut registrar)
                .applied
        );
        assert_eq!(
            registrar.active.keys().copied().collect::<BTreeSet<_>>(),
            [2, 3].into_iter().collect()
        );
        registrar.blocked.remove(&key("F9"));
        let before = registrar.calls;
        let update = registrations
            .retry_missing(&mut registrar)
            .expect("retry outcome");
        assert!(update.applied);
        assert_eq!(
            registrar.active.keys().copied().collect::<BTreeSet<_>>(),
            [1, 2, 3].into_iter().collect()
        );
        assert_eq!(
            registrar.calls,
            before + 1,
            "only the missing binding is registered again"
        );
        assert!(update.statuses[0].conflict.is_none());
    }

    #[test]
    fn a_retry_never_registers_a_product_duplicate_key() {
        let mut registrations = Registrations::default();
        let mut registrar = FakeRegistrar::default();
        let launch = registrations.initial(requests(["F9", "F9", "Shift+F9"]), &mut registrar);
        assert!(!launch.applied);
        assert_eq!(registrar.active.len(), 2);
        let before = registrar.calls;
        let update = registrations
            .retry_missing(&mut registrar)
            .expect("the refused duplicate is reported again");
        assert!(!update.applied);
        assert_eq!(
            registrar.calls, before,
            "a duplicate key is refused before RegisterHotKey"
        );
        assert!(
            update.statuses[1]
                .conflict
                .as_ref()
                .unwrap()
                .contains("already assigned")
        );
        assert_eq!(registrar.active.len(), 2);
    }

    #[test]
    fn registration_conflict_removes_partial_new_keys_and_restores_previous_table() {
        let (mut registrations, mut registrar) = initialized();
        let before = registrar.active.clone();
        let configured = registrations.configured.clone();
        registrar.blocked.insert(key("F12"));
        let update = registrations.replace(requests(["F11", "F12", "Shift+F9"]), &mut registrar);
        assert!(!update.applied);
        assert!(update.error.unwrap().contains("F12"));
        assert_eq!(registrar.active, before);
        assert_eq!(registrations.configured, configured);
        assert!(
            update
                .statuses
                .iter()
                .all(|status| status.conflict.is_none())
        );
    }

    #[test]
    fn failed_rollback_reports_the_actual_missing_binding() {
        let (mut registrations, mut registrar) = initialized();
        registrar.blocked.insert(key("F12"));
        registrar.block_after_failure = Some(key("F9"));
        let update = registrations.replace(requests(["F11", "F12", "Shift+F9"]), &mut registrar);
        assert!(!update.applied);
        assert!(update.error.unwrap().contains("F9 could not be restored"));
        assert!(update.statuses[0].conflict.is_some());
        assert!(update.statuses[1].conflict.is_none());
        assert_eq!(registrar.active.len(), 2);
    }

    #[test]
    fn unregister_failure_restores_the_other_bindings_and_refuses_the_update() {
        let (mut registrations, mut registrar) = initialized();
        let before = registrar.active.clone();
        registrar.unregister_failures.insert(2);
        let update = registrations.replace(requests(["F11", "F12", "F13"]), &mut registrar);
        assert!(!update.applied);
        assert!(update.error.unwrap().contains("could not be unregistered"));
        assert_eq!(registrar.active, before);
        assert!(
            update
                .statuses
                .iter()
                .all(|status| status.conflict.is_none())
        );
    }

    #[test]
    fn failed_cleanup_retains_actual_mapping_and_reports_incomplete_rollback() {
        let (mut registrations, mut registrar) = initialized();
        registrar.blocked.insert(key("F12"));
        registrar.fail_cleanup_after_failure = Some(1);
        let update = registrations.replace(requests(["F11", "F12", "F13"]), &mut registrar);
        assert!(!update.applied);
        let error = update.error.unwrap();
        assert!(error.contains("F11 could not be unregistered"));
        assert!(error.contains("F9 could not be restored"));
        assert!(update.statuses[0].conflict.is_some());
        assert_eq!(registrar.active[&1], key("F11"));
        assert_eq!(
            registrations
                .active
                .iter()
                .find(|binding| binding.slot == 1)
                .unwrap()
                .request
                .binding,
            "F11"
        );
        assert_eq!(registrar.active.len(), 3);
    }

    #[test]
    fn matching_configuration_with_a_different_actual_key_is_repaired() {
        let (mut registrations, mut registrar) = initialized();
        registrations.active[0].key = crate::shortcuts::parse("F11").unwrap();
        registrations.active[0].request.binding = "F11".into();
        registrar.active.insert(1, key("F11"));
        let before = registrar.calls;
        let configured = registrations.configured.clone();
        let update = registrations.replace(configured, &mut registrar);
        assert!(update.applied);
        assert!(registrar.calls > before);
        assert_eq!(registrar.active[&1], key("F9"));
    }

    #[test]
    fn invalid_or_duplicate_requests_never_touch_registration() {
        let (mut registrations, mut registrar) = initialized();
        let before = registrar.calls;
        for requested in [
            requests(["F11", "F11", "F13"]),
            requests(["Hyper+F9", "F12", "F13"]),
        ] {
            assert!(!registrations.replace(requested, &mut registrar).applied);
        }
        assert_eq!(registrar.calls, before);
        let current = registrations.configured.clone();
        assert!(registrations.replace(current, &mut registrar).applied);
        assert_eq!(
            registrar.calls, before,
            "unchanged bindings retain registration"
        );
    }

    #[test]
    fn queued_messages_for_old_slot_keys_never_trigger_a_new_binding() {
        let old = crate::shortcuts::parse("F9").unwrap();
        let changed = crate::shortcuts::parse("Ctrl+F11").unwrap();
        let message = |key: &crate::shortcuts::Key| {
            ((key.virtual_key << 16) | (key.modifiers & !crate::shortcuts::MOD_NOREPEAT)) as isize
        };
        assert!(matches_message(&old, message(&old)));
        assert!(matches_message(&changed, message(&changed)));
        assert!(!matches_message(&changed, message(&old)));
    }
}
