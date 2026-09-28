# Decisions and amendments

Updated 2026-09-28. The [approved 2026-09-26 brief](reference/std-v2/DECISION-BRIEF.md) contains the full product/architecture requirements. This ledger records later amendments and interpretation. Observations belong in STATUS; proposed changes are not approved choices.

## Binding choices carried forward

| Topic | Decision / source |
|---|---|
| Product | Independent Rust application, Windows first, later Mac adapter/hardware release; selectively reuse Rust; preserve V1. Brief §§1–2 |
| Order | UI P0 → native P0 → safe Full Correction → native expansion → engine expansion → product surfaces → migration → evaluation → packaging. Baseline plan |
| P0 | Fixed fixture text; no real selection, OS clipboard, model, config or user data. Physical selectable inline diff/Unicode/IME/100k/DPI/tray/hotkey proof required. Baseline handoff |
| Framework | Iced first; Slint fallback only after a concrete failed criterion and qualified alternative proof. Brief §21 |
| Review | Selectable inline changes, floating actions and keyboard access; no duplicate ledger or clean-view toggle. Brief §§19–20 |
| Native safety | Target/range binding, bounded clipboard preservation, one commit attempt, honest verified/uncertain outcomes and no replay. Brief §§6–11 |
| Quality/safety | Semantic guard removal retained; exact structural/protocol failures cannot commit. Quality judged through evaluation. Brief §§5,24 |
| Data/release | Read-only V1 migration, history consent, preserved custom data, separate release/cutover authorization. Brief §§17–18,23 |

## Owner decisions recorded 2026-09-27

- **Implementation root:** owner chose “Keep Stet v2” after the conflict with the original `Stet/std v2/` path was presented. All implementation/checkpoint paths map to this workspace. This is a path amendment, not a gate or safety waiver.
- **Multi-monitor:** keep Maximize acceptance blocked. No waiver, disabled Maximize or unsafe window-procedure workaround was authorized.
- **Wheel:** review text scrolls under the preview pointer; popup actions scroll under the open popup pointer.
- **Delegation:** no further computer-use subagents. Historical provider/model preferences do not establish current access.

Evidence: [prior decision ledger](archive/2026-09-28/docs/DECISIONS.md) and [session history](SESSION-HISTORY.md).

## Documentation/execution revision, 2026-09-28

**Authorization:** owner's current request to assess the rewrite and rewrite needed plans/documents for transfer to another agent.

Lead changes under that request:

1. One current checkpoint (STATUS), one current continuation entry (HANDOFF); original eight documents preserved in a dated archive.
2. Include byte-identical approved planning and historical Markdown/design snapshots under `docs/reference/`, with original paths and hashes. Use these local copies for continuation; external originals remain untouched. Future approved amendments are recorded here; do not silently sync competing copies.
3. Current plan resumes the repair already present. It no longer tells agents to remove the bottom row or relocate a popup again.
4. Evidence must identify source/binary and distinguish headless checks, physical observations and hypotheses. Retain the three-failed-hypothesis stop rule and stop an injected-input route when its visible control fails.
5. Clarify existing sequencing: package 3 already includes mandatory native/structural/protocol safety. Packages 4/5 extend it. Run integration smoke as soon as the real engine path exists; frozen model/prompt promotion remains package 8.
6. Treat named worker routes and session balances as history. No provider setup or spending is implied by portable instructions.

These are documentation and execution clarifications. No framework change, reduced feature set, altered native contract, criterion waiver, source repair or release was approved by this review.

## Owner clarification: full-goal execution, 2026-09-28

The owner wants to assign a goal and have the agent pursue it to completion, pausing when owner verification is necessary or substantially more token-efficient. [GOAL](GOAL.md) operationalizes that instruction: continue automatically across accepted tasks/packages, prepare concrete checks before asking, continue independent permitted work while waiting, and resume the original goal after the answer. Routine coding/testing is not transferred to the owner for token savings. Existing gate, permission and three-failed-hypothesis rules remain in force. No app work or new acceptance result is claimed by this documentation change.

## Still open

- Exact cause and maintainable fix for mixed-DPI drag and Maximize.
- Whether repaired physical inline selection/menu/wheel behavior passes.
- Tray, IME, 200% OS scale and Escape isolation results.
- Framework fallback only if supported by failed-criterion and candidate-proof evidence.
- Version-control baseline recommended by review; no repository created.
- Toolchain `clippy` addition's earlier ownership was not established. Preserve it; no silent rollback or implication that its provenance is resolved.

The bottom change buttons were an implementation deviation, never an approved product choice. Their removal is present in source; physical interaction still needs evidence.

