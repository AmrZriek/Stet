# .semantic-index — queryable index of this workspace

Local semantic search tooling for the Stet workspace (code + docs), using
**EmbeddingGemma 2** through the toolkit at `E:\AI\eg2-index`. Its purpose: an agent
answering "where is X" or "what does phase 5 require" retrieves the few chunks that
matter instead of reading every document in `docs/`.

**Start with [`../docs/SEMANTIC-INDEX.md`](../docs/SEMANTIC-INDEX.md)** — usage,
document precedence rules and the duplicate findings live there.

## Contents

| File | What |
|---|---|
| `stet-v2.sqlite` | Local database, currently absent; historical 2026-10-11 build: 169 files / 2,237 chunks, 768-d vectors |
| `search.cmd` | One-shot query wrapper (`search.cmd "your question" [--task code]`) |
| `rebuild.cmd` | Incremental re-index of this workspace (skips unchanged files) |
| Historical JSON reports | Previous duplicate findings; local copies retired in the workspace archive |

`stet-v2.sqlite` and JSON reports are local, regenerable products, not source. The
database is absent; semantic search was neither used nor refreshed for the
2026-10-24 consolidation. Previous reports and the one-off `_recycle.ps1` are
retired under `archive/workspace-2026-10-24/v2-history/.semantic-index/`. Run
`rebuild.cmd` before `search.cmd` can return results. The active root is now
`D:/Projects/Software/Stet`; shared harness database paths were not changed.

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
- Excluded from indexing: directories named `archive` (including `docs/archive/`),
  `spikes/`, `target/`, `.git/`, `.runtime/`, hidden
  directories, any file over 1 MB, generated lockfiles (`Cargo.lock`, `package-lock.json`,
  …), and `docs/archive/**/pre-edit/` snapshots (byte-identical copies of current docs
  that otherwise win queries against them). Embedded base64 payloads inside text files
  are replaced with a placeholder before embedding, because they carry no meaning and
  dominate the file they sit in.
- Directory exclusions match names at every depth. The former `--exclude evidence`
  was removed so committed `docs/evidence/` reports remain eligible; new raw output
  belongs under the already-excluded `.runtime/` or `spikes/` trees.
- Rebuild is incremental (size + mtime gate), so a docs-only edit re-embeds seconds
  of work. `egindex.py build --prune` also drops deleted files.
