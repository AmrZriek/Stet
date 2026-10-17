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
pub fn task_policy_reason(id: &str) -> Option<&'static str> {
    (id == "notes_prose").then_some(
        "Exact reconstruction admits in-place edits only: structural note generation is refused by the frozen contract (measured MarkerMismatch) and this pass adds no second admission mode.",
    )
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
        if custom_entry(settings.templates(), &template).is_some() {
            // A custom template body runs verbatim through the same protection path.
            return ("custom".into(), None);
        }
        return (strength_selected_task(settings), None);
    }
    let task = strength_selected_task(settings);
    let reason = task_reason(&task);
    (task, reason)
}

fn custom_entry(entries: Vec<Value>, id: &str) -> Option<Value> {
    entries.into_iter().find(|entry| {
        entry["id"].as_str() == Some(id) && entry["builtin_class"].as_str() != Some("builtin")
    })
}

fn instructions_for(task_id: &str) -> String {
    task_route(task_id)
        .map(|task| task.body().to_owned())
        .unwrap_or_default()
}

/// The complete surfaces block: built-ins plus stored custom entries, with exact body text
/// so editors never blank an owner's text, and an honest availability/reason per entry.
pub fn surfaces(settings: &SettingsDocument) -> Value {
    let selected_task = strength_selected_task(settings);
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
                "instructions": instructions_for(task),
                "available": task_available(task),
                "reason": task_reason(task),
                "selected": selected_template.is_none() && selected_task == *task})
        })
        .collect();
    for entry in stored {
        let id = entry["id"].as_str().unwrap_or_default();
        if STRENGTHS.iter().any(|(known, _, _)| *known == id) || id.is_empty() {
            continue;
        }
        strengths.push(json!({"id": id,
            "name": entry["name"].as_str().unwrap_or(id),
            "builtin": false,
            "taskId": entry["taskId"].as_str().or_else(|| entry["task"].as_str()).unwrap_or("custom"),
            "instructions": entry["prompt"].as_str().or_else(|| entry["instructions"].as_str()).unwrap_or_default(),
            "available": true,
            "reason": Value::Null,
            "selected": false}));
    }
    let mut templates: Vec<Value> = TEMPLATES
        .iter()
        .map(|(id, name, task)| {
            json!({"id": id, "name": name, "builtin": true, "taskId": task,
                "instructions": instructions_for(task),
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
        templates.push(json!({"id": id,
            "name": entry["name"].as_str().unwrap_or(id),
            "builtin": false,
            "taskId": "custom",
            "instructions": entry["prompt"].as_str().or_else(|| entry["instructions"].as_str()).unwrap_or_default(),
            "available": true,
            "reason": Value::Null,
            "selected": selected_template.as_deref() == Some(id)}));
    }
    json!({"tasks": tasks, "strengths": strengths, "templates": templates})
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
        return json!({"count": count, "reason": null});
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
    fn notes_prose_is_refused_by_policy_with_its_frozen_reason() {
        assert!(task_route("notes_prose").is_some());
        assert!(!task_available("notes_prose"));
        assert!(
            task_reason("notes_prose")
                .is_some_and(|reason| reason.to_lowercase().contains("exact reconstruction"))
        );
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
