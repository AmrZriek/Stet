//! End-to-end runs of the `stet-v2-update` binary.
//!
//! These tests drive the real executable the release steps use, so the reported
//! commands are the ones a reviewer can repeat by hand.

mod support;

use std::path::Path;
use std::process::Command;

use support::{payload_archive, payload_manifest_text};

const BIN: &str = env!("CARGO_BIN_EXE_stet-v2-update");

fn run(arguments: &[&str]) -> (i32, String, String) {
    let output = Command::new(BIN)
        .args(arguments)
        .output()
        .expect("the update tool runs");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn write_archive(directory: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = directory.join(name);
    std::fs::write(&path, bytes).expect("archive is written");
    path
}

#[test]
fn relaunch_refuses_missing_or_malformed_wait_pid() {
    let root = support::scratch("cli-relaunch");
    let root = root.to_str().expect("path");
    for arguments in [
        vec!["relaunch", root, "--wait-pid"],
        vec!["relaunch", root, "--wait-pid", "not-a-pid"],
        vec!["relaunch", "--wait-pid", "1"],
    ] {
        let (code, _, stderr) = run(&arguments);
        assert_eq!(code, 2, "malformed relaunch must refuse: {stderr}");
    }
}

#[test]
fn launch_subcommand_starts_the_host_selected_by_the_pointer() {
    let root = support::scratch("cli-launch");
    let host = std::fs::read(BIN).expect("read harmless CLI fixture");
    let install = stet_v2_update::InstallRoot::new(&root);
    install
        .install_archive(
            &payload_archive("1.0.0", &[("stet-v2-desktop.exe", &host)]),
            &stet_v2_update::version::Version::parse("1.0.0").unwrap(),
            &stet_v2_update::ExtractionPolicy::default(),
            &stet_v2_update::VerificationPolicy::development_unsigned(),
        )
        .expect("install harmless CLI as fixture host");
    let (code, _, stderr) = run(&["launch", root.to_str().expect("path")]);
    assert_eq!(code, 0, "launcher spawns: {stderr}");
    // The fixture is the updater CLI without arguments, which prints usage and
    // exits. No desktop, native input, profile or updater command is exercised.
    assert!(
        stderr.contains("stet-v2-update <command>"),
        "child ran: {stderr}"
    );
    let (code, _, stderr) = run(&["launch", root.to_str().expect("path"), "--start-in-tray"]);
    assert_eq!(code, 0, "startup launcher spawns: {stderr}");
    assert!(
        stderr.contains("unknown command '--start-in-tray'"),
        "the harmless fixture received the exact startup flag: {stderr}"
    );
}

#[test]
fn launcher_refuses_arbitrary_forwarded_arguments() {
    for flag in ["--model", "--help", "--start-in-tray=1"] {
        let (code, _, stderr) = run(&["launch", "C:/missing-fixture-root", flag]);
        assert_eq!(
            code, 2,
            "unexpected launch arguments must refuse before filesystem access: {stderr}"
        );
        assert!(stderr.contains("stet-v2-update <command>"));
    }
}

#[test]
fn manifest_subcommand_publishes_hashes_a_reviewer_can_recompute() {
    let folder = support::scratch("cli-manifest");
    std::fs::create_dir_all(folder.join("assets")).expect("folder is created");
    std::fs::write(folder.join("stet-v2.exe"), b"binary").expect("file is written");
    std::fs::write(folder.join("assets/app.txt"), b"asset").expect("file is written");
    let (code, stdout, stderr) = run(&["manifest", folder.to_str().expect("path"), "1.2.3"]);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.starts_with("stet-update-manifest 1\nversion 1.2.3\n"));
    assert!(stdout.contains("stet-v2.exe"));
    assert!(stdout.contains("assets/app.txt"));
    assert_eq!(stdout.matches("file ").count(), 2);
}

#[test]
fn verify_subcommand_reports_unsigned_and_release_policy_refuses_it() {
    let folder = support::scratch("cli-verify");
    std::fs::write(folder.join("stet-v2.exe"), b"binary").expect("file is written");
    let manifest = payload_manifest_text("1.2.3", &[("stet-v2.exe", b"binary")]);
    std::fs::write(folder.join("stet-update-manifest.txt"), manifest).expect("manifest is written");

    let (code, stdout, stderr) = run(&["verify", folder.to_str().expect("path")]);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("signature: no signature artifact is present"));
    assert!(stdout.contains("accepted unsigned under the development policy"));

    let (code, _stdout, stderr) = run(&["verify", folder.to_str().expect("path"), "--release"]);
    assert_ne!(
        code, 0,
        "release verification must refuse an unsigned payload"
    );
    assert!(stderr.contains("not signed"), "stderr: {stderr}");
}

#[test]
fn install_status_and_rollback_work_end_to_end() {
    let root = support::scratch("cli-install");
    let archive_dir = support::scratch("cli-archives");
    let first = write_archive(
        &archive_dir,
        "1.0.0.zip",
        &payload_archive("1.0.0", &[("stet-v2.exe", b"one")]),
    );
    let second = write_archive(
        &archive_dir,
        "1.1.0.zip",
        &payload_archive("1.1.0", &[("stet-v2.exe", b"two")]),
    );

    let (code, stdout, stderr) = run(&[
        "install",
        root.to_str().expect("path"),
        first.to_str().expect("path"),
        "1.0.0",
        "--development-unsigned",
    ]);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("installed version 1.0.0"));

    let (code, stdout, _stderr) = run(&["status", root.to_str().expect("path")]);
    assert_eq!(code, 0);
    assert!(stdout.contains("current version: 1.0.0"));
    assert!(stdout.contains("signature status: not recorded for installed versions"));
    assert!(stdout.contains("owner steps still open"));

    let (code, stdout, stderr) = run(&[
        "install",
        root.to_str().expect("path"),
        second.to_str().expect("path"),
        "1.1.0",
        "--development-unsigned",
    ]);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("previous version 1.0.0 is still installed"));

    let (code, stdout, _stderr) = run(&["status", root.to_str().expect("path")]);
    assert_eq!(code, 0);
    assert!(stdout.contains("current version: 1.1.0"));
    assert!(stdout.contains("  1.0.0") && stdout.contains("  1.1.0"));

    let (code, stdout, stderr) = run(&[
        "rollback",
        root.to_str().expect("path"),
        "--development-unsigned",
    ]);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("current version is now 1.0.0"));
    assert!(stdout.contains("version 1.1.0 is kept on disk"));
    assert!(stdout.contains("manifest signature verification was skipped"));
    assert_eq!(
        std::fs::read_to_string(root.join("versions/1.0.0/stet-v2.exe"))
            .expect("old version still runnable"),
        "one"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("versions/1.1.0/stet-v2.exe"))
            .expect("left version kept"),
        "two"
    );
}

#[test]
fn rollback_without_the_development_flag_refuses_unsigned_versions() {
    let root = support::scratch("cli-rollback-unsigned");
    let archive_dir = support::scratch("cli-rollback-archives");
    for label in ["1.0.0", "1.1.0"] {
        let archive = write_archive(
            &archive_dir,
            &format!("{label}.zip"),
            &payload_archive(label, &[("stet-v2.exe", label.as_bytes())]),
        );
        let (code, _, stderr) = run(&[
            "install",
            root.to_str().expect("path"),
            archive.to_str().expect("path"),
            label,
            "--development-unsigned",
        ]);
        assert_eq!(code, 0, "fixture install failed: {stderr}");
    }

    let (code, stdout, stderr) = run(&["rollback", root.to_str().expect("path")]);
    assert_ne!(code, 0, "normal rollback must refuse unsigned versions");
    assert!(stderr.contains("not signed"), "stderr: {stderr}");
    assert!(!stdout.contains("current version is now"));
    let (code, stdout, _) = run(&["status", root.to_str().expect("path")]);
    assert_eq!(code, 0);
    assert!(stdout.contains("current version: 1.1.0"));
    assert_eq!(
        std::fs::read_to_string(root.join("versions/1.0.0/stet-v2.exe"))
            .expect("previous version still present"),
        "1.0.0"
    );
}

#[test]
fn rollback_rejects_unknown_flags_before_touching_the_install() {
    let root = support::scratch("cli-rollback-flags");
    let (code, _, stderr) = run(&["rollback", root.to_str().expect("path"), "--unknown"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("stet-v2-update <command>"));
}

#[test]
fn install_refuses_an_unsigned_payload_without_the_development_flag() {
    let root = support::scratch("cli-unsigned");
    let archive_dir = support::scratch("cli-unsigned-archives");
    let archive = write_archive(
        &archive_dir,
        "1.0.0.zip",
        &payload_archive("1.0.0", &[("stet-v2.exe", b"one")]),
    );
    let (code, _stdout, stderr) = run(&[
        "install",
        root.to_str().expect("path"),
        archive.to_str().expect("path"),
        "1.0.0",
    ]);
    assert_ne!(code, 0);
    assert!(stderr.contains("not signed"), "stderr: {stderr}");
    assert!(!root.join("versions/1.0.0").exists());
    assert!(!root.join("current").exists());
}

#[test]
fn recover_reports_leftovers_without_deleting_them() {
    let root = support::scratch("cli-recover");
    let archive_dir = support::scratch("cli-recover-archives");
    let first = write_archive(
        &archive_dir,
        "1.0.0.zip",
        &payload_archive("1.0.0", &[("stet-v2.exe", b"one")]),
    );
    let bad = write_archive(&archive_dir, "bad.zip", b"not an archive");
    run(&[
        "install",
        root.to_str().expect("path"),
        first.to_str().expect("path"),
        "1.0.0",
        "--development-unsigned",
    ]);
    let (code, _stdout, stderr) = run(&[
        "install",
        root.to_str().expect("path"),
        bad.to_str().expect("path"),
        "1.1.0",
        "--development-unsigned",
    ]);
    assert_ne!(code, 0);
    assert!(!stderr.is_empty());
    let (code, stdout, _stderr) = run(&["recover", root.to_str().expect("path")]);
    assert_eq!(code, 0);
    assert!(stdout.contains("current version: 1.0.0"));
    assert!(stdout.contains("interrupted staging folders: [\"1.1.0-"));
    assert!(stdout.contains("never deleted"));
    assert!(root.join("versions/1.0.0").is_dir());
}
