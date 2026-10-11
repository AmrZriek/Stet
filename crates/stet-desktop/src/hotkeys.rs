//! Thread-scoped Win32 pump promoted from the accepted P0 UI/hotkey proof.
//!
//! Design notes (all APIs documented in the Microsoft Win32 reference):
//!
//! * A dedicated OS thread calls `RegisterHotKey(hwnd = NULL, ...)` so the
//!   binding is scoped to that thread and `WM_HOTKEY` is posted to its
//!   message queue. `GetMessageW` on that thread retrieves it; the
//!   activation is timestamped there and forwarded on an unbounded
//!   `std::sync::mpsc` channel — `Sender::send` never blocks, so the pump
//!   can never stall waiting on the UI.
//! * Primary binding is F9 with `MOD_NOREPEAT`. If `RegisterHotKey` fails
//!   (e.g. F9 is already registered by another process), it falls back to
//!   Ctrl+Alt+F8, also with `MOD_NOREPEAT`. The outcome — including the
//!   exact Win32 error codes on total failure — is published as
//!   `HotkeyPump::status` before any hotkey can fire.
//! * Shutdown: `Drop` posts `WM_QUIT` to the pump thread with
//!   `PostThreadMessageW` (the documented way to signal a thread message
//!   loop). The pump thread then calls `UnregisterHotKey` — mandatory on
//!   the *registering* thread, because a NULL-hwnd hotkey is owned by that
//!   thread — and exits. `Drop` joins with a bounded 1 s budget and never
//!   blocks the UI indefinitely.
//! * Official `windows-sys` 0.61.2 keyboard/thread bindings replace the
//!   fixture's handwritten declarations. F10 cancellation has independent
//!   registration/status; a conflict leaves the visible Cancel control available.

use std::time::Instant;

/// One hotkey activation, delivered on the consuming (UI) thread.
pub struct HotkeyEvent {
    /// Name of the binding that fired: `"F9"` or `"Ctrl+Alt+F8"`.
    pub binding: &'static str,
    /// When the `WM_HOTKEY` message was retrieved on the pump thread.
    pub received_at: Instant,
}

#[cfg(windows)]
mod imp {
    use super::HotkeyEvent;
    use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{GetLastError, HWND};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
    };

    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_F8, VK_F9, VK_F10,
    };

    /// App-defined, nonzero id; unique within the pump thread's hotkey set.
    const HOTKEY_ID: i32 = 1;
    const CANCEL_ID: i32 = 2;

    const BINDING_PRIMARY: &str = "F9";
    const BINDING_FALLBACK: &str = "Ctrl+Alt+F8";
    const BINDING_PRIMARY_DESC: &str = "F9 (MOD_NOREPEAT)";
    const BINDING_FALLBACK_DESC: &str = "Ctrl+Alt+F8 (MOD_NOREPEAT|MOD_CONTROL|MOD_ALT)";

    /// Handle on the running pump. Consume `receiver` to observe hotkey
    /// activations; read `status` for the registration outcome. Dropping the
    /// pump signals shutdown and unregisters the binding (bounded).
    pub struct HotkeyPump {
        pub receiver: Receiver<HotkeyEvent>,
        pub status: String,
        /// OS thread id of the pump; 0 if the thread never reported in.
        thread_id: u32,
        join: Option<JoinHandle<()>>,
    }

    /// How long `start` waits for the pump thread to report its thread id
    /// and registration outcome. Registration is a single fast syscall, so
    /// this only trips if the thread is pathologically starved.
    const READY_TIMEOUT: Duration = Duration::from_secs(2);
    /// Upper bound on time `Drop` will spend waiting for the pump thread.
    const DROP_JOIN_TIMEOUT: Duration = Duration::from_secs(1);

    /// Spawns the pump thread and returns as soon as it reports the
    /// registration outcome (typically immediately).
    pub fn start() -> HotkeyPump {
        let (event_tx, receiver) = mpsc::channel::<HotkeyEvent>();
        // A report succeeds only when `start` receives it, never after a timeout.
        let (ready_tx, ready_rx) = mpsc::sync_channel::<(u32, Option<String>)>(0);

        let join = match thread::Builder::new()
            .name("hotkey-pump".into())
            .spawn(move || pump_thread(event_tx, ready_tx))
        {
            Ok(join) => Some(join),
            Err(err) => {
                return HotkeyPump {
                    receiver,
                    status: format!("error: failed to spawn hotkey pump thread: {err}"),
                    thread_id: 0,
                    join: None,
                };
            }
        };

        // Phase 1: receive the thread id before registration so `Drop` can
        // signal shutdown even if the registration outcome never arrives.
        let mut thread_id = 0;
        if let Ok((id, _)) = ready_rx.recv_timeout(READY_TIMEOUT) {
            thread_id = id;
        }

        // Phase 2: registration outcome, sent right after the (fast) hotkey
        // registration, before the thread enters its message loop.
        let mut status = "error: pump thread did not report readiness".to_string();
        match ready_rx.recv_timeout(READY_TIMEOUT) {
            Ok((id, report)) => {
                thread_id = id;
                status = report.unwrap_or_else(|| {
                    "error: pump thread did not report its registration outcome".to_string()
                });
            }
            Err(_) => {
                if thread_id != 0 {
                    // Keep the bounded-drop capability even if the outcome
                    // never arrived; `Drop` can still post WM_QUIT.
                    status =
                        "error: pump thread did not report its registration outcome".to_string();
                }
            }
        }

        HotkeyPump {
            receiver,
            status,
            thread_id,
            join,
        }
    }

    /// Pump thread body: publish thread id, register, report, then run the
    /// message loop until `WM_QUIT`.
    fn pump_thread(event_tx: Sender<HotkeyEvent>, ready_tx: SyncSender<(u32, Option<String>)>) {
        let thread_id = unsafe { GetCurrentThreadId() };
        if ready_tx.send((thread_id, None)).is_err() {
            return;
        }

        match register_hotkeys() {
            Ok(registration) => {
                let cancel = unsafe {
                    RegisterHotKey(
                        core::ptr::null_mut(),
                        CANCEL_ID,
                        MOD_NOREPEAT,
                        u32::from(VK_F10),
                    )
                } != 0;
                let cancel_status = if cancel {
                    "F10 cancel active".to_string()
                } else {
                    format!("F10 conflict (Win32 {}); Cancel button available", unsafe {
                        GetLastError()
                    })
                };
                // Force message-queue creation before reporting readiness so
                // `PostThreadMessageW` from `Drop` can never race it.
                unsafe {
                    PeekMessageW(
                        &mut MSG::default(),
                        core::ptr::null_mut(),
                        0,
                        0,
                        PM_NOREMOVE,
                    )
                };
                if ready_tx
                    .send((
                        thread_id,
                        Some(format!(
                            "active: {}; {}",
                            registration.detail, cancel_status
                        )),
                    ))
                    .is_err()
                {
                    // Startup timed out: release the binding on its owning thread.
                    unsafe { UnregisterHotKey(core::ptr::null_mut(), HOTKEY_ID) };
                    if cancel {
                        unsafe { UnregisterHotKey(core::ptr::null_mut(), CANCEL_ID) };
                    }
                    return;
                }
                run_message_loop(registration.binding, cancel, &event_tx);
            }
            Err(reason) => {
                let _ = ready_tx.send((thread_id, Some(format!("error: {reason}"))));
            }
        }
    }

    struct Registration {
        binding: &'static str,
        detail: &'static str,
    }

    /// Registers the primary binding, falling back on conflict. Both
    /// attempts happen on the calling thread, which therefore owns the
    /// thread-scoped registration and must undo it on the same thread.
    fn register_hotkeys() -> Result<Registration, String> {
        let hwnd: HWND = core::ptr::null_mut();
        unsafe {
            if RegisterHotKey(hwnd, HOTKEY_ID, MOD_NOREPEAT, u32::from(VK_F9)) != 0 {
                return Ok(Registration {
                    binding: BINDING_PRIMARY,
                    detail: BINDING_PRIMARY_DESC,
                });
            }
            let primary_err = GetLastError();
            if RegisterHotKey(
                hwnd,
                HOTKEY_ID,
                MOD_NOREPEAT | MOD_CONTROL | MOD_ALT,
                u32::from(VK_F8),
            ) != 0
            {
                return Ok(Registration {
                    binding: BINDING_FALLBACK,
                    detail: BINDING_FALLBACK_DESC,
                });
            }
            let fallback_err = GetLastError();
            Err(format!(
                "no hotkey could be registered: {} failed (Win32 error {primary_err}), \
                 {} failed (Win32 error {fallback_err})",
                BINDING_PRIMARY_DESC, BINDING_FALLBACK_DESC
            ))
        }
    }

    /// Message loop until `WM_QUIT` (or a `GetMessageW` failure). Each
    /// `WM_HOTKEY` is timestamped here and forwarded without blocking.
    fn run_message_loop(binding: &'static str, cancel: bool, event_tx: &Sender<HotkeyEvent>) {
        let hwnd: HWND = core::ptr::null_mut();
        let mut msg = MSG::default();
        loop {
            // Returns 0 once WM_QUIT is retrieved, -1 on error. On -1 the
            // queue state is undefined; bail out and unregister whatever is
            // still held.
            let got = unsafe { GetMessageW(&mut msg, hwnd, 0, 0) };
            if got <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY && msg.wParam as u32 == HOTKEY_ID as u32 {
                let _ = event_tx.send(HotkeyEvent {
                    binding,
                    received_at: Instant::now(),
                });
            }
            if cancel && msg.message == WM_HOTKEY && msg.wParam as u32 == CANCEL_ID as u32 {
                let _ = event_tx.send(HotkeyEvent {
                    binding: "F10",
                    received_at: Instant::now(),
                });
            }
        }
        // A NULL-hwnd hotkey is owned by this thread; unregistering from any
        // other thread fails, so this must happen here before exit.
        unsafe { UnregisterHotKey(hwnd, HOTKEY_ID) };
        if cancel {
            unsafe { UnregisterHotKey(hwnd, CANCEL_ID) };
        }
    }

    impl Drop for HotkeyPump {
        fn drop(&mut self) {
            if self.thread_id != 0 {
                // Documented way to end a thread message loop; the pump
                // unregisters its hotkey before exiting.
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
                // Otherwise the thread is left detached; it unregisters as
                // soon as its loop observes WM_QUIT (or at process exit,
                // which the OS uses to discard thread hotkeys anyway).
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::mpsc::{self, Receiver};

    use super::HotkeyEvent;

    /// Non-Windows fallback: identical surface, no binding, empty stream.
    pub struct HotkeyPump {
        pub receiver: Receiver<HotkeyEvent>,
        pub status: String,
    }

    pub fn start() -> HotkeyPump {
        let (_, receiver) = mpsc::channel::<HotkeyEvent>();
        HotkeyPump {
            receiver,
            status: "unavailable: Win32 global hotkeys require Windows; no binding registered"
                .to_string(),
        }
    }
}

pub use imp::start;
