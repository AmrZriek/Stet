//! Bounded extraction of a ZIP payload.
//!
//! Every rule here is a refusal the tests exercise with a crafted archive: parent
//! traversal, absolute and drive-qualified paths, backslash separators, Windows
//! reserved device names, alternate data streams, symbolic links and reparse
//! points, encrypted entries, unknown compression methods, duplicate paths, entry
//! count and size caps, declared-versus-actual size mismatches and compression
//! bombs. A refusal is a typed [`UpdateError`]; nothing is written before its entry
//! passed every check.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use crate::UpdateError;
use crate::archive::{self, ArchiveEntry, CompressionMethod};
use crate::fsutil::ensure_directory;
use crate::inflate::inflate_bounded_cancelable;
use crate::paths::SafePath;

/// Limits one extraction enforces. The defaults are the release policy.
///
/// They are explicit numbers, not measurements: a test that wants a refusal sets a
/// tighter cap deliberately, and no caller can silently widen the release values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractionPolicy {
    /// Maximum number of entries in one archive.
    pub max_entries: usize,
    /// Maximum bytes one entry may produce.
    pub max_entry_bytes: u64,
    /// Maximum bytes the archive may produce in total.
    pub max_total_bytes: u64,
    /// Maximum declared compression ratio (uncompressed / compressed).
    pub max_compression_ratio: u64,
}

impl Default for ExtractionPolicy {
    fn default() -> Self {
        Self {
            max_entries: 4_096,
            max_entry_bytes: 64 * 1024 * 1024,
            max_total_bytes: 512 * 1024 * 1024,
            max_compression_ratio: 100,
        }
    }
}

/// What one successful extraction wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExtractionReport {
    /// Files written.
    pub files: usize,
    /// Directories created.
    pub directories: usize,
    /// Bytes written.
    pub bytes: u64,
}

const S_IFMT: u32 = 0o170000;
const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;
const S_IFLNK: u32 = 0o120000;

/// Extract `archive` into `destination`, enforcing `policy`.
///
/// The destination is created when absent. Entries are written with
/// `create_new`, so an entry can never overwrite one already written.
pub fn extract_archive(
    archive_bytes: &[u8],
    destination: &Path,
    policy: &ExtractionPolicy,
) -> Result<ExtractionReport, UpdateError> {
    extract_archive_cancelable(archive_bytes, destination, policy, &|| false)
}

/// Extract with cancellation during decoding and between bounded write chunks.
/// Completed and partial files remain retained; a cancelled installation must
/// never be selected by the caller.
pub fn extract_archive_cancelable(
    archive_bytes: &[u8],
    destination: &Path,
    policy: &ExtractionPolicy,
    cancelled: &dyn Fn() -> bool,
) -> Result<ExtractionReport, UpdateError> {
    if cancelled() {
        return Err(UpdateError::EntryRefused {
            entry: destination.display().to_string(),
            rule: "extraction cancelled before writing",
        });
    }
    let entries = archive::parse(archive_bytes)?;
    if entries.len() > policy.max_entries {
        return Err(UpdateError::TooManyEntries {
            declared: entries.len(),
            limit: policy.max_entries,
        });
    }
    prepare_destination(destination)?;

    let mut report = ExtractionReport::default();
    let mut declared_total = 0u64;
    for entry in &entries {
        if cancelled() {
            return Err(UpdateError::EntryRefused {
                entry: entry.name.clone(),
                rule: "extraction cancelled; completed files retained",
            });
        }
        let safe = SafePath::parse(&entry.name).map_err(|error| UpdateError::EntryRefused {
            entry: entry.name.clone(),
            rule: error.rule(),
        })?;
        if entry.flags & 1 != 0 {
            return Err(UpdateError::EntryRefused {
                entry: entry.name.clone(),
                rule: "entry is encrypted",
            });
        }
        match entry.method {
            CompressionMethod::Stored | CompressionMethod::Deflate => {}
            CompressionMethod::Other(method) => {
                return Err(UpdateError::UnsupportedCompression {
                    entry: entry.name.clone(),
                    method,
                });
            }
        }

        let directory_entry = safe.is_directory()
            || matches!(entry.unix_mode.map(|mode| mode & S_IFMT), Some(S_IFDIR));
        if let Some(mode) = entry.unix_mode {
            if mode & S_IFMT == S_IFLNK {
                return Err(UpdateError::EntryRefused {
                    entry: entry.name.clone(),
                    rule: "entry is a symbolic link",
                });
            }
            let kind = mode & S_IFMT;
            if kind != 0 && kind != S_IFREG && kind != S_IFDIR {
                return Err(UpdateError::EntryRefused {
                    entry: entry.name.clone(),
                    rule: "entry is a special file",
                });
            }
        }

        if directory_entry {
            if entry.declared_uncompressed != 0 || !entry.compressed.is_empty() {
                return Err(UpdateError::EntryRefused {
                    entry: entry.name.clone(),
                    rule: "directory entry carries data",
                });
            }
            let target = safe.join_to(destination);
            ensure_directory(destination, &target)?;
            report.directories += 1;
            continue;
        }

        check_declared(entry, policy)?;
        declared_total = declared_total
            .checked_add(entry.declared_uncompressed)
            .ok_or(UpdateError::TotalSizeTooLarge {
                declared: u64::MAX,
                limit: policy.max_total_bytes,
            })?;
        if declared_total > policy.max_total_bytes {
            return Err(UpdateError::TotalSizeTooLarge {
                declared: declared_total,
                limit: policy.max_total_bytes,
            });
        }

        let data = decode(entry, policy, cancelled)?;
        if archive::crc32(&data) != entry.crc32 {
            return Err(UpdateError::ChecksumMismatch {
                entry: entry.name.clone(),
            });
        }

        let target = safe.join_to(destination);
        if let Some(parent) = target.parent() {
            ensure_directory(destination, parent)?;
        }
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(UpdateError::DuplicateEntry {
                    entry: entry.name.clone(),
                });
            }
            Err(error) => {
                return Err(UpdateError::from_io(
                    "create a payload file",
                    &target,
                    error,
                ));
            }
        };
        for chunk in data.chunks(64 * 1024) {
            if cancelled() {
                return Err(UpdateError::EntryRefused {
                    entry: entry.name.clone(),
                    rule: "extraction cancelled; partial file retained",
                });
            }
            file.write_all(chunk)
                .map_err(|error| UpdateError::from_io("write a payload file", &target, error))?;
        }
        // Unix needs an executable mode bit to spawn a payload host. The
        // reviewed archive may not carry one (or may come from a Windows ZIP),
        // so executable payload names receive 0755; other files keep default.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let should_execute = entry.unix_mode.is_some_and(|mode| mode & 0o111 != 0)
                || entry.name.ends_with(".exe");
            if should_execute {
                let permissions = std::fs::Permissions::from_mode(0o755);
                file.set_permissions(permissions).map_err(|error| {
                    UpdateError::from_io("set payload permissions", &target, error)
                })?;
            }
        }
        report.files += 1;
        report.bytes += data.len() as u64;
        if report.bytes > policy.max_total_bytes {
            return Err(UpdateError::TotalSizeTooLarge {
                declared: report.bytes,
                limit: policy.max_total_bytes,
            });
        }
    }
    Ok(report)
}

fn prepare_destination(destination: &Path) -> Result<(), UpdateError> {
    match std::fs::symlink_metadata(destination) {
        Ok(metadata) => {
            if crate::fsutil::is_reparse_point(&metadata) {
                return Err(UpdateError::EntryRefused {
                    entry: destination.display().to_string(),
                    rule: "destination is a link or reparse point",
                });
            }
            if !metadata.is_dir() {
                return Err(UpdateError::EntryRefused {
                    entry: destination.display().to_string(),
                    rule: "destination is not a folder",
                });
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(destination).map_err(|error| {
                UpdateError::from_io("create the payload destination", destination, error)
            })
        }
        Err(error) => Err(UpdateError::from_io(
            "inspect the payload destination",
            destination,
            error,
        )),
    }
}

fn check_declared(entry: &ArchiveEntry<'_>, policy: &ExtractionPolicy) -> Result<(), UpdateError> {
    if entry.declared_uncompressed > policy.max_entry_bytes {
        return Err(UpdateError::EntryTooLarge {
            entry: entry.name.clone(),
            declared: entry.declared_uncompressed,
            limit: policy.max_entry_bytes,
        });
    }
    if entry.declared_uncompressed > usize::MAX as u64 {
        return Err(UpdateError::EntryTooLarge {
            entry: entry.name.clone(),
            declared: entry.declared_uncompressed,
            limit: policy.max_entry_bytes,
        });
    }
    if entry.declared_uncompressed > 0 {
        let compressed = entry.compressed.len() as u64;
        let allowed = compressed.saturating_mul(policy.max_compression_ratio);
        if compressed == 0 || entry.declared_uncompressed > allowed {
            return Err(UpdateError::CompressionRatioTooHigh {
                entry: entry.name.clone(),
                declared: entry.declared_uncompressed,
                compressed,
                limit: policy.max_compression_ratio,
            });
        }
    }
    Ok(())
}

fn decode(
    entry: &ArchiveEntry<'_>,
    policy: &ExtractionPolicy,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, UpdateError> {
    match entry.method {
        CompressionMethod::Stored => {
            if entry.compressed.len() as u64 != entry.declared_uncompressed {
                return Err(UpdateError::DeclaredSizeMismatch {
                    entry: entry.name.clone(),
                    declared: entry.declared_uncompressed,
                    produced: entry.compressed.len() as u64,
                });
            }
            Ok(entry.compressed.to_vec())
        }
        CompressionMethod::Deflate => {
            // Allow exactly one byte past the declared size so overproduction is
            // detected without ever allocating a bomb.
            let cap = (entry.declared_uncompressed as usize).saturating_add(1);
            let inflated = match inflate_bounded_cancelable(entry.compressed, cap, cancelled) {
                Ok(inflated) => inflated,
                Err(crate::inflate::InflateError::OutputOverflow) => {
                    return Err(UpdateError::DeclaredSizeMismatch {
                        entry: entry.name.clone(),
                        declared: entry.declared_uncompressed,
                        produced: entry.declared_uncompressed.saturating_add(1),
                    });
                }
                Err(error) => return Err(UpdateError::Inflate(error)),
            };
            if !inflated.finished {
                return Err(UpdateError::Inflate(
                    crate::inflate::InflateError::Truncated,
                ));
            }
            let produced = inflated.output.len() as u64;
            if produced != entry.declared_uncompressed {
                return Err(UpdateError::DeclaredSizeMismatch {
                    entry: entry.name.clone(),
                    declared: entry.declared_uncompressed,
                    produced,
                });
            }
            if inflated.output.len() as u64 > policy.max_entry_bytes {
                return Err(UpdateError::EntryTooLarge {
                    entry: entry.name.clone(),
                    declared: produced,
                    limit: policy.max_entry_bytes,
                });
            }
            Ok(inflated.output)
        }
        CompressionMethod::Other(method) => Err(UpdateError::UnsupportedCompression {
            entry: entry.name.clone(),
            method,
        }),
    }
}
