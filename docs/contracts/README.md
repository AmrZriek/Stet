# Detailed contracts — read by task

These five documents retain the approved 2026-09-26 baseline with explicitly dated additions where present. Original prompt bodies and historical freeze identities remain intact; later appendices do not retroactively certify them. They supply detailed requirements, mappings and candidate prompt bodies; they are not session instructions or current implementation reports. Start at [../README](../README.md). Current owner instructions and [DECISIONS](../DECISIONS.md) supersede conflicting historical choices; [IMPLEMENTATION-PLAN](../IMPLEMENTATION-PLAN.md) is the current execution plan.

| Open when | Contract |
|---|---|
| Implementing a product/native/backend requirement | [DECISION-BRIEF](DECISION-BRIEF.md), relevant numbered decisions |
| Designing storage/UI coverage or tracing a historical mapping | [MIGRATION-MAP](MIGRATION-MAP.md) |
| Preparing integration smoke or model/prompt qualification | [EVALUATION-PLAN](EVALUATION-PLAN.md) |
| Constructing task messages or prompt fixtures | [PROMPT-ENGINEERING-REVIEW](PROMPT-ENGINEERING-REVIEW.md) |
| Considering a specific V1 Rust module | [REUSE-MAP](REUSE-MAP.md), then actual source and current reuse policy |

The older `DRAFT-*` prompt bodies remain in the [2026-09-24 candidate draft](../archive/2026-09-30-consolidation/reference/rewrite/PROMPT-EVAL-DRAFT-2026-09-24.md). The prompt review's `SOL-*` bodies and those draft bodies are distinct, unqualified candidates; preserve exact text and IDs when creating evaluation fixtures.

Interpret the older wording as follows:

- `std v2/` implementation paths mean the current Stet v2 root; development data stays in its `.runtime/`. They never authorize a write into V1.
- Rust owns native/application policy; frontend language is neutral. The brief's Iced/Slint restriction is superseded. Use the selected-shell gate in the current plan.
- Model/profile observations, backend measurements, source line numbers and “implementation has not started” refer to their recorded date. Verify actual artifacts/source before using them. b10944 is the existing compatibility baseline, not a latest-version recommendation.
- COPY/ADAPT verdicts are reuse candidates requiring integration proof, not mandatory transplants. Use libraries when they better satisfy the contract.
- Old `../rewrite/`, audit/handoff/model-routing references now identify material in the [archive](../archive/README.md). Historical execution prompts, provider preferences, deletion instructions and old plan phase numbering are retired.
- The full current package contracts and release checks are in IMPLEMENTATION-PLAN. Read only the matching reference section, rather than the whole planning archive.

Source provenance and moves are recorded in the archive manifests. No requirement, prompt candidate body or migration-table value was changed by relocation.
