//! Thread-scoped global hotkey pump for the package-2 probe (§3, §8).
//!
//! Design (all APIs documented in the Microsoft Win32 reference):
//!
//! * A dedicated OS thread calls `RegisterHotKey(hwnd = NULL, ...)`, which
//!   scopes the binding to that thread and posts `WM_HOTKEY` to its message
//!   queue. `GetMessageW` on that thread retrieves it, the tick/modifier
//!   snapshot is taken immediately there, and the activation is forwarded on
//!   an unbounded `std::sync::mpsc` channel — `Sender::send` never blocks, so
//!   the pump cannot stall waiting on the transaction worker (L31).
//! * Three roles are registered separately: `F9` (capture), `Shift+F9`
//!   (repeat) and `F10` (cancel), all with `MOD_NOREPEAT` (documented as
//!   Windows 7+). Registration status for every role is published by
//!   `start` **before** any activation can be observed.
//! * Fallback: if `F9` cannot be registered the capture role falls back to
//!   `Ctrl+Alt+F8` (also `MOD_NOREPEAT`). The repeat/cancel roles keep their
//!   own keys; their individual registration failures are reported rather
//!   than hidden.
//! * Shutdown posts `WM_QUIT` with `PostThreadMessageW` (the documented way
//!   to end a thread message loop), and the pump thread calls
//!   `UnregisterHotKey` there — mandatory on the *registering* thread,
//!   because a NULL-hwnd hotkey belongs to that thread.
//! * `PostThreadMessageW(WM_APP + 1)` is a self-ping used to measure pump
//!   round-trip latency and responsiveness while busy (scenario A22).

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    RegisterHotKey, UnregisterHotKey, VIRTUAL_KEY, VK_CONTROL, VK_F8, VK_F9, VK_F10, VK_MENU,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    TranslateMessage, WM_APP, WM_HOTKEY, WM_QUIT,
};

use crate::token::WatchedKey;

/// The job a binding requests (§3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingRole {
    /// `F9` — capture → transform → replace → verify.
    Capture,
    /// `Shift+F9` — repeat, requires a fresh capture equal to the original.
    Repeat,
    /// `F10` — cancel the active transaction before injection.
    Cancel,
}

impl BindingRole {
    pub fn code(self) -> &'static str {
        match self {
            BindingRole::Capture => "capture",
            BindingRole::Repeat => "repeat",
            BindingRole::Cancel => "cancel",
        }
    }
}

/// Fixed at pump receipt, so a queued trigger cannot become a later mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    Run,
    Busy,
    Cancelled,
    CancelTooLate,
    NoActiveTransaction,
}

/// Cross-thread admission and the cancellation/injection boundary.
#[derive(Debug, Default)]
pub struct TransactionControl {
    phase: AtomicU8,
}

impl TransactionControl {
    const IDLE: u8 = 0;
    const PREPARED: u8 = 1;
    const INJECTING: u8 = 2;
    const CANCELLED: u8 = 3;

    pub(crate) fn admit(&self, role: BindingRole) -> Admission {
        if role != BindingRole::Cancel {
            return if self
                .phase
                .compare_exchange(
                    Self::IDLE,
                    Self::PREPARED,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                )
                .is_ok()
            {
                Admission::Run
            } else {
                Admission::Busy
            };
        }
        match self.phase.compare_exchange(
            Self::PREPARED,
            Self::CANCELLED,
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            Ok(_) | Err(Self::CANCELLED) => Admission::Cancelled,
            Err(Self::INJECTING) => Admission::CancelTooLate,
            Err(_) => Admission::NoActiveTransaction,
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.phase.load(Ordering::SeqCst) == Self::CANCELLED
    }

    /// Exactly one of cancellation and injection can win from Prepared.
    pub fn claim_injection(&self) -> bool {
        self.phase
            .compare_exchange(
                Self::PREPARED,
                Self::INJECTING,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
    }

    pub fn finish(&self) {
        self.phase.store(Self::IDLE, Ordering::SeqCst);
    }
}

/// Hotkey ids. Unique within the pump thread's hotkey set; app-defined and
/// nonzero as `RegisterHotKey` requires.
pub(crate) const ID_CAPTURE: i32 = 1;
pub(crate) const ID_REPEAT: i32 = 2;
pub(crate) const ID_CANCEL: i32 = 3;

/// Private self-ping message for latency measurement; `WM_APP` is the
/// documented first value available to applications.
const WM_PUMP_PING: u32 = WM_APP + 1;

/// Total registration attempts: F9, Shift+F9, F10 plus the Ctrl+Alt+F8
/// fallback the capture role uses when F9 is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration {
    Active {
        role: BindingRole,
        /// Binding description, e.g. `F9 (MOD_NOREPEAT)`.
        detail: &'static str,
        vk: u32,
    },
    Failed {
        role: BindingRole,
        detail: &'static str,
        /// Win32 error from `GetLastError`, or 0 when unknown.
        error: u32,
    },
}

impl Registration {
    pub fn role(self) -> BindingRole {
        match self {
            Registration::Active { role, .. } | Registration::Failed { role, .. } => role,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Registration::Active { .. })
    }

    pub fn describe(self) -> String {
        match self {
            Registration::Active { detail, .. } => format!("active: {detail}"),
            Registration::Failed { detail, error, .. } => {
                format!("failed: {detail} (Win32 error {error})")
            }
        }
    }
}

/// One hotkey activation, delivered on the consuming thread.
#[derive(Clone, Debug)]
pub struct Activation {
    pub role: BindingRole,
    pub admission: Admission,
    /// Binding that fired, e.g. `F9` or `Ctrl+Alt+F8`.
    pub binding: &'static str,
    pub trigger_vk: u32,
    /// `GetTickCount64()` sampled on the pump thread at message retrieval.
    pub tick_ms: u64,
    /// Which of the watched physical keys were down at that instant. A
    /// `Shift+F9` activation legitimately shows `shift` here: the probe must
    /// wait for release, not assume release (§5).
    pub keys_down: Vec<WatchedKey>,
    /// When the message was retrieved, used to compute activation→enqueue
    /// latency in evidence.
    pub received_at: Instant,
}

/// One self-ping measurement (scenario A22 `pump.jsonl`).
#[derive(Clone, Copy, Debug)]
pub struct PumpTick {
    pub tick_ms: u64,
    pub roundtrip: Duration,
    /// Activations sent on the activation channel but not yet consumed.
    pub queue_depth: u64,
}

/// Registration outcome, published by `start` before any activation.
#[derive(Clone, Debug)]
pub struct PumpStatus {
    pub registrations: Vec<Registration>,
    /// Set when the capture role had to use the documented fallback.
    pub fallback_used: bool,
    /// Free-form registration notes (for example the Win32 error that
    /// forced the fallback). Recorded in evidence, never silently dropped.
    pub notes: Vec<String>,
    /// Set when no legal binding is available at all.
    pub error: Option<String>,
}

impl PumpStatus {
    pub fn role(&self, role: BindingRole) -> Option<Registration> {
        self.registrations
            .iter()
            .copied()
            .find(|registration| registration.role() == role)
    }

    pub fn capture_vk(&self) -> Option<u32> {
        match self.role(BindingRole::Capture) {
            Some(Registration::Active { vk, .. }) => Some(vk),
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = self
            .registrations
            .iter()
            .map(|registration| {
                format!("{} {}", registration.role().code(), registration.describe())
            })
            .collect();
        if self.fallback_used {
            parts.push("capture role used the documented Ctrl+Alt+F8 fallback".to_string());
        }
        parts.extend(self.notes.iter().cloned());
        if let Some(error) = &self.error {
            parts.push(format!("error: {error}"));
        }
        parts.join("; ")
    }
}

/// Poll the physical keys §5 watches. `trigger_vk` is the capture binding's
/// own virtual key, so a held F9/F8 is also reported.
pub fn snapshot_keys(trigger_vk: u32) -> Vec<WatchedKey> {
    let mut down = Vec::new();
    let probes = [
        (trigger_vk as i32, WatchedKey::Trigger),
        (VK_SHIFT.0 as i32, WatchedKey::Shift),
        (VK_CONTROL.0 as i32, WatchedKey::Control),
        (VK_MENU.0 as i32, WatchedKey::Alt),
    ];
    for (vk, key) in probes {
        if vk == 0 {
            continue;
        }
        // Documented: the high bit of the return value is the key's current
        // down state; the low bit is the "pressed since last call" flag.
        let state = unsafe { GetAsyncKeyState(vk) };
        if state as u16 & 0x8000 != 0 {
            down.push(key);
        }
    }
    down
}

/// Bound on how long `start` waits for the thread id and registration
/// report. Registration is a few fast syscalls; only pathological starvation
/// trips this.
const READY_TIMEOUT: Duration = Duration::from_secs(2);

/// Upper bound on time `Drop` spends waiting for the pump thread (§8).
const DROP_JOIN_TIMEOUT: Duration = Duration::from_secs(1);

/// Handle on the running pump. Consume `receiver` for activations and `ticks`
/// for self-ping measurements; read `status` for registration outcomes.
/// Dropping the pump signals shutdown and unregisters on the pump thread.
pub struct HotkeyPump {
    pub receiver: Receiver<Activation>,
    pub ticks: Receiver<PumpTick>,
    pub status: PumpStatus,
    pub control: Arc<TransactionControl>,
    pub(crate) thread_id: u32,
    /// Activations sent but not yet consumed, shared with the pump thread so
    /// the host can record queue depth without touching the receiver.
    pending: Arc<AtomicU64>,
    join: Option<JoinHandle<()>>,
}

impl HotkeyPump {
    /// Ask the pump to measure its responsiveness. Fire-and-forget: the
    /// measurement arrives on `ticks`.
    pub fn request_tick(&self) {
        if self.thread_id != 0 {
            let _ =
                unsafe { PostThreadMessageW(self.thread_id, WM_PUMP_PING, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Activations currently queued, unconsumed.
    pub fn queue_depth(&self) -> u64 {
        self.pending.load(Ordering::Relaxed)
    }

    pub fn activation_consumed(&self) {
        self.pending.fetch_sub(1, Ordering::Relaxed);
    }

    /// True when no binding is active, i.e. the probe cannot be triggered.
    pub fn is_dead(&self) -> bool {
        self.status.capture_vk().is_none()
    }
}

/// Spawn the pump thread; returns once registration status is published.
pub fn start() -> HotkeyPump {
    let (event_tx, receiver) = mpsc::channel::<Activation>();
    let (tick_tx, ticks) = mpsc::channel::<PumpTick>();
    let (ready_tx, ready_rx) = mpsc::sync_channel::<(u32, Option<PumpStatus>)>(0);
    let pending = Arc::new(AtomicU64::new(0));
    let control = Arc::new(TransactionControl::default());
    let thread_control = Arc::clone(&control);

    let thread_pending = Arc::clone(&pending);
    let join = match thread::Builder::new()
        .name("hotkey-pump".into())
        .spawn(move || pump_thread(event_tx, tick_tx, ready_tx, thread_pending, thread_control))
    {
        Ok(join) => Some(join),
        Err(err) => {
            return HotkeyPump {
                receiver,
                ticks,
                status: PumpStatus {
                    registrations: Vec::new(),
                    fallback_used: false,
                    notes: Vec::new(),
                    error: Some(format!("failed to spawn hotkey pump thread: {err}")),
                },
                thread_id: 0,
                pending,
                control,
                join: None,
            };
        }
    };

    // Phase 1: thread id, sent before the thread can block anywhere, so
    // `Drop` can always signal shutdown once `start` has returned.
    let mut thread_id = 0;
    if let Ok((id, _)) = ready_rx.recv_timeout(READY_TIMEOUT) {
        thread_id = id;
    }

    // Phase 2: the registration report, sent before the message loop starts.
    match ready_rx.recv_timeout(READY_TIMEOUT) {
        Ok((_, Some(status))) => HotkeyPump {
            receiver,
            ticks,
            status,
            thread_id,
            pending,
            control,
            join,
        },
        late_report => HotkeyPump {
            receiver,
            ticks,
            status: PumpStatus {
                registrations: Vec::new(),
                fallback_used: false,
                notes: Vec::new(),
                error: Some("pump thread did not report its registration outcome".to_string()),
            },
            thread_id: late_report.ok().map_or(thread_id, |(id, _)| id),
            pending,
            control,
            join,
        },
    }
}

fn pump_thread(
    event_tx: Sender<Activation>,
    tick_tx: Sender<PumpTick>,
    ready_tx: mpsc::SyncSender<(u32, Option<PumpStatus>)>,
    pending: Arc<AtomicU64>,
    control: Arc<TransactionControl>,
) {
    let thread_id = unsafe { GetCurrentThreadId() };
    if ready_tx.send((thread_id, None)).is_err() {
        return;
    }

    let status = register_hotkeys();
    let bindings = binding_table(&status);

    // Force message-queue creation before reporting readiness, so a
    // `PostThreadMessageW` from another thread can never race it.
    unsafe {
        let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
    }
    if ready_tx.send((thread_id, Some(status))).is_err() {
        for (id, _, _, _) in &bindings {
            let _ = unsafe { UnregisterHotKey(None, *id) };
        }
        return;
    }

    let mut msg = MSG::default();
    loop {
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 <= 0 {
            // 0 == WM_QUIT retrieved; -1 == error with undefined queue state.
            break;
        }
        if msg.message == WM_HOTKEY {
            let id = msg.wParam.0 as i32;
            if let Some((role, binding, trigger_vk)) = bindings
                .iter()
                .find(|(registered_id, _, _, _)| *registered_id == id)
                .map(|(_, role, binding, vk)| (*role, *binding, *vk))
            {
                let activation = Activation {
                    role,
                    admission: control.admit(role),
                    binding,
                    trigger_vk,
                    tick_ms: unsafe { GetTickCount64() },
                    keys_down: snapshot_keys(trigger_vk),
                    received_at: Instant::now(),
                };
                // `send` on an unbounded channel never blocks; if the
                // consumer is gone the pump simply keeps running.
                pending.fetch_add(1, Ordering::Relaxed);
                if event_tx.send(activation).is_err() {
                    pending.fetch_sub(1, Ordering::Relaxed);
                }
            }
        } else if msg.message == WM_PUMP_PING {
            let _ = tick_tx.send(PumpTick {
                tick_ms: unsafe { GetTickCount64() },
                // `msg.time` is the documented tick count at which the
                // message was *posted*; the difference is the pump round
                // trip, measured on the pump thread itself.
                roundtrip: Duration::from_millis(
                    unsafe { GetTickCount64() }.saturating_sub(u64::from(msg.time)),
                ),
                queue_depth: pending.load(Ordering::Relaxed),
            });
        } else {
            // No window is created on this thread, but dispatching keeps the
            // loop honest if the system posts anything else.
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    // A NULL-hwnd hotkey is owned by the registering thread; unregistering
    // from any other thread fails, so this must happen here before exit.
    for (id, _, _, _) in &bindings {
        let _ = unsafe { UnregisterHotKey(None, *id) };
    }
}

/// Active registrations as (hotkey id, role, binding name, virtual key).
fn binding_table(status: &PumpStatus) -> Vec<(i32, BindingRole, &'static str, u32)> {
    let mut table = Vec::new();
    for registration in status.registrations.iter().copied() {
        if let Registration::Active { role, detail, vk } = registration {
            let id = match role {
                BindingRole::Capture => ID_CAPTURE,
                BindingRole::Repeat => ID_REPEAT,
                BindingRole::Cancel => ID_CANCEL,
            };
            table.push((id, role, binding_name(detail), vk));
        }
    }
    table
}

/// Short binding name for evidence: strips the modifier suffix.
fn binding_name(detail: &'static str) -> &'static str {
    match detail.split(" (").next() {
        Some(name) => name,
        None => detail,
    }
}

/// Register the three roles on the calling thread. Both attempts for the
/// capture role happen here, so this thread owns every registration and must
/// undo them on this thread.
fn register_hotkeys() -> PumpStatus {
    let mut registrations = Vec::new();
    let mut fallback_used = false;
    let mut notes = Vec::new();

    let capture = match try_register(ID_CAPTURE, MOD_NOREPEAT, VK_F9) {
        Ok(()) => Registration::Active {
            role: BindingRole::Capture,
            detail: CAPTURE_PRIMARY,
            vk: VK_F9.0 as u32,
        },
        Err(primary_error) => {
            // Documented fallback (§3): F9 unavailable ⇒ Ctrl+Alt+F8. The
            // primary failure is kept as a note so the status is explicit
            // (scenario A14) instead of a silent switch.
            fallback_used = true;
            notes.push(format!(
                "{CAPTURE_PRIMARY} unavailable (Win32 error {primary_error}); fell back to the \
                 documented {CAPTURE_FALLBACK} binding"
            ));
            match try_register(
                ID_CAPTURE,
                HOT_KEY_MODIFIERS(MOD_NOREPEAT.0 | MOD_CONTROL.0 | MOD_ALT.0),
                VK_F8,
            ) {
                Ok(()) => Registration::Active {
                    role: BindingRole::Capture,
                    detail: CAPTURE_FALLBACK,
                    vk: VK_F8.0 as u32,
                },
                Err(fallback_error) => Registration::Failed {
                    role: BindingRole::Capture,
                    detail: CAPTURE_FALLBACK,
                    error: fallback_error,
                },
            }
        }
    };

    let repeat = match try_register(
        ID_REPEAT,
        HOT_KEY_MODIFIERS(MOD_NOREPEAT.0 | MOD_SHIFT.0),
        VK_F9,
    ) {
        Ok(()) => Registration::Active {
            role: BindingRole::Repeat,
            detail: REPEAT_BINDING,
            vk: VK_F9.0 as u32,
        },
        Err(error) => Registration::Failed {
            role: BindingRole::Repeat,
            detail: REPEAT_BINDING,
            error,
        },
    };

    let cancel = match try_register(ID_CANCEL, MOD_NOREPEAT, VK_F10) {
        Ok(()) => Registration::Active {
            role: BindingRole::Cancel,
            detail: CANCEL_BINDING,
            vk: VK_F10.0 as u32,
        },
        Err(error) => Registration::Failed {
            role: BindingRole::Cancel,
            detail: CANCEL_BINDING,
            error,
        },
    };

    registrations.push(capture);
    registrations.push(repeat);
    registrations.push(cancel);

    let error = if capture.is_active() {
        None
    } else {
        Some(format!(
            "no capture binding could be registered: {} and {} both failed",
            CAPTURE_PRIMARY, CAPTURE_FALLBACK
        ))
    };

    PumpStatus {
        registrations,
        fallback_used,
        notes,
        error,
    }
}

const CAPTURE_PRIMARY: &str = "F9 (MOD_NOREPEAT)";
const CAPTURE_FALLBACK: &str = "Ctrl+Alt+F8 (MOD_NOREPEAT|MOD_CONTROL|MOD_ALT)";
const REPEAT_BINDING: &str = "Shift+F9 (MOD_NOREPEAT|MOD_SHIFT)";
const CANCEL_BINDING: &str = "F10 (MOD_NOREPEAT)";

/// `RegisterHotKey` on the calling thread; `Err(GetLastError)` on failure.
fn try_register(id: i32, modifiers: HOT_KEY_MODIFIERS, vk: VIRTUAL_KEY) -> Result<(), u32> {
    match unsafe { RegisterHotKey(None, id, modifiers, vk.0 as u32) } {
        Ok(()) => Ok(()),
        Err(_) => Err(unsafe { windows::Win32::Foundation::GetLastError().0 }),
    }
}

impl Drop for HotkeyPump {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            // Documented way to end a thread message loop; the pump
            // unregisters its hotkeys before exiting.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        if let Some(join) = self.join.take() {
            let deadline = Instant::now() + DROP_JOIN_TIMEOUT;
            while !join.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            if join.is_finished() {
                let _ = join.join();
            }
            // Otherwise the thread is detached; the OS discards thread
            // hotkeys at process exit as documented.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_triggers_remain_busy_after_completion() {
        let control = TransactionControl::default();
        assert_eq!(control.admit(BindingRole::Capture), Admission::Run);
        let queued_capture = control.admit(BindingRole::Capture);
        let queued_repeat = control.admit(BindingRole::Repeat);
        control.finish();
        assert_eq!(queued_capture, Admission::Busy);
        assert_eq!(queued_repeat, Admission::Busy);
        assert_eq!(control.admit(BindingRole::Repeat), Admission::Run);
    }

    #[test]
    fn cancellation_and_injection_are_mutually_exclusive() {
        let control = TransactionControl::default();
        assert_eq!(
            control.admit(BindingRole::Cancel),
            Admission::NoActiveTransaction
        );
        assert_eq!(control.admit(BindingRole::Capture), Admission::Run);
        assert_eq!(control.admit(BindingRole::Cancel), Admission::Cancelled);
        assert!(!control.claim_injection());
        assert_eq!(control.admit(BindingRole::Capture), Admission::Busy);
        control.finish();
        assert_eq!(control.admit(BindingRole::Capture), Admission::Run);
        assert!(control.claim_injection());
        assert!(!control.claim_injection());
        assert_eq!(control.admit(BindingRole::Cancel), Admission::CancelTooLate);
        assert!(!control.is_cancelled());
    }
}
