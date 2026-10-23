# Phase 4 onward repairs — 2026-10-23

The ten engineering findings in the [independent audit](phase4-audit-2026-10-23.md) have been repaired and checked at the boundaries described below. This does **not** establish full product acceptance: the owner's reported unresponsiveness has not been reproduced, the selected model still fails the nine-case smoke, and physical UI/editor qualification remains open.

Source base: `35cb49a` on `codex/stet-deepseek-handoff-2026-10-20`, active checkout `D:/Projects/Software/Stet v2`. The companion [receipt JSON](phase4-repairs-2026-10-23.json) binds changed application sources, commands, raw local evidence and candidate hashes. V1, the owner's profile, existing release binaries and unrelated `undefined/` were preserved. No publication or installation occurred.

## Changes and regression evidence

| Audit finding | Repair and demonstrated boundary |
|---|---|
| 1. Shortcut recovery | Retain Windows' actual null-window timer ID; reuse it, dispatch it and kill it. A real Win32 conflict/release test with the supported `review` binding fails on the audited implementation and recovers in 2.02 seconds after repair. No input injection. |
| 2. Rerun replacement | Preserve native capture job/model identity; advance configuration/generation identity. The actual desktop/core/native composition now reaches the disabled-injection guard rather than `stale_job`. Old generation completion and a second replacement still fail; zero inserted events, untouched clipboard. Late frontend streams from the previous revision are refused. |
| 3. Loading feedback | Publish canonical Loading/Ready/Error/Unloaded state and a separate model-operation message on Models and Welcome, with cancellation for the active operation. Failed startup stays Error without an owned backend. A new load/restart clears the previous cancellation latch. Worker exit settles both screens to Error and restart guidance. |
| 4. Missing diagnostics | Wire the existing bounded routine store to process/build identity, operation outcomes, model lifecycle, typed engine failures, child exit, cancellation and worker/panic events. Routine events contain codes, counts, durations and executable digest; selected text, file paths and model output remain outside routine logs. Content diagnostics remain opt-in. Tests reopen persisted failure evidence with content diagnostics disabled. Redacted export includes routine events. |
| 5. Cancelled-proof recovery | Preserve Copy original and Discard; require Discard → Load → fresh capture when cancellation stopped the backend. Rerun is unavailable until a ready backend exists. Native authority is not carried across reload. |
| 6. Idle child exit | The worker observes backend state every 250 ms while idle, revokes stale Ready and records a typed backend failure. This is state observation, not an automatic restart. |
| 7. Template chips | No-job selection persists the next-capture template; a retained proof still follows the explicit rerun path. Shipped handlers are tested. |
| 8. Strength control | Disable changes during correction/chat/delivery and restore the actual captured selection after refusal, including cached option lists. |
| 9. Model file identity | Load consumes authoritative saved paths. The frontend refuses unsaved file edits with a Save instruction. File dialogs are parented to the actual main window and publish truthful picker/cancel status. |
| 10. Empty instructions | Reject empty custom instruction saves before changing settings. Previously imported empty custom rows are unavailable and still refused on selection. Built-in rename and structural metadata behavior remain supported. |

Two further repairs were necessary:

- Provisional snapshots no longer compute a full diff on every short poll. They use linear exact-prefix matching, showing a pending original suffix only when exact. The final admitted diff and captured original remain. The prior audit measured a 334 ms debug snapshot on 80,000 characters; reducing that work is a responsiveness repair, **not proof of the owner's hang cause**.
- Acquisition previously converted a sink rejection into cancellation when the producer tried to send completion after the receiver closed. A deterministic backpressure test reproduced `Cancelled`; the repaired composition preserves `SinkLengthMismatch` and the existing typed sink error. No validation limit was weakened.

The initial audit's shortcut pump fixture used unsupported ID `audit-fixture`; that result did not isolate conflict recovery. Its original JSON/raw artifact is preserved with an amendment in the audit. The permanent valid-ID regression, observed failing on the original implementation and passing after repair, replaces that pump evidence.

## Independent final review

A fresh read-only reviewer examined the complete repair delta against the audit and contracts. It found no Critical or Minor issues, and three Important issues: the second-load cancellation latch, hidden worker-stop recovery on model screens, and loss of typed correction/chat error reasons. One fix pass addressed all three. Controller regressions first ran with 18 passing/3 failing tests, then 21 passing/0 failing; the renderer check covers both Models and Welcome. The final whole-workspace and frontend checks below include those fixes.

The reviewer did not certify model semantics, native picker appearance, physical replacement, IME/DPI/accessibility, installer/updater security, or recovery from poisoned application state. Those limits remain explicit.

## Final verification

All commands ran on Windows, with actual exits inspected. Local raw logs are under `.runtime/repair-2026-10-23/`; the committed JSON records their hashes.

| Check | Actual result |
|---|---|
| `cargo test --workspace --locked --offline` | Exit 0; **929 passed, 0 failed, 19 ignored**, 57 result blocks (`workspace-03.log`) |
| `node --test crates/stet-desktop/web/tests/*.test.mjs` | Exit 0; **195 passed**, no skipped tests (`frontend-final-02.log`); DOM/bridge stand-ins, not physical desktop acceptance |
| Python evaluation-tool tests | Exit 0; **52 passed** (`evaluation-tools.log`) |
| `cargo test -p stet-v2-core --features evaluation --locked --offline` | Exit 0; **56 passed** (`evaluation-feature.log`) |
| Workspace strict Clippy, all targets | Exit 0 (`clippy-01.log`) |
| `small-model-screen` strict Clippy with `stet-v2-core/evaluation` | Exit 0 (`evaluation-clippy.log`) |
| `cargo fmt --all --check`; `git diff --check` | Both exit 0 |
| Isolated workspace release build | Exit 0; final rebuild `candidate-build-02.log` |
| Final candidate tray startup | Isolated verification profile, no shortcut bindings or model. Alive after 8 seconds; Windows responding flag true; persistent `build_identity` exactly matches executable SHA-256 and `process_started` exists. Probe then stopped its owned PID. This does not test graceful shutdown or model/UI flows. |
| Selected Ling nine-case public-engine smoke | **Exit 1**; 8 admitted, XML refused with `Admission(Protection(MarkerMismatch))`. Simple typo fixed; Dictation kept abandoned alternatives, Notes failed to structure the prose, and the note case retained a visible typo. No human semantic acceptance. |

Earlier attempts are retained: `workspace-01` exposed the acquisition error race; `workspace-02` failed before its target-loss assertion when the native stand-in exceeded its existing 250 ms startup budget during concurrent release compilation. Resource contention is a hypothesis, not a proven cause. The unchanged final native tests passed after that compilation finished. No budget or guard was relaxed. An initial new frontend test omitted its Welcome module from the test harness; the harness was corrected before the final 195-test run.

## Runnable candidate

`D:/Projects/Software/Stet v2/.runtime/repair-2026-10-23/candidate-target/release/stet-v2-desktop.exe`

SHA-256: `22430661495d54c8ded0b5cfce36c5587798e70b9626623cdb412bb56f4ab552`.

The UIA, clipboard and updater executables are alongside it; their exact identities are in the receipt. This is a local unsigned development candidate. Normal launch uses the normal production profile; only the startup probe used a disposable verification profile. Existing `target/release` was not replaced. No model-default, production prompt, native admission or replay safeguard changed.

## Remaining work

The owner clarified that the process stayed open but stopped responding. The original audit found no matching recent Windows crash event/dump or persistent application failure log; that absence does not rule out a hang. New routine events provide evidence for subsequent failures, but no debugger dump or reproduction diagnoses the original incident.

Physically qualify the candidate's picker, loading/cancel/reload, tray/shortcuts, strength/template rerun, streaming and replacement in real editors, including relevant IME/DPI/accessibility cases. Reproduce the reported unresponsiveness and inspect the resulting events/dump if it recurs. Resolve model task quality through the existing evaluation/owner decision process; keep the XML refusal and frozen prompt/default boundaries intact. Installed update, signing, clean-machine and release gates stay open.

## Amendment — 2026-10-23 (handoff follow-up)

Three statements in this record are corrected, append-only; the original text above is kept.

1. **Finding 3, "a separate model-operation message on Models and Welcome"**, overstated what the
   candidate did. The host published `modelStatus` and `availability`; Models and Welcome rendered
   the last status string, not a message that tracked the *current* operation. In the owner's run a
   13.2 s load changed nothing on screen, which is exactly the ambiguity the owner reported. The
   follow-up pass adds `operationPhase` + `operationStartedAt` and renders one measured phase line
   with real elapsed time on Review, Models and Welcome. See
   [the follow-up record](handoff-followup-2026-10-23.md) §4.
2. **The candidate in §"Runnable candidate" is superseded as the runnable build.** Its SHA-256 still
   identifies the phase-4 executable, and it is the binary the owner was running during the failing
   journey, but the runnable build is now the one `dist/current.json` names. Only the superseded
   dirty-tree `dist` publish was recycled. The phase-4 candidate directory remains in place because
   the owner's running desktop process still uses it; cleanup there is deferred until it closes.
3. **The admission code quoted for a refusal** in that candidate is the coarse `admission`; the
   typed `admission_*` subtype codes were added in the follow-up pass, so no historical subtype can
   be reconstructed from that build's log. The recorded refusal remains correct and safe: original
   retained, nothing replaced, backend still Ready.

The final counts in this record (938/19 workspace, 206 frontend) supersede its 929/19 and 195 rows
quoted in §"Final verification"; both were measured on their own trees.
