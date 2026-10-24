# Semantic index — find the document you need instead of reading the workspace

Added 2026-10-11. Navigation aid only: it owns no requirement, decision, gate, plan or
evidence, and where it disagrees with a document it points at, that document wins.

Current state, 2026-10-24: the workspace is now `D:/Projects/Software/Stet`; the
semantic database is absent and was neither used nor refreshed for consolidation.
Run `.semantic-index\rebuild.cmd` before querying. Its `--exclude archive` skips
directories named `archive`, including the new root archive and `docs/archive`,
so historical material does not compete with current source. The former
`--exclude evidence` was removed because it also excluded committed
`docs/evidence/` reports. Raw output now belongs under the excluded `.runtime/`
or `spikes/` trees. Source documents remain unchanged on disk.
Shared harness configurations were not changed by this move; connections configured
with the old absolute database path need a separate update before use.

The 2026-10-11 census counted 185 Markdown files and 23,256 files including probe
output. Those counts and the corpus statistics below are historical measurements,
not current coverage. The [document map](DOCUMENT-MAP.md) remains the navigation
catalogue; [workspace cleanup](evidence/workspace-consolidation-2026-10-24.md)
records retired artifacts.
The semantic index answers "where is X handled / what does phase 5 require" with the
handful of chunks that actually match, so a session can read two files instead of thirty.

## Use it

The embedding endpoint must be running (local, no network):

```bat
E:\AI\eg2-index\serve_embed.bat      REM once; serves http://127.0.0.1:8099
```

Then, from the workspace root:

```bat
.semantic-index\search.cmd "where is the clipboard privacy suppression flag written" --task code
.semantic-index\search.cmd "what does package 5 deliver and what is its exit evidence" --task search
.semantic-index\search.cmd "how are prompt templates wrapped for rewrite mode" --task code --top 10
.semantic-index\search.cmd "current open gates" --task search --json
```

Output: `score  path:start-end` plus a snippet. `--task search` for documents,
`--task code` for source. `--json` is for tool calls. One query costs ~0.5 s.

Agents with MCP support can call the same index as a tool ("`egindex mcp`" in
`E:\AI\eg2-index`, tools `search` and `stats`) instead of shelling out.

## What is indexed

| | |
|---|---|
| Historical corpus, 2026-10-11 | 169 files / 2,237 chunks (~3.0 M characters); no current database |
| Current rebuild includes | Active `docs/`, `crates/`, `tools/`, root files, subject to the directory-name exclusions below |
| Excluded | Directories named `archive` (including root `archive/` and `docs/archive/`), `spikes/`, `target/`, `.git/`, `.runtime/`, hidden directories, files over 1 MB, generated lockfiles and `pre-edit/` snapshots |
| Model | EmbeddingGemma 2 (768-d, local, Apache 2.0) via llama.cpp |
| Rebuild | `.semantic-index\rebuild.cmd` — incremental; unchanged files are skipped, seconds for a docs-only edit |

Two hygiene rules earn their keep, measured on 2026-10-11: the pre-edit snapshots were
byte-identical twins of current documents that outranked them (dropping them and the
lockfiles took the corpus from 2,446 to 2,237 chunks), and embedded base64 payloads were
replaced with a placeholder, which cut the vault's `cv.html` from 102 chunks to 18 and
stopped image blobs from taking every CV query.

Why raw artifact trees are excluded: the 2026-10-11 measurement found 22,994 run
output files there, including Electron profiles, toolchains, build objects and 1,989
empty files. Those artifacts were subsequently retired. The committed reports
under `docs/evidence/` remain readable through the map and are eligible for the
next rebuild. No fresh index coverage is claimed until that rebuild is verified.

## Precedence when the index returns several generations of the same name

The index returns what matches textually; it cannot know which generation governs.
Apply the tiers in [DOCUMENT-MAP §1](DOCUMENT-MAP.md#1-authority-tiers) yourself:

1. `docs/*.md` current documents (README, STATUS, TODO, OWNER-VERIFICATION, IMPLEMENTATION-PLAN, DECISIONS, REUSE-STRATEGY, the P2 trio, contracts) beat everything below them.
2. `docs/archive/**` is **provenance only** — never a competing task list. Its pre-edit
   snapshots and dated generations are hash-locked against the manifests, so they are
   deliberately duplicated text and must never be edited or "deduplicated".
3. Same-named files do not mean the same content. Measured duplication (chunk-level,
   2026-10-11):

| Name | Copies | Verdict |
|---|---|---|
| `README.md` | 13 | Different documents in different directories; only `docs/README.md` is the entry point |
| `IMPLEMENTATION-PLAN.md` | 5 | One current (`docs/`) plus four archived generations with different package numbering — use `docs/IMPLEMENTATION-PLAN.md` |
| `DECISIONS.md` | 4 | One current, one rewrite-era, two archived generations |
| `HANDOFF.md`, `STATUS.md`, `TODO.md`, `CONTINUE.md`, `CODEX-HANDOFF.md` | 2–4 each | Same pattern: current copy in `docs/`, the rest provenance |

When a query returns an `docs/archive/...` path for something that should be current,
re-run it with the current file name in mind or open the current document listed in
[DOCUMENT-MAP](DOCUMENT-MAP.md).

## Duplicate findings (chunk-level, 2026-10-11)

Method: every chunk of file A compared with every chunk of file B; coverage = share of
chunks with a counterpart at cosine ≥ 0.97, taken in both directions. Report:
`.semantic-index/duplicate-report.json`. Only six pairs reach 40 % two-way coverage across
the corpus, and each is intentional. The four `pre-edit` pairs are now excluded from the
index (they remain on disk as hash-locked provenance); their rows are kept here as the
record of why nothing in `docs/` was deleted:

| Coverage | Pair | Verdict |
|---|---|---|
| 1.00 | `docs/P2-SCOPE.md` ↔ `docs/archive/2026-09-30-consolidation/pre-edit/docs/P2-SCOPE.md` | Hash-locked pre-edit snapshot. Excluded from the index, kept on disk |
| 1.00 | `docs/design/logo-exploration-2026-10-09/caret-study.html` ↔ `index.html` | Both generated by `build_caret_study.py`; the folder README documents them as the same study. Keep |
| 0.99 | `crates/stet-desktop/gen/schemas/desktop-schema.json` ↔ `windows-schema.json` | Generated Tauri schemas. Keep |
| 0.80 | `docs/P2-CORRECTNESS-PLAN.md` ↔ its pre-edit snapshot | Snapshot. Excluded from the index |
| 0.53 | `docs/REUSE-STRATEGY.md` ↔ its pre-edit snapshot | Snapshot (later edited). Excluded from the index |
| 0.46 | `docs/archive/2026-09-28/docs/STATUS.md` ↔ `docs/archive/.../retired/docs/SESSION-HISTORY.md` | Two archived records that share a lot of text; historical. Keep |

The 2026-10-11 document review found intentional archive snapshots, generated
files and design-kit copies; that historical finding is not a current whole-tree
retention rule. The measurable
waste in the tree was in the run-artifact directories: 3,526 duplicate groups,
13,140 redundant files, 679 MB, of which 10,846 copies (664 MB) under
`spikes/p0-native/evidence/**` were moved to the Windows Recycle Bin on 2026-10-11
(one copy of every file kept; manifest at `.semantic-index/recycled-duplicates.json`,
recycle command `E:\AI\eg2-index\tools\recycle_dupes.py`).

## Maintenance

- Update [DOCUMENT-MAP](DOCUMENT-MAP.md) after moving documents. Refresh the index
  on demand before using semantic search; the 2026-10-24 cleanup did not rebuild it.
- Deleted or renamed files are dropped on rebuild with `--prune` (already the default in
  `rebuild.cmd`).
- The database and the two JSON reports are gitignored local build products; the
  `.semantic-index/README.md`, `search.cmd` and `rebuild.cmd` are tracked.
- Index internals, the server flags and the model install: `E:\AI\eg2-index\README.md`
  and `LOCAL-INSTALL.md`.
