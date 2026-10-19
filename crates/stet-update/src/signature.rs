//! Ed25519 verification of the canonical payload manifest.
//!
//! A release signature authenticates the canonical manifest. Because
//! [`crate::verify::verify_payload`] also recomputes every declared file's size and
//! SHA-256, a successful verification binds those payload bytes to the pinned key.
//! It does not verify Authenticode/PE publisher signatures, signing timestamps or
//! installer trust; those remain separate owner gates. The signed input is the
//! fixed ASCII domain [`MANIFEST_SIGNATURE_DOMAIN`] followed by the exact UTF-8
//! bytes of [`PayloadManifest::render`], so the signature binds the version, every
//! relative path, every length and every SHA-256 entry. Use
//! [`manifest_signing_input`] to reproduce those bytes when signing; never sign a
//! bare digest or the archive file name.
//!
//! Verification uses [`ed25519_dalek::VerifyingKey::verify_strict`], which rejects
//! non-canonical signatures and weak public keys. The key is always supplied by
//! the caller's [`crate::verify::VerificationPolicy`]; nothing here trusts a key
//! carried inside the payload.
//!
//! The sidecar is exactly these two lines, with one trailing newline and
//! lower-case hex:
//!
//! ```text
//! stet-update-ed25519 1
//! signature <128 hex characters>
//! ```
//!
//! Generate the manifest first, sign [`manifest_signing_input`], and only then
//! write the sidecar; the manifest generator itself never signs.
//!
//! This is manifest authentication, not Authenticode. A verified manifest binds
//! the declared files by size and SHA-256, including any host executable, helper or
//! installer it lists, but no Windows code-signing policy, publisher certificate or
//! timestamp is evaluated. Authenticode remains a separate owner release gate.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use ed25519_dalek::{Signature, VerifyingKey};

use crate::error::UpdateError;
use crate::fsutil::{is_reparse_point, link_metadata, sha256_hex};
use crate::manifest::PayloadManifest;
use crate::verify::SignatureStatus;

/// Sidecar a signed payload carries next to the payload root.
pub const SIGNATURE_FILE_NAME: &str = "stet-update-signature.txt";

/// Fixed ASCII prefix covered by every manifest signature.
pub const MANIFEST_SIGNATURE_DOMAIN: &str = "STET-UPDATE-MANIFEST-SIGNATURE-V1\n";

/// Algorithm name recorded in a verified signature status.
pub const MANIFEST_SIGNATURE_ALGORITHM: &str = "Ed25519";

/// Upper bound on the whole sidecar, enforced before and during the read.
///
/// The accepted format is 161 bytes; the remaining headroom exists only so an
/// oversized or hostile file is refused with a size rule instead of being read.
pub const MAX_SIGNATURE_SIDECAR_BYTES: u64 = 256;

const SIDECAR_HEADER: &str = "stet-update-ed25519 1\n";
const SIGNATURE_PREFIX: &str = "signature ";
const SIGNATURE_HEX_LEN: usize = 128;
const SIGNATURE_BYTES: usize = 64;
const PUBLIC_KEY_BYTES: usize = 32;

/// A caller-pinned Ed25519 public key.
///
/// This holds a public key only; no private key material can be represented.
/// Construct it from 32 raw bytes or from exactly 64 lower-case hex characters.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TrustedUpdateKey([u8; PUBLIC_KEY_BYTES]);

impl TrustedUpdateKey {
    /// Wrap 32 raw public-key bytes without consulting any external store.
    pub const fn from_bytes(bytes: [u8; PUBLIC_KEY_BYTES]) -> Self {
        Self(bytes)
    }

    /// Parse exactly 64 lower-case hex characters.
    pub fn from_hex(text: &str) -> Result<Self, UpdateError> {
        let bytes = decode_hex::<PUBLIC_KEY_BYTES>(text).ok_or(UpdateError::TrustedKeyInvalid {
            rule: "trusted update public key must be exactly 64 lower-case hex characters",
        })?;
        Ok(Self(bytes))
    }

    /// The raw public-key bytes.
    pub const fn as_bytes(&self) -> &[u8; PUBLIC_KEY_BYTES] {
        &self.0
    }

    /// Lower-case hex form of the public key.
    pub fn to_hex(&self) -> String {
        encode_hex(&self.0)
    }

    /// SHA-256 of the public-key bytes, for logs and reports.
    pub fn fingerprint(&self) -> String {
        sha256_hex(&self.0)
    }

    fn verifying_key(&self) -> Result<VerifyingKey, UpdateError> {
        VerifyingKey::from_bytes(&self.0).map_err(|_| UpdateError::SignatureInvalid {
            rule: "the pinned update public key is not a valid Ed25519 key",
        })
    }
}

impl fmt::Debug for TrustedUpdateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrustedUpdateKey")
            .field("fingerprint", &self.fingerprint())
            .finish()
    }
}

/// The exact bytes a release signer signs for `manifest`.
///
/// The result is [`MANIFEST_SIGNATURE_DOMAIN`] followed by
/// [`PayloadManifest::render`]'s UTF-8 bytes, with nothing else.
pub fn manifest_signing_input(manifest: &PayloadManifest) -> Vec<u8> {
    let rendered = manifest.render();
    let mut input = Vec::with_capacity(MANIFEST_SIGNATURE_DOMAIN.len() + rendered.len());
    input.extend_from_slice(MANIFEST_SIGNATURE_DOMAIN.as_bytes());
    input.extend_from_slice(rendered.as_bytes());
    input
}

/// Whether an ordinary signature sidecar exists at the payload root.
///
/// A link, junction, directory or other special object is refused here, before
/// any bytes are read.
pub(crate) fn sidecar_present(root: &Path) -> Result<bool, UpdateError> {
    match link_metadata(
        &root.join(SIGNATURE_FILE_NAME),
        "inspect the signature sidecar",
    ) {
        Ok(metadata) => {
            if is_reparse_point(&metadata) || !metadata.is_file() {
                return Err(signature_invalid(
                    "signature sidecar is not an ordinary file",
                ));
            }
            Ok(true)
        }
        Err(UpdateError::PathUnavailable { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Read, parse and strictly verify the sidecar against `key`.
///
/// Returns [`SignatureStatus::Unsigned`] when no sidecar exists. A present but
/// malformed, oversized or cryptographically invalid sidecar is a typed refusal;
/// it never degrades to unsigned acceptance.
pub(crate) fn verify_sidecar(
    root: &Path,
    manifest: &PayloadManifest,
    key: &TrustedUpdateKey,
) -> Result<SignatureStatus, UpdateError> {
    let path = root.join(SIGNATURE_FILE_NAME);
    let metadata = match link_metadata(&path, "inspect the signature sidecar") {
        Ok(metadata) => metadata,
        Err(UpdateError::PathUnavailable { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            return Ok(SignatureStatus::Unsigned);
        }
        Err(error) => return Err(error),
    };
    if is_reparse_point(&metadata) || !metadata.is_file() {
        return Err(signature_invalid(
            "signature sidecar is not an ordinary file",
        ));
    }
    let file = open_sidecar(&path)?;
    let opened = file
        .metadata()
        .map_err(|error| UpdateError::from_io("inspect the signature sidecar", &path, error))?;
    // On Windows the handle was opened with FILE_FLAG_OPEN_REPARSE_POINT, so this
    // metadata describes the reparse point itself, not a followed target. Refuse it
    // before any bytes are read. On other targets the lstat guard above is the
    // documented policy; std has no portable no-follow open.
    if is_reparse_point(&opened) || !opened.is_file() {
        return Err(signature_invalid(
            "signature sidecar is not an ordinary file",
        ));
    }
    if opened.len() > MAX_SIGNATURE_SIDECAR_BYTES {
        return Err(sidecar_too_large(opened.len()));
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    file.take(MAX_SIGNATURE_SIDECAR_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| UpdateError::from_io("read the signature sidecar", &path, error))?;
    if bytes.len() as u64 > MAX_SIGNATURE_SIDECAR_BYTES {
        return Err(sidecar_too_large(bytes.len() as u64));
    }

    verify_sidecar_bytes(manifest, &bytes, key)
}

/// Verify sidecar bytes already read through a held handle.
pub(crate) fn verify_sidecar_bytes(
    manifest: &PayloadManifest,
    bytes: &[u8],
    key: &TrustedUpdateKey,
) -> Result<SignatureStatus, UpdateError> {
    if bytes.len() as u64 > MAX_SIGNATURE_SIDECAR_BYTES {
        return Err(sidecar_too_large(bytes.len() as u64));
    }
    let signature_bytes = parse_sidecar(bytes)?;
    let signature = Signature::from_bytes(&signature_bytes);
    let verifying_key = key.verifying_key()?;
    let input = manifest_signing_input(manifest);
    verifying_key
        .verify_strict(&input, &signature)
        .map_err(|_| {
            signature_invalid("the Ed25519 signature does not verify against the pinned public key")
        })?;
    Ok(SignatureStatus::VerifiedManifestSignature {
        algorithm: MANIFEST_SIGNATURE_ALGORITHM,
        key_fingerprint: key.fingerprint(),
    })
}

fn parse_sidecar(bytes: &[u8]) -> Result<[u8; SIGNATURE_BYTES], UpdateError> {
    if bytes.len() as u64 > MAX_SIGNATURE_SIDECAR_BYTES {
        return Err(sidecar_too_large(bytes.len() as u64));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| signature_invalid("signature sidecar is not UTF-8"))?;
    let rest = text.strip_prefix(SIDECAR_HEADER).ok_or_else(|| {
        signature_invalid("signature sidecar header must be `stet-update-ed25519 1`")
    })?;
    let hex = rest
        .strip_prefix(SIGNATURE_PREFIX)
        .ok_or_else(|| signature_invalid("signature sidecar has no `signature ` field"))?;
    let hex = hex
        .strip_suffix('\n')
        .ok_or_else(|| signature_invalid("signature sidecar must end with exactly one newline"))?;
    if hex.len() != SIGNATURE_HEX_LEN {
        return Err(signature_invalid(
            "signature must be exactly 128 lower-case hex characters",
        ));
    }
    decode_hex::<SIGNATURE_BYTES>(hex)
        .ok_or_else(|| signature_invalid("signature must be exactly 128 lower-case hex characters"))
}

fn sidecar_too_large(_declared: u64) -> UpdateError {
    signature_invalid("signature sidecar exceeds the 256-byte limit")
}

/// Open the sidecar without following a reparse point on Windows.
///
/// `FILE_FLAG_OPEN_REPARSE_POINT` makes the handle refer to a link itself, so the
/// opened handle can be inspected and refused before any target bytes are read.
/// The share mode permits only concurrent readers; writers and deleters are
/// refused while verification is reading. Non-Windows targets keep the std open
/// and rely on the lstat guard above; they do not claim a no-follow guarantee.
#[cfg(windows)]
fn open_sidecar(path: &Path) -> Result<File, UpdateError> {
    use std::os::windows::fs::OpenOptionsExt;

    /// `FILE_SHARE_READ`: no concurrent write or delete sharing.
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    /// `FILE_FLAG_OPEN_REPARSE_POINT`.
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| {
            UpdateError::from_io(
                "open the signature sidecar without following a link",
                path,
                error,
            )
        })
}

#[cfg(not(windows))]
fn open_sidecar(path: &Path) -> Result<File, UpdateError> {
    File::open(path)
        .map_err(|error| UpdateError::from_io("read the signature sidecar", path, error))
}

fn signature_invalid(rule: &'static str) -> UpdateError {
    UpdateError::SignatureInvalid { rule }
}

fn decode_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let bytes = text.as_bytes();
    if bytes.len() != N * 2 {
        return None;
    }
    let mut output = [0u8; N];
    for (index, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        output[index] = (hex_digit(pair[0])? << 4) | hex_digit(pair[1])?;
    }
    Some(output)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: [u8; 16] = *b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    text
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::Read;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn scratch(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/signature-open-tests")
            .join(format!(
                "{label}-{}-{}-{nanos}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
        std::fs::create_dir_all(&path).expect("scratch folder is created");
        path
    }

    fn create_file_symlink(target: &Path, link: &Path) {
        if std::os::windows::fs::symlink_file(target, link).is_err() {
            let output = std::process::Command::new("cmd")
                .args(["/c", "mklink"])
                .arg(link)
                .arg(target)
                .output()
                .expect("mklink runs");
            assert!(
                output.status.success(),
                "could not create a reparse fixture: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn reparse_sidecar_handle_is_inspected_without_following_it() {
        let root = scratch("reparse");
        let target = root.join("target.txt");
        let link = root.join("link.txt");
        std::fs::write(&target, b"signature").expect("target file is written");
        create_file_symlink(&target, &link);

        let file = open_sidecar(&link).expect("reparse-point handle opens");
        let metadata = file.metadata().expect("reparse-point metadata reads");
        assert!(
            is_reparse_point(&metadata),
            "the handle must describe the reparse point, not its target"
        );
    }

    #[test]
    fn ordinary_sidecar_handle_opens_read_only_and_reads_the_file() {
        let root = scratch("ordinary");
        let path = root.join("sidecar.txt");
        std::fs::write(&path, b"signature").expect("sidecar is written");
        let mut file = open_sidecar(&path).expect("ordinary sidecar opens");
        let metadata = file.metadata().expect("metadata reads");
        assert!(!is_reparse_point(&metadata));
        assert!(metadata.is_file());
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).expect("sidecar reads");
        assert_eq!(bytes, b"signature");
    }
}
