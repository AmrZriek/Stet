# Stet V2 Rewrite — Working Folder

> Status: **IN PROGRESS**. This folder is the single source of truth for the V2
> (pure-Rust) rewrite. Everything else in `docs/` describes V1.

---

## Ground rules (locked, user-stated)

1. **Logic carries, code does not.** No V1 implementation is ported, translated
   line-by-line, or copied. No V1 code snippets appear in these documents. What is
   carried is **logic, algorithms, behaviour, and data** (prompt texts, regex
   patterns, numeric constants, JSON shapes, protocol names) — re-expressed as
   behaviour specs from which a Rust engineer writes NEW code.
   - Quoting a **prompt string, regex pattern, or constant** verbatim is *data
     transfer*, not code porting, and is allowed — it MUST be quoted as data with a
     citation.
   - Pseudocode, state machines, decision tables, formulas: allowed and encouraged.
2. **Python dies.** The entire `stet/` package, the pytest suite, PyInstaller/Nuitka
   packaging, and the Rust↔Python bridge (named pipe JSON-RPC, `ipc_client`,
   `native_daemon`, ctypes hotkey filter, dual-owner hotkey logic) are deleted.
3. **The Rust workspace survives** (`crates/stet-core`, `stet-win32`,
   `stet-uia-broker`) — it is native code, not a bridge. Only what exists *solely* to
   serve the Python bridge is removed.
4. **llama.cpp server (C++) stays.** It is a subprocess, not a port target.
5. **Locked product decisions**
   - Hallucination guard: **DROPPED**.
   - Hunk guard: **DROPPED**.
   - **Every other output-inspection guard is also DROPPED** (post-splice sanity,
     repetition/echo/refusal/no-change detectors, corruption detector) along with the
     dictionary pre-pass and `typos.py`. Nothing in V2 inspects the model's output and
     rejects it.
   - Masking / link protection / sentinels: **KEPT** — this is an *input* transform
     (a placeholder swap), not a guard, and it is the only protection that survives.
     Output hygiene (strip `<think>` tags, strip a leading preamble) is mechanical text
     cleanup, not a judgement.
   - Guiding principle: **let the model handle itself** rather than wrapping it in
     layers that cause silent problems of their own.
   - Thinking: suppressed **server-side only** (`--reasoning off --reasoning-budget 0`).
   - Chunking policy: **UNDER LIVE BENCHMARK** — no decision until measured.
   - macOS: blocked on hardware, out of scope for this rewrite.

## Doc conventions

- Every spec starts with: title, `Status: DRAFT`, one-line purpose, and a
  **Sources** block listing V1 `file:line` citations.
- Citations carry the distinguishing quoted text/regex so lines can be re-found
  after the V1 tree is deleted.
- Verdict vocabulary: `KEEP` (survives as-is), `TRANSLATE` (logic carried, code new),
  `SIMPLIFY`, `DROP`, `ADD`, `DECIDE` (needs a benchmark or user call).
- Line counts cited are V1 as of 2026-09-13 and drift.

## Document map

| Path | Owner | Contents |
|---|---|---|
| `README.md` | Main | Index, ground rules, status board |
| `DECISIONS.md` | Main | Append-only decision log for V2 (mirrors `docs/decisions.md` role) |
| `specs/01-llm-layer.md` | LlmLayerSpec | Prompts, masking, chunking, guards, argv, server lifecycle, streaming |
| `specs/02-core-pipeline.md` | CorePipelineSpec | Hotkey→capture→present→paste, config, history, updater, Win32 discipline |
| `specs/03-ui-inventory.md` | UiInventorySpec | Every screen + every setting knob, mapped to config keys, with cull verdicts |
| `specs/04-rust-inventory.md` | RustInventorySpec | `crates/` per-module reuse/refactor/delete verdicts + V2 crate split |
| `specs/05-test-map.md` | TestMapSpec | `tests/` + `scripts/` classification: port / drop / replace |
| `specs/06-capture-defect.md` | CaptureBugSpec | Root cause of intermittent "no text selected" on first hotkey press |
| `specs/07-templates.md` | TemplateSpec | Mode + template prompt set (incl. new Email, Social) for tiny models |
| `specs/08-eval-harness.md` | EvalHarnessSpec | New LLM evaluation folder: corpus, selection policy, rubric, runner |
| `specs/09-ui-design.md` | UiDesignSpec | UI critique + new design direction, layout, settings IA, visual system |
| `bench/chunking/` | ChunkBench | Live chunking benchmark across models (results + harness) |
| `reviews/` | Main | Second-opinion reviews from the sibling general agents |
| `PLAN-V2.md` | Main | Master plan (written last, after audits + reviews) |
| `manifests/` | Main | Keep / kill / translate manifests, migration + test map |

## V1 baseline (measured 2026-09-13)

| Area | LOC | Verdict |
|---|---|---|
| `stet/` (Python app) | 30,085 | DROP wholesale; logic extracted into specs here |
| `tests/` (pytest) | 25,074 | Mostly DROP; ~250 invariants re-created as Rust unit tests |
| `crates/` (Rust) | 8,541 | KEEP + extend (this is the V2 foundation) |
| `scripts/` (harnesses) | 6,478 | Rebuilt as the new `eval/` folder |
| root tooling | 2,919 | DROP Python; Rust build/packaging replaces it |

Python hotspot files (rewrite pressure):

| File | LOC |
|---|---|
| `stet/core/app.py` | 3,661 |
| `stet/ui/main_window.py` | 2,931 |
| `stet/llm/model_manager.py` | 2,477 |
| `stet/core/text_utils.py` | 1,800 |
| `stet/ui/settings_pages.py` | 1,682 |
| `stet/windows_installer_payload.py` | 1,587 |
| `stet/ui/welcome_window.py` | 1,506 |
| `stet/ui/settings.py` | 1,198 |
| `stet/core/typos.py` | 4,391 (dict pre-pass — DROP) |

## Status board

| Wave | Work | State |
|---|---|---|
| 1 | Ten V1 audits + benchmark + template/eval/design specs | **complete** |
| 2 | Independent reviews (Muse, GLM, correctness) + a replacement for the failed Gemini run | **complete** |
| 3 | Master plan `PLAN-V2.md`, decision log, findings register, four manifests | **complete** |
| — | Model shortlist, Ling-3.0-tiny measurement, backend update, model/backend research | **complete** |
| — | **Remaining: three product decisions (see `INDEX.md` §8), then the P0 spike** | awaiting owner |

**All tracked tasks are closed.** `rewrite/` holds ~1.23 MB across 30 documents.

**Where to start reading:** `CHECKPOINT.md` if you are not a developer · `INDEX.md` for
technical orientation · `PLAN-V2.md` to build · `DECISIONS.md` for what is locked.
