# Documentation map

Updated 2026-09-30. For the owner's compaction pause, start at [P2-CORRECTNESS-CHECKPOINT](P2-CORRECTNESS-CHECKPOINT.md), then [HANDOFF](HANDOFF.md) and latest owner amendments. **Package 1 is historically accepted with residuals; Package 2 is paused and unaccepted; Packages 3–9 have not started.** Judge repairs from actual source/newest evidence, not stale blocker text.

## Read progressively

| Document | Owns |
|---|---|
| [GOAL](GOAL.md) | Full rewrite objective, autonomous continuation, efficient owner checkpoints and completion criteria |
| [HANDOFF](HANDOFF.md) | Startup, exact next action, session-close protocol |
| [STATUS](STATUS.md) | Current facts, evidence, open gates |
| [TODO](TODO.md) | Stable task IDs and completion |
| [P2-CORRECTNESS-CHECKPOINT](P2-CORRECTNESS-CHECKPOINT.md) | Exact paused native implementation, verification freshness, failures, source/binary identities and restart diagnosis |
| [DECISIONS](DECISIONS.md) | Approved choices, amendments and unresolved choices |
| [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md) | Execution order, bounded work and promotion gates |
| [REUSE-STRATEGY](REUSE-STRATEGY.md) | Researched components, Context7/repository workflow, adoption policy, native compatibility questions and framework-neutral UI |
| [PROJECT-REVIEW](PROJECT-REVIEW.md) | Owner-level assessment and reasons for this revision |
| [P0-ACCEPTANCE](P0-ACCEPTANCE.md) | Physical verification worksheet |
| [SESSION-HISTORY](SESSION-HISTORY.md) | Prior detailed observations and failed attempts; read only when relevant |
| [Reference index](reference/README.md) | Portable approved baseline, old audits, visual study and external dependencies |

Do not reread the entire archive each session. Begin with handoff/status/task; open the matching decision, plan section and source. Read the full approved brief once before production design.

## Authority and paths

1. Current explicit owner instructions and applicable safety rules.
2. [Approved decision brief](reference/std-v2/DECISION-BRIEF.md), interpreted with dated amendments in [DECISIONS](DECISIONS.md).
3. The current plan, reuse strategy and task ledger under the 2026-09-30 amendment. The [original detailed plan](reference/std-v2/IMPLEMENTATION-PLAN.md) remains the full contract except where explicitly superseded; final scope and safety/release gates remain.
4. Reference maps and dated evidence. Old rewrite plans and archived session prompts do not override items 1–3.

The implementation root is **this folder's parent**, wherever the owner places it. Its original location is `D:/Projects/Software/Stet v2/`. Historical `std v2/` implementation paths map here under the owner's 2026-09-27 path amendment. Never write into the sibling V1 tree because a snapshot contains an old absolute path.

The approved planning package originally lived at `D:/Projects/Software/Stet/std v2/`; the older audit/design tree at `D:/Projects/Software/Stet/rewrite/`. Byte-identical snapshots now live in [reference](reference/README.md), with hashes. They carry the existing requirements; copying them does not approve new behavior. Future amendments go in this folder's decision ledger. Do not sync from external copies silently.

## Preserve intent

The located [HTML workbench](reference/rewrite/design/ui-draft-proof-workbench.html), with [JavaScript](reference/rewrite/design/ui-draft-proof-workbench.js), supplies the visual direction the owner likes. Preserve it; behaviors rejected by the approved contract remain rejected. P0 proves interaction/desktop feasibility, not final polish. Rust native ownership does not require a Rust frontend.

No permanent deletion, V1 edits/cutover, personal config changes, real selection/clipboard/model access in the UI fixture, or invented desktop evidence. Publishing and system changes retain their separate authorization requirements.

The eight previous entry documents were copied into [archive/2026-09-28](archive/2026-09-28/) before revision. Their links retain original path semantics; use the current reference index for navigation.

