# Owner-reported defects — review pass

Date: 2026-10-22. Scope: the review panel, the global shortcut and the streaming surface, driven
entirely by the owner's live report and the live data under `%LOCALAPPDATA%/Stet/V2`.

**Status: code-complete, workspace gates green. Not yet qualified on real hardware** — no release
binary was produced in this pass because the running `target/release/stet-v2-desktop.exe` holds
the destination file open; see *Remaining gaps*.

## What the owner reported

1. The shortcut does not register at all, and "replace unavailable" yellow text appears at random.
2. The Replace selection button is greyed out.
3. Switching the correction strength after a correction does not apply it.
4. Clicking the shortcut sometimes does not open the app; "it never clears out the window, and if
   it doesn't, then it refuses to work."
5. Streaming output is entirely highlighted green; it should be plain text until it finishes.
6. Blue is never used, although the legend promises it.
7. Token output arrives in visible lumps; the owner wants it as the tokens arrive.

## Evidence read before changing code

`%LOCALAPPDATA%/Stet/V2/history.v2.jsonl` (live, 11 records) showed `delivery:"failed"` on the
first three attempts of the same text and `delivery:"generated"` on later ones, with `verified`
only sometimes. `config.v2.json` showed three bindings (F9 panel/full, F10 silent/spelling,
Shift+F9 panel/rewrite) and `default_strength:"rewrite"`. No content diagnostics file existed
(diagnostics are opt-in), so the state machine itself had to explain the report.

## Root causes, and what changed

### The shortcut was dead for the whole session after one lost race (owner 1)

`hotkeys.rs`: a binding that failed `RegisterHotKey` at launch was reported once and never
retried. A key held by another application at startup stayed unregistered until the process ended.
Only an explicit shortcut edit recovered it. **Fixed** by `Registrations::retry_missing` driven by
a 2 s thread timer (`WM_TIMER`), armed only while a binding is missing and killed as soon as every
binding registers, so an idle app ticks nothing. The live registration outcome is now shared
(`HotkeyController::registration`) and `inspect()` republishes it, so a recovered key stops being
listed as conflicted.

`hotkeys.rs`: the command channel was `sync_channel(1)`; an undelivered command occupied the only
slot, after which every shortcut save failed with "busy or stopped". **Fixed** with an unbounded
channel; a cancelled command is a no-op on the owner thread.

### A panel press during an operation was swallowed (owner 4)

`main.rs hotkey_action`: any press while `busy` became a cancellation, and that branch never
raised the window and ignored `enqueue` errors. When the operation had just settled, the
cancellation was rejected as stale and the press produced nothing at all. **Fixed**: the silent
binding keeps the documented cancel gesture; a panel press while busy now shows and focuses the
review window (new `HotkeyAction::ShowBusy`), and a stale cancellation falls through to a fresh
capture with a re-read job. The hotkey thread also reads job/busy/retry/operation/bindings under a
single lock instead of four, which was the window in which an operation could settle mid-decision.

### Everything reported a state that never cleared (owner 4)

`main.rs`: if the worker thread ever ended, `busy` stayed latched and every later trigger was
refused or became a cancellation of an operation that no longer existed. **Fixed** with
`WorkerGuard`: the worker marks itself alive, and on any exit including a panic it clears
`busy`, clears `cancelled` and publishes why; `enqueue` recognises an explicitly dead worker,
clears the stale latch and admits the next trigger. A planned shutdown disarms the guard.

`main.rs show_status_without_focus`: `ShowWindow(SW_SHOWNOACTIVATE)` is a no-op on an
already-visible window, so a refused panel capture published a status nobody could see while the
editor kept focus. **Fixed** by also raising the window without activating it
(`SetWindowPos … SWP_NOACTIVATE`), and by surfacing panel capture/rerun failures through the
non-activating OSD, so a refused press always has a visible reason.

`main.rs` file dialogs: the model/server picker opens on the worker thread with `busy` already
latched and no parent window. **Mitigated** by raising the window before opening it. A dialog that
is still unreachable keeps `busy` set until it is answered; see *Remaining gaps*.

### "Replace unavailable" at random, and the greyed Replace (owner 1, 2)

`main.rs` settled-proof rule: eligibility required `!cancel.is_cancelled()`. A cancellation
requested *after* the model had already produced a complete, admitted output still marked that
whole proof unusable, so a complete correction showed "Replace unavailable: this correction is not
eligible for replacement" depending only on timing. **Fixed** in `settle_proof`: a proof is
complete when the job holds an admitted output; a later cancellation cannot have stopped it, so it
no longer brands the proof unusable, and the published `cancelled` flag is cleared to match. The
rule for an incomplete proof is unchanged (never eligible), as are `attempted` and `taskChanged`.

`state.rs after_selection_change` deliberately disables Replace when the task/strength/template
changes under an existing proof. That is correct, and the review surface now *applies* the change
instead of only reporting it (below).

### Switching strength did nothing (owner 3)

The review panel's Correction dropdown routed to `applyToCurrentProof` → `rerun` with a
`strengthId` override, but three things made it look ignored: `applyToCurrentProof` refused when
`corrected === null` (the failed/incomplete case the owner was in), the dropdown rebuilt its
selection from the persisted default instead of the strength that produced the proof on screen, and
with no job the change errored instead of saving the default. **Fixed**: the guard now requires
only a job and no busy operation; the controls mark `capturedStrength`/`capturedTemplate` while a
proof exists; no-job changes persist the next-capture default with honest wording. Template chips
follow the same rule.

### Streaming was a diff, and blue was a lie (owner 5, 6)

`app.js` rendered the provisional stream as `del`/`ins` pairs, so every token looked like a
confirmed change. It now renders plain text, with only the not-yet-regenerated tail muted, and hides
the diff legend; the diff appears when the correction completes. `review.rs` gains an `edited`
flag (display metadata only, set by `change(id, Some(text))`), exposed in `snapshot()` and
rendered as `.change.is-edited` in `--blue`, so the legend's third swatch finally describes
something real: a correction the owner rewrote by hand. Unused `.stream-change` rules removed.

### Tokens arrived in 400 ms lumps (owner 7)

`app.js` polled `inspect()` on a fixed 400 ms interval. The tick is now adaptive (50 ms while a
correction is streaming, 400 ms idle, self-rescheduling, one in-flight guard) and `correct()`
emits `stet://stream` `{job, revision, stream}` from the chunk callback, coalesced to ~32 ms, so
text appears as it is generated rather than on the next tick. The listener ignores a stale job and a
non-monotonic revision, and the poll remains the fallback if the event never arrives. Because that
poll is ~20 Hz, `inspect()` now throttles `tray::sync` to at most every 200 ms.

## Verification (real output)

- `cargo test --workspace --locked` → exit 0; **918 passed, 0 failed, 0 ignored-failures**,
  no `test result: FAILED`, no panic (log: `.runtime/final-workspace-tests.log`).
- `cargo clippy --workspace --all-targets --locked -- -D warnings` → exit 0.
- `cargo fmt --all` then `cargo fmt --all -- --check` → exit 0.
- `node crates/stet-desktop/web/tests/run.mjs` → 188 tests, 188 pass, 0 fail.
- New tests: streaming renders plain text and offers no fake changes; stale stream events are
  dropped; `is-edited` renders blue with an accurate aria label; the dropdown reruns on a proof and
  persists a default without one; a failed correction can be rerun; `settle_proof` admits a
  late-cancelled complete proof and refuses incomplete/attempted/changed-task proofs; a dead worker
  unlatches `busy`; a binding that failed at launch is registered by a later retry, reusing its
  slot and refusing duplicates.

`crates/stet-desktop/UI-CONTRACT.md` §3 documents the new `edited` segment field.

## Remaining gaps (not claimed as fixed)

- **No release artifact in this pass.** `target/release/stet-v2-desktop.exe` is locked by the
  running development instance, so no new binary was built and nothing here is qualified on real
  hardware. Physical acceptance of every path above is still the owner's.
- No live model run was made: the streaming emit, the rerun-with-strength path and the replace
  eligibility fix are proven by unit tests and type-checked wiring, not by watching a real
  correction.
- A dead worker is now reported and no longer latches, but it is not restarted automatically; the
  app must be restarted to get a new worker.
- An unowned file dialog that is never answered still holds `busy` for its lifetime.
- `state.rs refresh_shortcut_status` rewrites every conflict to `None`; its callers are not
  reachable from the desktop action path today, so this is latent rather than live.
- Mixed-DPI, real IME and single-display limits recorded earlier still apply.

## Operational state after this pass

The old session records were archived rather than deleted, so nothing the owner captured is lost:

- `%LOCALAPPDATA%/Stet/V2/log-archive-2026-10-22-2206/history.v2.jsonl` (6,869 bytes)
- `%LOCALAPPDATA%/Stet/V2/log-archive-2026-10-22-2206/history.v2.previous.jsonl` (6,870 bytes)

The live directory now holds only `config.v2.json` and `config.v2.previous.json` (settings, not
logs), so the next capture starts a fresh history. No content diagnostics file ever existed here:
recording is opt-in and was off.

### Producing a runnable build

Builds no longer have to wait for a running instance: build into a scratch `--target-dir`,
publish with `tools/release/publish-build.ps1`, and run the build `dist/current.json` names.
Each published build is a new directory, so a running executable never blocks the next
build. Keep `stet-v2-uia.exe`, `stet-v2-clipboard.exe` and `stet-v2-update.exe` beside the
desktop executable; there are three required helpers, not two.

An untracked `undefined/temp/geometer/` directory held six Pillow-based logo-lockup
measurement scripts (written 21:14-21:33 on 2026-10-22; the earlier count of five and the
21:31 end time were wrong). They read only
`.runtime/logo-lockup-variations-2026-10-22/previews-geometer`, proved nothing about the
application, and were recycled to the Recycle Bin on 2026-10-23 as part of the approved
runtime cleanup.

