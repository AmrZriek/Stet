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
    #[cfg(not(windows))]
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
        #[cfg(not(windows))]
        {
            let _ = profile_root;
            Err(LeaseError::Unsupported {
                reason: "the profile writer lease requires Windows",
            })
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
        #[cfg(not(windows))]
        {
            Ok(())
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::LeaseError;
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
        CreateMutexExW, MUTEX_MODIFY_STATE, ReleaseMutex, WaitForSingleObject,
    };

    const MUTEX_NAME_PREFIX: &str = "Global\\StetV2.ProfileWriter.";

    pub(super) struct OwnedLease {
        mutex: HANDLE,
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
            let name = mutex_name(serial, &file_id);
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
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self {
                    mutex,
                    _directory: directory,
                    owner: std::thread::current().id(),
                    _not_send_sync: PhantomData,
                }),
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

    fn mutex_name(serial: u64, file_id: &[u8; 16]) -> String {
        let mut name = String::from(MUTEX_NAME_PREFIX);
        name.push_str(&format!("{serial:016X}."));
        for byte in file_id {
            name.push_str(&format!("{byte:02X}"));
        }
        name
    }

    /// Test-only handle on the same mutex name, without acquiring ownership.
    #[cfg(test)]
    pub(super) fn test_waiter_handle(root: &Path) -> Result<HANDLE, LeaseError> {
        let directory = admit_profile_guard_directory(root).map_err(LeaseError::Admission)?;
        let (serial, file_id) = directory.file_identity().map_err(LeaseError::Admission)?;
        let wide: Vec<u16> = mutex_name(serial, &file_id)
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
}
