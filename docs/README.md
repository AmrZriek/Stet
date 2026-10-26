# Start here — Stet V2

Updated 2026-10-24. This is the only implementation entry point. An assignment to review/tidy documentation ends with that work; it does not start application implementation. When assigned implementation, carry the approved rewrite through the ordered packages to a verified Windows release candidate and concrete release proposal.

Looking for a specific file? The [document map](DOCUMENT-MAP.md) catalogues every
Markdown file in the workspace — active, evidence, code-level, archived and
local-only — with what it is and when to open it.

The [semantic index](SEMANTIC-INDEX.md) documents the shared `stet` corpus, its
query/rebuild commands and document precedence. The corpus is registered in
`E:\AI\Harness\tools\semantic_corpora.py` and stored at
`E:\AI\eg2-index\indexes\stet.sqlite`; rebuild it after substantive edits.
The snapshots in `docs/archive/` remain hash-locked provenance and must not be edited.

## Resume the current work

Read [STATUS](STATUS.md) and [TODO](TODO.md). Then open only the matching [implementation-plan](IMPLEMENTATION-PLAN.md) section and [reuse strategy](REUSE-STRATEGY.md). Inspect actual source and preserve concurrent changes.

Phases 0–2 closed under the 2026-10-02 owner amendment after useful library substitutions and a practical text/clipboard check. Earlier remaining-manual-matrix instructions are historical. Keep known limitations visible in production work without restarting the probe campaign.

Computer use uses owned fixtures with one desktop owner at a time. An owner instruction from 2026-10-10 assigns computer use and trivial tasks to GPT-6 Luna for token efficiency; diagnosis and acceptance stay with the coordinator. Detailed P2 repair documents and old handoffs are investigation references, not a required startup reading list.

The implementation root is `D:/Projects/Software/Stet/`, consolidated from the former
`Stet v2` workspace on 2026-10-24. V1 source and retained profile files are read-only
reference under `archive/stet-v1/`. Historical `std v2/` write paths map to the current
implementation, never to that V1 archive. See the [workspace archive](../archive/README.md)
and [consolidation record](evidence/workspace-consolidation-2026-10-24.md) for retained
paths and retired artifacts.

## Document ownership

| Document | Owns / when to read |
|---|---|
| This page | Startup, continuation, authority and document maintenance |
| [DOCUMENT-MAP](DOCUMENT-MAP.md) | Where every other Markdown file lives, what it is and when to open it |
| [SEMANTIC-INDEX](SEMANTIC-INDEX.md) | Local semantic search over code and documents, document precedence when several generations match, and the duplicate findings |
| [STATUS](STATUS.md) | Latest known evidence and technical-checkpoint pointer |
| [TODO](TODO.md) | Task IDs, open gates and carried debt |
| [OWNER-VERIFICATION](OWNER-VERIFICATION.md) | **The only owner-check list**: every remaining owner-only check by surface, with steps, the observation that means pass, the automated evidence behind it and what only a human can observe. Nothing in it is claimed as passed |
| [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md) | All package deliverables, dependencies, exits and release checks |
| [DECISIONS](DECISIONS.md) | Current amendments and unresolved choices |
| [REUSE-STRATEGY](REUSE-STRATEGY.md) | Component selection, provenance, compatibility and adoption |
| [DESIGN](DESIGN.md) | Desktop surface, colour and interaction rules; read before changing UI appearance or Review behavior |
| [P2-SCOPE](P2-SCOPE.md), [repair plan](P2-CORRECTNESS-PLAN.md), [checkpoint](P2-CORRECTNESS-CHECKPOINT.md) | Technical resumption, correctness design and bounded native fixture contract |
| [CODEX-COMPUTER-USE-HANDOFF](CODEX-COMPUTER-USE-HANDOFF.md) | Completed GPT-6 Luna GUI-testing assignment and its dispatch receipt; do not rerun by default |
| [Detailed contracts](contracts/README.md) | Product requirements, settings map, prompts/evaluation and V1 reuse; read by task |
| [Design HTML](design/ui-draft-proof-workbench.html) | Owner-liked visual direction; approved behavior overrides draft-only controls |
| [Logo reference](../logo.svg) and [design draft](design/ui-draft-proof-workbench.html) | Selected mark and approved warm palette; earlier logo exploration was retired |
| [Workspace archive](../archive/README.md), [document archive](archive/README.md) and dated evidence | V1/reference files, superseded documents or a specific prior result; never a competing task list |
| [Document map §7](DOCUMENT-MAP.md#7-archive--docsarchive) | File-by-file index of all three archive collections, including the original rewrite plan |

## Authority

Current explicit owner instructions and safety rules come first. DECISIONS amends the [approved product baseline](contracts/DECISION-BRIEF.md). IMPLEMENTATION-PLAN governs execution; detailed task contracts retain requirements except where explicitly amended. STATUS/TODO/reports describe evidence, not permission to weaken requirements.

Old rewrite plans, session prompts, model routing and alternative designs are archived, not
lost. All forty survive byte-identically at
[archive/2026-09-30-consolidation/reference/rewrite/](archive/2026-09-30-consolidation/reference/rewrite/);
start from its [INDEX](archive/2026-09-30-consolidation/reference/rewrite/INDEX.md) if you
need the original reasoning. Their phase numbering, Rust-only frontend interpretation,
in-place migration/deletion, old guard rules and stale provider/model availability do not
govern. The five detailed contracts retain their original text; [their index](contracts/README.md)
explains historical paths and superseded clauses.

## Continue implementation across gates

Implement and verify the next scoped task, record evidence, then continue to the next unblocked task after lead acceptance. Package boundaries do not require the owner to say “continue.” One integrator owns composition/manifests; delegate only when currently authorized. Preserve other sessions' work and do not commit it as your own.

Ask the owner only for unavailable artifacts/environment, required physical/human judgment, an unresolved consequential product choice, or an action requiring separate permission. Prepare the build, exact short steps and expected observations first; bundle shared setup. Continue useful independent work inside the current package while waiting. An unanswered request is neither approval nor a pass. Routine reading, coding and tests stay with the agent.

After three failed hypotheses, stop code changes and reassess evidence. Read-only diagnosis may continue; ask for context only if it blocks a useful next step. Stop an injected-input route when its visible control fails. Do not reset failure counts by changing models or rewriting the plan.

A pause report states reached outcome/evidence, exact owner action, why the owner is needed, prepared artifacts, and the next action after the reply. Preserve the implementation objective across compaction; checkpoint honestly when a hard limit prevents further work.

## Keep documents small and current

Update STATUS for a changed checkpoint, TODO for a changed gate, and DECISIONS for a material choice with explicit supersession. Put detailed attempts in one dated report. Read progressively; do not ingest the archive each session or repeat checks without changed inputs, failure or unresolved concern.

After a package closes, archive its execution-only scope/repair/checkpoint documents after transferring surviving requirements into active contracts and linking final evidence. Preserve identities/results; no deletion. Add a document only if an existing owner cannot hold the information clearly. Retired handoffs and provider/session narratives stay retired.

Update [DOCUMENT-MAP](DOCUMENT-MAP.md) in the same edit whenever a document is added,
removed, promoted, archived or renamed, or a link target moves. It stays navigation only.
Byte-identical snapshots and pre-edit copies are hash-locked in the archive manifests: never
edit one to repair a link. Record the defect in the map and give the current location there.

The committed record of a run is its report under `docs/evidence/`. The former root
`evidence/` and obsolete runtime/spike artifacts were retired during workspace cleanup.
Historical reports retain the paths they observed; those paths do not promise a live
artifact. New local output belongs under `.runtime/scratch/<task>/`.

## Completion and external prerequisites

Done means all mandatory Windows gates pass: product journeys, native safety/compatibility, engine/model/prompt qualification, installation/update/rollback and provenance. Missing mandatory evidence means incomplete. Publishing/cutover/system changes require separate authorization; Mac release has its hardware gate.

Transfer does not bundle V1 source, personal profiles, backend/model artifacts or the build/desktop environment. Obtain read-only V1 source for reuse, identified backend/GGUF artifacts for engine tests, and real Windows/display/IME setup for desktop gates. Maps/screenshots do not replace these inputs. Mac requires hardware.
