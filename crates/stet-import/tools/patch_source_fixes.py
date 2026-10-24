#!/usr/bin/env python3
"""Second mechanical patch pass: legacy model mapping, binding task resolution,
and the store's backup names. Exact string edits, idempotent."""
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
PLAN = HERE / "src" / "plan.rs"
DEST = HERE / "src" / "destination.rs"

PLAN_EDITS = [
    (
        "use std::path::Path;",
        "use std::collections::BTreeMap;\nuse std::path::Path;",
    ),
    (
        "    /// The V1 default task name, kept so materialised legacy bindings can use it\n"
        "    /// after `streaming_strength` has itself been consumed.\n"
        "    default_task: Option<String>,",
        "    /// The V1 default task name, kept so materialised legacy bindings can use it\n"
        "    /// after `streaming_strength` has itself been consumed.\n"
        "    default_task: Option<String>,\n"
        "    /// Imported task ids by V1 strength or display name, for binding resolution.\n"
        "    task_ids: BTreeMap<String, String>,",
    ),
    (
        "            default_task: None,",
        "            default_task: None,\n            task_ids: BTreeMap::new(),",
    ),
    (
        "    fn map_models(&mut self, models: &mut Map<String, Value>) {\n"
        "        let mut correction = Map::new();",
        "    fn map_models(&mut self, models: &mut Map<String, Value>) {\n"
        "        // V1 applies the legacy model mapping only when `chat_model_path` is\n"
        "        // absent from the file; the modern key always wins.\n"
        "        let legacy_model = if self.has(\"chat_model_path\") {\n"
        "            None\n"
        "        } else {\n"
        "            let same = self.source.get(\"ac_same_as_chat\").and_then(as_bool);\n"
        "            let ac_path = self.source.get(\"ac_model_path\").and_then(as_text);\n"
        "            (same.is_some() || ac_path.is_some()).then(|| (same.unwrap_or(true), ac_path))\n"
        "        };\n"
        "        let stored_model_path = self.source.get(\"model_path\").cloned();\n"
        "        let mut correction = Map::new();",
    ),
    (
        "            if let Some(path) = as_text(&value) {\n"
        "                correction.insert(\"path\".to_owned(), Value::from(path.clone()));\n"
        "                correction.insert(\"unavailable\".to_owned(), Value::Bool(!Path::new(&path).is_file()));\n"
        "                self.record_mapped(\"model_path\", Status::Imported, None);",
        "            if let Some(path) = as_text(&value) {\n"
        "                let (correction_path, detail) = match &legacy_model {\n"
        "                    Some((true, _)) => (\n"
        "                        path.clone(),\n"
        "                        Some(\"resolved through V1's legacy ac_* mapping (ac_same_as_chat true)\".to_owned()),\n"
        "                    ),\n"
        "                    Some((false, ac_path)) => (\n"
        "                        ac_path.clone().unwrap_or_else(|| path.clone()),\n"
        "                        Some(\"resolved through V1's legacy ac_* mapping (ac_same_as_chat false)\".to_owned()),\n"
        "                    ),\n"
        "                    None => (path.clone(), None),\n"
        "                };\n"
        "                correction.insert(\"path\".to_owned(), Value::from(correction_path.clone()));\n"
        "                correction.insert(\n"
        "                    \"unavailable\".to_owned(),\n"
        "                    Value::Bool(!Path::new(&correction_path).is_file()),\n"
        "                );\n"
        "                let status = if legacy_model.is_some() {\n"
        "                    Status::Transformed\n"
        "                } else {\n"
        "                    Status::Imported\n"
        "                };\n"
        "                self.record_mapped(\"model_path\", status, detail);",
    ),
    (
        "        } else if stored.is_some() {\n"
        "            self.invalid(\n"
        "                \"hotkeys\",",
        "        } else if stored.is_some() {\n"
        "            self.invalid(\n"
        "                \"hotkeys\",",
    ),
    (
        "            task.insert(\"id\".to_owned(), Value::from(id.clone()));",
        "            task.insert(\"id\".to_owned(), Value::from(id.clone()));\n"
        "            self.task_ids.insert(name.clone(), id.clone());",
    ),
    (
        "                    \"resolved_task\": resolve_task_reference(strength, None),",
        "                    \"resolved_task\": self.resolved_task(strength),",
    ),
    (
        "    /// Keys the map marks inactive in V2.\n    fn map_archived_keys(&mut self) {",
        "    /// Resolve a V1 strength name against the imported task list.\n"
        "    ///\n"
        "    /// A display-name match wins, so a renamed built-in still resolves to its own\n"
        "    /// row; the literal built-in ids are the fallback V1 itself uses.\n"
        "    fn resolved_task(&self, name: &str) -> Value {\n"
        "        if let Some(id) = self.task_ids.get(name) {\n"
        "            return Value::from(id.clone());\n"
        "        }\n"
        "        if v1::BUILTIN_MODE_IDS.contains(&name) {\n"
        "            return Value::from(name.to_owned());\n"
        "        }\n"
        "        Value::Null\n"
        "    }\n"
        "\n"
        "    /// Keys the map marks inactive in V2.\n    fn map_archived_keys(&mut self) {",
    ),
    (
        "        shortcuts.insert(\"bindings\".to_owned(), Value::Array(bindings));",
        "        // Resolve every binding's task reference, including materialised legacy ones.\n"
        "        for binding in bindings.iter_mut() {\n"
        "            let unresolved = binding\n"
        "                .get(\"resolved_task\")\n"
        "                .map(Value::is_null)\n"
        "                .unwrap_or(true);\n"
        "            if !unresolved {\n"
        "                continue;\n"
        "            }\n"
        "            let reference = binding\n"
        "                .get(\"task_reference\")\n"
        "                .and_then(Value::as_str)\n"
        "                .unwrap_or_default()\n"
        "                .to_owned();\n"
        "            let resolved = self.resolved_task(&reference);\n"
        "            if let Some(object) = binding.as_object_mut() {\n"
        "                object.insert(\"resolved_task\".to_owned(), resolved);\n"
        "            }\n"
        "        }\n"
        "        shortcuts.insert(\"bindings\".to_owned(), Value::Array(bindings));",
    ),
]

DEST_EDITS = [
    (
        '            | "config.previous.json"\n            | "config.next.json"',
        '            | "config.v2.previous.json"\n            | "config.v2.next.json"\n'
        '            | "config.previous.json"\n            | "config.next.json"',
    ),
    (
        '    ) || name.starts_with("config.rejected-")',
        '    ) || name.starts_with("config.rejected-")\n'
        '        || name.starts_with("config.v2.rejected-")',
    ),
]


def apply(path: Path, edits):
    text = path.read_text(encoding="utf-8")
    for old, new in edits:
        if old in text:
            text = text.replace(old, new)
            print("patched %-16s %s" % (path.name, old.splitlines()[0][:58]))
        elif new in text:
            print("already %-16s %s" % (path.name, old.splitlines()[0][:58]))
        else:
            print("MISSING %-16s %s" % (path.name, old.splitlines()[0][:58]))
    path.write_text(text, encoding="utf-8")


apply(PLAN, PLAN_EDITS)
apply(DEST, DEST_EDITS)
