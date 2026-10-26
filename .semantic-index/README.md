# .semantic-index — project entry points for the shared Stet corpus

Local semantic search over the Stet workspace (code + docs), using **EmbeddingGemma 2**
through the toolkit at `E:\AI\eg2-index`. The corpus is registered once in the harness
registry and shared by the MCP servers, `semsearch`, and the wrappers here.

**Start with [`../docs/SEMANTIC-INDEX.md`](../docs/SEMANTIC-INDEX.md)** — usage,
document precedence rules and the duplicate findings live there.

## Canonical locations

| Thing | Path |
|---|---|
| Registry entry (`stet`) | `E:\AI\Harness\tools\semantic_corpora.py` |
| Workspace root | `D:/Projects/Software/Stet` |
| Database | `E:\AI\eg2-index\indexes\stet.sqlite` |
| Embedding endpoint | `http://127.0.0.1:8099` (harnesses auto-start it) |

## Contents

| File | What |
|---|---|
| `search.cmd` | Thin wrapper around `semsearch … -c stet` |
| `rebuild.cmd` | Thin wrapper around `build_corpora.py stet` |
| `stet-v2.sqlite` | Empty ignored placeholder from the old local-index layout; not read by the current scripts or MCP registry |

The October 11 historical build remains at
`E:\AI\eg2-index\indexes\stet-v2.sqlite` (179 files / 2,439 chunks). It is provenance,
not a second queryable corpus. The project-local `stet-v2.sqlite` is not the database
the harness or MCP reads.

## Quick use

```bat
REM query from a shell (uses the shared corpus)
semsearch "where is the privacy suppression flag written" -c stet
semsearch "which package owns the model engine handshake" -c stet --task search --top 5

REM canonical rebuild after editing docs or source
E:\AI\eg2-index\.venv\Scripts\python.exe -B E:\AI\Harness\tools\build_corpora.py stet
```

Or use the tracked wrappers from the workspace root:

```bat
.semantic-index\search.cmd "where is the privacy suppression flag written"
.semantic-index\rebuild.cmd
```

Output is `path:start-end` plus a snippet. `--json` returns machine-readable hits for
tool calls. Agents with MCP support can call the same corpus as the `stet` index
(tools `search` and `stats`).

## Notes

- The index stores paths relative to the workspace root, so those paths survive moving
  the checkout. The registry root must still match; rebuild once if the root moves.
- Chunking: 1,300-character targets with 180-character line-aligned overlap, hard capped
  per chunk; documents are embedded as `title: <path> | text: <chunk>` and queries carry
  the task prefix (`task: search result | query: ...` for docs,
  `task: code retrieval | query: ...` for code).
- The registry excludes `archive`, `target`, `.runtime`, `.semantic-index` and `dist`;
  `spikes/` and `docs/evidence/` are intentionally eligible under the canonical entry.
- `build_corpora.py` passes `--prune`, so deleted or renamed files are dropped.
- Rebuild is incremental (size + mtime gate), so a docs-only edit re-embeds seconds of
  work. The first full build is large (thousands of chunks) and the CPU embedder takes
  hours; run it as a background task.
- The database and JSON reports are local, regenerable products, not source. The
  registry, wrappers and this README are tracked.
- Index internals, server flags and the model install: `E:\AI\eg2-index\README.md`,
  `LOCAL-INSTALL.md` and `E:\AI\Harness\docs\knowledge-discovery.md`.
