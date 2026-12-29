//! Typed failure surfaces for the storage boundary.
//!
//! Every fallible step of a store operation reports which filesystem step
//! failed, on which path, and — where the operating system told us — whether
//! the location was read-only or the volume was full. Callers present these
//! values instead of assuming the previous document survived.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// The filesystem step that produced a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoOperation {
    /// Creating the store directory or a parent directory of a document.
    CreateDirectory,
    /// Reading metadata for a document.
    Inspect,
    /// Reading document bytes.
    Read,
    /// Creating the staging sibling of a document.
    CreateStaging,
    /// Writing document bytes into the staging sibling.
    WriteStaging,
    /// Flushing the staging sibling to the volume.
    SyncStaging,
    /// Replacing the current document with the staged bytes.
    Replace,
    /// Copying the last readable document to its backup.
    CopyBackup,
    /// Copying an unreadable document to a quarantine name.
    CopyQuarantine,
    /// Shifting or dropping a rotated log file.
    Rotate,
}

impl IoOperation {
    /// Short human-readable name used in messages.
    pub fn as_str(self) -> &'static str {
        match self {
            IoOperation::CreateDirectory => "create directory",
            IoOperation::Inspect => "inspect",
            IoOperation::Read => "read",
            IoOperation::CreateStaging => "create staging file",
            IoOperation::WriteStaging => "write staging file",
            IoOperation::SyncStaging => "flush staging file",
            IoOperation::Replace => "replace document",
            IoOperation::CopyBackup => "copy backup",
            IoOperation::CopyQuarantine => "copy quarantine",
            IoOperation::Rotate => "rotate log file",
        }
    }
}

/// A typed storage failure. No variant is produced by panicking.
#[derive(Debug)]
pub enum StoreError {
    /// The requested document does not exist.
    Missing { path: PathBuf },
    /// The store root directory does not exist.
    MissingDirectory { path: PathBuf },
    /// The location refused the operation because it is read-only.
    ReadOnly {
        operation: IoOperation,
        path: PathBuf,
    },
    /// The volume reported that it is full.
    DiskFull {
        operation: IoOperation,
        path: PathBuf,
        detail: String,
    },
    /// Any other filesystem failure, with the original error preserved.
    Io {
        operation: IoOperation,
        path: PathBuf,
        code: Option<i32>,
        source: io::Error,
    },
    /// A document exceeds the configured byte limit.
    QuotaExceeded {
        path: PathBuf,
        limit: u64,
        attempted: u64,
    },
    /// A document name or managed storage path is unsafe or redirects elsewhere.
    InvalidPath { path: PathBuf, detail: String },
    /// A document body is not storable under its declared schema.
    InvalidDocument { path: PathBuf, detail: String },
    /// A document could not be decoded. The unreadable bytes are retained under
    /// the reported quarantine path when one is available.
    Corrupt {
        path: PathBuf,
        detail: String,
        quarantined: Option<PathBuf>,
        backup: Option<String>,
    },
    /// The document names a schema newer than this build understands. Its bytes
    /// are never read into a body and never overwritten.
    FutureSchema {
        path: PathBuf,
        found: u32,
        supported: u32,
    },
    /// A document from an older schema could not be upgraded.
    Migration {
        path: PathBuf,
        from: u32,
        to: u32,
        detail: String,
    },
}

impl StoreError {
    /// True when the document or directory simply does not exist.
    pub fn is_missing(&self) -> bool {
        matches!(
            self,
            StoreError::Missing { .. } | StoreError::MissingDirectory { .. }
        )
    }

    /// The path this failure refers to, when it refers to one path.
    pub fn path(&self) -> Option<&Path> {
        match self {
            StoreError::Missing { path }
            | StoreError::MissingDirectory { path }
            | StoreError::ReadOnly { path, .. }
            | StoreError::DiskFull { path, .. }
            | StoreError::Io { path, .. }
            | StoreError::QuotaExceeded { path, .. }
            | StoreError::InvalidPath { path, .. }
            | StoreError::InvalidDocument { path, .. }
            | StoreError::Corrupt { path, .. }
            | StoreError::FutureSchema { path, .. }
            | StoreError::Migration { path, .. } => Some(path),
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Missing { path } => {
                write!(formatter, "no stored document at {}", path.display())
            }
            StoreError::MissingDirectory { path } => {
                write!(
                    formatter,
                    "store directory {} does not exist",
                    path.display()
                )
            }
            StoreError::ReadOnly { operation, path } => write!(
                formatter,
                "{} refused for {}: location is read-only",
                operation.as_str(),
                path.display()
            ),
            StoreError::DiskFull {
                operation,
                path,
                detail,
            } => write!(
                formatter,
                "{} refused for {}: volume is full ({detail})",
                operation.as_str(),
                path.display()
            ),
            StoreError::Io {
                operation,
                path,
                source,
                ..
            } => write!(
                formatter,
                "{} failed for {}: {source}",
                operation.as_str(),
                path.display()
            ),
            StoreError::QuotaExceeded {
                path,
                limit,
                attempted,
            } => write!(
                formatter,
                "document {} is {attempted} bytes, above the {limit}-byte limit",
                path.display()
            ),
            StoreError::InvalidPath { path, detail } => {
                write!(
                    formatter,
                    "unsafe storage path {}: {detail}",
                    path.display()
                )
            }
            StoreError::InvalidDocument { path, detail } => {
                write!(formatter, "invalid document {}: {detail}", path.display())
            }
            StoreError::Corrupt {
                path,
                detail,
                quarantined,
                backup,
            } => {
                write!(formatter, "corrupt document {}: {detail}", path.display())?;
                if let Some(quarantined) = quarantined {
                    write!(formatter, "; retained as {}", quarantined.display())?;
                }
                if let Some(backup) = backup {
                    write!(formatter, "; backup unusable: {backup}")?;
                }
                Ok(())
            }
            StoreError::FutureSchema {
                path,
                found,
                supported,
            } => write!(
                formatter,
                "document {} requires schema {found} but this build stores schema {supported}; bytes preserved",
                path.display()
            ),
            StoreError::Migration {
                path,
                from,
                to,
                detail,
            } => write!(
                formatter,
                "document {} could not migrate from schema {from} to {to}: {detail}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// How the operating system described a failed write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteFault {
    ReadOnly,
    DiskFull,
    Missing,
    Other,
}

/// Classify a write failure from its raw OS error code.
pub(crate) fn classify(error: &io::Error) -> WriteFault {
    #[cfg(windows)]
    {
        // Win32 error codes: shared, write-protected, disk full, handle full,
        // file not found, path not found, invalid drive, directory name invalid.
        if let Some(code) = error.raw_os_error() {
            return match code {
                5 | 19 | 21 => WriteFault::ReadOnly,
                39 | 112 => WriteFault::DiskFull,
                2 | 3 | 15 | 123 => WriteFault::Missing,
                _ => WriteFault::Other,
            };
        }
    }
    #[cfg(not(windows))]
    {
        // POSIX errno: EACCES, EROFS, ENOSPC, ENOENT, ENOTDIR.
        if let Some(code) = error.raw_os_error() {
            return match code {
                13 | 30 => WriteFault::ReadOnly,
                28 => WriteFault::DiskFull,
                2 | 20 => WriteFault::Missing,
                _ => WriteFault::Other,
            };
        }
    }
    match error.kind() {
        io::ErrorKind::NotFound => WriteFault::Missing,
        io::ErrorKind::PermissionDenied => WriteFault::ReadOnly,
        _ => WriteFault::Other,
    }
}

/// Map a failed write step to the typed error the caller reads.
pub(crate) fn write_io(operation: IoOperation, path: &Path, error: io::Error) -> StoreError {
    match classify(&error) {
        WriteFault::ReadOnly => StoreError::ReadOnly {
            operation,
            path: path.to_path_buf(),
        },
        WriteFault::DiskFull => StoreError::DiskFull {
            operation,
            path: path.to_path_buf(),
            detail: error.to_string(),
        },
        WriteFault::Missing => StoreError::Io {
            operation,
            path: path.to_path_buf(),
            code: error.raw_os_error(),
            source: error,
        },
        WriteFault::Other => StoreError::Io {
            operation,
            path: path.to_path_buf(),
            code: error.raw_os_error(),
            source: error,
        },
    }
}

/// Map a failed read step to the typed error the caller reads.
pub(crate) fn read_io(operation: IoOperation, path: &Path, error: io::Error) -> StoreError {
    if classify(&error) == WriteFault::Missing {
        StoreError::Missing {
            path: path.to_path_buf(),
        }
    } else {
        StoreError::Io {
            operation,
            path: path.to_path_buf(),
            code: error.raw_os_error(),
            source: error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_fault_classification_is_typed_and_platform_aware() {
        #[cfg(windows)]
        {
            assert_eq!(
                classify(&io::Error::from_raw_os_error(5)),
                WriteFault::ReadOnly
            );
            assert_eq!(
                classify(&io::Error::from_raw_os_error(19)),
                WriteFault::ReadOnly
            );
            assert_eq!(
                classify(&io::Error::from_raw_os_error(112)),
                WriteFault::DiskFull
            );
            assert_eq!(
                classify(&io::Error::from_raw_os_error(39)),
                WriteFault::DiskFull
            );
            assert_eq!(
                classify(&io::Error::from_raw_os_error(3)),
                WriteFault::Missing
            );
        }
        #[cfg(not(windows))]
        {
            assert_eq!(
                classify(&io::Error::from_raw_os_error(13)),
                WriteFault::ReadOnly
            );
            assert_eq!(
                classify(&io::Error::from_raw_os_error(28)),
                WriteFault::DiskFull
            );
        }
        assert_eq!(
            classify(&io::Error::from(io::ErrorKind::PermissionDenied)),
            WriteFault::ReadOnly
        );
        assert_eq!(
            classify(&io::Error::from(io::ErrorKind::NotFound)),
            WriteFault::Missing
        );
    }

    #[test]
    fn disk_full_and_read_only_map_to_their_variants() {
        let path = Path::new("root/document.json");
        let disk_full = if cfg!(windows) { 112 } else { 28 };
        assert!(matches!(
            write_io(
                IoOperation::Replace,
                path,
                io::Error::from_raw_os_error(disk_full)
            ),
            StoreError::DiskFull { .. }
        ));
        #[cfg(windows)]
        assert!(matches!(
            write_io(IoOperation::Replace, path, io::Error::from_raw_os_error(5)),
            StoreError::ReadOnly { .. }
        ));
        assert!(matches!(
            read_io(
                IoOperation::Read,
                path,
                io::Error::from(io::ErrorKind::NotFound)
            ),
            StoreError::Missing { .. }
        ));
    }
}
