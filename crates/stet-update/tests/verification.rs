//! Payload verification: tree shape, sizes, digests and the honest signature state.

mod support;

use std::path::Path;

use stet_v2_update::UpdateError;
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::verify::{
    SIGNATURE_FILE_NAME, SignatureStatus, VerificationPolicy, verify_payload,
};
use stet_v2_update::version::Version;

/// Write `files` plus a generated manifest into a scratch folder and return it.
fn payload_folder(label: &str, version_text: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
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
fn release_policy_refuses_the_unsigned_state() {
    let folder = payload_folder("verify-release", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    let error = verify_payload(&folder, &manifest, &VerificationPolicy::release())
        .expect_err("release policy refuses unsigned");
    match error {
        UpdateError::SignatureRequired(status) => {
            assert_eq!(status, SignatureStatus::Unsigned);
            assert!(status.describe().contains("no signature artifact"));
        }
        other => panic!("unexpected refusal: {other:?}"),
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
    let error = verify_payload(&folder, &manifest, &VerificationPolicy::release())
        .expect_err("release refuses an unverified signature");
    match error {
        UpdateError::SignatureRequired(SignatureStatus::UnverifiedSignature { .. }) => {}
        other => panic!("unexpected refusal: {other:?}"),
    }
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
fn refuses_a_junction_inside_the_payload_tree() {
    let folder = payload_folder("verify-junction", "1.2.3", &[("stet-v2.exe", b"binary")]);
    let manifest = read_manifest(&folder);
    let outside = support::scratch("verify-junction-target");
    std::fs::write(outside.join("outside.txt"), b"outside").expect("outside file is written");
    let link = folder.join("linked-assets");
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&outside)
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
