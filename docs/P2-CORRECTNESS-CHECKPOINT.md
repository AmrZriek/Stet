# Package 2 correctness cutover — current evidence and saved checkpoint

Probe closure and library reuse recorded 2026-10-02. Earlier repair and compaction evidence follows preserved at its stated revision; historical results are not blanket acceptance of the current executable.

## Current closure — 2026-10-02 owner scope amendment

**Package 2 accepted at demonstrated probe scope.** [STATUS](STATUS.md) and [the short reuse smoke](../spikes/p0-native/evidence/reuse-smoke-20261002/REPORT.md) supersede the earlier blocked/manual-matrix continuation below. All three JSON codecs use Serde JSON; both digest implementations use RustCrypto sha2. Current native tests, formatting, Clippy, offline builds and five host/helper runtime checks pass.

One Electron replacement had exact complete-document readback; a subsequent read-only snapshot matched all original clipboard format sizes and digests. The native `uncertain(no_receipt)` / unverified outcome is retained, with no retry or invented receipt. The coordinator accepted those demonstrated postconditions under the owner's practical scope. Rich/private formats, mixed-DPI UI debt and receipt diagnostics remain product follow-up.

Final executable SHA-256:

- stet-p0-native.exe: `deb6e17ff1096131891ec74e1dd37d84c60c1eb4452999e22868e83433282125`
- stet-p0-native-uia.exe: `9281cf809b8b9a3aa8acc5382b6b0e9e7798aae6fb032a966f57999070d7cbc3`
- stet-p0-native-target.exe: `c24f6d0698db0d8bce14802802503981ac94a51a3eb7d6455a0ff6085b6e320c`

Earlier manifests and results below identify historical revisions and retain their original verdicts.

## Historical qualification continuation — before closure


**Package 2 remains unaccepted; Packages 3–9 have not started.** The coordinator completed reachable source assessment, repaired qualification defects and diagnostic loss, and delegated bounded desktop observations to an explicitly configured Luna child. [Detailed report](evidence/p2-qualification-2026-10-02.md) owns exact commands, red/green/runtime logs, capability limits, dispatch proof and remaining gates. [Current source/binary/fixture manifest](evidence/p2-qualification-2026-10-02.sha256) identifies this continuation.

### Repair and verification

Current [prerequisite audit](evidence/p2-prerequisite-audit-2026-10-02.md): the same approval/manual gates persisted through three goal turns. Independent authorized work is complete; further qualification requires user input or external-state change. Package 2 remains unaccepted.

- A14 `live_hotkey_conflict` previously returned `fallback-binding` unconditionally, including failed fallback registration. The minimal scenario-only change requires actual first-pump primary F9 ownership and second-pump active fallback F8 registration. Two meaningful regression cases failed before the fix and passed afterward. Real available bindings produced `fallback-binding / pass`, exit 0; an owned process reserving Ctrl+Alt+F8 produced `failed(hotkey_conflict-fallback-unavailable) / fail`, native exit 1. The enclosing check accepted that deliberate negative result, exit 0. No live input/clipboard belongs to this arm.
- A22 `live_pump_budget` passed from any positive self-ping count without an activation, Busy state, complete count or latency-budget check. A baseline pass had all queue depths zero. Two regression cases failed against that false decision, then passed. The repaired arm posts only to its owned registered pump: one initial Run, then 100 alternating capture/repeat activations while Busy and 100 FIFO latency records. Queue depth must progress 1..100 and drain to 0; queued admissions remain Busy after control completion. The final current run passed: 100 Busy, 100 ticks, worst 15 ms within the recorded 1,000 ms budget. Reserving both capture bindings correctly failed with native exit 1; enclosing negative check exit 0. This native message-queue test performs no SendInput/clipboard transaction and is not physical-key acceptance.
- First-refusal diagnostics were lost at ValuePattern failure, TextPattern fallback and host decoding. Existing identity/pattern error values now survive as diagnostic metadata; the listener saves a separate event without text/name/document/range payloads or selection authority. Meaningful host/UIA tests failed against each loss, then passed. No provider query, retry, fallback, deadline or admission change was added; the cold Chromium root cause remains unexplained.
- Final `tools/p2-regression.ps1 -Mode broker`: **216 native tests** (150 host + 15 target + 51 UIA), **26 UI tests**, both workspaces' formatting/all-target Clippy with warnings denied/locked offline builds, four broker/protocol checks and the real interactive pump passed, exit 0. Final native SHA-256: `d9bfd7e90d29542f00e8f32ce730a2ec03e581c97f75e147770efd76b07a0888`. Earlier 214-test/A22 runtime proof belongs to `15b79d69…`; 212-test/A14 proof belongs to `b510b83f…`. Both remain preserved.
- The preserved **16/16** private clipboard suite below belongs to the prior executable. Clipboard/materializer, token, hotkey, verification and private regression source match that baseline exactly. Scenario qualification and listener/sidecar/UIA diagnostic retention changed; host/UIA binaries changed. The selected broker mode did not rerun or claim new private qualification. No new elevation, dependency change or unsafe desktop scenario batch occurred.

### New consumer observations and limits

The [final diagnostic runtime](../spikes/p0-native/evidence/luna-gui-capture-diagnostic-final-20261002/REPORT.md) preserved the actual first focused Button/runtime ID and both hexadecimal HRESULT strings, then refused unsupported with no clipboard/input stage. The initial filter's integer/string mismatch was caught by saved runtime evidence, reproduced with the actual wire shape, corrected and rechecked. No live verdict was upgraded; this proves diagnostic retention on that non-editable control, not a cold editable-provider root cause.

One [fresh editable first query](../spikes/p0-native/evidence/luna-gui-first-editable-query-20261002/REPORT.md) visibly selected `Owned`, then captured exact range `0..5` and the full 40-unit document on the first request, without error or timeout. No provider inspection, retry, clipboard access or transaction occurred. The old cold symptom was not reproduced; its cause remains unconfirmed.

Desktop delegation used actual launch arguments `model="gpt-6-luna"`, `reasoning_effort="low"`, `fork_turns="none"`, verified by the coordinator. One child controlled the desktop at a time using available Sky screenshot/click/key APIs; the coordinator performed no desktop UI actions. The key/chord API cannot maintain a held key across actions. [Refusal report](../spikes/p0-native/evidence/luna-gui-refusal-20261002/REPORT.md) and [capability report](../spikes/p0-native/evidence/luna-gui-capability-20261002/REPORT.md) retain exact observations and original artifacts.

- Current Electron second identical selection `34..46` verified against independently calculated complete-document expectations, including supplementary/combining/Arabic surrounding text and trailing spaces. Only the second occurrence changed. A five-character replacement in a **65,536-unit** document also verified. Each recorded one complete four-event input attempt and restored; receipt=true.
- A **65,537-unit** document refused `truncated` before publication/input. Idle F10 returned `cancelled(no-active-transaction)`; Repeat without a saved original refused `stale_original`. All live refusal/cancellation verdicts remain unverified, intentionally.
- F9 immediately followed by F10 recorded active cancellation during preparation, before publication completed. Publication nevertheless completed, then guarded cleanup restored with receipt=false and no input. A further F9/F10/F9/Shift+F9 sequence recorded cancellation followed by two Busy admissions during settlement, with no later capture or replay. This does not establish a cancel signal initiated after publication or physical-human input.
- A separate [late-cancel observation](../spikes/p0-native/evidence/luna-gui-late-cancel-20261002/REPORT.md) sent F10 after a requested 200 ms trial timer. Native ticks prove F10 arrived after injection and before restore/document verification; it returned `cancelled(too-late) / unverified`, with the first activation verified and restored; receipt=true. There was one complete input attempt and no replay. This closes that late-cancel subcase, not cancellation between publication and admission. The preceding range/control/Busy/late-cancel GUI observations used `b510b83f…`, before the subsequent A22-only rebuild, with unchanged GUI/clipboard implementation.
- Subsequent [post-publication cancellation](../spikes/p0-native/evidence/luna-gui-final-gates-20261002/REPORT.md) on the A22 repair `15b79d69…` used a requested 65 ms trial interval: publication `148266078`, F10 trigger `148266093`, no input, restore `148266140`; receipt=false. Both live outcomes remain `cancelled(before-inject) / unverified`. This proves cancellation after publication and before input, without timestamping the finer internal admission transition. The same report preserves two console launches with no verifiable new Sky window, including explicit `CREATE_NEW_CONSOLE`/retained stdin; no terminal interaction occurred, and only owned processes were closed.
- A [cross-window attempt](../spikes/p0-native/evidence/luna-gui-window-focus-20261002/REPORT.md) on `15b79d69…` refused during capture before any range/publication/input, with no visually confirmed source selection. It is inconclusive for cross-window final validation and is not a confirmed cold-query recurrence. Its missing first identity prompted the diagnostic repair; no provider inspection or retry followed it.
- The first owned-control change trial had no activation evidence and remains inconclusive. A fresh bounded trial prepared selection before listener registration: original range captured, initial check passed, publication, then final validation refused `target_mismatch`, no input, restored; receipt=false. This exercises changed-control refusal; exact click time relative to publication is not independently recorded. Its live verdict remains unverified. A9 remains unverified because the prior ordinary foreground restore succeeded. Edge's new capability attempt encountered a sync prompt before trial input; no prompt button was selected or sign-in/configuration result inferred, and the owned window was closed.
- Source range/full-document/final-validation/clipboard/fallback assessment is complete in the report. No wired clipboard capture fallback exists. Ordinary-copy qualification is still missing: successful snapshots contain only Unicode/ANSI/OEM text and locale, and receipts are not attributed reader identity. Newly staged Ctrl+C preparation was requested but not performed pending the separate permission explicitly required by the owner.

The print-only runbook now matches actual hotkeys, temporary publication/restoration, owned profiles, bounded listeners and manual prerequisites; parser and `-Case all` execution passed. Malformed screenshot serialization was repaired into distinct JPEGs without pixel re-encoding; originals and recovery hashes were preserved. Owned scratch windows/listeners were closed; no file deletion, installation, persistent configuration change or package promotion occurred.

Read-only input-method metadata returned only `en-GB`, `0809:00000809`; the configured list exposes no composing IME for B4. No system configuration/installation is authorized. The current key API cannot hold a key across calls. These concrete prerequisites block their respective manual subcases.

**Lead disposition:** do not accept Package 2 or start Package 3. Ordinary-copy capability, real composing IME, separately authorized higher-integrity target/newer-copy setup, physical trigger/modifier/focus-restoration rows, verifiable owned-terminal refusal, applicable remaining final-validation/partial-input consumer proof and explicit lead acceptance remain required. Changed-control validation and early/post-publication/late cancellation are observed only at the scope above. Continue only applicable authorized work; do not repeat unchanged successful trials or weaken guards.

## Current repair evidence — 2026-10-01

**Correctness regressions pass; Package 2 remains unaccepted.** Current owner instruction: continue implementation until a bug cannot be figured out. Read STATUS/TODO for subsequent disposable-target and compatibility work; no automatic B3 or production launch.

### Confirmed causes and fixes

- `host/src/clip.rs`: traced eager sequence **7 → 9** and delayed sequence **20 → 23** across `CloseClipboard`, with the same live owner. Saving the pre-close sequence falsely refused admission/restoration. Both publication paths now close, re-open while their unique HWND remains alive, reject foreign ownership before marker retrieval, compare the eagerly allocated nonce under lock, and seal the final sequence. Ongoing restore/admission guards remain strict; no unlocked later sample or foreign publication is adopted.
- A new `copy_after_publication_close` private regression forces a newer copy in that sealing gap and proves refusal plus exact newer-copy sequence/bytes. Event rendezvous now services STA messages within its original budget because `EmptyClipboard` synchronously notifies the live old owner; budgets were not enlarged.
- `WM_DESTROYCLIPBOARD` now releases any outstanding Unicode render block. Otherwise later `WM_RENDERALLFORMATS` on HWND destruction wrote removed session text over a successfully restored snapshot. Exact failure metadata showed the original Unicode hash replaced by the `FAILED RENDER` payload hash; no-read/failed-render/expired-session regressions now preserve the full rich original.
- `host/src/regression.rs`: second competing publication now restores its actual preallocated FIRST snapshot, preserving all non-marker representations and intentionally not reissuing an obsolete authorization nonce. The strict general blob comparison is unchanged; mismatch details identify private-fixture formats/sizes/digests.
- Real hotkey registration is qualified in a separate job-contained, bounded non-clipboard interactive worker under `regress`, not an illegal private noninteractive station. All three bindings must register; posted queue messages prove Run/Busy/Busy/Cancelled, queue draining and the cancellation boundary. `regress --case pump_queued_busy_cancel` selects it; private-mode pump selection refuses rather than falling back.

### Current proof

1. `powershell.exe -NoProfile -NonInteractive -File tools/p2-regression.ps1 -Mode broker`: **exit 0**. Native **145 host + 15 target + 50 UIA = 210**, UI **18 + 8 = 26**, native/UI formatting, all-target Clippy `-D warnings`, locked/offline builds, four real broker/protocol checks and real interactive hotkey pump passed. The preset correctly labels selected-mode qualification as partial.
2. Owner-authorized UAC launch of the built `stet-p0-native.exe regress --isolated-clipboard`: **16/16 passed, exit 0**, empty stderr. [stdout](../spikes/p0-native/evidence/p2-clipboard-repaired-20261001T195719614608Z.stdout.log), [stderr](../spikes/p0-native/evidence/p2-clipboard-repaired-20261001T195719614608Z.stderr.log), [native exit](../spikes/p0-native/evidence/p2-clipboard-repaired-20261001T195719614608Z.exit). This plus the normal-token preset exercises both required regression surfaces on the repaired binary.
3. [Current source/binary SHA-256 manifest](evidence/p2-correctness-checkpoint-2026-10-01.sha256). The previous dated manifest/logs remain historical identities, not current source acceptance.

Diagnostic attempts remain under native `evidence/`: `p2-diagnostic-20261001T194814182863Z` established close-time sequence changes; `p2-sealed-publication-20261001T195215229905Z` passed 12/16 while exposing the live-owner rendezvous and teardown defects; `p2-representation-diagnostic-20261001T195438461813Z` passed 13/16 and identified the exact overwritten Unicode representation. The first diagnostic launcher's empty native-exit artifact is **not exit-zero evidence**; PowerShell process handles were then retained before waiting, and final exit artifacts contain explicit native codes.

Temporary production traces were removed. No dependency/lock changes, file deletion, system/config changes, interactive clipboard seeding, SendInput or owner-document edits were part of these regressions. Final target validation/cancellation/partial input and full-document behavior still need applicable current consumer proof. Ordinary private clipboard formats remain strictly refused. B1/B2 remain historical; B3–B8/A9 and required compatibility/physical gates are not accepted by these results.

### Consumer follow-through and unresolved first-query behavior

- Current-source `scenarios run A1 --live` passed: disposable `Hello world` became `HELLO WORLD`, with exact before/intended/after full-document hashes. [Summary](../spikes/p0-native/evidence/p2-1790703214-success-verified/summary.json) (byte-identical copy; the run-local file was recycled 2026-10-11 as a duplicate) and [document evidence](../spikes/p0-native/evidence/p2-current-target-20261001T2002Z/p2-1790885016-success-verified/document.jsonl).
- A2–A8, A12/A13 and A21 passed their current scripted checks under `evidence/p2-current-refusal-20261001T2021Z`. A9 returned `unverified(focus_lost-restore-succeeded)`, exit 1: Windows allowed the single ordinary foreground restore, so the required refusal condition was not proved. Do not relabel it passed or force focus loss.
- **Execution mistake:** the same follow-up batch mistakenly included A17–A20, whose legacy desktop implementations seed/publish directly to the interactive clipboard. They passed but left synthetic fixture data there. The owner was informed; no owner documents were edited. Original clipboard metadata cannot reconstruct its bytes. Those rows are excluded from future desktop follow-up; the private regression suite already covers their safe equivalents. These desktop passes do **not** prove ordinary-application clipboard compatibility.
- Read-only UIA smoke on the real Electron fixture proved exact multiline textarea text including trailing spaces, 0..17 selection, the full contenteditable document, Arabic 130..143 selection, exact range readback and stable focused runtime identity. [Textarea proof](../spikes/p0-native/evidence/p2-current-electron-textarea.json), [contenteditable proof](../spikes/p0-native/evidence/p2-current-electron-contenteditable.json). No clipboard access or keyboard injection in these smoke scripts.
- Read-only Edge **155.0.4283.24** smoke, after owner activation of the dedicated scratch window, proved the full textarea document and Arabic 84..97 selection/readback; contenteditable preserved all three exact logical paragraphs, Arabic 59..72 selection/readback and stable focused runtime identity. [Textarea proof](../spikes/p0-native/evidence/p2-current-browser-textarea.json), [contenteditable proof](../spikes/p0-native/evidence/p2-current-browser-contenteditable.json). DOM `innerText` visual paragraph spacing differs from UIA's single logical paragraph break; paragraph text/order and the accessible document's own offsets were checked explicitly. This is capture/readback proof, not physical hotkey or paste acceptance.

**Unresolved:** on both freshly launched Electron and Edge, the first native capture returned `unsupported / E_NO_TEXT_PATTERN`, HRESULT `S_OK`, despite a known DOM selection. After native provider inspection, the same selections captured exactly. [Electron first response plus provider dump](../spikes/p0-native/evidence/p2-current-electron-textarea.json) and [Edge first response/focus/provider dump](../spikes/p0-native/evidence/p2-current-browser-first-capture.json) preserve this, rather than hide it behind later passes.

Chromium [documents on-demand activation and potentially lagging cached accessibility trees](https://raw.githubusercontent.com/chromium/chromium/main/docs/accessibility/overview.md); Electron [documents automatic accessibility activation](https://www.electronjs.org/docs/latest/tutorial/accessibility). This supports **a provider-initialization hypothesis, not a confirmed root cause**. The initial refusal drops the focused element identity; available evidence cannot yet distinguish a stale focused proxy from unavailable text patterns on the actual editable element. A fresh independent cold-provider diagnostic was prepared, but Windows rejected the one plain focus request and no owner activation was observed during the bounded 30-second observation. No first-query workaround, forced accessibility flag, sleep/retry, dependency change, clipboard fallback or weakened guard was added.

Next useful proof: obtain the exact native focused identity and pattern availability on the **first** query of a newly launched, owner-activated scratch app, then determine whether a documented readiness/event signal can be honored within the existing budget. Keep ordinary-clipboard and physical/manual acceptance open. The owned scratch services are closed at this boundary; runtime profiles/evidence are preserved, not deleted.

### Current GUI trial evidence — 2026-10-02

On owned disposable targets, actual Windows Computer Use through `@oai/sky` mouse/keyboard/screenshot APIs produced four verified passes: Edge textarea (fresh app), Edge contenteditable (same initialized app), Electron textarea (fresh app), and Electron contenteditable (same initialized app). Each selected exactly `Scratch`; the native listener returned `verified / pass`, matched the complete post-edit document, and restored the captured clipboard with `receipt=true`. Electron textarea's full-document readback included its original trailing spaces. The empty-selection Electron textarea trial returned `refused(known_empty)` and did not inject text; the harness summary labels the result `unverified`, so it is not counted as a pass. Package 2 remains unaccepted; these scripted GUI-tool inputs do not establish physical keyboard/IME/elevation/race coverage or close B4–B8/A9.

Full per-trial details, screenshots and native activation artifacts: [GUI trial report](../spikes/p0-native/evidence/codex-gui-current/REPORT.md).

Lead evidence review: all four summaries are `verified / pass`; each records one complete four-event input attempt, an exact full-document expected/readback hash match, and `restored; receipt=true`. The empty trial records `refused(known_empty)` with no publication/injection stage. Its `unverified` verdict follows `host/src/listen.rs::live_verdict` intentionally: only a verified replacement passes a general listener activation; expected-refusal scenario tests are separate. No source fix or manual verdict upgrade is warranted.

The fresh-app textarea F9 passes did **not** reproduce the earlier direct cold-query failure in the normal listener workflow. That internal symptom remains unexplained, not evidence for a startup retry or forced-accessibility change. Each GUI replacement captured the same plain-text clipboard set (`CF_UNICODETEXT`, `CF_LOCALE`, `CF_TEXT`, `CF_OEMTEXT`); rich/private ordinary-application compatibility remains unproved. Continue remaining qualification without repeating these unchanged successful trials.

## Historical compaction checkpoint — 2026-09-30

Saved at the owner's explicit request to pause, compact the chat and revise parts of the original plan. The remainder records that revision's state.

## Authority and immediate next action

**Implementation is paused for compaction, not finished.** Planning instructions are now consolidated into README.md, IMPLEMENTATION-PLAN.md, REUSE-STRATEGY.md and DECISIONS.md; preserve their latest revisions. On resumption, read their latest contents and the owner's latest instructions before choosing work. Do not infer additional changes, discard current code, start B3, or claim Package 2 accepted.

Current root: `D:\Projects\Software\Stet v2`. This checkpoint owns the technical state and immediate pause; the revised implementation/reuse documents own the new architecture direction. `P2-CORRECTNESS-PLAN.md` records the earlier repair plan and `P2-SCOPE.md` the issued native contract. Reconcile dated owner amendments rather than blindly executing older instructions.

**Latest real isolated gate: 8 passed, 8 failed; exit 1.** Unit-test/build success is not native clipboard acceptance. The latest failures are recorded verbatim below. No fix was made after that gate: the owner requested this checkpoint instead.

### Owner plan revisions already visible in the repository

The concurrent documentation revision was detected and re-read instead of overwritten:

- Prefer suitable libraries, then narrowly adapted upstream code, then new Stet-specific code. The blanket production dependency prohibition is superseded; justified adoption needs provenance, notices, compatibility, minimal features and caller-level proof.
- Keep the active Package 2 graph stable while finishing its repair. Do not slip codec/digest/UI/library migration into another writer's patch.
- No Rust-versus-TypeScript UI preference. Iced is a candidate, not mandatory; a focused Tauri/web or Slint proof may qualify the Package 3 shell. Rust retains native/application authority. No broad framework bake-off or endless DPI repair loop.
- Preserve the Proof Workbench visual direction and approved behavior. A draft/mockup is not desktop interaction acceptance.
- Package order and final safety/migration/release requirements remain. Build the actual Full Correction journey and early engine smoke before expanding product surfaces.
- Explicitly document ordinary-clipboard compatibility, complete-document/fallback capability and separate delivery/restoration outcomes; prepared plain-text success does not prove ordinary compatibility.

Sources: [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md), [REUSE-STRATEGY](REUSE-STRATEGY.md), current [startup](README.md) and [repository entry](../README.md). The checkpoint predates documentation consolidation: reload [DECISIONS](DECISIONS.md) at resumption as well; older framework/dependency statements may be superseded by the dated amendment. No additional unspecified changes are inferred.


## What changed in the working files

These are implemented source changes, not a claim that all native behavior is correct:

| Files | Current implementation |
|---|---|
| `spikes/p0-native/host/src/clip.rs` | Whole snapshot/materialization delegated to a killable helper; fixed registered marker with fresh 128-bit nonce data; locked sequence/owner/nonce authorization; preallocated publication, rollback/final-restore and delayed Unicode blocks; admission serialized against session settlement; `Arc<Snapshot>` recovery retained on failure, blocking new publication while unresolved. |
| `host/src/clip_materialize.rs` | Bounded JSON metadata plus raw binary snapshot payload, streamed directly into final format buffers; strict size/digest/id checks; bounded request/process/IO cleanup or retained cleanup handles; explicit validated private context attachment before test-helper clipboard access. |
| `host/src/listen.rs`, `token.rs`, `hotkey.rs` | Post-publication fresh UIA capture, runtime-id/range/full-document fingerprint verification; actual trigger VK and physical modifiers; final cheap native checks inside admission after clipboard ownership proof; atomic cancellation/admission; restore failure cannot be masked as success/refusal; zero/partial input never replayed. |
| `host/src/verify.rs`, `sidecar.rs`, `uia-sidecar/src/uia.rs` | Endpoint-derived UTF-16 coordinates rather than ordering magnitudes/substring guesses; strict malformed UTF-16 rejection; complete-document evidence, exact UTF-16 totals and 65,536-unit bound; exact surrounding prefix/suffix with allowed newline conversion only in replacement. Missing runtime id/completeness cannot authorize input. |
| `host/src/regression.rs` | Replaced the model-produced false-positive runner with real broker/helper/clipboard/provider subprocess checks, byte comparisons, scoped fault/event gates, finite process/pipe cleanup and kill-on-close Windows jobs. Worker GO handshake prevents fixture creation before job assignment. Private stations are uniquely named and created with `CWF_CREATE_ONLY`; private `Default` desktop and station/desktop checks prevent WinSta0 fallback. |
| `host/src/cli.rs`, `scenario.rs`, `main.rs` | Migrated new publication/Arc restore/count APIs and regression entry; removed a premature CLI helper guard that rejected children before attachment; A15 now reads and compares restored bytes rather than merely asserting they were identical. |
| `host/Cargo.toml` | Added Windows API features for IO, stations/desktops and jobs. Dependency versions/locked graph were not upgraded. |
| `tools/p2-regression.ps1`, `spikes/p0-native/tools/p2-regression.ps1` | Root wrapper plus PS 5.1 preset: locked/offline tests, formatting, all-target Clippy, builds, real non-mutating broker checks and required isolated native checks. Missing workspaces/failing cases fail nonzero; partial modes do not claim a complete pass. Fixed virtual-workspace formatter invocation. |

Unqualified `host/...` and `uia-sidecar/...` paths in this table are under `spikes/p0-native/`.

### Current public contracts worth preserving

- `clip::live_publish_text(&str) -> Result<Publication, ClipError>`; use `publication.sequence()`.
- `clip::live_restore(&Arc<Snapshot>, &Publication)` and `live_restore_capture(&Arc<Snapshot>)`; no whole-snapshot cloning just to move data into an STA.
- `PasteSession::commit_injection(admit, send) -> Result<Option<usize>, ClipError>`; native insertion accounting is `usize`, not `u32`.
- `SidecarClient::read_range(..., expected_sha256: Option<&str>)`; full-document proof uses range `0..0` with no selected-range SHA expectation.
- Regression hooks require an independently validated private station/desktop. Scoped faults support exact id/name and `@once`/`@always`; event gates are owned HANDLEs, not env/file polling.
- Test environment: `STET_EXPECTED_WINDOW_STATION`, `STET_EXPECTED_DESKTOP`. `attach_private_context()` verifies a noninteractive opened station before selection, then validates both objects before clipboard access. No environment means normal production startup without context changes.

Model-switch review found ignored fault results, unchecked restoration outcomes, fake broker framing checks, invalid APIs/fixtures, count mismatches, and context-bootstrap mistakes. They were repaired where recorded above. Old subagent `resolved` reports are not proof; older reports also describe obsolete marker names/file gates. Use current files and runtime evidence. No delegated agent work remains active at this pause.

## Verification: exact scope and freshness

1. Last complete normal-token preset run:
   `powershell.exe -NoProfile -NonInteractive -File tools/p2-regression.ps1`
   from the repository root.
   - Native tests: **210 passed** = host 145 + fake target 15 + UIA 50.
   - UI tests: **26 passed** = application 18 + proof-state 8.
   - Native/UI formatting, all-target Clippy with `-D warnings`, and locked/offline builds passed.
   - Four real non-mutating checks passed: three broker restarts, restart exhaustion, actual framing/EOF/shutdown, and helper protocol without clipboard access.
   - The preset then correctly exited **1**: a medium-integrity token cannot create a fresh uniquely named window station. It did not skip that requirement or touch the interactive clipboard.
2. Subsequent private-context/helper-CLI repairs were formatted and the native workspace rebuilt successfully. All-target native Clippy passed before the final removal of the duplicate CLI guard and richer pump error output. **The entire unit/preset/Clippy set was not rerun after those last changes.** Do not present the earlier full run as a fresh all-green qualification of the final checkpoint source.
3. Owner explicitly approved **only launching the built isolated native runner through UAC** to finish verification. No registry, service, scheduled-task, policy or owner-clipboard changes were authorized. The elevated run used the same workspace-built executable, with stdout/stderr saved under native `evidence/`.
4. Latest elevated native command: `stet-p0-native.exe regress --isolated-clipboard` — **exit 1**, 8/16 checks passed. This is the current native result, not the earlier all-EOF failures.

Latest persistent log:
[`p2-correctness-isolated-1790786117588270000.log`](../spikes/p0-native/evidence/p2-correctness-isolated-1790786117588270000.log).

| Native case | Observed result |
|---|---|
| `child_context` | PASS: helper reaches the validated private context and answers the actual protocol. |
| `empty_rich_roundtrip` | FAIL: expected `Restore`, got `SkipNewerCopy`. |
| `unsupported_private_oversize` | PASS. |
| `prealloc_failure` | PASS. |
| `recoverable_rollback` | PASS. |
| `persistent_restoration_failure` | FAIL: expected persistent restore error/retained original, got `Ok(SkipNewerCopy)`. |
| `competing_publication` | FAIL: retained restore error says snapshot differs from the preallocated publication original. |
| `copy_after_snapshot` | PASS. |
| `copy_before_restore` | FAIL: native rendezvous did not enter. |
| `materialization_receipt_honesty` | FAIL: clipboard changed after snapshot. |
| `settlement_caps` | FAIL: clipboard changed after snapshot. |
| `runner_timeout_cleanup` | PASS: forced worker timeout kills the owned descendant. |
| `expired_session` | FAIL: clipboard format IDs/names/bytes changed. |
| `delayed_provider` | PASS: actual responsive delayed provider bytes captured. |
| `hung_provider` | PASS: actual hung provider yields timeout, does not change the sequence, and helper exit is checked. |
| `pump_queued_busy_cancel` | FAIL: every registration reports Win32 **1459**, requiring an interactive window station. Private noninteractive station is not a legal location for this real hotkey registration test. Do not waive it or report it passed. |

Earlier retained logs document the progression only:
- `p2-correctness-isolated-1790784737733463300.log`: fresh stations created, helpers/providers failed context checks.
- `p2-correctness-isolated-1790785377646705500.log`: inheritable handles/private Default desktop alone did not fix std subprocess attachment.
- `p2-correctness-isolated-1790785947573875300.log`: timeout cleanup passed; the duplicate CLI pre-validation still blocked helpers.

No `SendInput` or owner-app paste was executed by these regressions. Clipboard mutations used only verified fresh private stations. No new B1/B2/B3–B8/A9 owner acceptance was obtained. Current UIA coordinate/full-document changes have unit coverage, not new real browser/IME acceptance.

## Where diagnosis should resume — after plan reconciliation

Do not rerun the reported failures just to confirm them. They are current evidence.

1. Read the latest revised implementation/reuse/decision documents and owner instructions, then determine which native requirements remain applicable. Preserve the active repair graph; do not migrate infrastructure inside this unfinished patch.
2. Investigate owned-publication sequence/owner authorization and snapshot equivalence in `clip.rs`: `live_publish_text`, `owner_claim`, `decide_locked_guard`, `restore_guarded`, `live_restore`, `transaction_body`, `publish_paste_text`. Fresh isolated stations still falsely skip a requested restore or refuse a session. Root cause is **not yet established**; do not loosen guards or change budgets to make tests green.
3. Audit regression inputs against the new preallocated-original restore contract. In particular, `competing_publication` performs a final restore with the snapshot taken after its second publication; that may be a **fixture/contract mismatch**, not a production defect. This is a hypothesis, not a fix or a passed case.
4. Resolve the missing pre-restore rendezvous and expired-session byte mismatch using event/fault seams and exact representation comparisons.
5. Give the real hotkey-pump test an appropriate runtime surface. A separately bounded, non-clipboard interactive pump check is a candidate; no SendInput and no simulated registration success. Reconcile the latest plan before choosing that change.
6. Rerun current-source tests/format/all-target Clippy/builds, then safe broker and isolated native gates. Full gate must stay nonzero until every applicable mandatory case actually passes. Native correctness does not replace manual browser/Electron/IME/elevation/focus/DPI acceptance.

Current budgets were not relaxed to hide failures. Windows still provides neither atomic multi-format publication nor atomic UIA validation plus SendInput. A render is materialization evidence, not reader identity or guaranteed last consumption. Keep partial input uncertain and never replay it.

## Source/binary snapshot identity

The saved [SHA-256 manifest](evidence/p2-correctness-checkpoint-2026-09-30.sha256) covers 15 changed source/config/script files and three built executables. **All 18 identities were verified using independent Python binary SHA-256 reads while checkpointing.** Paths are relative to the repository root. This is an identity manifest, not a full repository backup or Git commit.

Latest host binary: `spikes/p0-native/target/debug/stet-p0-native.exe`

```text
1e267d8f4d39ac4f6abf71d4fe0653fd54451f688d62fbebe90fc205198a5d56
```

Verification caveat: this Windows `sha256sum -c` invocation reported three executable mismatches even though direct binary-mode hashes and independent raw-byte verification matched the manifest. The tool discrepancy was reported; it is not evidence of changed binaries or a native gate pass.

No source edits were made while writing this checkpoint. No config/system changes, permanent deletions, Git reset/clean or new live listener launch were part of checkpointing. Preserve unrelated owner changes.

## Remaining work state

- Completed before pause: correctness plan/edge matrix; independent model-switch source review and reachable repairs.
- Paused, **not complete**: clipboard ownership/recovery integration; final validation/receipt outcomes; UIA integration acceptance; deterministic regression/preset qualification; final documentation/runtime gate closure.
- Completed by this checkpoint request: technical state captured and linked from continuation/status/task/goal files; concurrent owner plan revisions preserved and linked. Additional unspecified changes are not invented.

Historical P0 owner closure and B1/B2 evidence are preserved. Package 2 remains in flight; Packages 3–9 have not started. This pause is an owner-directed checkpoint, not another request to keep executing the old plan.
