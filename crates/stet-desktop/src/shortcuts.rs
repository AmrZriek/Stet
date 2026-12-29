//! Shortcut bindings: the frozen three ids, binding syntax, mode/task validation, conflicts.
use crate::models;
use crate::settings_store::{self, SettingsDocument};
use serde_json::{Value, json};

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const MOD_NOREPEAT: u32 = 0x4000;

pub const IDS: [&str; 3] = ["review", "silent", "rewrite"];
pub const MODES: [&str; 2] = ["panel", "silent"];
/// Built-in plus owner-added bindings. The ceiling exists because every binding occupies a
/// system-wide registration slot; it is not a product limit anyone should hit.
pub const MAX_BINDINGS: usize = 8;

/// True for an id the owner added. Built-in ids are frozen by the contract; additions use
/// `custom-N`, which no future built-in can collide with.
pub fn is_custom_id(id: &str) -> bool {
    id.strip_prefix("custom-").is_some_and(|number| {
        !number.is_empty() && number.len() <= 3 && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// The id to give the next added shortcut.
pub fn next_custom_id(entries: &[Value]) -> Result<String, String> {
    (1..=99)
        .map(|number| format!("custom-{number}"))
        .find(|id| {
            !entries
                .iter()
                .any(|entry| entry["id"].as_str() == Some(id.as_str()))
        })
        .ok_or_else(|| "All custom shortcut slots are in use.".to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// Win32 MOD_* bit set plus MOD_NOREPEAT.
    pub modifiers: u32,
    pub virtual_key: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub id: String,
    pub binding: String,
    pub mode: String,
    pub task_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingStatus {
    pub id: String,
    pub binding: String,
    pub conflict: Option<String>,
}

/// The built-in tuples, shared by the default document and shortcut_reset.
pub fn default_entries() -> Vec<Value> {
    settings_store::default_document()["shortcuts"]["bindings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Read the stored bindings tolerantly: an imported document may use the importer's field
/// names (shortcut/task/resolved_task) or omit an entry entirely.
pub fn from_entries(entries: &[Value]) -> Vec<Binding> {
    let defaults = default_entries();
    let mut bindings: Vec<Binding> = IDS
        .iter()
        .map(|id| {
            let stored = entries
                .iter()
                .find(|entry| entry["id"].as_str() == Some(*id));
            let fallback = defaults
                .iter()
                .find(|entry| entry["id"].as_str() == Some(*id));
            let pick = |field: &str, alternate: &str| {
                stored
                    .and_then(|entry| entry[field].as_str())
                    .or_else(|| stored.and_then(|entry| entry[alternate].as_str()))
                    .or_else(|| fallback.and_then(|entry| entry[field].as_str()))
                    .unwrap_or_default()
                    .to_owned()
            };
            let binding = pick("binding", "shortcut");
            Binding {
                id: (*id).to_owned(),
                mode: pick("mode", "mode"),
                task_id: pick("task", "resolved_task"),
                binding: normalise(&binding).unwrap_or(binding),
            }
        })
        .collect();
    // Owner-added rows follow the built-ins in stored order. Anything that is not a
    // `custom-N` id is ignored rather than resurrected, so an imported document cannot invent
    // a shortcut the product does not understand.
    for entry in entries {
        let Some(id) = entry["id"].as_str() else {
            continue;
        };
        if !is_custom_id(id) || bindings.iter().any(|known| known.id == id) {
            continue;
        }
        let binding = entry["binding"]
            .as_str()
            .or_else(|| entry["shortcut"].as_str())
            .unwrap_or_default();
        bindings.push(Binding {
            id: id.to_owned(),
            mode: entry["mode"].as_str().unwrap_or("panel").to_owned(),
            task_id: entry["task"]
                .as_str()
                .or_else(|| entry["resolved_task"].as_str())
                .unwrap_or("full")
                .to_owned(),
            binding: normalise(binding).unwrap_or_else(|_| binding.to_owned()),
        });
    }
    bindings
}

/// Parse a binding string into a Win32 key. Unknown keys and unknown modifiers are refused;
/// nothing is guessed.
pub fn parse(binding: &str) -> Result<Key, String> {
    let parts: Vec<&str> = binding
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() || parts.len() > 5 {
        return Err(format!("{binding} is not a key binding."));
    }
    let key = parts.last().expect("non-empty parts");
    let mut modifiers = MOD_NOREPEAT;
    for modifier in &parts[..parts.len() - 1] {
        match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL,
            "alt" => modifiers |= MOD_ALT,
            "shift" => modifiers |= MOD_SHIFT,
            "win" | "super" | "meta" | "cmd" | "command" => modifiers |= MOD_WIN,
            other => return Err(format!("{other} is not a supported modifier.")),
        }
    }
    let upper = key.to_ascii_uppercase();
    let virtual_key = if let Some(number) = upper
        .strip_prefix('F')
        .and_then(|number| number.parse::<u32>().ok())
        .filter(|number| (1..=24).contains(number))
    {
        0x70 + number - 1
    } else if upper.len() == 1 && upper.as_bytes()[0].is_ascii_alphanumeric() {
        upper.as_bytes()[0] as u32
    } else {
        return Err(format!("{key} is not a supported key."));
    };
    Ok(Key {
        modifiers,
        virtual_key,
    })
}

/// The platform's name for the `MOD_WIN` modifier: Command on macOS, Windows on Windows.
/// Both spellings parse on every platform; the stored/display spelling follows the host.
pub fn primary_modifier_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Win"
    }
}

/// The canonical spelling stored in the document.
pub fn normalise(binding: &str) -> Result<String, String> {
    let key = parse(binding)?;
    let mut parts = Vec::new();
    if key.modifiers & MOD_CONTROL != 0 {
        parts.push("Ctrl".to_owned());
    }
    if key.modifiers & MOD_ALT != 0 {
        parts.push("Alt".to_owned());
    }
    if key.modifiers & MOD_SHIFT != 0 {
        parts.push("Shift".to_owned());
    }
    if key.modifiers & MOD_WIN != 0 {
        parts.push(primary_modifier_label().to_owned());
    }
    let name = if key.virtual_key >= 0x70 && key.virtual_key <= 0x87 {
        format!("F{}", key.virtual_key - 0x70 + 1)
    } else {
        char::from_u32(key.virtual_key)
            .map(|character| character.to_ascii_uppercase().to_string())
            .unwrap_or_default()
    };
    parts.push(name);
    Ok(parts.join("+"))
}

/// A product-level duplicate: two shortcuts may not share one binding.
pub fn conflict(entries: &[Value], id: &str, binding: &str) -> Option<String> {
    let canonical = normalise(binding).ok()?;
    entries.iter().find_map(|entry| {
        let other = entry["id"].as_str()?;
        if other == id {
            return None;
        }
        let stored = entry["binding"]
            .as_str()
            .or_else(|| entry["shortcut"].as_str())?;
        (normalise(stored).ok()? == canonical).then(|| {
            format!("{canonical} is already assigned to {other}; the change was not applied.")
        })
    })
}

/// Validate and apply one binding change. A conflict is refused here and reported by the
/// caller in the shortcut's conflict field; the document is not changed.
pub fn apply(
    entries: &[Value],
    id: &str,
    binding: &str,
    mode: &str,
    task_id: &str,
    settings: &SettingsDocument,
) -> Result<Vec<Value>, String> {
    if !IDS.contains(&id) && !is_custom_id(id) {
        return Err(format!("{id} is not a shortcut in this build."));
    }
    let adding = !from_entries(entries).iter().any(|known| known.id == id);
    if adding && from_entries(entries).len() >= MAX_BINDINGS {
        return Err(format!(
            "At most {MAX_BINDINGS} shortcuts can be active. Remove one before adding another."
        ));
    }
    if !MODES.contains(&mode) {
        return Err(format!("{mode} is not a shortcut mode."));
    }
    // Built-in task ids keep their stored meaning; a custom strength/template id is
    // accepted from the exact profile row. A disabled, empty or otherwise unsupported row
    // stays assignable and is refused with its reason when the shortcut is invoked.
    let target = models::shortcut_target(settings, task_id);
    if !matches!(target.kind, "task" | "strength" | "template") {
        return Err(target.reason.unwrap_or_else(|| {
            format!("{task_id} is not a task, strength or template in this profile.")
        }));
    }
    let canonical = normalise(binding)?;
    if let Some(message) = conflict(entries, id, &canonical) {
        return Err(message);
    }
    let mut updated = entries.to_vec();
    match updated
        .iter_mut()
        .find(|entry| entry["id"].as_str() == Some(id))
    {
        Some(entry) => {
            entry["binding"] = json!(canonical);
            entry["mode"] = json!(mode);
            entry["task"] = json!(task_id);
        }
        None => {
            updated.push(json!({"id": id, "binding": canonical, "mode": mode, "task": task_id}))
        }
    }
    Ok(updated)
}

/// Restore the built-in tuple for one shortcut.
pub fn reset(entries: &[Value], id: &str) -> Result<Vec<Value>, String> {
    let default = default_entries()
        .into_iter()
        .find(|entry| entry["id"].as_str() == Some(id))
        .ok_or_else(|| format!("{id} is not a built-in shortcut."))?;
    if let Some(message) = conflict(entries, id, default["binding"].as_str().unwrap_or_default()) {
        return Err(message);
    }
    let mut updated = entries.to_vec();
    match updated
        .iter_mut()
        .find(|entry| entry["id"].as_str() == Some(id))
    {
        Some(entry) => *entry = default,
        None => updated.push(default),
    }
    Ok(updated)
}

/// Remove one owner-added shortcut. Built-in ids are part of the product contract and are
/// re-bound rather than removed, so every surface always has its three guaranteed controls.
pub fn remove(entries: &[Value], id: &str) -> Result<Vec<Value>, String> {
    if IDS.contains(&id) {
        return Err(format!(
            "{id} is a built-in shortcut. Change its binding instead of removing it."
        ));
    }
    if !is_custom_id(id) {
        return Err(format!("{id} is not a shortcut in this build."));
    }
    Ok(entries
        .iter()
        .filter(|entry| entry["id"].as_str() != Some(id))
        .cloned()
        .collect())
}

/// The inspect array. A pending conflict from the last shortcut_set is shown on its entry
/// without changing the stored binding.
pub fn inspect(
    entries: &[Value],
    statuses: &[BindingStatus],
    pending: Option<(&str, String)>,
    settings: &SettingsDocument,
) -> Value {
    Value::Array(
        from_entries(entries)
            .into_iter()
            .map(|binding| {
                let registered = statuses
                    .iter()
                    .find(|status| status.id == binding.id && status.binding == binding.binding);
                let conflict = (|| {
                    let (id, message) = pending.as_ref()?;
                    (*id == binding.id).then(|| message.clone())
                })()
                .or_else(|| registered.and_then(|status| status.conflict.clone()))
                .or_else(|| {
                    registered.is_none().then(|| {
                        "This binding is not registered; use the in-app control.".to_owned()
                    })
                });
                let target = models::shortcut_target(settings, &binding.task_id);
                json!({"id": binding.id, "binding": binding.binding, "mode": binding.mode,
                    "taskId": binding.task_id, "taskName": target.name,
                    "taskKind": target.kind, "taskAvailable": target.available,
                    "taskReason": target.reason, "conflict": conflict})
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(name: &str) -> SettingsDocument {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-shortcuts-{name}-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        SettingsDocument::open(root)
    }

    #[test]
    fn default_bindings_parse_and_normalise() {
        let entries = default_entries();
        let bindings = from_entries(&entries);
        assert_eq!(bindings.len(), 3);
        assert_eq!(bindings[0].id, "review");
        assert_eq!(bindings[0].binding, "F9");
        assert_eq!(bindings[1].id, "silent");
        assert_eq!(bindings[1].task_id, "spelling");
        assert_eq!(bindings[2].binding, "Shift+F9");
        for binding in &bindings {
            let key = parse(&binding.binding).unwrap();
            assert_ne!(key.modifiers & MOD_NOREPEAT, 0);
            assert!(key.virtual_key >= 0x70 || key.virtual_key >= 0x30);
        }
        assert_eq!(normalise("shift+f9").unwrap(), "Shift+F9");
        assert_eq!(normalise("ctrl+alt+F8").unwrap(), "Ctrl+Alt+F8");
        let primary = primary_modifier_label();
        assert_eq!(normalise("Cmd+F11").unwrap(), format!("{primary}+F11"));
        assert_eq!(normalise("Win+F11").unwrap(), format!("{primary}+F11"));
    }

    #[test]
    fn unknown_keys_modifiers_modes_and_tasks_are_refused() {
        for binding in ["", "F25", "Hyper+F9", "Ctrl+", "F9+X", "A+B"] {
            assert!(parse(binding).is_err(), "{binding} must be refused");
        }
        let settings = settings("validation");
        let entries = default_entries();
        assert!(apply(&entries, "review", "F11", "panel", "full", &settings).is_ok());
        assert!(apply(&entries, "review", "F11", "maybe", "full", &settings).is_err());
        assert!(
            apply(&entries, "review", "F11", "panel", "nope", &settings)
                .unwrap_err()
                .contains("not a task, strength or template")
        );
        assert!(apply(&entries, "unknown", "F11", "panel", "full", &settings).is_err());
    }

    #[test]
    fn a_duplicate_binding_is_reported_and_not_applied() {
        let settings = settings("duplicate");
        let entries = default_entries();
        let error = apply(&entries, "review", "Shift+F9", "panel", "full", &settings).unwrap_err();
        assert!(
            error.contains("rewrite"),
            "conflict names the owner: {error}"
        );
        let view = inspect(&entries, &[], Some(("review", error)), &settings);
        assert_eq!(
            view[0]["binding"], "F9",
            "the refused change is not applied"
        );
        assert!(
            view[0]["conflict"]
                .as_str()
                .is_some_and(|message| message.contains("rewrite"))
        );
        let applied = apply(&entries, "review", "F11", "panel", "full", &settings).unwrap();
        assert_eq!(from_entries(&applied)[0].binding, "F11");
    }

    #[test]
    fn reset_restores_the_built_in_tuple() {
        let settings = settings("reset");
        let entries = apply(
            &default_entries(),
            "review",
            "F11",
            "silent",
            "rewrite",
            &settings,
        )
        .unwrap();
        let restored = reset(&entries, "review").unwrap();
        let binding = &from_entries(&restored)[0];
        assert_eq!(binding.binding, "F9");
        assert_eq!(binding.mode, "panel");
        assert_eq!(binding.task_id, "full");
        assert!(reset(&entries, "unknown").is_err());
    }

    #[test]
    fn reset_refuses_a_default_key_now_owned_by_another_binding() {
        let settings = settings("reset-conflict");
        let entries = apply(
            &default_entries(),
            "review",
            "F11",
            "panel",
            "full",
            &settings,
        )
        .unwrap();
        let entries = apply(&entries, "silent", "F9", "silent", "spelling", &settings).unwrap();
        let before = entries.clone();
        assert!(reset(&entries, "review").unwrap_err().contains("silent"));
        assert_eq!(entries, before);
    }

    #[test]
    fn custom_strength_and_template_ids_are_resolved_by_their_stored_rows() {
        let mut settings = settings("custom-targets");
        settings
            .set_tasks(vec![json!({"id":"typos", "name":"Typos Only",
                "prompt":"Fix only obvious typos.", "builtin_class":"custom", "task":"full"})])
            .unwrap();
        settings
            .set_templates(vec![json!({"id":"memo", "name":"Memo",
                "prompt":"Turn this into a short memo.", "builtin_class":"custom"})])
            .unwrap();
        let entries = default_entries();
        let with_strength = apply(&entries, "silent", "F10", "silent", "typos", &settings).unwrap();
        let view = inspect(&with_strength, &[], None, &settings);
        let row = view
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "silent")
            .unwrap();
        assert_eq!(row["taskId"], "typos");
        assert_eq!(row["taskName"], "Typos Only");
        assert_eq!(row["taskKind"], "strength");
        assert_eq!(row["taskAvailable"], true);
        assert_eq!(row["taskReason"], Value::Null);

        let with_template = apply(
            &with_strength,
            "rewrite",
            "Shift+F9",
            "panel",
            "memo",
            &settings,
        )
        .unwrap();
        let view = inspect(&with_template, &[], None, &settings);
        let row = view
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "rewrite")
            .unwrap();
        assert_eq!(row["taskId"], "memo");
        assert_eq!(row["taskName"], "Memo");
        assert_eq!(row["taskKind"], "template");
        assert_eq!(row["taskAvailable"], true);
        // The built-in ids keep their original task meaning and display names.
        let view = inspect(&default_entries(), &[], None, &settings);
        assert_eq!(view[0]["taskId"], "full");
        assert_eq!(view[0]["taskKind"], "task");
        assert_eq!(view[0]["taskName"], "Full Correction");
    }

    #[test]
    fn missing_ambiguous_and_unavailable_custom_targets_report_a_reason() {
        let mut settings = settings("custom-refusals");
        settings
            .set_tasks(vec![
                json!({"id":"disabled", "name":"Disabled", "prompt":"A body.",
                    "builtin_class":"custom", "enabled":false}),
                json!({"id":"hollow", "name":"Hollow", "prompt":"   ",
                    "builtin_class":"custom"}),
                json!({"id":"shared", "name":"Shared strength", "prompt":"A body.",
                    "builtin_class":"custom"}),
            ])
            .unwrap();
        settings
            .set_templates(vec![json!({"id":"shared", "name":"Shared template",
                "prompt":"A body.", "builtin_class":"custom"})])
            .unwrap();
        let entries = default_entries();
        let missing = apply(&entries, "review", "F11", "panel", "gone", &settings).unwrap_err();
        assert!(
            missing.contains("not a task, strength or template"),
            "{missing}"
        );
        let ambiguous = apply(&entries, "review", "F11", "panel", "shared", &settings).unwrap_err();
        assert!(ambiguous.contains("both a custom strength"), "{ambiguous}");
        // A stored but disabled/empty row stays assignable; inspection publishes why the
        // invocation will be refused before any capture happens.
        let disabled = apply(&entries, "review", "F11", "panel", "disabled", &settings).unwrap();
        let view = inspect(&disabled, &[], None, &settings);
        assert_eq!(view[0]["taskAvailable"], false);
        assert!(
            view[0]["taskReason"]
                .as_str()
                .is_some_and(|reason| reason.contains("disabled"))
        );
        let hollow = apply(&entries, "silent", "F10", "silent", "hollow", &settings).unwrap();
        let view = inspect(&hollow, &[], None, &settings);
        assert_eq!(view[1]["taskAvailable"], false);
        assert!(
            view[1]["taskReason"]
                .as_str()
                .is_some_and(|reason| reason.contains("no instructions"))
        );
    }

    #[test]
    fn imported_binding_shapes_are_read_tolerantly() {
        let entries = vec![
            json!({"id":"review","shortcut":"Ctrl+Alt+F8","mode":"panel","resolved_task":"full"}),
        ];
        let bindings = from_entries(&entries);
        assert_eq!(bindings[0].binding, "Ctrl+Alt+F8");
        assert_eq!(bindings[0].task_id, "full");
        // Missing entries fall back to built-in tuples instead of disappearing.
        assert_eq!(bindings[1].binding, "F10");
    }

    #[test]
    fn registration_status_applies_only_to_the_actual_key() {
        let settings = settings("registration");
        let entries = apply(
            &default_entries(),
            "review",
            "F11",
            "panel",
            "full",
            &settings,
        )
        .unwrap();
        let statuses = vec![BindingStatus {
            id: "review".into(),
            binding: "F9".into(),
            conflict: None,
        }];
        let stale = inspect(&entries, &statuses, None, &settings);
        assert!(
            stale[0]["conflict"]
                .as_str()
                .unwrap()
                .contains("not registered")
        );
        let statuses = vec![BindingStatus {
            id: "review".into(),
            binding: "F11".into(),
            conflict: None,
        }];
        let matching = inspect(&entries, &statuses, None, &settings);
        assert!(matching[0]["conflict"].is_null());
        assert!(
            matching[1]["conflict"]
                .as_str()
                .unwrap()
                .contains("not registered")
        );
    }
}
