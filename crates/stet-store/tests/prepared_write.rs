mod common;

use std::fs;
use stet_v2_store::{Store, StoreError, WritePolicy};

#[test]
fn an_exclusive_write_reports_the_bytes_actually_published() {
    let root = common::temp_root("prepared-byte-report");
    fs::create_dir_all(&root).unwrap();
    let store = Store::new(&root);
    let report = store.save_raw_with_new_staging("first", b"abc").unwrap();
    assert_eq!(report.bytes, 3);
    assert_eq!(fs::read(report.path).unwrap(), b"abc");
    let prepared = store.begin_new_raw("second").unwrap();
    let report = prepared.commit(b"four").unwrap();
    assert_eq!(report.bytes, 4);
    assert_eq!(fs::read(report.path).unwrap(), b"four");
}

#[test]
fn a_prepared_write_honors_the_write_budget_when_bytes_arrive() {
    for prepare_first in [false, true] {
        let root = common::temp_root("prepared-write-budget");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("current"), b"original").unwrap();
        let store = Store::with_policy(&root, WritePolicy::new().with_staging_budget(1));
        let result = if prepare_first {
            store.begin_new_raw("current").unwrap().commit(b"abc")
        } else {
            store.save_raw_with_new_staging("current", b"abc")
        };
        assert!(
            matches!(result, Err(StoreError::DiskFull { .. })),
            "{result:?}"
        );
        assert_eq!(fs::read(root.join("current")).unwrap(), b"original");
        assert_eq!(fs::read(root.join("current.new")).unwrap(), b"a");
    }
}

#[test]
fn document_quota_preserves_current_for_both_entry_points() {
    for prepare_first in [false, true] {
        let root = common::temp_root("prepared-document-quota");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("current"), b"original").unwrap();
        let store = Store::with_policy(&root, WritePolicy::new().with_max_document_bytes(2));
        let result = if prepare_first {
            store.begin_new_raw("current").unwrap().commit(b"abc")
        } else {
            store.save_raw_with_new_staging("current", b"abc")
        };
        assert!(
            matches!(result, Err(StoreError::QuotaExceeded { .. })),
            "{result:?}"
        );
        assert_eq!(fs::read(root.join("current")).unwrap(), b"original");
        if prepare_first {
            assert_eq!(fs::read(root.join("current.new")).unwrap(), b"");
        } else {
            assert!(
                !root.join("current.new").exists(),
                "known oversized input must fail before staging creation"
            );
        }
    }
}
