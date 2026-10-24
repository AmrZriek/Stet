# Stet V2 planning package

Planning completed under the owner's delegated decision authority on 2026-09-26. Application implementation has **not** started. V1, the original Rust workspace and the independently evolving UI/logo assets were not edited by this planning pass.

## Pass these documents to the implementation harness

Give the new session [IMPLEMENTATION-SESSION-PROMPT.md](IMPLEMENTATION-SESSION-PROMPT.md) and tell it to execute the instructions. It authorizes implementation and checks, starts the first isolated task, and explains continuation. [HANDOFF.md](HANDOFF.md) contains the exact first-task files, commands and evidence. [MODEL-ROUTING.md](MODEL-ROUTING.md) specifies each model's role, when and why to delegate, and fallbacks. Then use:

| Document | Purpose |
|---|---|
| [DECISION-BRIEF.md](DECISION-BRIEF.md) | Binding product/architecture choices, reasons, confidence and empirical limits |
| [IMPLEMENTATION-PLAN.md](IMPLEMENTATION-PLAN.md) | Ordered work packages, dependencies, boundaries and release gates |
| [AUDIT-RESOLUTION.md](AUDIT-RESOLUTION.md) | All 87 review checkboxes classified and resolved as plans |
| [MIGRATION-MAP.md](MIGRATION-MAP.md) | All 96 current keys, legacy/dynamic fields, UI destination and rollback contract |
| [REUSE-MAP.md](REUSE-MAP.md) | All 49 existing Rust files and their reuse/adaptation disposition |
| [PROMPT-ENGINEERING-REVIEW.md](PROMPT-ENGINEERING-REVIEW.md) | Versioned candidate bodies, model-template boundary and Notes decisions |
| [EVALUATION-PLAN.md](EVALUATION-PLAN.md) | Lean staged comparisons and honest model/prompt selection gates |
| [EVIDENCE.md](EVIDENCE.md) | Source confirmations, corrected audit claims, local binary/GGUF observations and unrun tests |

These files take precedence over conflicting `../rewrite/` plans/specs/manifests. Historical files remain useful evidence; do not execute their deletion, in-place extension, blanket Mac exclusion or stale guard/migration instructions. The original ASTRA-SESSION-HANDOFF.md is now a completed request preserved for provenance. No ordinary engineering question needs owner arbitration before the first task. Hardware/model results are implementation gates, not unanswered preference questions.

## Historical decision reconciliation

| Old decision | Current disposition |
|---|---|
| D-V2-01 Rust rewrite | Retained; independent workspace and selective Rust reuse replace extension in place |
| D-V2-02 remove guards | Semantic removals retained; explicit structural/protocol integrity exceptions correct literal no-rejection claim |
| D-V2-03 / D-V2-10 chunking | Retained: context-budget overflow only, sequential; no new tuning campaign |
| D-V2-04 lead synthesis | Lead made decisions and reviewed one Luna documentation pass under latest owner workflow |
| D-V2-05 capture before UI | Retained; model-unready status must not steal capture focus |
| D-V2-06 local diagnostics | No automatic upload retained; routine text-free logging corrects local-privacy overstatement |
| D-V2-07 mandatory inline diff | Retained with selectable text, word actions and no clean-view toggle |
| D-V2-08 screen readers | Deferred; basic keyboard/selection remains a release gate |
| D-V2-09 Write Like You | Generator removed; saved My Style/custom data retained |
| D-V2-11 recommended UI | Visual sample remains independently editable; functional inventory retained; rejected logo not adopted |

## Planning validation

Lead reviewed Luna's four documents and tightened first-task file boundaries/commands, architecture/dependencies, migration coverage, prompt baselines and statistical gates. Source/metadata inspection and local backend `--version`/`--help` were checked. No application tests, model inference, native input probes or packaging were run; none is claimed passed. Desktop compatibility, prompt/model winners, Mac hardware and release/cutover evidence remain explicit future gates. Do not equate a resolved audit row with a fixed V1 bug.
