#!/usr/bin/env python3
"""Fourth mechanical patch pass: clear clippy findings (collapsible ifs, needless
borrow, dead helper). Exact string edits, idempotent."""
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent / "src"

EDITS = {
    "destination.rs": [
        (
            "    if request.history == HistoryChoice::Carry {\n"
            "        if let Some(history) = &snapshot.history {\n"
            "            store.save_raw(\n"
            "                &migration_name(&plan.import_id, SOURCE_HISTORY_ARCHIVE),\n"
            "                &history.bytes,\n"
            "            )?;\n"
            "        }\n"
            "    }",
            "    if request.history == HistoryChoice::Carry\n"
            "        && let Some(history) = &snapshot.history\n"
            "    {\n"
            "        store.save_raw(\n"
            "            &migration_name(&plan.import_id, SOURCE_HISTORY_ARCHIVE),\n"
            "            &history.bytes,\n"
            "        )?;\n"
            "    }",
        ),
        (
            '    DocumentSpec::new(&format!("migration/{import_id}/report.json"), schema)',
            '    DocumentSpec::new(format!("migration/{import_id}/report.json"), schema)',
        ),
    ],
    "source.rs": [
        (
            "        if let Some(number) = entry.as_u64() {\n"
            "            if number > SUPPORTED_V1_SCHEMA {\n"
            "                return Some((key.clone(), number));\n"
            "            }\n"
            "        }",
            "        if let Some(number) = entry.as_u64()\n"
            "            && number > SUPPORTED_V1_SCHEMA\n"
            "        {\n"
            "            return Some((key.clone(), number));\n"
            "        }",
        ),
    ],
    "plan.rs": [
        (
            "/// Resolve a V1 strength name to a task id: built-in id first, then a name match.\n"
            "fn resolve_task_reference(name: &str, tasks: Option<&Value>) -> Value {\n"
            "    if let Some(index) = v1::BUILTIN_MODE_IDS.iter().position(|id| *id == name) {\n"
            "        return Value::from(v1::BUILTIN_MODE_IDS[index]);\n"
            "    }\n"
            "    if let Some(rows) = tasks.and_then(Value::as_array) {\n"
            "        for row in rows {\n"
            "            if row.get(\"name\").and_then(Value::as_str) == Some(name) {\n"
            "                if let Some(id) = row.get(\"id\").and_then(Value::as_str) {\n"
            "                    return Value::from(id.to_owned());\n"
            "                }\n"
            "            }\n"
            "        }\n"
            "    }\n"
            "    Value::Null\n"
            "}\n"
            "\n",
            "",
        ),
    ],
    "v1/mod.rs": [
        (
            "    if let Some(drifted) = DRIFTED_THRESHOLDS.get(row) {\n"
            "        if drifted.iter().any(|known| (value - known).abs() < 1e-9) {\n"
            "            return ThresholdProvenance::Drifted;\n"
            "        }\n"
            "    }",
            "    if let Some(drifted) = DRIFTED_THRESHOLDS.get(row)\n"
            "        && drifted.iter().any(|known| (value - known).abs() < 1e-9)\n"
            "    {\n"
            "        return ThresholdProvenance::Drifted;\n"
            "    }",
        ),
    ],
}


def main():
    for name, edits in EDITS.items():
        path = SRC / name
        text = path.read_text(encoding="utf-8")
        for old, new in edits:
            if old in text:
                text = text.replace(old, new, 1)
                print("patched %-16s %s" % (name, old.splitlines()[0][:56]))
            elif new and new in text:
                print("already %-16s %s" % (name, old.splitlines()[0][:56]))
            else:
                print("MISSING %-16s %s" % (name, old.splitlines()[0][:56]))
        path.write_text(text, encoding="utf-8")


main()
