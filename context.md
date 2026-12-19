---
type: context
project: stet
status: active
source: D:\Projects\Software\Stet\docs\README.md
source_sha256: 92b6775e53d6287b81325054be8589aa6903b6ced831d2cdd4614decba843a24
copied: 2026-12-17T15:05:00Z
renderer: sync-projects/2
tags: [stet, context]
---

# Start here - Stet

Updated 2026-11-27. This guide routes Stet engineering work to the owning
documents. Work within the current assignment and use the package plan for
implementation scope and exits.

Looking for a specific file? The [document map](file:///D:/Projects/Software/Stet/docs/DOCUMENT-MAP.md) catalogues every
Markdown file in the workspace — active, evidence, code-level, archived and
local-only — with what it is and when to open it.

The [retrieval guide](file:///D:/Projects/Software/Stet/docs/SEMANTIC-INDEX.md) covers the shared `stet` corpus,
Codebase Memory, refresh commands and document precedence.
The snapshots in `docs/archive/` remain hash-locked provenance and must not be edited.

## Resume the current work

Read [STATUS](file:///D:/Projects/Software/Stet/docs/STATUS.md) for the staged build and latest evidence, then
[TODO](file:///D:/Projects/Software/Stet/docs/TODO.md) for open work. Select the matching [implementation plan](architecture.md)
section and [reuse strategy](file:///D:/Projects/Software/Stet/docs/REUSE-STRATEGY.md) for changes to a delivery package.
Inspect actual source and preserve concurrent changes.

Phases 0–2 closed under the 2026-10-02 owner amendment after useful library substitutions and a practical text/clipboard check. Earlier remaining-manual-matrix instructions are historical. Keep known limitations visible in production work without restarting the probe campaign.

Run desktop tests with owned fixtures and one desktop owner at a time. Read
detailed P2 repairs and earlier handoffs when investigating those changes.

The implementation root is `D:/Projects/Software/Stet/`, consolidated from the former
`Stet v2` workspace on 2026-10-24. V1 source and retained profile files are read-only
reference under `archive/stet-v1/`. Historical `std v2/` write paths map to the current
implementation, never to that V1 archive. See the [workspace archive](file:///D:/Projects/Software/Stet/archive/README.md)
and [consolidation record](file:///D:/Projects/Software/Stet/docs/evidence/workspace-consolidation-2026-10-24.md) for retained
paths and retired artifacts.

## Document ownership

| Document | Owns / when to read |
|---|---|
| This page | Startup, continuation, authority and document maintenance |
| [DOCUMENT-MAP](file:///D:/Projects/Software/Stet/docs/DOCUMENT-MAP.md) | Where every other Markdown file lives, what it is and when to open it |
| [SEMANTIC-INDEX](file:///D:/Projects/Software/Stet/docs/SEMANTIC-INDEX.md) | Local semantic search over code and documents, document precedence when several generations match, and the duplicate findings |
| [STATUS](file:///D:/Projects/Software/Stet/docs/STATUS.md) | Latest known evidence and technical-checkpoint pointer |
| [TODO](file:///D:/Projects/Software/Stet/docs/TODO.md) | Task IDs, open gates and carried debt |
| [OWNER-VERIFICATION](file:///D:/Projects/Software/Stet/docs/OWNER-VERIFICATION.md) | **The only owner-check list**: every remaining owner-only check by surface, with steps, the observation that means pass, the automated evidence behind it and what only a human can observe. Nothing in it is claimed as passed |
| [IMPLEMENTATION-PLAN](architecture.md) | All package deliverables, dependencies, exits and release checks |
| [DECISIONS](decisions.md) | Current amendments and unresolved choices |
| [REUSE-STRATEGY](file:///D:/Projects/Software/Stet/docs/REUSE-STRATEGY.md) | Component selection, provenance, compatibility and adoption |
| [DESIGN](file:///D:/Projects/Software/Stet/docs/DESIGN.md) | Desktop surface, colour and interaction rules; read before changing UI appearance or Review behavior |
| [P2-SCOPE](file:///D:/Projects/Software/Stet/docs/P2-SCOPE.md), [repair plan](file:///D:/Projects/Software/Stet/docs/P2-CORRECTNESS-PLAN.md), [checkpoint](file:///D:/Projects/Software/Stet/docs/P2-CORRECTNESS-CHECKPOINT.md) | Technical resumption, correctness design and bounded native fixture contract |
| [CODEX-COMPUTER-USE-HANDOFF](file:///D:/Projects/Software/Stet/docs/CODEX-COMPUTER-USE-HANDOFF.md) | Completed GPT-6 Luna GUI-testing assignment and its dispatch receipt; do not rerun by default |
| [Detailed contracts](file:///D:/Projects/Software/Stet/docs/contracts/README.md) | Product requirements, settings map, prompts/evaluation and V1 reuse; read by task |
| [Design HTML](file:///D:/Projects/Software/Stet/docs/design/ui-draft-proof-workbench.html) | Owner-liked visual direction; approved behavior overrides draft-only controls |
| [Logo reference](file:///D:/Projects/Software/Stet/logo.svg) and [design draft](file:///D:/Projects/Software/Stet/docs/design/ui-draft-proof-workbench.html) | Current light-blue framed-caret mark and approved warm palette; the older amber caret logo was retired |
| [Workspace archive](file:///D:/Projects/Software/Stet/archive/README.md), [document archive](file:///D:/Projects/Software/Stet/docs/archive/README.md) and dated evidence | V1/reference files, superseded documents or a specific prior result; never a competing task list |
| [Document map §7](file:///D:/Projects/Software/Stet/docs/DOCUMENT-MAP.md#7-archive--docsarchive) | File-by-file index of all three archive collections, including the original rewrite plan |

## Authority

Current explicit owner instructions and safety rules come first. DECISIONS amends the [approved product baseline](file:///D:/Projects/Software/Stet/docs/contracts/DECISION-BRIEF.md). IMPLEMENTATION-PLAN governs execution; detailed task contracts retain requirements except where explicitly amended. STATUS/TODO/reports describe evidence, not permission to weaken requirements.

Old rewrite plans, session prompts, model routing and alternative designs are archived, not
lost. All forty survive byte-identically at
[archive/2026-09-30-consolidation/reference/rewrite/](file:///D:/Projects/Software/Stet/docs/archive/2026-09-30-consolidation/reference/rewrite);
start from its [INDEX](file:///D:/Projects/Software/Stet/docs/archive/2026-09-30-consolidation/reference/rewrite/INDEX.md) if you
need the original reasoning. Their phase numbering, Rust-only frontend interpretation,
in-place migration/deletion, old guard rules and stale provider/model availability do not
govern. The five detailed contracts retain their original text; [their index](file:///D:/Projects/Software/Stet/docs/contracts/README.md)
explains historical paths and superseded clauses.

## Continue implementation across gates

Implement and verify the next scoped task, record evidence, then continue to the next unblocked task after lead acceptance. Package boundaries do not require the owner to say “continue.” One integrator owns composition/manifests; delegate only when currently authorized. Preserve other sessions' work and do not commit it as your own.

Ask the owner only for unavailable artifacts/environment, required physical/human judgment, an unresolved consequential product choice, or an action requiring separate permission. Prepare the build, exact short steps and expected observations first; bundle shared setup. Continue useful independent work inside the current package while waiting. An unanswered request is neither approval nor a pass. Routine reading, coding and tests stay with the agent.

After three failed hypotheses, stop code changes and reassess evidence. Read-only diagnosis may continue; ask for context only if it blocks a useful next step. Stop an injected-input route when its visible control fails. Do not reset failure counts by changing models or rewriting the plan.

A pause report states reached outcome/evidence, exact owner action, why the owner is needed, prepared artifacts, and the next action after the reply. Preserve the implementation objective across compaction; checkpoint honestly when a hard limit prevents further work.

## Keep documents small and current

Update STATUS for a changed checkpoint, TODO for a changed gate, and DECISIONS for a material choice with explicit supersession. Put detailed attempts in one dated report. Read progressively; do not ingest the archive each session or repeat checks without changed inputs, failure or unresolved concern.

After a package closes, archive its execution-only scope/repair/checkpoint documents after transferring surviving requirements into active contracts and linking final evidence. Preserve identities/results; no deletion. Add a document only if an existing owner cannot hold the information clearly. Retired handoffs and provider/session narratives stay retired.

Update [DOCUMENT-MAP](file:///D:/Projects/Software/Stet/docs/DOCUMENT-MAP.md) in the same edit whenever a document is added,
removed, promoted, archived or renamed, or a link target moves. It stays navigation only.
Byte-identical snapshots and pre-edit copies are hash-locked in the archive manifests: never
edit one to repair a link. Record the defect in the map and give the current location there.

Use `docs/evidence/` for portable run reports, `.runtime/` for raw local output, and
`.planning/` for local task checkpoints. The former root `evidence/` and obsolete
runtime/spike artifacts were retired during workspace cleanup. Historical reports
retain the paths they observed at the time of the run.

## Completion and external prerequisites

Done means all mandatory Windows gates pass: product journeys, native safety/compatibility, engine/model/prompt qualification, installation/update/rollback and provenance. Missing mandatory evidence means incomplete. Publishing/cutover/system changes require separate authorization; Mac release has its hardware gate.

Transfer does not bundle V1 source, personal profiles, backend/model artifacts or the build/desktop environment. Obtain read-only V1 source for reuse, identified backend/GGUF artifacts for engine tests, and real Windows/display/IME setup for desktop gates. Maps/screenshots do not replace these inputs. Mac requires hardware.
