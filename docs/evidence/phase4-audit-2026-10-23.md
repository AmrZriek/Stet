# Independent Phase 4–9 audit — 2026-10-23

**Repair/evidence amendment, 2026-10-23:** the owner clarified that the app stayed open but stopped responding; no process crash is established. The original shortcut conflict probe used the invalid binding ID `audit-fixture`, so its conflict/recovery result did not isolate the timer defect. Retain that original JSON/raw artifact as historical evidence, not a valid pump reproduction. The permanent `hotkey_retry` test now uses the supported `review` ID: it fails on the audited timer implementation and passes after retaining Windows' returned ID, recovering in 2.02 seconds. The independent API return-value observation and source finding stand. See the [repair report](phase4-repairs-2026-10-23.md) for subsequent implementation and qualification limits. The original audit below describes its original source, not the repaired candidate.

What this repo does: Stet captures selected text from another Windows application, runs a local model, and offers review, copying and guarded replacement. This review assumes one person using the native desktop app, its tray and shortcuts, with one operation worker.

**Verdict: the current app has reproducible integration defects despite green regression suites. Fix findings 1–4 first. The reported application exit is not diagnosed.** This is a review, not a repair pass; application source and the owner's profile were not changed.

Reviewed source: `fb5f97fe23f6f14c892ade8bcf596b72af4c4538`, with `ab6d197` as the pre-Package-4 boundary. The working tree initially contained only an unrelated untracked `undefined/` directory, which was preserved. The latest functional fix reviewed is `0e0fd44`, including its shortcut, worker, review and streaming changes. The later logo commit is included in the source identity.

The [machine-readable evidence](phase4-audit-2026-10-23.json) contains actual results, synthetic model outputs and hashes of local raw evidence. `reproduced` below means an additional check executed current production functions or handlers; `source-confirmed` identifies a complete code path that was traced without claiming a physical desktop reproduction.

## Must fix

### 1. P1 — The new automatic shortcut retry never receives its timer

**What this is:** [hotkeys.rs:421](../../crates/stet-desktop/src/hotkeys.rs#L421) arms a Windows thread timer to recover a shortcut held by another app at startup. The dispatch and cleanup compare against the fixed `RETRY_TIMER_ID`.

**Problem — reproduced with the real Windows pump:** with a null window, Windows generates the timer ID. The code ignores that return value. The owned check requested ID `32800`, received `27386`, and then temporarily blocked `Ctrl+Alt+Shift+F24`. After releasing the blocker and waiting 4.6 seconds, the production pump still reported `active: 0 of 1 configured bindings registered`. No keys were injected. Repeated arming can also allocate additional timers instead of replacing the first one.

**Fix:** store the actual returned ID on the pump thread, match `WM_TIMER` against it, and kill that exact timer. Handle a zero return explicitly. Add a real conflict → release → timed recovery test; the fake registrar tests do not exercise timer IDs. This matches Microsoft's [SetTimer contract](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-settimer).

**If skipped:** a launch conflict still leaves the shortcut dead for the session, despite the 2026-10-22 repair claim. This is a new defect in that repair, not a request to weaken registration checks.

### 2. P1 — Rerun changes the proof's job but keeps the old native capture

**What this is:** [main.rs:1926](../../crates/stet-desktop/src/main.rs#L1926) increments the job ID for rerun, including the strength/template controls, while retaining `captured`. Replace passes the new proof ID at [main.rs:2014](../../crates/stet-desktop/src/main.rs#L2014).

**Problem — reproduced at the native boundary:** `CapturedTarget` retains its original job ID. [transaction.rs:829](../../crates/stet-native/src/transaction.rs#L829) correctly refuses a mismatch. A scripted production `NativeSession` with capture job 1 and rerun job 2 returned `refused(stale_job)`, zero inserted events and `clipboard: untouched`. The desktop can still publish the rerun as eligible and enable Replace. This identity change was introduced in the Package 6 batch (`489cf31`).

**Fix:** distinguish a new generation from new native capture authority, or implement an explicitly validated rebinding of unused authority. Keep the native stale-job refusal. Test capture → rerun/change strength → admitted proof → replacement through the controller/native boundary.

**If skipped:** a successful rerun predictably leads to a failed replacement. The latest frontend strength fix makes this broken path easier to reach.

### 3. P1 — Model loading and its failure are hidden on the Models screen

**What this is:** the worker writes `modelState = Loading` at [main.rs:1723](../../crates/stet-desktop/src/main.rs#L1723). The frontend uses canonical `availability` first at [settings.mjs:61](../../crates/stet-desktop/web/views/settings.mjs#L61).

**Problem — reproduced projection plus source-confirmed wiring:** loading does not update canonical `availability`. The actual intermediate document `{availability: Unloaded, modelState: Loading, busy: true}` renders **Model unloaded**. A failed start leaves `backend = None`; `publish()` then synchronizes it as Unloaded, losing the Error state and its availability reason. The useful worker error is written only to `status`, whose element is inside hidden Review ([index.html:77](../../crates/stet-desktop/web/index.html#L77)). Models has neither that operation status nor a model-load Cancel control; its Cancel button belongs to downloads. The action invocation itself succeeds when queued, so the frontend's rejection notice does not surface a later load failure.

**Fix:** publish one canonical Loading/Ready/Error transition and keep the load error until another explicit attempt. Render operation progress, failure and cancellation in Models and Welcome as well as Review. Test a delayed successful load, spawn failure, deadline and cancellation while Models stays visible.

**If skipped:** users see disabled controls and an unloaded label during real work, then can see the same label after failure without its cause. This directly matches the reported lack of feedback.

### 4. P1 — Routine failure logging exists in the store but is not wired into the app

**What this is:** [RoutineLog](../../crates/stet-store/src/diagnostics.rs#L437) already supports bounded, content-free events. The desktop constructs only opt-in content diagnostics at [state.rs:234](../../crates/stet-desktop/src/state.rs#L234); there is no desktop call to `RoutineLog` or `RoutineRecord`.

**Problem — source-confirmed and reflected in the live files:** loading failures and worker termination live only in memory. `log_run()` records correction content only when that session's diagnostics are enabled. The service pipe discards everything except narrow startup hardware observations, then stops retaining even those after readiness. A worker exit is not a Windows process crash and need not create WER evidence. `WorkerGuard` changes the visible message but does not restart the worker; its “try again” wording does not provide recovery. A panic while holding the shared mutex also prevents that guard from acquiring it.

**Fix:** connect the existing routine logger to startup, loading, cancellation, child exit and worker failure, with typed reason codes and build identity. Record worker panics without retaining text or secrets; either restart safely or explicitly require restarting Stet. Keep content diagnostics separate and opt-in. Test that a failure remains diagnosable after process restart with content diagnostics off.

**If skipped:** the next exit or dead worker may again be impossible to explain after the app closes. This is not evidence that the owner's latest symptom was a Rust panic.

### 5. P2 — Cancelling generation leaves recovery instructions that cannot be followed

**What this is:** cancellation intentionally stops the owned backend while retaining the incomplete review.

**Problem — real engine cancellation plus source-confirmed controller path:** cancelling the live model returned `Cancelled`, changed Ready → Unloaded and left no admitted result. Review still offers Rerun. Rerun says “Reload the model before rerunning” ([main.rs:1923](../../crates/stet-desktop/src/main.rs#L1923)), while Load and Restart require discarding the retained job ([main.rs:584](../../crates/stet-desktop/src/main.rs#L584)). The UI does not explain this required sequence. A transport error with a retained proof reaches the same recovery conflict.

**Fix:** provide a safe reload-and-rerun recovery from the retained original, or disable that impossible action and explicitly offer Copy original → Discard → Load/capture. A new backend must receive a fresh identity; retain all native safety checks.

**If skipped:** the visible recovery action fails, and its error points to another blocked action. Discard remains a workaround; this is not irreversible text loss.

### 6. P2 — A backend that dies while idle continues to look Ready

**What this is:** the owned backend can detect its process exit in `OwnedBackend::state()`. The desktop publishes that state only around operations.

**Problem — source-confirmed:** the worker blocks in `receiver.recv()` at [main.rs:1576](../../crates/stet-desktop/src/main.rs#L1576). `inspect()` reads the cached view without observing the backend. If the server exits after Load completes, polling continues to show Ready until another operation runs. This also leaves model buttons and chat availability based on stale state.

**Fix:** observe the owned child on a bounded idle schedule or through an exit notification, then publish Error and clear capabilities consistently. Test unexpected owned-child exit while the UI is idle.

**If skipped:** the UI promises readiness for a dead server and the next operation supplies the first indication of failure. This is a possible explanation for a perceived backend failure, not a diagnosis of the reported application exit.

### 7. P2 — Template chips before the first capture do not save a default

**What this is:** [app.js:1490](../../crates/stet-desktop/web/app.js#L1490) always routes a template chip to `applyToCurrentProof()`.

**Problem — reproduced with the shipped handlers:** with job 0, clicking Professional Tone made **zero native calls**. It displayed “Capture text first. The selected default applies to the next capture,” but no default was selected. The strength dropdown has a no-job persistence branch; template chips do not. The latest report and TODO claim no-job strength/template changes save the default.

**Fix:** send `template_select` for no-job template changes; retain rerun for an existing idle proof. Verify the next capture actually uses the selected template.

**If skipped:** the control can appear to promise an effect on the next correction while leaving its settings unchanged.

### 8. P2 — The strength dropdown can display a choice that never ran

**What this is:** [app.js:437](../../crates/stet-desktop/web/app.js#L437) disables the dropdown only when there are no strengths. Its change handler refuses rerun while busy.

**Problem — reproduced with the shipped renderer and handler:** during a Full correction, changing the select to Rewrite emitted no action. Rendering the unchanged state again left the enabled select showing Rewrite, while `capturedStrength` remained Full. The options cache prevents restoring the selection because its server-side signature did not change. A rejected rerun can similarly leave the changed native select value visible.

**Fix:** disable the control while correction/chat work is in flight and reconcile its selected value from the captured state after rejection. Test the displayed selection as well as the absence of a bridge call.

**If skipped:** users cannot reliably tell which strength produced the result they are reviewing.

### 9. P2 — Load can run unsaved paths while the UI reports saved ones

**What this is:** [app.js:1596](../../crates/stet-desktop/web/app.js#L1596) sends the editable file fields directly to Load. The worker accepts these arguments, but does not save them or publish the actual loaded paths.

**Problem — source-confirmed:** starting from saved model A, type model B and press Load without Save paths. The worker can run B, while `publish()` and `Host::sync()` continue exposing A from settings. The same applies to a typed server path. The UI can then show Ready beside the wrong file identity; a later Restart uses A. No physical two-model trial is claimed for this finding.

**Fix:** make Load consume one authoritative saved selection, or validate/save typed paths before launching. Publish actual loaded identity separately from requested next-load settings when they can differ. Test unsaved edits → Load → inspect → Restart.

**If skipped:** the person testing the model can be shown the identity of a different model or backend from the one actually running.

### 10. P2 — Empty custom instructions are saved and advertised as available

**What this is:** `strength_upsert`/`template_upsert` enforce a maximum instruction length but accept empty text. The surface's `entry_unavailable_reason()` does not check emptiness.

**Problem — reproduced with a fresh scratch profile:** saving an empty custom strength succeeded and its surface row reported `available: true`. Selecting it was then refused: “has no instructions.” The UI therefore offers a selectable control that cannot be selected. The selection guard is correct; the save/display validation disagrees with it.

**Fix:** refuse empty custom instructions at save time, or explicitly preserve them as unavailable drafts with the same reason used by the selection guard. Test agreement between saving, published availability and selection.

**If skipped:** unusable custom rows accumulate and the error appears at a different step from the input that caused it.

## Real model results

The current selected executable and Ling model were read from the owner's configuration without changing it. An owned public-engine probe used the stored 8192-token context, Auto device/GPU layers and flash attention Off. It loaded in 13.564 seconds, generated `I received the package.`, and stopped cleanly. An earlier independent load took 14.635 seconds. These are observations, not performance benchmarks or proof that every load succeeds.

The repository's integration smoke then used that same selected executable/model and current public engine. **Exit 1: eight of nine cases were admitted; partial XML was refused with `Admission(Protection(MarkerMismatch))`.** Its output dropped required XML markers. The refusal preserved safety and must not be weakened to make the smoke green.

Admission also concealed task failures:

- Dictation retained superseded `twelve`/`Thursday` and the spoken correction phrases instead of resolving them to twenty/Friday.
- Existing Notes returned `I recieved` unchanged outside the protected wikilink.
- Notes from Prose returned the original paragraph without the required notes structure.
- Rewrite changed the informal `bonkers` to `tight` and removed `Look`; this is a voice/fidelity flag for human adjudication, not a scored comparison.

The simple typo, already-correct input, embedded-instruction case and refusal/negation case behaved as expected in this single sample. These results do not choose a model or qualify a task. They reaffirm the open Package 8 gate: the current selectable task/model combination does not reliably deliver every advertised behavior. Fixing the UI alone will not fix these outputs.

## What the logs establish

- At inspection, no Stet desktop process was running. The live profile contained only `config.v2.json` and `config.v2.previous.json`; no current history or diagnostics log existed.
- The retained October 22 history archive contains three failed, four verified and two generated delivery records. These describe earlier correction delivery, not the latest apparent exit. No source text was needed for this inspection.
- In the 48-hour Windows Application-log search, 221 crash/report/hang events were scanned and none matched Stet, llama or WebView. There was no matching Stet dump in the user's CrashDumps folder and no System resource-exhaustion event in that period.
- Retained llama/WebView WER directories were from September 2, 3 and 6; they are not evidence for October 23.
- The local release-build log records a successful build after the October 22 functional fix. The old “no release built in this pass” note is historical. File timestamps alone do not identify which source was executing when the owner saw the symptom.

**The reported crash remains unverified.** Window hiding, a stopped operation worker, a dead backend and process termination are different outcomes. None can be selected as the cause of that specific incident from the available records. Finding 4 explains the diagnostic gap; findings 3, 5 and 6 explain several ways failure can look like an unresponsive app.

## Verification and coverage

| Check | Actual result | Limit |
|---|---|---|
| `cargo test --workspace --locked --offline` | Exit 0; 918 passed, 0 failed, 19 ignored, 55 result blocks | Default tests and scripted native fixtures; ignored cases are not passes |
| `node crates/stet-desktop/web/tests/run.mjs` | Exit 0; 188 passed, 0 failed | DOM/bridge stand-ins, not native UI acceptance |
| Real Windows shortcut conflict/release | Failed recovery after 4.6 s | Owned unusual key; no injected key events |
| Native capture/rerun ID composition | `refused(stale_job)`, zero events, untouched clipboard | Scripted target; demonstrates authority mismatch, not physical paste |
| Additional shipped-handler checks | Findings 3, 7 and 8 reproduced | Same small DOM harness as existing interaction tests |
| Fresh-profile custom instruction check | Save/availability succeed; selection refuses | Scratch profile only |
| Real selected-model load/correction/cancel | Load and short correction pass; cancel unloads | Synthetic content only; no UI/native capture |
| Nine-case engine integration smoke | Exit 1; XML admission failure and task misses above | Single uncontrolled development sample |

Deep source tracing covered the desktop controller and worker, hotkey registration and retry, model lifecycle/configuration, review/rerun/replacement identity, frontend action/render paths, engine launch/cancellation/streaming and protected-output admission. The broader review sampled the new storage atomic-write/history/diagnostic paths, import consent/preview/publication and updater staging/verification/publication paths, alongside their full default workspace tests. No additional concrete defect is claimed in those sampled write paths.

**Not checked:** every line of the 459-file delta; physical editor replacement, IME/mixed-DPI/screen-reader acceptance; the latest owner exit reproduced under a debugger; installation/update on clean Windows machines; live external downloads; a comparative model sweep or blind human confirmation; release lint/build gates after a code fix (there was no code fix). The evaluation tooling's statistical implementation and the whole installer/security surface were not exhaustively audited in this pass. Existing human/release gates stay open.

Raw local evidence and scratch probes are under `.runtime/audit-2026-10-23/` and are ignored by Git. Their relevant outputs and hashes are preserved in the committed JSON. To rerun locally, use the recorded scratch Cargo manifest with `--bin hotkey-retry`, `boundary-probe`, `surface-probe` or `stet-independent-audit`, and the saved `ui-boundaries.mjs`; these are diagnostic probes, not new production fixtures. Subsequent repair work should turn the failed cross-boundary cases into permanent regression tests.

The earlier checked-off October 22 items remain historical evidence. This audit specifically refutes automatic shortcut recovery and no-job template persistence, and shows that rerun/replace and loading feedback still need implementation work. No owner-only acceptance box was checked by this review.
