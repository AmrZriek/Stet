# INDEX — start here

> **Superseded planning authority, 2026-09-26:** use [the V2 planning package](../std%20v2/README.md) and [implementation handoff](../std%20v2/HANDOFF.md). This index is historical audit orientation. In-place extension, blanket macOS exclusion, deletion-as-cutover and unresolved audit choices below are superseded by the new decision brief; measured evidence remains dated evidence.

> **Read this file first.** It orients a brand-new agent (or a future you) in one pass:
> what the rewrite is, what has been decided, what has been measured, what is still
> open, and how much to trust each document.
>
> Last updated: 2026-09-13. V1 = `v1.5.0` @ commit `25c02a7`.

---

## 1. What this rewrite is, in five lines

Stet is a Windows system-tray AI text-correction app: select text anywhere → press a
global hotkey → a local llama.cpp model corrects it → a redline diff appears (or it
pastes silently) → accept or discard.

V1 is **Python 3.13 + PyQt6, 30,085 LOC** in `stet/`, which drives a **8,541-LOC Rust
workspace** in `crates/` over a named pipe. The user judged V1 unmaintainable —
accumulated workarounds, dead phases, duplicated settings, two runtimes joined by an
IPC boundary — and ordered a **pure-Rust rewrite**.

**The one rule:** Python does not ship in any form. What carries over is **logic and
data only** — never code, never line-by-line translation. See §3 for what that means
in practice, including the three exceptions.

## 2. Locked decisions (do not relitigate)

| # | Decision |
|---|---|
| D-V2-01 | Pure-Rust application; `crates/` is the foundation and is extended, not rewritten |
| D-V2-02 | **ALL output-inspection guards DROPPED** — hallucination ratio + its 0.45/0.75/0.97/1.0 thresholds, hunk guard, post-splice, repetition/echo/refusal/no-change, corruption detector, dict pre-pass + `typos.py`. Only **masking** (input placeholder swap) and **output hygiene** (strip `<think>`, strip preamble) survive — neither can reject the model's work |
| D-V2-03 / D-V2-10 | Chunking policy signed off after `bench/chunking/RESULTS.md`; context overflow only |
| D-V2-04 | Wave-1 audits + wave-2 independent reviews; the master plan is written by the orchestrator, not delegated |
| — | Thinking suppressed **server-side only** (`--reasoning off --reasoning-budget 0`) |
| — | macOS is **out of scope** (blocked on hardware) |
| — | Monospace font stack stays; redline diff is mandatory; the "clean view" toggle must **not** return |

## 3. Carrying logic, not code — with three deliberate exceptions

The rule is correct for the application layer (UI, orchestration, settings, app shell):
those are being redesigned, so porting them would port the design.

It has **three exceptions**, and a reviewer who deletes these is destroying value:

1. **Prompts and regexes are empirical artifacts, not logic.** They were tuned against
   real model behaviour. Carry them **verbatim as DATA** with citations.
2. **Security paths must be behaviour-ported with their adversarial tests.** The
   updater's HTTPS chokepoint, redirect-downgrade check, `SHA256SUMS` verification and
   zip-traversal rejection were hardened against real attacks. Re-deriving them from
   prose is how you reintroduce a zip-slip.
3. **OS-timing constants encode measurement.** "40 polls × 15 ms", "restore at
   chord+350 ms", "150 ms settle" were measured, not reasoned. Keep the numbers.

**Corollary: do NOT port the test suite.** It encodes V1's structure.

## 4. What an implementer does, in order

1. **One vertical slice first** — capture → mask → prompt → llama-server → unmask → diff
   → paste, one hotkey, one mode, running end-to-end. A runnable app before anything else
   exists. Everything after is addition to a working spine.
2. **Delete before adding** — `typos.py` (4,391 L) and the 2,632-LOC bridge are
   deletions, verified by the app still working.
3. **Make illegal states unrepresentable** — see §6, defect #1.
4. **One owner per capability**; **settings derived, never duplicated**.

## 5. Document map and trust level

| Doc | Size | Trust | Owner |
|---|---|---|---|
| `README.md` | 5 KB | ground rules | Main |
| `INDEX.md` | 11 KB | **this file** | Main |
| `CHECKPOINT.md` | 14 KB | plain-language status — the one to read if you are not a developer | Main |
| `TEACHING.md` | 12 KB | software-engineering terms, explained with Stet examples | Main |
| `DECISIONS.md` | 14 KB | **authority for V2 decisions** (D-V2-01…07) | Main |
| `FINDINGS.md` | 12 KB | **verified V1 defects** F1–F9 | Main |
| `REVIEWS.md` | 12 KB | review outcomes + the citation audit | Main |
| `MODELS.md` | 9 KB | model shortlist, Ling-3.0-tiny analysis, backend version | Main |
| `PLAN-V2.md` | 22 KB | **the master plan** | Main |
| `specs/00-boundary.md` | 11 KB | verified LOC accounting | Main |
| `specs/01-llm-layer.md` | 94 KB | verified; §5.1 overrides the guard table | LlmLayerSpec |
| `specs/02-core-pipeline.md` | 75 KB | verified | CorePipelineSpec |
| `specs/03-ui-inventory.md` | 17 KB | verified counts; written by Main from a recon payload | Main |
| `specs/04-rust-inventory.md` | 43 KB | verified, incl. 3 corrections to earlier beliefs | RustInventorySpec |
| `specs/05-test-map.md` | 76 KB | verified; per-file counts are regex-derived | TestMapSpec |
| `specs/06-capture-defect.md` | 27 KB | ranking is probabilistic — two hypotheses survive | CaptureBugSpec |
| `specs/07-templates.md` | 53 KB | verified; line numbers corrected | TemplateSpec |
| `specs/08-eval-harness.md` | 85 KB | verified; rubric needs the cuts listed in `PLAN-V2.md` §8 | EvalHarnessSpec |
| `specs/09-ui-design.md` | 22 KB | **measured** from real renders + WCAG computation | Main |
| `manifests/00-KEEP-KILL-TRANSLATE.md` | 9 KB | disposition of every V1 part | Main |
| `manifests/01-MIGRATION.md` | 9 KB | config + history compatibility contract | Main |
| `manifests/02-TESTS.md` | 6 KB | test disposition + the 5 regression gates | Main |
| `research/backends.md` | 45 KB | dated, sourced; recommends staying on llama.cpp | BackendResearch |
| `research/models.md` | 32 KB | dated, sourced; "nothing beats the current set" | ModelResearch |
| `bench/chunking/RESULTS.md` | 16 KB | **measured**, with harness-defect corrections | Main |
| `bench/models/ling-3.0-tiny.md` | 6 KB | **measured** offload sweep | Main |
| `bench/design/*.png` | 18 files | real offscreen renders of the **current V1 widgets** | Main |
| `ui-mockup.html` | 22 KB | **v1** mockup — the baseline being replaced | Main |
| `ui-mockup-muse.html` + `DIRECTION-MUSE.md` | 34 + 17 KB | independent take 1 — "Field Console", bench instrument | Muse |
| `ui-mockup-deepseek.html` + `DIRECTION-DEEPSEEK.md` | 38 + 12 KB | independent take 2 — "Operator's Console", telemetry panel | deepseek |
| `ui-mockup-gemini.html` + `DIRECTION-GEMINI.md` | 53 + 28 KB | independent take 3 — **"The Proof Desk"** (recommended concept) | Gemini |
| `design/COMPARE.md` | 10 KB | **three-way comparison + recommendation + measured audit** | Main |
| `reviews/` | 137 KB | independent opinions; **advisory, not authority** | wave 2 |

**Scratch (safe to delete, kept only for provenance):** `_testmap_raw.json`,
`_testnames.json`, `bench/design/_throwaway_*.jsonl`, `bench/design/_probe*.py`,
`bench/design/bisect_window.py`.

## 6. The highest-value findings so far

Each is verified in source unless marked otherwise.

1. **The capture bug's root cause is a type error.** `_capture_selection()` collapses
   *at least five* distinct conditions into `""`: genuine empty selection, a terminal
   refusal, the foreground still being Stet's own shell, the daemon returning an opaque
   empty, and a modifier-wait timeout. Two of those produce the *same* user message, so
   the defect is intermittent and invisible. **V2: the capture result is an enum with a
   named reason** and the OSD renders from it. That is what makes it impossible to
   recur silently. (`specs/06-capture-defect.md`)
2. **The "out-of-process" UIA broker is not out-of-process.** `capture_agent.rs:666`
   calls `handle_broker_request` **in-process**; nothing ever spawns the sidecar
   (`specs/04-rust-inventory.md`). So COM crash isolation does not exist today.
3. **11 Rust modules are dead but tested** — zero callers outside their own tests,
   carrying 61 passing tests (26% of the Rust suite). The whole capture-safety stack is
   unexecuted. This is the single clearest argument for the vertical-slice approach.
4. **The old eval harness passes catastrophic data loss.** In the committed baseline,
   case `long_2` (1,280-word input) returned **12 words** — similarity 0.024 — and was
   recorded `passed: true`, because similarity was never thresholded
   (`specs/08-eval-harness.md`). It also skips when a health check times out, i.e.
   always green.
5. **Settings: 60 llama.cpp widgets, 61 keys, 30 duplicates** — on a page whose Chat
   hardware controls are disabled for the default configuration. `tfs_z` is a knob that
   is constructed, persisted, restored, rendered **disabled**, and never sent.
6. **The UI has no token layer, and it shows:** 36 hex colours collapse to 19 perceptual
   clusters (47% invisible duplication); 21 measured WCAG AA contrast failures, worst
   `1.5:1`; two competing accents; three stacked navigation systems; five places that
   rebuild the stylesheet at runtime. (`specs/09-ui-design.md`)

## 7. Honesty register — what is NOT established

Read this before trusting anything.

- **The screenshot blocker is fixed.** An earlier agent reported the render harness
  aborting at rc=5 and could not bisect it. Cause: the harness bound a signal to a
  temporary `_Sig().status_changed`, leaving a dangling C++ pointer → access violation
  at `main_window.py:358`. Fixed; all 18 surfaces now render. Do not re-litigate.
- **One wave-1 agent proposed a 12-item citation "correction" pass whose numbers were
  themselves wrong** (verified: `constants.py:354/370/385/166/180/193/207` are correct as
  originally written). Treat that agent's line-number claims with suspicion.
- **A module-level "dead code" metric is unsound here.** Measuring only cross-file
  references flags symbols that are used *within their own file*
  (`make_scrollable_page` is called at `settings_pages.py:204`; `ChatParametersPage` is
  instantiated at `:742`). Real dead code was established by direct reference search;
  see `specs/03-ui-inventory.md` §5.
- **Historical pre-results smoke run (superseded by `bench/chunking/RESULTS.md`).** A scored smoke run
  produced real numbers for one arm (sequential, 120-word chunks, Qwen3.8-2B, **CPU-only**:
  complete, `finish=stop` per unit, all 3 tail markers survived, in-order sentence
  coverage 1.00 prose / 0.93 URL-dense, planted-error recall 0.895/0.75). The decisive
  **single-pass** arm and the chunk-size/slot arms were never run. The lanes that
  reported "no results" were launched with `--only <model>-first`, which matches
  placeholder entries marked `SKIP` in `run_bench.py:51-54`. A corrected run is in
  flight at the time. The later results and signed-off policy are recorded in
  `bench/chunking/RESULTS.md` and D-V2-10. This paragraph describes the earlier state.
- **All throughput numbers are CPU-bound** (`--n-gpu-layers 0`): the GPU is occupied by
  the user's own Hermes runtime (~5.6 GB of 6 GB). Completeness and protection findings
  are unaffected; latency and tok/s are **not** comparable to the V1 GPU baseline.
- Two live-harness tools could not run at all: `K2-Horizon-0.9B` and `K2-Horizon-3.7B`
  fail to load in llama.cpp build 10909.
- **UNVERIFIED** items are flagged inline in each spec. Do not promote one to fact
  without checking.

## 8. Decision status and open review

**D-V2-01…D-V2-10 are closed.** D-V2-11 recommends a UI concept but explicitly awaits the owner's choice. The audit checklist in `REVIEW-2026-09-24.md` also remains open; a closed product decision does not establish a verified implementation.

The last three, decided 2026-09-13:

| Decision | Outcome |
|---|---|
| **Accessibility** | **Deferred** (`D-V2-08`). Not a release requirement; `iced` is therefore the framework pick, `Slint` the runner-up. Accepted cost: AT support is harder to retrofit |
| **"Write Like You"** | **Dropped** (`D-V2-09`) as unnecessary overhead — the casual template covers the intent, and it was 4 widgets producing 1 prompt string |
| **Chunking** | **Signed off** (`D-V2-10`). Policy stands as spec'd; no further benchmarking. Chunking remains error-handling for oversized input, not a tuned pipeline |

**Next technical step: P0** (`PLAN-V2.md` §1) — the throwaway UI/hotkey spike:
tray + frameless panel + per-monitor OSD + hotkey registration on a dedicated thread +
the ~20 design tokens. That is what de-risks the framework choice, and it is the first
running code of the rewrite. Throw it away at the end; port nothing.

**Then P1** — the vertical slice: hotkey → capture → correct → diff → paste, one mode,
running end to end.

## 9. Conventions for anyone adding to this folder

- Header on every doc: title, `Status:`, one-line purpose, **Sources** block of `file:line`.
- Verdict vocabulary: `KEEP` / `TRANSLATE` / `SIMPLIFY` / `MERGE` / `DROP` / `ADD` / `DECIDE`.
- Cite `file:line` **and** quote the distinguishing text, so a citation can be re-found
  by `grep` after `stet/` is deleted.
- Mark `UNVERIFIED` rather than guessing; never fabricate a citation.
- Quote prompts / regexes / constants as DATA in fenced blocks. Never paste
  implementation logic as something to copy.
- **Write the file, don't just report.** Three agents in the first pass returned
  findings in chat instead of writing their document; that work had to be redone. If
  you are near a budget or request limit, write the file early and append.
