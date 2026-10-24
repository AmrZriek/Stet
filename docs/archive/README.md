# Historical material — not execution instructions

Start implementation at [../README](../README.md). The current plan and decision amendments govern. Do not follow a historical handoff, old phase number, provider/model route, deletion instruction or stale repair list merely because it exists here.

The 2026-09-30 consolidation moved and re-pointed documents. It deleted nothing. The
original rewrite plan was relocated and superseded in authority, not rewritten away; all
forty of its files survive byte-identically. The full file-by-file index, including a
trust level per rewrite document, is in the
[document map §7](../DOCUMENT-MAP.md#7-archive--docsarchive).

## Collections

| Collection | Files | Purpose |
|---|---|---|
| [2026-09-30 consolidation](2026-09-30-consolidation/) | 70 | Superseded entry points/reviews; older rewrite audits/specs/research; retired baseline execution documents |
| [2026-09-30 planning](2026-09-30-planning/) | 5 | Documents before the library/framework amendment |
| [2026-09-28](2026-09-28/) | 8 | Earlier entry documents and acceptance narratives |

## 2026-09-30 consolidation

[REVIEW.md](2026-09-30-consolidation/REVIEW.md) records what was changed, the later-package
clarifications and the verification performed. Four sub-collections:

| Sub-collection | Files | Purpose |
|---|---|---|
| [pre-edit/](2026-09-30-consolidation/pre-edit/README.md) | 11 | Byte-identical copies of the active documents as they stood immediately before the consolidation edit |
| [retired/](2026-09-30-consolidation/retired/docs/GOAL.md) | 8 | Baseline execution documents replaced by the current plan: GOAL, HANDOFF, CONTINUE, CODEX-HANDOFF, IMPLEMENTATION-STATUS, P0-ACCEPTANCE, PROJECT-REVIEW, SESSION-HISTORY |
| [reference/std-v2/](2026-09-30-consolidation/reference/std-v2/README.md) | 8 | The approved 2026-09-26 planning package that replaced `rewrite/` as authority |
| [reference/rewrite/](2026-09-30-consolidation/reference/rewrite/INDEX.md) | 40 | **The original rewrite plan and its audits.** All present and byte-identical |

Five of the thirteen `std-v2` documents were promoted byte-identically into the active
[contracts](../contracts/README.md); the other eight stayed in the archive. The move
manifest records all 71 moves with original path, new path and SHA-256.

### The original rewrite plan

Start at [rewrite/INDEX.md](2026-09-30-consolidation/reference/rewrite/INDEX.md). It
carries its own document map and trust level, a locked-decision table, the highest-value
findings and an honesty register of what is *not* established.

| Need | File |
|---|---|
| Orientation, decisions, honesty register | [INDEX.md](2026-09-30-consolidation/reference/rewrite/INDEX.md) |
| The original master plan (superseded, provenance) | [PLAN-V2.md](2026-09-30-consolidation/reference/rewrite/PLAN-V2.md) |
| Rewrite decision log D-V2-01…11 | [DECISIONS.md](2026-09-30-consolidation/reference/rewrite/DECISIONS.md) |
| Verified V1 defects F1–F9 | [FINDINGS.md](2026-09-30-consolidation/reference/rewrite/FINDINGS.md) |
| Engineering terms explained | [TEACHING.md](2026-09-30-consolidation/reference/rewrite/TEACHING.md) |
| Specs, manifests, research, benchmarks, design directions and reviews | [document map §7.3](../DOCUMENT-MAP.md#73-2026-09-30-consolidation--70-files) |

Its P0–P7 phase numbering, in-place-migration/deletion instruction, Rust-only frontend
interpretation and blanket macOS exclusion are superseded by
[DECISIONS](../DECISIONS.md). Its measurements, inventories and verified source facts
remain dated evidence. Semantic guards remain removed; that clause still binds.

### Manifests and integrity

The consolidation preserves the [pre-edit manifest](2026-09-30-consolidation/PRE-EDIT-MANIFEST.json)
and [move manifest](2026-09-30-consolidation/MOVE-MANIFEST.json). Each moved file has its
original path, new path and SHA-256. Reference snapshots remain byte-identical; their
original [snapshot manifest](2026-09-30-consolidation/reference/SNAPSHOT-MANIFEST.json)
records historical destination paths, so consult the move manifest for present locations.
Historical relative links retain original path semantics and are not a current navigation
system. **Files covered by a manifest must not be edited to repair a link** — they are
hash-locked; record the defect in the document map instead.

Recomputed 2026-10-04: 71/71 moves present and identical, 11/11 pre-edit copies present and
identical, 69/69 snapshots resolvable and identical, 5/5 contracts byte-identical.

## What to read for a specific question

| Question | Source |
|---|---|
| What should I do next | [STATUS](../STATUS.md) and [TODO](../TODO.md) |
| Which package, inputs, exit evidence | [IMPLEMENTATION-PLAN](../IMPLEMENTATION-PLAN.md) |
| Why a decision was changed | [DECISIONS](../DECISIONS.md) |
| Which component to adopt | [REUSE-STRATEGY](../REUSE-STRATEGY.md) |
| A specific prior P2 result | [P2-CORRECTNESS-CHECKPOINT](../P2-CORRECTNESS-CHECKPOINT.md) and [dated evidence](../evidence/p2-qualification-2026-10-02.md) |
| A source dispute or audit checkbox disposition | [audit resolution](2026-09-30-consolidation/reference/std-v2/AUDIT-RESOLUTION.md) and [source evidence](2026-09-30-consolidation/reference/std-v2/EVIDENCE.md) |
| Why a V1 module exists or what it promised | [old detailed package plan](2026-09-30-consolidation/reference/std-v2/IMPLEMENTATION-PLAN.md); the active plan carries its requirements |
| Provenance of the earlier consolidation itself | [REVIEW.md](2026-09-30-consolidation/REVIEW.md) and [planning report](../evidence/planning-review-2026-09-30.md) |

The prior P0 [worksheet](2026-09-30-consolidation/retired/docs/P0-ACCEPTANCE.md),
[session history](2026-09-30-consolidation/retired/docs/SESSION-HISTORY.md),
[owner review](2026-09-30-consolidation/retired/docs/PROJECT-REVIEW.md) and pre-edit STATUS
preserve historical evidence. Current P0 debt lives in TODO. Dated reports under
`../evidence/` and probe evidence directories remain in place; a report qualifies only its
identified source/binary.

## V1-side archive

The same consolidation archived 52 original V1 planning Markdown files in
`D:/Projects/Software/Stet/`. They are **not** in this workspace; their locations are
recorded in the V1 move manifest there. Obtain a read-only V1 checkout before any module
reuse or source-specific regression.

No files were deleted. Do not turn archival cleanup into V1 source/profile cleanup or a cutover action.
