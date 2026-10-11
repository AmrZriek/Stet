# Portable reference package

Captured 2026-09-28 for the owner's request to transfer this folder to another agent. These are byte-identical snapshots, not new approvals. [SNAPSHOT-MANIFEST.json](SNAPSHOT-MANIFEST.json) records original absolute paths, destination paths and SHA-256 hashes.

## Read by task

| Task | Reference |
|---|---|
| Product/architecture choices | [std-v2/DECISION-BRIEF](std-v2/DECISION-BRIEF.md) |
| Full package contracts, crate boundaries and release checks | [std-v2/IMPLEMENTATION-PLAN](std-v2/IMPLEMENTATION-PLAN.md) |
| Original P0 file kinds and acceptance | [std-v2/HANDOFF](std-v2/HANDOFF.md) |
| Source defects/invariants | [std-v2/AUDIT-RESOLUTION](std-v2/AUDIT-RESOLUTION.md), [std-v2/EVIDENCE](std-v2/EVIDENCE.md) |
| Reuse | [std-v2/REUSE-MAP](std-v2/REUSE-MAP.md) |
| Settings/data coverage and import | [std-v2/MIGRATION-MAP](std-v2/MIGRATION-MAP.md) |
| Prompt/model work | [std-v2/PROMPT-ENGINEERING-REVIEW](std-v2/PROMPT-ENGINEERING-REVIEW.md), [std-v2/EVALUATION-PLAN](std-v2/EVALUATION-PLAN.md) |
| Visual study | [Workbench HTML](rewrite/design/ui-draft-proof-workbench.html), [desktop image](rewrite/design/proof-workbench-desktop.png) |
| Old audits/specs/measurements | [rewrite/INDEX](rewrite/INDEX.md), then the specific referenced file |
| Old prompts and execution/model instructions | std-v2 session prompt / model routing / ASTRA handoff: historical context, not fresh startup instructions |

Start implementation from [../HANDOFF](../HANDOFF.md), not an archived session prompt. Full approved product/gate requirements remain binding with the amendments in [../DECISIONS](../DECISIONS.md).

## Snapshot interpretation

- Old “implementation has not started” statements describe the planning date.
- Historical `std v2/` write paths map to the current implementation root. Do not write into V1.
- Old `rewrite/` in-place/deletion/guard/Mac instructions are superseded where they conflict with the approved brief.
- Model names, account balances, costs and service availability are historical observations. Verify availability only when needed.
- Source-line citations are dated evidence. Inspect actual source before reuse or repair.
- Snapshot links were intentionally preserved for byte identity. Some point to original V1 source/assets outside this reference package or use old folder spelling. Use this index and the current docs for navigation. Missing external source is not permission to infer its contents.
- Visual HTML plus its JavaScript, referenced root logo and five screenshots are included. They are illustrative; rejected functional elements/logos are not approved by their presence. No browser/render fidelity check was performed in this review.

## Transfer contract and limits

Copy the whole Stet V2 folder for P0 continuation, including `spikes/p0-ui-hotkey/{src,tests,fixtures,Cargo.toml,Cargo.lock,rust-toolchain.toml,README.md,evidence}` and `docs/`. Build output `target/` is regenerable and is not source authority; it need not be distributed. This review did not delete it.

Included:

- All 13 Markdown files from the approved planning package.
- All 40 Markdown files found in the historical rewrite tree, preserving structure.
- Selected workbench HTML/JavaScript/logo/screenshots.
- Original eight entry-document snapshots; current source/test identity manifest.
- Existing local P0 source and evidence already in this folder.

External inputs still needed for later tasks:

| Input | When needed / how to handle |
|---|---|
| Original V1 checkout, including existing Rust modules/tests and Python behavior/prompt baselines | Before module reuse or a source-specific regression. Original location: `D:/Projects/Software/Stet/`. Obtain a read-only checkout/export with revision/hash. Maps are not substitutes for source |
| Source config/history selected by owner | Migration testing/import only, with required consent and privacy boundaries; never silently bundle personal profiles |
| llama.cpp backend and qualified GGUF files | Real engine smoke/evaluation. Acquire through the approved process; models/executables are not included in the documentation snapshot |
| Windows desktop/display/IME setup and later Mac hardware | Empirical gates; a transferred folder does not establish platform proof |
| Rust toolchain/dependency cache or package access | Rebuild using existing pins/lockfile. Toolchain/dependencies are not embedded |
| Original benchmark datasets/scripts if reproducing historical measurements | Read relevant historical report to identify exact inputs; Markdown reports alone do not reproduce a benchmark |

The handoff is self-contained for understanding the approved plan and resuming P0. It is not a complete V1 source/data or build-environment export. If a later prerequisite is unavailable, record that specific dependency and continue only genuinely independent authorized work.


