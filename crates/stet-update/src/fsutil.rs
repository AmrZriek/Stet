//! File-system helpers shared by staging, verification and extraction.
//!
//! Everything here is deliberately conservative: symbolic links and reparse
//! points are detected rather than followed, directories are created one
//! validated component at a time, and every operating-system failure is mapped
//! through [`UpdateError::from_io`] so a permission or disk-space problem stays
//! visible instead of becoming "update failed".

use std::fs::{self, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::UpdateError;

/// Windows `FILE_ATTRIBUTE_REPARSE_POINT`.
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// True for a symbolic link, junction or any other reparse point.
///
/// A payload must never redirect outside its own folder, so every walk refuses
/// these instead of resolving them.
pub(crate) fn is_reparse_point(metadata: &Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Read metadata without following a link.
pub(crate) fn link_metadata(path: &Path, operation: &'static str) -> Result<Metadata, UpdateError> {
    fs::symlink_metadata(path).map_err(|error| UpdateError::from_io(operation, path, error))
}

/// SHA-256 of a byte slice, lower-case hex.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

/// SHA-256 of a file's contents and its length, read in bounded chunks.
pub(crate) fn sha256_file(path: &Path) -> Result<(String, u64), UpdateError> {
    let mut file = fs::File::open(path)
        .map_err(|error| UpdateError::from_io("read a payload file", path, error))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 16 * 1024];
    let mut total = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| UpdateError::from_io("read a payload file", path, error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    Ok((hex(&hasher.finalize()), total))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: [u8; 16] = *b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    text
}

/// Create a directory, refusing to pass through a link or reparse point.
///
/// `root` is the install root the path must stay inside; every existing
/// ancestor between `root` and `path` is checked, and missing ones are created
/// one validated component at a time.
pub(crate) fn ensure_directory(root: &Path, path: &Path) -> Result<(), UpdateError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| UpdateError::EntryRefused {
            entry: path.display().to_string(),
            rule: "path is outside the destination folder",
        })?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if is_reparse_point(&metadata) {
                    return Err(UpdateError::EntryRefused {
                        entry: relative_path_text(root, &current),
                        rule: "entry path passes through a link or reparse point",
                    });
                }
                if !metadata.is_dir() {
                    return Err(UpdateError::EntryRefused {
                        entry: relative_path_text(root, &current),
                        rule: "entry path passes through an existing file",
                    });
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    UpdateError::from_io("create a payload directory", &current, error)
                })?;
            }
            Err(error) => {
                return Err(UpdateError::from_io(
                    "inspect a payload directory",
                    &current,
                    error,
                ));
            }
        }
    }
    Ok(())
}

/// The path of `full` relative to `root` with forward slashes, for messages.
pub(crate) fn relative_path_text(root: &Path, full: &Path) -> String {
    full.strip_prefix(root)
        .map(|relative| {
            relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_else(|_| full.display().to_string())
}

/// Walk a directory tree and return every file's relative path with forward
/// slashes, in sorted order. Links and reparse points are refused, never followed.
pub(crate) fn walk_files(root: &Path) -> Result<Vec<String>, UpdateError> {
    let mut found = Vec::new();
    let mut pending: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| UpdateError::from_io("list a payload directory", &directory, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                UpdateError::from_io("read a payload directory entry", &directory, error)
            })?;
            let path = entry.path();
            let metadata = link_metadata(&path, "inspect a payload entry")?;
            let relative = relative_path_text(root, &path);
            if is_reparse_point(&metadata) {
                return Err(UpdateError::ReparsePointInPayload { path: relative });
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                found.push(relative);
            } else {
                return Err(UpdateError::EntryRefused {
                    entry: relative,
                    rule: "payload contains something that is neither a file nor a directory",
                });
            }
        }
    }
    found.sort();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // Computed with .NET's SHA256 over the UTF-8 bytes of "stet".
        assert_eq!(
            sha256_hex(b"stet"),
            "92ef871a0e221c93fcfe6445733c423a2848bf314094dbefda79e363492f9737"
        );
    }
}
