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
    let mut saw_full = false;
    for index in 0..(per_file * MAX_FILES + 4) {
        match log
            .append_record(&padded_record(&format!("rotation-{index}"), padding))
            .unwrap()
        {
            AppendOutcome::Written { .. } => written += 1,
            AppendOutcome::Full { reason } => {
                saw_full = true;
                assert!(reason.contains("full"));
            }
            AppendOutcome::RecordTooLarge { .. } => panic!("record fits a file"),
        }
    }
    assert!(written >= per_file, "enough records were written to rotate");
    assert!(
        saw_full,
        "the log stops visibly once all three files are full"
    );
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
    assert!(
        retained.contains("rotation-0"),
        "the oldest file was rotated, not deleted"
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
fn content_diagnostics_are_off_by_default_and_stop_visibly_when_full() {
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
    let mut saw_stop = false;
    for index in 0..400 {
        if let RecordOutcome::Stopped { reason } = diagnostics
            .record(&padded_record(&format!("fill-{index}"), padding))
            .unwrap()
        {
            assert!(reason.contains("full"));
            assert_eq!(diagnostics.stopped(), Some(reason.as_str()));
            saw_stop = true;
            break;
        }
    }
    assert!(
        saw_stop,
        "content diagnostics stop visibly when all files are full"
    );
    let files = diagnostics
        .export_redacted()
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("# file "))
        .count();
    assert!(files > 0);
    let before = diagnostics.export_redacted().unwrap();
    assert_eq!(
        diagnostics
            .record(&padded_record("after-stop", padding))
            .unwrap(),
        RecordOutcome::Stopped {
            reason: diagnostics.stopped().unwrap().to_owned()
        }
    );
    assert_eq!(
        diagnostics.export_redacted().unwrap(),
        before,
        "a stopped log keeps its existing records unchanged"
    );
    assert!(root.join("corrections.1.jsonl").is_file());
    assert!(root.join("corrections.2.jsonl").is_file());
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
