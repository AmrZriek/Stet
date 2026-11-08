# Desktop regressions — 2026-11-08

The LFM3/basic-mode and default-logging follow-up is now recorded in
[LFM3 edit protocol](lfm3-edit-protocol-2026-11-08.md); the model scores below are the
original baseline, before that repair. Close/load evidence below remains applicable.

The owner reported an unloaded model on a shortcut press, a recurring dead close button,
Enter/Replace doing nothing, and LFM3 correcting dictation while failing the basic modes.
The investigation and automation preserved the owner's desktop input and clipboard.

## Verified causes and repairs

1. **Close was undone by the worker.** In the running `build-6ac4809-20261107T163325`,
   a real close click hid the native window when idle. Closing during model loading also hid
   it, but the unconditional `show()` at operation completion made it visible again. The
   reproduction ran on an inactive Windows desktop. The old test only checked the
   `WindowAction` enum; it could not detect this lifecycle regression.
   The host now retains `windowDismissed` in session state. Both focus-taking and nonactivating
   presentations check it on the main thread. Close records dismissal, a successful new queue
   admission or explicit tray navigation clears it, and rejected requests leave it alone.
   OS close no longer prevents closing when no tray exists. Frontend close errors are displayed
   instead of being swallowed. The new native test loads the actual model, clicks the embedded
   close control over CDP, waits for Ready, and checks the real window stays hidden.
2. **Cold capture failure prevented loading.** `load_on_capture` returned from failed capture
   or protection before starting the model. Capture still happens first, preserving the selected
   editor text before any window presentation. Its result is now retained separately while the
   requested model loads. A successful load stays Ready even if that selection was unreadable;
   the capture error is reported as a capture error. Cancellation still prevents or stops loading.
3. **The running build was older than the shortcut target.** Initial read-only inspection found
   PID 25652 using `build-6ac4809-20261107T163325`, while Desktop/Stet.lnk and `dist/current.json`
   named `build-fd3ac21-20261107T234101`. Changing a shortcut does not replace an existing process.
   Windows' `Run/StetV2` entry separately named `build-4354a37-20261027T164527`, a retired folder
   that no longer exists. That dangling command breaks automatic startup. `point-shortcuts.ps1`
   now also retargets an existing entry for a versioned build directly under this repository's
   dist directory. It verifies hashes against manifests for existing old/new executables and
   permits a missing retired old folder; missing registrations, foreign commands and altered
   binaries are preserved. It does not change the startup preference. The pure ownership tests
   cover retargeting, no-op/disabled entries, retired targets, foreign arguments and changed bytes.
4. **Replace failure is downstream of dispatch.** The owner's 2026-11-08 routine log contained
   a completed Replace request and history marked its delivery failed. The old log recorded
   successful worker execution as `operation_finished: completed` without recording the delivery
   reason. It cannot identify the exact failed target check after the fact. New
   `replacement_finished` events record the native outcome and a whitelist of boolean checks
   as 0/1 counts, without selected text, app names, runtime ids, or window handles. Enter and the
   pointer still share one replacement request. The real headless browser sent Replace after a
   rerun; the deterministic native orchestration tests retain target and single-use checks.
   The owner's failed live target has **not** been reproduced or declared fixed.

## LFM3 findings

The installed Q8_0 model and pinned b12110 backend reproduce the difference outside the desktop
UI with synthetic data. Full Correction fixes `I recieved teh package. It arived yesterday.`
but returns `They was walking to the stores and seen three cat.` unchanged. Dictation Cleanup
changes the latter to `They was walking to the stores and saw three cats.` — an improvement
that still misses subject/verb agreement. One successful dictation does not qualify every case.

Measured trials included shorter positive bodies, grammar examples before/after the shipped
body, spelling-preserving examples, rewriting examples, user/assistant few-shot turns, a shorter
wrapper without content delimiters, and reasoning enabled with an explicit separate budget.
Some corrected grammar but introduced reasoning text, delimiter echo, changed protected markers,
or answered the selected instruction. No candidate replaced the shipped bodies or wrapper.
The model's own card says disabled thinking can be inconsistent:
[LiquidAI LFM3 card](https://huggingface.co/LiquidAI/LFM3-1.7B#inference).

The new `correction-regression` gate checks exact answers rather than counting any change as
success. Its nine synthetic cases use the real engine, wrapper, masking, tokenizer, and admission.

| Installed model | Passed | Failed |
| --- | ---: | ---: |
| LFM3-1.7B Q8_0 | 2 | 7 |
| Qwen3.8-4B Q4_K_M | 6 | 3 |
| Ling-3.0-tiny Q4_K_XL | 8 | 1 |

LFM3 passes the already-correct and dictation-typo fixtures. It fails Full Correction grammar
by returning the input unchanged, and other cases by protocol/layout/marker refusal. Qwen fails
the spelling-only grammar boundary, content-as-data, and protected fixture. Ling passes every
Full Correction fixture, rewriting and dictation, but its spelling-only route also corrects
grammar. No model is claimed universally qualified, and no selected model was changed.
Local complete reports: `.runtime/regression-20261108/{lfm3-1,qwen4-1,ling-1}/results.json`.

## Verification

- Before the fix, the new queue-admission test failed with `windowDismissed: true` instead of
  false, the frontend error-reporting test failed because the close error vanished, and the
  real private-desktop reproduction observed the main window visible after closing during load.
- After the fix, the real private-desktop WebView2/load/close test passed, with evidence under
  `%LOCALAPPDATA%/Temp/stet-native-smoke-84e222c45e8d449198574e68698b6d77`.
- Frontend suite: 252 passed. Host binary tests: 92 passed. The delivery logging test passed.
- `cargo test --workspace --locked`: 1,010 passed, 0 failed, 20 ignored (the ignored physical
  checks were not run). `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- Full release workspace build passed. The release WebView2 test also passed on an inactive
  desktop, with evidence under `%LOCALAPPDATA%/Temp/stet-native-smoke-fa233372a7694cfdbc0d811933d6da15`.
- Startup retarget tests and dry-run validation passed. Current local artifact provenance is
  owned by `dist/current.json` and the selected build's `MANIFEST.json`.

Commands and isolation constraints are owned by [tools/verify](../../tools/verify/README.md#private-desktop-regression).
Native editor capture/Replace/clipboard acceptance remains open; no real input was injected.
