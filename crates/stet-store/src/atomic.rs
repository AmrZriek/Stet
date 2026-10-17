//! Same-directory staged writes with flush and an atomic replace.
//!
//! The sequence is the one the desktop settings store already proves:
//! stage a sibling file, flush it to the volume, then move it over the current
//! document with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`. The
//! current document is never opened for writing, so an interrupted stage leaves
//! the previous document readable and a partial staging file is never loaded.
//!
//! The staging sibling is deliberately left behind when a write fails: it is
//! evidence of the interruption, it is ignored by every read path, and the next
//! successful write truncates and replaces it.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::error::{IoOperation, StoreError, read_io, write_io};

/// Documents larger than this are refused before a staging file is created.
pub const DEFAULT_MAX_DOCUMENT_BYTES: u64 = 8 * 1024 * 1024;

/// Size limits and deterministic failure simulation for one store.
///
/// `max_document_bytes` is a real policy limit. `staging_budget` exists so a
/// test can exercise the full-disk surface without filling a volume: a write
/// larger than the budget fails with [`StoreError::DiskFull`] after the budget
/// has been written, exactly as an exhausted volume would.
#[derive(Clone, Debug)]
pub struct WritePolicy {
    max_document_bytes: u64,
    staging_budget: Option<u64>,
}

impl Default for WritePolicy {
    fn default() -> Self {
        Self {
            max_document_bytes: DEFAULT_MAX_DOCUMENT_BYTES,
            staging_budget: None,
        }
    }
}

impl WritePolicy {
    /// The default policy: 8 MiB per document, no simulated budget.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the largest document this store accepts, in bytes.
    pub fn with_max_document_bytes(mut self, max_document_bytes: u64) -> Self {
        self.max_document_bytes = max_document_bytes;
        self
    }

    /// Simulate an exhausted volume: writes above `budget` bytes fail as full.
    pub fn with_staging_budget(mut self, budget: u64) -> Self {
        self.staging_budget = Some(budget);
        self
    }

    /// The configured document byte limit.
    pub fn max_document_bytes(&self) -> u64 {
        self.max_document_bytes
    }

    /// The simulated staging budget, when one is configured.
    pub fn staging_budget(&self) -> Option<u64> {
        self.staging_budget
    }
}

/// What a completed staged write did.
#[derive(Clone, Debug)]
pub(crate) struct StagedWrite {
    pub staging: PathBuf,
    pub target: PathBuf,
    pub bytes: u64,
}

/// Create a store directory (and any missing parents) or report why not.
pub(crate) fn ensure_directory(directory: &Path) -> Result<(), StoreError> {
    match fs::create_dir_all(directory) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Err(StoreError::MissingDirectory {
                path: directory.to_path_buf(),
            })
        }
        Err(error) => Err(write_io(IoOperation::CreateDirectory, directory, error)),
    }
}

/// Stage `bytes` at `staging`, flush them, then replace `target`.
pub(crate) fn write_staged(
    staging: &Path,
    target: &Path,
    bytes: &[u8],
    policy: &WritePolicy,
) -> Result<StagedWrite, StoreError> {
    let attempted = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if attempted > policy.max_document_bytes {
        return Err(StoreError::QuotaExceeded {
            path: target.to_path_buf(),
            limit: policy.max_document_bytes,
            attempted,
        });
    }
    if let Some(parent) = staging.parent() {
        ensure_directory(parent)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(staging)
        .map_err(|error| write_io(IoOperation::CreateStaging, staging, error))?;
    match policy.staging_budget {
        Some(budget) if attempted > budget => {
            let allowed = usize::try_from(budget.min(attempted)).unwrap_or(bytes.len());
            file.write_all(&bytes[..allowed])
                .map_err(|error| write_io(IoOperation::WriteStaging, staging, error))?;
            file.flush()
                .map_err(|error| write_io(IoOperation::WriteStaging, staging, error))?;
            return Err(StoreError::DiskFull {
                operation: IoOperation::WriteStaging,
                path: staging.to_path_buf(),
                detail: format!(
                    "simulated full volume: staging budget {budget} bytes is below document {attempted} bytes"
                ),
            });
        }
        _ => file
            .write_all(bytes)
            .map_err(|error| write_io(IoOperation::WriteStaging, staging, error))?,
    }
    file.sync_all()
        .map_err(|error| write_io(IoOperation::SyncStaging, staging, error))?;
    drop(file);
    replace(staging, target)?;
    Ok(StagedWrite {
        staging: staging.to_path_buf(),
        target: target.to_path_buf(),
        bytes: attempted,
    })
}

/// Atomically replace `target` with `staging`.
#[cfg(windows)]
fn replace(staging: &Path, target: &Path) -> Result<(), StoreError> {
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let from = wide_path(staging)?;
    let to = wide_path(target)?;
    // SAFETY: both paths are NUL-terminated UTF-16 buffers that outlive the
    // call, and no other thread holds them. The API does not retain them.
    let replaced = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        return Err(write_io(
            IoOperation::Replace,
            target,
            io::Error::last_os_error(),
        ));
    }
    Ok(())
}

/// Rename on platforms where a same-directory rename is atomic.
#[cfg(not(windows))]
fn replace(staging: &Path, target: &Path) -> Result<(), StoreError> {
    fs::rename(staging, target).map_err(|error| write_io(IoOperation::Replace, target, error))
}

#[cfg(windows)]
fn wide_path(path: &Path) -> Result<Vec<u16>, StoreError> {
    use std::os::windows::ffi::OsStrExt;

    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        // A NUL inside the path cannot be represented to Win32.
        return Err(StoreError::InvalidPath {
            path: path.to_path_buf(),
            detail: "path contains an embedded NUL".to_owned(),
        });
    }
    wide.push(0);
    Ok(wide)
}

/// Read a file whole, refusing anything above the configured byte limit.
pub(crate) fn read_limited(path: &Path, policy: &WritePolicy) -> Result<Vec<u8>, StoreError> {
    let metadata =
        fs::metadata(path).map_err(|error| read_io(IoOperation::Inspect, path, error))?;
    if metadata.len() > policy.max_document_bytes {
        return Err(StoreError::QuotaExceeded {
            path: path.to_path_buf(),
            limit: policy.max_document_bytes,
            attempted: metadata.len(),
        });
    }
    fs::read(path).map_err(|error| read_io(IoOperation::Read, path, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_defaults_are_explicit() {
        let policy = WritePolicy::new();
        assert_eq!(policy.max_document_bytes(), DEFAULT_MAX_DOCUMENT_BYTES);
        assert_eq!(policy.staging_budget(), None);
        let policy = policy.with_max_document_bytes(64).with_staging_budget(8);
        assert_eq!(policy.max_document_bytes(), 64);
        assert_eq!(policy.staging_budget(), Some(8));
    }
}
