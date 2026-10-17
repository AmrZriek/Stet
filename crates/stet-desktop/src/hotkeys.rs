//! Thread-scoped Win32 pump: one registration per configured binding.
//!
//! Bindings come from the settings document (contract §3 shortcuts) and are registered at
//! launch. A binding that cannot be registered reports a per-binding conflict string; a
//! product-level duplicate is refused before it is stored. Cancellation is not a separate
//! global binding: a hotkey pressed while a correction runs cancels that operation in the
//! host, so the review keeps its explicit Cancel button and safety wording.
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

pub struct HotkeyEvent {
    pub id: String,
    pub binding: String,
    pub received_at: Instant,
}

#[cfg(windows)]
mod imp {
    use super::{BindingRequest, BindingStatus, HotkeyEvent};
    use crate::shortcuts;
    use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{GetLastError, HWND};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
    };

    pub struct HotkeyPump {
        pub receiver: Receiver<HotkeyEvent>,
        pub status: String,
        pub statuses: Vec<BindingStatus>,
        thread_id: u32,
        join: Option<JoinHandle<()>>,
    }

    const READY_TIMEOUT: Duration = Duration::from_secs(2);
    const DROP_JOIN_TIMEOUT: Duration = Duration::from_secs(1);

    /// (pump thread id, optional (status text, per-binding outcomes)).
    type PumpReport = (u32, Option<(String, Vec<BindingStatus>)>);

    pub fn start(bindings: Vec<BindingRequest>) -> HotkeyPump {
        let (event_tx, receiver) = mpsc::channel::<HotkeyEvent>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<PumpReport>(0);
        let planned = bindings.clone();
        let join = match thread::Builder::new()
            .name("hotkey-pump".into())
            .spawn(move || pump_thread(planned, event_tx, ready_tx))
        {
            Ok(join) => Some(join),
            Err(error) => {
                return HotkeyPump {
                    receiver,
                    status: format!("error: failed to spawn hotkey pump thread: {error}"),
                    statuses: bindings
                        .into_iter()
                        .map(|binding| BindingStatus {
                            id: binding.id,
                            binding: binding.binding,
                            conflict: Some("the hotkey thread could not start".into()),
                        })
                        .collect(),
                    thread_id: 0,
                    join: None,
                };
            }
        };
        let mut thread_id = 0;
        if let Ok((id, _)) = ready_rx.recv_timeout(READY_TIMEOUT) {
            thread_id = id;
        }
        let mut status = "error: pump thread did not report readiness".to_string();
        let mut statuses = Vec::new();
        if let Ok((id, report)) = ready_rx.recv_timeout(READY_TIMEOUT) {
            thread_id = id;
            if let Some((text, reported)) = report {
                status = text;
                statuses = reported;
            }
        }
        HotkeyPump {
            receiver,
            status,
            statuses,
            thread_id,
            join,
        }
    }

    fn pump_thread(
        bindings: Vec<BindingRequest>,
        event_tx: Sender<HotkeyEvent>,
        ready_tx: SyncSender<PumpReport>,
    ) {
        let thread_id = unsafe { GetCurrentThreadId() };
        if ready_tx.send((thread_id, None)).is_err() {
            return;
        }
        let hwnd: HWND = core::ptr::null_mut();
        let mut registered: Vec<(i32, String, String)> = Vec::new();
        let mut statuses = Vec::new();
        for (index, request) in bindings.iter().enumerate() {
            let slot = (index + 1) as i32;
            let conflict = match shortcuts::parse(&request.binding) {
                Ok(key) => {
                    let ok =
                        unsafe { RegisterHotKey(hwnd, slot, key.modifiers, key.virtual_key) } != 0;
                    if ok {
                        registered.push((slot, request.id.clone(), request.binding.clone()));
                        None
                    } else {
                        let error = unsafe { GetLastError() };
                        Some(format!(
                            "{} could not be registered (Win32 error {error}); use the in-app control.",
                            request.binding
                        ))
                    }
                }
                Err(error) => Some(error),
            };
            statuses.push(BindingStatus {
                id: request.id.clone(),
                binding: request.binding.clone(),
                conflict,
            });
        }
        unsafe {
            PeekMessageW(
                &mut MSG::default(),
                core::ptr::null_mut(),
                0,
                0,
                PM_NOREMOVE,
            );
        }
        let active = registered.len();
        let text = format!(
            "active: {active} of {} configured bindings registered",
            bindings.len()
        );
        if ready_tx.send((thread_id, Some((text, statuses)))).is_err() {
            for (slot, _, _) in &registered {
                unsafe { UnregisterHotKey(hwnd, *slot) };
            }
            return;
        }
        let mut msg = MSG::default();
        loop {
            let got = unsafe { GetMessageW(&mut msg, hwnd, 0, 0) };
            if got <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                let slot = msg.wParam as i32;
                if let Some((_, id, binding)) =
                    registered.iter().find(|(known, _, _)| *known == slot)
                {
                    let _ = event_tx.send(HotkeyEvent {
                        id: id.clone(),
                        binding: binding.clone(),
                        received_at: Instant::now(),
                    });
                }
            }
        }
        for (slot, _, _) in &registered {
            unsafe { UnregisterHotKey(hwnd, *slot) };
        }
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
}

#[cfg(not(windows))]
mod imp {
    use super::{BindingRequest, BindingStatus, HotkeyEvent};
    use std::sync::mpsc::{self, Receiver};

    pub struct HotkeyPump {
        pub receiver: Receiver<HotkeyEvent>,
        pub status: String,
        pub statuses: Vec<BindingStatus>,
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

pub use imp::{HotkeyPump, start};
