//! Stage -> verify -> switch, rollback and interruption behaviour.
//!
//! Each test uses a real install root in cargo's target temp folder. Nothing here
//! deletes a version folder, so the assertions can check that the previous version
//! is still on disk and runnable after every failure path.

mod support;

use std::path::Path;

use ed25519_dalek::{Signer, SigningKey};
use stet_v2_update::extract::extract_archive;
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::pointer::{begin_pointer_entry, read_pointer, write_pointer};
use stet_v2_update::signature::{TrustedUpdateKey, manifest_signing_input};
use stet_v2_update::staging::PointerPartialKind;
use stet_v2_update::verify::SIGNATURE_FILE_NAME;
use stet_v2_update::version::Version;
use stet_v2_update::{
    ErrorCategory, ExtractionPolicy, InstallRoot, OWNER_BLOCKED_RELEASE_STEPS, UpdateError,
    VerificationPolicy,
};

use support::{EntrySpec, build_archive, payload_archive};

#[test]
fn startup_pointer_read_is_bounded_and_preserves_the_record() {
    let root = support::scratch("oversized-current");
    let bytes = format!("stet-update-pointer 1\nversion 1.0.0\n{}", " ".repeat(2048));
    std::fs::write(root.join("current"), &bytes).unwrap();
    assert!(matches!(
        read_pointer(&root),
        Err(UpdateError::PointerCorrupt {
            rule: "pointer exceeds the 1024-byte limit",
            ..
        })
    ));
    assert_eq!(
        std::fs::read_to_string(root.join("current")).unwrap(),
        bytes
    );
}

fn version(text: &str) -> Version {
    Version::parse(text).expect("fixture version parses")
}

fn development() -> VerificationPolicy {
    VerificationPolicy::development_unsigned()
}

fn release() -> VerificationPolicy {
    VerificationPolicy::release()
}

/// Deterministic synthetic signing material for tests only. It is public fixture
/// data, never a production key.
const FIXTURE_SEED: [u8; 32] = [0x42; 32];
const OTHER_SEED: [u8; 32] = [0x24; 32];

fn fixture_signing_key() -> SigningKey {
    SigningKey::from_bytes(&FIXTURE_SEED)
}

fn fixture_trusted_key() -> TrustedUpdateKey {
    TrustedUpdateKey::from_bytes(fixture_signing_key().verifying_key().to_bytes())
}

fn other_trusted_key() -> TrustedUpdateKey {
    TrustedUpdateKey::from_bytes(
        SigningKey::from_bytes(&OTHER_SEED)
            .verifying_key()
            .to_bytes(),
    )
}

fn signed_policy() -> VerificationPolicy {
    VerificationPolicy::release_with_key(fixture_trusted_key())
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

/// A payload whose canonical manifest is signed by the fixture key.
fn signed_payload(label: &str) -> Vec<u8> {
    let files: &[(&str, &[u8])] = &[
        ("stet-v2.exe", label.as_bytes()),
        ("assets/readme.txt", b"assets"),
    ];
    let manifest_text = support::payload_manifest_text(label, files);
    let manifest = PayloadManifest::parse(&manifest_text).expect("signed manifest parses");
    let signature = fixture_signing_key().sign(&manifest_signing_input(&manifest));
    let sidecar = format!(
        "stet-update-ed25519 1\nsignature {}\n",
        encode_hex(&signature.to_bytes())
    );
    let mut entries: Vec<EntrySpec> = files
        .iter()
        .map(|(name, data)| EntrySpec::stored(name, data))
        .collect();
    entries.push(EntrySpec::stored(
        MANIFEST_FILE_NAME,
        manifest_text.as_bytes(),
    ));
    entries.push(EntrySpec::stored(SIGNATURE_FILE_NAME, sidecar.as_bytes()));
    build_archive(&entries)
}

#[test]
fn failed_reverification_revokes_the_previous_report() {
    let root = InstallRoot::new(support::scratch("verify-revoke"));
    let mut staged = root.begin_staging(&version("1.0.0")).expect("stage");
    extract_archive(
        &payload("1.0.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("extract");
    staged.verify(&development()).expect("initial verification");
    assert!(staged.verify(&release()).is_err());
    assert!(
        staged.verification().is_none(),
        "a refused policy must revoke verification"
    );
    assert!(matches!(root.switch(staged), Err(UpdateError::NotVerified)));
    assert_eq!(root.current_version().expect("pointer"), None);
}

#[test]
fn oversized_manifest_is_refused_without_losing_the_current_version() {
    let root = InstallRoot::new(support::scratch("manifest-quota"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("initial install");
    let mut staged = root.begin_staging(&version("2.0.0")).expect("stage");
    let file = std::fs::File::create(staged.payload_dir().join(MANIFEST_FILE_NAME))
        .expect("synthetic sparse manifest");
    file.set_len(stet_v2_update::manifest::MAX_MANIFEST_BYTES + 1)
        .expect("manifest quota fixture");
    // Finish writing the fixture; an active writer is a separate refusal gate.
    drop(file);
    assert!(matches!(
        staged.verify(&development()),
        Err(UpdateError::EntryTooLarge { .. })
    ));
    assert!(staged.verification().is_none());
    assert_eq!(root.current_version().unwrap(), Some(version("1.0.0")));
}

#[test]
fn switch_rechecks_the_verified_payload_before_publishing() {
    let root = InstallRoot::new(support::scratch("switch-tamper"));
    let mut staged = root.begin_staging(&version("1.0.0")).expect("stage");
    extract_archive(
        &payload("1.0.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("extract");
    staged.verify(&development()).expect("initial verification");
    std::fs::write(staged.payload_dir().join("stet-v2.exe"), b"wrong").expect("tamper fixture");
    assert!(
        root.switch(staged).is_err(),
        "changed bytes must not be published"
    );
    assert_eq!(root.current_version().expect("pointer"), None);
}

#[test]
fn switch_refuses_a_stage_owned_by_another_install_root() {
    let source = InstallRoot::new(support::scratch("stage-owner"));
    let destination = InstallRoot::new(support::scratch("stage-other"));
    destination.prepare().expect("prepare destination");
    let mut staged = source.begin_staging(&version("1.0.0")).expect("stage");
    extract_archive(
        &payload("1.0.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("extract");
    staged.verify(&development()).expect("verify");
    assert!(
        destination.switch(staged).is_err(),
        "a stage belongs to its original root"
    );
    assert_eq!(destination.current_version().expect("pointer"), None);
}

#[test]
fn switch_rechecks_upgrade_after_another_update_has_switched() {
    let root = InstallRoot::new(support::scratch("switch-newer"));
    let mut older = root.begin_staging(&version("1.0.0")).expect("stage");
    extract_archive(
        &payload("1.0.0"),
        older.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("extract");
    older.verify(&development()).expect("initial verification");
    root.install_archive(
        &payload("2.0.0"),
        &version("2.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("install newer");
    assert!(matches!(
        root.switch(older),
        Err(UpdateError::NotAnUpgrade { .. })
    ));
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("2.0.0"))
    );
}

/// A payload with one runnable marker file, so "still runnable" is checkable.
fn payload(label: &str) -> Vec<u8> {
    payload_archive(
        label,
        &[
            ("stet-v2.exe", label.as_bytes()),
            ("assets/readme.txt", b"assets"),
        ],
    )
}

fn installed_marker(root: &InstallRoot, label: &str) -> String {
    std::fs::read_to_string(root.version_dir(&version(label)).join("stet-v2.exe"))
        .expect("installed marker is readable")
}

#[test]
fn shortcut_launch_follows_updates_and_rollback() {
    let root = InstallRoot::new(support::scratch("launch-pointer"));
    assert!(matches!(
        root.launch_target(),
        Err(UpdateError::NoCurrentVersion)
    ));
    for label in ["1.0.0", "2.0.0"] {
        root.install_archive(
            &payload_archive(label, &[("stet-v2-desktop.exe", label.as_bytes())]),
            &version(label),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect("install fixture");
        assert_eq!(
            root.launch_target().expect("launch target"),
            root.version_dir(&version(label))
                .join("stet-v2-desktop.exe")
        );
    }
    root.rollback_to_previous_with_policy(&development())
        .expect("rollback");
    assert_eq!(
        root.launch_target().expect("launch target"),
        root.version_dir(&version("1.0.0"))
            .join("stet-v2-desktop.exe")
    );
}

#[cfg(windows)]
#[test]
fn update_layout_refuses_junction_directories_before_writing_payloads() {
    for child in ["versions", "staging"] {
        let root = InstallRoot::new(support::scratch("layout-junction"));
        let outside = support::scratch("layout-junction-outside");
        let output = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(support::cmd_path(&root.root().join(child)))
            .arg(support::cmd_path(&outside))
            .output()
            .expect("junction fixture");
        assert!(
            output.status.success(),
            "junction fixture: {:?}",
            output.stderr
        );
        assert!(
            root.install_archive(
                &payload("1.0.0"),
                &version("1.0.0"),
                &ExtractionPolicy::default(),
                &development()
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read_dir(&outside).expect("outside folder").count(),
            0
        );
        assert!(!root.root().join("current").exists());
    }
}

#[cfg(windows)]
#[test]
fn switching_refuses_layout_ancestors_redirected_after_verification() {
    for child in ["staging", "versions"] {
        let root = InstallRoot::new(support::scratch("switch-layout-redirect"));
        let mut staged = root.begin_staging(&version("1.0.0")).expect("stage");
        extract_archive(
            &payload("1.0.0"),
            staged.payload_dir(),
            &ExtractionPolicy::default(),
        )
        .expect("extract");
        staged
            .verify(&development())
            .expect("verify before redirection");
        let original = root.root().join(child);
        let retained = support::scratch("switch-layout-retained").join(child);
        std::fs::rename(&original, &retained).expect("retain original fixture directory");
        let output = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(support::cmd_path(&original))
            .arg(support::cmd_path(&retained))
            .output()
            .expect("junction fixture");
        assert!(
            output.status.success(),
            "junction fixture: {:?}",
            output.stderr
        );
        assert!(
            root.switch(staged).is_err(),
            "redirected {child} must be refused"
        );
        assert!(!root.root().join("current").exists());
        assert!(retained.is_dir());
        assert!(!root.version_dir(&version("1.0.0")).exists());
    }
}

#[test]
fn rollback_refuses_a_corrupted_previous_payload_and_keeps_current() {
    let root = InstallRoot::new(support::scratch("rollback-corrupt"));
    for label in ["1.0.0", "2.0.0"] {
        root.install_archive(
            &payload(label),
            &version(label),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect("install");
    }
    std::fs::write(
        root.version_dir(&version("1.0.0")).join("stet-v2.exe"),
        b"wrong",
    )
    .expect("corrupt old payload");
    assert!(
        root.rollback_to_previous_with_policy(&development())
            .is_err(),
        "rollback must verify retained bytes"
    );
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("2.0.0"))
    );
}

#[cfg(windows)]
#[test]
fn rollback_refuses_redirected_previous_version_or_versions_directory() {
    for redirect_versions in [false, true] {
        let root = InstallRoot::new(support::scratch("rollback-junction"));
        for label in ["1.0.0", "2.0.0"] {
            root.install_archive(
                &payload(label),
                &version(label),
                &ExtractionPolicy::default(),
                &development(),
            )
            .expect("install");
        }
        let redirected = if redirect_versions {
            root.versions_dir()
        } else {
            root.version_dir(&version("1.0.0"))
        };
        let outside = support::scratch("rollback-junction-outside").join("retained");
        std::fs::rename(&redirected, &outside).expect("retain fixture outside install tree");
        let output = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(support::cmd_path(&redirected))
            .arg(support::cmd_path(&outside))
            .output()
            .expect("junction fixture");
        assert!(
            output.status.success(),
            "junction fixture: {:?}",
            output.stderr
        );
        assert!(
            root.rollback_to_previous_with_policy(&development())
                .is_err(),
            "redirected payload must not be selected"
        );
        assert_eq!(
            root.current_version().expect("pointer"),
            Some(version("2.0.0"))
        );
        assert!(outside.is_dir(), "the original payload remains retained");
    }
}

#[test]
fn first_install_writes_the_version_folder_and_pointer() {
    let root = InstallRoot::new(support::scratch("install-first"));
    let outcome = root
        .install_archive(
            &payload("1.0.0"),
            &version("1.0.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect("first install succeeds");
    assert_eq!(outcome.installed, version("1.0.0"));
    assert_eq!(outcome.previous, None);
    assert!(!outcome.kept_previous());
    assert_eq!(
        root.current_version().expect("pointer reads"),
        Some(version("1.0.0"))
    );
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
    assert_eq!(
        read_pointer(root.root()).expect("pointer reads"),
        Some(version("1.0.0"))
    );
}

#[test]
fn update_keeps_the_previous_version_runnable() {
    let root = InstallRoot::new(support::scratch("install-update"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let outcome = root
        .install_archive(
            &payload("1.1.0"),
            &version("1.1.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect("update succeeds");
    assert_eq!(outcome.installed, version("1.1.0"));
    assert_eq!(outcome.previous, Some(version("1.0.0")));
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("1.1.0"))
    );
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
    assert_eq!(installed_marker(&root, "1.1.0"), "1.1.0");
    assert_eq!(
        root.installed_versions().expect("versions list"),
        vec![version("1.0.0"), version("1.1.0")]
    );
}

#[test]
fn rollback_returns_to_the_previous_version_and_keeps_both() {
    let root = InstallRoot::new(support::scratch("rollback"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    root.install_archive(
        &payload("2.0.0"),
        &version("2.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("update succeeds");
    let outcome = root
        .rollback_to_previous_with_policy(&development())
        .expect("rollback succeeds");
    assert_eq!(outcome.installed, version("1.0.0"));
    assert_eq!(outcome.previous, Some(version("2.0.0")));
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("1.0.0"))
    );
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
    assert_eq!(installed_marker(&root, "2.0.0"), "2.0.0");
}

#[test]
fn rollback_without_a_previous_version_is_a_typed_error() {
    let root = InstallRoot::new(support::scratch("rollback-none"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let error = root
        .rollback_to_previous_with_policy(&development())
        .expect_err("no earlier version");
    assert!(matches!(error, UpdateError::NoPreviousVersion));
    let empty_root = InstallRoot::new(support::scratch("rollback-empty"));
    let error = empty_root
        .rollback_to_previous_with_policy(&development())
        .expect_err("no installed version");
    assert!(matches!(error, UpdateError::NoCurrentVersion));
}

#[test]
fn signed_rollback_verifies_the_retained_payload_under_the_pinned_key() {
    let root = InstallRoot::new(support::scratch("rollback-signed"));
    for label in ["1.0.0", "2.0.0"] {
        root.install_archive(
            &signed_payload(label),
            &version(label),
            &ExtractionPolicy::default(),
            &signed_policy(),
        )
        .expect("signed version installs");
    }
    let outcome = root
        .rollback_to_previous_with_policy(&signed_policy())
        .expect("signed rollback succeeds");
    assert_eq!(outcome.installed, version("1.0.0"));
    assert_eq!(outcome.previous, Some(version("2.0.0")));
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("1.0.0"))
    );
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
    assert_eq!(installed_marker(&root, "2.0.0"), "2.0.0");
}

#[test]
fn default_rollback_uses_the_compile_time_release_policy() {
    let root = InstallRoot::new(support::scratch("rollback-default-policy"));
    for label in ["1.0.0", "2.0.0"] {
        root.install_archive(
            &payload(label),
            &version(label),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect("development version installs");
    }
    let result = root.rollback_to_previous();
    if compile_time_release_key().is_some() {
        match result {
            Err(UpdateError::SignatureRequired(stet_v2_update::SignatureStatus::Unsigned)) => {}
            other => panic!("pinned default rollback must require a signature: {other:?}"),
        }
    } else {
        match result {
            Err(UpdateError::TrustAnchorUnavailable { reason }) => {
                assert!(
                    reason.contains("STET_UPDATE_PUBLIC_KEY_HEX"),
                    "unexpected reason: {reason}"
                );
            }
            other => panic!("unconfigured default rollback must fail closed: {other:?}"),
        }
    }
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("2.0.0"))
    );
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
    assert_eq!(installed_marker(&root, "2.0.0"), "2.0.0");
}

#[test]
fn rollback_refuses_tampered_bytes_with_a_forged_manifest_and_keeps_current() {
    let root = InstallRoot::new(support::scratch("rollback-forged"));
    for label in ["1.0.0", "2.0.0"] {
        root.install_archive(
            &signed_payload(label),
            &version(label),
            &ExtractionPolicy::default(),
            &signed_policy(),
        )
        .expect("signed version installs");
    }
    let previous = root.version_dir(&version("1.0.0"));
    std::fs::write(previous.join("stet-v2.exe"), b"tampered previous")
        .expect("retained payload is tampered");
    let forged = payload_manifest_for(
        "1.0.0",
        &[
            ("stet-v2.exe", b"tampered previous"),
            ("assets/readme.txt", b"assets"),
        ],
    );
    std::fs::write(previous.join(MANIFEST_FILE_NAME), forged)
        .expect("retained manifest is rewritten");

    // Sizes and digests now match the tampered bytes; only the signature over the
    // original canonical manifest can refuse this rollback.
    match root
        .rollback_to_previous_with_policy(&signed_policy())
        .expect_err("forged rollback is refused")
    {
        UpdateError::SignatureInvalid { .. } => {}
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("2.0.0"))
    );
    assert_eq!(installed_marker(&root, "2.0.0"), "2.0.0");
    assert_eq!(
        std::fs::read_to_string(previous.join("stet-v2.exe")).expect("tampered bytes remain"),
        "tampered previous"
    );
}

#[test]
fn rollback_refuses_a_wrong_key_or_missing_signature_and_keeps_current() {
    let root = InstallRoot::new(support::scratch("rollback-key-refusal"));
    for label in ["1.0.0", "2.0.0"] {
        root.install_archive(
            &signed_payload(label),
            &version(label),
            &ExtractionPolicy::default(),
            &signed_policy(),
        )
        .expect("signed version installs");
    }
    let wrong = VerificationPolicy::release_with_key(other_trusted_key());
    match root
        .rollback_to_previous_with_policy(&wrong)
        .expect_err("wrong key is refused")
    {
        UpdateError::SignatureInvalid { .. } => {}
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("2.0.0"))
    );
    // The refused rollback retains its exclusive pointer transaction entry.
    let retained = root.root().join("current.new");
    assert!(retained.is_file());
    std::fs::rename(
        &retained,
        root.root().join("retained-wrong-key-current.new"),
    )
    .expect("retained pointer entry is moved aside, not deleted");

    // Retain the signature outside the version folder rather than deleting it.
    let sidecar = root
        .version_dir(&version("1.0.0"))
        .join(SIGNATURE_FILE_NAME);
    std::fs::rename(&sidecar, root.root().join("retained-1.0.0-signature.txt"))
        .expect("sidecar is moved out of the payload");
    match root
        .rollback_to_previous_with_policy(&signed_policy())
        .expect_err("missing signature is refused")
    {
        UpdateError::SignatureRequired(stet_v2_update::SignatureStatus::Unsigned) => {}
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("2.0.0"))
    );
    let retained = root.root().join("current.new");
    assert!(
        retained.is_file(),
        "missing-signature refusal retains its entry"
    );
    std::fs::rename(
        &retained,
        root.root().join("retained-missing-signature-current.new"),
    )
    .expect("retained pointer entry is moved aside, not deleted");
    assert_eq!(installed_marker(&root, "2.0.0"), "2.0.0");
}

#[test]
fn downgrade_is_refused_and_the_pointer_does_not_move() {
    let root = InstallRoot::new(support::scratch("downgrade"));
    root.install_archive(
        &payload("2.0.0"),
        &version("2.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let error = root
        .install_archive(
            &payload("1.5.0"),
            &version("1.5.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect_err("downgrade is refused");
    match error {
        UpdateError::NotAnUpgrade { current, candidate } => {
            assert_eq!(current, "2.0.0");
            assert_eq!(candidate, "1.5.0");
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("2.0.0"))
    );
    assert!(!root.version_dir(&version("1.5.0")).exists());
    // The refused update's staging folder is reported, never silently deleted.
    let recovery = root.recover().expect("recovery report");
    assert_eq!(recovery.current, Some(version("2.0.0")));
    assert_eq!(recovery.interrupted_staging.len(), 1);
    assert!(recovery.interrupted_staging[0].starts_with("1.5.0-"));
}

#[test]
fn a_digest_mismatch_is_refused_before_the_switch() {
    let root = InstallRoot::new(support::scratch("digest"));
    // The manifest is honest about the original bytes; the archive carries tampered
    // bytes of the same length, so only the digest can catch it.
    let manifest = payload_manifest_for("1.0.0", &[("stet-v2.exe", b"expected")]);
    let archive = build_archive(&[
        EntrySpec::stored("stet-v2.exe", b"tampered"),
        EntrySpec::stored(MANIFEST_FILE_NAME, manifest.as_bytes()),
    ]);
    let error = root
        .install_archive(
            &archive,
            &version("1.0.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect_err("digest mismatch is refused");
    match error {
        UpdateError::DigestMismatch { path, .. } => assert_eq!(path, "stet-v2.exe"),
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert_eq!(root.current_version().expect("pointer"), None);
    assert!(root.installed_versions().expect("versions").is_empty());
}

#[test]
fn default_release_policy_refuses_an_unsigned_payload_according_to_its_pin() {
    let root = InstallRoot::new(support::scratch("unsigned-release"));
    let error = root
        .install_archive(
            &payload("1.0.0"),
            &version("1.0.0"),
            &ExtractionPolicy::default(),
            &release(),
        )
        .expect_err("release policy refuses an unsigned payload");
    if compile_time_release_key().is_some() {
        match error {
            UpdateError::SignatureRequired(stet_v2_update::SignatureStatus::Unsigned) => {}
            other => panic!("pinned release must require a signature: {other:?}"),
        }
    } else {
        match error {
            UpdateError::TrustAnchorUnavailable { reason } => {
                assert!(
                    reason.contains("STET_UPDATE_PUBLIC_KEY_HEX"),
                    "unexpected reason: {reason}"
                );
            }
            other => panic!("unconfigured release must fail closed: {other:?}"),
        }
    }
    assert_eq!(root.current_version().expect("pointer"), None);
    assert!(root.installed_versions().expect("versions").is_empty());
}

#[test]
fn a_pinned_key_refuses_an_unsigned_payload_without_falling_back() {
    let root = InstallRoot::new(support::scratch("unsigned-pinned-release"));
    let error = root
        .install_archive(
            &payload("1.0.0"),
            &version("1.0.0"),
            &ExtractionPolicy::default(),
            &signed_policy(),
        )
        .expect_err("pinned key refuses unsigned");
    match error {
        UpdateError::SignatureRequired(status) => {
            assert_eq!(status, stet_v2_update::SignatureStatus::Unsigned);
            assert!(!status.is_signed());
            assert!(status.describe().contains("no signature artifact"));
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert_eq!(root.current_version().expect("pointer"), None);
    assert!(root.installed_versions().expect("versions").is_empty());
}

#[test]
fn a_signed_payload_stages_verifies_and_switches_under_the_pinned_key() {
    let root = InstallRoot::new(support::scratch("signed-switch"));
    let mut staged = root
        .begin_staging(&version("1.0.0"))
        .expect("staging starts");
    extract_archive(
        &signed_payload("1.0.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("signed payload extracts");
    let report = staged
        .verify(&signed_policy())
        .expect("signed payload verifies");
    assert!(report.signature.is_signed());
    assert_eq!(report.signature.algorithm(), Some("Ed25519"));
    assert_eq!(
        report.signature.key_fingerprint(),
        Some(fixture_trusted_key().fingerprint().as_str())
    );
    assert!(!report.unsigned_accepted_for_development);
    let outcome = root.switch(staged).expect("signed update switches");
    assert_eq!(outcome.installed, version("1.0.0"));
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("1.0.0"))
    );
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
}

#[test]
fn tampering_between_verify_and_switch_refuses_and_keeps_the_current_version() {
    for tamper in ["payload", "manifest", "signature"] {
        let root = InstallRoot::new(support::scratch("signed-switch-tamper"));
        root.install_archive(
            &payload("1.0.0"),
            &version("1.0.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect("older version installs");
        let mut staged = root
            .begin_staging(&version("2.0.0"))
            .expect("staging starts");
        extract_archive(
            &signed_payload("2.0.0"),
            staged.payload_dir(),
            &ExtractionPolicy::default(),
        )
        .expect("signed payload extracts");
        staged
            .verify(&signed_policy())
            .expect("signed payload initially verifies");
        match tamper {
            "payload" => std::fs::write(
                staged.payload_dir().join("stet-v2.exe"),
                b"tampered after verification",
            )
            .expect("payload is tampered"),
            "manifest" => {
                let manifest_path = staged.payload_dir().join(MANIFEST_FILE_NAME);
                let text = std::fs::read_to_string(&manifest_path).expect("manifest reads");
                std::fs::write(
                    &manifest_path,
                    text.replacen("version 2.0.0", "version 2.0.1", 1),
                )
                .expect("manifest is tampered");
            }
            "signature" => {
                let sidecar_path = staged.payload_dir().join(SIGNATURE_FILE_NAME);
                let mut sidecar = std::fs::read(&sidecar_path).expect("sidecar reads");
                let start = b"stet-update-ed25519 1\nsignature ".len();
                sidecar[start] = if sidecar[start] == b'0' { b'1' } else { b'0' };
                std::fs::write(&sidecar_path, sidecar).expect("signature is tampered");
            }
            _ => unreachable!(),
        }
        let error = root
            .switch(staged)
            .expect_err("tampered signed update is refused");
        assert_eq!(error.category(), ErrorCategory::Verification, "{tamper}");
        assert_eq!(
            root.current_version().expect("pointer"),
            Some(version("1.0.0"))
        );
        assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
        assert!(!root.version_dir(&version("2.0.0")).exists());
    }
}

#[test]
fn development_policy_records_the_unsigned_state_in_the_report() {
    let root = InstallRoot::new(support::scratch("unsigned-development"));
    let mut staged = root
        .begin_staging(&version("1.0.0"))
        .expect("staging starts");
    extract_archive(
        &payload("1.0.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("payload extracts");
    let report = staged
        .verify(&development())
        .expect("development verification passes");
    assert_eq!(report.version, version("1.0.0"));
    assert_eq!(report.file_count, 2); // the manifest itself is covered by the archive digest
    assert_eq!(report.signature, stet_v2_update::SignatureStatus::Unsigned);
    assert!(report.unsigned_accepted_for_development);
    assert!(!report.signature.is_signed());
    assert!(staged.verification().is_some());
    assert!(root.switch(staged).is_ok());
}

#[test]
fn an_unverified_staged_update_cannot_be_switched() {
    let root = InstallRoot::new(support::scratch("switch-unverified"));
    let staged = root
        .begin_staging(&version("1.0.0"))
        .expect("staging starts");
    let error = root
        .switch(staged)
        .expect_err("unverified switch is refused");
    assert!(matches!(error, UpdateError::NotVerified));
    assert_eq!(root.current_version().expect("pointer"), None);
}

#[test]
fn an_interrupted_extraction_leaves_the_old_version_current() {
    let root = InstallRoot::new(support::scratch("interrupt-extract"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let error = root
        .install_archive(
            b"truncated garbage",
            &version("1.1.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect_err("garbage archive is refused");
    assert_eq!(error.category(), ErrorCategory::Archive);
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("1.0.0"))
    );
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
    let recovery = root.recover().expect("recovery report");
    assert_eq!(recovery.current, Some(version("1.0.0")));
    assert!(recovery.current_directory_present);
    assert!(recovery.unreferenced_versions.is_empty());
    assert!(recovery.pointer_partial.is_none());
    assert_eq!(recovery.interrupted_staging.len(), 1);
}

#[test]
fn recovery_reports_a_retained_pointer_partial_without_changing_anything() {
    let root = InstallRoot::new(support::scratch("recover-pointer-partial"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let current_before = std::fs::read(root.root().join("current")).expect("current bytes");
    let evidence = b"stet-update-pointer 1\nversion 1.1.0\n";
    let partial_path = root.root().join("current.new");
    std::fs::write(&partial_path, evidence).expect("fixture partial");

    let recovery = root.recover().expect("recovery report");
    let partial = recovery
        .pointer_partial
        .as_ref()
        .expect("retained partial is reported");
    assert_eq!(partial.path, partial_path);
    assert_eq!(partial.kind, PointerPartialKind::OrdinaryFile);
    assert_eq!(partial.bytes, Some(evidence.len() as u64));
    assert_eq!(recovery.current, Some(version("1.0.0")));
    assert!(recovery.current_directory_present);
    assert!(recovery.unreferenced_versions.is_empty());
    // The report changed nothing: the retained entry, the pointer and the
    // installed folder still hold exactly their prior bytes/entries.
    assert_eq!(std::fs::read(&partial_path).unwrap(), evidence);
    assert_eq!(
        std::fs::read(root.root().join("current")).unwrap(),
        current_before
    );
    assert_eq!(root.current_version().unwrap(), Some(version("1.0.0")));
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
}

#[cfg(windows)]
#[test]
fn recovery_reports_a_dangling_pointer_partial_link() {
    let root = InstallRoot::new(support::scratch("recover-pointer-dangling"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let missing = root.root().join("never-created-pointer-target");
    std::os::windows::fs::symlink_file(&missing, root.root().join("current.new"))
        .expect("symlink fixture must execute on the qualification host");

    let recovery = root.recover().expect("recovery report");
    let partial = recovery
        .pointer_partial
        .as_ref()
        .expect("dangling partial is still reported");
    assert_eq!(partial.kind, PointerPartialKind::LinkOrReparsePoint);
    assert_eq!(partial.bytes, None);
    assert!(
        std::fs::symlink_metadata(root.root().join("current.new"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!missing.exists(), "the link target was not created");
    assert_eq!(recovery.current, Some(version("1.0.0")));
    assert_eq!(root.current_version().unwrap(), Some(version("1.0.0")));
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
}

#[test]
fn a_crash_between_rename_and_pointer_is_reported_and_nothing_is_deleted() {
    let root = InstallRoot::new(support::scratch("interrupt-switch"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let mut staged = root
        .begin_staging(&version("1.1.0"))
        .expect("staging starts");
    extract_archive(
        &payload("1.1.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("payload extracts");
    staged.verify(&development()).expect("verification passes");
    // Simulate a crash after the rename but before the pointer write.
    std::fs::rename(staged.payload_dir(), root.version_dir(&version("1.1.0")))
        .expect("rename simulates the crash window");

    let recovery = root.recover().expect("recovery report");
    assert_eq!(recovery.current, Some(version("1.0.0")));
    assert!(recovery.current_directory_present);
    assert_eq!(recovery.unreferenced_versions, vec![version("1.1.0")]);
    assert!(recovery.interrupted_staging.is_empty());
    // Both versions are still on disk: the interrupted install deleted nothing.
    assert_eq!(installed_marker(&root, "1.0.0"), "1.0.0");
    assert_eq!(installed_marker(&root, "1.1.0"), "1.1.0");
}

#[test]
fn a_blocked_pointer_entry_retains_the_staged_candidate() {
    let root = InstallRoot::new(support::scratch("pointer-failure"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let mut staged = root
        .begin_staging(&version("1.1.0"))
        .expect("staging starts");
    extract_archive(
        &payload("1.1.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("payload extracts");
    staged.verify(&development()).expect("verification passes");
    let staging_path = staged.payload_dir().to_path_buf();
    // Block the pointer's temporary file: a directory cannot be created as a file.
    std::fs::create_dir(root.root().join("current.new")).expect("blocker directory is created");

    let error = root.switch(staged).expect_err("pointer write fails");
    assert!(
        matches!(
            error.category(),
            ErrorCategory::Permission | ErrorCategory::Path
        ),
        "unexpected category: {:?}",
        error.category()
    );
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("1.0.0"))
    );
    assert!(!root.version_dir(&version("1.1.0")).exists());
    assert!(
        staging_path.is_dir(),
        "the candidate is retained in staging because no move occurred"
    );
    assert!(root.root().join("current.new").is_dir());
}

#[test]
fn an_existing_version_folder_is_never_replaced() {
    let root = InstallRoot::new(support::scratch("version-exists"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    // An orphaned folder for a newer version, as a previous interrupted install
    // could leave behind.
    let orphan = root.version_dir(&version("2.0.0"));
    std::fs::create_dir_all(&orphan).expect("orphan folder is created");
    std::fs::write(orphan.join("stet-v2.exe"), b"orphan bytes").expect("orphan marker is written");

    let error = root
        .install_archive(
            &payload("2.0.0"),
            &version("2.0.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect_err("existing version folder is refused");
    match error {
        UpdateError::VersionAlreadyInstalled { version: text } => assert_eq!(text, "2.0.0"),
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert_eq!(
        std::fs::read_to_string(orphan.join("stet-v2.exe")).expect("orphan marker survives"),
        "orphan bytes"
    );
    assert_eq!(
        root.current_version().expect("pointer"),
        Some(version("1.0.0"))
    );
}

#[test]
fn a_corrupt_pointer_is_refused_rather_than_guessed() {
    let root = InstallRoot::new(support::scratch("pointer-corrupt"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    std::fs::write(root.root().join("current"), b"not a pointer\n")
        .expect("pointer is overwritten with garbage");
    let error = root
        .current_version()
        .expect_err("corrupt pointer is refused");
    match error {
        UpdateError::PointerCorrupt { rule, .. } => {
            assert_eq!(rule, "pointer header is missing or from another version");
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert!(root.recover().is_err(), "recovery refuses to guess either");
}

#[test]
fn recovery_reports_a_pointer_with_no_folder() {
    let root = InstallRoot::new(support::scratch("pointer-missing-folder"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let current = root.version_dir(&version("1.0.0"));
    std::fs::rename(&current, root.versions_dir().join("1.0.0-moved"))
        .expect("version folder is moved, not deleted");
    let recovery = root.recover().expect("recovery report");
    assert_eq!(recovery.current, Some(version("1.0.0")));
    assert!(!recovery.current_directory_present);
    assert!(root.versions_dir().join("1.0.0-moved").is_dir());
}

#[test]
fn permission_disk_space_and_path_failures_have_typed_categories() {
    use std::io;
    let path = Path::new("C:/installed/StetV2");

    let denied = UpdateError::from_io("create a folder", path, io::Error::from_raw_os_error(5));
    assert_eq!(denied.category(), ErrorCategory::Permission);
    assert!(denied.user_message().contains("not allowed to write"));

    let full = UpdateError::from_io("write the payload", path, io::Error::from_raw_os_error(112));
    assert_eq!(full.category(), ErrorCategory::DiskSpace);
    assert!(full.user_message().contains("not enough free disk space"));

    let quota = UpdateError::from_io("write the payload", path, io::Error::from_raw_os_error(129));
    assert_eq!(quota.category(), ErrorCategory::DiskSpace);

    let missing = UpdateError::from_io("read a file", path, io::Error::from_raw_os_error(3));
    assert_eq!(missing.category(), ErrorCategory::Path);
    assert!(missing.user_message().contains("could not use"));

    // A genuine operating-system failure through the real API.
    let blocker_root = support::scratch("path-blocker");
    let blocker = blocker_root.join("blocker");
    std::fs::write(&blocker, b"a file, not a folder").expect("blocker file is written");
    let root = InstallRoot::new(blocker.join("install"));
    let error = root
        .begin_staging(&version("1.0.0"))
        .expect_err("a file blocks the folder");
    assert_eq!(error.category(), ErrorCategory::Path);
    assert!(std::error::Error::source(&error).is_some() || error.to_string().contains("install"));
}

#[test]
fn the_owner_blocked_release_steps_are_recorded_and_never_claimed() {
    assert_eq!(OWNER_BLOCKED_RELEASE_STEPS.len(), 4);
    assert!(OWNER_BLOCKED_RELEASE_STEPS[0].contains("Authenticode-sign"));
    assert!(OWNER_BLOCKED_RELEASE_STEPS[2].contains("clean Windows 10/11 x64"));
    assert!(!stet_v2_update::SignatureStatus::Unsigned.is_signed());
    assert!(
        !stet_v2_update::SignatureStatus::UnverifiedSignature {
            artifact: SIGNATURE_FILE_NAME.to_owned()
        }
        .is_signed()
    );
}

fn payload_manifest_for(version_text: &str, files: &[(&str, &[u8])]) -> String {
    support::payload_manifest_text(version_text, files)
}

#[cfg(windows)]
#[test]
fn a_post_move_pointer_failure_retains_the_candidate_and_pointer_entry() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = InstallRoot::new(support::scratch("post-move-pointer-failure"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let mut staged = root
        .begin_staging(&version("1.1.0"))
        .expect("staging starts");
    extract_archive(
        &payload("1.1.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("payload extracts");
    staged.verify(&development()).expect("verification passes");
    let staging_path = staged.payload_dir().to_path_buf();
    let current_before = std::fs::read(root.root().join("current")).unwrap();
    // Hold the current pointer so the final rename cannot replace it.
    let reader = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(root.root().join("current"))
        .unwrap();
    let error = root.switch(staged).expect_err("pointer publication fails");
    assert_eq!(error.category(), ErrorCategory::Permission, "{error:?}");
    assert_eq!(root.current_version().unwrap(), Some(version("1.0.0")));
    assert_eq!(
        std::fs::read(root.root().join("current")).unwrap(),
        current_before
    );
    assert!(
        !staging_path.exists(),
        "the candidate stays at its published name"
    );
    assert!(root.version_dir(&version("1.1.0")).is_dir());
    assert!(root.root().join("current.new").is_file());
    let recovery = root.recover().expect("recovery report");
    assert_eq!(recovery.current, Some(version("1.0.0")));
    assert_eq!(recovery.unreferenced_versions, vec![version("1.1.0")]);
    assert!(recovery.pointer_partial.is_some());
    drop(reader);
    // The retained exclusive entry still blocks a later unconditional write.
    assert!(matches!(
        write_pointer(root.root(), &version("2.0.0")),
        Err(UpdateError::PointerPartialExists { .. })
    ));
}

#[test]
fn pointer_transactions_are_exclusive_and_serialize_publication() {
    let root = support::scratch("pointer-transactions");
    write_pointer(&root, &version("1.0.0")).unwrap();
    let first = begin_pointer_entry(&root).expect("first transaction owns current.new");
    assert!(matches!(
        begin_pointer_entry(&root),
        Err(UpdateError::PointerPartialExists { .. })
    ));
    assert!(matches!(
        write_pointer(&root, &version("2.0.0")),
        Err(UpdateError::PointerPartialExists { .. })
    ));
    first
        .commit(&version("1.5.0"))
        .expect("first transaction commits");
    assert_eq!(read_pointer(&root).unwrap(), Some(version("1.5.0")));
    write_pointer(&root, &version("2.0.0")).expect("entry is free after commit");
    assert_eq!(read_pointer(&root).unwrap(), Some(version("2.0.0")));
}

#[test]
fn an_empty_version_folder_is_never_replaced() {
    let root = InstallRoot::new(support::scratch("empty-version-exists"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let orphan = root.version_dir(&version("2.0.0"));
    std::fs::create_dir(&orphan).expect("empty orphan folder");
    let error = root
        .install_archive(
            &payload("2.0.0"),
            &version("2.0.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect_err("empty existing folder is refused");
    assert!(matches!(error, UpdateError::VersionAlreadyInstalled { .. }));
    assert!(orphan.is_dir());
    assert!(std::fs::read_dir(&orphan).unwrap().next().is_none());
    assert_eq!(root.current_version().unwrap(), Some(version("1.0.0")));
}

#[test]
fn a_concurrent_newer_pointer_refuses_a_stale_candidate_before_begin() {
    let root = InstallRoot::new(support::scratch("stale-candidate"));
    root.install_archive(
        &payload("1.0.0"),
        &version("1.0.0"),
        &ExtractionPolicy::default(),
        &development(),
    )
    .expect("first install succeeds");
    let mut staged = root
        .begin_staging(&version("1.5.0"))
        .expect("staging starts");
    extract_archive(
        &payload("1.5.0"),
        staged.payload_dir(),
        &ExtractionPolicy::default(),
    )
    .expect("payload extracts");
    staged
        .verify(&development())
        .expect("advisory verification");
    // Simulate another updater moving current after our advisory verification.
    write_pointer(root.root(), &version("2.0.0")).expect("concurrent pointer");
    let error = root.switch(staged).expect_err("stale candidate is refused");
    assert!(
        matches!(error, UpdateError::NotAnUpgrade { .. }),
        "{error:?}"
    );
    assert_eq!(root.current_version().unwrap(), Some(version("2.0.0")));
}

#[test]
fn an_unavailable_rollback_does_not_block_the_next_update() {
    for has_current in [false, true] {
        let root = InstallRoot::new(support::scratch("rollback-no-op"));
        root.prepare().unwrap();
        if has_current {
            root.install_archive(
                &payload("1.0.0"),
                &version("1.0.0"),
                &ExtractionPolicy::default(),
                &development(),
            )
            .unwrap();
        }
        let error = root
            .rollback_to_previous_with_policy(&development())
            .unwrap_err();
        assert!(
            matches!(
                error,
                UpdateError::NoCurrentVersion | UpdateError::NoPreviousVersion
            ),
            "{error:?}"
        );
        assert!(
            !root.root().join("current.new").exists(),
            "a rollback with no target must not leave a transaction that blocks future updates"
        );
        root.install_archive(
            &payload("1.1.0"),
            &version("1.1.0"),
            &ExtractionPolicy::default(),
            &development(),
        )
        .expect("a normal update still succeeds after an unavailable rollback");
        assert_eq!(root.current_version().unwrap(), Some(version("1.1.0")));
    }
}
