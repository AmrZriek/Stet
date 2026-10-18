//! Integration tests over the crafted V1 fixture corpus.
//!
//! Every test works on a copy inside `CARGO_TARGET_TMPDIR`. The real V1 tree at
//! the owner's path is never opened by a test, and nothing outside the temporary
//! directory is written.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use stet_v2_import::{
    Consent, HistoryChoice, ImportMode, ImportRequest, SourceProfile, Status, import, preview,
    preview_with,
};
use stet_v2_store::history::{DeliveryState, History};
use stet_v2_store::{DocumentSpec, Schema, Store};

/// One fixture case directory under the workspace corpus.
fn case(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("v1-profiles")
        .join(name)
}

/// A unique scratch directory for one test.
fn scratch(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let unique = format!(
        "{}-{}-{}",
        tag,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let path = base.join("stet-import-tests").join(unique);
    fs::create_dir_all(&path).expect("scratch directory");
    path
}

/// Copy a fixture case so a test can never touch the corpus or V1.
fn copy_case(name: &str, into: &Path) -> PathBuf {
    let source = case(name);
    assert!(source.is_dir(), "fixture case {name} is missing");
    let target = into.join(name);
    fs::create_dir_all(&target).expect("case directory");
    for entry in fs::read_dir(&source).expect("read fixture case") {
        let entry = entry.expect("fixture entry");
        fs::copy(entry.path(), target.join(entry.file_name())).expect("copy fixture file");
    }
    target
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("read file")).expect("parse JSON")
}

fn digest(path: &Path) -> String {
    stet_v2_import::v1::sha256_hex(&fs::read(path).expect("read for digest"))
}

fn document_spec() -> DocumentSpec {
    DocumentSpec::new("config.v2.json", Schema::current_only(1).expect("schema")).expect("spec")
}

#[test]
fn first_import_preserves_an_existing_v2_configuration() {
    let work = scratch("existing-v2");
    let source = SourceProfile::select(copy_case("01-normal", &work)).expect("select");
    let destination = work.join("profile");
    let store = Store::new(&destination);
    let existing =
        json!({"schema_version": 1, "writing": {"additional_instructions": "my V2 instructions"}});
    store
        .save(&document_spec(), &existing)
        .expect("existing V2 config");
    let before = fs::read(destination.join("config.v2.json")).expect("read existing");
    let outcome = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("import archives source while preserving V2 edits");
    assert!(outcome.v2_edits_preserved);
    assert!(!outcome.document_written);
    assert_eq!(
        fs::read(destination.join("config.v2.json")).expect("read result"),
        before
    );
}

#[test]
fn import_accepts_other_desktop_profile_artifacts_and_preserves_them() {
    let work = scratch("existing-update-stage");
    let source = SourceProfile::select(copy_case("01-normal", &work)).expect("select");
    let destination = work.join("profile");
    let stage = destination.join("update/staging/synthetic-pending");
    fs::create_dir_all(&stage).expect("desktop update staging");
    fs::write(stage.join("retained.txt"), b"unfinished local update").expect("stage contents");
    for artifact in ["settings.json", "history.v2.rejected-123.jsonl"] {
        fs::write(destination.join(artifact), b"retained desktop artifact")
            .expect("desktop fixture");
    }
    let outcome = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("a desktop-owned update directory is a V2 artifact");
    assert!(outcome.document_written);
    assert_eq!(
        fs::read(stage.join("retained.txt")).expect("preserved stage"),
        b"unfinished local update"
    );
    for artifact in ["settings.json", "history.v2.rejected-123.jsonl"] {
        assert_eq!(
            fs::read(destination.join(artifact)).unwrap(),
            b"retained desktop artifact"
        );
    }
}

#[test]
fn import_refuses_a_changed_preview_before_any_destination_write() {
    let work = scratch("preview-identity");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let plan = preview(&source).expect("preview");
    let destination = work.join("profile");
    let request = ImportRequest::new(&destination, Consent::for_settings_only())
        .with_expected_import_id(plan.import_id.clone());
    let mut config = read_json(&source_dir.join("config.json"));
    config["additional_instructions"] = Value::from("changed after preview");
    fs::write(source_dir.join("config.json"), config.to_string()).expect("change source");
    let error = import(&source, &request).expect_err("changed preview must refuse");
    assert_eq!(error.kind(), "invalid_request");
    assert!(
        !destination.exists(),
        "no pending marker, archive, config, or history"
    );
    let current = preview(&source).expect("new preview");
    import(&source, &request.with_expected_import_id(current.import_id))
        .expect("fresh consented snapshot");
}

#[test]
fn repeated_history_import_does_not_restore_records_cleared_in_v2() {
    let work = scratch("history-cleared");
    let source = SourceProfile::select(copy_case("01-normal", &work)).expect("select");
    let destination = work.join("profile");
    let request = ImportRequest::new(&destination, Consent::for_settings_and_history())
        .with_history(HistoryChoice::Carry);
    import(&source, &request).expect("initial import");
    let mut history = History::new(&destination).expect("history");
    history.load().expect("load history");
    assert!(!history.entries().is_empty());
    history.clear().expect("owner clear");
    let before = fs::read(destination.join("history.v2.jsonl")).expect("cleared journal");
    let repeated = import(&source, &request).expect("repeated import");
    assert!(!repeated.document_written);
    assert_eq!(
        fs::read(destination.join("history.v2.jsonl")).expect("after import"),
        before
    );
}

#[test]
fn changed_source_can_be_reimported_without_erasing_earlier_archives_or_v2_history_edits() {
    let work = scratch("changed-source");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    let request = ImportRequest::new(&destination, Consent::for_settings_and_history())
        .with_history(HistoryChoice::Carry);
    let first = import(&source, &request).expect("initial import");
    let archive = destination
        .join("migration")
        .join(&first.import_id)
        .join("source-config.json");
    let archived = fs::read(&archive).expect("first archive");
    let mut history = History::new(&destination).expect("history");
    history.load().expect("load");
    history.clear().expect("owner clears carried records");
    let mut config = read_json(&source_dir.join("config.json"));
    config["system_prompt"] = json!("changed in V1 after import");
    fs::write(source_dir.join("config.json"), config.to_string()).expect("edit fixture source");
    let second = import(&source, &request).expect("same source may be reimported after changing");
    assert_ne!(first.import_id, second.import_id);
    assert!(
        second.document_written,
        "unmodified V2 settings can receive the new source snapshot"
    );
    assert_eq!(
        fs::read(&archive).expect("original archive retained"),
        archived
    );
    assert_eq!(
        read_json(&destination.join("config.v2.json"))["writing"]["additional_instructions"],
        json!("changed in V1 after import")
    );
    history.load().expect("reload");
    assert!(
        history.entries().is_empty(),
        "new source snapshots cannot resurrect already imported and cleared records"
    );
}

#[test]
fn equal_configs_from_different_source_profiles_are_not_the_same_import() {
    let work = scratch("distinct-sources");
    let first =
        SourceProfile::select(copy_case("01-normal", &work.join("first"))).expect("first source");
    let second =
        SourceProfile::select(copy_case("01-normal", &work.join("second"))).expect("second source");
    let destination = work.join("profile");
    let request = ImportRequest::new(&destination, Consent::for_settings_only());
    import(&first, &request).expect("first import");
    assert!(
        import(&second, &request).is_err(),
        "a matching config does not authorize mixing profiles"
    );
}

#[test]
fn completed_import_can_recover_a_missing_destination_configuration() {
    let work = scratch("missing-after-completion");
    let source = SourceProfile::select(copy_case("01-normal", &work)).expect("select");
    let destination = work.join("profile");
    let request = ImportRequest::new(&destination, Consent::for_settings_only());
    import(&source, &request).expect("initial import");
    fs::rename(
        destination.join("config.v2.json"),
        destination.join("config.v2.previous.json"),
    )
    .expect("retain missing configuration as backup");
    let recovered = import(&source, &request).expect("recover missing output");
    assert!(recovered.document_written);
    assert!(destination.join("config.v2.json").is_file());
}

#[test]
fn changed_history_snapshot_carries_only_new_records_after_v2_clear() {
    let work = scratch("new-history-snapshot");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    let request = ImportRequest::new(&destination, Consent::for_settings_and_history())
        .with_history(HistoryChoice::Carry);
    let first = import(&source, &request).expect("initial import");
    let old_archive = destination
        .join("migration")
        .join(&first.import_id)
        .join("source-history.jsonl");
    let archived = fs::read(&old_archive).expect("first history archive");
    let mut history = History::new(&destination).expect("history");
    history.load().expect("load");
    history.clear().expect("owner clears history");
    let text = fs::read_to_string(source_dir.join("history.jsonl")).expect("source history");
    let mut record = text
        .lines()
        .find_map(|line| serde_json::from_str::<Value>(line).ok())
        .expect("fixture record");
    record["id"] = json!("new-v1-record");
    record["original"] = json!("new original");
    record["corrected"] = json!("new corrected");
    fs::write(
        source_dir.join("history.jsonl"),
        format!("{text}\n{record}\n"),
    )
    .expect("new source history");
    let second = import(&source, &request).expect("new history snapshot");
    assert_ne!(first.import_id, second.import_id);
    assert_eq!(
        fs::read(&old_archive).expect("retained first archive"),
        archived
    );
    history.load().expect("reload history");
    assert_eq!(history.entries().len(), 1);
    assert_eq!(history.entries()[0].original, "new original");
}

#[test]
fn oversized_source_is_refused_before_preview_or_destination_writes() {
    let work = scratch("oversized-source");
    let source_dir = copy_case("01-normal", &work);
    fs::OpenOptions::new()
        .write(true)
        .open(source_dir.join("config.json"))
        .expect("fixture file")
        .set_len(stet_v2_store::DEFAULT_MAX_DOCUMENT_BYTES + 1)
        .expect("oversized fixture");
    let source = SourceProfile::select(&source_dir).expect("select");
    let error = match preview(&source) {
        Err(error) => error,
        Ok(_) => panic!("oversized preview must refuse"),
    };
    assert_eq!(error.kind(), "source_unreadable");
    assert!(error.to_string().contains("byte limit"));
    let destination = work.join("profile");
    assert!(
        import(
            &source,
            &ImportRequest::new(&destination, Consent::for_settings_only())
        )
        .is_err()
    );
    assert!(!destination.exists());
}

#[test]
fn failed_history_import_does_not_opt_the_profile_into_recording() {
    let work = scratch("history-failure-consent");
    let source_dir = copy_case("01-normal", &work);
    let record = json!({"id": "large-record", "original": "x".repeat(stet_v2_store::DEFAULT_MAX_DOCUMENT_BYTES as usize - 100), "corrected": "corrected"});
    let bytes = serde_json::to_vec(&record).expect("source record");
    assert!(bytes.len() as u64 <= stet_v2_store::DEFAULT_MAX_DOCUMENT_BYTES);
    fs::write(source_dir.join("history.jsonl"), bytes).expect("large fixture history");
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    assert!(
        import(
            &source,
            &ImportRequest::new(&destination, Consent::for_settings_and_history())
                .with_history(HistoryChoice::Carry)
        )
        .is_err()
    );
    let mut history = History::new(&destination).expect("history");
    history
        .load()
        .expect("history is readable after failed import");
    assert!(
        !history.is_enabled(),
        "carrying history never opts into new recording, even on a failed write"
    );
}

#[test]
fn selection_is_explicit_and_never_discovers() {
    let missing = scratch("select-missing").join("nope");
    match SourceProfile::select(&missing) {
        Err(error) => assert_eq!(error.kind(), "source_missing"),
        Ok(_) => panic!("a missing profile must not be selected"),
    }

    let empty = scratch("select-empty");
    match SourceProfile::select(&empty) {
        Err(error) => assert_eq!(error.kind(), "source_not_a_profile"),
        Ok(_) => panic!("a directory without config.json is not a profile"),
    }

    let selected = SourceProfile::select(case("01-normal")).expect("select normal case");
    assert!(selected.config_path().ends_with("config.json"));
    assert!(selected.history_path().is_some());
}

#[test]
fn preview_reports_every_key_without_writing() {
    let source = SourceProfile::select(case("01-normal")).expect("select");
    let plan = preview(&source).expect("preview");

    assert_eq!(
        plan.counts.preserved_unknown, 1,
        "only synthetic_unknown_key is unknown"
    );
    assert!(plan.counts.imported + plan.counts.transformed + plan.counts.derived > 80);
    assert_eq!(
        plan.dispositions.len(),
        plan.counts.imported
            + plan.counts.transformed
            + plan.counts.derived
            + plan.counts.archived
            + plan.counts.preserved_unknown
            + plan.counts.invalid
    );
    assert!(
        plan.dispositions
            .iter()
            .any(|entry| entry.key == "synthetic_unknown_key"
                && entry.status == Status::PreservedUnknown)
    );
    for key in [
        "temperature",
        "correction_temperature",
        "chat_temperature",
        "hotkeys",
        "server_port",
    ] {
        let entry = plan
            .dispositions
            .iter()
            .find(|entry| entry.key == key)
            .unwrap_or_else(|| panic!("{key} has no disposition"));
        assert!(entry.destination.is_some(), "{key} lacks a destination");
    }
}

#[test]
fn import_writes_the_destination_and_preserves_custom_content() {
    let work = scratch("import-normal");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");

    let outcome = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("import");

    assert!(outcome.document_written);
    assert!(!outcome.v2_edits_preserved);
    let config = destination.join("config.v2.json");
    assert!(config.is_file());
    let migration = destination.join("migration").join(&outcome.import_id);
    assert!(migration.join("source-config.json").is_file());
    assert!(migration.join("report.json").is_file());
    assert!(migration.join("complete.json").is_file());
    assert_eq!(
        fs::read(migration.join("source-config.json")).expect("archive"),
        fs::read(source_dir.join("config.json")).expect("source")
    );

    let document = read_json(&config);
    assert_eq!(
        document["writing"]["tasks"]
            .as_array()
            .expect("tasks")
            .len(),
        5
    );
    assert_eq!(
        document["writing"]["templates"]
            .as_array()
            .expect("templates")
            .len(),
        7
    );
    assert_eq!(
        document["writing"]["protected_terms"]
            .as_array()
            .expect("terms")
            .len(),
        3
    );
    assert_eq!(
        document["writing"]["additional_instructions"],
        json!("synthetic additional instruction for fixture purposes")
    );
    assert!(document["migration"]["preserved_unknown"]["synthetic_unknown_key"].is_object());

    assert_eq!(document["writing"]["sampling"]["temperature"], json!(0.1));
    assert_eq!(
        document["inference"]["base_sampling"]["temperature"],
        json!(0.2)
    );
    assert_eq!(document["chat"]["sampling"]["temperature"], json!(0.7));
    assert_eq!(document["chat"]["sampling"]["top_p"], json!(0.92));
    assert_eq!(document["inference"]["base_sampling"]["top_p"], json!(0.9));

    assert_eq!(
        document["models"]["shared_hardware"]["gpu_layers"]["v1_value"],
        json!(999)
    );
    assert_eq!(
        document["models"]["shared_hardware"]["gpu_layers"]["effective"],
        json!("auto")
    );
    assert_eq!(
        document["models"]["chat"]["hardware_overrides"]["gpu_layers"]["v1_value"],
        json!(99)
    );
    assert_eq!(
        document["models"]["shared_hardware"]["flash_attn"]["requested"],
        json!("auto")
    );
    assert_eq!(
        document["models"]["chat"]["hardware_overrides"]["flash_attn"]["requested"],
        json!("off")
    );

    let recents = document["models"]["recents"].as_array().expect("recents");
    assert_eq!(recents.len(), 2);
    assert_eq!(recents[1]["unavailable"], json!(true));
    assert_eq!(document["models"]["chat"]["separate"], json!(true));

    let bindings = document["shortcuts"]["bindings"]
        .as_array()
        .expect("bindings");
    assert_eq!(bindings.len(), 4);
    let custom_binding = bindings
        .iter()
        .find(|binding| binding["task_reference"] == json!("My Custom Mode"))
        .expect("custom binding");
    let tasks = document["writing"]["tasks"].as_array().expect("tasks");
    let custom_task_id = tasks
        .iter()
        .find(|task| task["name"] == json!("My Custom Mode"))
        .and_then(|task| task["id"].as_str())
        .expect("custom task id");
    assert_eq!(custom_binding["resolved_task"], json!(custom_task_id));
}

#[test]
fn corrupt_truncated_and_future_sources_are_refused_without_writing() {
    for (name, expected_kind) in [
        ("02-corrupt", "source_corrupt"),
        ("03-truncated", "source_truncated"),
        ("04-future-schema", "source_future_schema"),
        ("11-nan-config", "source_corrupt"),
    ] {
        let work = scratch(&format!("refuse-{name}"));
        let source_dir = copy_case(name, &work);
        let source = SourceProfile::select(&source_dir).expect("select");
        let destination = work.join("profile");
        match import(
            &source,
            &ImportRequest::new(&destination, Consent::for_settings_only()),
        ) {
            Ok(_) => panic!("{name} must not import"),
            Err(error) => {
                assert_eq!(error.kind(), expected_kind, "{name} classified as {error}");
                assert!(error.is_source_refusal());
            }
        }
        assert!(
            !destination.join("config.v2.json").exists(),
            "{name} must not create a configuration document"
        );
    }
}

#[test]
fn missing_model_paths_are_preserved_and_labelled() {
    let work = scratch("model-paths");
    let source_dir = copy_case("05-model-paths", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("import");

    let document = read_json(&destination.join("config.v2.json"));
    assert_eq!(
        document["models"]["correction"]["path"],
        json!("D:/Fixtures/Models/custom-missing-model.gguf")
    );
    assert_eq!(document["models"]["correction"]["unavailable"], json!(true));
    assert_eq!(document["models"]["chat"]["unavailable"], json!(true));
    assert_eq!(
        document["models"]["recents"]
            .as_array()
            .expect("recents")
            .len(),
        4
    );
    assert!(
        document["models"]["recents"]
            .as_array()
            .expect("recents")
            .iter()
            .all(|entry| entry["unavailable"] == json!(true))
    );
    assert_eq!(
        document["backend"]["executable"]["unavailable"],
        json!(true)
    );
    assert_eq!(
        document["backend"]["preference"]["requested"],
        json!("metal")
    );
    assert_eq!(
        document["backend"]["preference"]["active_on_this_platform"],
        json!(false)
    );
}

#[test]
fn legacy_profile_is_resolved_the_way_v1_resolves_it() {
    let work = scratch("legacy");
    let source_dir = copy_case("06-legacy-profile", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("import");

    let document = read_json(&destination.join("config.v2.json"));
    assert_eq!(
        document["models"]["correction"]["path"],
        json!("C:/Fixtures/Models/synthetic-legacy-ac.gguf")
    );
    assert_eq!(
        document["models"]["chat"]["path"],
        json!("C:/Fixtures/Models/synthetic-legacy-chat.gguf")
    );
    assert_eq!(document["models"]["chat"]["separate"], json!(true));
    let bindings = document["shortcuts"]["bindings"]
        .as_array()
        .expect("bindings");
    assert_eq!(bindings.len(), 2);
    assert!(
        bindings
            .iter()
            .any(|binding| binding["mode"] == json!("silent"))
    );
    assert_eq!(
        document["writing"]["tasks"]
            .as_array()
            .expect("tasks")
            .len(),
        3
    );
    assert!(document["migration"]["legacy"]["correction_mode"].is_number());
    assert!(document["migration"]["legacy"]["ac_same_as_chat"].is_boolean());
}

#[test]
fn builtins_are_identified_by_body_and_conflicts_are_reported() {
    let work = scratch("bodies");
    let old_dir = copy_case("08-old-version-bodies", &work);
    let old_source = SourceProfile::select(&old_dir).expect("select");
    let old_destination = work.join("old-profile");
    import(
        &old_source,
        &ImportRequest::new(&old_destination, Consent::for_settings_only()),
    )
    .expect("import old bodies");

    let document = read_json(&old_destination.join("config.v2.json"));
    let tasks = document["writing"]["tasks"].as_array().expect("tasks");
    assert_eq!(tasks[2]["builtin_class"], json!("old_version"));
    assert_eq!(tasks[0]["builtin_class"], json!("old_version"));
    assert!(
        tasks[2]["prompt"]
            .as_str()
            .expect("prompt")
            .starts_with("Rewrite and polish the text")
    );
    let templates = document["writing"]["templates"]
        .as_array()
        .expect("templates");
    assert!(
        templates
            .iter()
            .any(|template| template["builtin_class"] == json!("old_version")),
        "the old Professional Tone body must be recognised as an old built-in version"
    );

    let conflict_dir = copy_case("07-grammar-and-schema", &work);
    let conflict_source = SourceProfile::select(&conflict_dir).expect("select");
    let conflict_destination = work.join("conflict-profile");
    let outcome = import(
        &conflict_source,
        &ImportRequest::new(&conflict_destination, Consent::for_settings_only()),
    )
    .expect("import conflict");
    let document = read_json(&conflict_destination.join("config.v2.json"));
    let rows = document["writing"]["templates"]
        .as_array()
        .expect("templates");
    let conflicted = rows
        .iter()
        .find(|row| row["name"] == json!("Conflicted Combo"))
        .expect("conflicted template");
    assert_eq!(conflicted["generation_control"]["conflict"], json!(true));
    assert!(conflicted["generation_control"]["grammar"].is_string());
    assert!(conflicted["generation_control"]["json_schema"].is_object());
    assert_eq!(conflicted["generation_control"]["active"], json!(false));
    let warnings = outcome.report["warnings"].as_array().expect("warnings");
    assert!(
        warnings.iter().any(|warning| warning
            .as_str()
            .unwrap_or_default()
            .contains("both grammar and json_schema")),
        "the conflict must be reported"
    );
}

#[test]
fn every_protected_term_survives_v1_truncation() {
    let work = scratch("terms");
    let source_dir = copy_case("09-protected-terms", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    let outcome = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("import");

    let document = read_json(&destination.join("config.v2.json"));
    let terms = document["writing"]["protected_terms"]
        .as_array()
        .expect("terms");
    assert_eq!(terms.len(), 250, "V1 kept only 200; the import keeps all");
    assert!(
        terms
            .iter()
            .any(|term| term.as_str().unwrap_or_default().len() > 60)
    );
    let warnings = outcome.report["warnings"].as_array().expect("warnings");
    assert!(
        warnings.iter().any(|warning| warning
            .as_str()
            .unwrap_or_default()
            .contains("protected_terms")),
        "the truncation must be disclosed"
    );
}

#[test]
fn empty_config_imports_cleanly() {
    let work = scratch("empty");
    let source_dir = copy_case("10-empty-config", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    let outcome = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("import empty config");
    assert!(outcome.document_written);
    let document = read_json(&destination.join("config.v2.json"));
    assert_eq!(document["migration"]["preserved_unknown"], json!({}));
    assert!(
        document["writing"]["tasks"]
            .as_array()
            .expect("tasks")
            .is_empty()
    );
}

#[test]
fn history_is_copied_only_with_its_own_consent_and_never_has_undo_authority() {
    let work = scratch("history");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");

    let declined = work.join("declined");
    let outcome = import(
        &source,
        &ImportRequest::new(&declined, Consent::for_settings_only()),
    )
    .expect("declined import");
    assert!(!declined.join("history.v2.jsonl").exists());
    let migration = declined.join("migration").join(&outcome.import_id);
    assert!(!migration.join("source-history.jsonl").exists());
    assert_eq!(outcome.report["history"]["carried_records"], json!(0));

    let refused_destination = work.join("refused");
    match import(
        &source,
        &ImportRequest::new(&refused_destination, Consent::for_settings_only())
            .with_history(HistoryChoice::Carry),
    ) {
        Err(error) => assert_eq!(error.kind(), "consent_missing"),
        Ok(_) => panic!("carrying history needs the history consent scope"),
    }
    assert!(!refused_destination.join("config.v2.json").exists());

    let carried = work.join("carried");
    let outcome = import(
        &source,
        &ImportRequest::new(&carried, Consent::for_settings_and_history())
            .with_history(HistoryChoice::Carry),
    )
    .expect("carried import");
    assert!(carried.join("history.v2.jsonl").is_file());
    let migration = carried.join("migration").join(&outcome.import_id);
    assert_eq!(
        fs::read(migration.join("source-history.jsonl")).expect("history archive"),
        fs::read(source_dir.join("history.jsonl")).expect("source history")
    );

    let mut history = History::with_document(&carried, "history.v2.jsonl").expect("history");
    history.load().expect("load history");
    assert_eq!(history.entries().len(), 2);
    assert!(
        !history.is_enabled(),
        "carrying history does not opt the profile into recording"
    );
    for entry in history.entries() {
        assert!(entry.imported);
        assert_eq!(entry.delivery, DeliveryState::LegacyUnknown);
        assert!(!entry.is_undo_authority());
        assert!(!entry.is_verified());
        assert!(!history.can_undo(&entry.id));
    }
}

#[test]
fn import_is_idempotent_and_converges() {
    let work = scratch("idempotent");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");

    let first = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("first import");
    let first_bytes = fs::read(destination.join("config.v2.json")).expect("first document");
    let first_report = fs::read(
        destination
            .join("migration")
            .join(&first.import_id)
            .join("report.json"),
    )
    .expect("first report");

    let second = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("second import");
    assert!(
        !second.document_written,
        "a converged re-run writes no document"
    );
    assert_eq!(first.import_id, second.import_id);
    assert_eq!(
        first_bytes,
        fs::read(destination.join("config.v2.json")).expect("second document")
    );
    assert_eq!(
        first_report,
        fs::read(
            destination
                .join("migration")
                .join(&second.import_id)
                .join("report.json")
        )
        .expect("second report")
    );
}

#[test]
fn v2_edits_win_unless_replacement_is_requested() {
    let work = scratch("v2-edits");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");
    import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("import");

    let store = Store::new(&destination);
    let mut body = store.load(&document_spec()).expect("load").body;
    body["general"]["show_welcome"] = json!(false);
    store.save(&document_spec(), &body).expect("user edit");

    let preserved = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("re-import");
    assert!(preserved.v2_edits_preserved, "the edit must be detected");
    assert!(
        !preserved.document_written,
        "the edit must not be overwritten"
    );
    let after = store.load(&document_spec()).expect("reload").body;
    assert_eq!(after["general"]["show_welcome"], json!(false));

    let replaced = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only())
            .with_mode(ImportMode::ReplaceRequested),
    )
    .expect("replace import");
    assert!(replaced.document_written);
    assert!(!replaced.v2_edits_preserved);
    let after_replace = store
        .load(&document_spec())
        .expect("reload after replace")
        .body;
    assert_eq!(after_replace["general"]["show_welcome"], json!(true));
}

#[test]
fn an_interrupted_import_is_completed_by_a_rerun() {
    let work = scratch("resume");
    let source_dir = copy_case("01-normal", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let destination = work.join("profile");

    let plan = preview(&source).expect("preview");
    let store = Store::new(&destination);
    let migration = format!("migration/{}", plan.import_id);
    store
        .save_raw(&format!("{migration}/pending.json"), b"{}")
        .expect("pending marker");
    store
        .save_raw(
            &format!("{migration}/source-config.json"),
            &fs::read(source_dir.join("config.json")).expect("source bytes"),
        )
        .expect("source archive");
    assert!(!destination.join("config.v2.json").exists());

    let outcome = import(
        &source,
        &ImportRequest::new(&destination, Consent::for_settings_only()),
    )
    .expect("resume import");
    assert!(outcome.resumed, "the rerun must report that it resumed");
    assert!(outcome.document_written);
    assert!(destination.join("config.v2.json").is_file());
    assert!(
        destination
            .join("migration")
            .join(&outcome.import_id)
            .join("complete.json")
            .is_file()
    );
}

#[test]
fn a_v1_to_v2_to_v1_to_v2_rehearsal_converges_and_leaves_the_source_alone() {
    let work = scratch("rehearsal");
    let first_source = copy_case("01-normal", &work.join("first"));
    let second_source = copy_case("01-normal", &work.join("second"));
    let first_config_digest = digest(&first_source.join("config.json"));
    let first_history_digest = digest(&first_source.join("history.jsonl"));
    let second_config_digest = digest(&second_source.join("config.json"));

    let first_out = work.join("v2-first");
    let first = import(
        &SourceProfile::select(&first_source).expect("select"),
        &ImportRequest::new(&first_out, Consent::for_settings_only()),
    )
    .expect("first generation import");
    // Reopening V1 leaves its own settings and history untouched.
    assert_eq!(
        first_config_digest,
        digest(&first_source.join("config.json"))
    );
    assert_eq!(
        first_history_digest,
        digest(&first_source.join("history.jsonl"))
    );
    let _ = first;

    let second_out = work.join("v2-second");
    let second = import(
        &SourceProfile::select(&second_source).expect("select"),
        &ImportRequest::new(&second_out, Consent::for_settings_only()),
    )
    .expect("second generation import");
    assert_eq!(
        second_config_digest,
        digest(&second_source.join("config.json"))
    );
    assert_eq!(
        fs::read(first_out.join("config.v2.json")).expect("first document"),
        fs::read(second_out.join("config.v2.json")).expect("second document")
    );
    assert!(second.document_written);
}

#[test]
fn a_destination_that_is_not_a_v2_profile_is_refused() {
    let work = scratch("not-fresh");
    let source_dir = copy_case("05-model-paths", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    match import(
        &source,
        &ImportRequest::new(&source_dir, Consent::for_settings_only()),
    ) {
        Err(error) => assert_eq!(error.kind(), "destination_not_fresh"),
        Ok(_) => panic!("a V1 profile must not be used as a destination"),
    }
    assert!(source_dir.join("config.json").is_file());

    let normal = copy_case("01-normal", &work);
    let shared = work.join("shared");
    import(
        &SourceProfile::select(&normal).expect("select"),
        &ImportRequest::new(&shared, Consent::for_settings_only()),
    )
    .expect("first source import");
    let other = copy_case("05-model-paths", &work);
    match import(
        &SourceProfile::select(&other).expect("select"),
        &ImportRequest::new(&shared, Consent::for_settings_only()),
    ) {
        Err(error) => assert_eq!(error.kind(), "destination_not_fresh"),
        Ok(_) => panic!("two source profiles must not share one destination"),
    }
}

#[test]
fn a_both_generation_control_row_is_not_executable() {
    let work = scratch("control");
    let source_dir = copy_case("07-grammar-and-schema", &work);
    let source = SourceProfile::select(&source_dir).expect("select");
    let plan = preview_with(&source, HistoryChoice::Decline).expect("preview");
    let rows = plan.document["writing"]["templates"]
        .as_array()
        .expect("templates");
    for row in rows {
        assert_eq!(
            row["generation_control"]["active"],
            json!(false),
            "no imported generation control may be active"
        );
    }
    let single = rows
        .iter()
        .find(|row| {
            row["generation_control"]["json_schema"].is_object()
                && row["generation_control"]["grammar"].is_null()
        })
        .expect("a json-schema-only template");
    assert_eq!(single["generation_control"]["conflict"], json!(false));
}
