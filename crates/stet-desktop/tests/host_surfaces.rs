//! Integration tests over the host surface seam: the state document and the actions.
//!
//! These tests use a temporary profile root and never a window, model, clipboard or the
//! native adapter.
use serde_json::{Value, json};
use stet_v2_core::correction::{CorrectionError, CorrectionJob, Identity, WRAPPER_ID};
use stet_v2_core::protection::{ProtectionError, full_correction};
use stet_v2_desktop::models;
use stet_v2_desktop::state::{Deferred, Host, sampling_for};
use stet_v2_engine::SamplingError;

fn root(name: &str) -> std::path::PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("stet-host-{name}-{stamp}"));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn host(name: &str) -> (Host, Value) {
    let root = root(name);
    let host = Host::open(root, Some("review".into()));
    let mut view = json!({
        "job": 0, "revision": 0, "busy": false, "eligible": false,
        "capturedTask": null, "taskChanged": false, "undoAvailable": false
    });
    host.sync(&mut view, "Unloaded", None);
    (host, view)
}

#[test]
fn the_inspect_document_carries_every_frozen_surface_key() {
    let (_host, view) = host("keys");
    for key in [
        "availability",
        "availabilityReason",
        "view",
        "settings",
        "settingsPaths",
        "settingsReadonlyPaths",
        "surfaces",
        "shortcuts",
        "history",
        "chat",
        "import",
        "update",
        "tray",
        "sampling",
        "hostWarning",
    ] {
        // chunks is published by the worker on every settled run; the initial document
        // carries it too (asserted in the bin tests).
        assert!(view.get(key).is_some(), "{key} must exist");
    }
    // Arrays are never null, and the settings view hides the migration archive.
    assert!(view["surfaces"]["tasks"].is_array());
    assert!(view["history"]["entries"].is_array());
    assert!(view["settings"].get("migration").is_none());
    // Availability is canonical and modelState cannot disagree with it.
    assert_eq!(view["availability"], "Unloaded");
    assert_eq!(view["modelState"], models::model_state_alias("Unloaded"));
    // Every frozen task id is published; notes_prose is refused by policy.
    let tasks = view["surfaces"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 7);
    let notes = tasks
        .iter()
        .find(|task| task["id"] == "notes_prose")
        .unwrap();
    assert_eq!(notes["available"], false);
    assert!(
        notes["reason"]
            .as_str()
            .is_some_and(|reason| reason.to_lowercase().contains("exact reconstruction"))
    );
    // The spelling id is its own route, available in this build.
    assert!(
        tasks
            .iter()
            .any(|task| task["id"] == "spelling" && task["available"] == true)
    );
}

#[test]
fn dedicated_leaves_are_not_settable_through_settings_set() {
    let (mut host, mut view) = host("paths");
    for path in [
        "history.requested_enabled",
        "chat.session_mode",
        "writing.default_strength",
        "writing.default_template",
        "models.correction.path",
        "models.chat.path",
        "backend.executable.path",
        "history.limit",
        "inference.cache_prompt",
    ] {
        assert!(
            !host
                .settings
                .settings_paths()
                .iter()
                .any(|known| known == path),
            "{path} must not be published as settable"
        );
        assert!(
            host.action(
                &mut view,
                "settings_set",
                &json!({"path": path, "value": "x"})
            )
            .is_err(),
            "{path} must be refused"
        );
    }
    assert!(
        host.action(
            &mut view,
            "settings_set",
            &json!({"path": "general.show_welcome", "value": false})
        )
        .is_ok()
    );
}

#[test]
fn a_task_change_after_a_capture_invalidates_replace_until_rerun() {
    let (mut app, mut view) = host("invalidate");
    view["job"] = 1.into();
    view["capturedTask"] = json!("full");
    view["eligible"] = true.into();
    app.action(&mut view, "strength_select", &json!({"id": "rewrite"}))
        .unwrap();
    assert_eq!(view["eligible"], false);
    assert_eq!(view["taskChanged"], true);
    assert!(
        app.pending_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Replace stays disabled"))
    );
    // A display-only change does not invalidate a proof.
    let (mut app, mut view) = host("display");
    view["job"] = 1.into();
    view["capturedTask"] = json!("full");
    app.action(
        &mut view,
        "settings_set",
        &json!({"path": "general.show_welcome", "value": false}),
    )
    .unwrap();
    assert_eq!(view["taskChanged"], false);
    // Sampling is stored for evaluation but never invalidates commit intent.
    app.action(
        &mut view,
        "sampling_set",
        &json!({"scope": "writing", "key": "temperature", "value": 0.2}),
    )
    .unwrap();
    assert_eq!(view["taskChanged"], false);
}

#[test]
fn history_is_consent_gated_and_cleared_records_drop_the_undo_path() {
    let (mut host, mut view) = host("history");
    assert_eq!(view["history"]["enabled"], false);
    assert_eq!(view["history"]["count"], 0);
    host.action(&mut view, "history_enable", &json!({"enabled": true}))
        .unwrap();
    // main.rs publishes the state document after every surface action.
    host.sync(&mut view, "Unloaded", None);
    assert_eq!(view["history"]["enabled"], true);
    host.history
        .record("one", "full", "teh text", "the text")
        .unwrap();
    host.sync(&mut view, "Unloaded", None);
    assert_eq!(view["history"]["count"], 1);
    assert_eq!(view["history"]["entries"][0]["strengthId"], Value::Null);
    assert_eq!(view["history"]["entries"][0]["undoAuthority"], false);
    // A stale undo cannot survive an explicit history clear.
    view["undoAvailable"] = true.into();
    let deferred = host.action(&mut view, "history_clear", &json!({})).unwrap();
    assert_eq!(deferred, Some(Deferred::ClearUndo));
    assert_eq!(view["undoAvailable"], false);
    assert_eq!(view["undoCopyOriginal"], true);
    host.sync(&mut view, "Unloaded", None);
    assert_eq!(view["history"]["count"], 0);
}

#[test]
fn chat_states_are_honest_and_never_imply_an_edit_path() {
    let (mut host, mut view) = host("chat");
    // Chat is unavailable until the owned backend is ready.
    assert_eq!(view["chat"]["available"], false);
    assert!(view["chat"]["disabledReason"].is_string());
    view["availability"] = json!("Ready");
    host.sync(&mut view, "Ready", None);
    assert_eq!(view["chat"]["available"], true);
    assert!(view["chat"].get("usesSeparateModel").is_none());
    assert!(view["chat"].get("modelPath").is_some());
    let deferred = host
        .action(&mut view, "chat_send", &json!({"text": "What is this?"}))
        .unwrap();
    assert_eq!(deferred, Some(Deferred::ChatSend));
    host.sync(&mut view, "Ready", None);
    assert_eq!(view["chat"]["busy"], true);
    assert_eq!(view["chat"]["messages"][0]["role"], "user");
    // Cancellation is a token signal; a cancelled turn settles with no reply.
    host.action(&mut view, "chat_cancel", &json!({})).unwrap();
    host.chat.settle(Err("Chat cancelled.".into()));
    host.sync(&mut view, "Ready", None);
    assert_eq!(view["chat"]["busy"], false);
    assert_eq!(view["chat"]["messages"].as_array().unwrap().len(), 1);
}
#[test]
fn a_custom_strength_runs_through_the_same_protection_path() {
    let (mut app, mut view) = host("custom");
    app.action(
        &mut view,
        "strength_upsert",
        &json!({"id": "typos", "name": "Typos Only", "taskId": "full",
                "instructions": "Fix only obvious typos."}),
    )
    .unwrap();
    app.action(&mut view, "strength_select", &json!({"id": "typos"}))
        .unwrap();
    app.sync(&mut view, "Unloaded", None);
    let custom = view["surfaces"]["strengths"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "typos")
        .cloned()
        .expect("custom strength is published");
    assert_eq!(custom["available"], true);
    assert!(custom["reason"].is_null());
    let selection = app.run_selection(None).unwrap();
    assert_eq!(selection.task_id, "custom");
    assert_eq!(
        selection.instructions.as_deref(),
        Some("Fix only obvious typos.")
    );
    let options = selection.options().unwrap();
    assert_eq!(options.wrapper_id(), WRAPPER_ID);
    let document = full_correction("teh [[Order]]", &[]).unwrap();
    let mut job = CorrectionJob::with_options(
        Identity {
            job: 1,
            model: 1,
            config: 1,
        },
        document,
        options,
    );
    let identity = job.identity();
    job.begin_generation(identity).unwrap();
    assert_eq!(
        job.complete(identity, "the Order", "stop", false),
        Err(CorrectionError::Protection(ProtectionError::MarkerMismatch))
    );
}

#[test]
fn an_empty_custom_body_is_refused_with_visible_text() {
    let (mut app, mut view) = host("empty-custom");
    app.action(
        &mut view,
        "strength_upsert",
        &json!({"id": "hollow", "name": "Hollow", "taskId": "full", "instructions": ""}),
    )
    .unwrap();
    let error = app
        .action(&mut view, "strength_select", &json!({"id": "hollow"}))
        .unwrap_err();
    assert!(error.contains("no instructions") && error.contains("Settings"));
    app.settings.set_strength("hollow").unwrap();
    let error = match app.run_selection(None) {
        Ok(_) => panic!("an empty custom body must not produce a run"),
        Err(error) => error,
    };
    assert!(error.contains("no instructions"));
}

#[test]
fn default_sampling_maps_to_the_unchanged_greedy_request() {
    let (mut app, _view) = host("sampling-default");
    assert_eq!(
        sampling_for(&app.settings, "writing"),
        stet_v2_engine::Sampling::default()
    );
    app.settings
        .set("writing.sampling.temperature", json!(0.2))
        .unwrap();
    app.settings
        .set("writing.sampling.top_p", json!(0.9))
        .unwrap();
    let sampling = sampling_for(&app.settings, "writing");
    assert_eq!(sampling.temperature, Some(0.2));
    assert_eq!(sampling.top_k, None);
    assert_eq!(sampling.top_p, Some(0.9));
    assert_eq!(sampling.min_p, None);
    assert_eq!(sampling.validate(), Ok(()));
}

#[test]
fn out_of_range_stored_sampling_is_refused_rather_than_clamped() {
    let root = root("sampling-bad");
    std::fs::write(
        root.join("config.v2.json"),
        br#"{"schema":1,"writing":{"sampling":{"temperature":5.0}}}"#,
    )
    .unwrap();
    let app = Host::open(root, Some("review".into()));
    let sampling = sampling_for(&app.settings, "writing");
    assert_eq!(sampling.temperature, Some(5.0));
    assert_eq!(sampling.validate(), Err(SamplingError::Temperature));
}

#[test]
fn the_false_inactive_labels_are_gone() {
    let (mut app, mut view) = host("labels");
    app.sync(&mut view, "Unloaded", None);
    assert!(
        !view["sampling"]["writing"]["note"]
            .as_str()
            .unwrap_or_default()
            .contains("greedy in this build")
    );
    app.action(
        &mut view,
        "additional_instructions_set",
        &json!({"text": "Prefer British spelling."}),
    )
    .unwrap();
    let notice = app.pending_notice.clone().unwrap_or_default();
    assert!(notice.contains("appended to the next correction request"));
    assert!(!notice.contains("does not apply"));
    let selection = app.run_selection(None).unwrap();
    assert_eq!(selection.additional, "Prefer British spelling.");
    assert_eq!(
        selection.options().unwrap().wrapper_id(),
        stet_v2_core::correction::WRAPPER_WITH_INSTRUCTION_ID
    );
    let notes = view["surfaces"]["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|task| task["id"] == "notes_prose")
        .unwrap();
    assert_eq!(notes["available"], false);
    assert!(
        notes["reason"]
            .as_str()
            .is_some_and(|reason| reason.to_lowercase().contains("exact reconstruction"))
    );
}

#[test]
fn a_custom_template_runs_verbatim_through_options_custom() {
    let (mut app, mut view) = host("custom-template");
    app.action(
        &mut view,
        "template_upsert",
        &json!({"id": "memo", "name": "Memo", "instructions": "Turn this into a short memo."}),
    )
    .unwrap();
    app.action(&mut view, "template_select", &json!({"id": "memo"}))
        .unwrap();
    app.sync(&mut view, "Unloaded", None);
    let custom = view["surfaces"]["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == "memo")
        .unwrap();
    assert_eq!(custom["available"], true);
    let selection = app.run_selection(None).unwrap();
    assert_eq!(selection.task_id, "custom");
    assert_eq!(
        selection.instructions.as_deref(),
        Some("Turn this into a short memo.")
    );
    assert_eq!(selection.options().unwrap().wrapper_id(), WRAPPER_ID);
}
