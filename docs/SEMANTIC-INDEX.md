# Semantic index — find the document you need instead of reading the workspace

Updated 2026-12-02. Use the indexes to locate material, then read the matching
source or owning document in the checkout. The [document map](DOCUMENT-MAP.md)
records which generation governs.

## Choose the lookup

| Question | Tool |
| --- | --- |
| What calls or depends on a symbol? | Codebase Memory project `D-Projects-Software-Stet`. Use `search_graph` and `trace_path`. |
| Where is a behavior implemented or documented? | `egindex.search` with `index="stet"`. Use `task="code"` for source or `task="search"` for prose. |
| Where is an exact filename, error or key? | Search the checkout with `rg`. |
| Which local build was actually tested? | Start with [STATUS](STATUS.md) and its dated evidence, then compare the live executable and artifact manifest. |

The Codebase Memory session project follows this checkout when its watcher is
active. Check `index_status` and use `check_index_coverage` for the changed paths.
If the project remains stale, re-index `D:/Projects/Software/Stet` with
`index_repository` and `persistence: false`. Codebase Memory stores its graph
outside the checkout.

## Use it

The semantic query and rebuild use the local embedding endpoint. Reuse a
compatible endpoint if it is already running. If the builder reports
`no embedding server at http://127.0.0.1:8099`, start the local embedder:

```bat
E:\AI\eg2-index\serve_embed.bat      REM serves http://127.0.0.1:8099
```

Then, from the workspace root:

```bat
semsearch "where is the clipboard privacy suppression flag written" -c stet --task code
semsearch "what does package 5 deliver and what is its exit evidence" -c stet --task search
semsearch "how are prompt templates wrapped for rewrite mode" -c stet --task code -k 10
semsearch "current open gates" -c stet --task search --json
```

The tracked wrappers delegate to the same corpus:

```bat
.semantic-index\search.cmd "where is the clipboard privacy suppression flag written" --task code
```

The result includes a path, line span, score and snippet. `--json` produces
machine-readable output.

Agents with MCP support can call the same index as a tool ("`egindex mcp`" in
`E:\AI\eg2-index`, tools `search` and `stats`) instead of shelling out.

Rebuild after substantive edits with the canonical registry command:

```bat
E:\AI\eg2-index\.venv\Scripts\python.exe -B E:\AI\Harness\tools\build_corpora.py stet
```

or `.semantic-index\rebuild.cmd`. Wait for the rebuild to finish, then check
`egindex.stats(index="stet")` and sample an edited file with a search. A stale
result should be checked against the checkout.

## What is indexed

| | |
|---|---|
| Registry entry | `stet` → `D:/Projects/Software/Stet`, `E:\AI\eg2-index\indexes\stet.sqlite` |
| Historical corpus, 2026-10-11 | 179 files / 2,439 chunks; retained at `E:\AI\eg2-index\indexes\stet-v2.sqlite` |
| Current build includes | Source, docs, tools, fixtures and `docs/evidence/`, subject to the registry excludes |
| Current build excludes | `archive/`, `target/`, `.runtime/`, `.semantic-index/`, `dist/`, `spikes/`, `assets/`, `crates/stet-desktop/gen/` |
| Model | EmbeddingGemma 2 (768-d, local, Apache 2.0) via llama.cpp |
| Rebuild | Incremental through the shared registry. Check `egindex.stats` for live counts and build time. |

The October 27 audit copy and the October 11 `stet-v2.sqlite` are historical
measurements. Query and rebuild the canonical registry entry `stet`. Keep raw
logs and local evidence under `.runtime/` and working plans under `.planning/`.

Two hygiene rules earn their keep, measured on 2026-10-11: the pre-edit snapshots were
byte-identical twins of current documents that outranked them (dropping them and the
lockfiles took the corpus from 2,446 to 2,237 chunks), and embedded base64 payloads were
replaced with a placeholder, which cut the vault's `cv.html` from 102 chunks to 18 and
stopped image blobs from taking every CV query.

Why raw artifact trees are excluded: the 2026-10-11 measurement found 22,994 run
output files there, including Electron profiles, toolchains, build objects and 1,989
empty files. Those artifacts were subsequently retired. The committed reports
under `docs/evidence/` remain readable through the map and are eligible for the
current build. Treat a hit from a still-running or partial build as a lead only;
check `corpus_hint.py` or `egindex.stats` for the finished count and build time.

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
`archive/workspace-2026-10-24/v2-history/.semantic-index/duplicate-report.json`
(the former live copy is retired). Only six pairs reach 40 % two-way coverage across
the corpus, and each is intentional. The four `pre-edit` pairs are now excluded from the
index (they remain on disk as hash-locked provenance); their rows are kept here as the
record of why nothing in `docs/` was deleted:

| Coverage | Pair | Verdict |
|---|---|---|
| 1.00 | `docs/P2-SCOPE.md` ↔ `docs/archive/2026-09-30-consolidation/pre-edit/docs/P2-SCOPE.md` | Hash-locked pre-edit snapshot. Excluded from the index, kept on disk |
| 1.00 | `docs/design/logo-exploration-2026-10-09/caret-study.html` ↔ `index.html` | Historical generated copies; the exploration folder was retired on 2026-10-24 |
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

- Update [DOCUMENT-MAP](DOCUMENT-MAP.md) after moving documents, then rebuild the
  corpus with `build_corpora.py stet` (or `.semantic-index\rebuild.cmd`) before relying
  on another semantic hit.
- Deleted or renamed files are dropped on rebuild with `--prune` (already the default in
  the registry build).
- Corpus roots, excludes and database names live in
  `E:\AI\Harness\tools\semantic_corpora.py`; change them there, not in a second copy.
- The database and the two JSON reports are local, regenerable products; the
  `.semantic-index/README.md`, `search.cmd` and `rebuild.cmd` are tracked.
- Index internals, the server flags and the model install: `E:\AI\eg2-index\README.md`
  and `LOCAL-INSTALL.md`.
