# Current status

**2026-09-30 compaction checkpoint:** owner paused the implemented native cutover; latest real isolated gate **8 passed / 8 failed, exit 1**. [P2-CORRECTNESS-CHECKPOINT](P2-CORRECTNESS-CHECKPOINT.md) owns current technical state. The revised [plan](IMPLEMENTATION-PLAN.md), [reuse strategy](REUSE-STRATEGY.md) and [decision amendment](DECISIONS.md#owner-amendment-reuse-and-framework-neutral-ui-2026-09-30) govern continuation. Preserve their concurrent revision. The [planning report](evidence/planning-review-2026-09-30.md) is documentation/research proof only; no Package 2 acceptance or new live owner-app paste is claimed.

As of the 2026-09-30 cautious code review, **P0 remains closed by owner acceptance and Package 2 remains in flight**. B1/B2 owner acceptance and the 22/23 fixture matrix are historical evidence for earlier binaries; B3–B8/A9 remain unaccepted. Current source verification, bounded fixes and unresolved native correctness blockers are recorded below. This review did not advance Packages 3–9 or accept a new live-clipboard binary.

## Current correctness checkpoint

[Checkpoint](P2-CORRECTNESS-CHECKPOINT.md): changed files/contracts, exact native failures, persisted logs, restart diagnosis and an 18-file source/binary identity manifest. It supersedes the older review below for current source state.

Last full normal-token preset: **210 native + 26 UI tests**, formatting, all-target Clippy, builds and four real broker checks passed; mandatory native gate then failed closed because fresh named isolation needs elevation. Later child-context/CLI-bootstrap repairs were built. Latest owner-authorized elevated gate: **8 of 16 passed**, exit 1. Full unit/preset/Clippy checks were **not rerun after the last fixes**; no new manual acceptance.

After compaction, reconcile latest owner amendments and finish applicable restore/session/fixture/pump failures. Keep the active repair graph stable; no gate waiver or automatic Electron B3 launch.


## Historical review and acceptance evidence

| Claim | Evidence and limit |
|---|---|
| Source implemented | The isolated P0 fixture at `spikes/p0-ui-hotkey/` and native Package 2 probe at `spikes/p0-native/`; neither is production V2. |
| Dependency/toolchain pins | Rust 1.98.1; iced 0.14.0; tray-icon 0.25.1; unicode-segmentation 1.12.0; windows-sys 0.61.2; probe workspace adds `windows` =0.61.3 (offline-verified, `spikes/p0-native/Cargo.lock`). Read from manifests, not a latest-version recommendation |
| Popup/layout repair is present | `main.rs` contains window-sized stack, popup bounds and selection state tests; bottom change-button row is absent. Presence does not prove physical behavior |
| Headless tests passed on 2026-09-28 | `cargo test --locked --offline`, exit 0; 18 UI-state + 8 proof-state tests. [Review evidence](evidence/review-2026-09-28.md) |
| Source identity recorded | [Eight-input SHA-256 baseline](evidence/source-baseline-2026-09-28.json) |
| Pre-session build prepared (2026-09-28 continuation) | `cargo fmt --check` clean; `cargo check/test --locked` 26 passed; `cargo build --locked`; exe SHA-256 `e679bfd22273b40a0992b092836cebce8630fc19a438559f666ddd032731aa6b`; smoke launch responded. Monitor pair: DISPLAY6 2560x1440@100% primary, DISPLAY1 2560x1440@150% at (2560,0). [P0-04 diagnosis](../spikes/p0-ui-hotkey/evidence/p0-04-diagnosis-2026-09-28.md) |
| Min-size repair + owner findings (2026-09-29) | iced `min_size` 560x440 logical in `main.rs`; new exe SHA-256 `e5de5d3a6d91787a9a8ff3df4047737d9937ccd304f4cab2687f824bcab8b337`; tests 26/26; min-track readback 576x479@96dpi / 862x716@144dpi; floor captures show all controls visible; cross-monitor crossing = single flip per direction but a ~110 ms boundary hitch in debug vs ~16-31 ms extra in release (API-driven; release exe `433e9772…3f0a`). [Findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); [post-fix baseline](evidence/source-baseline-2026-09-29.json) |
| Owner acceptance + P0 closure (2026-09-29) | Owner physically exercised the fixture and directed continuation (“tested and it's fine”): clicks/selection, in-monitor dragging and 150% scaling fine; residuals recorded in [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); formal worksheet rows unexercised → verification debt ([worksheet](P0-ACCEPTANCE.md) session record). Closure revision: [baseline](evidence/source-baseline-2026-09-29.json); release exe `433e9772…3f0a` |
| Local version-control baseline (2026-09-29) | Owner-authorized local `git init` at the implementation root (no remote); baseline commit `85d0e82`; `.gitignore` excludes `target/` build output. Version history now exists for all future work |
| Documentation is portable for P0 continuation | Approved plans/maps, historical Markdown, visual HTML/JS/logo/screenshots copied into reference; original files preserved and hashes recorded |

The table includes dated evidence, not current-binary qualifications. The 2026-09-30 review below supersedes source/test statements; old hashes and owner observations still identify only their recorded earlier builds.

## Cautious code review, 2026-09-30

Scope: review implemented P0/P2 work and simplify conservatively, not continue the rewrite. Ponytail and Addy Osmani's code-simplification guidance were loaded. No dependencies, timeout constants or privacy/clipboard allow-list policies changed.

### Bounded fixes and simplifications

- `host/src/hotkey.rs`, `listen.rs`: fix admission at pump receipt so queued F9/Shift+F9 stays Busy; make cancellation and the single injection attempt mutually exclusive; persist the last verified original for repeat and judge it against the same capture used for injection. Re-capture the live selected range rather than reading only old offsets, and refresh window/process/modifier observations. Consolidate duplicated paste-settlement reporting while keeping settlement before UIA read-back.
- `host/src/clip.rs`: reject pre-injection render requests even within the same clock tick; count only successful Unicode renders that arrived after injection was marked; admit each representation under the existing 32 MiB cap before copying it; retain window userdata/its Arc through owner-window destruction so the existing render-all fallback can execute. Keep partial-input uncertainty and no replay.
- `host/src/sidecar.rs`: use independent routing per child generation, retain fatal/exhausted-budget refusals, bound stdout before accumulating an unterminated line, and actually send bounded shutdown. A12 now hangs real requests, checks each replacement with ping, and exhausts the real restart budget instead of treating a slow readiness handshake as that proof.
- `uia-sidecar/src/uia.rs`: guard short/unreadable document lookup, supply both `EM_GETSEL` pointers, propagate failed protection/identity/pattern queries, prove focused-element membership in the requested window and remove first-descendant guessing. Correct fallback offset-source evidence without redesigning the range algorithm.
- `fake-target/src/controls.rs`: correct selection reads and reuse canonical `EM_SETSEL`/`EM_GETSEL` for EDIT and RichEdit. The prior “Windows writes only the selection end” diagnosis came from incorrect pointer/structure use, not a proved platform limitation; the dated run report now has a correction note.
- `p0-ui-hotkey/src/`: merge identical selection/action branches; make startup readiness a rendezvous and retain late thread IDs so a timed-out startup cannot leave a registered pump without a shutdown owner. Remove implementation/default/self-comparison tests in touched paths; retain behavioral tests and add receipt, queue, cancellation, routing, framing and UIA-boundary regressions.

### Exercised verification

- Native: `cargo test --offline --locked --workspace --target-dir target/review-check` — **189 passed** (host 127, fixture 15, UIA 47); workspace build and format check passed; workspace/all-target Clippy passed with `-D warnings`.
- UI: **26 passed** across application and proof-state suites; offline locked build, format check and all-target Clippy passed.
- Listener runtime, disposable protocol fixture, no paste: the prior binary ran two queued F9 captures and handled F10 afterward. The final reviewed binary reported cancellation before injection for the first F9, Busy for queued F9/Shift+F9, and accepted F10 cancellation. Moving the selected range within the same control refused `stale_original` before publication. Final-binary stdout and evidence paths: `spikes/p0-native/evidence/review-2026-09-30/runtime-checks.json` (`protocol-empty/p2-1790754095-listen/act-{1..4}/`, `protocol-moved/p2-1790754096-listen/act-1/`).
- Real broker runtime: `uia-ping` returned `pong restarts=0`; A12 exercised three request timeouts with replacement/ping success, then `refused(hung_broker)`; A13 reported slow-request timeout. Evidence: `review-2026-09-30/broker/p2-1790751340-hung-broker/` and `p2-1790751341-slow-broker/`.
- Real native capture-only runtime: verified fixture selection read-back, ASCII `0..5`, emoji `6..8`, exact range reads, empty selection, secondary-control identity and protected-field refusal without text. All child exits were zero. Evidence: `spikes/p0-native/evidence/review-2026-09-30/capture-only.json`.
- UI runtime: actual hotkey module start/drop repeated three times, conflict fallback and primary-binding reacquisition passed; the actual proof window rendered and closed with exit 0. Image: `spikes/p0-ui-hotkey/target/debug/review-ui-smoke.png`. The startup-timeout defect was source-traced, not reproduced with forced scheduling delays.
- Source/binary SHA-256 identities: `spikes/p0-native/evidence/review-2026-09-30/source-binary-identity.json` records the ten changed Rust files and four freshly built executables, not a full repository snapshot. Final-host runtime proof is bound to its recorded SHA in `runtime-checks.json`; capture-only proof uses the final UIA/fixture binaries.

No clipboard contents or owner documents were changed. No physical owner-app interaction, live clipboard restore/destruction fallback, IME, elevation or mixed-DPI acceptance was rerun. Capture-only and synthetic-pump proof must not be presented as B3–B8/A9 acceptance, successful verified repeat, or complete clipboard-loss protection.

### Unresolved correctness blockers before more live acceptance

These findings describe the **reviewed revision before the correctness cutover**, preserved as history. Current source attempts those fixes and has partial native proof; use the current checkpoint for today's eight failures. Distinguish source presence, regression proof and final acceptance; do not reapply repairs from this older list.

1. **Delayed-provider isolation is not implemented in the snapshot path.** `clip::read_format_bytes` calls `GetClipboardData` on the STA before null/refusal handling; that can synchronously invoke a delayed provider. The helper exists, but the snapshot does not use it to bound this operation. Advertised one-second materialization isolation is therefore not proved. This requires an explicit snapshot/helper ownership design, not another timeout constant.
2. **Restore can lose representations on allocation/publication failure.** Restore and publication rollback empty the clipboard before allocating/writing every saved format. The userdata fix enables the existing fallback but does not make partial full-format restore atomic. A post-unlock sequence refresh plus the nonunique marker also leaves a competing-probe-publication concern [INFERENCE]; ordinary markerless newer user copies remain guarded.
3. **Receipt evidence is narrower than target consumption.** `WM_RENDERFORMAT` observes materialization, not reader PID or every subsequent read. Quiet is based on observed renders, not guaranteed last consumption; eager pre-injection materialization can make a later real paste receipt-less and uncertain. Partial input can already contain Ctrl/V down, so its short cap is not proof of no delayed paste. Keep uncertainty/no replay; do not weaken it to pass a row.
4. **UIA range/full-document evidence has limits.** `CompareEndpoints` guarantees ordering, not UTF-16 distances; the retained candidate/unique-text algorithm can refuse repeated selections. Provider Character units are not generally UTF-16 units. `read_range` derives length from a capped prefix, not a proved complete long document. RichEdit ASCII/emoji smoke does not generalize these semantics to all consumers.
5. **Validation precedes clipboard snapshot/publication, not the actual chord.** Live selection/window/process/modifier checks were corrected, but a target/input change while publication is blocked can fall into the validation-to-injection gap. Pump cancellation closes its own race only. A complete final pre-injection validation contract still needs implementation and live proof.

These are reported rather than hidden behind architectural edits in a cautious simplification pass. The historical next owner package remains B3, but blockers need a separate correctness cutover before claiming Package 2 safety/acceptance. P0/B1/B2 historical owner acceptance is preserved. The review is complete; Package 2 is not.

## Current gates

| Task | State | What closes it |
|---|---|---|
| P0-01 root choice | Done | Owner chose “Keep Stet v2” on 2026-09-27 |
| P0-02 inline actions/selection | Owner-informal pass on click/selection (2026-09-29); menu-specific rows unexercised — verification debt | Click/right-click/Shift+F10 and selection target the right text; no accidental action |
| P0-03 popup/wheel/100k | Wheel scrolling confirmed by owner; **no scrollbar drawn** (affordance gap → product UI); 100k/edit specifics unexercised — verification debt | All actions reachable, pointer-dependent scrolling, large-mode navigation and edit focus |
| P0-04 mixed-DPI drag/Maximize | **RE-OPENED as an open defect (owner decision 2026-09-29):** release build confirms scale-dependent lag + a nearly-screen-size jump; resolution required at the V2 window-shell/framework gate before the package-3 review UI — **not** a Package 2 blocker; closure criteria + candidate paths in [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); Maximize correct in all automated routes; min-size floor fixed; [diagnosis](../spikes/p0-ui-hotkey/evidence/p0-04-diagnosis-2026-09-28.md) | Closed when the four recorded criteria pass on the V2 stack, or the plan §C fallback path is executed |
| P0-05 tray | Icon + menu with **Show fixture proof** / **Quit** observed by owner; action outcomes not separately reported — carry the click-outcome check to the product tray surface | Actual Show and Quit |
| P0-06 IME/Unicode | Unexercised — verification debt (no IME setup used) | Actual composition, mixed Arabic/English and grapheme edit/save/cancel |
| P0-07 200% OS DPI | 150% scaling confirmed by owner; 100%/200% unexercised — verification debt | Actual 200% setup; no agent setting change without approval |
| P0-08 Escape isolation | Unexercised — verification debt | Correct foreground/focus behavior with disposable second app |
| P0-09 delayed character display | Historical anomaly; conditional investigation | Reopen only if reproduced; capture focus/timing |
| P0-10/11 acceptance | Closed by owner acceptance 2026-09-29 (headless checks pass on the identified revision; formal physical matrix not run — unexercised rows are verification debt) | Closed — owner direction |
| Package 2 — native probe | **Paused; unaccepted.** Cutover written, native gate 8/16 passed and exit 1; failures/freshness in [checkpoint](P2-CORRECTNESS-CHECKPOINT.md). Historical B1/B2 preserved; B3–B8/A9 unaccepted. | Reconcile amended plan; finish applicable native correctness/compatibility checks, then remaining live/manual acceptance. |

## Prior evidence that remains relevant

The [2026-09-27 desktop report](../spikes/p0-ui-hotkey/evidence/desktop-proof-2026-09-27.md) records earlier popover anchoring, edit/F9, 100k scrolling/copy and normal 150% window fit. Its ~17.61 ms hotkey measurement is one pump-to-UI sample. Its title-bar Maximize result clips controls. These earlier successes do not qualify the repaired revision.

The [repair baseline screenshot](../spikes/p0-ui-hotkey/evidence/p0-popup-repair-smoke-before-2026-09-27.png) shows the removed button row. Injected input failed a basic visible control check, so that run provides no click/wheel acceptance. Owner-reported drag stalling/scale flicker and wheel failure are valid reports; their precise root causes remain unconfirmed.

See [SESSION-HISTORY](SESSION-HISTORY.md) for the complete 13→16→20→26 test chronology, automation mislabeling corrections, provider failures and toolchain provenance issue. Do not treat those historical narratives as new tasks or current provider availability.

**Historical manual preparation:** Electron B3 used the scratch fixture (`npm start` in `spikes/p0-native/fixtures/electron`, `fixture-ready`), selecting `line three stays put` in its `<textarea>` and `Second paragraph` in its `contenteditable`. No fixture/listener is assumed running now. **Next after compaction:** resume applicable failures from [checkpoint](P2-CORRECTNESS-CHECKPOINT.md) under the amended plan, then prepare remaining manual rows. B3–B8/A9 remain unaccepted.

**Edge B2 passed on both controls:** `p2-1790705369-listen/act-1` verified the Edge `<textarea>` range `155..211` and `p2-1790706808-listen/act-1` verified `contenteditable` range `125..193`, each with 4/4 paste events, a clipboard receipt, restored clipboard and an exact UIA after-read SHA. Refusals between them were caused by unduplicable clipboard formats (49161 `DataObject`, 49785 Chromium token) after the owner copied inside Edge; with the owner's explicit authorization the lead replaced the clipboard with plain text (formats 13,16,1,7) and the policy itself stayed unchanged. [Evidence](evidence/p2-live-run-2026-09-29.md#edge-contenteditable-proof-closes-b2).
