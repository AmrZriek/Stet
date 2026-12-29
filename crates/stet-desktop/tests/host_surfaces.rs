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
fn empty_custom_instructions_are_refused_before_creating_a_selectable_row() {
    for action in ["strength_upsert", "template_upsert"] {
        let (mut host, mut view) = host(action);
        let original = host.settings.view();
        let result = host.action(
            &mut view,
            action,
            &json!({"name":"Empty instruction", "taskId":"full", "instructions":"   \n"}),
        );
        assert!(result.is_err(), "{action} must refuse an empty instruction");
        assert_eq!(host.settings.view(), original);
    }
}

#[test]
fn built_in_instruction_overrides_run_exactly_and_reset_after_reopening() {
    let (mut host, mut view) = host("builtin-instruction-overrides");
    for (action, id, task_id, group) in [
        ("strength_upsert", "full", "full", "strengths"),
        ("template_upsert", "notes", "notes_prose", "templates"),
    ] {
        let body = "  My exact instructions é 👩🏽‍💻.\n";
        host.action(
            &mut view,
            action,
            &json!({"id":id,"name":"My name","taskId":task_id,"instructions":body}),
        )
        .unwrap();
        host.sync(&mut view, "Unloaded", None);
        let row = view["surfaces"][group]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap();
        assert_eq!(row["instructions"], body);
        let default = row["defaultInstructions"].as_str().unwrap().to_owned();
        assert_ne!(default, body);
        let reopened = Host::open(host.root.clone(), Some("review".into()));
        let selection = reopened.run_selection(Some(task_id)).unwrap();
        assert_eq!(selection.instructions.as_deref(), Some(body));
        let proof = CorrectionJob::with_options(
            Identity {
                job: 1,
                model: 1,
                config: 1,
            },
            full_correction("teh text", &[]).unwrap(),
            selection.options().unwrap(),
        );
        assert!(proof.messages().system.starts_with(body));
        assert_eq!(proof.structured_notes(), task_id == "notes_prose");
        host.action(
            &mut view,
            action,
            &json!({"id":id,"name":"Default","taskId":task_id,"instructions":default}),
        )
        .unwrap();
        let reopened = Host::open(host.root.clone(), Some("review".into()));
        assert!(
            reopened
                .run_selection(Some(task_id))
                .unwrap()
                .instructions
                .is_none()
        );
        assert_eq!(models::task_route(task_id).unwrap().body(), default);
    }
}

#[test]
fn template_reruns_keep_the_selected_body_and_original_line_breaks() {
    let (host, mut view) = host("template-rerun");
    let original = "teh first line.\n\nSecond line.\nThird line.\n\n\n";
    let mut previous = CorrectionJob::new(
        Identity {
            job: 1,
            model: 1,
            config: 1,
        },
        full_correction(original, &[]).unwrap(),
    );
    previous
        .complete(previous.identity(), original, "stop", false)
        .unwrap();
    for (template_id, _, task_id) in models::TEMPLATES {
        let selection = host
            .rerun_selection(&view, &json!({"templateId":template_id}))
            .unwrap();
        assert_eq!(selection.task_id, task_id);
        let mut rerun = selection.prepare_rerun(&previous, 2).unwrap();
        assert!(
            rerun
                .messages()
                .system
                .starts_with(models::task_route(task_id).unwrap().body())
        );
        assert!(rerun.messages().user.contains(original));
        view["capturedTask"] = json!(task_id);
        view["capturedTemplate"] = json!(template_id);
        view["capturedStrength"] = json!("full");
        let repeated = host.rerun_selection(&view, &json!({})).unwrap();
        assert_eq!(repeated.task_id, task_id);
        assert_eq!(repeated.template_id.as_deref(), Some(template_id));
        if task_id != "notes_prose" {
            assert!(
                rerun
                    .complete(
                        rerun.identity(),
                        "the first line. Second line. Third line.",
                        "stop",
                        false
                    )
                    .is_err()
            );
            let mut retry = repeated.prepare_rerun(&previous, 3).unwrap();
            retry
                .complete(
                    retry.identity(),
                    &original.replacen("teh", "the", 1),
                    "stop",
                    false,
                )
                .unwrap();
            assert_eq!(retry.corrected().unwrap().matches('\n').count(), 6);
        }
    }
    // An explicit strength overrides a saved template, rather than silently using it.
    let mut host = host;
    host.settings.set_template(Some("notes")).unwrap();
    let selection = host
        .rerun_selection(&view, &json!({"strengthId":"full"}))
        .unwrap();
    assert_eq!(selection.task_id, "full");
    assert!(selection.template_id.is_none());
    view["job"] = json!(1);
    view["capturedTask"] = json!("dictation");
    view["capturedTemplate"] = json!("dictation");
    view["capturedStrength"] = json!("full");
    host.action(
        &mut view,
        "additional_instructions_set",
        &json!({"text":"Keep the owner's vocabulary."}),
    )
    .unwrap();
    assert_eq!(
        host.rerun_selection(&view, &json!({})).unwrap().task_id,
        "dictation",
        "editing instructions must not switch a captured template to the saved default"
    );
    host.action(&mut view, "strength_select", &json!({"id":"rewrite"}))
        .unwrap();
    assert_eq!(
        host.rerun_selection(&view, &json!({})).unwrap().task_id,
        "rewrite",
        "explicit Settings selection changes remain effective"
    );
}

#[test]
fn request_traces_are_live_separate_ram_views_and_chat_clear_releases_them() {
    let (mut host, mut view) = host("request-inspection");
    let writing = std::sync::Arc::new(std::sync::Mutex::new(vec![
        json!({"body":{"messages":[{"role":"user","content":"é 🧪"}]}}),
    ]));
    host.writing_requests = Some(writing.clone());
    host.chat_requests = Some(std::sync::Arc::new(std::sync::Mutex::new(vec![
        json!({"body":"chat only"}),
    ])));
    host.sync(&mut view, "Ready", None);
    assert_eq!(
        view["modelRequests"]["writing"][0]["body"]["messages"][0]["content"],
        "é 🧪"
    );
    writing
        .lock()
        .unwrap()
        .push(json!({"endpoint":"/tokenize"}));
    host.sync(&mut view, "Ready", None);
    assert_eq!(
        view["modelRequests"]["writing"].as_array().unwrap().len(),
        2
    );
    host.action(&mut view, "chat_clear", &json!({})).unwrap();
    host.sync(&mut view, "Ready", None);
    assert!(view["modelRequests"]["chat"].is_null());
    assert_eq!(
        view["modelRequests"]["writing"].as_array().unwrap().len(),
        2
    );
    assert!(
        Host::open(host.root.clone(), None)
            .writing_requests
            .is_none()
    );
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
    // Every task is published, including owner-approved structured Notes generation.
    let tasks = view["surfaces"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 7);
    let notes = tasks
        .iter()
        .find(|task| task["id"] == "notes_prose")
        .unwrap();
    assert_eq!(notes["available"], true);
    assert!(notes["reason"].is_null());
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
fn lifecycle_leaves_are_settable_and_reject_out_of_range_periods() {
    let (mut host, mut view) = host("lifecycle-settings");
    for path in [
        "models.correction.autoload",
        "models.correction.keep_loaded",
        "models.correction.idle_seconds",
        "models.chat.keep_loaded",
        "models.chat.idle_seconds",
    ] {
        assert!(
            host.settings
                .settings_paths()
                .iter()
                .any(|known| known == path),
            "{path} must be published as settable"
        );
    }
    host.action(
        &mut view,
        "settings_set",
        &json!({"path": "models.correction.autoload", "value": false}),
    )
    .unwrap();
    host.action(
        &mut view,
        "settings_set",
        &json!({"path": "models.correction.idle_seconds", "value": 45}),
    )
    .unwrap();
    host.action(
        &mut view,
        "settings_set",
        &json!({"path": "models.chat.keep_loaded", "value": true}),
    )
    .unwrap();
    host.sync(&mut view, "Unloaded", None);
    assert_eq!(view["settings"]["models"]["correction"]["autoload"], false);
    assert_eq!(view["settings"]["models"]["correction"]["idle_seconds"], 45);
    assert_eq!(view["settings"]["models"]["chat"]["keep_loaded"], true);
    // The range is enforced by the same action, and a refused write changes nothing.
    for refused in [json!(0), json!(29), json!(86_401), json!(45.5), json!("60")] {
        assert!(
            host.action(
                &mut view,
                "settings_set",
                &json!({"path": "models.chat.idle_seconds", "value": refused})
            )
            .is_err(),
            "{refused} must be refused"
        );
    }
    assert_eq!(view["settings"]["models"]["chat"]["idle_seconds"], 60);
    // Path leaves still require their dedicated action.
    assert!(
        host.action(
            &mut view,
            "settings_set",
            &json!({"path": "models.correction.path", "value": "C:/model.gguf"})
        )
        .is_err()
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
    // A configured chat needs a server and a model, not a loaded one: the turn loads it itself.
    assert_eq!(view["chat"]["available"], false);
    assert!(view["chat"]["disabledReason"].is_string());
    let server = host.root.join("llama-server.exe");
    let model = host.root.join("model.gguf");
    std::fs::write(&server, b"stub").unwrap();
    std::fs::write(&model, b"stub").unwrap();
    host.settings.set_paths(&server, &model).unwrap();
    view["original"] = json!("The selected source.");
    host.sync(&mut view, "Unloaded", None);
    // Configured but not loaded: sending is allowed because a turn starts it, and the state
    // says Unloaded rather than claiming a ready model.
    assert_eq!(view["chat"]["available"], true);
    assert_eq!(view["chat"]["modelState"], "Unloaded");
    assert!(view["chat"].get("usesSeparateModel").is_none());
    assert!(view["chat"].get("modelPath").is_some());
    host.sync(&mut view, "Ready", None);
    assert_eq!(view["chat"]["modelState"], "Ready");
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
    assert_eq!(view["chat"]["error"], "Chat cancelled.");
}

#[test]
fn a_separate_chat_backend_is_available_while_the_correction_model_is_unloaded() {
    let (mut host, mut view) = host("chat-separate");
    let server = host.root.join("llama-server.exe");
    let correction = host.root.join("correction.gguf");
    let chat = host.root.join("chat.gguf");
    for path in [&server, &correction, &chat] {
        std::fs::write(path, b"stub").unwrap();
    }
    host.settings.set_paths(&server, &correction).unwrap();
    host.settings.set_chat_model(Some(&chat)).unwrap();
    view["original"] = json!("A selected sentence.");
    host.sync(&mut view, "Unloaded", None);
    assert_eq!(view["chat"]["available"], true);
    assert_eq!(view["chat"]["modelState"], "Unloaded");
    assert_eq!(
        host.action(&mut view, "chat_send", &json!({"text": "Explain this"}))
            .unwrap(),
        Some(Deferred::ChatSend)
    );
    // The worker reports the separate chat process loaded; correction stays unloaded.
    host.chat_loaded = true;
    host.sync(&mut view, "Unloaded", None);
    assert_eq!(view["availability"], "Unloaded");
    assert_eq!(view["chat"]["modelState"], "Ready");
}

#[test]
fn busy_chat_rejects_another_send_without_mutating_the_conversation() {
    let (mut host, mut view) = host("chat-busy");
    let server = host.root.join("llama-server.exe");
    let model = host.root.join("correction.gguf");
    for path in [&server, &model] {
        std::fs::write(path, b"stub").unwrap();
    }
    host.settings.set_paths(&server, &model).unwrap();
    view["availability"] = json!("Ready");
    view["original"] = json!("Selected text 😀");
    host.action(&mut view, "chat_send", &json!({"text": "Explain this"}))
        .unwrap();
    let messages = host.chat.messages.clone();
    assert!(
        host.action(&mut view, "chat_send", &json!({"text": "Second message"}))
            .is_err()
    );
    assert!(host.action(&mut view, "chat_clear", &json!({})).is_err());
    assert_eq!(host.chat.messages, messages);
    assert!(
        host.chat
            .turns("Answer.")
            .to_string()
            .contains("Selected text 😀")
    );
    host.chat.stream.push_str("Partial answer");
    host.sync(&mut view, "Ready", None);
    assert_eq!(view["chat"]["stream"], "Partial answer");
    host.chat_cancel.cancel();
    assert!(host.chat_cancel.is_cancelled());
}

#[test]
fn fractional_top_k_is_refused_without_rounding_or_saving() {
    let (mut host, mut view) = host("fractional-top-k");
    let before = host.settings.body().clone();
    assert!(
        host.action(
            &mut view,
            "sampling_set",
            &json!({"scope":"writing", "key":"top_k", "value":1.5})
        )
        .is_err()
    );
    assert_eq!(host.settings.body(), &before);
}

#[test]
fn a_failed_chat_mode_save_preserves_the_conversation_and_mode() {
    let (mut host, mut view) = host("chat-mode-save-failure");
    for text in ["first", "second"] {
        host.chat.push_user(text).unwrap();
        host.chat.push_assistant("answer");
    }
    let before = host.chat.messages.clone();
    let root = host.root.clone();
    std::fs::rename(&root, root.with_extension("preserved")).unwrap();
    std::fs::write(&root, b"not a directory").unwrap();
    assert!(
        host.action(&mut view, "chat_mode_set", &json!({"conversation":false}))
            .is_err()
    );
    assert!(host.chat.conversation);
    assert_eq!(host.chat.messages, before);
}

#[test]
fn editing_imported_instructions_keeps_constraints_and_never_executes_them_implicitly() {
    let (mut host, mut view) = host("preserve-imported-constraints");
    host.settings.set_tasks(vec![json!({"id":"imported", "name":"Imported", "prompt":"Original body", "builtin_class":"user_content", "generation_control":{"grammar":"root ::= \"x\""}, "unknown_source_field":42})]).unwrap();
    host.settings.set_strength("imported").unwrap();
    assert!(host.run_selection(None).is_err());
    assert!(
        host.action(&mut view, "strength_select", &json!({"id":"imported"}))
            .is_err()
    );
    host.action(
        &mut view,
        "strength_upsert",
        &json!({"id":"imported", "name":"Edited", "taskId":"full", "instructions":"New body"}),
    )
    .unwrap();
    let stored = host.settings.tasks();
    assert_eq!(stored[0]["generation_control"]["grammar"], "root ::= \"x\"");
    assert_eq!(stored[0]["unknown_source_field"], 42);
    assert_eq!(stored[0]["prompt"], "New body");
    assert!(host.run_selection(None).is_err());
    for (name, action) in [("Full", "strength_upsert"), ("Notes", "template_upsert")] {
        assert!(
            host.action(
                &mut view,
                action,
                &json!({"name":name,"taskId":"full","instructions":"Do something"})
            )
            .is_err()
        );
    }
}

#[test]
fn changing_loaded_model_paths_is_refused_before_settings_change() {
    let (mut host, mut view) = host("loaded-paths");
    view["availability"] = json!("Ready");
    let before = host.settings.body().clone();
    assert!(
        host.action(
            &mut view,
            "paths_set",
            &json!({"server":"other.exe", "model":"other.gguf"})
        )
        .is_err()
    );
    assert_eq!(host.settings.body(), &before);
}

#[test]
fn a_retained_proof_does_not_freeze_the_model_file_selection() {
    let (mut host, mut view) = host("retained-proof-paths");
    let server = host.root.join("llama-server.exe");
    let model = host.root.join("another.gguf");
    std::fs::write(&server, b"").unwrap();
    std::fs::write(&model, b"").unwrap();
    let server_text = server.to_string_lossy().into_owned();
    let model_text = model.to_string_lossy().into_owned();

    // The refused correction is still open (job 3): choosing another file is exactly what the
    // owner needs, and it neither starts nor loads the model.
    view["job"] = json!(3);
    host.action(
        &mut view,
        "paths_set",
        &json!({"server": server_text, "model": model_text}),
    )
    .expect("an unloaded model accepts a new file with the proof retained");
    assert_eq!(
        host.settings.correction_path().as_deref(),
        Some(model_text.as_str())
    );
    host.action(
        &mut view,
        "recents_use",
        &json!({"path": model_text, "kind": "correction"}),
    )
    .expect("a recent pick is a path write, not a load");
    assert_eq!(
        host.settings.correction_path().as_deref(),
        Some(model_text.as_str())
    );
    host.action(
        &mut view,
        "hardware_set",
        &json!({"key": "gpu_layers", "value": 5}),
    )
    .expect("a refused review can choose hardware for its recovery load");
    view["corrected"] = json!("An admitted correction");
    assert!(
        host.action(
            &mut view,
            "hardware_set",
            &json!({"key": "gpu_layers", "value": 6})
        )
        .is_err()
    );

    // The process owns the files while it is coming up, running or stopping.
    for availability in ["Ready", "Loading", "Stopping"] {
        let before = host.settings.body().clone();
        let mut view = view.clone();
        view["availability"] = json!(availability);
        assert!(
            host.action(
                &mut view,
                "paths_set",
                &json!({"server": server_text, "model": model_text})
            )
            .is_err(),
            "{availability} must wait for Unload"
        );
        assert_eq!(
            host.settings.body(),
            &before,
            "{availability} changed settings"
        );
    }
}

fn registered(
    requests: Vec<stet_v2_desktop::hotkeys::BindingRequest>,
    applied: bool,
) -> stet_v2_desktop::hotkeys::BindingUpdate {
    stet_v2_desktop::hotkeys::BindingUpdate {
        applied,
        status: "fixture".into(),
        error: (!applied).then(|| "OS conflict".into()),
        statuses: requests
            .into_iter()
            .map(|request| stet_v2_desktop::hotkeys::BindingStatus {
                id: request.id,
                binding: request.binding,
                conflict: None,
            })
            .collect(),
    }
}

#[test]
fn shortcut_registration_is_confirmed_before_saving_and_conflicts_keep_previous_values() {
    let (mut host, _view) = host("shortcut-transaction");
    let before = std::fs::read(host.root.join("config.v2.json")).unwrap();
    let path = host.root.join("config.v2.json");
    let args = json!({"id":"review", "binding":"Ctrl+F9", "mode":"panel", "taskId":"full"});
    host.shortcut_update("shortcut_set", &args, |requests| {
        assert_eq!(std::fs::read(&path).unwrap(), before);
        Ok(registered(requests, true))
    })
    .unwrap();
    assert_eq!(host.settings.bindings()[0]["binding"], "Ctrl+F9");
    let saved = std::fs::read(&path).unwrap();
    let mut conflicting = args.clone();
    conflicting["binding"] = json!("Alt+F9");
    assert!(
        host.shortcut_update("shortcut_set", &conflicting, |requests| Ok(registered(
            requests, false
        )))
        .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(host.settings.bindings()[0]["binding"], "Ctrl+F9");
}

#[test]
fn a_shortcut_save_failure_rolls_back_the_os_table_and_settings() {
    let (mut host, _view) = host("shortcut-save-failure");
    let previous = host.settings.bindings();
    let root = host.root.clone();
    let preserved = root.with_extension("preserved");
    let mut calls = Vec::new();
    let result = host.shortcut_update(
        "shortcut_set",
        &json!({"id":"review", "binding":"Ctrl+F9", "mode":"panel", "taskId":"full"}),
        |requests| {
            if calls.is_empty() {
                std::fs::rename(&root, &preserved).unwrap();
                std::fs::write(&root, b"not a directory").unwrap();
            }
            calls.push(requests.clone());
            Ok(registered(requests, true))
        },
    );
    assert!(result.is_err());
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0][0].binding, "Ctrl+F9");
    assert_eq!(calls[1][0].binding, "F9");
    assert_eq!(host.settings.bindings(), previous);
    assert_eq!(host.shortcut_status[0].binding, "F9");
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
    // An imported or older profile may retain an empty row even though the UI
    // now refuses creating one. It stays visible, unavailable and unexecutable.
    app.settings.set_tasks(vec![json!({"id": "hollow", "name": "Hollow", "task": "full", "prompt": "", "builtin_class":"custom"})]).unwrap();
    let surfaces = models::surfaces(&app.settings);
    let row = surfaces["strengths"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "hollow")
        .unwrap();
    assert_eq!(row["available"], false);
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
fn catalog_sampling_is_explicit_scoped_and_persisted_without_changing_paths() {
    let (mut app, mut view) = host("catalog-sampling");
    let paths = app.settings.body()["models"].clone();
    let chat = app.settings.body()["chat"].clone();
    app.action(
        &mut view,
        "sampling_preset",
        &json!({"scope":"writing","id":"stetlm-1.7b-q4"}),
    )
    .unwrap();
    assert_eq!(app.settings.sampling_leaves("writing"), (0.1, 1, 1.0, 0.0));
    assert_eq!(app.settings.body()["chat"], chat);
    assert_eq!(app.settings.body()["models"], paths);
    let reopened = Host::open(app.root.clone(), Some("review".into()));
    assert_eq!(
        reopened.settings.sampling_leaves("writing"),
        (0.1, 1, 1.0, 0.0)
    );
    app.action(
        &mut view,
        "sampling_preset",
        &json!({"scope":"writing","id":"stetlm-1.7b-q8"}),
    )
    .unwrap();
    assert_eq!(app.settings.sampling_leaves("writing"), (0.1, 1, 1.0, 0.0));
}

#[test]
fn invalid_or_retired_catalog_sampling_never_changes_the_profile() {
    let (mut app, mut view) = host("invalid-catalog-sampling");
    let before = app.settings.body().clone();
    for args in [
        json!({"scope":"writing","id":"gemma-provisional"}),
        json!({"scope":"writing","id":"swift-control"}),
        json!({"scope":"writing","id":"qwen2b-family"}),
        json!({"scope":"general","id":"stetlm-1.7b-q4"}),
    ] {
        assert!(app.action(&mut view, "sampling_preset", &args).is_err());
        assert_eq!(app.settings.body(), &before);
    }
    assert!(
        app.settings
            .set_sampling("writing", f64::NAN, 20, 0.95, 0.0)
            .is_err()
    );
    assert_eq!(app.settings.body(), &before);
}

#[test]
fn a_failed_sampling_save_restores_all_four_values_together() {
    let (mut app, mut view) = host("sampling-save-failure");
    app.settings
        .set_sampling("writing", 0.2, 40, 0.8, 0.05)
        .unwrap();
    let before = app.settings.body().clone();
    let root = app.root.clone();
    std::fs::rename(&root, root.with_extension("preserved")).unwrap();
    std::fs::write(&root, b"not a directory").unwrap();
    assert!(
        app.action(
            &mut view,
            "sampling_preset",
            &json!({"scope":"writing","id":"stetlm-1.7b-q4"}),
        )
        .is_err()
    );
    assert_eq!(
        app.settings.sampling_leaves("writing"),
        (0.2, 40, 0.8, 0.05)
    );
    assert_eq!(app.settings.body(), &before);
}

#[test]
fn update_publication_is_gated_and_unavailable_without_an_installed_layout() {
    let (mut app, mut view) = host("update-gates");
    view["busy"] = true.into();
    assert!(
        app.action(&mut view, "update_install", &json!({})).is_err(),
        "a busy correction must block update publication"
    );
    view["busy"] = false.into();
    assert!(
        app.action(&mut view, "update_install", &json!({})).is_err(),
        "no verified staged payload exists"
    );
    assert!(
        app.action(&mut view, "update_restart", &json!({})).is_err(),
        "an uninstalled test host cannot restart into an installed version"
    );
    app.action(&mut view, "update_check", &json!({}))
        .expect("check reports an honest unavailable state");
    assert!(app.update.view()["error"].is_string());
    assert_eq!(app.update.view()["restartRequired"], false);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_update_gate_allows_an_idle_loaded_model_but_refuses_an_active_review() {
    let (app, mut view) = host("macos-update-gate");
    view["availability"] = "Ready".into();
    view["job"] = 0.into();
    view["busy"] = false.into();
    assert!(
        app.require_installed_update_idle(&view).is_ok(),
        "a loaded idle model must not block the macOS swap/restart flow"
    );
    view["job"] = 7.into();
    assert!(
        app.require_installed_update_idle(&view).is_err(),
        "an open review still blocks update publication"
    );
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
    assert_eq!(notes["available"], true);
    assert!(notes["reason"].is_null());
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

#[test]
fn hardware_requests_save_exactly_and_generic_settings_cannot_bypass_the_load_gate() {
    let (mut app, mut view) = host("hardware-launch");
    for (key, value) in [
        ("gpu_layers", json!(0)),
        ("flash_attn", json!(true)),
        ("flash_attn", json!("auto")),
    ] {
        app.action(&mut view, "hardware_set", &json!({"key":key,"value":value}))
            .unwrap();
        assert_eq!(app.settings.body()["models"]["shared_hardware"][key], value);
    }
    let before = app.settings.body().clone();
    for (key, value) in [
        ("gpu_layers", json!(-1)),
        ("gpu_layers", json!(1.5)),
        ("flash_attn", json!("bad")),
    ] {
        assert!(
            app.action(&mut view, "hardware_set", &json!({"key":key,"value":value}))
                .is_err()
        );
        assert_eq!(app.settings.body(), &before);
    }
    view["availability"] = json!("Ready");
    assert!(
        app.action(
            &mut view,
            "hardware_set",
            &json!({"key":"gpu_layers","value":4})
        )
        .is_err()
    );
    assert!(
        app.action(
            &mut view,
            "settings_set",
            &json!({"path":"models.shared_hardware.gpu_layers","value":4})
        )
        .is_err()
    );
    assert_eq!(app.settings.body(), &before);
    let reopened = stet_v2_desktop::settings_store::SettingsDocument::open(&app.settings.root);
    assert_eq!(
        reopened.body()["models"]["shared_hardware"]["gpu_layers"],
        0
    );
    assert_eq!(
        reopened.body()["models"]["shared_hardware"]["flash_attn"],
        "auto"
    );
}

#[test]
fn a_shortcut_custom_choice_runs_its_exact_stored_body_frozen_at_invocation() {
    let (mut app, mut view) = host("shortcut-custom");
    app.action(
        &mut view,
        "strength_upsert",
        &json!({"id": "typos", "name": "Typos Only", "taskId": "full",
                "instructions": "Fix only obvious typos."}),
    )
    .unwrap();
    app.action(
        &mut view,
        "template_upsert",
        &json!({"id": "memo", "name": "Memo", "instructions": "Turn this into a short memo."}),
    )
    .unwrap();
    let default_strength = app.settings.default_strength();
    let default_template = app.settings.default_template();

    let strength = app.run_selection(Some("typos")).unwrap();
    assert_eq!(strength.task_id, "custom");
    assert_eq!(strength.strength_id, "typos");
    assert_eq!(strength.template_id, None);
    assert_eq!(
        strength.instructions.as_deref(),
        Some("Fix only obvious typos.")
    );
    assert_eq!(strength.options().unwrap().wrapper_id(), WRAPPER_ID);

    // The body is captured, not re-read from the profile after the shortcut starts.
    app.action(
        &mut view,
        "strength_upsert",
        &json!({"id": "typos", "name": "Typos Only", "taskId": "full",
                "instructions": "A later body."}),
    )
    .unwrap();
    assert_eq!(
        strength.instructions.as_deref(),
        Some("Fix only obvious typos.")
    );
    assert_eq!(
        app.run_selection(Some("typos"))
            .unwrap()
            .instructions
            .as_deref(),
        Some("A later body.")
    );

    let template = app.run_selection(Some("memo")).unwrap();
    assert_eq!(template.task_id, "custom");
    assert_eq!(template.template_id.as_deref(), Some("memo"));
    assert_eq!(
        template.instructions.as_deref(),
        Some("Turn this into a short memo.")
    );
    assert_eq!(template.options().unwrap().wrapper_id(), WRAPPER_ID);
    // A per-invocation shortcut override never rewrites the persisted selection.
    assert_eq!(app.settings.default_strength(), default_strength);
    assert_eq!(app.settings.default_template(), default_template);
}

#[test]
fn shortcut_edits_accept_custom_targets_and_refuse_unknown_or_ambiguous_ids() {
    let (mut app, _view) = host("shortcut-custom-save");
    app.settings
        .set_tasks(vec![json!({"id":"typos", "name":"Typos Only",
            "prompt":"Fix only obvious typos.", "builtin_class":"custom", "task":"full"})])
        .unwrap();
    app.settings
        .set_templates(vec![json!({"id":"memo", "name":"Memo",
            "prompt":"Turn this into a short memo.", "builtin_class":"custom"})])
        .unwrap();
    app.shortcut_update(
        "shortcut_set",
        &json!({"id":"silent", "binding":"F10", "mode":"silent", "taskId":"typos"}),
        |requests| Ok(registered(requests, true)),
    )
    .unwrap();
    assert_eq!(app.settings.bindings()[1]["task"], "typos");
    let stored: Value =
        serde_json::from_slice(&std::fs::read(app.root.join("config.v2.json")).unwrap()).unwrap();
    assert_eq!(stored["shortcuts"]["bindings"][1]["task"], "typos");

    let mut reconfigured = false;
    let missing = app
        .shortcut_update(
            "shortcut_set",
            &json!({"id":"review", "binding":"F9", "mode":"panel", "taskId":"gone"}),
            |requests| {
                reconfigured = true;
                Ok(registered(requests, true))
            },
        )
        .unwrap_err();
    assert!(
        !reconfigured,
        "a refused target never reaches the hotkey pump"
    );
    assert!(
        missing.contains("not a task, strength or template"),
        "{missing}"
    );
    assert_eq!(app.settings.bindings()[0]["task"], "full");

    app.settings
        .set_templates(vec![
            json!({"id":"memo", "name":"Memo", "prompt":"Turn this into a short memo.",
                "builtin_class":"custom"}),
            json!({"id":"typos", "name":"Shared template", "prompt":"Another body.",
                "builtin_class":"custom"}),
        ])
        .unwrap();
    let ambiguous = app
        .shortcut_update(
            "shortcut_set",
            &json!({"id":"review", "binding":"F9", "mode":"panel", "taskId":"typos"}),
            |requests| Ok(registered(requests, true)),
        )
        .unwrap_err();
    assert!(ambiguous.contains("both a custom strength"), "{ambiguous}");
    assert_eq!(app.settings.bindings()[0]["task"], "full");
}

#[test]
fn disabled_empty_missing_and_structured_custom_shortcuts_refuse_before_capture() {
    let (mut app, mut view) = host("shortcut-custom-refusals");
    app.settings
        .set_tasks(vec![
            json!({"id":"off", "name":"Off", "prompt":"A body.",
                "builtin_class":"custom", "enabled":false}),
            json!({"id":"hollow", "name":"Hollow", "prompt":"   ",
                "builtin_class":"custom"}),
            json!({"id":"grammar", "name":"Grammar", "prompt":"A body.",
                "builtin_class":"custom",
                "generation_control":{"grammar":"root ::= \"x\"", "json_schema":null, "conflict":false}}),
        ])
        .unwrap();
    for (id, expected) in [
        ("off", "disabled"),
        ("hollow", "no instructions"),
        ("grammar", "grammar or json schema"),
        ("gone", "not a task, strength or template"),
    ] {
        let error = match app.run_selection(Some(id)) {
            Ok(_) => panic!("{id} must refuse before capture"),
            Err(error) => error,
        };
        assert!(
            error.to_lowercase().contains(expected),
            "{id}: expected {expected:?}, got {error}"
        );
    }
    // The same reasons are published on the row before a hotkey is pressed.
    app.settings
        .set_bindings(vec![
            json!({"id":"review", "binding":"F9", "mode":"panel", "task":"off"}),
            json!({"id":"silent", "binding":"F10", "mode":"silent", "task":"hollow"}),
            json!({"id":"rewrite", "binding":"Shift+F9", "mode":"panel", "task":"gone"}),
        ])
        .unwrap();
    app.sync(&mut view, "Unloaded", None);
    let rows = view["shortcuts"].as_array().unwrap();
    assert_eq!(rows[0]["taskName"], "Off");
    assert_eq!(rows[0]["taskKind"], "strength");
    assert_eq!(rows[0]["taskAvailable"], false);
    assert!(
        rows[0]["taskReason"]
            .as_str()
            .is_some_and(|reason| reason.contains("disabled"))
    );
    assert_eq!(rows[1]["taskAvailable"], false);
    assert!(
        rows[1]["taskReason"]
            .as_str()
            .is_some_and(|reason| reason.contains("no instructions"))
    );
    assert_eq!(rows[2]["taskKind"], "missing");
    assert_eq!(rows[2]["taskAvailable"], false);
    assert!(
        rows[2]["taskReason"]
            .as_str()
            .is_some_and(|reason| reason.contains("not a task, strength or template"))
    );
}
