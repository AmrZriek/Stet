//! Stage -> verify -> switch, rollback and interruption behaviour.
//!
//! Each test uses a real install root in cargo's target temp folder. Nothing here
//! deletes a version folder, so the assertions can check that the previous version
//! is still on disk and runnable after every failure path.

mod support;

use std::path::Path;

use stet_v2_update::extract::extract_archive;
use stet_v2_update::manifest::MANIFEST_FILE_NAME;
use stet_v2_update::pointer::read_pointer;
use stet_v2_update::version::Version;
use stet_v2_update::{
    ErrorCategory, ExtractionPolicy, InstallRoot, OWNER_BLOCKED_RELEASE_STEPS, UpdateError,
    VerificationPolicy,
};

use support::{EntrySpec, build_archive, payload_archive};

fn version(text: &str) -> Version {
    Version::parse(text).expect("fixture version parses")
}

fn development() -> VerificationPolicy {
    VerificationPolicy::development_unsigned()
}

fn release() -> VerificationPolicy {
    VerificationPolicy::release()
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
    root.rollback_to_previous().expect("rollback");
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
            .arg(root.root().join(child))
            .arg(&outside)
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
            .arg(&original)
            .arg(&retained)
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
        root.rollback_to_previous().is_err(),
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
            .arg(&redirected)
            .arg(&outside)
            .output()
            .expect("junction fixture");
        assert!(
            output.status.success(),
            "junction fixture: {:?}",
            output.stderr
        );
        assert!(
            root.rollback_to_previous().is_err(),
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
    let outcome = root.rollback_to_previous().expect("rollback succeeds");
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
    let error = root.rollback_to_previous().expect_err("no earlier version");
    assert!(matches!(error, UpdateError::NoPreviousVersion));
    let empty_root = InstallRoot::new(support::scratch("rollback-empty"));
    let error = empty_root
        .rollback_to_previous()
        .expect_err("no installed version");
    assert!(matches!(error, UpdateError::NoCurrentVersion));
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
fn release_policy_refuses_an_unsigned_payload() {
    let root = InstallRoot::new(support::scratch("unsigned-release"));
    let error = root
        .install_archive(
            &payload("1.0.0"),
            &version("1.0.0"),
            &ExtractionPolicy::default(),
            &release(),
        )
        .expect_err("release policy refuses unsigned");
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
    assert_eq!(recovery.interrupted_staging.len(), 1);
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
fn a_failed_pointer_write_undoes_the_rename() {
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
    assert!(staging_path.is_dir(), "the staged folder was put back");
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
    assert_eq!(
        stet_v2_update::staging::REPORTED_SIGNATURE_STATUS,
        stet_v2_update::SignatureStatus::Unsigned
    );
    assert!(!stet_v2_update::staging::REPORTED_SIGNATURE_STATUS.is_signed());
}

fn payload_manifest_for(version_text: &str, files: &[(&str, &[u8])]) -> String {
    support::payload_manifest_text(version_text, files)
}
