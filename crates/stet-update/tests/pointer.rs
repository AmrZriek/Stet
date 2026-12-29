mod support;

use stet_v2_update::pointer::{read_pointer, write_pointer};
use stet_v2_update::version::Version;
use stet_v2_update::{ErrorCategory, UpdateError};

fn version(value: &str) -> Version {
    Version::parse(value).unwrap()
}

#[test]
fn an_existing_pointer_partial_is_a_typed_retention_refusal() {
    let root = support::scratch("pointer-existing-partial");
    write_pointer(&root, &version("1.0.0")).unwrap();
    let current_before = std::fs::read(root.join("current")).unwrap();
    let partial = root.join("current.new");
    let evidence = b"retained interruption evidence";
    std::fs::write(&partial, evidence).unwrap();

    let error = write_pointer(&root, &version("2.0.0")).unwrap_err();
    match &error {
        UpdateError::PointerPartialExists { path, source } => {
            assert_eq!(path, &partial);
            assert!(
                source.kind() == std::io::ErrorKind::AlreadyExists
                    || matches!(source.raw_os_error(), Some(80 | 183)),
                "actual create conflict is preserved: {source:?}"
            );
        }
        other => panic!("expected a retained-partial refusal, got {other:?}"),
    }
    assert_eq!(error.category(), ErrorCategory::Update);
    assert!(
        std::error::Error::source(&error).is_some(),
        "OS refusal stays reachable"
    );
    let message = error.user_message();
    assert!(message.contains(&partial.display().to_string()));
    assert!(message.contains("did not overwrite"));
    assert!(message.contains("move it aside"));
    assert_eq!(error.to_string(), message);

    assert_eq!(read_pointer(&root).unwrap(), Some(version("1.0.0")));
    assert_eq!(std::fs::read(root.join("current")).unwrap(), current_before);
    assert_eq!(std::fs::read(&partial).unwrap(), evidence);
}

#[cfg(windows)]
#[test]
fn a_linked_pointer_is_refused_without_changing_its_target() {
    let root = support::scratch("pointer-leaf-link");
    let outside = support::scratch("pointer-leaf-target");
    write_pointer(&outside, &version("1.0.0")).unwrap();
    let target = outside.join("current");
    let bytes = std::fs::read(&target).unwrap();
    std::os::windows::fs::symlink_file(&target, root.join("current")).unwrap();
    assert!(matches!(
        read_pointer(&root),
        Err(stet_v2_update::UpdateError::EntryRefused { .. })
    ));
    assert_eq!(std::fs::read(target).unwrap(), bytes);
}

#[cfg(windows)]
#[test]
fn a_pointer_with_an_active_writer_cannot_be_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = support::scratch("pointer-busy-writer");
    write_pointer(&root, &version("1.0.0")).unwrap();
    let writer = std::fs::OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(root.join("current"))
        .unwrap();
    assert!(read_pointer(&root).is_err());
    drop(writer);
    assert_eq!(read_pointer(&root).unwrap(), Some(version("1.0.0")));
}

#[cfg(windows)]
#[test]
fn pointer_publication_refuses_a_redirected_install_root_without_outside_writes() {
    let root = support::scratch("pointer-redirected-root");
    let outside = support::scratch("pointer-redirected-target");
    write_pointer(&outside, &version("1.0.0")).unwrap();
    let original = std::fs::read(outside.join("current")).unwrap();
    let redirected = root.join("install-root");
    std::os::windows::fs::symlink_dir(&outside, &redirected).unwrap();
    assert!(write_pointer(&redirected, &version("2.0.0")).is_err());
    assert_eq!(std::fs::read(outside.join("current")).unwrap(), original);
    assert!(!outside.join("current.new").exists());
}

#[cfg(windows)]
#[test]
fn a_busy_pointer_retains_current_and_the_completed_new_record() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = support::scratch("pointer-busy-publication");
    write_pointer(&root, &version("1.0.0")).unwrap();
    let reader = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(root.join("current"))
        .unwrap();
    let error = write_pointer(&root, &version("2.0.0")).unwrap_err();
    assert_eq!(error.category(), stet_v2_update::ErrorCategory::Permission);
    assert_eq!(read_pointer(&root).unwrap(), Some(version("1.0.0")));
    let retained = std::fs::read(root.join("current.new")).unwrap();
    assert_eq!(retained, b"stet-update-pointer 1\nversion 2.0.0\n");
    drop(reader);
    assert!(write_pointer(&root, &version("3.0.0")).is_err());
    assert_eq!(std::fs::read(root.join("current.new")).unwrap(), retained);
    assert_eq!(read_pointer(&root).unwrap(), Some(version("1.0.0")));
}

#[cfg(windows)]
#[test]
fn a_pointer_partial_symlink_never_truncates_its_target() {
    let root = support::scratch("pointer-symlink-partial");
    write_pointer(&root, &version("1.0.0")).unwrap();
    let outside = support::scratch("pointer-symlink-target").join("retained.txt");
    std::fs::write(&outside, b"unrelated retained data").unwrap();
    // Developer Mode is available on this test host; inability to create the
    // fixture is a test failure rather than a claimed pass of an unexecuted case.
    std::os::windows::fs::symlink_file(&outside, root.join("current.new"))
        .expect("symlink fixture must execute on the qualification host");

    let error = write_pointer(&root, &version("2.0.0")).unwrap_err();
    assert!(
        matches!(error, UpdateError::PointerPartialExists { .. }),
        "an occupied link is the same retention refusal: {error:?}"
    );
    assert_eq!(read_pointer(&root).unwrap(), Some(version("1.0.0")));
    assert_eq!(std::fs::read(outside).unwrap(), b"unrelated retained data");
    assert!(
        std::fs::symlink_metadata(root.join("current.new"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn recover_cli_names_the_retained_partial_and_never_changes_it() {
    let root = support::scratch("pointer-cli-recover");
    let partial = root.join("current.new");
    let evidence = b"stet-update-pointer 1\nversion 1.1.0\n";
    std::fs::write(&partial, evidence).unwrap();

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_stet-v2-update"))
        .arg("recover")
        .arg(&root)
        .output()
        .expect("recover command runs");
    assert!(
        output.status.success(),
        "recover exits cleanly: {:?}",
        output.stderr
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("retained pointer partial:"), "{stdout}");
    assert!(stdout.contains("current.new"), "{stdout}");
    assert!(stdout.contains("move it aside"), "{stdout}");
    assert!(stdout.contains("never moves it for you"), "{stdout}");
    assert!(
        stdout.contains("current version: none installed"),
        "{stdout}"
    );
    assert_eq!(std::fs::read(&partial).unwrap(), evidence);
    assert!(!root.join("current").exists());
}
