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
fn oversized_current_is_quarantined_not_parsed() {
    let root = temp_root("oversized");
    let store = Store::with_policy(&root, WritePolicy::new().with_max_document_bytes(64));
    let document = spec("config.v2.json", 1);
    fs::create_dir_all(&root).unwrap();
    let oversized = format!(r#"{{"schema":1,"padding":"{}"}}"#, "x".repeat(128));
    fs::write(root.join("config.v2.json"), &oversized).unwrap();

    let error = store.load(&document).unwrap_err();
    let StoreError::Corrupt {
        detail,
        quarantined,
        ..
    } = error
    else {
        panic!("expected a typed corrupt outcome");
    };
    assert!(detail.contains("above the 64-byte limit"));
    assert_eq!(
        read_bytes(&quarantined.expect("retained")),
        oversized.as_bytes().to_vec()
    );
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
