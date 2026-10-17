//! The current-version pointer: one small file that names the version to run.
//!
//! The pointer is replaced atomically (write a sibling, then rename over it), so a
//! reader sees either the previous version or the new one, never a half-written
//! record. Stage -> verify -> switch only moves this file after verification, and a
//! failed move leaves the old file in place.

use std::fs;
use std::io::Write;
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

/// Read the installed version, or `None` when nothing is installed yet.
pub fn read_pointer(root: &Path) -> Result<Option<Version>, UpdateError> {
    let path = pointer_path(root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(UpdateError::from_io(
                "read the version pointer",
                &path,
                error,
            ));
        }
    };
    let corrupt = |rule: &'static str| UpdateError::PointerCorrupt {
        path: path.clone(),
        rule,
    };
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
    let path = pointer_path(root);
    let temporary = root.join(POINTER_TEMP_FILE_NAME);
    let text = format!("{POINTER_HEADER}\n{VERSION_PREFIX}{}\n", version.as_str());
    let mut file = fs::File::create(&temporary).map_err(|error| {
        UpdateError::from_io("create the new version pointer", &temporary, error)
    })?;
    file.write_all(text.as_bytes()).map_err(|error| {
        UpdateError::from_io("write the new version pointer", &temporary, error)
    })?;
    file.sync_all().map_err(|error| {
        UpdateError::from_io("flush the new version pointer", &temporary, error)
    })?;
    drop(file);
    fs::rename(&temporary, &path)
        .map_err(|error| UpdateError::from_io("publish the new version pointer", &path, error))
}
