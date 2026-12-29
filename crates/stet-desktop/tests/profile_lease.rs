//! Real profile-lease tests: cross-process exclusion, identity, publication.

#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use stet_v2_desktop::profile_lease::{LeaseError, ProfileLease};
use stet_v2_store::history::{Consent, DeliveryState, History, HistoryEntry};
use stet_v2_store::{DocumentSpec, Schema, Store};

const CHILD_MODE: &str = "STET_LEASE_CHILD_MODE";
const CHILD_ROOT: &str = "STET_LEASE_CHILD_ROOT";
const CHILD_RESULT: &str = "STET_LEASE_CHILD_RESULT";
const CHILD_READY: &str = "child-ready.txt";

fn fixture(label: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("profile-lease-tests")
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

struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    fn wait_bounded(mut self, deadline: Duration) -> std::process::ExitStatus {
        let end = Instant::now() + deadline;
        loop {
            match self.child.as_mut().unwrap().try_wait() {
                Ok(Some(status)) => {
                    self.child = None;
                    return status;
                }
                Ok(None) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => {
                    reap(&mut self.child);
                    panic!("child did not exit within the bound");
                }
                Err(error) => {
                    reap(&mut self.child);
                    panic!("child status failed: {error}");
                }
            }
        }
    }

    fn kill_and_wait(mut self) {
        reap(&mut self.child);
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        reap(&mut self.child);
    }
}

fn reap(child: &mut Option<Child>) {
    let Some(mut child) = child.take() else {
        return;
    };
    let _ = child.kill();
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The process was killed; this final wait only reaps it and prevents an
    // orphan. It is not reached in normal tests.
    let _ = child.wait();
}

fn spawn_child(mode: &str, root: &Path, result: &str) -> ChildGuard {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--ignored",
            "--exact",
            "child_process_helper",
            "--nocapture",
        ])
        .env(CHILD_MODE, mode)
        .env(CHILD_ROOT, root)
        .env(CHILD_RESULT, result)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    ChildGuard {
        child: Some(command.spawn().expect("bounded hidden child starts")),
    }
}

/// The child writes its marker with a create-then-write pair, so an existing file is not
/// yet proof of the content. Read until the expected token appears.
fn wait_for(path: &Path, expected: &str, deadline: Duration) {
    let end = Instant::now() + deadline;
    let mut observed: Option<String> = None;
    while Instant::now() < end {
        if let Ok(bytes) = fs::read(path) {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if text == expected {
                return;
            }
            observed = Some(text);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    match observed {
        Some(text) => panic!(
            "child wrote {text:?} to {}, expected {expected:?}",
            path.display()
        ),
        None => panic!("child did not produce {} within the bound", path.display()),
    }
}

fn child_finish(child: ChildGuard) {
    let status = child.wait_bounded(Duration::from_secs(15));
    assert!(status.success(), "child test process failed: {status}");
}

fn wait_for_release(root: &Path) -> ProfileLease {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match ProfileLease::acquire(root) {
            Ok(lease) => return lease,
            Err(LeaseError::Busy) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => panic!("lease was not released: {error}"),
        }
    }
}

#[test]
#[ignore = "spawned only as a bounded child fixture"]
fn child_process_helper() {
    let Ok(mode) = std::env::var(CHILD_MODE) else {
        return;
    };
    let root = PathBuf::from(std::env::var(CHILD_ROOT).unwrap());
    match mode.as_str() {
        "probe" => {
            let result = match ProfileLease::acquire(&root) {
                Ok(lease) => {
                    drop(lease);
                    "acquired".to_owned()
                }
                Err(LeaseError::Busy) => "busy".to_owned(),
                Err(error) => format!("error:{error}"),
            };
            let result_name = std::env::var(CHILD_RESULT).unwrap();
            fs::write(root.join(result_name), result).unwrap();
        }
        "hold" => {
            let _lease = ProfileLease::acquire(&root).expect("child holds lease");
            fs::write(root.join(CHILD_READY), "ready").unwrap();
            std::thread::sleep(Duration::from_secs(20));
        }
        "abandon" => {
            let _lease = ProfileLease::acquire(&root).expect("child holds lease");
            fs::write(root.join(CHILD_READY), "ready").unwrap();
            std::process::exit(0);
        }
        other => panic!("unknown child mode {other}"),
    }
}

#[test]
fn same_root_excludes_another_process_and_drop_reacquires() {
    let root = fixture("same-root");
    let lease = ProfileLease::acquire(&root).unwrap();
    let child = spawn_child("probe", &root, "child-result-first.txt");
    wait_for(
        &root.join("child-result-first.txt"),
        "busy",
        Duration::from_secs(10),
    );
    child_finish(child);
    drop(lease);
    let second = spawn_child("probe", &root, "child-result-second.txt");
    wait_for(
        &root.join("child-result-second.txt"),
        "acquired",
        Duration::from_secs(10),
    );
    child_finish(second);
    // Reacquire after an ordinary release.
    let lease = ProfileLease::acquire(&root).unwrap();
    lease.release().expect("owning-thread release succeeds");
}

#[test]
fn case_variant_path_uses_the_same_physical_identity() {
    let root = fixture("case-identity");
    let mixed = root.join(format!("CaseProfile{}", std::process::id()));
    fs::create_dir_all(&mixed).unwrap();
    let lease = ProfileLease::acquire(&mixed).unwrap();
    let alias = PathBuf::from(mixed.to_string_lossy().to_ascii_lowercase());
    let child = spawn_child("probe", &alias, "child-result-case.txt");
    wait_for(
        &mixed.join("child-result-case.txt"),
        "busy",
        Duration::from_secs(10),
    );
    child_finish(child);
    drop(lease);
}

#[test]
fn different_profiles_are_independent() {
    let first = fixture("different-first");
    let second = fixture("different-second");
    let lease = ProfileLease::acquire(&first).unwrap();
    let child = spawn_child("probe", &second, "child-result-different.txt");
    wait_for(
        &second.join("child-result-different.txt"),
        "acquired",
        Duration::from_secs(10),
    );
    child_finish(child);
    drop(lease);
}

#[test]
fn missing_root_creates_only_directories() {
    let base = fixture("missing-root");
    let root = base.join("nested").join("profile");
    let lease = ProfileLease::acquire(&root).expect("missing root is created safely");
    assert!(root.is_dir());
    assert!(fs::read_dir(&root).unwrap().next().is_none());
    drop(lease);
    let again = ProfileLease::acquire(&root).unwrap();
    drop(again);
}

#[test]
fn abrupt_child_exit_releases_an_abandoned_lease() {
    let root = fixture("abrupt");
    let child = spawn_child("hold", &root, "unused.txt");
    wait_for(&root.join(CHILD_READY), "ready", Duration::from_secs(10));
    child.kill_and_wait();
    let lease = wait_for_release(&root);
    drop(lease);
}

#[test]
fn abandoned_child_exit_releases_the_lease() {
    let root = fixture("abandoned-process");
    let child = spawn_child("abandon", &root, "unused.txt");
    wait_for(&root.join(CHILD_READY), "ready", Duration::from_secs(10));
    child_finish(child);
    let lease = wait_for_release(&root);
    drop(lease);
}

#[test]
fn publication_succeeds_and_root_replacement_is_denied_while_leased() {
    let root = fixture("publication");
    let lease = ProfileLease::acquire(&root).unwrap();
    let store = Store::new(&root);
    let spec = DocumentSpec::new("settings.json", Schema::current_only(1).unwrap()).unwrap();
    store
        .save(&spec, &serde_json::json!({"schema": 1, "value": "first"}))
        .unwrap();
    store
        .save(&spec, &serde_json::json!({"schema": 1, "value": "second"}))
        .unwrap();
    assert!(root.join("settings.previous.json").is_file());
    // Import-like nested raw publication.
    store
        .save_raw("migration/import-1/source-config.json", b"archive")
        .unwrap();
    // History publication under the lease.
    let mut history = History::new(&root).unwrap();
    history.load().unwrap();
    history.enable(Consent::owner_granted()).unwrap();
    let mut entry = HistoryEntry::new("one", "original");
    entry.delivery = DeliveryState::Generated;
    history.record(entry).unwrap();
    // Corrupt current, then save: quarantine + replacement both succeed.
    fs::write(root.join("settings.json"), b"not json").unwrap();
    store
        .save(&spec, &serde_json::json!({"schema": 1, "value": "third"}))
        .unwrap();
    assert!(
        fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| entry.file_name().to_string_lossy().contains("rejected"))
    );
    // Root rename/replacement is denied by the lease's no-DELETE share.
    let moved = root.with_file_name(format!(
        "{}-moved",
        root.file_name().unwrap().to_string_lossy()
    ));
    assert!(
        fs::rename(&root, &moved).is_err(),
        "root rename must be denied while leased"
    );
    assert!(root.is_dir());
    drop(lease);
}

#[test]
fn reparse_roots_are_refused_without_outside_mutation() {
    let base = fixture("reparse");
    let outside = base.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("marker.txt"), b"OUTSIDE-KEEP").unwrap();
    let link = base.join("profile-link");
    std::os::windows::fs::symlink_dir(&outside, &link).unwrap();
    match ProfileLease::acquire(&link) {
        Err(LeaseError::UnsafeRoot { .. }) | Err(LeaseError::Root(_)) => {}
        Ok(_) => panic!("reparse profile root must be refused"),
        Err(error) => panic!("unexpected refusal: {error}"),
    }
    assert_eq!(
        fs::read(outside.join("marker.txt")).unwrap(),
        b"OUTSIDE-KEEP"
    );
}

#[test]
fn redirected_ancestor_is_refused_before_creating_the_leaf() {
    let base = fixture("redirected-ancestor");
    let outside = base.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("marker.txt"), b"OUTSIDE-KEEP").unwrap();
    let link = base.join("ancestor-link");
    std::os::windows::fs::symlink_dir(&outside, &link).unwrap();
    let root = link.join("profile");
    match ProfileLease::acquire(&root) {
        Err(LeaseError::UnsafeRoot { .. }) | Err(LeaseError::Root(_)) => {}
        Ok(_) => panic!("redirected ancestor must be refused"),
        Err(error) => panic!("unexpected refusal: {error}"),
    }
    assert!(
        !outside.join("profile").exists(),
        "no leaf may be created through the link"
    );
    assert_eq!(
        fs::read(outside.join("marker.txt")).unwrap(),
        b"OUTSIDE-KEEP"
    );
}

#[test]
fn busy_message_does_not_disclose_the_profile_path() {
    let root = fixture("busy-message");
    let lease = ProfileLease::acquire(&root).unwrap();
    let alias = root.clone();
    let error = std::thread::spawn(move || ProfileLease::acquire(&alias).map(|_| ()))
        .join()
        .unwrap()
        .expect_err("another thread cannot own the same profile");
    assert!(matches!(error, LeaseError::Busy));
    let text = error.to_string();
    assert!(text.contains("already using"));
    assert!(!text.contains(&root.to_string_lossy().to_string()));
    drop(lease);
}
