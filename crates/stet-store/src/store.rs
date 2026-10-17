//! The store root, its document paths, and recoverable read/write operations.
//!
//! A [`Store`] is a directory. Each document inside it is written through the
//! same sequence:
//!
//! 1. the existing readable document is copied to its `.previous` backup;
//! 2. an unreadable existing document is copied to `.rejected-<stamp>` instead;
//! 3. the new bytes are staged in a `.next` sibling and flushed;
//! 4. the staging sibling replaces the document atomically.
//!
//! A document that declares a newer schema than the specification is refused at
//! both read and write time and its bytes are left untouched.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::atomic::{self, StagedWrite, WritePolicy};
use crate::document::{
    DecodeError, DocumentSource, DocumentSpec, LoadedDocument, SaveReport, StoreWarning,
    VERSION_FIELD, WarningKind, decode,
};
use crate::error::{IoOperation, StoreError, read_io, write_io};

/// A directory of versioned documents.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
    policy: WritePolicy,
}

impl Store {
    /// Open a store rooted at `root`. No directory is created until a write.
    pub fn new(root: impl Into<PathBuf>) -> Store {
        Store {
            root: root.into(),
            policy: WritePolicy::default(),
        }
    }

    /// Open a store with explicit size limits and failure simulation.
    pub fn with_policy(root: impl Into<PathBuf>, policy: WritePolicy) -> Store {
        Store {
            root: root.into(),
            policy,
        }
    }

    /// The store root directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The limits this store applies.
    pub fn policy(&self) -> &WritePolicy {
        &self.policy
    }

    /// True when the store root exists as a directory.
    pub fn exists(&self) -> bool {
        self.root.is_dir()
    }

    /// Load a document, recovering the backup when the current file is corrupt.
    ///
    /// Errors: [`StoreError::Missing`] when the document is absent and the root
    /// exists, [`StoreError::MissingDirectory`] when the root is absent,
    /// [`StoreError::FutureSchema`] without touching a newer document,
    /// [`StoreError::Corrupt`] when neither the current document nor its backup
    /// is readable, and [`StoreError::Migration`] when an older document cannot
    /// be upgraded.
    pub fn load(&self, spec: &DocumentSpec) -> Result<LoadedDocument, StoreError> {
        let current = spec.current_path(&self.root);
        match self.inspect(&current, spec.current())? {
            CurrentState::Missing => {
                if self.root.is_dir() {
                    Err(StoreError::Missing { path: current })
                } else {
                    Err(StoreError::MissingDirectory {
                        path: self.root.clone(),
                    })
                }
            }
            CurrentState::Future { found, supported } => Err(StoreError::FutureSchema {
                path: current,
                found,
                supported,
            }),
            CurrentState::Parsed { version, mut body } => {
                if version == spec.current() {
                    return Ok(LoadedDocument {
                        body: Value::Object(body),
                        schema: version,
                        source: DocumentSource::Current,
                        migrated_from: None,
                        warning: None,
                        quarantine: None,
                    });
                }
                let migrated_from = version;
                match spec.schema().upgrade(&mut body, version) {
                    Ok(schema) => Ok(LoadedDocument {
                        body: Value::Object(body),
                        schema,
                        source: DocumentSource::Current,
                        migrated_from: Some(migrated_from),
                        warning: Some(StoreWarning {
                            kind: WarningKind::Migrated,
                            detail: format!(
                                "{} was upgraded from schema {migrated_from} to {schema}",
                                spec.name()
                            ),
                            quarantine: None,
                        }),
                        quarantine: None,
                    }),
                    Err(detail) => Err(StoreError::Migration {
                        path: current,
                        from: version,
                        to: spec.current(),
                        detail,
                    }),
                }
            }
            CurrentState::Corrupt(detail) => self.recover(spec, current, detail),
        }
    }

    /// Like [`Store::load`] but reports an absent document or root as `Ok(None)`,
    /// for first-run defaults. Every other failure is still an error.
    pub fn load_optional(&self, spec: &DocumentSpec) -> Result<Option<LoadedDocument>, StoreError> {
        match self.load(spec) {
            Ok(loaded) => Ok(Some(loaded)),
            Err(error) if error.is_missing() => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Store `body` as the current document.
    ///
    /// The body must be a JSON object. If it carries a [`VERSION_FIELD`] member it
    /// must equal the specification's current version; the store stamps the
    /// version itself. A newer stored document is refused and left untouched.
    pub fn save(&self, spec: &DocumentSpec, body: &Value) -> Result<SaveReport, StoreError> {
        let current = spec.current_path(&self.root);
        let mut body = match body {
            Value::Object(body) => body.clone(),
            _ => {
                return Err(StoreError::InvalidDocument {
                    path: current,
                    detail: "document body must be a JSON object".to_owned(),
                });
            }
        };
        if let Some(declared) = body.get(VERSION_FIELD) {
            let declared = declared
                .as_u64()
                .and_then(|declared| u32::try_from(declared).ok());
            if declared != Some(spec.current()) {
                return Err(StoreError::InvalidDocument {
                    path: current,
                    detail: format!(
                        "body declares schema {declared:?}, document stores schema {}",
                        spec.current()
                    ),
                });
            }
        }
        body.insert(VERSION_FIELD.to_owned(), Value::from(spec.current()));
        let bytes = serde_json::to_vec_pretty(&Value::Object(body)).map_err(|error| {
            StoreError::InvalidDocument {
                path: current.clone(),
                detail: format!("document body cannot be serialized: {error}"),
            }
        })?;

        self.write_document(spec, &bytes)
    }

    /// Write an append-oriented document (a bounded JSON-lines journal) whose
    /// bytes the caller has already composed.
    ///
    /// The file is replaced through the same stage, flush and atomic replace as
    /// every other document, so a rewrite can never interleave with a concurrent
    /// reader and an interrupted rewrite leaves the previous readable file
    /// intact. The previous whole file is kept as the `.previous` backup; it is
    /// not parsed as a versioned JSON object here, because a journal header and
    /// its records are read by the journal owner.
    pub fn write_journal(
        &self,
        spec: &DocumentSpec,
        bytes: &[u8],
    ) -> Result<SaveReport, StoreError> {
        let current = spec.current_path(&self.root);
        atomic::ensure_directory(&self.root)?;
        let mut previous = None;
        if current.is_file() {
            let backup = spec.previous_path(&self.root);
            if let Some(parent) = backup.parent() {
                atomic::ensure_directory(parent)?;
            }
            fs::copy(&current, &backup)
                .map_err(|error| write_io(IoOperation::CopyBackup, &backup, error))?;
            previous = Some(backup);
        }
        let staging = spec.staging_path(&self.root);
        let staged = atomic::write_staged(&staging, &current, bytes, &self.policy)?;
        Ok(SaveReport {
            path: staged.target,
            staging: staged.staging,
            bytes: staged.bytes,
            previous,
            quarantined: None,
        })
    }

    /// Read a journal document whole, with the store byte limit applied.
    pub fn read_journal(&self, spec: &DocumentSpec) -> Result<Vec<u8>, StoreError> {
        atomic::read_limited(&spec.current_path(&self.root), &self.policy)
    }

    /// Copy an unreadable or unrecognised document to a quarantine name before a
    /// caller replaces it, so bytes this build cannot interpret are never lost.
    ///
    /// Returns the quarantine path, or None when the document does not exist.
    pub fn preserve_unreadable(&self, spec: &DocumentSpec) -> Result<Option<PathBuf>, StoreError> {
        let path = spec.current_path(&self.root);
        if !path.exists() {
            return Ok(None);
        }
        self.quarantine(spec, &path).map(Some)
    }

    /// The shared backup, quarantine and staged-replace sequence.
    fn write_document(&self, spec: &DocumentSpec, bytes: &[u8]) -> Result<SaveReport, StoreError> {
        let current = spec.current_path(&self.root);
        atomic::ensure_directory(&self.root)?;

        let mut previous = None;
        let mut quarantined = None;
        match self.inspect(&current, spec.current())? {
            CurrentState::Missing => {}
            CurrentState::Parsed { .. } => {
                let backup = spec.previous_path(&self.root);
                if let Some(parent) = backup.parent() {
                    atomic::ensure_directory(parent)?;
                }
                fs::copy(&current, &backup)
                    .map_err(|error| write_io(IoOperation::CopyBackup, &backup, error))?;
                previous = Some(backup);
            }
            CurrentState::Corrupt(_) => {
                quarantined = Some(self.quarantine(spec, &current)?);
            }
            CurrentState::Future { found, supported } => {
                return Err(StoreError::FutureSchema {
                    path: current,
                    found,
                    supported,
                });
            }
        }

        let staging = spec.staging_path(&self.root);
        let staged = atomic::write_staged(&staging, &current, bytes, &self.policy)?;
        Ok(SaveReport {
            path: staged.target,
            staging: staged.staging,
            bytes: staged.bytes,
            previous,
            quarantined,
        })
    }

    /// Read a raw file inside the store without schema handling.
    ///
    /// Used for archival copies whose bytes must survive verbatim (for example a
    /// migration source document). The name is relative to the store root.
    pub fn load_raw(&self, name: &str) -> Result<Vec<u8>, StoreError> {
        let path = self.resolve(name)?;
        atomic::read_limited(&path, &self.policy)
    }

    /// Atomically write a raw file inside the store, preserving its bytes.
    pub fn save_raw(&self, name: &str, bytes: &[u8]) -> Result<SaveReport, StoreError> {
        let path = self.resolve(name)?;
        if let Some(parent) = path.parent() {
            atomic::ensure_directory(parent)?;
        }
        let staging = staging_sibling(&path);
        let staged: StagedWrite = atomic::write_staged(&staging, &path, bytes, &self.policy)?;
        Ok(SaveReport {
            path: staged.target,
            staging: staged.staging,
            bytes: staged.bytes,
            previous: None,
            quarantined: None,
        })
    }

    /// Resolve a caller-supplied raw name and prove it stays inside the root.
    fn resolve(&self, name: &str) -> Result<PathBuf, StoreError> {
        crate::document::validate_relative_name(name)?;
        Ok(self.root.join(name))
    }

    /// Read the current document without exposing its body on failure.
    fn inspect(&self, path: &Path, supported: u32) -> Result<CurrentState, StoreError> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(CurrentState::Missing);
            }
            Err(error) => return Err(read_io(IoOperation::Inspect, path, error)),
        };
        if metadata.len() > self.policy.max_document_bytes() {
            return Ok(CurrentState::Corrupt(format!(
                "document is {} bytes, above the {}-byte limit",
                metadata.len(),
                self.policy.max_document_bytes()
            )));
        }
        let bytes = fs::read(path).map_err(|error| read_io(IoOperation::Read, path, error))?;
        Ok(match decode(&bytes, supported) {
            Ok((version, body)) => CurrentState::Parsed { version, body },
            Err(DecodeError::Invalid(detail)) => CurrentState::Corrupt(detail),
            Err(DecodeError::Future { found, supported }) => {
                CurrentState::Future { found, supported }
            }
        })
    }

    /// Retain unreadable bytes and recover the last readable backup.
    fn recover(
        &self,
        spec: &DocumentSpec,
        current: PathBuf,
        detail: String,
    ) -> Result<LoadedDocument, StoreError> {
        let quarantined = self.quarantine(spec, &current)?;
        let previous = spec.previous_path(&self.root);
        let backup_state = match self.inspect(&previous, spec.current()) {
            Ok(state) => state,
            Err(error) => {
                return Err(StoreError::Corrupt {
                    path: current,
                    detail,
                    quarantined: Some(quarantined),
                    backup: Some(error.to_string()),
                });
            }
        };
        let (version, mut body) = match backup_state {
            CurrentState::Parsed { version, body } => (version, body),
            CurrentState::Missing => {
                return Err(StoreError::Corrupt {
                    path: current,
                    detail,
                    quarantined: Some(quarantined),
                    backup: None,
                });
            }
            CurrentState::Future { found, supported } => {
                return Err(StoreError::Corrupt {
                    path: current,
                    detail,
                    quarantined: Some(quarantined),
                    backup: Some(format!(
                        "backup requires schema {found}, this build stores {supported}"
                    )),
                });
            }
            CurrentState::Corrupt(backup_detail) => {
                return Err(StoreError::Corrupt {
                    path: current,
                    detail,
                    quarantined: Some(quarantined),
                    backup: Some(backup_detail),
                });
            }
        };
        let migrated_from = (version != spec.current()).then_some(version);
        match spec.schema().upgrade(&mut body, version) {
            Ok(schema) => Ok(LoadedDocument {
                body: Value::Object(body),
                schema,
                source: DocumentSource::Previous,
                migrated_from,
                warning: Some(StoreWarning {
                    kind: WarningKind::RecoveredPrevious,
                    detail: format!(
                        "current {} is unreadable ({detail}); recovered the last readable backup",
                        spec.name()
                    ),
                    quarantine: Some(quarantined.clone()),
                }),
                quarantine: Some(quarantined),
            }),
            Err(migration_detail) => Err(StoreError::Corrupt {
                path: current,
                detail,
                quarantined: Some(quarantined),
                backup: Some(format!("backup cannot be upgraded: {migration_detail}")),
            }),
        }
    }

    /// Copy unreadable bytes to a unique `.rejected-<stamp>` sibling.
    fn quarantine(&self, spec: &DocumentSpec, path: &Path) -> Result<PathBuf, StoreError> {
        let target = self.unique_quarantine_path(spec)?;
        fs::copy(path, &target)
            .map_err(|error| write_io(IoOperation::CopyQuarantine, &target, error))?;
        Ok(target)
    }

    /// Pick a quarantine path that does not already exist.
    fn unique_quarantine_path(&self, spec: &DocumentSpec) -> Result<PathBuf, StoreError> {
        let mut stamp = timestamp()?;
        loop {
            let candidate = spec.quarantine_path(&self.root, stamp);
            if !candidate.exists() {
                return Ok(candidate);
            }
            stamp = stamp.saturating_add(1);
        }
    }
}

/// What the current document file looked like.
enum CurrentState {
    Missing,
    Parsed {
        version: u32,
        body: Map<String, Value>,
    },
    Corrupt(String),
    Future {
        found: u32,
        supported: u32,
    },
}

/// A unique nanosecond stamp; a process-local counter breaks ties.
fn timestamp() -> Result<u128, StoreError> {
    static FALLBACK: AtomicU64 = AtomicU64::new(0);
    let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_nanos(),
        Err(_) => {
            // A clock before the epoch cannot produce a unique stamp, so fall
            // back to the counter rather than writing an unversioned name.
            let counter = FALLBACK.fetch_add(1, Ordering::Relaxed);
            u128::from(counter)
        }
    };
    Ok(nanos
        .saturating_mul(1_000)
        .saturating_add(u128::from(FALLBACK.fetch_add(1, Ordering::Relaxed))))
}

/// The staging sibling of an arbitrary path: `x.json` becomes `x.next.json`.
fn staging_sibling(path: &Path) -> PathBuf {
    let file = path
        .file_name()
        .map(|file| file.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, extension) = match file.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            (stem.to_owned(), Some(extension.to_owned()))
        }
        _ => (file, None),
    };
    let name = match extension {
        Some(extension) => format!("{stem}.next.{extension}"),
        None => format!("{stem}.next"),
    };
    path.with_file_name(name)
}
