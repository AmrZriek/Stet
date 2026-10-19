//! The current-version pointer: one small file that names the version to run.
//!
//! The pointer is replaced atomically (write a sibling, then rename over it), so a
//! reader sees either the previous version or the new one, never a half-written
//! record. Stage -> verify -> switch only moves this file after verification, and a
//! failed move leaves the old file in place.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::error::UpdateError;
use crate::version::Version;

/// File name of the current-version pointer inside the install root.
pub const POINTER_FILE_NAME: &str = "current";
/// Sibling the new pointer is written to before the rename.
pub const POINTER_TEMP_FILE_NAME: &str = "current.new";

const POINTER_HEADER: &str = "stet-update-pointer 1";
const VERSION_PREFIX: &str = "version ";

/// Path of the pointer file for an install root.
pub fn pointer_path(root: &Path) -> PathBuf {
    root.join(POINTER_FILE_NAME)
}

/// Path of the exclusive staging entry written before publication.
///
/// The entry is created with `create_new`; an existing entry is retained and is
/// never truncated, followed or replaced.
pub fn pointer_temp_path(root: &Path) -> PathBuf {
    root.join(POINTER_TEMP_FILE_NAME)
}

/// Read the installed version, or `None` when nothing is installed yet.
pub fn read_pointer(root: &Path) -> Result<Option<Version>, UpdateError> {
    let path = pointer_path(root);
    let file = match crate::fsutil::open_ordinary_read(&path, "read the version pointer") {
        Ok(file) => file,
        Err(UpdateError::PathUnavailable { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let corrupt = |rule: &'static str| UpdateError::PointerCorrupt {
        path: path.clone(),
        rule,
    };
    let mut text = String::new();
    file.take(1025)
        .read_to_string(&mut text)
        .map_err(|error| UpdateError::from_io("read the version pointer", &path, error))?;
    if text.len() > 1024 {
        return Err(corrupt("pointer exceeds the 1024-byte limit"));
    }
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let header = lines.next().ok_or_else(|| corrupt("pointer is empty"))?;
    if header != POINTER_HEADER {
        return Err(corrupt("pointer header is missing or from another version"));
    }
    let version_line = lines
        .next()
        .ok_or_else(|| corrupt("pointer names no version"))?;
    if lines.next().is_some() {
        return Err(corrupt("pointer has unexpected extra lines"));
    }
    let text = version_line
        .strip_prefix(VERSION_PREFIX)
        .ok_or_else(|| corrupt("pointer version line is malformed"))?
        .trim();
    let version = Version::parse(text).map_err(|_| corrupt("pointer version is invalid"))?;
    Ok(Some(version))
}

/// Point the install root at `version` atomically.
///
/// The new record is written and flushed to a sibling file first; the rename that
/// publishes it is the only step a reader can observe.
pub fn write_pointer(root: &Path, version: &Version) -> Result<(), UpdateError> {
    begin_pointer_entry(root)?.commit(version)
}

/// A prepared pointer transaction. The exclusive `current.new` entry is created
/// and held immediately; the version is written at commit. This serializes the
/// decision (read current/upgrade/rollback) and publication: a second updater
/// cannot create the entry until the first commits. Dropping an uncommitted
/// transaction retains the entry for recovery.
pub struct PreparedPointer {
    prepared: stet_v2_store::PreparedRawWrite,
}

/// Begin the exclusive pointer transaction before reading the current version.
///
/// On failure the entry is retained by the store; on drop/recover it is left in
/// place and reported by `recover`.
pub fn begin_pointer_entry(root: &Path) -> Result<PreparedPointer, UpdateError> {
    let prepared = stet_v2_store::Store::new(root)
        .begin_new_raw(POINTER_FILE_NAME)
        .map_err(|error| map_pointer_write_error(error, &pointer_temp_path(root)))?;
    Ok(PreparedPointer { prepared })
}

impl PreparedPointer {
    /// The exclusive staging path (`current.new`).
    pub fn staging_path(&self) -> &Path {
        self.prepared.staging_path()
    }

    /// Write, flush and publish the pointer. Consumes the transaction; a failure
    /// leaves `current.new` in place for recovery and does not change `current`.
    pub fn commit(self, version: &Version) -> Result<(), UpdateError> {
        let text = format!("{POINTER_HEADER}\n{VERSION_PREFIX}{}\n", version.as_str());
        let staging = self.prepared.staging_path().to_path_buf();
        self.prepared
            .commit(text.as_bytes())
            .map(|_| ())
            .map_err(|error| map_pointer_write_error(error, &staging))
    }
}

/// True when the failure is the exclusive staging create reporting an existing
/// entry. The entry was found by the actual create call, not by a precheck.
fn occupied_staging_entry(code: Option<i32>, source: &io::Error) -> bool {
    matches!(code, Some(80 | 183)) || source.kind() == io::ErrorKind::AlreadyExists
}

fn map_pointer_write_error(error: stet_v2_store::StoreError, staging: &Path) -> UpdateError {
    use stet_v2_store::{IoOperation, StoreError};
    const OPERATION: &str = "publish the new version pointer";
    // Preserve real OS errors and the typed permission/full-volume surfaces;
    // other storage refusals remain in the source chain for diagnostics.
    match error {
        StoreError::Io {
            operation: IoOperation::CreateStaging,
            path,
            code,
            source,
        } if path.as_path() == staging && occupied_staging_entry(code, &source) => {
            UpdateError::PointerPartialExists { path, source }
        }
        StoreError::Io { path, source, .. } => UpdateError::from_io(OPERATION, &path, source),
        error @ StoreError::ReadOnly { .. } => UpdateError::PermissionDenied {
            operation: OPERATION,
            path: staging.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, error),
        },
        error @ StoreError::DiskFull { .. } => UpdateError::DiskFull {
            operation: OPERATION,
            path: staging.to_path_buf(),
            source: std::io::Error::other(error),
        },
        error => UpdateError::from_io(OPERATION, staging, std::io::Error::other(error)),
    }
}
