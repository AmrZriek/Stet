//! Durable, atomic, recoverable document behaviour and the typed failure surface.
//!
//! One case per property the storage contract names: versioned documents,
//! staged atomic writes, quarantine instead of clobbering, backup recovery, and
//! explicit read-only, full-volume, oversized and missing-directory outcomes.

mod common;

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use stet_v2_store::{
    DocumentSource, DocumentSpec, IoOperation, Schema, Store, StoreError, VERSION_FIELD,
    WarningKind, WritePolicy,
};

use common::{body, temp_root};

fn spec(name: &str, current: u32) -> DocumentSpec {
    DocumentSpec::new(name, Schema::current_only(current).unwrap()).unwrap()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn read_bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn raw_reads_enforce_the_byte_limit() {
    let root = temp_root("raw-read-quota");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("record.bin"), [0u8; 33]).unwrap();
    let store = Store::with_policy(&root, WritePolicy::new().with_max_document_bytes(32));
    assert!(matches!(
        store.load_raw("record.bin"),
        Err(StoreError::QuotaExceeded {
            limit: 32,
            attempted: 33,
            ..
        })
    ));
    assert_eq!(fs::metadata(root.join("record.bin")).unwrap().len(), 33);
}

#[cfg(windows)]
#[test]
fn raw_and_versioned_reads_refuse_a_link_without_quarantining_its_target() {
    let root = temp_root("linked-document");
    fs::create_dir_all(&root).unwrap();
    let outside = temp_root("linked-document-target");
    fs::create_dir_all(&outside).unwrap();
    let target = outside.join("private.json");
    let original = b"not a settings document; keep these bytes unchanged";
    fs::write(&target, original).unwrap();
    std::os::windows::fs::symlink_file(&target, root.join("settings.json")).unwrap();
    let store = Store::new(&root);
    assert!(matches!(
        store.load_raw("settings.json"),
        Err(StoreError::InvalidPath { .. })
    ));
    assert!(matches!(
        store.load(&spec("settings.json", 1)),
        Err(StoreError::InvalidPath { .. })
    ));
    assert_eq!(fs::read(target).unwrap(), original);
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        1,
        "no backup or quarantine was written"
    );
}

#[cfg(windows)]
#[test]
fn an_active_writer_prevents_a_document_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = temp_root("read-busy-writer");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("record.bin");
    fs::write(&path, b"mutable record").unwrap();
    let writer = fs::OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(&path)
        .unwrap();
    let store = Store::new(&root);
    assert!(matches!(
        store.load_raw("record.bin"),
        Err(StoreError::Io { code: Some(32), .. })
    ));
    drop(writer);
    assert_eq!(store.load_raw("record.bin").unwrap(), b"mutable record");
}

#[test]
fn save_then_load_round_trips_and_stamps_the_schema() {
    let root = temp_root("roundtrip");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);

    let report = store.save(&document, &body("first")).unwrap();
    assert_eq!(report.path, root.join("settings.json"));
    assert_eq!(report.staging, root.join("settings.next.json"));
    assert!(report.previous.is_none());
    assert!(report.quarantined.is_none());
    assert!(report.bytes > 0);

    let loaded = store.load(&document).unwrap();
    assert_eq!(loaded.schema, 1);
    assert_eq!(loaded.body["value"], "first");
    assert_eq!(loaded.body[VERSION_FIELD], 1);
    assert_eq!(loaded.source, DocumentSource::Current);
    assert!(loaded.migrated_from.is_none());
    assert!(loaded.warning.is_none());
    assert!(loaded.quarantine.is_none());
    assert!(!root.join("settings.next.json").exists());
}

#[test]
fn windows_alias_names_are_refused_before_creating_the_store() {
    let root = temp_root("raw-windows-alias");
    let store = Store::new(&root);
    let too_long = format!("{}.json", "a".repeat(251));
    let invalid_names = [
        "settings.json:private",
        "NUL.json",
        "con .json",
        "LPT¹.txt",
        "COM²",
        "migration/aux/report.json",
        "settings.json.",
        "settings.json ",
        "migration/./report.json",
        "migration\\.\\report.json",
        "migration//report.json",
        "migration\\\\report.json",
        "trailing/",
        "record?.json",
        "record\u{0}.json",
        &too_long,
    ];
    for name in invalid_names {
        assert!(
            matches!(
                store.save_raw(name, b"not written"),
                Err(StoreError::InvalidPath { .. })
            ),
            "save {name:?}"
        );
        assert!(
            matches!(store.load_raw(name), Err(StoreError::InvalidPath { .. })),
            "load {name:?}"
        );
        assert!(
            DocumentSpec::new(name, Schema::current_only(1).unwrap()).is_err(),
            "spec {name:?}"
        );
    }
    assert!(
        !root.exists(),
        "invalid names must cause no directory or file mutation"
    );
    store
        .save_raw(
            "migration/import-1/source-config.json",
            b"valid nested record",
        )
        .unwrap();
    assert_eq!(
        store
            .load_raw("migration/import-1/source-config.json")
            .unwrap(),
        b"valid nested record"
    );
}

#[cfg(windows)]
#[test]
fn a_linked_staging_file_never_changes_the_other_target() {
    for hard_link in [false, true] {
        let root = temp_root(if hard_link {
            "hardlinked-stage"
        } else {
            "symlinked-stage"
        });
        fs::create_dir_all(&root).unwrap();
        let outside = temp_root("stage-link-target");
        fs::create_dir_all(&outside).unwrap();
        let target = outside.join("private.bin");
        fs::write(&target, b"keep private bytes unchanged").unwrap();
        let staging = root.join("record.next.bin");
        if hard_link {
            fs::hard_link(&target, &staging).unwrap();
        } else {
            std::os::windows::fs::symlink_file(&target, &staging).unwrap();
        }
        let current = root.join("record.bin");
        fs::write(&current, b"old document").unwrap();
        let error = Store::new(&root)
            .save_raw("record.bin", b"replacement")
            .unwrap_err();
        assert!(matches!(error, StoreError::InvalidPath { .. }), "{error:?}");
        assert_eq!(fs::read(&target).unwrap(), b"keep private bytes unchanged");
        assert_eq!(fs::read(&current).unwrap(), b"old document");
        assert_eq!(fs::read(&staging).unwrap(), b"keep private bytes unchanged");
    }
}

#[cfg(windows)]
#[test]
fn raw_save_replaces_a_destination_link_entry_without_changing_its_other_target() {
    for hard_link in [false, true] {
        let root = temp_root("linked-raw-destination");
        fs::create_dir_all(&root).unwrap();
        let outside = temp_root("destination-link-target");
        fs::create_dir_all(&outside).unwrap();
        let target = outside.join("private.bin");
        fs::write(&target, b"outside record").unwrap();
        let current = root.join("record.bin");
        if hard_link {
            fs::hard_link(&target, &current).unwrap();
        } else {
            std::os::windows::fs::symlink_file(&target, &current).unwrap();
        }
        let store = Store::new(&root);
        store.save_raw("record.bin", b"new document").unwrap();
        assert_eq!(store.load_raw("record.bin").unwrap(), b"new document");
        assert_eq!(fs::read(&target).unwrap(), b"outside record");
        assert!(
            !fs::symlink_metadata(&current)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}

#[cfg(windows)]
#[test]
fn saving_replaces_the_backup_link_entry_and_preserves_its_outside_target() {
    for hard_link in [false, true] {
        let root = temp_root("linked-backup-destination");
        let store = Store::new(&root);
        let document = spec("settings.json", 1);
        store.save(&document, &body("first")).unwrap();
        let original = fs::read(root.join("settings.json")).unwrap();
        let outside = temp_root("backup-link-target");
        fs::create_dir_all(&outside).unwrap();
        let target = outside.join("private.bin");
        fs::write(&target, b"outside record").unwrap();
        let backup = root.join("settings.previous.json");
        if hard_link {
            fs::hard_link(&target, &backup).unwrap();
        } else {
            std::os::windows::fs::symlink_file(&target, &backup).unwrap();
        }
        store.save(&document, &body("second")).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"outside record");
        assert_eq!(fs::read(&backup).unwrap(), original);
        assert_eq!(store.load(&document).unwrap().body["value"], "second");
    }
}

#[cfg(windows)]
#[test]
fn journal_and_quarantine_copy_refuse_a_linked_source() {
    let root = temp_root("linked-journal-source");
    fs::create_dir_all(&root).unwrap();
    let outside = temp_root("linked-journal-target");
    fs::create_dir_all(&outside).unwrap();
    let target = outside.join("private.bin");
    fs::write(&target, b"outside record").unwrap();
    let document = spec("journal.jsonl", 1);
    std::os::windows::fs::symlink_file(&target, root.join("journal.jsonl")).unwrap();
    let store = Store::new(&root);
    assert!(matches!(
        store.write_journal(&document, b"new journal"),
        Err(StoreError::InvalidPath { .. })
    ));
    assert!(matches!(
        store.preserve_unreadable(&document),
        Err(StoreError::InvalidPath { .. })
    ));
    assert_eq!(fs::read(&target).unwrap(), b"outside record");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
}

#[test]
fn oversized_saves_leave_current_backup_and_quarantine_unchanged() {
    for journal in [false, true] {
        let root = temp_root("oversize-save-no-mutation");
        fs::create_dir_all(&root).unwrap();
        let current = root.join("settings.json");
        let backup = root.join("settings.previous.json");
        fs::write(&current, b"corrupt current evidence").unwrap();
        fs::write(&backup, b"prior backup evidence").unwrap();
        let store = Store::with_policy(&root, WritePolicy::new().with_max_document_bytes(32));
        let document = spec("settings.json", 1);
        let error = if journal {
            store.write_journal(&document, &[b'x'; 33]).unwrap_err()
        } else {
            store.save(&document, &body(&"x".repeat(40))).unwrap_err()
        };
        assert!(matches!(error, StoreError::QuotaExceeded { .. }));
        assert_eq!(fs::read(&current).unwrap(), b"corrupt current evidence");
        assert_eq!(fs::read(&backup).unwrap(), b"prior backup evidence");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    }
    let missing = temp_root("oversize-raw-no-directory");
    let store = Store::with_policy(&missing, WritePolicy::new().with_max_document_bytes(32));
    assert!(matches!(
        store.save_raw("nested/record.bin", &[b'x'; 33]),
        Err(StoreError::QuotaExceeded { .. })
    ));
    assert!(!missing.exists());
}

#[cfg(windows)]
#[test]
fn redirected_profile_and_nested_directories_are_refused_before_outside_mutation() {
    let root = temp_root("redirected-store-ancestor");
    fs::create_dir_all(&root).unwrap();
    let outside = temp_root("redirected-store-outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("record.bin"), b"outside record").unwrap();
    let redirected = root.join("redirected");
    std::os::windows::fs::symlink_dir(&outside, &redirected).unwrap();
    let store = Store::new(&root);
    assert!(matches!(
        store.load_raw("redirected/record.bin"),
        Err(StoreError::InvalidPath { .. })
    ));
    assert!(matches!(
        store.save_raw("redirected/missing/record.bin", b"do not write"),
        Err(StoreError::InvalidPath { .. })
    ));
    let store = Store::new(&redirected);
    assert!(matches!(
        store.load_raw("record.bin"),
        Err(StoreError::InvalidPath { .. })
    ));
    assert!(matches!(
        store.save_raw("record.bin", b"do not write"),
        Err(StoreError::InvalidPath { .. })
    ));
    assert_eq!(
        fs::read(outside.join("record.bin")).unwrap(),
        b"outside record"
    );
    assert_eq!(
        fs::read_dir(&outside).unwrap().count(),
        1,
        "no missing directory was created through the link"
    );
    Store::new(&root)
        .save_raw("ordinary/nested/record.bin", b"inside record")
        .unwrap();
    assert_eq!(
        fs::read(root.join("ordinary/nested/record.bin")).unwrap(),
        b"inside record"
    );
}

#[test]
fn second_save_keeps_the_last_readable_document_as_backup() {
    let root = temp_root("backup");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);

    store.save(&document, &body("first")).unwrap();
    let report = store.save(&document, &body("second")).unwrap();
    let previous = report.previous.expect("readable document is backed up");
    assert_eq!(previous, root.join("settings.previous.json"));
    assert_eq!(read_json(&previous)["value"], "first");
    assert_eq!(store.load(&document).unwrap().body["value"], "second");
}

#[test]
fn corrupt_current_is_quarantined_and_the_backup_is_recovered() {
    let root = temp_root("corrupt-recover");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);

    store.save(&document, &body("first")).unwrap();
    store.save(&document, &body("second")).unwrap();
    fs::write(root.join("settings.json"), b"{partial").unwrap();

    let loaded = store.load(&document).unwrap();
    assert_eq!(loaded.source, DocumentSource::Previous);
    assert_eq!(loaded.body["value"], "first");
    let warning = loaded.warning.expect("recovery is surfaced");
    assert_eq!(warning.kind, WarningKind::RecoveredPrevious);
    assert!(
        warning
            .detail
            .contains("recovered the last readable backup")
    );
    let quarantined = loaded.quarantine.expect("unreadable bytes are retained");
    assert_eq!(read_bytes(&quarantined), b"{partial".to_vec());
    assert!(
        quarantined
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("settings.rejected-")
    );

    // The next explicit save does not lose those bytes either.
    let report = store.save(&document, &body("third")).unwrap();
    assert!(report.quarantined.is_some());
    assert_eq!(read_bytes(&quarantined), b"{partial".to_vec());
    assert_eq!(store.load(&document).unwrap().body["value"], "third");
}

#[test]
fn corrupt_current_without_a_backup_reports_both_surfaces() {
    let root = temp_root("corrupt-no-backup");
    let store = Store::new(&root);
    let document = spec("config.v2.json", 1);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("config.v2.json"), b"not json").unwrap();

    let error = store.load(&document).unwrap_err();
    let StoreError::Corrupt {
        detail,
        quarantined,
        backup,
        ..
    } = error
    else {
        panic!("expected a typed corrupt outcome");
    };
    assert!(detail.contains("not valid JSON"));
    let quarantined = quarantined.expect("unreadable bytes are retained");
    assert_eq!(read_bytes(&quarantined), b"not json".to_vec());
    assert!(backup.is_none(), "no backup existed");
}

#[test]
fn future_schema_is_refused_and_its_bytes_are_preserved() {
    let root = temp_root("future");
    let store = Store::new(&root);
    let document = spec("config.v2.json", 1);
    fs::create_dir_all(&root).unwrap();
    let future = br#"{"schema":2,"value":"future"}"#;
    fs::write(root.join("config.v2.json"), future).unwrap();

    let error = store.load(&document).unwrap_err();
    assert!(matches!(
        error,
        StoreError::FutureSchema {
            found: 2,
            supported: 1,
            ..
        }
    ));
    let error = store.save(&document, &body("replacement")).unwrap_err();
    assert!(matches!(error, StoreError::FutureSchema { .. }));
    assert_eq!(read_bytes(&root.join("config.v2.json")), future.to_vec());
    assert!(!root.join("config.v2.next.json").exists());
    assert!(!root.join("config.v2.previous.json").exists());
}

#[test]
fn a_schema_larger_than_u32_is_still_future_data() {
    let root = temp_root("future-large-version");
    let store = Store::new(&root);
    let document = spec("config.v2.json", 1);
    fs::create_dir_all(&root).unwrap();
    let bytes = br#"{"schema":4294967296,"value":"future"}"#;
    fs::write(root.join("config.v2.json"), bytes).unwrap();
    assert!(matches!(
        store.load(&document),
        Err(StoreError::FutureSchema { .. })
    ));
    assert!(matches!(
        store.save(&document, &body("replacement")),
        Err(StoreError::FutureSchema { .. })
    ));
    assert_eq!(read_bytes(&root.join("config.v2.json")), bytes);
}

#[test]
fn an_interrupted_staging_file_is_never_current() {
    let root = temp_root("interrupted");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);

    store.save(&document, &body("first")).unwrap();
    fs::write(root.join("settings.next.json"), b"{\"schema\":1,").unwrap();

    let loaded = store.load(&document).unwrap();
    assert_eq!(loaded.body["value"], "first");

    store.save(&document, &body("second")).unwrap();
    assert_eq!(store.load(&document).unwrap().body["value"], "second");
    assert!(!root.join("settings.next.json").exists());
}

#[test]
fn oversized_current_is_refused_without_parsing_or_mutating_it() {
    let root = temp_root("oversized");
    let store = Store::with_policy(&root, WritePolicy::new().with_max_document_bytes(64));
    let document = spec("config.v2.json", 1);
    fs::create_dir_all(&root).unwrap();
    let oversized = format!(r#"{{"schema":1,"padding":"{}"}}"#, "x".repeat(128));
    fs::write(root.join("config.v2.json"), &oversized).unwrap();

    let error = store.load(&document).unwrap_err();
    assert!(matches!(error, StoreError::QuotaExceeded { limit: 64, .. }));
    assert_eq!(
        read_bytes(&root.join("config.v2.json")),
        oversized.as_bytes()
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
}

#[test]
fn an_oversized_unknown_or_future_schema_can_never_authorize_a_save() {
    for future_first in [true, false] {
        let root = temp_root("oversize-future-preservation");
        fs::create_dir_all(&root).unwrap();
        let padding = "x".repeat(128);
        let original = if future_first {
            format!(r#"{{"schema":99,"padding":"{padding}"}}"#)
        } else {
            format!(r#"{{"padding":"{padding}","schema":99}}"#)
        };
        let current = root.join("settings.json");
        let backup = root.join("settings.previous.json");
        fs::write(&current, original.as_bytes()).unwrap();
        fs::write(&backup, br#"{"schema":1}"#).unwrap();
        let store = Store::with_policy(&root, WritePolicy::new().with_max_document_bytes(64));
        let document = spec("settings.json", 1);
        assert!(matches!(
            store.load(&document),
            Err(StoreError::QuotaExceeded { .. })
        ));
        assert!(matches!(
            store.save(&document, &json!({})),
            Err(StoreError::QuotaExceeded { .. })
        ));
        assert_eq!(fs::read(&current).unwrap(), original.as_bytes());
        assert_eq!(fs::read(&backup).unwrap(), br#"{"schema":1}"#);
        assert_eq!(
            fs::read_dir(&root).unwrap().count(),
            2,
            "no quarantine or staging mutation"
        );
    }
}

#[test]
fn missing_directory_is_typed_and_save_creates_it() {
    let root = temp_root("missing");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);

    let error = store.load(&document).unwrap_err();
    assert!(error.is_missing());
    assert!(matches!(error, StoreError::MissingDirectory { .. }));
    assert!(store.load_optional(&document).unwrap().is_none());

    store.save(&document, &body("created")).unwrap();
    assert!(root.is_dir());
    assert_eq!(store.load(&document).unwrap().body["value"], "created");
}

#[test]
fn missing_document_in_an_existing_root_is_typed() {
    let root = temp_root("missing-document");
    let store = Store::new(&root);
    fs::create_dir_all(&root).unwrap();
    let document = spec("settings.json", 1);

    let error = store.load(&document).unwrap_err();
    assert!(matches!(error, StoreError::Missing { .. }));
    assert!(store.load_optional(&document).unwrap().is_none());
}

/// Windows has no owner-write bit; the read-only flag covers files and directories.
#[cfg(windows)]
fn set_read_only(path: &Path, read_only: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(read_only);
    fs::set_permissions(path, permissions).unwrap();
}

#[cfg(not(windows))]
fn set_read_only(path: &Path, read_only: bool) {
    use std::os::unix::fs::PermissionsExt;

    let mode = if read_only { 0o555 } else { 0o755 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_read_only_staging_location_is_a_typed_error() {
    let root = temp_root("readonly-staging");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);
    store.save(&document, &body("first")).unwrap();

    let staging = root.join("settings.next.json");
    fs::write(&staging, b"leftover").unwrap();
    set_read_only(&staging, true);

    let error = store.save(&document, &body("second")).unwrap_err();
    assert!(
        matches!(
            error,
            StoreError::ReadOnly {
                operation: IoOperation::CreateStaging,
                ..
            }
        ),
        "expected a typed read-only staging failure, got {error:?}"
    );
    assert_eq!(store.load(&document).unwrap().body["value"], "first");
    assert_eq!(read_bytes(&staging), b"leftover".to_vec());

    set_read_only(&staging, false);
}

#[test]
fn a_read_only_current_document_refuses_the_replace_without_losing_bytes() {
    let root = temp_root("readonly-current");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);
    store.save(&document, &body("first")).unwrap();

    let current = root.join("settings.json");
    set_read_only(&current, true);

    let error = store.save(&document, &body("second")).unwrap_err();
    assert!(
        matches!(error, StoreError::ReadOnly { .. }),
        "expected a typed read-only failure, got {error:?}"
    );
    assert_eq!(read_json(&current)["value"], "first");
    assert_eq!(store.load(&document).unwrap().body["value"], "first");

    set_read_only(&current, false);
}

#[test]
fn an_exhausted_staging_budget_reports_a_full_volume_and_keeps_the_document() {
    let root = temp_root("disk-full");
    fs::create_dir_all(&root).unwrap();
    // A pre-existing document, then an exhausted volume for the next write.
    fs::write(
        root.join("settings.json"),
        br#"{"schema":1,"value":"first"}"#,
    )
    .unwrap();
    let store = Store::with_policy(&root, WritePolicy::new().with_staging_budget(8));
    let document = spec("settings.json", 1);
    assert_eq!(store.load(&document).unwrap().body["value"], "first");

    let error = store.save(&document, &body("second")).unwrap_err();
    assert!(
        matches!(
            error,
            StoreError::DiskFull {
                operation: IoOperation::WriteStaging,
                ..
            }
        ),
        "expected a typed full-volume failure, got {error:?}"
    );
    assert_eq!(store.load(&document).unwrap().body["value"], "first");
    assert!(
        root.join("settings.next.json").exists(),
        "partial staging retained"
    );
}

#[test]
fn a_document_above_the_byte_limit_is_refused_before_staging() {
    let root = temp_root("quota");
    let store = Store::with_policy(&root, WritePolicy::new().with_max_document_bytes(32));
    let document = spec("settings.json", 1);

    let error = store
        .save(&document, &body("a value far longer than thirty-two bytes"))
        .unwrap_err();
    assert!(matches!(error, StoreError::QuotaExceeded { .. }));
    assert!(!root.join("settings.json").exists());
    assert!(!root.join("settings.next.json").exists());
}

#[test]
fn non_object_bodies_and_mislabelled_schemas_are_refused() {
    let root = temp_root("invalid-body");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);

    let error = store
        .save(&document, &json!(["not", "an", "object"]))
        .unwrap_err();
    assert!(matches!(error, StoreError::InvalidDocument { .. }));

    let error = store
        .save(&document, &json!({"schema": 2, "value": "mislabelled"}))
        .unwrap_err();
    assert!(matches!(error, StoreError::InvalidDocument { .. }));
    assert!(!root.join("settings.json").exists());

    let error = store
        .save(&document, &json!({"schema": "one"}))
        .unwrap_err();
    assert!(matches!(error, StoreError::InvalidDocument { .. }));
}

#[test]
fn raw_bytes_round_trip_verbatim_and_escaped_names_are_refused() {
    let root = temp_root("raw");
    let store = Store::new(&root);
    let bytes = b"{\"v1\":true}\n   "; // deliberately not normalized JSON

    let report = store
        .save_raw("migration/import-1/source-config.json", bytes)
        .unwrap();
    assert_eq!(
        report.path,
        root.join("migration")
            .join("import-1")
            .join("source-config.json")
    );
    assert_eq!(
        store
            .load_raw("migration/import-1/source-config.json")
            .unwrap(),
        bytes.to_vec()
    );
    assert!(matches!(
        store
            .load_raw("migration/import-1/missing.json")
            .unwrap_err(),
        StoreError::Missing { .. }
    ));
    for unsafe_name in [
        "../escape.json",
        "C:/escape.json",
        "",
        "a/../../escape.json",
    ] {
        let error = store.save_raw(unsafe_name, b"{}").unwrap_err();
        assert!(
            matches!(error, StoreError::InvalidPath { .. }),
            "name {unsafe_name:?} must be refused, got {error:?}"
        );
        let error = store.load_raw(unsafe_name).unwrap_err();
        assert!(matches!(error, StoreError::InvalidPath { .. }));
    }
}

#[test]
fn sibling_names_match_the_proven_settings_store_layout() {
    let root = temp_root("layout");
    let store = Store::new(&root);
    let document = spec("settings.json", 1);
    store.save(&document, &body("first")).unwrap();
    store.save(&document, &body("second")).unwrap();
    assert!(root.join("settings.previous.json").is_file());
    fs::write(root.join("settings.json"), b"{broken").unwrap();
    store.load(&document).unwrap();
    let rejected: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("settings.rejected-") && name.ends_with(".json"))
        .collect();
    assert_eq!(
        rejected.len(),
        1,
        "one quarantined copy of the corrupt bytes"
    );
}

#[test]
fn repeated_corruption_never_overwrites_a_retained_copy() {
    let root = temp_root("quarantine-unique");
    let store = Store::new(&root);
    let document = spec("config.v2.json", 1);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("config.v2.json"), b"{first-corrupt").unwrap();

    let first = store.load(&document).unwrap_err();
    let first = match first {
        StoreError::Corrupt { quarantined, .. } => quarantined.expect("retained"),
        other => panic!("expected corrupt, got {other:?}"),
    };
    fs::write(root.join("config.v2.json"), b"{second-corrupt").unwrap();
    let second = store.load(&document).unwrap_err();
    let second = match second {
        StoreError::Corrupt { quarantined, .. } => quarantined.expect("retained"),
        other => panic!("expected corrupt, got {other:?}"),
    };
    assert_ne!(first, second);
    assert_eq!(read_bytes(&first), b"{first-corrupt".to_vec());
    assert_eq!(read_bytes(&second), b"{second-corrupt".to_vec());
}

#[test]
fn a_document_upgrades_once_and_is_not_re_upgraded() {
    let root = temp_root("upgrade-once");
    let document = DocumentSpec::new(
        "config.v2.json",
        Schema::with_steps(
            2,
            vec![stet_v2_store::MigrationStep {
                from: 1,
                to: 2,
                apply: |body: &mut serde_json::Map<String, Value>| {
                    let legacy = body.remove("legacy").unwrap_or(Value::Null);
                    body.insert("value".to_owned(), legacy);
                    Ok(())
                },
            }],
        )
        .unwrap(),
    )
    .unwrap();
    let store = Store::new(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.v2.json"),
        br#"{"schema":1,"legacy":"kept"}"#,
    )
    .unwrap();

    let loaded = store.load(&document).unwrap();
    assert_eq!(loaded.schema, 2);
    assert_eq!(loaded.migrated_from, Some(1));
    assert_eq!(loaded.body["value"], "kept");
    assert!(loaded.body.get("legacy").is_none());
    assert_eq!(loaded.warning.unwrap().kind, WarningKind::Migrated);

    store.save(&document, &loaded.body).unwrap();
    assert_eq!(read_json(&root.join("config.v2.json"))["schema"], 2);
    let reloaded = store.load(&document).unwrap();
    assert!(reloaded.migrated_from.is_none());
    assert!(reloaded.warning.is_none());
}

#[test]
fn identical_corrupt_bytes_reuse_existing_quarantine_copy() {
    let root = temp_root("corrupt-dedup");
    let document = spec("config.v2.json", 1);
    let store = Store::new(&root);
    fs::create_dir_all(&root).unwrap();

    let count_rejected = || {
        let mut rejected: Vec<std::path::PathBuf> = fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.contains(".rejected-"))
            })
            .collect();
        rejected.sort();
        rejected
    };

    fs::write(root.join("config.v2.json"), b"{corrupt-same").unwrap();
    assert!(store.load(&document).is_err());
    let first = count_rejected();
    assert_eq!(first.len(), 1);

    assert!(store.load(&document).is_err());
    let second = count_rejected();
    assert_eq!(
        second, first,
        "re-reading identical corrupt bytes must reuse the existing quarantine sibling"
    );

    fs::write(root.join("config.v2.json"), b"{corrupt-different").unwrap();
    assert!(store.load(&document).is_err());
    let third = count_rejected();
    assert_eq!(
        third.len(),
        2,
        "distinct corrupt payloads still keep separate quarantine siblings"
    );
}
