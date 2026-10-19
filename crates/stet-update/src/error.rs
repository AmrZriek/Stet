//! The typed, user-visible failure surface for staging, verification and extraction.
//!
//! Every failure this crate returns is one of these variants, so a host window can
//! show a real reason instead of "update failed". [`UpdateError::category`] gives the
//! branch a UI needs (permission, disk space, path, verification, archive, update),
//! [`UpdateError::user_message`] gives the sentence it shows, and the underlying
//! [`std::io::Error`] stays reachable as the source for logs.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::archive::ArchiveError;
use crate::inflate::InflateError;
use crate::verify::SignatureStatus;

/// Broad class of failure; a UI switches on this to choose its surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCategory {
    /// The user or another program does not allow writing here.
    Permission,
    /// Not enough free space (or quota) on the target volume.
    DiskSpace,
    /// A path is missing, not a directory, invalid or in use.
    Path,
    /// The payload does not match its manifest or is not signed as required.
    Verification,
    /// The update file itself is not an archive this build accepts.
    Archive,
    /// The update state (pointer, versions, staging) is not what the caller assumed.
    Update,
}

/// Everything that can stop a staged update.
#[derive(Debug)]
pub enum UpdateError {
    /// Access to the path was denied by the filesystem.
    PermissionDenied {
        /// What the updater was doing, for example "create the staging directory".
        operation: &'static str,
        /// The path that was refused.
        path: PathBuf,
        /// The operating-system error, kept for logs.
        source: io::Error,
    },
    /// The volume could not accept more bytes.
    DiskFull {
        /// What the updater was doing.
        operation: &'static str,
        /// The path that ran out of space.
        path: PathBuf,
        /// The operating-system error, kept for logs.
        source: io::Error,
    },
    /// The path could not be used for another reason (missing, not a directory, in use).
    PathUnavailable {
        /// What the updater was doing.
        operation: &'static str,
        /// The path that failed.
        path: PathBuf,
        /// The operating-system error, kept for logs.
        source: io::Error,
    },
    /// The archive's structure was refused by [`crate::archive`].
    Archive(ArchiveError),
    /// A deflate stream was refused by [`crate::inflate`].
    Inflate(InflateError),
    /// One archive entry broke the extraction policy; `rule` names the rule.
    EntryRefused {
        /// The entry path or name, as stored in the archive.
        entry: String,
        /// The rule that refused it.
        rule: &'static str,
    },
    /// The archive holds more entries than the policy allows.
    TooManyEntries {
        /// Number of entries the archive declares.
        declared: usize,
        /// The policy limit.
        limit: usize,
    },
    /// One entry declares more bytes than the policy allows.
    EntryTooLarge {
        /// The entry path.
        entry: String,
        /// Bytes the archive declares for the entry.
        declared: u64,
        /// The policy limit.
        limit: u64,
    },
    /// The archive's declared total exceeds the policy limit.
    TotalSizeTooLarge {
        /// Total bytes the archive declares.
        declared: u64,
        /// The policy limit.
        limit: u64,
    },
    /// An entry compresses far past the policy ratio: a decompression bomb.
    CompressionRatioTooHigh {
        /// The entry path.
        entry: String,
        /// Bytes the archive declares for the entry.
        declared: u64,
        /// Compressed bytes the archive carries for the entry.
        compressed: u64,
        /// The policy ratio limit.
        limit: u64,
    },
    /// The bytes produced do not match the size the archive declared.
    DeclaredSizeMismatch {
        /// The entry path.
        entry: String,
        /// Bytes the archive declared.
        declared: u64,
        /// Bytes actually produced.
        produced: u64,
    },
    /// The produced bytes do not match the entry's CRC-32.
    ChecksumMismatch {
        /// The entry path.
        entry: String,
    },
    /// The entry uses a compression method this build does not decode.
    UnsupportedCompression {
        /// The entry path.
        entry: String,
        /// The method code stored in the archive.
        method: u16,
    },
    /// Two entries would write the same path.
    DuplicateEntry {
        /// The repeated entry path.
        entry: String,
    },
    /// A version string is not a dotted numeric version.
    InvalidVersion {
        /// The text that was refused.
        text: String,
    },
    /// The candidate is not newer than the installed version.
    NotAnUpgrade {
        /// The installed version.
        current: String,
        /// The candidate version.
        candidate: String,
    },
    /// That version directory already exists; it is kept, never replaced.
    VersionAlreadyInstalled {
        /// The version that already exists.
        version: String,
    },
    /// A payload manifest line or structure is invalid; `rule` names the rule.
    ManifestInvalid {
        /// One-based line number in the manifest.
        line: usize,
        /// The rule that refused it.
        rule: &'static str,
    },
    /// A file the manifest declares is absent.
    MissingFile {
        /// The relative path.
        path: String,
    },
    /// A file exists in the payload that the manifest does not declare.
    UnexpectedFile {
        /// The relative path.
        path: String,
    },
    /// A declared file's digest does not match.
    DigestMismatch {
        /// The relative path.
        path: String,
        /// Digest the manifest declares.
        expected: String,
        /// Digest actually computed.
        actual: String,
    },
    /// A declared file's size does not match.
    FileSizeMismatch {
        /// The relative path.
        path: String,
        /// Size the manifest declares.
        expected: u64,
        /// Size actually measured.
        actual: u64,
    },
    /// The payload tree contains a symbolic link or reparse point.
    ReparsePointInPayload {
        /// The relative path.
        path: String,
    },
    /// This policy requires a signed payload and the payload is not signed.
    SignatureRequired(SignatureStatus),
    /// A present manifest signature is malformed or does not verify.
    SignatureInvalid {
        /// The rule that refused it.
        rule: &'static str,
    },
    /// A trusted public key supplied to the updater is malformed.
    TrustedKeyInvalid {
        /// The rule that refused it.
        rule: &'static str,
    },
    /// The release policy has no usable pinned trust anchor, so nothing may install.
    TrustAnchorUnavailable {
        /// Why the trust anchor is unusable.
        reason: &'static str,
    },
    /// There is no current-version pointer, so there is nothing to update or roll back.
    NoCurrentVersion,
    /// No older installed version exists to return to.
    NoPreviousVersion,
    /// The current-version pointer names a version directory that is absent.
    CurrentVersionMissing {
        /// The version the pointer names.
        version: String,
    },
    /// The current-version pointer file is unreadable or malformed.
    PointerCorrupt {
        /// The pointer path.
        path: PathBuf,
        /// The rule that refused it.
        rule: &'static str,
    },
    /// The exclusive pointer staging entry (`current.new`) already exists, so no
    /// pointer was published. The entry is retained exactly as found and must be
    /// inspected or moved aside by the owner; this updater never overwrites or
    /// deletes it.
    PointerPartialExists {
        /// The occupied staging path.
        path: PathBuf,
        /// The operating-system refusal that reported the occupied name.
        source: io::Error,
    },
    /// A switch was attempted on a staging directory that has not been verified.
    NotVerified,
}

impl UpdateError {
    /// Classify an [`std::io::Error`] against the path it happened to.
    ///
    /// The Windows codes are checked explicitly so a disk-full or permission
    /// failure is never reported as a generic I/O error.
    pub fn from_io(operation: &'static str, path: &Path, error: io::Error) -> Self {
        let path = path.to_path_buf();
        match error.raw_os_error() {
            Some(5 | 32 | 19) => Self::PermissionDenied {
                operation,
                path,
                source: error,
            },
            Some(112 | 39 | 129) => Self::DiskFull {
                operation,
                path,
                source: error,
            },
            Some(2 | 3 | 123 | 206 | 267 | 161) => Self::PathUnavailable {
                operation,
                path,
                source: error,
            },
            _ => match error.kind() {
                io::ErrorKind::PermissionDenied => Self::PermissionDenied {
                    operation,
                    path,
                    source: error,
                },
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Self::PathUnavailable {
                    operation,
                    path,
                    source: error,
                },
                _ => Self::PathUnavailable {
                    operation,
                    path,
                    source: error,
                },
            },
        }
    }

    /// The category a UI branches on.
    pub fn category(&self) -> ErrorCategory {
        match self {
            Self::PermissionDenied { .. } => ErrorCategory::Permission,
            Self::DiskFull { .. } => ErrorCategory::DiskSpace,
            Self::PathUnavailable { .. } => ErrorCategory::Path,
            Self::PointerCorrupt { .. }
            | Self::PointerPartialExists { .. }
            | Self::CurrentVersionMissing { .. }
            | Self::NoCurrentVersion
            | Self::NoPreviousVersion
            | Self::VersionAlreadyInstalled { .. }
            | Self::NotVerified => ErrorCategory::Update,
            Self::Archive(_)
            | Self::Inflate(_)
            | Self::EntryRefused { .. }
            | Self::TooManyEntries { .. }
            | Self::EntryTooLarge { .. }
            | Self::TotalSizeTooLarge { .. }
            | Self::CompressionRatioTooHigh { .. }
            | Self::DeclaredSizeMismatch { .. }
            | Self::ChecksumMismatch { .. }
            | Self::UnsupportedCompression { .. }
            | Self::DuplicateEntry { .. } => ErrorCategory::Archive,
            Self::InvalidVersion { .. } | Self::NotAnUpgrade { .. } => ErrorCategory::Update,
            Self::ManifestInvalid { .. }
            | Self::MissingFile { .. }
            | Self::UnexpectedFile { .. }
            | Self::DigestMismatch { .. }
            | Self::FileSizeMismatch { .. }
            | Self::ReparsePointInPayload { .. }
            | Self::SignatureRequired(_)
            | Self::SignatureInvalid { .. }
            | Self::TrustedKeyInvalid { .. }
            | Self::TrustAnchorUnavailable { .. } => ErrorCategory::Verification,
        }
    }

    /// The sentence a user sees. Plain language, no error codes, no stack traces.
    pub fn user_message(&self) -> String {
        match self {
            Self::PermissionDenied { path, .. } => format!(
                "Stet is not allowed to write the update at {}. The install folder may be read-only or owned by another account.",
                path.display()
            ),
            Self::DiskFull { path, .. } => format!(
                "There is not enough free disk space to finish the update at {}. Free some space and try again.",
                path.display()
            ),
            Self::PathUnavailable { path, .. } => format!(
                "The update could not use {}. The folder may be missing, in use by another program, or not a folder.",
                path.display()
            ),
            Self::Archive(reason) => {
                format!("The update file is not a usable Stet update: {reason}.")
            }
            Self::Inflate(reason) => format!("The update file is damaged: {reason}."),
            Self::EntryRefused { rule, .. } => {
                format!("The update file contains an entry this release refuses: {rule}.")
            }
            Self::TooManyEntries { declared, limit } => format!(
                "The update file contains {declared} entries, more than the {limit} this release accepts."
            ),
            Self::EntryTooLarge {
                entry,
                declared,
                limit,
            } => format!(
                "The update file's entry {entry} expands to {declared} bytes, more than the {limit}-byte limit."
            ),
            Self::TotalSizeTooLarge { declared, limit } => format!(
                "The update file expands to {declared} bytes in total, more than the {limit}-byte limit."
            ),
            Self::CompressionRatioTooHigh {
                entry,
                declared,
                compressed,
                limit,
            } => format!(
                "The update file's entry {entry} declares {declared} bytes from {compressed} compressed bytes, past the {limit}:1 limit."
            ),
            Self::DeclaredSizeMismatch {
                entry,
                declared,
                produced,
            } => format!(
                "The update file's entry {entry} says it holds {declared} bytes but produced {produced}."
            ),
            Self::ChecksumMismatch { entry } => {
                format!("The update file's entry {entry} is corrupt (checksum mismatch).")
            }
            Self::UnsupportedCompression { entry, method } => format!(
                "The update file's entry {entry} uses compression method {method}, which this release does not read."
            ),
            Self::DuplicateEntry { entry } => {
                format!("The update file lists {entry} more than once.")
            }
            Self::InvalidVersion { text } => {
                format!("'{text}' is not a version number this updater understands.")
            }
            Self::NotAnUpgrade { current, candidate } => format!(
                "The update is version {candidate}, which is not newer than the installed version {current}. Downgrades are refused."
            ),
            Self::VersionAlreadyInstalled { version } => format!(
                "Version {version} is already installed. Its folder is kept; install a different version."
            ),
            Self::ManifestInvalid { line, rule } => {
                format!("The update manifest line {line} is invalid: {rule}.")
            }
            Self::MissingFile { path } => {
                format!("The update is missing the file {path} that its manifest lists.")
            }
            Self::UnexpectedFile { path } => {
                format!("The update contains {path}, which its manifest does not list.")
            }
            Self::DigestMismatch { path, .. } => format!(
                "The update's file {path} does not match the digest its manifest publishes. Delete the download and try again."
            ),
            Self::FileSizeMismatch { path, .. } => {
                format!("The update's file {path} is not the size its manifest publishes.")
            }
            Self::ReparsePointInPayload { path } => format!(
                "The update's {path} is a link or reparse point; update payloads may not redirect outside their folder."
            ),
            Self::SignatureRequired(status) => format!(
                "This update is not signed in a way this build can trust: a verified manifest signature is required ({}).",
                status.describe()
            ),
            Self::SignatureInvalid { rule } => {
                format!("The update's manifest signature is invalid: {rule}.")
            }
            Self::TrustedKeyInvalid { rule } => {
                format!("The trusted update signing key is invalid: {rule}.")
            }
            Self::TrustAnchorUnavailable { reason } => format!(
                "This update is not signed in a way this build can trust: {reason}. A release install refuses it until a trusted update public key is pinned."
            ),
            Self::NoCurrentVersion => {
                "No Stet version is installed here, so there is nothing to update or roll back."
                    .to_string()
            }
            Self::NoPreviousVersion => {
                "There is no earlier installed version to return to.".to_string()
            }
            Self::CurrentVersionMissing { version } => format!(
                "The installed version pointer names {version}, but its folder is missing. Install a version explicitly."
            ),
            Self::PointerCorrupt { path, .. } => format!(
                "The installed-version record at {} is unreadable, so Stet will not guess which version to run.",
                path.display()
            ),
            Self::PointerPartialExists { path, .. } => format!(
                "A staged version pointer entry already exists at {}. Stet did not overwrite it, and the installed-version pointer was not changed. Check that no updater is running, inspect that entry, then move it aside (keep it for diagnosis) before retrying.",
                path.display()
            ),
            Self::NotVerified => {
                "The staged update has not been verified yet, so the version pointer was not moved."
                    .to_string()
            }
        }
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for UpdateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::PermissionDenied { source, .. }
            | Self::DiskFull { source, .. }
            | Self::PathUnavailable { source, .. }
            | Self::PointerPartialExists { source, .. } => Some(source),
            Self::Archive(error) => Some(error),
            Self::Inflate(error) => Some(error),
            _ => None,
        }
    }
}

impl From<ArchiveError> for UpdateError {
    fn from(error: ArchiveError) -> Self {
        Self::Archive(error)
    }
}

impl From<InflateError> for UpdateError {
    fn from(error: InflateError) -> Self {
        Self::Inflate(error)
    }
}
