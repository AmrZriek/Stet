//! Typed failures for the read-only V1 profile importer.
//!
//! Every failure names what was refused and where. A source that is corrupt,
//! truncated or from a newer schema is reported by kind, never partially
//! applied. Storage failures are wrapped rather than flattened so the caller can
//! still distinguish a read-only destination from a full volume.

use std::fmt;
use std::path::PathBuf;

use stet_v2_store::StoreError;

/// Result type used across this crate.
pub type ImportResult<T> = Result<T, ImportError>;

/// A refused or failed import step.
#[derive(Debug)]
pub enum ImportError {
    /// The selected profile root does not exist.
    SourceMissing { path: PathBuf },
    /// The selected profile exists but its config file cannot be read.
    SourceUnreadable { path: PathBuf, detail: String },
    /// The selected root exists but holds no V1 profile.
    SourceNotAProfile { path: PathBuf, detail: String },
    /// The config is not valid JSON for a reason other than a premature end.
    SourceCorrupt { path: PathBuf, detail: String },
    /// The config ends before a complete JSON value (power loss, interrupted write).
    SourceTruncated { path: PathBuf, detail: String },
    /// The config declares a schema this importer does not understand.
    SourceFutureSchema { path: PathBuf, detail: String },
    /// The owner has not consented to the scope the request needs.
    ConsentMissing { scope: &'static str },
    /// The destination already holds unrelated V2 data.
    DestinationNotFresh { path: PathBuf, detail: String },
    /// The destination exists but is not a directory.
    DestinationNotDirectory { path: PathBuf },
    /// The source profile changed between the read and the commit.
    SourceChanged {
        path: PathBuf,
        before: String,
        after: String,
    },
    /// The request is internally inconsistent.
    InvalidRequest { detail: String },
    /// The versioned store refused an operation.
    Store(StoreError),
}

impl ImportError {
    /// A stable machine-readable kind for reports and tests.
    pub fn kind(&self) -> &'static str {
        match self {
            ImportError::SourceMissing { .. } => "source_missing",
            ImportError::SourceUnreadable { .. } => "source_unreadable",
            ImportError::SourceNotAProfile { .. } => "source_not_a_profile",
            ImportError::SourceCorrupt { .. } => "source_corrupt",
            ImportError::SourceTruncated { .. } => "source_truncated",
            ImportError::SourceFutureSchema { .. } => "source_future_schema",
            ImportError::ConsentMissing { .. } => "consent_missing",
            ImportError::DestinationNotFresh { .. } => "destination_not_fresh",
            ImportError::DestinationNotDirectory { .. } => "destination_not_directory",
            ImportError::SourceChanged { .. } => "source_changed",
            ImportError::InvalidRequest { .. } => "invalid_request",
            ImportError::Store(_) => "store",
        }
    }

    /// True when nothing was written and the source was refused before mapping.
    pub fn is_source_refusal(&self) -> bool {
        matches!(
            self,
            ImportError::SourceCorrupt { .. }
                | ImportError::SourceTruncated { .. }
                | ImportError::SourceFutureSchema { .. }
                | ImportError::SourceNotAProfile { .. }
                | ImportError::SourceMissing { .. }
                | ImportError::SourceUnreadable { .. }
        )
    }
}

impl From<StoreError> for ImportError {
    fn from(error: StoreError) -> ImportError {
        ImportError::Store(error)
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::SourceMissing { path } => {
                write!(formatter, "no V1 profile at {}", path.display())
            }
            ImportError::SourceUnreadable { path, detail } => {
                write!(formatter, "cannot read {}: {detail}", path.display())
            }
            ImportError::SourceNotAProfile { path, detail } => {
                write!(
                    formatter,
                    "{} is not a V1 profile: {detail}",
                    path.display()
                )
            }
            ImportError::SourceCorrupt { path, detail } => write!(
                formatter,
                "{} is not valid JSON ({detail}); nothing imported",
                path.display()
            ),
            ImportError::SourceTruncated { path, detail } => write!(
                formatter,
                "{} ends before a complete JSON value ({detail}); nothing imported",
                path.display()
            ),
            ImportError::SourceFutureSchema { path, detail } => write!(
                formatter,
                "{} declares a newer schema ({detail}); nothing imported, bytes preserved",
                path.display()
            ),
            ImportError::ConsentMissing { scope } => {
                write!(formatter, "import refused: no owner consent for {scope}")
            }
            ImportError::DestinationNotFresh { path, detail } => write!(
                formatter,
                "destination {} is not fresh: {detail}",
                path.display()
            ),
            ImportError::DestinationNotDirectory { path } => {
                write!(
                    formatter,
                    "destination {} is not a directory",
                    path.display()
                )
            }
            ImportError::SourceChanged {
                path,
                before,
                after,
            } => write!(
                formatter,
                "source {} changed during the import ({before} -> {after})",
                path.display()
            ),
            ImportError::InvalidRequest { detail } => {
                write!(formatter, "invalid request: {detail}")
            }
            ImportError::Store(error) => write!(formatter, "store refused the write: {error}"),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ImportError::Store(error) => Some(error),
            _ => None,
        }
    }
}
