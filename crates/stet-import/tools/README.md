# crate-local development tools

These are one-off, non-build development aids that produced the generated or
mechanically edited source in this crate. None of them is compiled, imported or
run by the crate, the tests or the build.

| File | Purpose |
|---|---|
| `gen_key_table.py` | Generates `src/v1/key_table.rs` from the authoritative disposition table in `docs/contracts/MIGRATION-MAP.md`. Rerun it after any map change; the generated file says so in its header. |
| `patch_source.py` | First mechanical edit pass (borrow fixes, report fields). Exact string replacements, idempotent; retained so the edits are reproducible and reviewable rather than invisible. |
| `patch_source_fixes.py` | Second pass: V1's legacy `ac_*` model mapping, binding task resolution through the imported task list, and the store's `config.v2.previous.json` backup names. |
| `patch_source_fixes2.py` | Third pass: the `task_ids` field declaration and the derived chat model path for legacy profiles. |
| `patch_source_fixes3.py` | Fourth pass: clippy findings (collapsible `if`, needless borrow, removed dead helper). |
| `patch_source_fixes4.py` | Fifth pass: resolve the default task through the mapper's task map. |

The patch scripts are not part of the product. They exist because every edit they
made was mechanical and exact-string, and a reviewer can read them to see exactly
what changed and why, instead of trusting an unrecorded edit.
