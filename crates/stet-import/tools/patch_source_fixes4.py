#!/usr/bin/env python3
"""Fifth mechanical patch: resolve the default task through the mapper's task map."""
from pathlib import Path

PLAN = Path(__file__).resolve().parent.parent / "src" / "plan.rs"

OLD = "            let resolved = resolve_task_reference(&name, writing.get(\"tasks\"));"
NEW = "            let resolved = self.resolved_task(&name);"

text = PLAN.read_text(encoding="utf-8")
if OLD in text:
    PLAN.write_text(text.replace(OLD, NEW, 1), encoding="utf-8")
    print("patched default-task resolution")
elif NEW in text:
    print("already patched")
else:
    print("MISSING anchor")
