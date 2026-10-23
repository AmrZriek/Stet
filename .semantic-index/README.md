# .semantic-index — queryable index of this workspace

A local vector index of the Stet v2 workspace (code + docs), built with
**EmbeddingGemma 2** through the toolkit at `E:\AI\eg2-index`. Its purpose: an agent
answering "where is X" or "what does phase 5 require" retrieves the few chunks that
matter instead of reading every document in `docs/`.

**Start with [`../docs/SEMANTIC-INDEX.md`](../docs/SEMANTIC-INDEX.md)** — usage,
document precedence rules and the duplicate findings live there.

## Contents

| File | What |
|---|---|
| `stet-v2.sqlite` | The index: 169 files / 2,237 chunks, 768-d float32 vectors, relative paths |
| `search.cmd` | One-shot query wrapper (`search.cmd "your question" [--task code]`) |
| `rebuild.cmd` | Incremental re-index of this workspace (skips unchanged files) |
| `duplicate-report.json` | Chunk-level near-duplicate pairs (see docs/SEMANTIC-INDEX.md) |
| `duplicate-files.json` | Exact-duplicate file groups across the whole tree |

`stet-v2.sqlite` and the two JSON reports are gitignored: they are local, regenerable
build products, not source. They were recycled to the Recycle Bin on 2026-10-23 during
the runtime cleanup, so run `rebuild.cmd` before `search.cmd` returns results again.

## Quick use

The embedding endpoint is started **on demand by whichever harness searches first** and
stopped when that harness closes or after 15 idle minutes, so there is nothing to launch
by hand and nothing resident at boot. When you are indexing or testing outside a harness,
start it yourself with `E:\AI\eg2-index\serve_embed.bat`.

```bat
REM query from a shell (starts nothing; the harnesses own the endpoint)
.semantic-index\search.cmd "where is the privacy suppression flag written" --task code
.semantic-index\search.cmd "which package owns the model engine handshake" --task search --top 5

REM after editing docs or source
.semantic-index\rebuild.cmd
```

Output is `score  path:start-end` plus a snippet. `--json` returns machine-readable
hits for tool calls.

## Notes

- The index stores paths relative to the workspace root, so it survives moving the
  checkout. If the root moves, rebuild once.
- Chunking: 1,300-character targets with 180-character line-aligned overlap, hard
  capped per chunk; documents are embedded as `title: <path> | text: <chunk>` and
  queries carry the task prefix (`task: search result | query: ...` for docs,
  `task: code retrieval | query: ...` for code).
- Excluded from indexing: `spikes/`, `evidence/`, `target/`, `.git/`, `.runtime/`, hidden
  directories, any file over 1 MB, generated lockfiles (`Cargo.lock`, `package-lock.json`,
  …), and `docs/archive/**/pre-edit/` snapshots (byte-identical copies of current docs
  that otherwise win queries against them). Embedded base64 payloads inside text files
  are replaced with a placeholder before embedding, because they carry no meaning and
  dominate the file they sit in.
- Rebuild is incremental (size + mtime gate), so a docs-only edit re-embeds seconds
  of work. `egindex.py build --prune` also drops deleted files.
