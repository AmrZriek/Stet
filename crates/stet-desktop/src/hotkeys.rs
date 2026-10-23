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
use std::time::Instant;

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

#[cfg(any(windows, test))]
#[derive(Clone)]
struct Registered {
    slot: i32,
    request: BindingRequest,
    key: crate::shortcuts::Key,
}

#[cfg(any(windows, test))]
trait Registrar {
    fn register(&mut self, slot: i32, key: &crate::shortcuts::Key) -> Result<(), String>;
    fn unregister(&mut self, slot: i32) -> Result<(), String>;
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct Registrations {
    configured: Vec<BindingRequest>,
    active: Vec<Registered>,
}

#[cfg(any(windows, test))]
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
        if requests.len() > crate::shortcuts::IDS.len() {
            return Err("Too many configured shortcuts.".into());
        }
        let mut planned: Vec<Registered> = Vec::new();
        for (index, request) in requests.iter().enumerate() {
            if !crate::shortcuts::IDS.contains(&request.id.as_str()) {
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
        if !crate::shortcuts::IDS.contains(&request.id.as_str())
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
        if requests.len() > crate::shortcuts::IDS.len() {
            self.configured = requests;
            return self.report(false, Some("Too many configured shortcuts.".into()));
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
    pub received_at: Instant,
}

#[cfg(windows)]
mod imp {
    use super::{
        BindingRequest, BindingStatus, BindingUpdate, HotkeyEvent, Registrar, Registrations,
        matches_message,
    };
    use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{GetLastError, HWND};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer,
        WM_HOTKEY, WM_QUIT, WM_TIMER,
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
    }

    struct Command {
        bindings: Vec<BindingRequest>,
        completion: Arc<Mutex<Completion>>,
        notify: Sender<()>,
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
    /// A thread timer (SetTimer with a null window) posts WM_TIMER to this thread while its
    /// queue is otherwise idle, so a failed binding is retried without polling.
    const RETRY_INTERVAL_MS: u32 = 2_000;

    /// A missing binding is not permanent: another application can hold the key at launch and
    /// release it later, so keep a bounded-cost timer armed while any configured binding is
    /// unregistered.
    fn arm_retry_timer(registered: &Registrations, timer: &mut usize, report: &SharedReport) {
        if registered.retry_needed() {
            if *timer == 0 {
                // A null-window timer receives a Windows-generated ID. Retain that
                // ID for both WM_TIMER dispatch and cancellation.
                *timer = unsafe { SetTimer(core::ptr::null_mut(), 0, RETRY_INTERVAL_MS, None) };
                if *timer == 0
                    && let Ok(mut status) = report.lock()
                {
                    status.0.push_str(
                        "; automatic retry timer unavailable; save shortcuts to retry registration",
                    );
                }
            }
        } else if *timer != 0 {
            unsafe { KillTimer(core::ptr::null_mut(), *timer) };
            *timer = 0;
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

    struct Win32Registrar;
    impl Registrar for Win32Registrar {
        fn register(&mut self, slot: i32, key: &crate::shortcuts::Key) -> Result<(), String> {
            if unsafe {
                RegisterHotKey(core::ptr::null_mut(), slot, key.modifiers, key.virtual_key)
            } != 0
            {
                Ok(())
            } else {
                Err(format!("Win32 error {}", unsafe { GetLastError() }))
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
        arm_retry_timer(&registered, &mut retry_timer, &report);
        let mut msg = MSG::default();
        loop {
            let got = unsafe { GetMessageW(&mut msg, hwnd, 0, 0) };
            if got <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                let slot = msg.wParam as i32;
                if let Some(binding) = registered
                    .active
                    .iter()
                    .find(|known| known.slot == slot && matches_message(&known.key, msg.lParam))
                {
                    let _ = event_tx.send(HotkeyEvent {
                        id: binding.request.id.clone(),
                        binding: binding.request.binding.clone(),
                        received_at: Instant::now(),
                    });
                }
            } else if msg.message == WM_RECONFIGURE {
                while let Ok(command) = commands.try_recv() {
                    apply_command(command, &mut registered, &mut registrar, &report);
                    arm_retry_timer(&registered, &mut retry_timer, &report);
                }
            } else if msg.message == WM_TIMER && retry_timer != 0 && msg.wParam == retry_timer {
                if let Some(update) = registered.retry_missing(&mut registrar) {
                    publish(&report, &update);
                }
                arm_retry_timer(&registered, &mut retry_timer, &report);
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
            }));
            let (notify, ready) = mpsc::channel();
            let command = Command {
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

#[cfg(not(windows))]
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
        pub fn reconfigure(&self, _: Vec<BindingRequest>) -> Result<BindingUpdate, String> {
            Err("Global hotkeys require Windows.".into())
        }
        pub fn registration(&self) -> (String, Vec<BindingStatus>) {
            (
                "unavailable: Win32 global hotkeys require Windows; no binding registered"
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
            status: "unavailable: Win32 global hotkeys require Windows; no binding registered"
                .to_string(),
            statuses: bindings
                .into_iter()
                .map(|binding| BindingStatus {
                    id: binding.id,
                    binding: binding.binding,
                    conflict: Some("global hotkeys require Windows".into()),
                })
                .collect(),
        }
    }
}

pub use imp::{HotkeyController, HotkeyPump, start};

#[cfg(any(windows, test))]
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
