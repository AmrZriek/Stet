//! Same-directory staged writes with flush and an atomic replace.
//!
//! The sequence is the one the desktop settings store already proves:
//! stage a sibling file, flush it to the volume, then rename its held handle
//! over the current document on Windows. The
//! current document is never opened for writing, so an interrupted stage leaves
//! the previous document readable and a partial staging file is never loaded.
//!
//! The staging sibling is deliberately left behind when a write fails: it is
//! evidence of the interruption, it is ignored by every read path, and the next
//! successful write truncates and replaces it.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// The open file pins its immediate directory/nonempty tree once opened.
pub(crate) struct PinnedFile {
    file: fs::File,
}

impl std::ops::Deref for PinnedFile {
    type Target = fs::File;
    fn deref(&self) -> &Self::Target {
        &self.file
    }
}
impl Read for PinnedFile {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.file.read(bytes)
    }
}
impl Write for PinnedFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn directory_guard_error(path: &Path, error: crate::artifacts::ArtifactError) -> StoreError {
    use crate::artifacts::ArtifactError;
    match error {
        ArtifactError::MissingDirectory { path } => StoreError::MissingDirectory { path },
        ArtifactError::RootLockFailed { path, source }
        | ArtifactError::InspectFailed { path, source } => {
            read_io(IoOperation::Inspect, &path, source)
        }
        other => StoreError::InvalidPath {
            path: path.to_path_buf(),
            detail: other.to_string(),
        },
    }
}

fn admit_file_parent(path: &Path) -> Result<crate::artifacts::DirectoryGuard, StoreError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let absolute = std::path::absolute(parent)
        .map_err(|error| read_io(IoOperation::Inspect, parent, error))?;
    crate::artifacts::admit_directory(&absolute)
        .map_err(|error| directory_guard_error(parent, error))
}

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
    #[cfg(windows)]
    {
        let absolute = std::path::absolute(directory)
            .map_err(|error| write_io(IoOperation::CreateDirectory, directory, error))?;
        crate::artifacts::validate_managed_directory(&absolute)
            .map_err(|error| directory_guard_error(directory, error))?;

        // An already-existing final root needs one root-only admission and no
        // creation or global ancestor locking.
        match crate::artifacts::admit_directory(&absolute) {
            Ok(guard) => {
                drop(guard);
                return Ok(());
            }
            Err(crate::artifacts::ArtifactError::MissingDirectory { .. }) => {}
            Err(error) => return Err(directory_guard_error(directory, error)),
        }

        // Find the nearest existing checked ancestor, then create one child at
        // a time while holding only that immediate parent.
        let mut missing = Vec::new();
        let mut current = absolute;
        let mut guard = loop {
            match crate::artifacts::admit_directory(&current) {
                Ok(guard) => break guard,
                Err(crate::artifacts::ArtifactError::MissingDirectory { .. }) => {
                    let name = current
                        .file_name()
                        .ok_or_else(|| StoreError::MissingDirectory {
                            path: directory.to_path_buf(),
                        })?
                        .to_os_string();
                    missing.push(name);
                    current = current
                        .parent()
                        .ok_or_else(|| StoreError::MissingDirectory {
                            path: directory.to_path_buf(),
                        })?
                        .to_path_buf();
                }
                Err(error) => return Err(directory_guard_error(&current, error)),
            }
        };
        for name in missing.into_iter().rev() {
            current.push(name);
            match fs::create_dir(&current) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(write_io(IoOperation::CreateDirectory, &current, error));
                }
            }
            let child = crate::artifacts::admit_directory(&current)
                .map_err(|error| directory_guard_error(&current, error))?;
            drop(guard);
            guard = child;
        }
        drop(guard);
        Ok(())
    }
    #[cfg(not(windows))]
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
    write_staged_inner(staging, target, bytes, policy, false)
}

/// A prepared exclusive staging write. The file is created with `create_new`
/// and held until `commit` writes, flushes and renames it exactly once.
pub(crate) struct PreparedStagedWrite {
    file: PinnedFile,
    staging: PathBuf,
    target: PathBuf,
    policy: WritePolicy,
}

impl PreparedStagedWrite {
    /// Write, flush and publish. Consumes the prepared value; a failure leaves
    /// the exclusive staging entry in place for recovery.
    ///
    /// Quota and simulated full-volume accounting apply to the bytes supplied
    /// here, not to the empty prepare call. A budget failure writes the partial
    /// prefix, flushes it and leaves the current document untouched.
    pub(crate) fn commit_with(mut self, bytes: &[u8]) -> Result<StagedWrite, StoreError> {
        let attempted = check_write_size(&self.target, bytes, &self.policy)?;
        if let Some(budget) = self.policy.staging_budget()
            && attempted > budget
        {
            let allowed = usize::try_from(budget.min(attempted)).unwrap_or(bytes.len());
            self.file
                .write_all(&bytes[..allowed])
                .map_err(|error| write_io(IoOperation::WriteStaging, &self.staging, error))?;
            self.file
                .flush()
                .map_err(|error| write_io(IoOperation::WriteStaging, &self.staging, error))?;
            return Err(StoreError::DiskFull {
                operation: IoOperation::WriteStaging,
                path: self.staging.to_path_buf(),
                detail: format!(
                    "simulated full volume: staging budget {budget} bytes is below document {attempted} bytes"
                ),
            });
        }
        self.file
            .write_all(bytes)
            .map_err(|error| write_io(IoOperation::WriteStaging, &self.staging, error))?;
        self.file
            .sync_all()
            .map_err(|error| write_io(IoOperation::SyncStaging, &self.staging, error))?;
        replace(&self.file, &self.staging, &self.target)?;
        Ok(StagedWrite {
            staging: self.staging,
            target: self.target,
            bytes: attempted,
        })
    }
}

/// Create the exclusive staging entry and hold it without writing. The caller
/// commits later; the entry is never truncated, reused or overwritten.
pub(crate) fn begin_new_staged(
    staging: &Path,
    target: &Path,
    policy: &WritePolicy,
) -> Result<PreparedStagedWrite, StoreError> {
    let file = open_write_file(staging, WriteOpen::CreateNew)?;
    Ok(PreparedStagedWrite {
        file,
        staging: staging.to_path_buf(),
        target: target.to_path_buf(),
        policy: policy.clone(),
    })
}

fn write_staged_inner(
    staging: &Path,
    target: &Path,
    bytes: &[u8],
    policy: &WritePolicy,
    exclusive: bool,
) -> Result<StagedWrite, StoreError> {
    let attempted = check_write_size(target, bytes, policy)?;
    let mut file = if exclusive {
        // Parent must already exist. Failure retains an occupied .new entry.
        open_write_file(staging, WriteOpen::CreateNew)?
    } else {
        if let Some(parent) = staging.parent() {
            ensure_directory(parent)?;
        }
        open_staging(staging)?
    };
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
    replace(&file, staging, target)?;
    Ok(StagedWrite {
        staging: staging.to_path_buf(),
        target: target.to_path_buf(),
        bytes: attempted,
    })
}

/// Refuse oversize input before creating directories, replacing a backup or
/// quarantining the existing current document.
pub(crate) fn check_write_size(
    target: &Path,
    bytes: &[u8],
    policy: &WritePolicy,
) -> Result<u64, StoreError> {
    let attempted = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if attempted > policy.max_document_bytes {
        return Err(StoreError::QuotaExceeded {
            path: target.to_path_buf(),
            limit: policy.max_document_bytes,
            attempted,
        });
    }
    Ok(attempted)
}

/// Atomically replace `target` with `staging`.
#[cfg(windows)]
fn replace(file: &fs::File, _staging: &Path, target: &Path) -> Result<(), StoreError> {
    // Resolve only the directory, never an occupied destination link. Ancestor
    // traversal is a separate boundary from this held-source rename.
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let absolute_parent = parent
        .canonicalize()
        .map_err(|error| write_io(IoOperation::Replace, target, error))?;
    let target = absolute_parent.join(target.file_name().unwrap_or_default());
    let mut attempt = 0u8;
    loop {
        match crate::artifacts::rename_open_file(file, &target, true) {
            Ok(()) => return Ok(()),
            Err(crate::artifacts::PublishFailure::Io(error))
                if attempt < 4 && matches!(error.raw_os_error(), Some(5 | 32)) =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(failure) => {
                let error = match failure {
                    crate::artifacts::PublishFailure::Io(error) => error,
                    crate::artifacts::PublishFailure::Exists => {
                        io::Error::new(io::ErrorKind::AlreadyExists, "document destination exists")
                    }
                };
                return Err(write_io(IoOperation::Replace, &target, error));
            }
        }
    }
}

/// Rename on platforms where a same-directory rename is atomic. A read-only
/// current document is refused explicitly: POSIX rename would otherwise
/// replace it because the directory is writable, unlike the Windows contract.
#[cfg(not(windows))]
fn replace(_file: &fs::File, staging: &Path, target: &Path) -> Result<(), StoreError> {
    if let Ok(metadata) = fs::symlink_metadata(target)
        && metadata.permissions().readonly()
    {
        let error = io::Error::new(
            io::ErrorKind::PermissionDenied,
            "current document is read-only",
        );
        return Err(write_io(IoOperation::Replace, target, error));
    }
    fs::rename(staging, target).map_err(|error| write_io(IoOperation::Replace, target, error))
}

#[cfg(windows)]
fn staging_link_count(file: &fs::File) -> io::Result<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: file owns a live handle; the API initializes info on success.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { info.assume_init() }.nNumberOfLinks)
}

fn open_staging(path: &Path) -> Result<PinnedFile, StoreError> {
    let file = open_write_file(path, WriteOpen::CreateOrOpen)?;
    file.set_len(0)
        .map_err(|error| write_io(IoOperation::WriteStaging, path, error))?;
    Ok(file)
}

/// Open a bounded log for append or explicit clearing. The same checked handle
/// supplies its length, data writes and optional rotation; no pathname reopen.
pub(crate) fn open_log_file(path: &Path, create: bool) -> Result<PinnedFile, StoreError> {
    let file = open_write_file(
        path,
        if create {
            WriteOpen::CreateOrOpen
        } else {
            WriteOpen::Existing
        },
    )?;
    // The handle excludes other writers, so positioning once at EOF preserves
    // whole-record appends without requiring an unguarded append-only reopen.
    use std::io::{Seek, SeekFrom};
    (&file.file)
        .seek(SeekFrom::End(0))
        .map_err(|error| write_io(IoOperation::WriteStaging, path, error))?;
    Ok(file)
}

pub(crate) fn rotate_log_file(file: &PinnedFile, target: &Path) -> Result<(), StoreError> {
    #[cfg(windows)]
    {
        let target = std::path::absolute(target)
            .map_err(|error| write_io(IoOperation::Replace, target, error))?;
        crate::artifacts::rename_open_file(file, &target, false).map_err(|error| match error {
            crate::artifacts::PublishFailure::Io(source) => {
                write_io(IoOperation::Replace, &target, source)
            }
            crate::artifacts::PublishFailure::Exists => write_io(
                IoOperation::Replace,
                &target,
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "rotated log slot is already occupied",
                ),
            ),
        })
    }
    #[cfg(target_os = "macos")]
    {
        crate::artifacts::rename_open_file_exclusive(&file.file, target).map_err(
            |error| match error {
                crate::artifacts::PublishFailure::Io(source) => {
                    write_io(IoOperation::Replace, target, source)
                }
                crate::artifacts::PublishFailure::Exists => write_io(
                    IoOperation::Replace,
                    target,
                    io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "rotated log slot is already occupied",
                    ),
                ),
            },
        )
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = file;
        Err(write_io(
            IoOperation::Replace,
            target,
            io::Error::new(
                io::ErrorKind::Unsupported,
                "held no-replace log rotation requires Windows or macOS",
            ),
        ))
    }
}

enum WriteOpen {
    Existing,
    CreateOrOpen,
    CreateNew,
}

fn open_write_file(path: &Path, mode: WriteOpen) -> Result<PinnedFile, StoreError> {
    let guard = admit_file_parent(path)?;
    let mut options = OpenOptions::new();
    // Never truncate until the opened identity has been inspected. Refuse all
    // other writers/deleters for the full write/flush/rename transaction.
    options.write(true);
    match mode {
        WriteOpen::Existing => {}
        WriteOpen::CreateOrOpen => {
            options.create(true);
        }
        WriteOpen::CreateNew => {
            options.create_new(true);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .access_mode(0x4000_0000 | 0x0001_0000)
            .share_mode(1)
            .custom_flags(0x0020_0000);
    }
    let file = {
        #[allow(unused_mut)]
        let mut attempt = 0u8;
        loop {
            match options.open(path) {
                Ok(file) => break file,
                #[cfg(windows)]
                Err(error) if attempt < 4 && matches!(error.raw_os_error(), Some(5 | 32)) => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_error)
                    if matches!(mode, WriteOpen::CreateNew)
                        && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) =>
                {
                    // A directory occupying the exclusive staging name is a
                    // permission-style refusal on every platform; Unix would
                    // otherwise report AlreadyExists/IsADirectory.
                    return Err(write_io(
                        IoOperation::CreateStaging,
                        path,
                        io::Error::new(
                            io::ErrorKind::PermissionDenied,
                            "staging path is occupied by a directory",
                        ),
                    ));
                }
                Err(error) => {
                    return Err(write_io(IoOperation::CreateStaging, path, error));
                }
            }
        }
    };
    let metadata = file
        .metadata()
        .map_err(|error| write_io(IoOperation::Inspect, path, error))?;
    if !metadata.is_file() || crate::artifacts::is_reparse_point(&metadata) {
        return Err(StoreError::InvalidPath {
            path: path.to_path_buf(),
            detail: "staging document is not an ordinary file".to_owned(),
        });
    }
    #[cfg(windows)]
    if staging_link_count(&file).map_err(|error| write_io(IoOperation::Inspect, path, error))? != 1
    {
        return Err(StoreError::InvalidPath {
            path: path.to_path_buf(),
            detail: "staging document has multiple hard links".to_owned(),
        });
    }
    // The opened file now pins the nonempty tree; release the admission guard.
    drop(guard);
    Ok(PinnedFile { file })
}

/// Read a file whole, refusing anything above the configured byte limit.
pub(crate) fn read_limited(path: &Path, policy: &WritePolicy) -> Result<Vec<u8>, StoreError> {
    let file = open_document_read(path)?;
    let metadata = file
        .metadata()
        .map_err(|error| read_io(IoOperation::Inspect, path, error))?;
    if !metadata.is_file() || crate::artifacts::is_reparse_point(&metadata) {
        return Err(StoreError::InvalidPath {
            path: path.to_path_buf(),
            detail: "stored document is not an ordinary file".to_owned(),
        });
    }
    if metadata.len() > policy.max_document_bytes {
        return Err(StoreError::QuotaExceeded {
            path: path.to_path_buf(),
            limit: policy.max_document_bytes,
            attempted: metadata.len(),
        });
    }
    let mut bytes = Vec::new();
    file.take(policy.max_document_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| read_io(IoOperation::Read, path, error))?;
    if bytes.len() as u64 > policy.max_document_bytes {
        return Err(StoreError::QuotaExceeded {
            path: path.to_path_buf(),
            limit: policy.max_document_bytes,
            attempted: bytes.len() as u64,
        });
    }
    Ok(bytes)
}

fn open_document_read(path: &Path) -> Result<PinnedFile, StoreError> {
    let guard = admit_file_parent(path).map_err(|error| match error {
        StoreError::MissingDirectory { .. } => StoreError::Missing {
            path: path.to_path_buf(),
        },
        other => other,
    })?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Inspect the link itself, and keep the same ordinary file stable during
        // metadata inspection and reading. Parent-directory traversal is separate.
        options.share_mode(1).custom_flags(0x0020_0000);
    }
    let file = options
        .open(path)
        .map_err(|error| read_io(IoOperation::Read, path, error))?;
    let metadata = file
        .metadata()
        .map_err(|error| read_io(IoOperation::Inspect, path, error))?;
    if !metadata.is_file() || crate::artifacts::is_reparse_point(&metadata) {
        return Err(StoreError::InvalidPath {
            path: path.to_path_buf(),
            detail: "stored document is not an ordinary file".to_owned(),
        });
    }
    drop(guard);
    Ok(PinnedFile { file })
}

/// Retain bytes through a stable, no-follow source handle. Backups use a staged
/// entry replacement; quarantine uses exclusive creation, never fs::copy's
/// truncating destination semantics. Failed copies remain as evidence.
pub(crate) fn copy_retained(
    source: &Path,
    target: &Path,
    staging: Option<&Path>,
    operation: IoOperation,
) -> Result<(), StoreError> {
    let mut source_file = open_document_read(source)?;
    if let Some(parent) = target.parent() {
        ensure_directory(parent)?;
    }
    let mut destination = match staging {
        Some(path) => open_staging(path)?,
        None => {
            let guard = admit_file_parent(target)?;
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1);
            }
            let file = options
                .open(target)
                .map_err(|error| write_io(operation, target, error))?;
            drop(guard);
            PinnedFile { file }
        }
    };
    copy_document_bytes(
        &mut source_file,
        &mut destination,
        source,
        target,
        operation,
    )?;
    destination
        .sync_all()
        .map_err(|error| write_io(operation, target, error))?;
    if let Some(path) = staging {
        replace(&destination, path, target)?;
    }
    Ok(())
}

fn copy_document_bytes(
    reader: &mut impl Read,
    writer: &mut impl Write,
    source: &Path,
    target: &Path,
    operation: IoOperation,
) -> Result<(), StoreError> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(read_io(IoOperation::Read, source, error)),
        };
        writer
            .write_all(&buffer[..count])
            .map_err(|error| write_io(operation, target, error))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn held_document_reader_refuses_publication_then_allows_retry() {
        let root = std::env::temp_dir().join(format!(
            "stet-reader-publish-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let target = root.join("settings.json");
        fs::write(&target, b"old snapshot").unwrap();
        let reader = open_document_read(&target).unwrap();
        let staging = root.join("settings.next.json");
        let refused = write_staged(&staging, &target, b"new document", &WritePolicy::new());
        assert!(refused.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old snapshot");
        assert_eq!(fs::read(&staging).unwrap(), b"new document");
        assert!(
            fs::rename(&root, root.with_extension("moved")).is_err(),
            "the reader must keep its admitted parent pinned"
        );
        drop(reader);
        write_staged(&staging, &target, b"new document", &WritePolicy::new()).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new document");
    }

    #[test]
    fn policy_defaults_are_explicit() {
        let policy = WritePolicy::new();
        assert_eq!(policy.max_document_bytes(), DEFAULT_MAX_DOCUMENT_BYTES);
        assert_eq!(policy.staging_budget(), None);
        let policy = policy.with_max_document_bytes(64).with_staging_budget(8);
        assert_eq!(policy.max_document_bytes(), 64);
        assert_eq!(policy.staging_budget(), Some(8));
    }

    #[test]
    fn retained_copy_reports_the_side_that_actually_failed() {
        struct BrokenRead;
        impl Read for BrokenRead {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::from_raw_os_error(5))
            }
        }
        struct FullWrite;
        impl Write for FullWrite {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::from_raw_os_error(112))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let source = Path::new("source.json");
        let target = Path::new("backup.json");
        let mut output = Vec::new();
        let read_error = copy_document_bytes(
            &mut BrokenRead,
            &mut output,
            source,
            target,
            IoOperation::CopyBackup,
        )
        .unwrap_err();
        assert!(
            matches!(read_error, StoreError::Io { operation: IoOperation::Read, ref path, code: Some(5), .. } if path == source)
        );
        assert!(output.is_empty());
        let write_error = copy_document_bytes(
            &mut io::Cursor::new(b"source bytes"),
            &mut FullWrite,
            source,
            target,
            IoOperation::CopyQuarantine,
        )
        .unwrap_err();
        #[cfg(windows)]
        assert!(
            matches!(write_error, StoreError::DiskFull { operation: IoOperation::CopyQuarantine, ref path, .. } if path == target)
        );
        #[cfg(not(windows))]
        assert_eq!(write_error.path(), Some(target));
    }

    #[cfg(windows)]
    #[test]
    fn held_stage_denies_other_writers_and_rename_until_its_own_publish() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join(".runtime/remaining-2026-10-18/store-held-stage")
            .join(format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        let staging = root.join("record.next");
        let target = root.join("record");
        let mut held = open_staging(&staging).unwrap();
        held.write_all(b"verified stage bytes").unwrap();
        assert_eq!(
            fs::write(&staging, b"attacker bytes")
                .unwrap_err()
                .raw_os_error(),
            Some(32)
        );
        assert_eq!(
            fs::rename(&staging, root.join("moved"))
                .unwrap_err()
                .raw_os_error(),
            Some(32)
        );
        held.sync_all().unwrap();
        replace(&held, &staging, &target).unwrap();
        drop(held);
        assert!(!staging.exists());
        assert_eq!(fs::read(target).unwrap(), b"verified stage bytes");
    }

    #[cfg(windows)]
    #[test]
    fn held_stage_pins_its_ancestor_while_allowing_its_own_publication() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join(".runtime/remaining-2026-10-18/store-stage-ancestor")
            .join(format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        let parent = root.join("parent");
        let leaf = parent.join("leaf");
        ensure_directory(&leaf).unwrap();
        let staging = leaf.join("record.next");
        let target = leaf.join("record");
        let mut held = open_staging(&staging).unwrap();
        held.write_all(b"inside held directory").unwrap();
        // Keeping ancestors pinned must not prevent unrelated sibling renames
        // for the whole transaction (or a long artifact download).
        let unrelated = root.join("unrelated");
        fs::create_dir(&unrelated).unwrap();
        fs::rename(&unrelated, root.join("renamed-unrelated")).unwrap();
        // The held child pins the nonempty tree; ancestor rename is refused
        // with access-denied (5), while the old global parent guard produced 32.
        assert_eq!(
            fs::rename(&parent, root.join("moved-parent"))
                .unwrap_err()
                .raw_os_error(),
            Some(5)
        );
        assert!(fs::rename(&leaf, parent.join("moved-leaf")).is_err());
        replace(&held, &staging, &target).unwrap();
        drop(held);
        assert_eq!(fs::read(target).unwrap(), b"inside held directory");
        assert!(!root.join("moved-parent").exists());
    }

    #[cfg(windows)]
    #[test]
    fn quarantine_exclusive_copy_never_truncates_an_occupied_link() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join(".runtime/remaining-2026-10-18/store-copy-exclusive")
            .join(format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source");
        let other = root.join("other");
        let target = root.join("rejected");
        fs::write(&source, b"corrupt source bytes").unwrap();
        fs::write(&other, b"unrelated bytes").unwrap();
        std::os::windows::fs::symlink_file(&other, &target).unwrap();
        assert!(copy_retained(&source, &target, None, IoOperation::CopyQuarantine).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"unrelated bytes");
        assert_eq!(fs::read(&source).unwrap(), b"corrupt source bytes");
        assert!(
            fs::symlink_metadata(target)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}
