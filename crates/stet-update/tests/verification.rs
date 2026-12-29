//! Payload verification: tree shape, sizes, digests, manifest signatures and the
//! honest signature state.

mod support;

use std::path::{Path, PathBuf};

use ed25519_dalek::{Signer, SigningKey};
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::signature::{
    MANIFEST_SIGNATURE_DOMAIN, MAX_SIGNATURE_SIDECAR_BYTES, TrustedUpdateKey,
    manifest_signing_input,
};
use stet_v2_update::verify::{
    SIGNATURE_FILE_NAME, SignatureStatus, VerificationPolicy, verify_payload,
};
use stet_v2_update::version::Version;
use stet_v2_update::{ErrorCategory, UpdateError};

/// Deterministic, explicitly synthetic signing seeds. No production key exists in
/// this repository; these fixtures only exercise the public verification path.
const FIXTURE_SEED: [u8; 32] = [0x42; 32];
const OTHER_SEED: [u8; 32] = [0x24; 32];

#[cfg(windows)]
#[test]
fn manifest_read_and_payload_hashing_refuse_an_active_writer() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = support::scratch("verification-busy-file");
    let payload = root.join("app.exe");
    std::fs::write(&payload, b"stable payload").unwrap();
    let manifest = PayloadManifest::generate(&root, Version::parse("1.0.0").unwrap()).unwrap();
    let path = root.join(MANIFEST_FILE_NAME);
    std::fs::write(&path, manifest.render()).unwrap();
    let writer = std::fs::OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(&path)
        .unwrap();
    assert!(PayloadManifest::read(&path).is_err());
    drop(writer);
    assert_eq!(PayloadManifest::read(&path).unwrap(), manifest);
    let writer = std::fs::OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(&payload)
        .unwrap();
    assert!(PayloadManifest::generate(&root, Version::parse("1.0.0").unwrap()).is_err());
    drop(writer);
    assert_eq!(
        PayloadManifest::generate(&root, Version::parse("1.0.0").unwrap()).unwrap(),
        manifest
    );
}

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn trusted_key(key: &SigningKey) -> TrustedUpdateKey {
    TrustedUpdateKey::from_bytes(key.verifying_key().to_bytes())
}

fn pinned_key() -> TrustedUpdateKey {
    trusted_key(&signing_key(FIXTURE_SEED))
}

fn pinned_policy() -> VerificationPolicy {
    VerificationPolicy::release_with_key(pinned_key())
}

/// The key Cargo embedded with `option_env!`, matching the library's compile-time
/// state. A malformed pin is represented as `None`, exactly as `release()` treats it.
fn compile_time_release_key() -> Option<TrustedUpdateKey> {
    option_env!("STET_UPDATE_PUBLIC_KEY_HEX").and_then(|hex| TrustedUpdateKey::from_hex(hex).ok())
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

fn sidecar_text(signature: &[u8; 64]) -> String {
    format!(
        "stet-update-ed25519 1\nsignature {}\n",
        encode_hex(signature)
    )
}

fn sign_folder(folder: &Path, manifest: &PayloadManifest, key: &SigningKey) {
    let signature = key.sign(&manifest_signing_input(manifest));
    std::fs::write(
        folder.join(SIGNATURE_FILE_NAME),
        sidecar_text(&signature.to_bytes()),
    )
    .expect("signature sidecar is written");
}

/// Write `files` plus a generated manifest into a scratch folder and return it.
fn payload_folder(label: &str, version_text: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let folder = support::scratch(label);
    for (name, data) in files {
        let path = folder.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("payload folder is created");
        }
        std::fs::write(&path, data).expect("payload file is written");
    }
    let manifest =
        PayloadManifest::generate(&folder, Version::parse(version_text).expect("version"))
            .expect("manifest generates");
    std::fs::write(folder.join(MANIFEST_FILE_NAME), manifest.render())
        .expect("manifest is written");
    folder
}

fn read_manifest(folder: &Path) -> PayloadManifest {
    let text = std::fs::read_to_string(folder.join(MANIFEST_FILE_NAME)).expect("manifest reads");
    PayloadManifest::parse(&text).expect("manifest parses")
}

fn manifest_for(label: &str, version_text: &str, files: &[(&str, &[u8])]) -> PayloadManifest {
    let folder = support::scratch(label);
    for (name, data) in files {
        let path = folder.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("manifest fixture folder is created");
        }
        std::fs::write(&path, data).expect("manifest fixture file is written");
    }
    PayloadManifest::generate(&folder, Version::parse(version_text).expect("version"))
        .expect("manifest generates")
}

fn development() -> VerificationPolicy {
    VerificationPolicy::development_unsigned()
}

#[test]
fn verifies_a_clean_payload_and_reports_the_unsigned_state() {
    let folder = payload_folder(
        "verify-clean",
        "1.2.3",
        &[("stet-v2.exe", b"binary"), ("assets/a.txt", b"asset")],
    );
    let manifest = read_manifest(&folder);
    let report =
        verify_payload(&folder, &manifest, &development()).expect("clean payload verifies");
    assert_eq!(report.version, Version::parse("1.2.3").expect("version"));
    assert_eq!(report.file_count, 2);
    assert_eq!(report.total_bytes, 11);
    assert_eq!(report.signature, SignatureStatus::Unsigned);
    assert!(report.unsigned_accepted_for_development);
    assert!(!report.signature.is_signed());
    assert_eq!(report.payload_digest, manifest.payload_digest());
    assert_eq!(report.payload_digest.len(), 64);
    // The digest is stable across a second verification of the same bytes.
    let again = verify_payload(&folder, &manifest, &development()).expect("verifies again");
    assert_eq!(report.payload_digest, again.payload_digest);
}

#[test]
fn default_release_policy_matches_the_compile_time_pin() {
    let folder = payload_folder("verify-release", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    let configured = compile_time_release_key();
    let release = VerificationPolicy::release();
    assert_eq!(release.trusted_key(), configured);
    assert!(release.requires_signature());

    for policy in [release, VerificationPolicy::default()] {
        assert!(policy.requires_signature());
        if configured.is_some() {
            match verify_payload(&folder, &manifest, &policy) {
                Err(UpdateError::SignatureRequired(SignatureStatus::Unsigned)) => {}
                other => panic!("pinned release must require a signature: {other:?}"),
            }
        } else {
            assert!(policy.trusted_key().is_none());
            assert!(policy.trust_configuration_error().is_some());
            match verify_payload(&folder, &manifest, &policy) {
                Err(UpdateError::TrustAnchorUnavailable { reason }) => {
                    assert!(
                        reason.contains("STET_UPDATE_PUBLIC_KEY_HEX"),
                        "unexpected reason: {reason}"
                    );
                }
                other => panic!("unconfigured release must fail closed: {other:?}"),
            }
        }
    }

    // A sidecar is never trusted just because a pin exists or is missing: a
    // configured policy refuses its malformed signature, an unconfigured policy
    // refuses before accepting it as unsigned.
    std::fs::write(folder.join(SIGNATURE_FILE_NAME), b"not a real signature")
        .expect("malformed sidecar is written");
    for policy in [VerificationPolicy::release(), VerificationPolicy::default()] {
        if configured.is_some() {
            match verify_payload(&folder, &manifest, &policy) {
                Err(UpdateError::SignatureInvalid { .. }) => {}
                other => panic!("pinned release must refuse a bad sidecar: {other:?}"),
            }
        } else {
            match verify_payload(&folder, &manifest, &policy) {
                Err(UpdateError::TrustAnchorUnavailable { .. }) => {}
                other => panic!("unconfigured release must fail closed: {other:?}"),
            }
        }
    }
}

#[test]
fn an_unverified_signature_sidecar_is_never_treated_as_signed() {
    let folder = payload_folder("verify-sidecar", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    std::fs::write(folder.join(SIGNATURE_FILE_NAME), b"not a real signature")
        .expect("sidecar is written");
    let report = verify_payload(&folder, &manifest, &development()).expect("development accepts");
    match &report.signature {
        SignatureStatus::UnverifiedSignature { artifact } => {
            assert_eq!(artifact, SIGNATURE_FILE_NAME)
        }
        other => panic!("unexpected signature state: {other:?}"),
    }
    assert!(!report.signature.is_signed());
    assert!(report.unsigned_accepted_for_development);
}

#[test]
fn a_manifest_signed_by_the_pinned_fixture_key_verifies_strictly() {
    let folder = payload_folder(
        "verify-signed",
        "1.2.3",
        &[("stet-v2.exe", b"binary"), ("assets/a.txt", b"asset")],
    );
    let manifest = read_manifest(&folder);
    let key = signing_key(FIXTURE_SEED);
    sign_folder(&folder, &manifest, &key);

    let input = manifest_signing_input(&manifest);
    assert!(input.starts_with(MANIFEST_SIGNATURE_DOMAIN.as_bytes()));
    assert_eq!(
        &input[MANIFEST_SIGNATURE_DOMAIN.len()..],
        manifest.render().as_bytes()
    );

    let report = verify_payload(&folder, &manifest, &pinned_policy()).expect("signed payload");
    match &report.signature {
        SignatureStatus::VerifiedManifestSignature {
            algorithm,
            key_fingerprint,
        } => {
            assert_eq!(*algorithm, "Ed25519");
            assert_eq!(key_fingerprint, &pinned_key().fingerprint());
        }
        other => panic!("unexpected signature state: {other:?}"),
    }
    assert!(report.signature.is_signed());
    assert_eq!(report.signature.algorithm(), Some("Ed25519"));
    assert_eq!(
        report.signature.key_fingerprint(),
        Some(pinned_key().fingerprint().as_str())
    );
    assert!(!report.unsigned_accepted_for_development);
    assert!(report.signature.describe().contains("manifest signature"));
}

#[test]
fn a_missing_sidecar_or_a_signature_from_another_key_is_refused() {
    let folder = payload_folder("verify-key", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    match verify_payload(&folder, &manifest, &pinned_policy())
        .expect_err("no sidecar under a pinned key")
    {
        UpdateError::SignatureRequired(SignatureStatus::Unsigned) => {}
        other => panic!("unexpected refusal: {other:?}"),
    }

    let other = signing_key(OTHER_SEED);
    sign_folder(&folder, &manifest, &other);
    match verify_payload(&folder, &manifest, &pinned_policy())
        .expect_err("signature from another key is refused")
    {
        UpdateError::SignatureInvalid { rule } => {
            assert!(rule.contains("does not verify"), "unexpected rule: {rule}")
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn a_changed_payload_with_a_rewritten_manifest_does_not_verify() {
    let folder = payload_folder(
        "verify-forged-manifest",
        "1.2.3",
        &[("stet-v2.exe", b"original")],
    );
    let manifest = read_manifest(&folder);
    sign_folder(&folder, &manifest, &signing_key(FIXTURE_SEED));

    // The attacker rewrites both the payload and its manifest. Every digest and
    // size check passes; only the signature over the old canonical manifest fails.
    std::fs::write(folder.join("stet-v2.exe"), b"changed!").expect("payload is changed");
    let forged = manifest_for(
        "verify-forged-manifest-source",
        "1.2.3",
        &[("stet-v2.exe", b"changed!")],
    );
    std::fs::write(folder.join(MANIFEST_FILE_NAME), forged.render())
        .expect("manifest is rewritten");
    assert_ne!(forged.payload_digest(), manifest.payload_digest());
    match verify_payload(&folder, &forged, &pinned_policy())
        .expect_err("rewritten manifest is refused")
    {
        UpdateError::SignatureInvalid { .. } => {}
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn the_signature_binds_version_paths_lengths_and_digests() {
    let folder = payload_folder(
        "verify-bound-fields",
        "1.2.3",
        &[("stet-v2.exe", b"original")],
    );
    let original = read_manifest(&folder);
    sign_folder(&folder, &original, &signing_key(FIXTURE_SEED));

    // Same bytes, different version.
    let version_changed = manifest_for(
        "verify-bound-version",
        "9.9.9",
        &[("stet-v2.exe", b"original")],
    );
    std::fs::write(folder.join(MANIFEST_FILE_NAME), version_changed.render())
        .expect("version-changed manifest is written");
    assert!(matches!(
        verify_payload(&folder, &version_changed, &pinned_policy()),
        Err(UpdateError::SignatureInvalid { .. })
    ));

    // Same bytes, different relative path.
    std::fs::rename(folder.join("stet-v2.exe"), folder.join("renamed.exe"))
        .expect("payload file is renamed");
    let path_changed = manifest_for(
        "verify-bound-path",
        "1.2.3",
        &[("renamed.exe", b"original")],
    );
    std::fs::write(folder.join(MANIFEST_FILE_NAME), path_changed.render())
        .expect("path-changed manifest is written");
    assert!(matches!(
        verify_payload(&folder, &path_changed, &pinned_policy()),
        Err(UpdateError::SignatureInvalid { .. })
    ));

    // Different length and digest, with a manifest that matches those new bytes.
    std::fs::write(folder.join("renamed.exe"), b"a different length").expect("payload is replaced");
    let bytes_changed = manifest_for(
        "verify-bound-bytes",
        "1.2.3",
        &[("renamed.exe", b"a different length")],
    );
    std::fs::write(folder.join(MANIFEST_FILE_NAME), bytes_changed.render())
        .expect("bytes-changed manifest is written");
    assert!(matches!(
        verify_payload(&folder, &bytes_changed, &pinned_policy()),
        Err(UpdateError::SignatureInvalid { .. })
    ));
}

#[test]
fn a_signature_replayed_from_another_manifest_is_refused() {
    let first = payload_folder("verify-replay-first", "1.2.3", &[("stet-v2.exe", b"first")]);
    let first_manifest = read_manifest(&first);
    sign_folder(&first, &first_manifest, &signing_key(FIXTURE_SEED));

    let second = payload_folder(
        "verify-replay-second",
        "2.0.0",
        &[("stet-v2.exe", b"second")],
    );
    let second_manifest = read_manifest(&second);
    std::fs::copy(
        first.join(SIGNATURE_FILE_NAME),
        second.join(SIGNATURE_FILE_NAME),
    )
    .expect("signature is replayed");
    assert!(matches!(
        verify_payload(&second, &second_manifest, &pinned_policy()),
        Err(UpdateError::SignatureInvalid { .. })
    ));
}

#[test]
fn malformed_truncated_and_oversized_sidecars_are_refused() {
    let folder = payload_folder(
        "verify-sidecar-shapes",
        "1.2.3",
        &[("stet-v2.exe", b"binary")],
    );
    let manifest = read_manifest(&folder);
    sign_folder(&folder, &manifest, &signing_key(FIXTURE_SEED));
    let valid = std::fs::read(folder.join(SIGNATURE_FILE_NAME)).expect("sidecar reads");
    assert!(valid.len() < MAX_SIGNATURE_SIDECAR_BYTES as usize);
    let valid_text = String::from_utf8(valid.clone()).expect("sidecar is UTF-8");

    let mut uppercase = valid_text.clone();
    let signature_start = b"stet-update-ed25519 1\nsignature ".len();
    uppercase.replace_range(
        signature_start..signature_start + 128,
        &valid_text[signature_start..signature_start + 128].to_ascii_uppercase(),
    );
    let mut extra_field = valid_text.clone();
    extra_field.push_str("extra 1\n");
    let mut extra_newline = valid.clone();
    extra_newline.push(b'\n');
    let mut truncated = valid.clone();
    truncated.truncate(truncated.len() - 2);
    let oversized = vec![b'a'; MAX_SIGNATURE_SIDECAR_BYTES as usize + 1];

    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        (
            "wrong header",
            b"stet-update-signature 1\nsignature 00\n".to_vec(),
        ),
        ("uppercase hex", uppercase.into_bytes()),
        ("extra field", extra_field.into_bytes()),
        ("extra newline", extra_newline),
        ("truncated", truncated),
        ("oversized", oversized),
    ];
    for (label, bytes) in cases {
        std::fs::write(folder.join(SIGNATURE_FILE_NAME), bytes)
            .expect("malformed sidecar is written");
        match verify_payload(&folder, &manifest, &pinned_policy()) {
            Err(UpdateError::SignatureInvalid { .. }) => {}
            other => panic!("{label}: unexpected result: {other:?}"),
        }
    }
}

#[test]
fn invalid_signatures_weak_keys_and_unsigned_signing_inputs_are_refused() {
    let folder = payload_folder("verify-weak", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    let key = signing_key(FIXTURE_SEED);
    sign_folder(&folder, &manifest, &key);

    // A syntactically valid signature with one bit changed.
    let mut sidecar = std::fs::read(folder.join(SIGNATURE_FILE_NAME)).expect("sidecar reads");
    let signature_start = b"stet-update-ed25519 1\nsignature ".len();
    sidecar[signature_start] = if sidecar[signature_start] == b'0' {
        b'1'
    } else {
        b'0'
    };
    std::fs::write(folder.join(SIGNATURE_FILE_NAME), sidecar).expect("invalid signature written");
    assert!(matches!(
        verify_payload(&folder, &manifest, &pinned_policy()),
        Err(UpdateError::SignatureInvalid { .. })
    ));

    // A weak (all-zero) public key must be rejected by verify_strict.
    let weak = VerificationPolicy::release_with_key(TrustedUpdateKey::from_bytes([0u8; 32]));
    assert!(matches!(
        verify_payload(&folder, &manifest, &weak),
        Err(UpdateError::SignatureInvalid { .. })
    ));

    // Signing the raw render without the domain prefix must not verify.
    let raw_signature = key.sign(manifest.render().as_bytes());
    std::fs::write(
        folder.join(SIGNATURE_FILE_NAME),
        sidecar_text(&raw_signature.to_bytes()),
    )
    .expect("raw-render signature is written");
    assert!(matches!(
        verify_payload(&folder, &manifest, &pinned_policy()),
        Err(UpdateError::SignatureInvalid { .. })
    ));
}

#[test]
fn trusted_key_hex_parsing_and_fingerprints_are_strict() {
    let key = pinned_key();
    assert_eq!(key.to_hex().len(), 64);
    assert_eq!(
        TrustedUpdateKey::from_hex(&key.to_hex()).expect("canonical key parses"),
        key
    );
    assert_eq!(key.fingerprint().len(), 64);
    let error = TrustedUpdateKey::from_hex("00").expect_err("short key is refused");
    assert_eq!(error.category(), ErrorCategory::Verification);
    assert!(error.user_message().contains("trusted update signing key"));
    assert!(matches!(
        TrustedUpdateKey::from_hex(&"g".repeat(64)),
        Err(UpdateError::TrustedKeyInvalid { .. })
    ));
    assert!(matches!(
        TrustedUpdateKey::from_hex(&"A".repeat(64)),
        Err(UpdateError::TrustedKeyInvalid { .. })
    ));
}

#[test]
fn refuses_an_undeclared_extra_file() {
    let folder = payload_folder("verify-extra", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    std::fs::write(folder.join("smuggled.dll"), b"extra").expect("extra file is written");
    match verify_payload(&folder, &manifest, &development()).expect_err("extra file is refused") {
        UpdateError::UnexpectedFile { path } => assert_eq!(path, "smuggled.dll"),
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_a_missing_declared_file() {
    let folder = payload_folder("verify-missing", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    std::fs::rename(folder.join("stet-v2.exe"), folder.join("renamed.exe"))
        .expect("file is renamed");
    let error =
        verify_payload(&folder, &manifest, &development()).expect_err("missing file is refused");
    assert!(
        matches!(
            error,
            UpdateError::MissingFile { .. } | UpdateError::UnexpectedFile { .. }
        ),
        "unexpected refusal: {error:?}"
    );
}

#[test]
fn refuses_a_file_whose_size_or_digest_does_not_match() {
    let folder = payload_folder("verify-tamper", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    std::fs::write(folder.join("stet-v2.exe"), b"tampered bytes").expect("file is tampered");
    match verify_payload(&folder, &manifest, &development()).expect_err("size mismatch is refused")
    {
        UpdateError::FileSizeMismatch {
            path,
            expected,
            actual,
        } => {
            assert_eq!(path, "stet-v2.exe");
            assert_eq!(expected, 6);
            assert_eq!(actual, 14);
        }
        other => panic!("unexpected refusal: {other:?}"),
    }

    // Same length, different bytes: only the digest can catch it.
    let folder = payload_folder("verify-digest", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    std::fs::write(folder.join("stet-v2.exe"), b"binarv").expect("file is tampered");
    match verify_payload(&folder, &manifest, &development())
        .expect_err("digest mismatch is refused")
    {
        UpdateError::DigestMismatch {
            path,
            expected,
            actual,
        } => {
            assert_eq!(path, "stet-v2.exe");
            assert_ne!(expected, actual);
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[cfg(windows)]
#[test]
fn refuses_a_reparse_point_signature_sidecar() {
    let folder = payload_folder(
        "verify-sidecar-reparse",
        "1.2.3",
        &[("stet-v2.exe", b"binary")],
    );
    let manifest = read_manifest(&folder);
    let target = support::scratch("verify-sidecar-reparse-target");
    let target_sidecar = target.join(SIGNATURE_FILE_NAME);
    sign_folder(&target, &manifest, &signing_key(FIXTURE_SEED));
    let link = folder.join(SIGNATURE_FILE_NAME);
    if std::os::windows::fs::symlink_file(&target_sidecar, &link).is_err() {
        let output = std::process::Command::new("cmd")
            .args(["/c", "mklink"])
            .arg(support::cmd_path(&link))
            .arg(support::cmd_path(&target_sidecar))
            .output()
            .expect("mklink runs");
        assert!(
            output.status.success(),
            "reparse fixture creation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    // The target sidecar is valid for this manifest. Following it would verify, so
    // refusal proves the link itself was rejected rather than its bytes. The tree
    // walk may refuse it before the sidecar-specific guard runs.
    match verify_payload(&folder, &manifest, &pinned_policy())
        .expect_err("reparse sidecar is refused")
    {
        UpdateError::ReparsePointInPayload { path } if path == SIGNATURE_FILE_NAME => {}
        UpdateError::SignatureInvalid { rule } if rule.contains("not an ordinary file") => {}
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[cfg(windows)]
#[test]
fn refuses_a_junction_inside_the_payload_tree() {
    let folder = payload_folder("verify-junction", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    let outside = support::scratch("verify-junction-target");
    std::fs::write(outside.join("outside.txt"), b"outside").expect("outside file is written");
    let link = folder.join("linked-assets");
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(support::cmd_path(&link))
        .arg(support::cmd_path(&outside))
        .output()
        .expect("mklink runs");
    assert!(
        status.status.success(),
        "junction creation failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    match verify_payload(&folder, &manifest, &development()).expect_err("junction is refused") {
        UpdateError::ReparsePointInPayload { path } => assert_eq!(path, "linked-assets"),
        other => panic!("unexpected refusal: {other:?}"),
    }
}
