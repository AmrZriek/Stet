//! Payload verification: digests, size, tree shape and manifest signatures.
//!
//! A release policy authenticates the canonical manifest with a caller-pinned
//! Ed25519 public key and [`ed25519_dalek::VerifyingKey::verify_strict`]. The
//! signature binds the version, every path, every length and every SHA-256 entry;
//! SHA-256 alone remains an integrity check, not evidence of who built the update.
//!
//! Verification never trusts a key carried inside the payload and never falls
//! back from an invalid signature to unsigned acceptance. A development policy can
//! accept an unsigned or unverified payload, and says so in the report.
//!
//! Manifest authentication is not Authenticode. A successful verification binds
//! the declared payload files by size and SHA-256 to the pinned key, but no Windows
//! code-signing policy, publisher certificate or signing timestamp is evaluated;
//! the executables and installer still need their own owner-controlled signing and
//! clean-machine rehearsal. See [`crate::OWNER_BLOCKED_RELEASE_STEPS`].

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::error::UpdateError;
use crate::fsutil::{
    link_metadata, open_ordinary_read, open_payload_file, sha256_open_file, walk_files,
};
use crate::manifest::MANIFEST_FILE_NAME;
use crate::manifest::PayloadManifest;
use crate::signature::{self, TrustedUpdateKey};
use crate::version::Version;

pub use crate::signature::SIGNATURE_FILE_NAME;

/// A payload verified through handles that remain open until the caller
/// publishes the version pointer.
#[derive(Debug)]
pub(crate) struct HeldPayload {
    /// The report produced from the held manifest and file bytes.
    pub(crate) report: VerificationReport,
    _manifest: File,
    _sidecar: Option<File>,
    _parents: Vec<stet_v2_store::HeldDirectory>,
    _files: Vec<File>,
}

/// Verify one already-opened declared file from the same held handle.
///
/// The metadata length is compared to the signed size before any read or seek;
/// then the same handle is hashed and the post-read length and digest are
/// checked. It never consumes or rewinds the handle on the size-mismatch path.
pub(crate) fn verify_open_declared_file(
    file: &mut File,
    full: &Path,
    declared: &crate::manifest::PayloadFile,
) -> Result<u64, UpdateError> {
    let metadata = file
        .metadata()
        .map_err(|error| UpdateError::from_io("inspect a payload file", full, error))?;
    if crate::fsutil::is_reparse_point(&metadata) {
        return Err(UpdateError::ReparsePointInPayload {
            path: declared.path.as_str().to_string(),
        });
    }
    if !metadata.is_file() {
        return Err(UpdateError::MissingFile {
            path: declared.path.as_str().to_string(),
        });
    }
    if metadata.len() != declared.size {
        return Err(UpdateError::FileSizeMismatch {
            path: declared.path.as_str().to_string(),
            expected: declared.size,
            actual: metadata.len(),
        });
    }
    let (digest, size) = sha256_open_file(file, full)?;
    if size != declared.size {
        return Err(UpdateError::FileSizeMismatch {
            path: declared.path.as_str().to_string(),
            expected: declared.size,
            actual: size,
        });
    }
    if digest != declared.digest {
        return Err(UpdateError::DigestMismatch {
            path: declared.path.as_str().to_string(),
            expected: declared.digest.clone(),
            actual: digest,
        });
    }
    Ok(size)
}

/// Verify a published payload through retained handles.
///
/// The manifest, optional sidecar and every declared file are opened no-follow
/// (nested parents admitted with final-path checks) and kept open. Hashes,
/// lengths, the version, the strict signature and the full file set are checked
/// from those held bytes, and the final manifest digest must equal the early
/// report digest. No path is re-read after this function returns.
pub(crate) fn open_and_verify_payload(
    root: &stet_v2_store::HeldDirectory,
    expected_version: &Version,
    expected_payload_digest: Option<&str>,
    policy: &VerificationPolicy,
) -> Result<HeldPayload, UpdateError> {
    let root_path = root.path();
    let manifest_path = root_path.join(MANIFEST_FILE_NAME);
    let mut manifest_file = match open_ordinary_read(&manifest_path, "read the update manifest") {
        Ok(file) => file,
        Err(UpdateError::PathUnavailable { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            return Err(UpdateError::MissingFile {
                path: MANIFEST_FILE_NAME.to_owned(),
            });
        }
        Err(error) => return Err(error),
    };
    let declared = manifest_file
        .metadata()
        .map_err(|error| {
            UpdateError::from_io("inspect the update manifest", &manifest_path, error)
        })?
        .len();
    if declared > crate::manifest::MAX_MANIFEST_BYTES {
        return Err(UpdateError::EntryTooLarge {
            entry: MANIFEST_FILE_NAME.to_owned(),
            declared,
            limit: crate::manifest::MAX_MANIFEST_BYTES,
        });
    }
    let mut manifest_bytes = Vec::with_capacity(declared as usize);
    (&mut manifest_file)
        .take(crate::manifest::MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut manifest_bytes)
        .map_err(|error| UpdateError::from_io("read the update manifest", &manifest_path, error))?;
    if manifest_bytes.len() as u64 > crate::manifest::MAX_MANIFEST_BYTES {
        return Err(UpdateError::EntryTooLarge {
            entry: MANIFEST_FILE_NAME.to_owned(),
            declared: manifest_bytes.len() as u64,
            limit: crate::manifest::MAX_MANIFEST_BYTES,
        });
    }
    let text = std::str::from_utf8(&manifest_bytes).map_err(|_| UpdateError::ManifestInvalid {
        line: 1,
        rule: "manifest is not UTF-8",
    })?;
    let manifest = PayloadManifest::parse(text)?;
    if manifest.version() != expected_version {
        return Err(UpdateError::ManifestInvalid {
            line: 2,
            rule: "manifest version does not match the requested version",
        });
    }

    let sidecar_path = root_path.join(SIGNATURE_FILE_NAME);
    let mut sidecar_file = match open_ordinary_read(&sidecar_path, "read the signature sidecar") {
        Ok(file) => Some(file),
        Err(UpdateError::PathUnavailable { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    let sidecar_bytes = match sidecar_file.as_mut() {
        Some(file) => {
            let size = file
                .metadata()
                .map_err(|error| {
                    UpdateError::from_io("inspect the signature sidecar", &sidecar_path, error)
                })?
                .len();
            if size > crate::signature::MAX_SIGNATURE_SIDECAR_BYTES {
                return Err(UpdateError::EntryTooLarge {
                    entry: SIGNATURE_FILE_NAME.to_owned(),
                    declared: size,
                    limit: crate::signature::MAX_SIGNATURE_SIDECAR_BYTES,
                });
            }
            let mut bytes = Vec::with_capacity(size as usize);
            file.take(crate::signature::MAX_SIGNATURE_SIDECAR_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| {
                    UpdateError::from_io("read the signature sidecar", &sidecar_path, error)
                })?;
            if bytes.len() as u64 > crate::signature::MAX_SIGNATURE_SIDECAR_BYTES {
                return Err(UpdateError::EntryTooLarge {
                    entry: SIGNATURE_FILE_NAME.to_owned(),
                    declared: bytes.len() as u64,
                    limit: crate::signature::MAX_SIGNATURE_SIDECAR_BYTES,
                });
            }
            Some(bytes)
        }
        None => None,
    };

    let signature = match policy.trusted_key() {
        Some(key) => match sidecar_bytes.as_deref() {
            Some(bytes) => crate::signature::verify_sidecar_bytes(&manifest, bytes, &key)?,
            None => SignatureStatus::Unsigned,
        },
        None => {
            if let Some(reason) = policy.trust_configuration_error() {
                return Err(UpdateError::TrustAnchorUnavailable { reason });
            }
            if sidecar_bytes.is_some() {
                SignatureStatus::UnverifiedSignature {
                    artifact: SIGNATURE_FILE_NAME.to_owned(),
                }
            } else {
                SignatureStatus::Unsigned
            }
        }
    };
    if policy.requires_signature() && !signature.is_signed() {
        return Err(UpdateError::SignatureRequired(signature));
    }

    let mut files = Vec::with_capacity(manifest.files().len());
    let mut parents = Vec::new();
    let mut total_bytes = 0u64;
    for declared in manifest.files() {
        let (mut file, mut guards) = open_payload_file(root, Path::new(declared.path.as_str()))?;
        parents.append(&mut guards);
        let file_path = root_path.join(declared.path.as_str());
        let size = verify_open_declared_file(&mut file, &file_path, declared)?;
        total_bytes += size;
        files.push(file);
    }
    let declared_paths: std::collections::HashSet<&str> = manifest
        .files()
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    for relative in walk_files(root_path)? {
        if relative == MANIFEST_FILE_NAME || relative == SIGNATURE_FILE_NAME {
            continue;
        }
        if !declared_paths.contains(relative.as_str()) {
            return Err(UpdateError::UnexpectedFile { path: relative });
        }
    }
    if let Some(expected) = expected_payload_digest
        && manifest.payload_digest() != expected
    {
        return Err(UpdateError::ManifestInvalid {
            line: 1,
            rule: "payload manifest changed after verification",
        });
    }
    let unsigned_accepted_for_development = !policy.requires_signature() && !signature.is_signed();
    Ok(HeldPayload {
        report: VerificationReport {
            version: manifest.version().clone(),
            file_count: manifest.files().len(),
            total_bytes,
            payload_digest: manifest.payload_digest(),
            signature,
            unsigned_accepted_for_development,
        },
        _manifest: manifest_file,
        _sidecar: sidecar_file,
        _parents: parents,
        _files: files,
    })
}

/// What is known about the payload's signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureStatus {
    /// No signature artifact is present.
    Unsigned,
    /// A signature artifact exists but no trusted key was configured, so nothing
    /// verified it in this pass.
    UnverifiedSignature {
        /// The artifact's file name.
        artifact: String,
    },
    /// The canonical manifest verified strictly under a caller-pinned key.
    ///
    /// This authenticates the manifest and, through its hashes, the declared payload
    /// bytes that [`verify_payload`] checked. It is not Authenticode and does not
    /// establish a Windows-verified publisher, certificate chain or timestamp.
    VerifiedManifestSignature {
        /// Signature algorithm; currently [`signature::MANIFEST_SIGNATURE_ALGORITHM`].
        algorithm: &'static str,
        /// SHA-256 of the pinned public-key bytes, lower-case hex.
        key_fingerprint: String,
    },
}

impl SignatureStatus {
    /// True only after an actual strict Ed25519 verification under a pinned key.
    pub fn is_signed(&self) -> bool {
        matches!(self, Self::VerifiedManifestSignature { .. })
    }

    /// The verified algorithm, when a signature verified.
    pub fn algorithm(&self) -> Option<&'static str> {
        match self {
            Self::VerifiedManifestSignature { algorithm, .. } => Some(algorithm),
            Self::Unsigned | Self::UnverifiedSignature { .. } => None,
        }
    }

    /// The verified key fingerprint, when a signature verified.
    pub fn key_fingerprint(&self) -> Option<&str> {
        match self {
            Self::VerifiedManifestSignature {
                key_fingerprint, ..
            } => Some(key_fingerprint),
            Self::Unsigned | Self::UnverifiedSignature { .. } => None,
        }
    }

    /// One sentence describing the state, used in refusal messages.
    pub fn describe(&self) -> String {
        match self {
            Self::Unsigned => "no signature artifact is present".to_string(),
            Self::UnverifiedSignature { artifact } => {
                format!("{artifact} is present, but no trusted update key verified it in this pass")
            }
            Self::VerifiedManifestSignature {
                algorithm,
                key_fingerprint,
            } => format!(
                "the manifest signature verified with {algorithm} key fingerprint {key_fingerprint}"
            ),
        }
    }
}

/// How strictly a caller requires provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerificationPolicy {
    require_signature: bool,
    trusted_key: Option<TrustedUpdateKey>,
    trust_configuration_error: Option<&'static str>,
}

impl VerificationPolicy {
    /// The release policy.
    ///
    /// It requires a verified manifest signature under the public key pinned at
    /// compile time through `STET_UPDATE_PUBLIC_KEY_HEX` (64 lower-case hex
    /// characters). Only a public key is read; no private material or runtime
    /// environment lookup is involved. When the option is absent or malformed, the
    /// policy fails closed with [`UpdateError::TrustAnchorUnavailable`] instead of
    /// accepting an unsigned payload.
    pub fn release() -> Self {
        match option_env!("STET_UPDATE_PUBLIC_KEY_HEX") {
            Some(text) => match TrustedUpdateKey::from_hex(text) {
                Ok(key) => Self::release_with_key(key),
                Err(_) => Self {
                    require_signature: true,
                    trusted_key: None,
                    trust_configuration_error: Some(
                        "STET_UPDATE_PUBLIC_KEY_HEX is not exactly 64 lower-case hex characters",
                    ),
                },
            },
            None => Self {
                require_signature: true,
                trusted_key: None,
                trust_configuration_error: Some(
                    "this build pins no update public key (compile-time STET_UPDATE_PUBLIC_KEY_HEX is unset)",
                ),
            },
        }
    }

    /// A release policy with a caller-supplied trusted public key.
    ///
    /// Use this from a trusted startup path that obtained the key out of band, or
    /// from tests with an explicitly synthetic key. A present but malformed or
    /// invalid signature is refused; it never falls back to unsigned acceptance.
    pub fn release_with_key(key: TrustedUpdateKey) -> Self {
        Self {
            require_signature: true,
            trusted_key: Some(key),
            trust_configuration_error: None,
        }
    }

    /// Development-only policy for a payload built on this machine.
    ///
    /// It exists so the staging mechanics can be exercised without pretending a
    /// signature was verified. Every report produced under it carries
    /// `unsigned_accepted_for_development: true` unless a signature actually
    /// verified, and a release install refuses this state.
    pub fn development_unsigned() -> Self {
        Self {
            require_signature: false,
            trusted_key: None,
            trust_configuration_error: None,
        }
    }

    /// Whether an unverified payload must be refused.
    pub fn requires_signature(&self) -> bool {
        self.require_signature
    }

    /// The pinned public key for this policy, when configured.
    pub fn trusted_key(&self) -> Option<TrustedUpdateKey> {
        self.trusted_key
    }

    /// Why the trust anchor is unusable, when it is.
    pub fn trust_configuration_error(&self) -> Option<&'static str> {
        self.trust_configuration_error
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
    /// True only when a development policy accepted an unverified payload.
    pub unsigned_accepted_for_development: bool,
}

/// Verify a staged payload against its manifest.
///
/// Every declared file must exist, hash and size exactly as the manifest says; the
/// tree may contain no undeclared file, link or reparse point besides the manifest
/// itself and an optional signature sidecar; and a policy that requires a signature
/// refuses an unverified payload.
///
/// When the policy pins a trusted key, the sidecar must use the strict versioned
/// format, and its Ed25519 signature must verify strictly over
/// [`signature::manifest_signing_input`]. Missing, malformed, oversized, replayed
/// or invalid signatures are refused. When the policy requires a signature but has
/// no usable trust anchor, verification fails closed before any acceptance.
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
            Err(UpdateError::PathUnavailable { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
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
        let mut opened = match open_ordinary_read(&full, "read a payload file") {
            Ok(file) => file,
            Err(UpdateError::PathUnavailable { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                return Err(UpdateError::MissingFile {
                    path: file.path.as_str().to_string(),
                });
            }
            Err(UpdateError::EntryRefused { .. }) => {
                return Err(UpdateError::ReparsePointInPayload {
                    path: file.path.as_str().to_string(),
                });
            }
            Err(error) => return Err(error),
        };
        total_bytes += verify_open_declared_file(&mut opened, &full, file)?;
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

    let has_sidecar = signature::sidecar_present(root)?;
    let signature = match policy.trusted_key() {
        Some(key) => {
            if has_sidecar {
                signature::verify_sidecar(root, manifest, &key)?
            } else {
                SignatureStatus::Unsigned
            }
        }
        None => {
            if let Some(reason) = policy.trust_configuration_error() {
                return Err(UpdateError::TrustAnchorUnavailable { reason });
            }
            if has_sidecar {
                SignatureStatus::UnverifiedSignature {
                    artifact: SIGNATURE_FILE_NAME.to_string(),
                }
            } else {
                SignatureStatus::Unsigned
            }
        }
    };

    if policy.requires_signature() && !signature.is_signed() {
        return Err(UpdateError::SignatureRequired(signature));
    }

    Ok(VerificationReport {
        version: manifest.version().clone(),
        file_count: manifest.files().len(),
        total_bytes,
        payload_digest: manifest.payload_digest(),
        unsigned_accepted_for_development: !policy.requires_signature() && !signature.is_signed(),
        signature,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signature::SIGNATURE_FILE_NAME;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn empty_payload(label: &str) -> (PathBuf, PayloadManifest) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/verify-policy-tests")
            .join(format!(
                "{label}-{}-{}-{nanos}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&root).expect("scratch root is created");
        std::fs::write(root.join("a.txt"), b"").expect("payload file is written");
        let manifest = PayloadManifest::parse(
            "stet-update-manifest 1\nversion 1.0\n\
             file e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 a.txt\n",
        )
        .expect("fixture manifest parses");
        (root, manifest)
    }

    #[test]
    fn required_policy_without_a_key_still_requires_a_signature() {
        let (root, manifest) = empty_payload("required-no-key");
        let policy = VerificationPolicy {
            require_signature: true,
            trusted_key: None,
            trust_configuration_error: None,
        };
        match verify_payload(&root, &manifest, &policy) {
            Err(UpdateError::SignatureRequired(SignatureStatus::Unsigned)) => {}
            other => panic!("unexpected result without a sidecar: {other:?}"),
        }

        std::fs::write(root.join(SIGNATURE_FILE_NAME), b"not a signature")
            .expect("malformed sidecar is written");
        match verify_payload(&root, &manifest, &policy) {
            Err(UpdateError::SignatureRequired(SignatureStatus::UnverifiedSignature {
                ..
            })) => {}
            other => panic!("unexpected result with a malformed sidecar: {other:?}"),
        }
    }

    #[test]
    fn required_policy_without_a_trust_anchor_fails_closed() {
        let (root, manifest) = empty_payload("required-no-anchor");
        let policy = VerificationPolicy {
            require_signature: true,
            trusted_key: None,
            trust_configuration_error: Some("test: no pinned update public key"),
        };
        match verify_payload(&root, &manifest, &policy) {
            Err(UpdateError::TrustAnchorUnavailable { reason }) => {
                assert_eq!(reason, "test: no pinned update public key");
            }
            other => panic!("unexpected result: {other:?}"),
        }
    }
}

#[cfg(test)]
mod held_payload_tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn scratch(label: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/held-payload-tests")
            .join(format!(
                "{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn payload(root: &Path, version_text: &str) -> (Version, String) {
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.txt"), b"ORIGINAL-A").unwrap();
        fs::write(root.join("sub/b.txt"), b"ORIGINAL-B").unwrap();
        let version = Version::parse(version_text).unwrap();
        let manifest = PayloadManifest::generate(root, version.clone()).unwrap();
        fs::write(root.join(MANIFEST_FILE_NAME), manifest.render()).unwrap();
        (version, manifest.payload_digest())
    }

    #[test]
    fn bytes_changed_after_early_verify_are_refused_by_held_verification() {
        let root = scratch("swap-after-early");
        let (version, digest) = payload(&root, "1.0.0");
        let policy = VerificationPolicy::development_unsigned();
        let manifest = PayloadManifest::read(&root.join(MANIFEST_FILE_NAME)).unwrap();
        verify_payload(&root, &manifest, &policy).expect("advisory verification");
        fs::write(root.join("a.txt"), b"SWAPPED-BYTES").unwrap();
        let root_guard =
            stet_v2_store::publication::admit_read_directory(&root).expect("root admission");
        let error = open_and_verify_payload(&root_guard, &version, Some(&digest), &policy)
            .expect_err("changed bytes are refused");
        assert!(
            matches!(
                error,
                UpdateError::FileSizeMismatch { .. } | UpdateError::DigestMismatch { .. }
            ),
            "unexpected refusal: {error:?}"
        );
    }

    #[test]
    fn size_mismatch_is_decided_before_reading_or_rewinding() {
        use std::io::{Seek, SeekFrom};
        let root = scratch("precheck-cursor");
        fs::write(root.join("a.txt"), b"0123456789").unwrap();
        let version = Version::parse("1.0.0").unwrap();
        let manifest = PayloadManifest::generate(&root, version).unwrap();
        let declared = manifest
            .files()
            .iter()
            .find(|file| file.path.as_str() == "a.txt")
            .unwrap()
            .clone();
        let path = root.join("a.txt");
        let mut file = fs::File::open(&path).unwrap();
        file.seek(SeekFrom::Start(4)).unwrap();
        let mut wrong_size = declared.clone();
        wrong_size.size = 3;
        let error = verify_open_declared_file(&mut file, &path, &wrong_size)
            .expect_err("declared size mismatch is refused");
        assert!(matches!(error, UpdateError::FileSizeMismatch { .. }));
        assert_eq!(
            file.stream_position().unwrap(),
            4,
            "no read or seek before the length check"
        );
        // A matched declaration is hashed through the same handle.
        assert_eq!(
            verify_open_declared_file(&mut file, &path, &declared).unwrap(),
            10
        );
        let mut wrong_digest = declared.clone();
        wrong_digest.digest = "0".repeat(64);
        assert!(matches!(
            verify_open_declared_file(&mut file, &path, &wrong_digest),
            Err(UpdateError::DigestMismatch { .. })
        ));
    }

    #[test]
    fn same_length_swap_is_refused_by_the_post_read_digest() {
        let root = scratch("same-length-swap");
        let (version, digest) = payload(&root, "1.0.0");
        let policy = VerificationPolicy::development_unsigned();
        let manifest = PayloadManifest::read(&root.join(MANIFEST_FILE_NAME)).unwrap();
        verify_payload(&root, &manifest, &policy).expect("advisory verification");
        assert_eq!(b"SWAPPED-A!".len(), b"ORIGINAL-A".len());
        fs::write(root.join("a.txt"), b"SWAPPED-A!").unwrap();
        let root_guard =
            stet_v2_store::publication::admit_read_directory(&root).expect("root admission");
        let error = open_and_verify_payload(&root_guard, &version, Some(&digest), &policy)
            .expect_err("same-length changed bytes are refused");
        assert!(
            matches!(error, UpdateError::DigestMismatch { .. }),
            "unexpected refusal: {error:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn held_handles_deny_later_mutation_and_report_the_verified_digest() {
        let root = scratch("held-pins");
        let (version, digest) = payload(&root, "1.0.0");
        let policy = VerificationPolicy::development_unsigned();
        let root_guard =
            stet_v2_store::publication::admit_read_directory(&root).expect("root admission");
        let held = open_and_verify_payload(&root_guard, &version, Some(&digest), &policy)
            .expect("held verification");
        assert_eq!(held.report.payload_digest, digest);
        assert_eq!(held.report.file_count, 2);
        assert_eq!(
            fs::write(root.join("a.txt"), b"CHANGED")
                .unwrap_err()
                .raw_os_error(),
            Some(32)
        );
        assert_eq!(
            fs::rename(root.join("a.txt"), root.join("a2.txt"))
                .unwrap_err()
                .raw_os_error(),
            Some(32)
        );
        assert_eq!(fs::read(root.join("a.txt")).unwrap(), b"ORIGINAL-A");
    }

    #[cfg(windows)]
    #[test]
    fn nested_parent_link_is_refused_before_file_open() {
        let root = scratch("nested-link");
        let (version, digest) = payload(&root, "1.0.0");
        let outside = scratch("nested-link-outside");
        fs::write(outside.join("b.txt"), b"ORIGINAL-B").unwrap();
        let real = root.join("real-sub");
        fs::rename(root.join("sub"), &real).unwrap();
        std::os::windows::fs::symlink_dir(&outside, root.join("sub"))
            .expect("symlink fixture must execute on the qualification host");
        let policy = VerificationPolicy::development_unsigned();
        let root_guard =
            stet_v2_store::publication::admit_read_directory(&root).expect("root admission");
        let error = open_and_verify_payload(&root_guard, &version, Some(&digest), &policy)
            .expect_err("nested link is refused");
        assert!(
            matches!(
                error,
                UpdateError::EntryRefused { .. } | UpdateError::ReparsePointInPayload { .. }
            ),
            "unexpected refusal: {error:?}"
        );
        assert_eq!(fs::read(outside.join("b.txt")).unwrap(), b"ORIGINAL-B");
    }
}
