# Current status

**Verified 2026-09-28; P0 closed by owner acceptance 2026-09-29 (residuals recorded; formal matrix not run). Package 2 — disposable native capture/clipboard/target probe — issued 2026-09-29: the probe workspace is complete, gates are green (174 headless tests, clippy 0 warnings), the first live run found five real defects which are all fixed, and the automated matrix stands at 19 of 23 rows passing; A9, A10 and A23 are being fixed.** Packages 3–9 have not started. There are isolated probe/fixture workspaces, not a production V2 app.

## Verified in this review

| Claim | Evidence and limit |
|---|---|
| Source exists only for the P0 fixture in this implementation root | `spikes/p0-ui-hotkey/src/{main,proof,hotkeys}.rs`; standalone Cargo workspace |
| Dependency/toolchain pins | Rust 1.98.1; iced 0.14.0; tray-icon 0.25.1; unicode-segmentation 1.12.0; windows-sys 0.61.2; probe workspace adds `windows` =0.61.3 (offline-verified, `spikes/p0-native/Cargo.lock`). Read from manifests, not a latest-version recommendation |
| Popup/layout repair is present | `main.rs` contains window-sized stack, popup bounds and selection state tests; bottom change-button row is absent. Presence does not prove physical behavior |
| Current headless tests pass | `cargo test --locked --offline`, exit 0; 18 UI-state + 8 proof-state tests. [Review evidence](evidence/review-2026-09-28.md) |
| Source identity recorded | [Eight-input SHA-256 baseline](evidence/source-baseline-2026-09-28.json) |
| Pre-session build prepared (2026-09-28 continuation) | `cargo fmt --check` clean; `cargo check/test --locked` 26 passed; `cargo build --locked`; exe SHA-256 `e679bfd22273b40a0992b092836cebce8630fc19a438559f666ddd032731aa6b`; smoke launch responded. Monitor pair: DISPLAY6 2560x1440@100% primary, DISPLAY1 2560x1440@150% at (2560,0). [P0-04 diagnosis](../spikes/p0-ui-hotkey/evidence/p0-04-diagnosis-2026-09-28.md) |
| Min-size repair + owner findings (2026-09-29) | iced `min_size` 560x440 logical in `main.rs`; new exe SHA-256 `e5de5d3a6d91787a9a8ff3df4047737d9937ccd304f4cab2687f824bcab8b337`; tests 26/26; min-track readback 576x479@96dpi / 862x716@144dpi; floor captures show all controls visible; cross-monitor crossing = single flip per direction but a ~110 ms boundary hitch in debug vs ~16-31 ms extra in release (API-driven; release exe `433e9772…3f0a`). [Findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); [post-fix baseline](evidence/source-baseline-2026-09-29.json) |
| Owner acceptance + P0 closure (2026-09-29) | Owner physically exercised the fixture and directed continuation (“tested and it's fine”): clicks/selection, in-monitor dragging and 150% scaling fine; residuals recorded in [findings](../spikes/p0-ui-hotkey/evidence/p0-owner-findings-2026-09-29.md); formal worksheet rows unexercised → verification debt ([worksheet](P0-ACCEPTANCE.md) session record). Closure revision: [baseline](evidence/source-baseline-2026-09-29.json); release exe `433e9772…3f0a` |
| Local version-control baseline (2026-09-29) | Owner-authorized local `git init` at the implementation root (no remote); baseline commit `85d0e82`; `.gitignore` excludes `target/` build output. Version history now exists for all future work |
| Documentation is portable for P0 continuation | Approved plans/maps, historical Markdown, visual HTML/JS/logo/screenshots copied into reference; original files preserved and hashes recorded |

The documentation review did not launch the UI, build a new normal application executable, run native/model probes, or establish any new physical acceptance result. The 2026-09-28 continuation separately built the normal executable, smoke-launched it (process responded) and recorded its SHA-256; no physical acceptance result exists yet. The 2026-09-27 format/check/build passes are historical; the new independent result is the test run above. No process-running claim is carried across sessions.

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
| Package 2 — native probe | **In progress 2026-09-29 (live-run state):** contract = [P2-SCOPE](P2-SCOPE.md); the `spikes/p0-native/` workspace is complete — host (pump, epochs, token, sidecar client, clipboard engine, injection, verification, 23 scenario rows, CLI, `listen`), UIA sidecar, disposable fake target, Electron fixture 44.4.5, evidence writers. Gates green (lead-verified): `cargo fmt`, `cargo clippy` (0 warnings), 174 headless tests (114 host, 15 target, 45 sidecar). First live run ([report](evidence/p2-live-run-2026-09-29.md)) found and fixed five real defects: sidecar pipe direction swapped; no ValuePattern support / missing pattern mislabelled `E_UIA_ERROR` instead of `unsupported`; bare `EDIT` gives no range (fixture moved to RichEdit 2.0, `RICHEDIT50W`); RichEdit endpoints don't resolve against `DocumentRange` (offsets now located by finding the selected text in the document text, `endpoints_raw` recorded); three host design defects (capture payload parsed only for `selected`, `focused_signature` re-read live, transaction writes its own §10 evidence). **Automated matrix: 19 of 23 rows pass** (A1–A8, A11–A20, A22; A15/A18 pass after the clipboard-engine fixes, though A15 currently passes by snapshotting whatever the live clipboard holds rather than its named format set); A1 passes repeatedly (4 consecutive runs) with full-path evidence (`attempts=1 passed`, 22/22 events inserted, verified digests); A9, A10, A23 being fixed. **No real editor measured yet** (Notepad attempt never obtained a foreground window); B1–B8 owner rows not run | Exit on native editor/browser/Electron success plus refusal/race/format/deadline evidence |

## Prior evidence that remains relevant

The [2026-09-27 desktop report](../spikes/p0-ui-hotkey/evidence/desktop-proof-2026-09-27.md) records earlier popover anchoring, edit/F9, 100k scrolling/copy and normal 150% window fit. Its ~17.61 ms hotkey measurement is one pump-to-UI sample. Its title-bar Maximize result clips controls. These earlier successes do not qualify the repaired revision.

The [repair baseline screenshot](../spikes/p0-ui-hotkey/evidence/p0-popup-repair-smoke-before-2026-09-27.png) shows the removed button row. Injected input failed a basic visible control check, so that run provides no click/wheel acceptance. Owner-reported drag stalling/scale flicker and wheel failure are valid reports; their precise root causes remain unconfirmed.

See [SESSION-HISTORY](SESSION-HISTORY.md) for the complete 13→16→20→26 test chronology, automation mislabeling corrections, provider failures and toolchain provenance issue. Do not treat those historical narratives as new tasks or current provider availability.

**Next:** Package 2 — disposable native capture/clipboard/target probe — in flight ([run report](evidence/p2-live-run-2026-09-29.md); 19 of 23 automated rows pass, A9/A10/A23 being fixed); [TODO](TODO.md) owns task completion.

