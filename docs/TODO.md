# Stet task list

Updated 2026-12-19. Follow [STATUS](STATUS.md).

## Current release follow-up - 2026-12-19

- [ ] Sign the 2.0.0 setup with Authenticode and re-run packaging verification.
- [ ] Run a clean Windows 10/11 x64 install, update, rollback and uninstall rehearsal.
- [ ] Run the private native smoke and a real-editor pass against
      `build-95044fc-20261219T101455` once the owner's live instance is stopped.
- [ ] Capture fresh native screenshots and promo footage from the current build,
      without the blue automation cursor, for the README and marketing pages.

## Current desktop follow-up

- [ ] Verify sleep/wake recovery on the affected GPU and a fresh editor
      Capture → Edit → Replace → Undo using the recorded November 27 executable.
- [ ] Exercise a refused Save through the real WebView2 bridge and confirm the
      draft stays editable. The headless Chromium check covered this with a
      synthetic bridge.

Use the [current owner checks](OWNER-VERIFICATION.md#current-desktop-checks) and
record observations against the [verified build](evidence/stet-desktop-reliability-2026-11-27.md).

## Earlier checkpoints

- **2026-11-08:** close/load repairs and automated private-desktop regression are implemented.
  LFM3 stays selected; its three basic built-in modes now pass 9/9 original and 24/24 additional
  exact synthetic cases through the real engine using a template-specific structured protocol.
  Default text-free logs now cover native delivery checks, pre-worker queue refusals and worker
  failures. Physical acceptance of the owner's intermittent native Replace failure remains open;
  the missing historical reason cannot be recovered. See the
  [current protocol and limits](evidence/lfm3-edit-protocol-2026-11-08.md) and
  [close/load evidence](evidence/desktop-regressions-2026-11-08.md).
- **2026-11-07 later-session repairs completed**: protection signature no longer refuses plain
  text on its own indentation/soft breaks (whitespace spans carry no syntax; the document boundary
  is restored), the Review refusal screen is a compact banner over readable document text with one
  set of actions and a one-phrase status line, Settings · Models opens on a single active-model
  selector with downloads collapsed at the bottom, the backend device is automatic with a CPU
  fallback, `lfm3-1.7b` is in the catalog, `rust-toolchain.toml` pins 1.98.1, and the prompt matrix
  measured four models (record: [prompt-matrix-2026-11-07](evidence/prompt-matrix-2026-11-07.md)).
- **Remaining from that pass**: the broader matrix is synthetic and greedy-only; the November 8
  protocol supersedes its three basic-mode failures for the tested LFM3 template, while general
  quality acceptance remains open. No owner document was used. The LFM3
  catalog entry still needs a real download-and-verify pass through the app's own downloader (the
  local file was hash-verified against the pinned repository tree, not fetched by Stet).
- **2026-11-07 repairs completed**: Fixed cold-start `load_on_capture` ordering (capture selection at `t = 0 ms` before raising window or loading model), fixed `HotkeyAction::ShowBusy` focus theft during startup load, allowed `capture` when `modelState == "Error"` to trigger `load_on_capture`, removed redundant `data.hwnd` check on windowless UIA elements in `capture_via_clipboard`, wired `token::retry_allowed` into live pre-injection checks, surfaced `captureInfo` and `previousFailure` on Review, added Welcome/General startup screen & model autoload pause controls, and added explicit refusal diagnostics for leaked prompt markers / reasoning commentary (e.g. LFM3-1.7B).

The 2026-10-17 non-blocking push closed all 12 board
cards it was given for Packages 4–9; its per-card record is the [dated report](evidence/p4-p9-backlog-2026-10-17.md).
The board now carries 20 done cards, but the 2026-10-18 release correction (tab strip, tray, capture evidence,
these docs) has no card of its own — its record is the [p6 report's §12](evidence/p6-product-surfaces-2026-10-17.md#12-addendum--2026-10-18-release-correction).
The review repairs are code-complete;
final verification/artifact identity is recorded there and in the [journey evidence](evidence/p3-journey-2026-10-03.md#review-repairs-2026-10-15).
The earlier read-back-floor and replay-root-cause explanations were incorrect;
the G1–G5 evidence claims have been replaced with checks that reach their named paths.
Full product/release acceptance remains separate from these repairs.

## Current owner follow-ups — 2026-10-25

**Resumed 2026-10-25:** [the handoff](HANDOFF-2026-10-25-OWNER-FOLLOWUPS.md) remains the
checkpoint for automated/native results and running processes. The template/rerun,
stream-order and disclosure-reachability items below were closed in this pass.
Unchecked items below include partial verification; they do not mean no fix exists.
For what is actually still open as of 2026-10-26, and which of these boxes are stale, read
[the public-release handoff](HANDOFF-2026-10-26-PUBLIC-RELEASE.md).

These requests supersede conflicting older UI restrictions below. Keep the full
verification objective active; a source edit or passing unit test is not live acceptance.

### Review interaction and recovery — first priority

- [x] Template buttons send their own task bodies and plain Rerun preserves the chosen
      template (2026-10-25: Notes, Existing Notes, Professional and Dictation each put
      their own system prompt on the wire; plain Rerun with no template argument kept
      the captured `professional`). Explicit strength changes override a saved template
      through `rerunSelection`; that is covered by host tests and was not re-proven
      natively in this pass. **Open:** multiline rerun coverage still needs a captured
      original that contains blank lines — do not weaken line-break/protected-content
      admission to create one.
- [x] Older poll snapshots cannot overwrite newer token previews or repaint the previous
      correction while a rerun streams (2026-10-25: first accepted live rerun recording,
      80 ms sampling across revision 29 -> 30, zero revision/sequence/prefix violations;
      see `docs/evidence/ui-review-2026-10-25.md`).
- [x] Keep the window footer reachable while the request disclosure is expanded
      (2026-10-25: the `30vh` cap used `.view >` but the disclosure is inside `.window`,
      so it matched nothing and a real payload pushed Rerun/Discard below a viewport with
      no scroll container; capped to `.window >`, verified natively, regression-tested).

- [ ] Fix and verify click/right-click on changed words and the review surface:
      Keep original/revert and Edit must be reachable and behave correctly.
- [x] Diagnose Enter and Retry replacement against the owner's Codex report.
      The observed refusal was `target_mismatch`, with zero paste events and the
      clipboard untouched. Preserve fresh target validation and no replay.
      The owner has restored the review shortcut to **F9**; the old verification
      binding Ctrl+Alt+F8 is not an explanation for the current failure.
      **2026-11-02:** the owner's repeat report was read from the live log instead of
      guessed at: three captures at 13:11:35–13:12:04 produced **no replace operation at
      all**, while the button at 13:12:06 did. The panel is on screen for about 1.3 s
      before the correction is replaceable, and Enter in that window was dropped in
      silence. Enter now goes through the same request as the Replace control, is no
      longer dropped inside a live review, remembers one press for the same capture and
      fires it the moment that correction is ready, and states the reason when it cannot.
      Verified on the real product surface (see [evidence](evidence/enter-accept-2026-11-02.md)).
      Still owner-observed: the Codex `target_mismatch` case is separate and unchanged.
- [ ] A new shortcut press with a fresh selection must start a new review without
      requiring an action on the previous idle review. Preserve busy/cancel handling,
      stale-job rejection and one replacement attempt per captured authority.
- [x] Show the configured binding in recovery instructions instead of hard-coded F9.
      Capture, delivery and discard recovery sentences now all pass through the configured
      Review binding; the discard status was the remaining unwrapped path.

### Prompts and model settings

- [x] Expand the Writing instruction content into a readable full-width area. The
      row detail spans the full item (`grid-column:1/-1`), and the strength/template
      editors use a full-width textarea in their own dialog, not a grid cell.
- [x] Add **Edit** and **Reset to default** for shipped instructions as well as custom
      editing. The editors keep the shipped default separately (`defaultInstructions`),
      show Reset only when a default exists, and store profile overrides. Host tests
      cover edit/save/cancel/reset and persistence.
- [x] Expose every prompt/message actually sent to the model, including system text,
      task/template instructions, extra instructions, protected-text wrappers, selected
      text and Chat conversation/reference messages. The request inspection renders the
      complete literal request bodies and clears the previous content
      (`interactions.test.mjs`: "request inspection renders complete literal messages").
- [x] Expose the context window and shared/overridden launch settings on Chat. The
      summary keeps the saved request, resolved launch, server startup report and the
      `/slots` capacity measured on the last run separate, with its source named on every
      value. Flash Attention, GPU layers and device each show requested, launched and
      reported states; a chat override is labelled only when a separate chat model applies
      it. MTP is stated as not sent, with its preserved values counted rather than called
      active. Missing observations say "not reported"; they never borrow the request.
      (`chat.test.mjs`: launch disclosure cases; `state.rs`: measured context.)

### Other controls and edge cases

- [x] Verify protected-term matching is case-insensitive: `Amr` matches `AMR`/`amr`,
      retains each original occurrence exactly, and does not match `AMRish`.
- [x] Verify History at 200/201 entries and reopen: recording continues, oldest whole
      entry is evicted, newest 200 remain, and long Unicode text is not truncated.
- [ ] Shortcut Edit records a pressed combination instead of requiring manual typing.
      Dedicated agent implementation/tests are ready; native GUI acceptance remains
      pending, including existing registered F9/F10, cancel/blur/stale events and conflicts.
- [x] Resolve the startup conflict clearly. The dead `StetV2` Run value pointed at the
      missing `D:/Projects/Software/Stet v2/target/release/stet-v2-desktop.exe`; its exact
      value was backed up and the value removed on 2026-10-26. Startup now shows the
      registered and expected commands, and the explicit toggle owns the registration.
      [Cleanup record](evidence/owner-machine-cleanup-2026-10-26.md).
- [x] Apply the owner's corrected color requirement: the logo divider uses border gray
      `#383e46`, and [DESIGN.md](DESIGN.md) records the neutral palette with blue kept as
      the diff/focus color.

The remaining native/browser, hardware, reliability, model-quality and release
qualification matrix stays in [the UI review](evidence/ui-review-2026-10-25.md).

## UI and real-editor review — 2026-10-25

Record: [current UI review](evidence/ui-review-2026-10-25.md).

- [x] Panel capture switches both host and visible UI to Review; silent capture keeps its view.
- [x] Use the native monotonic clock for Undo expiry in inspection and action admission;
      verify one cold F9, visible correction, Enter replacement and native Undo on the rebuilt candidate.
      Undo's button handler was invoked through CDP after the window hid; physical tray access is separate.
- [x] Wrap the narrow Settings navigation label and label Undo correctly in Review.
- [x] Resolve the native 604 x 471 minimum observed at scale 1 versus the
      documented 620 x 480 client minimum. A direct `WM_GETMINMAXINFO` measurement found
      a 620 x 480 track size and a 620 x 480 WebView at that size; the smaller figure
      was the emulated harness viewport. See
      [the measurement record](evidence/min-window-measurement-2026-10-26.md).
- [ ] Complete large-content and mixed-DPI minimum-size reachability.
- [ ] Complete the remaining UI/native/editor, reliability, model-quality and release
      matrix in the current review. No whole-checklist or product acceptance is claimed.

## Ling nine-case smoke reproduction — 2026-10-25

Record: [follow-up §13](evidence/handoff-followup-2026-10-23.md#13-ling-nine-case-smoke-reproduction--2026-10-25).

- [x] Reproduce the nine-case smoke on the selected Ling model three times through the current public
      engine; all greedy raw outputs byte-identical.
- [x] Run Qwen4B as a same-pipeline control to separate model quality from composition/protection.
- [x] Fix the smoke's own reporting: count admitted/refused cases and stop calling a safe protective
      refusal a "critical engine failure".
- [ ] Requalify or replace the selected model, or run a frozen prompt comparison for Dictation and
      marker reliability. No prompt body, marker format, sampler or default may change before that.
- [ ] Human semantic adjudication of the admitted cases, including the rewrite voice flag.

## Independent review — 2026-10-23

Record: [Phase 4–9 audit](evidence/phase4-audit-2026-10-23.md) and its committed result JSON.
Review completed; the [repair record](evidence/phase4-repairs-2026-10-23.md) tracks the subsequent fixes and checks. Earlier check-offs below are historical claims, not physical acceptance.

- [x] Repair audit findings 1–4 first: real Windows shortcut retry timer, rerun/native identity,
      canonical visible model-load/error/cancel state, and content-free routine failure logging.
- [x] Repair audit findings 5–10: cancellation recovery, idle backend-exit reporting, no-job
      template selection, strength display after refusal, loaded-versus-saved file identity,
      and empty custom-instruction availability.
- [x] Retest affected controller/native, Win32 timer and frontend handler boundaries, including
      failure/cancel/retry paths and typed routine logging with content diagnostics off.
- [ ] Reproduce and diagnose the owner's hang; qualify the rebuilt candidate's real UI,
      file picker, model load/cancel/reload and editor replacement on the desktop.
- [ ] Resolve/requalify the selected model's observed XML, Dictation and Notes task failures.
      A protected-marker refusal is a safe failure and must not be removed to pass the smoke.
The earlier apparent-exit report was clarified to a process that stayed open but stopped
responding. Its diagnosis is tracked in the hang qualification above; no process crash is established.

## Handoff follow-up — 2026-10-23

Record: [evidence/handoff-followup-2026-10-23.md](evidence/handoff-followup-2026-10-23.md).
The owner's "streamed then reverted" report is diagnosed as a safe admission refusal, not a crash.

- [x] Identify the exact build and profile behind the owner's report from the running app's routine
      log (candidate `2243066…ab552`, pid 10976, production profile) and reconstruct the timeline.
- [x] Reproduce the refusal class through the real engine: the recorded text admits; line-break and
      block-syntax variants refuse with `Admission(Protection(MarkerMismatch))` while the backend
      stays Ready and the original is retained.
- [x] Replace the coarse `admission` code with 14 content-free typed subtypes and owner-readable
      reasons; keep refused output visible, labelled and permanently ineligible.
- [x] Make loading distinguishable from loaded with `operationPhase`/`operationStartedAt` and one
      measured elapsed line on Review, Models and Welcome; report failures once per operation.
- [x] Fix the boot dead-end (hidden error behind a hidden view) with a visible banner and Retry, and
      surface a stopped worker as a persistent banner instead of a silent dead end.
- [x] Correct owner-facing terminology across the six surfaces and add a frontend test that walks
      every rendered string for jargon and internal tokens.
- [x] Publish one documented build layout (`dist/current.json` + `MANIFEST.json`) and republish from
      clean source; recycle the superseded dirty-tree publish after the replacement was verified.
      The pre-fix candidate directory remains: the owner's running process still uses it.
- [x] Reduce local runtime clutter with verified Recycle-Bin removals while keeping
      `.runtime/remaining-2026-10-18` (hard-coded by three committed suites) and the owner's profile.
- [ ] Owner decisions in the follow-up record §10: one noun for the on-screen thing, keep versus
      discard refused output, the loading budget sentence, cancellation wording, "local server"
      versus "backend", and tray phase wording.
- [ ] Physical qualification of the published build (same list as [OWNER-VERIFICATION](OWNER-VERIFICATION.md));
      nothing in the follow-up is physical acceptance.
- [x] Exercise real model cancellation/retry and fix the duplicate, correction-specific failure
      message on a cancelled load: final cancellation 100 ms, reload Ready 12.322 s; see record §12.
- [ ] Diagnose the one 25-second cancellation stall (four controls settled in 2–111 ms). Capture
      stacks while stalled; source inspection alone has not identified the blocking call.
- [ ] The owner's historical unresponsiveness remains undiagnosed; no evidence yet connects it
      to the new intermittent cancellation stall. Capture routine events and a dump if it recurs.

## Owner-defect review — 2026-10-22

Record: [evidence/owner-defects-review-2026-10-22.md](evidence/owner-defects-review-2026-10-22.md).

- [x] Read the live `%LOCALAPPDATA%/Stet/V2` records before touching code; archive the old history
      files so only fresh records remain (archive: `log-archive-2026-10-22-2206`).
- [x] Shortcut: retry a binding that lost `RegisterHotKey` at launch on the pump thread; unbounded
      command channel; publish the live registration outcome so a recovered key stops reading as
      conflicted.
- [x] Shortcut: a panel press while an operation runs shows the review window instead of being
      swallowed; a stale cancellation falls through to a capture; job/busy/operation/bindings read
      under one lock.
- [x] Latch: a worker that ends clears `busy`/`cancelled` through `WorkerGuard`, and `enqueue`
      admits the next trigger; refused panel captures raise the window without focus and report
      through the OSD.
- [x] Replace: a cancellation that arrived after a complete correction no longer marks the proof
      ineligible (`settle_proof`).
- [x] Strength/template: the review controls rerun the proof on screen and mark
      `capturedStrength`/`capturedTemplate`; a failed correction can be rerun; no-job changes save
      the next-capture default.
- [x] Streaming: plain text until completion; `edited` changes render in blue; `stet://stream`
      event plus an adaptive 50 ms poll; tray sync throttled.
- [ ] Build and hash a fresh release binary once the development instance is closed, then qualify
      the shortcut, replace, rerun and streaming paths on real hardware. **Nothing above is
      hardware-accepted.**
- [x] Worker restart after a dead worker. The next queued action starts a fresh channel and
      thread, resets the worker-owned model/review surfaces, and keeps the captured original
      visible; the frontend banner now describes that recovery instead of a full app restart.
- [x] File picker holds `busy`. The dialog has been parented to the main window since
      `34fd5a1` and is brought to the front before it opens. The remaining defect was the
      Cancel control: it was offered during the modal picker, where the worker cannot answer
      it. That phase now publishes no Cancel, and the status says to close or cancel the
      picker. The frontend keys off the published operation name and "Choosing a file" phase,
      not the internal `file_picker` code. A modal picker holding the worker until it closes
      is the intended behavior.
- [x] `state.rs refresh_shortcut_status` preserves a conflict for a binding that was not
      edited; only a changed binding starts with a fresh verdict.

## DeepSeek takeover — 2026-10-20

Ledger: [evidence/deepseek-completion-2026-10-20.md](evidence/deepseek-completion-2026-10-20.md).

- [x] H0: verify the 36-file inherited snapshot, reconcile current docs, build the requirement ledger.
- [x] H1: stabilize the inherited tree. Probe builds in default/evaluation modes; full gate 918/0/19;
      strict Clippy/fmt/release; review fixes (probe/confirmation isolation, dead reset guard,
      active-catalog preset gate, backend extraction-limit pin). Live CUDA bundle extraction rechecked.
- [x] H2: short readiness/format/protected-text smoke per active model, then the preregistered
      development probe with fresh output directories and per-model results/failures. No winner.
      Result: [development screen](evidence/development-screen-2026-10-20.md). Qwen2B/Qwen4B
      admitted an injected “BANANA” output; Qwen2B lost protected markers; Qwen4B intermittently
      echoed delimiters; Ling preserved markers but admitted no-ops. Semantic review pending.
- [ ] H3: repair sustained defects, then freeze finalists, new held-out cases, blinded pairs,
      critical adjudication. Human preference remains an owner gate.
  - [x] Archived Full candidates and four single-line hardening arms screened:
        [H3 hardening](evidence/h3-hardening-2026-10-20.md). Anti-injection line fixed Qwen4B
        greedy but not sampled stability; marker line reduced refusals; delimiter/scope lines
        had no effect; Qwen2B remained unusable for protected/injection cases.
  - [x] Full archived-arm development matrix (63 runs, three models, 48+8 cases):
        [H3 development](evidence/h3-development-2026-10-20.md). Structural finalists frozen;
        Qwen2B weakest, Ling strongest, no winner/default.
  - [x] Confirmation inference and blinding for the frozen finalists (21 route×model packages,
        seed 20261020). No human ratings. Qwen4B baseline stopped at CF-048 with an HTTP failure;
        12 cases are `not_executed`, not wins/losses. Evidence:
        [H3 confirmation](evidence/h3-confirmation-2026-10-20.md).
  - [ ] Owner rubric ratings (worksheet ready: `H3/blind-route-02/index.html`, 515 comparable
        pairs; `not_executed` auto-excluded), sealed mapping release, `analyze_pairs.py`,
        critical adjudication, and a CF-048 diagnosis or explicit exclusion. No default without
        human preference.
- [ ] H4: native clipboard-capture fallback and native/OS qualification. **Engineering in
      progress:** production fallback caller, witness mode, one copy chord, guarded restore and
      revalidation implemented; 153 unit + 23 integration tests (4 gate9) and strict Clippy pass.
      Live provider/input acceptance pending. Evidence: [H4 capture](evidence/h4-capture-2026-10-20.md).
- [ ] H5: owner-visible surfaces, hardware-observed batch, actual startup/OSD registration.
- [ ] H6: installed-update composition. **In progress:** app-owned stage/install/rollback/
      recover/restart with pointer-derived layout, release-policy fail-closed behavior, required
      payload companions and `relaunch --wait-pid`; focused tests and dev preview pass. No production
      feed/key, acquisition, async cancel or clean-machine rehearsal yet.
      Evidence: [H6 update](evidence/h6-update-2026-10-20.md).
- [x] H7: one fresh release candidate. **Engineering built:** setup and updater archive from the
      933-test production source (934 including the added relaunch-guard test), byte-for-byte payload digests, 324-package notices, guards 9/9, verify-only
      writes nothing. Unsigned and not installed. **Superseded:** commits `4139709`/`8d21b60`/`d1c51f3`
      changed tooling, UI and engine code; rebuild and re-hash before any release. Evidence: [H7 release](evidence/h7-release-2026-10-20.md), [UI fixes](evidence/handoff-ui-fixes-2026-10-20.md).
      Owner gates: Authenticode, clean Win10/11 install/update/rollback/uninstall, key/feed, publication.
- [x] H8: independent final audit of the ledger and release artifacts. Three read-only rounds
      corrected stale receipts/counts, the H7 provenance, notices distinction and relaunch guard;
      no must-fix remained after round 3. Residual coverage/owner gates are listed in the ledger.
      Current gate: 57 suites / 935 passed / 19 ignored; 180 frontend, 52 evaluation-tool tests.

## Comprehensive review — 2026-10-18

The [review report](evidence/rewrite-review-2026-10-18.md) supersedes the earlier
claim that only owner checks remain. Completed board cards do not close these
surviving implementation-plan requirements:

- [ ] Production clipboard-capture fallback and current native/browser/Undo qualification.
- [ ] Capacity-bounded larger-output completeness retry and actual measurement of preserved
      GPU-layer/flash-attention preferences.
      2026-10-18 progress: retry regressions pass. 2026-10-19 bounded engine evidence: real
      `Loading`→`Ready` tokenizer/template readiness and three sequential chunks with Ling,
      explicit `0`/off and `auto`/on both Ready with three chunks; all 64 parcel repairs match
      logically after LF/CRLF normalization (exact-byte comparison false). This is not native,
      model-quality, default-winner or actual-GPU-layer acceptance; measured GPU execution and
      integrated real-model qualification remain open.
      2026-10-20: real release engine smokes now pass Ready and an admitted spelling
      correction in CPU/CUDA/Auto with Ling. Backend facts report 0/25 GPU layers
      and Flash off for CPU; 12/25 and Flash on for CUDA/Auto. Requested settings
      remain unchanged. Native UI and other hardware/OS qualification remain open.
- [x] Follow-up review: Keep all original and eligible contextual Never change term;
      automated proof/handler checks recorded in the review report. Native/pixel acceptance is separate.
- [ ] Streamed red/green review, custom shortcut task choices, acquisition/download setup
      and actual startup registration.
      2026-10-18 progress: streamed display and custom choices have behavioral evidence;
      startup and V1-style OSD are integrated with fake-registry/DOM evidence;
      acquisition and native/login/focus acceptance remain open.
- [ ] Complete independent model/prompt comparisons, prepare blinded results, author/run >=60
      new independent confirmation cases, then request human judgment. Authoring/tooling/runs
      are engineering work; human preference and disputed critical adjudication are owner gates.
      2026-10-18 progress: 60 new cases and blinding/analysis tooling are authored and
      integrity-checked; confirmation inference and human judgments have not run.
      2026-10-19: 25 exact candidate bodies and seven original-source snapshots
      are archived with distinct IDs, routes and exclusions. All 51 evaluation
      tooling tests pass independently. 2026-10-20: the Rust runner now executes
      exact candidate bodies through each route's wrapper/protection policy;
      21 evaluator tests pass with and without the evaluation feature. Runtime
      inventory includes companion DLL hashes. Comparative runs, finalists and
      confirmation remain open.
- [ ] Complete release signing and installed-update qualification; network check/acquisition,
      switch/restart integration and installed-update races remain open engineering.
      2026-10-19 progress: Inno Setup 6.7.3 installed with owner approval; the current `.iss`
      compiled with explicit ISCC (including uninstall startup reconciliation), exit 0; setup
      5,374,166 bytes, SHA-256 `f1123696af18fcf8ef95413cdc3f8f367c6b58c2e71184892918933252af35e3`,
      Authenticode NotSigned, packaging integration build 02. Manifest Ed25519 verification and
      rollback are implemented with synthetic tests and under root review; no production signing
      key is configured. No product setup was executed, no Stet Run value was written; signing,
      install/interruption, uninstall, clean-machine and broad installed-update engineering remain open.
- [x] Resolve the recorded Notes-from-prose admission and silent-delivery product choices.
      Owner chose structured Notes with exact protected text and V1-style on-screen status
      on 2026-10-18; implementation/qualification evidence remains separately tracked.
- [ ] Qualify the repaired native clipboard lifecycle on Windows; pure state tests do not
      establish owner-window teardown or target consumption.
- [ ] Complete handle-based filesystem publication review for updater pointers/payloads
      and concurrent profile transactions. 2026-10-19: profile writes now retain the
      checked staging handle through publication; ancestor guards, no-follow bounded
      reads, backup/quarantine copies and diagnostic append/clear/rotation pass their
      affected tests and strict Clippy. Pre-existing pointer partials are preserved,
      and updater reads check opened identities. Pointer/payload publication and
      verification-to-publication authority remain engineering work.
      2026-10-20: held payload/pointer authority passes its independent checks;
      a physical-directory profile writer lease now precedes desktop profile
      reads and lasts until process termination. Cross-process exclusion,
      ordinary publication and abandoned-owner recovery pass. The lease covers
      cooperating desktop instances; external profile editors remain outside it.
      Later 2026-10-19: pointer publication uses the held staging identity;
      retained `current.new` entries are reported with no-follow metadata and
      actionable CLI guidance. Root-only guards fix sibling-rename interference;
      the original desktop fixtures pass full run 09 (816 passed, 8 ignored).
      Subsequent 2026-10-19 source: payload directory publication uses the held
      destination and no-replace native rename; final verification retains the
      manifest/signature/declared-file handles through pointer commit. Exclusive
      prepared pointer transactions serialize the version decision. Root checks
      pass 271 store/update tests and strict Clippy, including retained partials,
      reparse conversion, write quota/budget and unavailable rollback recovery.
      This source needs a fresh integration build and Windows qualification;
      concurrent profile transaction authority remains open.
- [x] Finish distribution notices and wire them into packaging. 2026-10-19: offline
      inventory tooling passes 29 independently rerun tests; the current real scan
      covers 324 resolved packages with zero missing-text blockers. Eleven exact
      crate bindings use reviewed upstream texts, including the author-referenced
      selectors MPL text; package-local `LICENCE` remains recognized. Packaging
      guards pass 9/9, including actual notice inclusion in the payload, manifest,
      ZIP and compiled unsigned setup. The later source-fresh build-05 setup also
      compiles, and root verified all eight ZIP entries against staged bytes.
      This inventory does not establish legal
      compatibility, notice sufficiency or distribution acceptance.

Use the final review build identity for new checks. The older rebuild warning below
preserves the earlier capture's provenance and does not prohibit building this repaired source.

- [x] Close phases 0–2 at accepted probe scope: clipboard/target repairs, JSON/SHA library reuse, native tests/builds/protocol and practical document/clipboard postconditions. Retain missing-receipt and unsupported-format limits.
- [x] Phase 3 foundation: core/backend, exact V1 Full body, complete/stale/edited/single-attempt policy, minimal isolated settings/model setup and review/recovery composition.
- [x] Audit V1 and port typed content rejection, healthy-backend recovery and retained-original failure presentation; exclude hidden fallbacks and heuristic reconstruction. Current automated gates and independent review pass.
- [x] Real-engine overflow/smaller-job recovery on the same backend/model epoch; original retained and no proof granted on overflow.
- [x] Current ordinary native and Electron capture/correction/one-Replace postconditions; edited-proof Enter, Edit/Save/Escape and exact real Copy.
- [x] Independent seeded prior-clipboard text restoration after a fresh current-build Notepad Replace. Other clipboard formats are not inferred from that exact-text paste.
- [ ] **Owner testing — see [the consolidated list](#owner-testing--needs-your-hands) below.** Phase 3 physical gates (ordinary-browser postconditions plus the hardening verification) and the Phase 4 hardware-observed gates are all collected there; use the binary named on the STATUS build line (held until the Lead lands the final capture).
- [x] Current stale-source refusal: changed source retained, `refused(stale_original)` and clipboard untouched; Discard/fresh capture/correction/one Replace recovered with rendered source confirmed by root.
- [x] Generation and loading cancellation on the earlier candidate: original retained, no accepted proof or replacement. Isolated real-backend token-limit refusal and fresh short-job recovery now pass on the same backend with the production decoder fix.
- [x] Fixed-candidate cold-F9/reselect and Ready rerun; current compact one-Replace, active cancellation/exact original retention and successful actual reload/rerun. Root inspected results; intermediate Ready-during-generation after reload was not sampled.
- [x] Owner-reported mixed-DPI movement/scaling on external 1440p at 100% and laptop 1440p at 150%. The reported excessive footprint is addressed by a compact-size refinement with verified default and minimum-size reachability.
- [x] Real Japanese IME composition: candidate Enter stays in Edit, composing Escapes remain in Edit, ordinary Escape dismisses unsaved change; explicit Save/Copy exact Unicode result with root visual inspection on BFFE504D.
- [x] Current compact default-size reachability, RTL/emoji/combining-accent Edit/Save/exact Copy, real 2,399-character review/scroll and exact pointer-selected partial copy. This is bounded-size evidence, not maximum-scale qualification.
- [x] Minimum-size (620 × 480 client; 622 × 512 with chrome) action/status/Edit reachability via native titlebar Size menu. Luna observed fresh proof Copy/Replace, Rerun/Discard/status and Edit Cancel/Save all visible without scrolling, canceled unchanged, discarded and left Ready. Proof/dialog screenshots were not persisted; root inspected final idle screenshot. Ordinary browser exact postconditions remain open.
- [x] Qualify final 98CB079F's selection-stability and verified-Replace hide/fresh-F9 lifecycle physically. All required automated gates passed; verified Replace hid the window, distinct new F9 capture completed without Discard, and a visible status highlight survived 1.1 seconds of polling with root screenshot inspection. Saved Ling drops newline markers in three real-engine cases; preserve refusal and retained original, and keep the affected model/task unqualified.
- [x] Early eight-case integration smoke through differently templated Ling and Swift on the real product engine; Swift reconstructs 8/8 crafted cases. Ling's critical task failures remain unqualified. This closes the bounded integration run, not comparative quality/default qualification.
- [x] Phases 4–5 automated breadth (2026-10-17): native clipboard/accounting/focus/provider coverage
      (gates G1–G8), engine lifecycle/finish-reason/SSE completeness, measured overflow-only chunking,
      and protection breadth in core (four measured editable-through defects fixed). Live verified
      replacement/undo, real UIA/desktop provider paths and real-server chunked correction stay in the
      owner batch and are not closed here. (2026-10-19: real-server chunking with Ling ran as bounded
      engine evidence; native/live acceptance and model quality remain open — see the engine item below.)
      See the [dated report](evidence/p4-p9-backlog-2026-10-17.md).

## Owner testing — needs your hands

- [ ] **Run the consolidated owner checklist: [OWNER-VERIFICATION](OWNER-VERIFICATION.md).** Every
      remaining owner-only check (Review, History, Settings ×6, Chat, About & Diagnostics,
      update/install, tray, packaging/signing, plus the Phase 3/4 physical gates) is listed there with
      exact steps and the observation that means pass. **Nothing on that list is claimed as passed.**

One batch, run in one sitting. STATUS records the automated repair checks;
what remains here is real-application/hardware observation. Do the **rebuild note**
first, then the two lists.

### Rebuild note — read before testing

Test the single binary named on the [STATUS](STATUS.md) build line; nothing else is evidence for this push. Do not
rebuild it: the Tauri build re-embeds a Windows resource timestamp, so a rebuild changes the hash and silently
breaks the link from the captured evidence to the artifact you are holding (release hygiene below). Quit any other
Stet instance, including V1, before launching, so the global hotkeys belong to the version under test. The older
2026-10-15 candidate under `.runtime/review-2026-10-15/candidate/` and the previous development build do not carry
these changes. Diagnostic text starts off and can be enabled until exit in Model setup.

### Phase 3 — physical gates

- [ ] Ordinary browser capture, correction and one Replace. The exact
      **Delivery/Clipboard line** the UI shows and the **rendered resulting
      text** in the browser are still unspecified. One successful replacement
      was reported, but no automated browser assertion ran after the URL-policy
      stop.
- [ ] A correction run whose **model edit is visible**. Already observed on the
      hardening build: a two-paragraph browser selection that previously
      refused `MarkerMismatch` now admits (record ts `1791895197`, zero markers
      in the sent prompt, trailing whitespace restored from the original) — but
      the model returned that selection unchanged, so "it ran" is not yet "it
      corrected".
- [ ] F10 during loading/generation confirms no replacement; after paste admission, report the actual settled delivery.
- [ ] Explicit Copy failure safety: the clipboard is never left empty.
- [ ] §8 Undo after a verified Replace: the button appears, restores the
      original, is single-use, and falls back to Copy-original after a
      refusal or TTL expiry.
- [ ] A failed edit does **not** report "The proof changed" afterwards.
- [ ] Cold F9 still loads and corrects in one press.
- [ ] Window opens centered and fitting on the 150%-scale display.

### Phase 4 — hardware-observed only

The automated driver (`cargo test -p stet-native-tests`) proves the production
path's *verdict* under each fault; these are the same conditions on real
hardware, which the stand-in simulates but cannot prove.

- [x] Automated native batch and scoped live clipboard fixtures ran in this
      repair session; see STATUS and the test-crate README. Repeat after a
      relevant source/helper change, rather than assigning them back to the owner.
- [ ] A **real** lost target mid-replacement (close the target window between
      capture and Replace): `refused(target_lost)` / uncertain, original
      retained, nothing committed.
- [ ] A **real** elevated or password target: refused before any injection, with
      nothing written to the document or the clipboard.
- [ ] A **real** sidecar crash or hang mid-flight: uncertain, original retained.
- [ ] A **real** `CF_DIB`/`CF_HDROP` clipboard round-trip (seed a real image or
      file-list clipboard). The automated owned fixtures now roundtrip actual text/DIB/HDROP bytes;
      an image/file-list copied by a real external application remains a separate
      compatibility observation.

### Native repair checks — bounded automated evidence

- [x] **N1 — correct the timing claim.** `READBACK_BUDGET_MS` names the existing
      1,000 ms read-back budget after clipboard settlement. No timing change or
      reproduced slow-settle repair is claimed.
- [x] **N2 — structured formats.** Correct top-down DIB handling and complete
      pixel/palette/mask/profile extent checks; require a V5 header for DIBV5.
      Parse HDROP through its double terminator, preserving BOOL semantics,
      negative coordinates and allocation padding. Targeted regressions pass.
- [x] **N3 — helper containment.** Preserve the existing wrong-type/missing-field,
      frame-size and uncorrelatable-reply checks.
- [x] **G1 — loss/reuse after capture.** A baseline capture must succeed before
      simulated OS identity/liveness changes. Require exact target-loss refusal.
- [x] **G2 — protected targets.** Scripted password and elevation replies must
      produce their specific refusal. An unrelated `target_lost` fails the test.
- [x] **G3 — real child faults.** Crash reaches the pipe error; hangs persist across
      restarts and exhaust the existing three-restart circuit breaker. No input.
- [x] **G4 — attribution.** The foreign-owner decision remains an explicitly pure
      policy test. The separately enabled live test actually republishes identical
      text, observes the new sequence and preserves that newer publication.
- [x] **G5 — clipboard.** Separately enabled live tests seed real text, a 1x1
      top-down DIB and a synthetic HDROP list, overwrite them and restore exact
      supported-format bytes through the real helper/publisher/restorer. They
      preserve a DPAPI-encrypted pre-write recovery copy. See evidence for the
      first fixture's cleanup failure; subsequent passing runs do not recover
      that earlier clipboard automatically.
- [x] **G6 — undo authority.** A different-length Unicode post-state exercises
      production undo through range selection/revalidation to the explicit
      simulated-session injection stop. Single use, expiry and lost-target
      checks are tested. A real application undo remains in the owner batch.

Default tests do not write to the clipboard. See
[`crates/stet-native-tests/README.md`](../crates/stet-native-tests/README.md) for
helper setup and the explicit scoped live command. The test feature is a dev-only
dependency; normal workspace/release builds have no foreground override.

- [x] Phases 6–9 **mechanics** (2026-10-17): versioned store with opt-in history and bounded
      diagnostics; read-only V1 importer with a typed consent boundary, recoverable staging and
      idempotence over a synthesized corpus (retired 2026-10-24 — no import path ships); staged
      update with adversarial extraction and never-delete rollback. The product surfaces that consume
      them, evaluation judgment and release acceptance remain open.
- [ ] Phases 6–9 remaining: evaluation judgment, clean-machine/signing evidence and release acceptance. The
      approved product surfaces landed on 2026-10-18 and are owner-observed, not open work — settings ×6,
      templates, tray (§7 rebuild), chat, history/detail, About & Diagnostics with update staging,
      and streamed red/green review; see the [p6 report's §12](evidence/p6-product-surfaces-2026-10-17.md#12-addendum--2026-10-18-release-correction).


### Open owner-visible defects — re-graded on the final 2026-10-18 build

The final artifact (`F07C73A7…FE92843`) carries an independent pixel grade: **passes for the surfaces shown** —
21 product-view images and 5 native tray images on one hash, no blockers, no should-fix left; the two should-fix
findings from the interim grade (Welcome's bare del/ins sample, Models' enabled-looking Unload/Restart) were fixed
and verified from pixels. The grade and its bounds are in the [p6 report's §12.6](evidence/p6-product-surfaces-2026-10-17.md#126-owner-checklist).
The items below remain real and are recorded, not fixed by assumption:

- [x] History recording-off count/cap: fixed in the current source and covered by
      `web/tests/history.test.mjs` and `interactions.test.mjs` (`historyModel.summary`
      always renders `N of cap stored`; the off-state sentence is not repeated in
      the detail pane). This TODO line was stale, not an unfixed defect.
- [x] Chat empty-state debt: fixed in the current source (`chatModel` supplies one
      empty body, the unavailable reason is not repeated as the placeholder, and
      `chat-surface.compact-empty` removes the tall bordered void); covered by
      `interactions.test.mjs` / `settings.test.mjs`. This TODO line was stale.
- [x] Notes-from-Prose reason at the shipped size: `conciseReason` keeps the
      visible refusal short while the full host text stays in the row title;
      covered by `settings.test.mjs` and `interactions.test.mjs`.

Cosmetic, not blocking (final set): the Review footer wraps to two rows; frozen/min panes clip their last line at
the scroll edge (scrollbars present); the product palette is cooler/bluer than the warm design study — accepted,
§8 says keep `style.css`; Sampling copy tension ("no effective sampler" vs "effective is what the last run
applied"); Shortcuts has no explicit mode column; GPU layers renders blank with no placeholder; stored model paths
clip inside their inputs with no tooltip; "Copy corrected text silently" wraps; the Welcome second step is a
run-on; the amber lamp marks the normal "Unloaded" state; `settings.png` duplicates `settings.general.png`.

Retired after re-grade (do not resurrect): Welcome nav active-state and Welcome right-column dead space (both
measured absent), Review footer keys at the default size, idle-state naming, History separator noise, light-filled
disabled primary, empty Settings·About, duplicate "undone"/count.

Unevidenced by design (owner checklist, never faked): populated proof, populated Chat, real keyboard/focus/IME/
mixed-DPI behaviour, a *scrolled* Settings state (WebView2 exposes no ScrollPattern; below-fold evidence is the
labelled tall-window set).

Owner observations to record, not agent defects (from the 2026-10-18 capture): the Stet tray icon sat in the
Windows 11 overflow flyout, so the direct taskbar right-click route needs the owner to drag it out first; and
whether the title-row close control stays reachable without scrolling at the 620 × 480 minimum is a real-window
observation. The tray popup itself now has rendered evidence (`.runtime/verify/tray/`).

### Carried debt

- [x] Package 5/6 task routes (2026-10-17): seven ids with SOL-S1 spelling, SOL-P1 professional,
      SOL-N1A notes and SOL-N1B edit-existing-notes; 163298c. Professional Tone's five cases are now
      executable.
- [x] Notes from prose (2026-10-18 owner decision; 2026-10-19 reconciliation): structured generation
      approved while protected text stays exact, implemented through `WRAP-V2-NOTES-1` for the built-in
      route only; ordinary/custom/existing-notes routes keep in-place layout. Swift's bounded smoke
      produced structured Notes; Ling returned unchanged prose. Historical 2026-10-17 `MarkerMismatch`
      refusal evidence is retained in OWNER-VERIFICATION/UI-CONTRACT; this closes the product choice,
      not model/task/human quality.
- [x] Silent mode (2026-10-17; feedback choice 2026-10-18): implemented on the same capture/gates path —
      a verified result is copied once through the existing clipboard path, nothing is replaced, no undo
      authority is minted; non-verified outcomes copy nothing and state the reason. Feedback uses the
      owner-chosen V1-style direct bottom-center on-screen overlay, not a Windows notification.
      **Owner test required on a live editor**; paint/focus and native OSD behavior remain unclaimed.
      Superseded 2026-12-10 (owner-confirmed): a verified silent result now applies in place
      through the same guarded native replacement as Review's Replace; the clipboard copy above
      is now only the fallback when a replacement is refused before any paste. See STATUS
      2026-12-10. The dated 2026-10-17 description above is kept as that day's record.
- [x] Custom strengths/templates, additional instructions and per-run sampling (2026-10-17): runnable
      through the same protection/reconstruction path (core Options + engine Sampling; host wiring;
      sampling validated, never clamped; default request byte-identical). **Owner test required** for
      whether the edits follow the intent (OWNER-VERIFICATION Writing rows).
- [x] Desktop: availability (Missing/Stopped/Loading/Ready/Error + reason) and the last run's chunk
      count are published in `inspect` and rendered (2026-10-17).
- [x] Package 6 surfaces (2026-10-18): settings ×6, templates, tray rebuilt to contract §7, chat, history with
      consent and read-only detail, About & Diagnostics with update staging, and the runtime data
      root (`%LOCALAPPDATA%\Stet\V2` in release, `.runtime/p3-desktop` in development — `settings_store.rs:85`).
      Product observation stays owner-side in OWNER-VERIFICATION; the label-vs-output judgement is OV-SET-WRI-01/02.
- [x] Release hygiene (2026-10-18): the release build was not byte-reproducible - `tauri_build::build()`
      let the MSVC linker write the current time into the PE header. `build.rs` now passes `/Brepro`;
      two release relinks of unchanged source produced identical bytes
      (`684E3078...0707A1`). See
      [the reproducibility record](evidence/reproducible-build-2026-10-26.md). A hash still identifies
      one captured artifact, because a different target directory can embed different paths.
- [ ] Packaging: unsigned setup artifact now compiled (2026-10-19,
      `.runtime/remaining-2026-10-18/installer-compile-01/`); clean-machine Windows 10/11 x64 proof,
      real Authenticode signing, physical install/uninstall and a real interrupted-update rehearsal
      remain open. Nothing is signed; no Stet Run value was written.
- [x] Engine (2026-10-19 bounded evidence; original 2026-10-17 item: “real llama-server chunked
      correction and the real `Loading`→`Ready`/template probe”): real llama-server tokenizer/template
      readiness and three sequential chunks with Ling, including explicit `0`/off and `auto`/on; all 64
      parcel repairs match logically after LF/CRLF normalization (exact-byte comparison false). This is
      not native acceptance, model quality, a default winner or actual GPU-layer measurement; those remain
      under the GPU item above.
- [ ] Evaluation: keep the frozen 48-case screen and confirmation corpus as preregistered. Preparing
      candidate arms, running development/confirmation inference and generating blinded material are
      authorized engineering; human preference/ties and disputed critical adjudication follow only after
      those materials exist. No default/winner is declared.

[IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md) and detailed contracts retain all required exits. Do not transplant V1 silent fallbacks, expand icon work, weaken exact reconstruction or infer passes from missing observations. Diagnose a current product refusal before choosing a native repair.

