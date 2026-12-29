//! Task routes, surface inventories, availability and the model-state alias.
use crate::settings_store::SettingsDocument;
use serde_json::{Value, json};
use stet_v2_core::correction::Task;

/// The one host task table: the core registry is the single source of ids, names and
/// bodies. A route can still be present but refused by frozen product policy.
pub fn task_route(id: &str) -> Option<Task> {
    Task::from_id(id).ok()
}

pub fn is_task_id(id: &str) -> bool {
    Task::from_id(id).is_ok()
}

/// The seven product routes in the frozen order.
pub fn task_ids() -> Vec<&'static str> {
    Task::ALL.into_iter().map(Task::id).collect()
}

/// A frozen product refusal that applies even when the core body exists.
pub fn task_policy_reason(_id: &str) -> Option<&'static str> {
    None
}

pub fn task_available(id: &str) -> bool {
    task_route(id).is_some() && task_policy_reason(id).is_none()
}

pub fn task_name(id: &str) -> &'static str {
    Task::from_id(id).map(Task::name).unwrap_or("Task")
}

pub fn task_reason(id: &str) -> Option<String> {
    if let Some(reason) = task_policy_reason(id) {
        return Some(reason.to_owned());
    }
    (!task_available(id)).then(|| {
        format!("The {id} task route is not in this build's core bodies yet; the selection is stored and kept, but it cannot run.")
    })
}

pub const STRENGTHS: [(&str, &str, &str); 3] = [
    ("spelling", "Spelling Only", "spelling"),
    ("full", "Full Correction", "full"),
    ("rewrite", "Rewrite & Polish", "rewrite"),
];

pub const TEMPLATES: [(&str, &str, &str); 4] = [
    ("dictation", "Dictation Cleanup", "dictation"),
    ("notes", "Notes from Prose", "notes_prose"),
    ("notes_existing", "Edit Existing Notes", "notes_existing"),
    ("professional", "Professional Tone", "professional"),
];

pub fn strength_task(id: &str) -> Option<&'static str> {
    STRENGTHS
        .iter()
        .find(|(known, _, _)| *known == id)
        .map(|(_, _, task)| *task)
}

/// The task implied by the persisted strength selection. Custom strengths carry their
/// task beside their stored instructions.
pub fn strength_selected_task(settings: &SettingsDocument) -> String {
    let strength = settings.default_strength();
    if let Some(task) = strength_task(&strength) {
        return task.to_owned();
    }
    settings
        .tasks()
        .iter()
        .find(|entry| entry["id"].as_str() == Some(strength.as_str()))
        .and_then(|entry| entry["task"].as_str().or_else(|| entry["taskId"].as_str()))
        .map(str::to_owned)
        .unwrap_or_else(|| "full".to_owned())
}

pub fn template_task(id: &str) -> Option<&'static str> {
    TEMPLATES
        .iter()
        .find(|(known, _, _)| *known == id)
        .map(|(_, _, task)| *task)
}

/// What the next capture will run: the template's task when a template is selected,
/// otherwise the persisted default task (contract §14 G4/G11). A hotkey binding's taskId
/// overrides this for one invocation.
pub fn effective_task(settings: &SettingsDocument) -> (String, Option<String>) {
    if let Some(template) = settings.default_template() {
        if let Some(task) = template_task(&template) {
            let reason = task_reason(task);
            return (task.to_owned(), reason);
        }
        if let Some(entry) = settings.body()["writing"]["templates"]
            .as_array()
            .and_then(|entries| custom_entry_ref(entries, &template))
        {
            // A custom template body runs verbatim through the same protection path.
            return ("custom".into(), entry_unavailable_reason(entry));
        }
        return (strength_selected_task(settings), None);
    }
    if let Some(entry) = settings.body()["writing"]["tasks"]
        .as_array()
        .and_then(|entries| custom_entry_ref(entries, &settings.default_strength()))
    {
        return ("custom".into(), entry_unavailable_reason(entry));
    }
    let task = strength_selected_task(settings);
    let reason = task_reason(&task);
    (task, reason)
}

/// Stored instructions cannot silently lose their enabled state or structured output
/// constraints. The host must enforce this same reason before preparing a stored row.
pub fn entry_unavailable_reason(entry: &Value) -> Option<String> {
    if entry["enabled"] == false || entry["row_extras"]["enabled"] == false {
        return Some("This stored instruction is disabled. Its content has been preserved.".into());
    }
    let control = &entry["generation_control"];
    if control["conflict"] == true {
        return Some("The stored grammar and JSON schema conflict. Both have been preserved; this instruction cannot run.".into());
    }
    if ["grammar", "json_schema"]
        .iter()
        .any(|field| !entry[*field].is_null() || !control[*field].is_null())
    {
        return Some("This instruction requires grammar or JSON schema generation, which this build does not support. Its constraints have been preserved.".into());
    }
    if entry["id"].is_string()
        && entry["builtin_class"] != "builtin"
        && entry["prompt"]
            .as_str()
            .or_else(|| entry["instructions"].as_str())
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        return Some("This custom instruction has no instructions. Add instruction text in Settings · Writing before selecting it.".into());
    }
    None
}

/// One selectable target for a shortcut's Correction field. Built-in task ids keep their
/// existing meaning; a custom strength or template is found by its exact stored id so a
/// shortcut runs the body the owner saved rather than a display-name guess. An id carried
/// by both custom lists is refused instead of choosing one silently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutTarget {
    pub id: String,
    pub name: String,
    /// `task`, `strength`, `template`, `missing` or `ambiguous`.
    pub kind: &'static str,
    /// The core route for a built-in target.
    pub task: Option<Task>,
    /// The exact stored custom body (trimmed), when the target is a custom row.
    pub instructions: Option<String>,
    pub available: bool,
    pub reason: Option<String>,
}

pub fn shortcut_target(settings: &SettingsDocument, id: &str) -> ShortcutTarget {
    if let Ok(task) = Task::from_id(id) {
        let reason = task_reason(id);
        return ShortcutTarget {
            id: id.to_owned(),
            name: task.name().to_owned(),
            kind: "task",
            task: Some(task),
            instructions: None,
            available: reason.is_none(),
            reason,
        };
    }
    let writing = &settings.body()["writing"];
    let strength = writing["tasks"]
        .as_array()
        .and_then(|entries| custom_entry_ref(entries, id));
    let template = writing["templates"]
        .as_array()
        .and_then(|entries| custom_entry_ref(entries, id));
    match (strength, template) {
        (Some(_), Some(_)) => ShortcutTarget {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: "ambiguous",
            task: None,
            instructions: None,
            available: false,
            reason: Some(format!(
                "The correction {id} names both a custom strength and a custom template. Rename one in Settings · Writing before using it in a shortcut."
            )),
        },
        (Some(entry), None) => custom_shortcut_target(id, "strength", entry),
        (None, Some(entry)) => custom_shortcut_target(id, "template", entry),
        (None, None) => ShortcutTarget {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: "missing",
            task: None,
            instructions: None,
            available: false,
            reason: Some(format!(
                "The correction {id} is not a task, strength or template in this profile. Choose another on Settings · Shortcuts."
            )),
        },
    }
}

fn custom_entry_ref<'a>(entries: &'a [Value], id: &str) -> Option<&'a Value> {
    entries.iter().find(|entry| {
        entry["id"].as_str() == Some(id) && entry["builtin_class"].as_str() != Some("builtin")
    })
}

fn custom_shortcut_target(id: &str, kind: &'static str, entry: &Value) -> ShortcutTarget {
    let name = entry["name"].as_str().unwrap_or(id).to_owned();
    let text = entry["prompt"]
        .as_str()
        .or_else(|| entry["instructions"].as_str())
        .unwrap_or_default()
        .trim()
        .to_owned();
    let reason = entry_unavailable_reason(entry).or_else(|| {
        text.is_empty().then(|| {
            format!(
                "The custom {kind} {id} has no instructions. Add instruction text in Settings · Writing before running."
            )
        })
    });
    ShortcutTarget {
        id: id.to_owned(),
        name,
        kind,
        task: None,
        instructions: (!text.is_empty()).then_some(text),
        available: reason.is_none(),
        reason,
    }
}

fn instructions_for(task_id: &str) -> String {
    task_route(task_id)
        .map(|task| task.body().to_owned())
        .unwrap_or_default()
}

pub fn builtin_override(settings: &SettingsDocument, task_id: &str) -> Option<String> {
    STRENGTHS
        .iter()
        .find(|(_, _, task)| *task == task_id)
        .and_then(|(id, _, _)| {
            settings
                .tasks()
                .into_iter()
                .find(|row| row["id"] == *id && row["builtin_class"] == "builtin")
        })
        .or_else(|| {
            TEMPLATES
                .iter()
                .find(|(_, _, task)| *task == task_id)
                .and_then(|(id, _, _)| {
                    settings
                        .templates()
                        .into_iter()
                        .find(|row| row["id"] == *id && row["builtin_class"] == "builtin")
                })
        })
        .and_then(|row| row["prompt"].as_str().map(str::to_owned))
}

/// The complete surfaces block: built-ins plus stored custom entries, with exact body text
/// so editors never blank an owner's text, and an honest availability/reason per entry.
pub fn surfaces(settings: &SettingsDocument) -> Value {
    let selected_strength = settings.default_strength();
    let selected_template = settings.default_template();
    let tasks: Vec<Value> = Task::ALL
        .into_iter()
        .map(|task| {
            let id = task.id();
            json!({"id": id, "name": task.name(), "builtin": true,
                "available": task_available(id), "reason": task_reason(id)})
        })
        .collect();
    let stored = settings.tasks();
    let name_override = |id: &str, fallback: &str| {
        stored
            .iter()
            .find(|entry| {
                entry["id"].as_str() == Some(id)
                    && entry["builtin_class"].as_str() == Some("builtin")
            })
            .and_then(|entry| entry["name"].as_str())
            .unwrap_or(fallback)
            .to_owned()
    };
    let mut strengths: Vec<Value> = STRENGTHS
        .iter()
        .map(|(id, name, task)| {
            let name = name_override(id, name);
            json!({"id": id, "name": name, "builtin": true, "taskId": task,
                "instructions": builtin_override(settings, task).unwrap_or_else(|| instructions_for(task)),
                "defaultInstructions": instructions_for(task), "defaultName": STRENGTHS.iter().find(|(known, _, _)| known == id).map(|(_, name, _)| *name),
                "available": task_available(task),
                "reason": task_reason(task),
                "selected": selected_template.is_none() && selected_strength == *id})
        })
        .collect();
    for entry in stored {
        let id = entry["id"].as_str().unwrap_or_default();
        if STRENGTHS.iter().any(|(known, _, _)| *known == id) || id.is_empty() {
            continue;
        }
        let reason = entry_unavailable_reason(&entry);
        strengths.push(json!({"id": id,
            "name": entry["name"].as_str().unwrap_or(id),
            "builtin": false,
            "taskId": entry["taskId"].as_str().or_else(|| entry["task"].as_str()).unwrap_or("custom"),
            "instructions": entry["prompt"].as_str().or_else(|| entry["instructions"].as_str()).unwrap_or_default(),
            "available": reason.is_none(),
            "reason": reason,
            "selected": selected_template.is_none() && selected_strength == id}));
    }
    let mut templates: Vec<Value> = TEMPLATES
        .iter()
        .map(|(id, name, task)| {
            let stored = settings.templates().into_iter().find(|entry| entry["id"] == *id && entry["builtin_class"] == "builtin");
            json!({"id": id, "name": stored.as_ref().and_then(|row| row["name"].as_str()).unwrap_or(name), "builtin": true, "taskId": task,
                "instructions": builtin_override(settings, task).unwrap_or_else(|| instructions_for(task)),
                "defaultInstructions": instructions_for(task), "defaultName": name,
                "available": task_available(task),
                "reason": task_reason(task),
                "selected": selected_template.as_deref() == Some(*id)})
        })
        .collect();
    for entry in settings.templates() {
        let id = entry["id"].as_str().unwrap_or_default();
        if TEMPLATES.iter().any(|(known, _, _)| *known == id) || id.is_empty() {
            continue;
        }
        let reason = entry_unavailable_reason(&entry);
        templates.push(json!({"id": id,
            "name": entry["name"].as_str().unwrap_or(id),
            "builtin": false,
            "taskId": "custom",
            "instructions": entry["prompt"].as_str().or_else(|| entry["instructions"].as_str()).unwrap_or_default(),
            "available": reason.is_none(),
            "reason": reason,
            "selected": selected_template.as_deref() == Some(id)}));
    }
    json!({"tasks": tasks, "strengths": strengths, "templates": templates})
}

pub fn has_admitted_review(view: &Value) -> bool {
    view["job"].as_u64().unwrap_or(0) != 0
        && view["corrected"].is_string()
        && !matches!(
            view["delivery"]["outcome"].as_str(),
            Some("verified" | "applied")
        )
}

/// Availability is canonical (contract §14 G1); modelState is only a derived alias.
pub fn derive_availability(
    server: Option<&str>,
    model: Option<&str>,
    backend: Option<&str>,
) -> (String, Option<String>) {
    if server.is_none_or(str::is_empty) {
        return ("Missing".into(), Some("no server path".into()));
    }
    if model.is_none_or(str::is_empty) {
        return ("Missing".into(), Some("no model file".into()));
    }
    match backend {
        None | Some("Unloaded") => ("Unloaded".into(), None),
        Some("Loading") => ("Loading".into(), None),
        Some("Ready") => ("Ready".into(), None),
        Some("Stopping") => ("Stopping".into(), None),
        Some("Missing") => (
            "Missing".into(),
            Some("the selected files are absent".into()),
        ),
        Some(other) => ("Error".into(), Some(other.to_owned())),
    }
}

/// The compatibility alias. It is derived from availability, so the two cannot disagree.
pub fn model_state_alias(availability: &str) -> &'static str {
    match availability {
        "Ready" => "Ready",
        "Loading" => "Loading",
        "Error" => "Error",
        _ => "Unloaded",
    }
}

/// Last run's chunk count, diagnostics only.
pub fn chunks(report: Option<&Value>) -> Value {
    let Some(report) = report else {
        return json!({"count": 0, "reason": null});
    };
    if let Some(count) = report["chunks"].as_u64() {
        // A line-by-line run is disclosed where the count is shown: the line breaks are
        // guaranteed, but nothing checked the grammar across them.
        let reason =
            (report["correction_route"].as_str() == Some("each_line")).then_some("one per line");
        return json!({"count": count, "reason": reason});
    }
    if report["admission"].as_str() == Some("context_overflow") {
        return json!({"count": 0,
            "reason": report["chunking"].as_str().unwrap_or("context_overflow")});
    }
    json!({"count": 1, "reason": null})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imported_settings(writing: Value) -> SettingsDocument {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-models-import-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(crate::settings_store::DOCUMENT),
            serde_json::to_vec(&json!({"schema":1,"writing":writing})).unwrap(),
        )
        .unwrap();
        SettingsDocument::open(root)
    }

    #[test]
    fn imported_and_custom_strength_selection_names_the_exact_preserved_row() {
        for id in [
            "spelling_only",
            "full_correction",
            "rewrite_polish",
            "custom-own",
        ] {
            let prompt = "Keep MY exact wording.\r\nPreserve this body.";
            let settings = imported_settings(json!({"default_task":{"resolved":id},
                "tasks":[{"id":id,"name":"Full Correction","prompt":prompt,"builtin_class":"old_version","enabled":true}]}));
            let surfaces = surfaces(&settings);
            let strengths = surfaces["strengths"].as_array().unwrap();
            let selected: Vec<_> = strengths
                .iter()
                .filter(|entry| entry["selected"] == true)
                .collect();
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0]["id"], id);
            assert_eq!(selected[0]["instructions"], prompt);
            assert_eq!(selected[0]["available"], true);
            assert_eq!(effective_task(&settings), ("custom".into(), None));
        }
    }

    #[test]
    fn disabled_and_structured_rows_are_preserved_with_an_enforced_unavailable_reason() {
        for fields in [
            json!({"enabled":false}),
            json!({"row_extras":{"enabled":false}}),
            json!({"generation_control":{"grammar":"root ::= \"yes\"","json_schema":null,"conflict":false,"active":false}}),
            json!({"generation_control":{"json_schema":{"type":"object"},"grammar":null,"conflict":false}}),
            json!({"generation_control":{"conflict":true}}),
            json!({"grammar":"root ::= \"yes\""}),
        ] {
            let mut entry = json!({"id":"custom-imported","name":"Full Correction","prompt":"Exact body.","builtin_class":"user_content"});
            entry
                .as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            let settings = imported_settings(
                json!({"default_strength":"custom-imported", "tasks":[entry.clone()], "templates":[entry.clone()]}),
            );
            let view = surfaces(&settings);
            let reason = entry_unavailable_reason(&entry).unwrap();
            for kind in ["strengths", "templates"] {
                let visible = view[kind]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["id"] == "custom-imported")
                    .unwrap();
                assert_eq!(visible["available"], false);
                assert_eq!(visible["reason"], reason);
                assert_eq!(visible["instructions"], "Exact body.");
            }
            assert_eq!(effective_task(&settings), ("custom".into(), Some(reason)));
            assert_eq!(settings.tasks(), vec![entry]);
        }
        assert!(entry_unavailable_reason(&json!({"generation_control":{"grammar":null,"json_schema":null,"conflict":false,"active":false}})).is_none());
    }

    #[test]
    fn availability_and_model_state_cannot_disagree() {
        assert_eq!(model_state_alias("Ready"), "Ready");
        assert_eq!(model_state_alias("Loading"), "Loading");
        assert_eq!(model_state_alias("Error"), "Error");
        for idle in ["Missing", "Unloaded", "Stopping"] {
            assert_eq!(model_state_alias(idle), "Unloaded");
        }
        // The alias is a function of availability alone; every value is covered.
        for availability in [
            "Missing", "Unloaded", "Loading", "Ready", "Stopping", "Error",
        ] {
            assert!(matches!(
                model_state_alias(availability),
                "Ready" | "Loading" | "Error" | "Unloaded"
            ));
        }
    }

    #[test]
    fn availability_reasons_name_the_missing_artifact() {
        assert_eq!(
            derive_availability(None, Some("m.gguf"), None),
            ("Missing".to_owned(), Some("no server path".to_owned()))
        );
        assert_eq!(
            derive_availability(Some("s.exe"), Some(""), None),
            ("Missing".to_owned(), Some("no model file".to_owned()))
        );
        assert_eq!(
            derive_availability(Some("s.exe"), Some("m.gguf"), None),
            ("Unloaded".to_owned(), None)
        );
        assert_eq!(
            derive_availability(Some("s.exe"), Some("m.gguf"), Some("Ready")),
            ("Ready".to_owned(), None)
        );
    }

    #[test]
    fn notes_prose_is_available_after_the_structured_notes_owner_decision() {
        assert!(task_route("notes_prose").is_some());
        assert!(task_available("notes_prose"));
        assert_eq!(task_reason("notes_prose"), None);
        assert!(task_available("full"));
        assert!(task_available("dictation"));
        assert!(task_available("notes_existing"));
        // The spelling route is its own core body, never an alias of the dictation body.
        assert!(task_available("spelling"));
        assert_eq!(task_route("spelling"), Some(Task::Spelling));
        assert_eq!(task_route("dictation"), Some(Task::Dictation));
    }

    #[test]
    fn chunks_diagnostics_report_the_measured_count_or_the_refusal() {
        assert_eq!(chunks(None)["count"], 0);
        assert_eq!(chunks(Some(&json!({"chunks": 8})))["count"], 8);
        assert_eq!(
            chunks(Some(
                &json!({"admission":"context_overflow","chunking":"no_admissible_split"})
            ))["reason"],
            "no_admissible_split"
        );
        assert_eq!(chunks(Some(&json!({"raw_output":"x"})))["count"], 1);
    }
}
