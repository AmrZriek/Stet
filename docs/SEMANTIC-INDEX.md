# Semantic index — find the document you need instead of reading the workspace

Added 2026-10-11. Navigation aid only: it owns no requirement, decision, gate, plan or
evidence, and where it disagrees with a document it points at, that document wins.

**2026-11-02 availability:** the canonical `stet` corpus is queryable again. The 2026-10-27
blocker — vectors without a recorded `embedding_model_sha256` — was resolved by rebuilding the
canonical database with the current model fingerprint, so the audit scratch copy described
below is no longer the only searchable index and should not be preferred over the registry.
Two practical rules learned since:

- The rebuild needs the embedding endpoint; it does **not** start by itself in every
  environment. Start `E:\AI\eg2-index\serve_embed.bat` (llama-server, CPU,
  `http://127.0.0.1:8099`) first, otherwise `build_corpora.py` exits with
  `no embedding server at http://127.0.0.1:8099`.
- After substantive edits, rebuild before trusting a hit; a stale hit against a file you just
  changed is a defect in the index, not evidence about the code.

The 2026-10-27 audit index is retained only as a historical measurement:

```powershell
E:\AI\eg2-index\.venv\Scripts\python.exe -B E:\AI\eg2-index\egindex.py search --db D:\Projects\Software\Stet\.runtime\scratch\audit-2026-10-27\stet-audit.sqlite --query "your question" --task code
```

To refresh the audit copy with the registered exclusions:

```powershell
E:\AI\eg2-index\.venv\Scripts\python.exe -B E:\AI\eg2-index\egindex.py build --root D:\Projects\Software\Stet --db D:\Projects\Software\Stet\.runtime\scratch\audit-2026-10-27\stet-audit.sqlite --exclude archive --exclude target --exclude .runtime --exclude .semantic-index --exclude dist --task code --prune
```

Current state, 2026-11-02: the canonical corpus registry is
`E:\AI\Harness\tools\semantic_corpora.py`; its `stet` entry points at
`D:/Projects/Software/Stet` and `E:\AI\eg2-index\indexes\stet.sqlite` — the same
database the OpenCode/OMP MCP registries and `semsearch -c stet` read.
`.semantic-index\rebuild.cmd` and `search.cmd` delegate to those canonical tools.
The build excludes `archive`, `target`, `.runtime`, `.semantic-index` and `dist`;
`spikes/` and `docs/evidence/` are eligible. Measured on 2026-11-02: an incremental rebuild
after a documentation-and-frontend edit re-indexed 38 changed files into 1,171 chunks in
12.3 minutes on the CPU embedder, leaving **587 files / 6,809 chunks** in the canonical
database. Treat that as the working scale: minutes per handful of changed documents, so
run it as a background task and do not block a reply on it. The October 11 historical
build remains at `E:\AI\eg2-index\indexes\stet-v2.sqlite` (179 files / 2,439 chunks) and
is not a second queryable corpus. The project-local `.semantic-index\stet-v2.sqlite` is
an empty ignored placeholder. Raw output belongs under the excluded `.runtime/` tree.
Source documents remain unchanged on disk.

The 2026-10-11 census counted 185 Markdown files and 23,256 files including probe
output. Those counts and the corpus statistics below are historical measurements,
not current coverage. The [document map](DOCUMENT-MAP.md) remains the navigation
catalogue; [workspace cleanup](evidence/workspace-consolidation-2026-10-24.md)
records retired artifacts.
The semantic index answers "where is X handled / what does phase 5 require" with the
handful of chunks that actually match, so a session can read two files instead of thirty.

## Use it

The embedding endpoint must be running (local, no network). Harnesses auto-start it in
most environments; when `build_corpora.py` reports
`no embedding server at http://127.0.0.1:8099`, start it once:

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

Output: path, line span, score and a snippet. `--task search` for documents,
`--task code` for source. `--json` is for tool calls. One query costs ~0.5 s.

Agents with MCP support can call the same index as a tool ("`egindex mcp`" in
`E:\AI\eg2-index`, tools `search` and `stats`) instead of shelling out.

Rebuild after substantive edits with the canonical registry command:

```bat
E:\AI\eg2-index\.venv\Scripts\python.exe -B E:\AI\Harness\tools\build_corpora.py stet
```

or `.semantic-index\rebuild.cmd`. Check `corpus_hint.py` or `egindex.stats` for the
finished count and build time; a partial build must not be presented as complete.

## What is indexed

| | |
|---|---|
| Registry entry | `stet` → `D:/Projects/Software/Stet`, `E:\AI\eg2-index\indexes\stet.sqlite` |
| Historical corpus, 2026-10-11 | 179 files / 2,439 chunks; retained at `E:\AI\eg2-index\indexes\stet-v2.sqlite` |
| Current build includes | Source, docs, tools, fixtures, `spikes/` and `docs/evidence/`, subject to the registry excludes |
| Current build excludes | `archive/`, `target/`, `.runtime/`, `.semantic-index/`, `dist/` |
| Scale | 587 files / 6,809 chunks measured 2026-11-02; an incremental rebuild costs minutes, not hours |
| Model | EmbeddingGemma 2 (768-d, local, Apache 2.0) via llama.cpp |
| Rebuild | `build_corpora.py stet` — incremental; unchanged files are skipped, minutes per handful of changed documents |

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
