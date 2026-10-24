#!/usr/bin/env python3
"""Third mechanical patch pass: the task_ids field declaration and the derived
chat model path for legacy profiles. Idempotent."""
from pathlib import Path

PLAN = Path(__file__).resolve().parent.parent / "src" / "plan.rs"

EDITS = [
    (
        "    default_task: Option<String>,\n    task_ids: BTreeMap<String, String>,",
        "    default_task: Option<String>,\n    task_ids: BTreeMap<String, String>,",
    ),
    (
        "    default_task: Option<String>,\n",
        "    default_task: Option<String>,\n"
        "    /// Imported task ids by V1 strength or display name, for binding resolution.\n"
        "    task_ids: BTreeMap<String, String>,\n",
    ),
    (
        "            } else {\n"
        "                self.invalid(\"chat_model_path\", value, \"expected a text path\".to_owned());\n"
        "            }\n"
        "        }\n"
        "        take_bool_into(self, \"chat_use_separate_model\", &mut chat_model, \"separate\");",
        "            } else {\n"
        "                self.invalid(\"chat_model_path\", value, \"expected a text path\".to_owned());\n"
        "            }\n"
        "        } else if legacy_model.is_some() {\n"
        "            // V1 sets chat_model_path from the stored model_path in this branch.\n"
        "            if let Some(path) = stored_model_path.as_ref().and_then(as_text) {\n"
        "                chat_model.insert(\"path\".to_owned(), Value::from(path.clone()));\n"
        "                chat_model.insert(\n"
        "                    \"unavailable\".to_owned(),\n"
        "                    Value::Bool(!Path::new(&path).is_file()),\n"
        "                );\n"
        "                self.record_mapped(\n"
        "                    \"chat_model_path\",\n"
        "                    Status::Derived,\n"
        "                    Some(\n"
        "                        \"absent from the profile; V1 derived it from model_path in the legacy branch\"\n"
        "                            .to_owned(),\n"
        "                    ),\n"
        "                );\n"
        "            }\n"
        "        }\n"
        "        take_bool_into(self, \"chat_use_separate_model\", &mut chat_model, \"separate\");",
    ),
]


def main():
    text = PLAN.read_text(encoding="utf-8")
    for old, new in EDITS:
        if old in text:
            text = text.replace(old, new, 1)
            print("patched", old.splitlines()[0][:58])
        elif new in text:
            print("already", old.splitlines()[0][:58])
        else:
            print("MISSING", old.splitlines()[0][:58])
    PLAN.write_text(text, encoding="utf-8")


main()
