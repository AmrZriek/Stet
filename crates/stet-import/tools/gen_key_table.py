#!/usr/bin/env python3
"""Generate src/v1/key_table.rs from the authoritative MIGRATION-MAP table.

Reads docs/contracts/MIGRATION-MAP.md (read-only) and emits the V1 key ->
(verdict, V2 destination) table the importer uses for reporting. Only the
original disposition table is read: the appended "Verified against V1 source"
correction section is prose and is skipped by requiring a known verdict.

Run after any map edit:  python crates/stet-import/tools/gen_key_table.py
"""
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
MAP = ROOT / "docs" / "contracts" / "MIGRATION-MAP.md"
OUT = HERE.parent / "src" / "v1" / "key_table.rs"

VERDICTS = {"KEEP": "Keep", "TRANSFORM": "Transform", "DROP runtime": "DropRuntime"}


def main():
    text = MAP.read_text(encoding="utf-8")
    rows = []
    for line in text.splitlines():
        m = re.match(
            r"^\|\s*`([^`]+)`\s*(?:\(([^)]*)\))?\s*\|([^|]*)\|([^|]*)\|([^|]*)\|(.*)\|\s*$",
            line,
        )
        if not m:
            continue
        verdict_text = m.group(3).strip()
        if verdict_text not in VERDICTS:
            continue
        destination = m.group(4).strip().strip("`").strip()
        rows.append((m.group(1).strip(), VERDICTS[verdict_text], destination))

    lines = [
        "//! Generated from docs/contracts/MIGRATION-MAP.md by tools/gen_key_table.py.",
        "//! Do not hand-edit: rerun the generator after a map change.",
        "",
        "use super::Verdict;",
        "",
        "/// Every V1 key the map classifies, with its V2 destination.",
        "pub const KEY_TABLE: &[(&str, Verdict, &str)] = &[",
    ]
    for key, verdict, destination in rows:
        escaped = destination.replace(chr(92), chr(92) * 2).replace('"', chr(92) + '"')
        lines.append('    ("%s", Verdict::%s, "%s"),' % (key, verdict, escaped))
    lines.append("];")
    lines.append("")
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text("\n".join(lines), encoding="utf-8")
    print("wrote", OUT, "rows:", len(rows))
    for key, verdict, destination in rows[:3]:
        print(" ", key, verdict, destination)


if __name__ == "__main__":
    main()
