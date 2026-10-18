//! Payload verification: digests, size, tree shape and the honest signature status.
//!
//! Nothing here verifies a digital signature, because this build performs no
//! signature verification. Rather than invent one, the report records exactly what
//! is true: [`SignatureStatus::Unsigned`] unless an unverified sidecar exists. A
//! release policy refuses that state; only an explicit development policy accepts
//! it, and the report then says so in a field a caller cannot lose.

use std::path::Path;

use crate::error::UpdateError;
use crate::fsutil::{link_metadata, sha256_file, walk_files};
use crate::manifest::MANIFEST_FILE_NAME;
use crate::manifest::PayloadManifest;
use crate::version::Version;

/// Sidecar a signed release would carry next to the payload.
///
/// Its mere presence is not evidence: this build does not validate Authenticode
/// or any other signature scheme, so the status stays "unverified".
pub const SIGNATURE_FILE_NAME: &str = "stet-update-signature.txt";

/// What is known about the payload's signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureStatus {
    /// No signature artifact is present. This is the current, honest state.
    Unsigned,
    /// A signature artifact exists but nothing in this build verifies it.
    UnverifiedSignature {
        /// The artifact's file name.
        artifact: String,
    },
}

impl SignatureStatus {
    /// Always false: this build cannot verify a signature, so it never claims one.
    pub fn is_signed(&self) -> bool {
        false
    }

    /// One sentence describing the state, used in refusal messages.
    pub fn describe(&self) -> String {
        match self {
            Self::Unsigned => "no signature artifact is present".to_string(),
            Self::UnverifiedSignature { artifact } => {
                format!("{artifact} is present, but this build performs no signature verification")
            }
        }
    }
}

/// How strictly a caller requires provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerificationPolicy {
    /// Refuse a payload that is not signed. The release default.
    pub require_signature: bool,
}

impl VerificationPolicy {
    /// The release policy: a payload must be signed and verified before it installs.
    pub fn release() -> Self {
        Self {
            require_signature: true,
        }
    }

    /// Development-only policy for a payload built on this machine.
    ///
    /// It exists so the staging mechanics can be exercised without pretending a
    /// signature was verified. Every report produced under it carries
    /// `unsigned_accepted_for_development: true`, and a release install refuses
    /// this state.
    pub fn development_unsigned() -> Self {
        Self {
            require_signature: false,
        }
    }
}

impl Default for VerificationPolicy {
    fn default() -> Self {
        Self::release()
    }
}

/// What verification established about one staged payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    /// Version the manifest declares.
    pub version: Version,
    /// Number of files checked.
    pub file_count: usize,
    /// Total bytes hashed.
    pub total_bytes: u64,
    /// SHA-256 over the canonical manifest text.
    pub payload_digest: String,
    /// The honest signature state.
    pub signature: SignatureStatus,
    /// True only when a development policy accepted an unsigned payload.
    pub unsigned_accepted_for_development: bool,
}

/// Verify a staged payload against its manifest.
///
/// Every declared file must exist, hash and size exactly as the manifest says; the
/// tree may contain no undeclared file, link or reparse point besides the manifest
/// itself and an optional signature sidecar; and a policy that requires a signature
/// refuses an unsigned payload.
pub fn verify_payload(
    root: &Path,
    manifest: &PayloadManifest,
    policy: &VerificationPolicy,
) -> Result<VerificationReport, UpdateError> {
    let metadata = link_metadata(root, "inspect the payload root")?;
    if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_dir() {
        return Err(UpdateError::EntryRefused {
            entry: root.display().to_string(),
            rule: "payload root is not an ordinary folder",
        });
    }
    // Refuse redirected directories before opening declared files through them.
    let files_on_disk = walk_files(root)?;
    let mut total_bytes = 0u64;
    for file in manifest.files() {
        let full = file.path.join_to(root);
        let metadata = match link_metadata(&full, "inspect a payload file") {
            Ok(metadata) => metadata,
            Err(UpdateError::PathUnavailable { .. }) => {
                return Err(UpdateError::MissingFile {
                    path: file.path.as_str().to_string(),
                });
            }
            Err(error) => return Err(error),
        };
        if crate::fsutil::is_reparse_point(&metadata) {
            return Err(UpdateError::ReparsePointInPayload {
                path: file.path.as_str().to_string(),
            });
        }
        if !metadata.is_file() {
            return Err(UpdateError::MissingFile {
                path: file.path.as_str().to_string(),
            });
        }
        let (digest, size) = sha256_file(&full)?;
        if size != file.size {
            return Err(UpdateError::FileSizeMismatch {
                path: file.path.as_str().to_string(),
                expected: file.size,
                actual: size,
            });
        }
        if digest != file.digest {
            return Err(UpdateError::DigestMismatch {
                path: file.path.as_str().to_string(),
                expected: file.digest.clone(),
                actual: digest,
            });
        }
        total_bytes += size;
    }

    for relative in files_on_disk {
        // The manifest and the signature sidecar are payload metadata, not payload
        // files, so they are not declared in the manifest's own file list.
        if relative == MANIFEST_FILE_NAME || relative == SIGNATURE_FILE_NAME {
            continue;
        }
        if manifest.file(&relative).is_none() {
            return Err(UpdateError::UnexpectedFile { path: relative });
        }
    }

    let signature = match link_metadata(
        &root.join(SIGNATURE_FILE_NAME),
        "inspect the signature sidecar",
    ) {
        Ok(metadata) => {
            if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_file() {
                return Err(UpdateError::UnexpectedFile {
                    path: SIGNATURE_FILE_NAME.to_string(),
                });
            }
            SignatureStatus::UnverifiedSignature {
                artifact: SIGNATURE_FILE_NAME.to_string(),
            }
        }
        Err(UpdateError::PathUnavailable { .. }) => SignatureStatus::Unsigned,
        Err(error) => return Err(error),
    };
    if policy.require_signature {
        return Err(UpdateError::SignatureRequired(signature));
    }

    Ok(VerificationReport {
        version: manifest.version().clone(),
        file_count: manifest.files().len(),
        total_bytes,
        payload_digest: manifest.payload_digest(),
        unsigned_accepted_for_development: !policy.require_signature,
        signature,
    })
}
