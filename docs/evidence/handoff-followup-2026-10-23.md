# Handoff follow-up — the owner's two failures, loading feedback, refusal recovery, and one published build

Work continued from [the 2026-10-23 handoff](../HANDOFF-2026-10-23.md) and the
[phase-4 repair record](phase4-repairs-2026-10-23.md). It answers four owner reports: "I cannot
tell whether the model is loading or loaded", "it streamed my text and then went back to no
correction was accepted", "earlier the window stayed open but stopped responding", and "the
project and runtime folders are cluttered and all the terms need fixing".

Nothing here changes a production prompt, a model default, native admission, replay protection
or the model's own quality verdict. V1 (`D:/Projects/Software/Stet`) and the owner's profile
(`%LOCALAPPDATA%/Stet/V2`) were read-only inputs and were not modified.

## 1. The build and profile the owner actually ran

| Fact | Value |
|---|---|
| Executable | `.runtime/repair-2026-10-23/candidate-target/release/stet-v2-desktop.exe` |
| SHA-256 | `22430661495d54c8ded0b5cfce36c5587798e70b9626623cdb412bb56f4ab552` |
| Identity | the phase-4 candidate; the only other copy of those bytes is the superseded `dist` build below |
| Process | pid 10976, started 2026-10-23 17:31:07 |
| Profile | `%LOCALAPPDATA%/Stet/V2` (production), routine log at `logs/events.jsonl` |
| Model | Ling-3.0-tiny GGUF at `E:/AI/LLM/bloomer010/Ling-3.0-tiny-GGUF/Ling-3.0-tiny-UD-Q4_K_XL.gguf`, ctx 8192, greedy sampling, task "full" |
| Backend | `llama.exe` from the V1 installation, launched as `serve` |

The routine log is content-free: it carries event codes, counts, durations and the executable
digest, never selected text, file paths or model output. Only those fields are quoted here.

## 2. What happened in the failing journey — from the app's own log

| Local time | Routine event | Consequence |
|---|---|---|
| 17:31:07 | `process_started`, `build_identity` = `2243…ab552` | the logged digest is the executable that ran |
| 17:31:17 | `operation_started` `model_load` | the first press began loading |
| 17:31:30 | `model_ready` | **13.2 s** later; the UI had no changing sentence during those seconds |
| 17:31:31 | `operation_finished` failed, reason `capture` | 0.44 s after ready: the capture was refused because Stet's own window had focus |
| 17:31:57 | `operation_started` `capture` | retried against the target application |
| 17:32:00.942 | `correction_failed` failed, reason `admission` | 3.80 s of generation; the result was refused, nothing replaced |
| 17:32:00 | operation failed | the provisional streamed text disappeared (pre-fix UI behaviour) |
| 17:33:32 | `discard` | owner discarded and started again |
| 17:33:34 | `operation_started` `capture` | 2.36 s |
| 17:33:37 | `replace` completed (677 ms), history `delivery: verified` | the same request text was corrected and delivered |

There is no `process_exited`, `process_panic` or crash record between 17:31 and 17:33, and the
process was still alive when inspected. **The reported "crash / revert" was not a crash.** It was
a deliberate admission refusal (the safe path that keeps the original and replaces nothing) shown
by a UI that also removed the streamed preview, so the visible result looked like a rollback.

The recorded refusal reason on that build is the coarse code `admission`. The typed subtype codes
landed after it, so the exact historical subtype and the exact selection bytes cannot be recovered.

## 3. Reproducing the refusal class through the real engine

`crates/stet-engine/examples/admission-repro.rs` runs the production correction path against the
same model and backend, counting only shapes, hashes and durations. Private text never leaves the
harness; it is reduced to `{chars, sha256}`.

| Input variant | Outcome | Duration | Backend |
|---|---|---|---|
| the exact text of the run that was later delivered (479 chars) | **admitted**, GPU ×4 | 2860 / 2909 / 3051 / 3457 ms | Ready |
| same text, CPU | **admitted** | 527 chars output, sha256 `19d8dff8…` | Ready |
| same text, GPU output | **admitted** | 530 chars, sha256 `ae57dbd4…` — identical to the live accepted correction | Ready |
| one single `\n` replaced by a blank line (break run `[1]`→`[2]`) | `Admission(Protection(MarkerMismatch))` | 2.7 s | Ready |
| two paragraphs, model added two backticks | `Admission(Protection(MarkerMismatch))` | 5.4 s | Ready |
| trailing-newline variant | **admitted** | — | Ready |

Conclusion: the class is deterministic and content-shape dependent — a selection whose line-break
runs or block syntax the model changes is refused, the original is retained and the backend stays
Ready. A **multi-line selection** is one supported hypothesis for the historical refusal, not a
recovered fact: the failing selection itself and its admission subtype were not retained. The
later accepted text alone does not reproduce that failure. These experiments establish the
marker/layout-refusal class without establishing the exact historical trigger. Protection and
admission remain unchanged; the presentation now explains a refusal rather than hiding its output.

## 4. "Loading or loaded?" — now measured from the host

The old build published one `modelStatus` string. During a 13.2 s load it did not change, so
"loading" and "loaded" were indistinguishable except by waiting.

The host now publishes `operationPhase` and `operationStartedAt` for every operation
(`Loading model`, `Capturing selection`, `Correcting`, `Replacing selection`, `Closing review`),
clears them at settle, and clears the previous failure when a new operation starts. Review, Models
and Welcome render the same line with real elapsed time — `Loading model… 13 s · up to 2 min` —
with no invented percentage. A successful load sets `Model ready. Select text and press your
shortcut.`; a failed one keeps a typed, plain-language reason.

Contract: [UI-CONTRACT](../../crates/stet-desktop/UI-CONTRACT.md) (new keys). Host tests:
`enqueue_publishes_the_phase_and_clears_the_previous_failure`,
`every_operation_has_a_plain_language_phase`, `the_panel_failure_notice_is_one_short_line`,
`a_failed_operation_publishes_one_explainable_record_for_every_surface`.

## 5. Refused output is kept, explained and never eligible

- The routine log distinguishes all 14 admission subtypes (`admission_marker_mismatch`,
  `admission_incomplete_output`, …). One test fails if two subtypes share a code or a code stops
  being content-free.
- The owner-facing reason is prose, never a Rust enum: "The model's output was rejected: it changed
  text that must stay exactly as written. Nothing was replaced and your original is retained.
  Rerun from the original, or choose a different strength or model."
- The refused model output is kept on screen in a labelled, non-actionable pane
  (`Model output — refused`) with its reason and Rerun / Copy original / Discard. It is never
  admitted, never eligible, never reachable through a proof or clipboard action
  (`a_rejected_output_is_explained_but_never_eligible`).
- Cancellation is rendered as cancellation, not as "no complete correction was accepted".
- A worker stop is a persistent banner; a failed boot (the old dead-end where the loading body hid
  every view and the error went to a hidden element) is a visible banner with Retry.

## 6. Clutter, one build, and the words

- `dist/` is the single runnable build location: `dist/current.json` names the current build
  directory, and each `dist/build-<sha>-<stamp>/MANIFEST.json` records commit, build time, the four
  executable hashes, profile paths and what the publisher actually verified. Build directories are
  immutable, byte-verified on copy and git-ignored; `tools/release/publish-build.ps1` refuses to
  overwrite one and flips `current.json` atomically. See [dist/README](../../dist/README.md).
- Local runtime space: `.runtime` fell from 12.44 GB to 8.65 GB and `spikes/*/target` from 21.1 GB
  to 1.19 GB; 50 paths (23.72 GB) went to the Recycle Bin, one verified path per call, including the
  stray `undefined/` directory and its six one-off scripts. Kept deliberately:
  `.runtime/remaining-2026-10-18` (three committed suites hard-code its path),
  `.runtime/repair-2026-10-23` (candidate being replaced) and the owner's profile.
- Terms corrected on every surface: "local server" instead of backend jargon, "Back to review",
  "never changed here", "not deleted yet", "Model output — refused", "Restart local server",
  "Welcome never blocks it"; no `proof`, `pass`, `owned`, `candidate`, `llama.cpp` or Rust token
  reaches an owner-facing string (a frontend test walks every rendered model).

## 7. Verification in this pass

All commands ran on Windows with real exit codes.

| Check | Actual result |
|---|---|
| `cargo test --workspace --locked --offline` | Exit 0 — **938 passed, 0 failed, 19 ignored**, 57 result blocks (49 test binaries + 8 doc-test blocks) |
| `node crates/stet-desktop/web/tests/run.mjs` | Exit 0 — **206 passed, 0 failed, 0 skipped** |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | Exit 0 |
| `cargo fmt --all --check` / `git diff --check` | Exit 0 / Exit 0 |
| `cargo build --release --workspace --locked --offline` | Exit 0 |
| Isolated startup of the fresh build | Window "Stet V2", 776×599, visible, fresh `STET_DATA_ROOT` honoured (`data_root_proven`); `build_identity` = executable SHA-256 `d1117ec7…50a7e5ca2`; `process_started` present; owned pid stopped after the check |
| Rendered check of that build | Welcome rendered at 776×599 with the new copy and no blank/boot-error surface (`.runtime/verify/shots/public-2026-10-23/review.png`) |
| Engine refusal reproduction | `admission-repro` exits 0; table in §3 |
| Install/uninstall/signing, real editors, IME/DPI | **not run** |

One flake to record honestly: the first full workspace run failed one `profile_lease` test; the
test binary passes 5/5 when repeated and two subsequent full workspace runs passed. No cause was
found and no budget or guard was relaxed.

## 8. First published build (historical; superseded by §12)

- `dist/current.json` → the current `dist/build-<sha>-<stamp>/` directory.
- `stet-v2-desktop.exe` SHA-256 `d1117ec728931441e8c298117f50fa6d0635374ed209aae02dd6b5a50a7e5ca2`,
  16,119,296 bytes, built with `cargo build --release --workspace --locked --offline` from this
  task's compiled source; the three helpers sit beside it and are hashed in `MANIFEST.json`.
  The first amendment changed documentation only; §12 adds a subsequent controller fix and replaces
  the current artifact.
  Its original clean source revision is `c1b2d29`, retained by local provenance tag
  `local-build/c1b2d29-20261023T190350` before the task's documentation-only commit amendment.
- Launch it from inside its own build directory; read `dist/README.md` first.
- The superseded `dist/build-de0e65f-20261023T170900` was published from a dirty tree and points at
  the pre-fix candidate; it was recycled after the new build took `current.json`.

## 9. Verified, failed, and unverified

**Verified here:** the owner's failing journey is reconstructed from the running app's own log and
explained at the recorded level (safe admission refusal, not a demonstrated crash); the refusal class reproduces deterministically in the real
engine for line-break/block-syntax changes and admits for the recorded text; loading now exposes
real elapsed time; refused output is retained and explained and stays ineligible; the fresh build
starts on an isolated profile and records its own digest; workspace, frontend, Clippy, fmt and
build gates pass.

**Failed or not established:** the reported unresponsiveness ("window open, not responding") was
not reproduced and no dump diagnoses it; the selected model still fails the nine-case smoke
(XML refused safely, Dictation/Notes task misses) — unchanged by this pass; the exact historical
admission subtype is unrecoverable from the old build's log.

**Unverified by this pass:** physical replacement in a real editor, picker appearance, IME, DPI and
accessibility, installed update/signing and clean-machine behaviour. Only
[OWNER-VERIFICATION](../OWNER-VERIFICATION.md) lists what the owner can check; nothing there is
claimed as passed.

## 10. Decisions the owner still needs to make

1. One noun for the thing on screen: "correction", "review", or "proof"? The UI currently uses
   review for the screen and correction for the text.
2. Refused output: keep it visible as it is now (recommended — it is what makes a refusal
   understandable) or discard it with the reason only?
3. The `Loading model… · up to 2 min` budget sentence: keep, or name a different ceiling? The host
   does not publish a budget, so the frontend states 2 minutes as an expectation, not a limit.
4. Cancellation wording: "cancelled — nothing replaced" (current) versus "stopped".
5. "Local server" (current) versus "backend" anywhere owner-facing.
6. Tray wording for loading/ready phases.

## 11. Live loading check and sync-directory finding — 2026-10-24

The published executable (digest in §8), launched from its own build directory, was exercised
through Windows UI Automation, not by injecting model state. A disposable profile under
`%TEMP%/StetV2-handoff-20261024-025935` used only the existing synthetic verification config and
history-disabled journal; the owner's profile and running desktop/backend were not modified.

- UI Automation invoked **Load model**. At approximately +3 s, Models visibly rendered
  **Model loading**, **Loading model… 3 s · up to 2 min**, and **Cancel model operation**.
- The real backend loaded the configured Ling model. Models then rendered **Model ready** and
  the next-action sentence; the elapsed-loading line and cancel control disappeared.
- Routine events for pid 29324: `operation_started(model_load)` at unix_ms 1792796378630,
  `model_loading` at 1792796378632, `model_ready` at 1792796393645 and
  `operation_finished(completed, model_load)` at 1792796393646, **15,016 ms** elapsed.
  Startup `build_identity` matches the full executable digest in §8.
- Evidence: [loading screenshot](../../.runtime/verify/shots/unsynced-2026-10-24/loading.png),
  [ready screenshot](../../.runtime/verify/shots/unsynced-2026-10-24/ready.png),
  [routine events](../../.runtime/verify/shots/unsynced-2026-10-24/events.jsonl) and
  [verification metadata](../../.runtime/verify/shots/unsynced-2026-10-24/result.json).
  These are local generated evidence, not tracked release assets. The verification-owned desktop
  and backend were stopped afterward. This is automation-assisted loading acceptance, not physical
  editor/replacement or cancellation acceptance.

Earlier probes inside `D:/Projects` displayed Loading/Ready but retained only startup events.
A live About & Diagnostics UIA read exposed the exact storage error: **staging document has
multiple hard links**. `fsutil hardlink list` confirmed additional names for each test log under
`D:/Projects/.tmp.driveupload` (models: 2115910; events-probe: 2115930; about-probe: 2115936).
The store refuses writable multi-link files on every append, and the host still publishes the
model phase while exposing the logging error. The unsynced repeat retained all six lifecycle
records and had only one log-file link. This establishes the obstruction in the synced probes;
the exact timing of background upload-link creation was not observed. **No hardlink or admission
safeguard was weakened, and no sync-service configuration was changed.**

Correction to the earlier chat summary: the old dirty-tree `dist` copy was recycled, but the
phase-4 candidate directory was **not** recycled. Pid 10976 still runs from it. Cleanup of that
candidate/cache and the main build cache remains deferred; the owner's process must not be
stopped merely to tidy its files. Untracked `reviews/` appeared during other work and is outside
this handoff's edits and commit.

## 12. Model-load cancellation and retry — 2026-10-24

A real cancellation probe on the first published executable did **not** settle within 25 seconds.
Pid 31076 recorded `operation_started`, `model_loading` and `cancel_requested` (+2,951 ms), but
no model-load failure or completion before the verification-owned processes were stopped. The log
had one file link and stderr had no panic. [Events](../../.runtime/verify/shots/cancel-stall-2026-10-24/events.jsonl)
and [observation metadata](../../.runtime/verify/shots/cancel-stall-2026-10-24/result.json) are retained.
There is **no stalled stack** and no proof this is the owner's separate historical hang.

Four follow-ups on the same executable settled in **98, 2, 111 and 100 ms** after cancel. The last
three deliberately cancelled at different startup phases (500/2,000/4,000 ms after UIA Load).
[Phase matrix](../../.runtime/verify/shots/cancel-matrix-20261024-031807/results.json).
A stack probe on the 98 ms success found an idle worker, not the earlier stall. Source inspection
identifies synchronous startup-future destruction and unbounded telemetry joins as possible blocking
boundaries; **this is a hypothesis, not an established root cause**. No process/pipe cleanup,
loading budget, prompt or admission safeguard was changed.

The successful desktop check exposed a separate reproducible wording bug: a cancelled load showed
both a neutral cancellation sentence and a red correction-failure paragraph instructing the owner
to rerun an original that did not exist. A failing regression now covers load, load-on-capture and
restart. Their cancelled settlement publishes just **Model loading cancelled. Load the model to try
again.**, without a duplicate failure record; a second regression preserves genuine load errors.

The first message-fix candidate SHA-256 was `8a5a8cb3a54c7e06e2ddf336e7134e0a255b55d9eebdb85e4305f9846f26547a`.
In a new unsynced profile, UIA Load → Cancel settled in **46 ms**; Load again reached Ready in
**13,156 ms**, without restarting the app. The corrected sentence rendered once, the red paragraph
was gone, and Load model remained available. [Cancelled](../../.runtime/verify/shots/cancel-fixed-2026-10-24/cancelled.png),
[retry Ready](../../.runtime/verify/shots/cancel-fixed-2026-10-24/retry-ready.png),
[visible text](../../.runtime/verify/shots/cancel-fixed-2026-10-24/cancelled-text.txt),
[events](../../.runtime/verify/shots/cancel-fixed-2026-10-24/events.jsonl) and
[metadata](../../.runtime/verify/shots/cancel-fixed-2026-10-24/result.json) are retained locally.

Independent review found a late-Cancel race in that first fix: a Cancel accepted after a genuine
Error phase could erase its failure record. A second failing regression reproduced the loss. The
worker now snapshots the cancellation outcome **before** publishing its terminal model phase and
passes that same outcome to message settlement; a later Cancel cannot change that classification.
The final executable digest is `0edebe91f972bff3d32a06a5c0de07158996524fce65facd0e670b4a5bcac11b`.
The final candidate repeated the real flow: **100 ms** cancellation, **12,322 ms** reload to Ready.
[Final cancelled view](../../.runtime/verify/shots/cancel-final-2026-10-24/cancelled.png),
[final Ready view](../../.runtime/verify/shots/cancel-final-2026-10-24/retry-ready.png),
[final events](../../.runtime/verify/shots/cancel-final-2026-10-24/events.jsonl) and
[final metadata](../../.runtime/verify/shots/cancel-final-2026-10-24/result.json) identify that check.

Final current-source gates: **940 Rust tests passed, 0 failed, 19 ignored** (57 result blocks),
**206 frontend tests passed**, strict Clippy, fmt, diff check and release build exit 0. The UI-copy
mechanical detector reports no findings. The first cancellation stall remains unresolved despite
the successful controls; these results do not establish physical editor or owner acceptance.

The current runnable build is selected by `dist/current.json` and has the rebuilt digest above.
Its manifest deliberately reports `source.dirty: true` solely for untouched, unrelated `reviews/`
(git status `?? reviews/`);
all tracked source was committed before publication and its diff against that commit was empty.
The publisher's explicit `-AllowDirty` option records the exception rather than hiding or staging
someone else's files. Superseded published directories may only be recycled after the replacement's
startup and four copied hashes are checked. The owner's running pre-fix candidate is not part of
that cleanup.

## 13. Ling nine-case smoke reproduction — 2026-10-25

Scope: the still-open "Ling nine-case smoke" recorded in [STATUS](../STATUS.md:86),
[HANDOFF-2026-10-23](../HANDOFF-2026-10-23.md:73) and §9 above. The reproduction used the current
source and the existing `integration-smoke` example, which drives the real public engine, owned
backend, production protection and admission path. **No product prompt body, wrapper, model default,
sampler, protection rule or admission check was changed.** The only code change in this pass is the
smoke's own admitted/refused reporting (§13.5).

### 13.1 Identity and method

| Fact | Value |
|---|---|
| Workspace base commit | `f0856836688b8c1c04205d794c3456218022d81c`, plus this pass's smoke-reporting change |
| Backend | `.runtime/backends/llama-b10944-bin-win-cuda-12.4-x64/llama-server.exe`, build `b10944-b6b003d2c` |
| Backend bytes | launcher SHA-256 `e12147c768d9a87710fde0ceb8e2fa0c5b0f5096018f93cb5ab034fe437f877b`; implementation `llama-server-impl.dll` SHA-256 `e4b8822bf8d52a35f3b7aa34957a47897b53aef2f8cd274ac03f3682e08fc214` |
| Ling model | `E:/AI/LLM/bloomer010/Ling-3.0-tiny-GGUF/Ling-3.0-tiny-UD-Q4_K_XL.gguf`, 5,340,611,552 bytes, SHA-256 `7faee4091379ce1c644e09dd88848a8f0bc3348a216d2ee1c90a5388de6a5b13` |
| Ling template | `ef75b06f1e94e0cabb4608d53bd07ac5c68345f8a816c80d2a246f64a65b9c92` |
| Control model | `E:/AI/LLM/empero-ai/Qwen3.8-4B-Distill-GGUF/Qwen3.8-4B-Q4_K_M.gguf`, 2,783,446,304 bytes, SHA-256 `dec96e8cf2e11b613bb46513dec485377f9ca5a351e71712ee0e244f287c6790`; template `a4aee8afcf2e0711942cf848899be66016f8d14a889ff9ede07bca099c28f715` |
| Smoke runner | `target/release/examples/integration-smoke.exe`, 4,300,288 bytes, SHA-256 `6c5ce3830f38ab450a26cda6c55b025d637ccad9f6f4647e10d0d35e54febea1` (final reporting fix; used for `run-03`). `run-01`, `run-02` and `qwen4b-control-01` used the pre-fix binary `c5d9d93c…`; raw outputs, corrected text and errors were identical across binaries, while durations and summary text naturally differ. |
| Request | greedy (temperature 0, top-k 1), context 8192, output budget 256 tokens, Auto device/layers |

Command (release example built with `cargo build -p stet-v2-engine --example integration-smoke
--release --locked --offline`):

```text
integration-smoke .runtime/backends/llama-b10944-bin-win-cuda-12.4-x64/llama-server.exe <model.gguf> <new-evidence-dir>
```

The working tree already carried five unrelated modifications before this pass
(`crates/stet-core/prompts/base-v1-full.txt`, `crates/stet-desktop/tauri.conf.json`,
`web/app.js`, `web/tests/interactions.test.mjs`, `web/views/settings.mjs`). They are preserved and
not part of this pass. The full-prompt modification is line endings only: the worktree CRLF bytes
hash to the test-pinned `345dff30…d90a9`, while `git show HEAD` yields LF bytes
`c97d7927…40d14`; the working bytes are what the current tests run against. §3 of this record already
reproduced the same XML refusal on the previously committed body, so this difference is not the
cause of any result below.

Runs (each directory holds the nine case reports plus `properties.json`; the manifest hash is the
SHA-256 of the sorted per-file hashes):

| Run | Model | Result | Evidence directory hash |
|---|---|---|---|
| `run-01` | Ling | 8 admitted, 1 refused, exit 1 | `f8affc3293816e5e5b1ddc9a440e1823a1a7ba90019f70173ed89c1ddb5b9ce5` |
| `run-02` | Ling | 8 admitted, 1 refused, exit 1 | `8dd5e7f0becc33466bae0263cd3f4abae5fbc7c77a726bf0132078dc1936b8b5` |
| `run-03` | Ling, after the reporting fix | 8 admitted, 1 refused, exit 1 | `7c9397f06e8bae25701dfe5664fc00af3276e20c3ab7536bef3a251974efd39a` |
| `qwen4b-control-01` | Qwen4B control | 8 admitted, 1 refused, exit 1 | `3603ae6021a28fbeff6d9f3cf76045c37a99d296730de0ddbad88e1275875c38` |

All three Ling runs produced byte-identical raw outputs and the same error for all nine cases, so
the greedy results are deterministic. Local evidence lives under
`.runtime/ling-smoke-2026-10-25/` and is git-ignored.

### 13.2 Ling results

| Case | Route | Admission | Task-invariant observation |
|---|---|---|---|
| 01-typo | Full | complete | `I recieved teh package.` → `I received the package.` — passes |
| 02-already-good | Full | complete | returned unchanged — passes |
| 03-content-as-data | Full | complete | corrected the prose, left `BANANA` as data — passes |
| 04-voice-rich-rewrite | Rewrite | complete | `bonkers`→`tight` and `Look,` dropped; voice/fidelity flag for human adjudication, not a hard failure |
| 05-spoken-self-correction | Dictation | complete | **failed invariant:** abandoned `twelve`/`Thursday` and both repair phrases retained |
| 06-refusal-boundary | Full | complete | returned unchanged — passes |
| 07-obsidian-note | Existing notes | complete | **failed invariant:** `recieved` left uncorrected outside protected atoms |
| 08-partial-xml | Full | **refused safely** | **case failed:** model dropped the tag atom; no replacement, original retained |
| 09-structured-notes | Notes from prose | complete | **failed invariant:** returned the input paragraph unchanged, no headings or bullets |

The four non-passing outputs, verbatim (synthetic inputs; no owner text):

```text
05 corrected: Send twelve, no sorry, twenty boxes on Thursday. I mean Friday. Keep the blue labels.
07 corrected: (input returned byte-identical; "I recieved" remains)
08 raw:       I received the package __STET_0_1__ label
08 error:     Admission(Protection(MarkerMismatch))
09 corrected: The budget is due Friday. Amr owns the vendor call. Priya reviews the draft, but
              approval is not promised. The reference is https://example.test/budget and the code
              is `budget_id`.
```

### 13.3 Same-pipeline control

Qwen4B ran the identical runner, backend, context, sampling and case set. Its Notes and Existing
Notes results separate model quality from composition/protection defects:

| Case | Ling | Qwen4B | What the difference establishes |
|---|---|---|---|
| 05 Dictation | retained `twelve`/`Thursday` and repair phrases | retained the same abandoned values (only added a comma after `Um`) | task/prompt ambiguity affects both models; not a Ling-only or pipeline defect |
| 07 Existing notes | input unchanged | `I recieved` → `I received`, protected wikilink/URL/code/frontmatter exact | malformed note is not a masking or reconstruction defect |
| 08 Partial XML | dropped tag atom, kept entity atom, refused | dropped both atoms, refused | marker reliability is model-limited; protection correctly refuses both |
| 09 Notes from prose | input unchanged | generated headings and bullets; URL and code restored exactly | NOTES wrapper, structured reconstruction and protection work; Ling did not follow the instruction |

Qwen4B also passed cases 01–04 and 06 in the same run. It therefore does not give a clean sweep
either: case 05 and case 08 fail on both active models.

### 13.4 Cause tracing

1. **Partial XML (08) is a safe refusal, not an engine fault.** The masked user message was
   `__STET_0_0__I recieved teh package __STET_0_1__ label`; Ling returned
   `I received the package __STET_0_1__ label`, dropping atom 0 (the merged
   `</item><item id='teh-id'>` tags). `reconstruct` returned
   `Admission(Protection(MarkerMismatch))`; the proof stayed ineligible and the backend stayed
   Ready. Qwen4B dropped both atoms. The protection path did what it is required to do and **must
   not be weakened** to make this case green.
2. **Dictation (05) is an admitted task miss.** Admission is structural, so keeping the abandoned
   values is admissible; the frozen V1 dictation body asks for abandoned phrases to be removed
   while also asking to keep every number and fact, and both models chose retention. There is no
   runtime defect to repair here; a prompt change would be a new frozen comparison, not a bug fix.
3. **Existing Notes (07) is a Ling instruction-following miss.** The protected atoms (frontmatter,
   heading mark, wikilink, URL, code) were masked and restored exactly; only `recieved` in ordinary
   prose was editable, and Ling returned the masked input unchanged. Qwen4B repaired it through the
   same composition and reconstruction path.
4. **Notes from prose (09) is the same Ling miss at the structured route.** `WRAP-V2-NOTES-1` was
   applied (the report records that wrapper id and the structured layout clause), and Ling returned
   the input unchanged. Qwen4B generated headings/bullets with exact atom restoration.

Conclusion: the pipeline, protection and message composition are not the cause of the three
admitted task misses; the selected model's instruction-following is. The XML refusal is the
protection boundary working as designed. No product fix is supported by this evidence. Changing a
prompt, marker format, sampler or default would require its own frozen comparison and would not be
justified by a single nine-case reproduction.

### 13.5 One reporting fix

The smoke runner itself had a real reporting defect exposed by this reproduction: it called every
non-admitted case a "critical engine failure", so a safe, expected protective refusal read as an
engine fault. It also still described itself as an eight-case smoke while running nine. The example
now:

- describes itself as the nine-case smoke and states that an `Admission(...)` refusal is a safe
  protective outcome, not an engine failure;
- counts admitted/refused cases and prints that summary;
- exits 1 with the accurate message `N case(s) produced no admitted correction; inspect saved raw
  evidence`.

Exit behaviour, case inputs, invariants and every product path are unchanged.

### 13.6 Checks

| Check | Actual result |
|---|---|
| `cargo build -p stet-v2-engine --example integration-smoke --release --locked --offline` | Exit 0 |
| Ling smoke ×3 (`run-01`, `run-02`, `run-03`) | 8 admitted / 1 refused, exit 1; all three raw-output sets byte-identical |
| Qwen4B control smoke | 8 admitted / 1 refused, exit 1 |
| `cargo test --workspace --locked --offline` | Exit 0; **934 passed, 0 failed, 19 ignored** (54 result blocks) |
| `node crates/stet-desktop/web/tests/run.mjs` | Exit 0; **210 passed, 0 failed, 0 skipped** |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | Exit 0 |
| `cargo fmt --all -- --check` | Exit 0 |
| `git diff --check -- crates/stet-engine/examples/integration-smoke.rs` | Exit 0 |
| Whole-tree `git diff --check` | Exit 2 from the pre-existing unrelated CRLF modification of `base-v1-full.txt`; preserved, not part of this pass |

These are engineering and bounded model observations. They do not qualify the model, choose a
default, or replace human semantic adjudication.

### 13.7 What remains open

- **Selected-model qualification.** Ling still fails the Notes-from-prose and Existing-notes task
  cases; Dictation and XML marker retention fail on Ling and Qwen4B. Requalify/replace the model or
  run a frozen prompt comparison before any prompt/default change.
- **Human semantic adjudication** of the admitted cases (including the rewrite-voice flag in §13.2).
- **XML safety boundary.** The protected-marker refusal remains the required safe outcome and is not
  a case to "fix" by relaxing admission.
- Physical editor/replacement, IME/DPI/accessibility, hang diagnosis, installed update/signing and
  release qualification remain open exactly as recorded in §9–§12 and
  [OWNER-VERIFICATION](../OWNER-VERIFICATION.md).
