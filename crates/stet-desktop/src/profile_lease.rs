//! One writable desktop process per physical profile.
//!
//! The lease is a Windows named mutex in the `Global` namespace keyed by the
//! profile directory's volume serial and 128-bit file ID. It is acquired by the
//! main thread before any profile document is read and held until shutdown.
//! Mutex ownership is thread-affine: the value is deliberately not `Send` or
//! `Sync`, and must be released (or dropped) on the thread that acquired it.
//!
//! Identity and admission come from the store's checked directory capability:
//! an existing ordinary directory, opened no-follow with `FILE_LIST_DIRECTORY`,
//! share `READ|WRITE` (no DELETE), and final-path validated by that capability.
//! This is the tested access: it permits Stet's own child publication (settings,
//! backup, quarantine, history, import markers) while denying a delete-based
//! root rename/replacement for the lease lifetime.
//!
//! This is cooperative process authority for Stet instances. It is not an ACL:
//! an arbitrary same-user process that ignores the protocol can still write the
//! profile. Reparse roots and redirected paths are refused by the checked
//! admission; an in-place conversion by a malicious writer is outside this
//! protocol and remains a residual rather than a claimed immutability guarantee.

/// A held profile writer lease. Not `Send`/`Sync`: mutex ownership belongs to
/// the acquiring thread.
pub struct ProfileLease {
    #[cfg(windows)]
    inner: windows_impl::OwnedLease,
    #[cfg(target_os = "macos")]
    inner: macos_impl::OwnedLease,
    #[cfg(not(any(windows, target_os = "macos")))]
    _private: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl std::fmt::Debug for ProfileLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never expose the profile path, volume ID or mutex name.
        formatter.write_str("ProfileLease")
    }
}

/// Why the profile writer lease could not be acquired.
#[derive(Debug)]
pub enum LeaseError {
    /// Another desktop process already owns this physical profile.
    Busy,
    /// The root is a link/reparse point, a redirected path, or not a directory.
    UnsafeRoot { reason: &'static str },
    /// The checked store directory creation/check failed.
    Root(stet_v2_store::StoreError),
    /// The checked directory admission or identity query failed.
    Admission(stet_v2_store::PublicationError),
    /// An operating-system call failed; the real source is retained.
    Io {
        operation: &'static str,
        source: std::io::Error,
    },
    /// The lease is not supported on this platform.
    Unsupported { reason: &'static str },
    /// Releasing or closing the mutex failed.
    Release { source: std::io::Error },
}

impl std::fmt::Display for LeaseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => formatter.write_str(
                "Stet is already using this profile. Use the existing window or its system tray icon.",
            ),
            Self::UnsafeRoot { reason } => {
                write!(formatter, "The Stet profile folder is not safe to use: {reason}.")
            }
            Self::Root(_) => formatter.write_str(
                "The Stet profile folder could not be created or checked as an ordinary directory.",
            ),
            Self::Admission(_) => formatter.write_str(
                "The Stet profile folder could not be admitted as an ordinary directory.",
            ),
            Self::Io { operation, .. } => {
                write!(formatter, "The Stet profile lease failed while trying to {operation}.")
            }
            Self::Unsupported { reason } => {
                write!(formatter, "The profile writer lease is unavailable: {reason}.")
            }
            Self::Release { .. } => {
                formatter.write_str("The Stet profile writer lease could not be released cleanly.")
            }
        }
    }
}

impl std::error::Error for LeaseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Root(source) => Some(source),
            Self::Admission(source) => Some(source),
            Self::Io { source, .. } | Self::Release { source } => Some(source),
            _ => None,
        }
    }
}

impl ProfileLease {
    /// Acquire the sole writable lease for `profile_root`.
    ///
    /// Missing profile directories are created through the store's checked
    /// directory admission; no document or marker file is written before the
    /// mutex is owned. Existing roots are never truncated or replaced.
    pub fn acquire(profile_root: impl AsRef<std::path::Path>) -> Result<Self, LeaseError> {
        #[cfg(windows)]
        {
            let inner = windows_impl::OwnedLease::acquire(profile_root.as_ref())?;
            Ok(Self { inner })
        }
        #[cfg(target_os = "macos")]
        {
            let inner = macos_impl::OwnedLease::acquire(profile_root.as_ref())?;
            Ok(Self { inner })
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = profile_root;
            Err(LeaseError::Unsupported {
                reason: "the profile writer lease requires Windows or macOS",
            })
        }
    }

    /// Per-profile signal token usable from another thread to await second-instance launches.
    pub fn activation_token(&self) -> Option<ActivationToken> {
        #[cfg(windows)]
        {
            Some(ActivationToken {
                serial: self.inner.serial,
                file_id: self.inner.file_id,
            })
        }
        #[cfg(not(windows))]
        {
            // Second-instance activation is Windows-specific; macOS enforces the
            // exclusive lease and the second launch exits cleanly.
            None
        }
    }

    /// Release the mutex and close its handles on the acquiring thread.
    ///
    /// Reports both `ReleaseMutex` and `CloseHandle` failures. `Drop` performs
    /// the same cleanup best-effort and never panics or reports errors.
    pub fn release(self) -> Result<(), LeaseError> {
        #[cfg(windows)]
        {
            self.inner.release()
        }
        #[cfg(target_os = "macos")]
        {
            self.inner.release()
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Ok(())
        }
    }
}

/// Handle allowing the lease owner's setup closure to listen for second-instance launches.
#[derive(Clone, Copy, Debug)]
pub struct ActivationToken {
    #[cfg(windows)]
    serial: u64,
    #[cfg(windows)]
    file_id: [u8; 16],
}

/// Active background waiter listening for profile-scoped second-instance activations.
pub struct ActivationListener {
    #[cfg(windows)]
    stop_event: usize,
    #[cfg(windows)]
    wait_event: usize,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl ActivationToken {
    /// Start the event-driven activation listener; stops cleanly when the returned guard drops.
    pub fn start_listener(
        self,
        on_activate: impl Fn() + Send + 'static,
    ) -> Option<ActivationListener> {
        #[cfg(windows)]
        {
            windows_impl::start_activation_listener(self.serial, &self.file_id, on_activate)
        }
        #[cfg(not(windows))]
        {
            let _ = on_activate;
            None
        }
    }
}

impl Drop for ActivationListener {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            windows_impl::stop_activation_listener(
                self.stop_event,
                self.wait_event,
                self.thread.take(),
            );
        }
    }
}

/// Signal the running instance owning `profile_root` to surface its window cleanly.
pub fn signal_existing_instance(profile_root: impl AsRef<std::path::Path>) -> bool {
    #[cfg(windows)]
    {
        windows_impl::signal_existing_instance(profile_root.as_ref())
    }
    #[cfg(not(windows))]
    {
        let _ = profile_root;
        false
    }
}

/// macOS lease: an exclusive non-blocking `flock(2)` on `<profile>/.stet-profile.lock`.
/// The lock is held by the open file description until the lease is released or dropped.
#[cfg(target_os = "macos")]
mod macos_impl {
    use super::LeaseError;
    use std::fs::{OpenOptions, create_dir_all};
    use std::marker::PhantomData;
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    use std::path::Path;
    use std::rc::Rc;

    pub struct OwnedLease {
        file: std::fs::File,
        _thread_affine: PhantomData<Rc<()>>,
    }

    impl OwnedLease {
        pub fn acquire(root: &Path) -> Result<Self, LeaseError> {
            let check = |root: &Path| -> Result<(), LeaseError> {
                let metadata =
                    std::fs::symlink_metadata(root).map_err(|source| LeaseError::Io {
                        operation: "inspect the profile folder",
                        source,
                    })?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(LeaseError::UnsafeRoot {
                        reason: "the profile root is not an ordinary directory",
                    });
                }
                Ok(())
            };
            match std::fs::symlink_metadata(root) {
                Ok(_) => check(root)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    create_dir_all(root).map_err(|source| LeaseError::Io {
                        operation: "create the profile folder",
                        source,
                    })?;
                    check(root)?;
                }
                Err(source) => {
                    return Err(LeaseError::Io {
                        operation: "inspect the profile folder",
                        source,
                    });
                }
            }
            let lock_path = root.join(".stet-profile.lock");
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(&lock_path)
                .map_err(|source| LeaseError::Io {
                    operation: "open the profile lease file",
                    source,
                })?;
            let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            if result != 0 {
                let source = std::io::Error::last_os_error();
                if source.raw_os_error() == Some(libc::EWOULDBLOCK) {
                    return Err(LeaseError::Busy);
                }
                return Err(LeaseError::Io {
                    operation: "lock the profile",
                    source,
                });
            }
            Ok(Self {
                file,
                _thread_affine: PhantomData,
            })
        }

        pub fn release(self) -> Result<(), LeaseError> {
            let result = unsafe { libc::flock(self.file.as_raw_fd(), libc::LOCK_UN) };
            if result != 0 {
                return Err(LeaseError::Release {
                    source: std::io::Error::last_os_error(),
                });
            }
            drop(self.file);
            Ok(())
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::{ActivationListener, LeaseError};
    use std::marker::PhantomData;
    use std::path::Path;
    use std::ptr::null;
    use std::rc::Rc;
    use std::thread::ThreadId;

    use stet_v2_store::publication::admit_profile_guard_directory;
    use windows_sys::Win32::Foundation::{
        CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_FAILED, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexExW, EVENT_MODIFY_STATE, INFINITE, MUTEX_MODIFY_STATE, OpenEventW,
        ReleaseMutex, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    const MUTEX_NAME_PREFIX: &str = "Global\\StetV2.ProfileWriter.";
    const ACTIVATE_EVENT_PREFIX: &str = "Local\\StetV2.Activate.";

    pub(super) struct OwnedLease {
        mutex: HANDLE,
        activate_event: HANDLE,
        pub(super) serial: u64,
        pub(super) file_id: [u8; 16],
        _directory: stet_v2_store::HeldDirectory,
        owner: ThreadId,
        _not_send_sync: PhantomData<Rc<()>>,
    }

    impl OwnedLease {
        pub(super) fn acquire(root: &Path) -> Result<Self, LeaseError> {
            // Existing checked admission: creates only ordinary directories and
            // rejects aliases/links/redirected ancestors on the store side.
            stet_v2_store::Store::new(root)
                .ensure_root()
                .map_err(|error| match error {
                    stet_v2_store::StoreError::InvalidPath { .. } => LeaseError::UnsafeRoot {
                        reason: "the path or one of its components is not an ordinary directory",
                    },
                    other => LeaseError::Root(other),
                })?;
            let directory = admit_profile_guard_directory(root).map_err(LeaseError::Admission)?;
            let (serial, file_id) = directory.file_identity().map_err(LeaseError::Admission)?;
            let name = prefixed_identity_name(MUTEX_NAME_PREFIX, serial, &file_id);
            let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            let mutex = unsafe {
                CreateMutexExW(null(), wide.as_ptr(), 0, SYNCHRONIZE | MUTEX_MODIFY_STATE)
            };
            if mutex == INVALID_HANDLE_VALUE || mutex.is_null() {
                return Err(LeaseError::Io {
                    operation: "create the profile writer mutex",
                    source: std::io::Error::last_os_error(),
                });
            }
            let wait = unsafe { WaitForSingleObject(mutex, 0) };
            match wait {
                WAIT_OBJECT_0 | WAIT_ABANDONED => {
                    let event_wide: Vec<u16> =
                        prefixed_identity_name(ACTIVATE_EVENT_PREFIX, serial, &file_id)
                            .encode_utf16()
                            .chain(Some(0))
                            .collect();
                    let activate_event = unsafe { CreateEventW(null(), 0, 0, event_wide.as_ptr()) };
                    let activate_event =
                        if activate_event == INVALID_HANDLE_VALUE || activate_event.is_null() {
                            std::ptr::null_mut()
                        } else {
                            activate_event
                        };
                    Ok(Self {
                        mutex,
                        activate_event,
                        serial,
                        file_id,
                        _directory: directory,
                        owner: std::thread::current().id(),
                        _not_send_sync: PhantomData,
                    })
                }
                WAIT_TIMEOUT => {
                    unsafe { CloseHandle(mutex) };
                    Err(LeaseError::Busy)
                }
                WAIT_FAILED => {
                    let source = std::io::Error::last_os_error();
                    unsafe { CloseHandle(mutex) };
                    Err(LeaseError::Io {
                        operation: "wait for the profile writer mutex",
                        source,
                    })
                }
                other => {
                    unsafe { CloseHandle(mutex) };
                    Err(LeaseError::Io {
                        operation: "wait for the profile writer mutex",
                        source: std::io::Error::other(format!(
                            "unexpected wait result 0x{other:08X}"
                        )),
                    })
                }
            }
        }

        pub(super) fn release(mut self) -> Result<(), LeaseError> {
            let mutex = std::mem::replace(&mut self.mutex, std::ptr::null_mut());
            let activate_event = std::mem::replace(&mut self.activate_event, std::ptr::null_mut());
            if !activate_event.is_null() {
                unsafe { CloseHandle(activate_event) };
            }
            if mutex.is_null() {
                return Ok(());
            }
            if self.owner != std::thread::current().id() {
                unsafe { CloseHandle(mutex) };
                return Err(LeaseError::Release {
                    source: std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "profile lease released from a non-owning thread",
                    ),
                });
            }
            let released = unsafe { ReleaseMutex(mutex) } != 0;
            let release_error = if released {
                None
            } else {
                Some(std::io::Error::last_os_error())
            };
            let closed = unsafe { CloseHandle(mutex) } != 0;
            let close_error = if closed {
                None
            } else {
                Some(std::io::Error::last_os_error())
            };
            match (release_error, close_error) {
                (Some(source), _) => Err(LeaseError::Release { source }),
                (None, Some(source)) => Err(LeaseError::Release { source }),
                (None, None) => Ok(()),
            }
        }
    }

    impl Drop for OwnedLease {
        fn drop(&mut self) {
            if !self.activate_event.is_null() {
                unsafe {
                    CloseHandle(self.activate_event);
                }
                self.activate_event = std::ptr::null_mut();
            }
            if self.mutex.is_null() {
                return;
            }
            if self.owner == std::thread::current().id() {
                unsafe {
                    ReleaseMutex(self.mutex);
                }
            }
            unsafe {
                CloseHandle(self.mutex);
            }
            self.mutex = std::ptr::null_mut();
            // Best-effort: release/close failures are not observable in Drop and
            // are deliberately not elevated to panics.
        }
    }

    fn prefixed_identity_name(prefix: &str, serial: u64, file_id: &[u8; 16]) -> String {
        let mut name = String::from(prefix);
        name.push_str(&format!("{serial:016X}."));
        for byte in file_id {
            name.push_str(&format!("{byte:02X}"));
        }
        name
    }

    pub(super) fn signal_existing_instance(root: &Path) -> bool {
        let Ok(directory) = admit_profile_guard_directory(root) else {
            return false;
        };
        let Ok((serial, file_id)) = directory.file_identity() else {
            return false;
        };
        let wide: Vec<u16> = prefixed_identity_name(ACTIVATE_EVENT_PREFIX, serial, &file_id)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr()) };
        if event == INVALID_HANDLE_VALUE || event.is_null() {
            return false;
        }
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        let signaled = unsafe { SetEvent(event) } != 0;
        unsafe { CloseHandle(event) };
        signaled
    }

    pub(super) fn start_activation_listener(
        serial: u64,
        file_id: &[u8; 16],
        on_activate: impl Fn() + Send + 'static,
    ) -> Option<ActivationListener> {
        let stop_event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if stop_event == INVALID_HANDLE_VALUE || stop_event.is_null() {
            return None;
        }
        let wide: Vec<u16> = prefixed_identity_name(ACTIVATE_EVENT_PREFIX, serial, file_id)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let wait_event = unsafe { OpenEventW(SYNCHRONIZE, 0, wide.as_ptr()) };
        if wait_event == INVALID_HANDLE_VALUE || wait_event.is_null() {
            unsafe { CloseHandle(stop_event) };
            return None;
        }
        let stop_raw = stop_event as usize;
        let wait_raw = wait_event as usize;
        let thread = std::thread::Builder::new()
            .name("stet-single-instance".into())
            .spawn(move || {
                let handles = [stop_raw as HANDLE, wait_raw as HANDLE];
                loop {
                    let waited =
                        unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                    if waited == WAIT_OBJECT_0 + 1 {
                        on_activate();
                    } else {
                        break;
                    }
                }
            });
        match thread {
            Ok(handle) => Some(ActivationListener {
                stop_event: stop_raw,
                wait_event: wait_raw,
                thread: Some(handle),
            }),
            Err(_) => {
                unsafe {
                    CloseHandle(wait_event);
                    CloseHandle(stop_event);
                }
                None
            }
        }
    }

    pub(super) fn stop_activation_listener(
        stop_event: usize,
        wait_event: usize,
        thread: Option<std::thread::JoinHandle<()>>,
    ) {
        if stop_event != 0 {
            unsafe { SetEvent(stop_event as HANDLE) };
        }
        if let Some(handle) = thread {
            let _ = handle.join();
        }
        if wait_event != 0 {
            unsafe { CloseHandle(wait_event as HANDLE) };
        }
        if stop_event != 0 {
            unsafe { CloseHandle(stop_event as HANDLE) };
        }
    }

    /// Test-only handle on the same mutex name, without acquiring ownership.
    #[cfg(test)]
    pub(super) fn test_waiter_handle(root: &Path) -> Result<HANDLE, LeaseError> {
        let directory = admit_profile_guard_directory(root).map_err(LeaseError::Admission)?;
        let (serial, file_id) = directory.file_identity().map_err(LeaseError::Admission)?;
        let wide: Vec<u16> = prefixed_identity_name(MUTEX_NAME_PREFIX, serial, &file_id)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mutex =
            unsafe { CreateMutexExW(null(), wide.as_ptr(), 0, SYNCHRONIZE | MUTEX_MODIFY_STATE) };
        if mutex == INVALID_HANDLE_VALUE || mutex.is_null() {
            return Err(LeaseError::Io {
                operation: "create the profile writer mutex",
                source: std::io::Error::last_os_error(),
            });
        }
        Ok(mutex)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_ABANDONED};
    use windows_sys::Win32::System::Threading::{ReleaseMutex, WaitForSingleObject};

    fn scratch(label: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/profile-lease-unit")
            .join(format!(
                "{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn retained_waiter_observes_wait_abandoned_after_owner_thread_exits() {
        let root = scratch("abandoned-waiter");
        // Retain a handle to the same mutex before the owner acquires it.
        let waiter = windows_impl::test_waiter_handle(&root).expect("waiter handle");
        let (ready_tx, ready_rx) = mpsc::channel();
        let acquired_root = root.clone();
        let owner = std::thread::spawn(move || {
            let lease = ProfileLease::acquire(&acquired_root).expect("owner acquires");
            ready_tx.send(()).unwrap();
            // Terminate the owning thread without Drop/ReleaseMutex.
            std::mem::forget(lease);
        });
        ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        owner.join().unwrap();
        let waited = unsafe { WaitForSingleObject(waiter, 5000) };
        assert_eq!(waited, WAIT_ABANDONED);
        assert_eq!(unsafe { ReleaseMutex(waiter) }, 1);
        assert_eq!(unsafe { CloseHandle(waiter) }, 1);
        // The abandoned object is now cleanly released for later use.
        let lease = ProfileLease::acquire(&root).expect("reacquire after abandoned");
        drop(lease);
    }

    #[test]
    fn profile_scoped_activation_signals_only_matching_profile() {
        let root_a = scratch("activate-a");
        let root_b = scratch("activate-b");
        let lease_a = ProfileLease::acquire(&root_a).expect("acquire profile A");
        let token_a = lease_a.activation_token().expect("activation token");

        let (tx, rx) = mpsc::channel();
        let listener = token_a
            .start_listener(move || {
                let _ = tx.send(());
            })
            .expect("listener starts");

        // Signaling another profile never wakes profile A.
        assert!(!signal_existing_instance(&root_b));
        assert!(rx.recv_timeout(Duration::from_millis(120)).is_err());

        // Signaling profile A wakes its listener promptly.
        assert!(signal_existing_instance(&root_a));
        rx.recv_timeout(Duration::from_secs(2))
            .expect("profile A activation signal must be delivered");

        drop(listener);
        lease_a.release().expect("clean release");
    }
}
