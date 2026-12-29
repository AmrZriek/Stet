//! Routine-record content exclusion, bounded rotation and redacted diagnostics export.

mod common;

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use stet_v2_store::diagnostics::{
    AppendOutcome, BoundedLog, ContentDiagnostics, FieldError, MAX_FILE_BYTES, MAX_FILES,
    RecordOutcome, RoutineLog, RoutineOutcome, RoutineRecord, redact_line, redact_value,
};

use common::temp_root;

/// A record big enough that rotation is reachable in a handful of appends.
fn padded_record(label: &str, padding: usize) -> Value {
    json!({
        "id": label,
        "original": format!("original text for {label}"),
        "padding": "x".repeat(padding),
    })
}

fn bounded_log(root: &Path) -> BoundedLog {
    BoundedLog::new(root, "corrections.jsonl").unwrap()
}

#[test]
fn structured_response_schemas_cannot_leak_source_words_as_keys() {
    let record = json!({"body":{"response_format":{"json_schema":{"schema":{
        "properties":{"privateword":{"type":"string"}},"required":["privateword"]
    }}}},"event":"request"});
    let redacted = redact_value(&record).to_string();
    assert!(!redacted.contains("privateword"));
    assert!(redacted.contains("redacted response_format"));
    assert!(redacted.contains("request"));
}

#[cfg(windows)]
#[test]
fn diagnostic_reads_and_exports_refuse_links_including_dangling_slots() {
    for dangling in [false, true] {
        for rotated in [false, true] {
            let root = temp_root("diagnostic-read-link");
            fs::create_dir_all(&root).unwrap();
            let outside = temp_root("diagnostic-read-target");
            fs::create_dir_all(&outside).unwrap();
            let target = outside.join("private.jsonl");
            let original = b"{\"event\":\"outside.secret\"}\n";
            if !dangling {
                fs::write(&target, original).unwrap();
            }
            let log = bounded_log(&root);
            let entry = if rotated {
                log.rotated_path(1)
            } else {
                log.active_path()
            };
            std::os::windows::fs::symlink_file(&target, &entry).unwrap();
            assert!(matches!(
                log.read_lines(),
                Err(stet_v2_store::StoreError::InvalidPath { .. })
            ));
            let diagnostics = ContentDiagnostics::new(&root).unwrap();
            assert!(matches!(
                diagnostics.export_redacted(),
                Err(stet_v2_store::StoreError::InvalidPath { .. })
            ));
            assert!(
                fs::symlink_metadata(&entry)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            if dangling {
                assert!(!target.exists());
            } else {
                assert_eq!(fs::read(&target).unwrap(), original);
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn diagnostic_reads_refuse_an_active_writer_and_skip_oversized_retained_files() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = temp_root("diagnostic-read-stability");
    fs::create_dir_all(&root).unwrap();
    let log = bounded_log(&root);
    let active = log.active_path();
    fs::write(&active, b"{\"event\":\"inside.safe\"}\n").unwrap();
    let writer = fs::OpenOptions::new()
        .write(true)
        .share_mode(1 | 2 | 4)
        .open(&active)
        .unwrap();
    assert!(matches!(
        log.read_lines(),
        Err(stet_v2_store::StoreError::Io { .. })
    ));
    drop(writer);
    assert_eq!(log.read_lines().unwrap().len(), 1);
    let oversized = log.rotated_path(1);
    let large = fs::File::create(&oversized).unwrap();
    large.set_len(MAX_FILE_BYTES + 1).unwrap();
    drop(large);
    assert_eq!(log.read_lines().unwrap().len(), 1);
    assert_eq!(fs::metadata(&oversized).unwrap().len(), MAX_FILE_BYTES + 1);
    assert!(
        bounded_log(&temp_root("diagnostic-never-created"))
            .read_lines()
            .unwrap()
            .is_empty()
    );
}

#[cfg(windows)]
#[test]
fn diagnostic_append_and_clear_never_mutate_a_link_target() {
    for hard_link in [false, true] {
        let root = temp_root("diagnostic-linked-file");
        fs::create_dir_all(&root).unwrap();
        let outside = temp_root("diagnostic-link-target");
        fs::create_dir_all(&outside).unwrap();
        let target = outside.join("private.bin");
        fs::write(&target, b"private bytes stay unchanged").unwrap();
        let active = root.join("corrections.jsonl");
        if hard_link {
            fs::hard_link(&target, &active).unwrap();
        } else {
            std::os::windows::fs::symlink_file(&target, &active).unwrap();
        }
        let log = bounded_log(&root);
        assert!(matches!(
            log.append_line(b"new record\n"),
            Err(stet_v2_store::StoreError::InvalidPath { .. })
        ));
        assert!(matches!(
            log.truncate_all(),
            Err(stet_v2_store::StoreError::InvalidPath { .. })
        ));
        assert_eq!(fs::read(&target).unwrap(), b"private bytes stay unchanged");
        assert_eq!(fs::read(&active).unwrap(), b"private bytes stay unchanged");
    }
}

#[cfg(windows)]
#[test]
fn log_rotation_refuses_a_dangling_link_slot_without_overwriting_any_entry() {
    let root = temp_root("diagnostic-occupied-rotation");
    fs::create_dir_all(&root).unwrap();
    let log = bounded_log(&root);
    let active = log.active_path();
    let original = vec![b'x'; MAX_FILE_BYTES as usize - 1];
    fs::write(&active, &original).unwrap();
    let slot = log.rotated_path(1);
    let missing = root.join("not-created.bin");
    std::os::windows::fs::symlink_file(&missing, &slot).unwrap();
    assert!(!slot.exists(), "exercise the dangling-entry case");
    assert!(log.append_line(b"new record\n").is_err());
    assert_eq!(fs::read(&active).unwrap(), original);
    assert!(
        fs::symlink_metadata(&slot)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!missing.exists());
    assert!(!log.rotated_path(2).exists());
}

#[test]
fn a_routine_record_cannot_carry_content() {
    const SECRET: &str = "The owners secret payload 12345";
    let record = RoutineRecord::new("correction.completed", RoutineOutcome::Completed)
        .unwrap()
        .count("records", 1)
        .unwrap()
        .duration_ms("generation", 1_234)
        .unwrap()
        .reason("ok")
        .unwrap();
    let serialized = record.to_json().to_string();
    assert!(!serialized.contains(SECRET));
    assert!(!serialized.to_lowercase().contains("secret"));
    let value = record.to_json();
    assert_eq!(value["event"], "correction.completed");
    assert_eq!(value["outcome"], "completed");
    assert_eq!(value["counts"]["records"], 1);
    assert_eq!(value["durations_ms"]["generation"], 1_234);
    for key in ["original", "corrected", "text", "prompt", "path"] {
        assert!(value.get(key).is_none(), "{key} must not be representable");
    }
}

#[test]
fn routine_field_names_and_codes_refuse_free_text() {
    const SECRET: &str = "The owners secret payload 12345";
    assert_eq!(
        RoutineRecord::new(SECRET, RoutineOutcome::Completed).unwrap_err(),
        FieldError::NotACode {
            field: "event".to_owned(),
            value_chars: SECRET.chars().count()
        }
    );
    let record = RoutineRecord::new("capture.completed", RoutineOutcome::Completed).unwrap();
    assert_eq!(
        record.clone().count(SECRET, 1).unwrap_err(),
        FieldError::NotACode {
            field: "count".to_owned(),
            value_chars: SECRET.chars().count()
        }
    );
    assert!(record.clone().reason("C:\\Users\\amr").is_err());
    assert!(record.duration_ms("", 1).is_err());
    assert!(RoutineRecord::new("", RoutineOutcome::Failed).is_err());
    assert!(RoutineRecord::new("Capture Completed", RoutineOutcome::Failed).is_err());
}

#[test]
fn routine_records_go_to_a_bounded_log_and_survive_a_reread() {
    let root = temp_root("diag-routine");
    let log = RoutineLog::new(&root).unwrap();
    let record = RoutineRecord::new("capture.completed", RoutineOutcome::Completed)
        .unwrap()
        .count("formats", 3)
        .unwrap();
    assert!(matches!(
        log.record(&record).unwrap(),
        AppendOutcome::Written { file: 0, .. }
    ));
    let lines = log.read_lines().unwrap();
    assert_eq!(lines.len(), 1);
    let value: Value = serde_json::from_str(&lines[0].text).unwrap();
    assert_eq!(value["event"], "capture.completed");
    assert_eq!(value["counts"]["formats"], 3);
}

#[test]
fn rotation_keeps_three_bounded_files_and_never_splits_a_record() {
    let root = temp_root("diag-rotation");
    let log = bounded_log(&root);
    let padding = 64 * 1024;
    let record_bytes = serde_json::to_vec(&padded_record("probe", padding))
        .unwrap()
        .len() as u64
        + 1;
    let per_file = usize::try_from(MAX_FILE_BYTES / record_bytes).unwrap();
    let mut written = 0usize;
    for index in 0..(per_file * MAX_FILES + 4) {
        match log
            .append_record(&padded_record(&format!("rotation-{index}"), padding))
            .unwrap()
        {
            AppendOutcome::Written { .. } => written += 1,
            // A fixed rolling window never stops for size: the oldest file is dropped and
            // recording continues.
            AppendOutcome::Full { reason } => panic!("recording stopped: {reason}"),
            AppendOutcome::RecordTooLarge { .. } => panic!("record fits a file"),
        }
    }
    assert!(written >= per_file, "enough records were written to rotate");
    let files = log.existing_files();
    assert_eq!(files.len(), MAX_FILES);
    assert!(log.rotated_path(1).is_file());
    assert!(log.rotated_path(2).is_file());
    for (index, path) in &files {
        let length = fs::metadata(path).unwrap().len();
        assert!(*index == 0 || length > 0);
        assert!(
            length <= MAX_FILE_BYTES,
            "file {index} stays within its bound"
        );
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.is_empty());
        for line in text.lines() {
            serde_json::from_str::<Value>(line).expect("every retained line is a complete record");
        }
    }
    let retained = log
        .read_lines()
        .unwrap()
        .into_iter()
        .map(|stored| stored.text)
        .collect::<Vec<_>>()
        .join("\n");
    let last = format!("rotation-{}", per_file * MAX_FILES + 3);
    assert!(retained.contains(&last), "the newest record is always kept");
    assert!(
        !retained.contains("rotation-0\""),
        "the oldest file is deleted so the window stays at {MAX_FILES} files"
    );
}

#[test]
fn a_record_above_one_file_is_refused_without_writing() {
    let root = temp_root("diag-too-large");
    let log = bounded_log(&root);
    let outcome = log
        .append_line(&vec![b'x'; usize::try_from(MAX_FILE_BYTES).unwrap() + 16])
        .unwrap();
    assert_eq!(
        outcome,
        AppendOutcome::RecordTooLarge {
            bytes: MAX_FILE_BYTES + 16,
            limit: MAX_FILE_BYTES
        }
    );
    assert!(!root.join("corrections.jsonl").exists());
}

#[test]
fn content_diagnostics_are_off_until_enabled_and_roll_when_full() {
    let root = temp_root("diag-content");
    let mut diagnostics = ContentDiagnostics::new(&root).unwrap();
    assert!(!diagnostics.is_enabled());
    assert!(diagnostics.stopped().is_none());
    assert_eq!(
        diagnostics.record(&padded_record("off", 32)).unwrap(),
        RecordOutcome::Disabled
    );
    assert!(!root.join("corrections.jsonl").exists());

    diagnostics.enable();
    assert!(matches!(
        diagnostics.record(&padded_record("on", 32)).unwrap(),
        RecordOutcome::Written { file: 0, .. }
    ));
    let padding = 64 * 1024;
    // Filling the window must never stop recording: the oldest file is dropped instead.
    for index in 0..400 {
        assert!(
            matches!(
                diagnostics
                    .record(&padded_record(&format!("fill-{index}"), padding))
                    .unwrap(),
                RecordOutcome::Written { .. }
            ),
            "record {index} must be written by rolling"
        );
    }
    assert!(diagnostics.stopped().is_none(), "the window never fills up");
    let files = fs::read_dir(&root)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("corrections")
        })
        .count();
    assert!(
        files > 0 && files <= MAX_FILES,
        "the window stays at {MAX_FILES} files, found {files}"
    );
    assert!(root.join("corrections.1.jsonl").is_file());
    assert!(root.join("corrections.2.jsonl").is_file());
    // The newest record survives the roll even though the oldest ones were dropped.
    assert!(diagnostics.export_redacted().unwrap().contains("fill-399"));
}

#[test]
fn redacted_preview_and_export_hide_content_and_user_paths() {
    const SECRET: &str = "The owners secret payload 12345";
    let root = temp_root("diag-redaction");
    let mut diagnostics =
        ContentDiagnostics::with_document(&root, "diagnostics/corrections.jsonl").unwrap();
    diagnostics.enable();
    let record = json!({
        "id": "record-1",
        "event": "correction.completed",
        "original": SECRET,
        "corrected": format!("{SECRET} corrected"),
        "target_app": "C:\\Users\\amr\\AppData\\Roaming\\Editor",
        "detail": "a very long opaque string that should not be exported verbatim because it may hold content",
        "counts": { "changes": 2 },
        "duration_ms": 940,
    });
    diagnostics.record(&record).unwrap();

    let preview = diagnostics.preview(10).unwrap();
    assert!(!preview.contains(SECRET), "preview must not leak content");
    assert!(
        !preview.contains("C:\\Users\\amr"),
        "preview must not leak paths"
    );
    assert!(preview.contains("record-1"));
    assert!(preview.contains("correction.completed"));
    assert!(preview.contains("<redacted original:"));
    assert!(preview.contains("\"counts\":{\"changes\":2}"));

    let export = diagnostics.export_redacted().unwrap();
    assert!(!export.contains(SECRET));
    assert!(!export.contains("AppData"));
    assert!(export.contains("# file 0 line 1"));

    // The stored record itself is the owner's content; only the export redacts it.
    let stored = fs::read_to_string(root.join("diagnostics").join("corrections.jsonl")).unwrap();
    assert!(stored.contains(SECRET));
}

#[test]
fn stored_credential_fields_are_scrubbed_from_preview_and_both_export_modes() {
    let root = temp_root("diag-legacy-credentials");
    let log = BoundedLog::new(&root, "corrections.jsonl").unwrap();
    log.append_record(&json!({
        "requests": [{"Authorization":"credential-sentinel","api_key":"nested-sentinel"}],
        "original": "original-sentinel"
    }))
    .unwrap();
    let diagnostics = ContentDiagnostics::new(&root).unwrap();
    let preview = diagnostics.preview(10).unwrap();
    let redacted = diagnostics.export_redacted().unwrap();
    let full = diagnostics.export_with_redaction(false).unwrap();
    for report in [&preview, &redacted, &full] {
        assert!(!report.contains("credential-sentinel"));
        assert!(!report.contains("nested-sentinel"));
    }
    assert!(!preview.contains("original-sentinel"));
    assert!(!redacted.contains("original-sentinel"));
    assert!(full.contains("original-sentinel"));
}

#[test]
fn redaction_never_echoes_a_line_it_cannot_parse() {
    let redacted = redact_line("not json The owners secret payload 12345");
    assert!(!redacted.contains("secret"));
    assert!(redacted.contains("unparsed diagnostic line"));

    let redacted = redact_value(&json!({
        "original": "the original sentence",
        "corrected": "the corrected sentence",
        "prompt": "the system prompt body",
        "user_message": "the user message body",
        "nested": { "text": "the inner content" },
        "items": ["C:\\Users\\amr\\file.txt"],
        "ok": "fine",
    }));
    let text = redacted.to_string();
    assert!(!text.contains("the original sentence"));
    assert!(!text.contains("the corrected sentence"));
    assert!(!text.contains("the system prompt body"));
    assert!(!text.contains("the user message body"));
    assert!(!text.contains("the inner content"));
    assert!(!text.contains("C:\\Users\\amr"));
    assert!(text.contains("\"ok\":\"fine\""));
}

#[test]
fn explicit_clear_empties_the_files_and_keeps_them() {
    let root = temp_root("diag-clear");
    let mut diagnostics = ContentDiagnostics::new(&root).unwrap();
    diagnostics.enable();
    diagnostics.record(&padded_record("one", 32)).unwrap();
    assert!(root.join("corrections.jsonl").is_file());
    diagnostics.clear().unwrap();
    assert!(root.join("corrections.jsonl").is_file(), "files are kept");
    assert_eq!(
        fs::metadata(root.join("corrections.jsonl")).unwrap().len(),
        0
    );
    assert_eq!(diagnostics.preview(10).unwrap(), "");
    assert_eq!(diagnostics.export_redacted().unwrap(), "");
    assert!(diagnostics.stopped().is_none());

    diagnostics.disable();
    assert_eq!(
        diagnostics.record(&padded_record("two", 32)).unwrap(),
        RecordOutcome::Disabled
    );
}
