#!/usr/bin/env python3
"""One-off source patcher used during development of this crate.

Applies exact string replacements (no regex) to the crate's own files and reports
whether each anchor matched. Kept in the crate so a future maintainer can see how
a mechanical edit was applied; safe to rerun (it is a no-op once applied).
"""
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
PLAN = HERE / "src" / "plan.rs"
DEST = HERE / "src" / "destination.rs"

PLAN_EDITS = [
    (
        "use serde_json::{json, Map, Number, Value};",
        "use serde_json::{json, Map, Value};",
    ),
    ("    fn map(mut self) -> Value {", "    fn map(&mut self) -> Value {"),
    (
        "    let mut mapper = Mapper::new(object);\n"
        "    let document = mapper.map();\n"
        "    let dispositions = mapper.dispositions;\n"
        "    let warnings = mapper.warnings;",
        "    let mut mapper = Mapper::new(object);\n"
        "    let document = mapper.map();\n"
        "    let dispositions = std::mem::take(&mut mapper.dispositions);\n"
        "    let warnings = std::mem::take(&mut mapper.warnings);",
    ),
    (
        '        migration.insert("legacy".to_owned(), Value::Object(self.legacy));',
        '        migration.insert(\n'
        '            "legacy".to_owned(),\n'
        '            Value::Object(std::mem::take(&mut self.legacy)),\n'
        '        );',
    ),
    (
        '            Value::Object(self.preserved_unknown),',
        '            Value::Object(std::mem::take(&mut self.preserved_unknown)),',
    ),
    (
        '            Value::Object(self.invalid_values),',
        '            Value::Object(std::mem::take(&mut self.invalid_values)),',
    ),
]

DEST_EDITS = [
    (
        "    let mut v2_edits_preserved = state.v2_edits && request.mode == ImportMode::PreserveV2Edits;",
        "    let v2_edits_preserved = state.v2_edits && request.mode == ImportMode::PreserveV2Edits;",
    ),
    (
        "        v2_edits_preserved: v2_edits_preserved || state.v2_edits && request.mode == ImportMode::PreserveV2Edits,",
        "        v2_edits_preserved,",
    ),
    (
        "    let carried = carry_history(&destination, &plan, &mut resumed)?;",
        "    let carried = carry_history(&destination, &plan)?;",
    ),
    (
        "fn carry_history(\n    destination: &Path,\n    plan: &ImportPlan,\n    resumed: &mut bool,\n) -> ImportResult<usize> {",
        "fn carry_history(destination: &Path, plan: &ImportPlan) -> ImportResult<usize> {",
    ),
    (
        "    if !was_enabled {\n        journal.disable()?;\n    } else {\n        *resumed = *resumed || false;\n    }\n    Ok(carried)",
        "    if !was_enabled {\n        journal.disable()?;\n    }\n    Ok(carried)",
    ),
]

DEST_EDITS.append(
    (
        "    let mut resumed = state.pending;",
        "    let resumed = state.pending;",
    )
)


def apply(path: Path, edits):
    text = path.read_text(encoding="utf-8")
    for old, new in edits:
        if old in text:
            text = text.replace(old, new)
            print("patched %-28s %s" % (path.name, old.splitlines()[0][:60]))
        elif new in text:
            print("already  %-28s %s" % (path.name, old.splitlines()[0][:60]))
        else:
            print("MISSING  %-28s %s" % (path.name, old.splitlines()[0][:60]))
    path.write_text(text, encoding="utf-8")


apply(PLAN, PLAN_EDITS)
apply(DEST, DEST_EDITS)