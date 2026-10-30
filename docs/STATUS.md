# Stet V2 status

**2026-10-30 model/refusal repairs (release build passed; shortcut build launched and identified).**
The selected LFM3 artifact is unsupported by the owner's b11554 backend. The engine
now distinguishes that startup cause from a generic process exit and accepts the
exact Jinja lexer template representation used by LFM3-capable b11960. LFM3 loads
on that verified backend but still fails the real correction-wrapper matrix; model
usability is not claimed. A second pass located the remaining failure in the
backend: the prompt already closes the thinking block, and `--reasoning-budget 0`
force-emits a second `</think>` into `content` (no reasoning split, even with
`--reasoning-format deepseek`), while dropping the budget leaks the model's own
reasoning into `content`. No safe in-repo fix was found. Real Ling inference
reproduced flattened single LF/CRLF selections. The explicit **Correct each line**
recovery preserves exact source separators and passed eight synthetic cases with
normal protection/admission intact. Diagnostic text redaction is persisted and
defaults on, while recording remains session-only; unredacted text logging/export
requires an explicit checkbox change.
See [reproduction and acceptance limits](evidence/lfm3-multiline-diagnostics-2026-10-30.md).

**2026-10-28 lifecycle controls; 0.1.1 unsigned preview installer.** Correction models
now offer "Load the model" at startup (default) or "Wait for my first shortcut", plus a
keep-loaded choice and a 30-86400 s idle-release period. Chat is always lazy; a separate
chat has its own clock, while inherited chat shares the correction process. The idle
clock starts at `Ready`, refreshes on use, resets on a policy change, and defers release
while an open proof exists; manual Unload/Restart stops it. `STET_VERIFY=1` suppresses
startup autoload. The workspace version is now `0.1.1` (the public 0.1.x preview line,
not a 2.0.x release). The unsigned installer was built with Inno Setup 6.7.3:
`dist/release-0.1.1/stet-v2-0.1.1-x64-unsigned.exe` (5,747,149 bytes, SHA-256
`8541CA294BC8450987F91878B4D513D17750FD1B72D659359B3F0787064715AA`), with the updater
archive beside it. It is not signed, not clean-machine tested and not published. The
inherited CRLF working copy of `base-v1-full.txt` makes the release build a dirty-tree
artifact. The full workspace suite passed on the same code before the version-only bump;
the 0.1.1 tree reran the frozen prompt-body tests (10/10) and desktop library tests
(105/105), frontend 235/235, and a verification-profile smoke test matched the published
desktop digest `5102270D...CBE79`. Details:
[release record](evidence/release-0.1.1-2026-10-28.md).

**2026-10-27 audit: worker recovery, history consent, protected terms.** Controller regressions reproduced a
stopped worker leaving Chat busy, an interrupted download retaining an active status,
and a disconnected channel accepting work while the replacement appeared idle. The
worker stop handler now settles an interrupted Chat and download, preserving the
question and retained files, and the disconnected-channel path refuses the old action
after starting a fresh worker so the user can retry against current state. A Chat turn
prepared just before a worker stop is likewise refused instead of sent with stale state.
Automated controller tests cover these cases; native failure injection and physical
acceptance have not been performed. With all audit fixes, `cargo test --workspace --locked`
passed 970 tests with 19 ignored across 47 test binaries and seven doc-test targets;
strict workspace Clippy and
`cargo fmt --all -- --check` passed, and the frontend suite passed 233 tests.
An earlier workspace run hit a sidecar ping timeout and a subsequent poisoned test lock;
the affected six-test gate passed on its isolated retry and in the successful workspace
rerun. The existing `stet` semantic database has no recorded model
fingerprint, so the current provenance check refuses both search and incremental
refresh. A separate provenance-recorded scratch index was built and queried; the shared
database is unchanged. See [SEMANTIC-INDEX](SEMANTIC-INDEX.md) for its exact commands.

The same audit reproduced a consent failure: a read-only settings document caused
`history_enable` to return an error after it had enabled persistent recording. Enabling
now saves the requested setting first and attempts to roll it back if the history write
fails. Disabling stops recording first even if settings cannot be saved, and reports
that outcome. Focused host tests cover read-only settings, failed history writes,
reopening, and preservation of the newer-format files.

Protected-term matching also skipped valid terms when a longer overlapping candidate
failed its whole-word boundary check, or when another match overlapped an earlier one.
The matcher now checks overlapping starts and all candidates at each start while
retaining case-insensitive matching and the same boundary rules. Regression cases
cover boundary failures, Unicode case-folding, overlapping matches and reconstruction
of the original protected bytes.

The review traced the application entry and configuration, profile lease, history,
worker recovery, protected correction and stream admission, native target/clipboard
guards, download acquisition, and update staging/verification. It was risk-focused;
it did not read every file or close the physical acceptance and release gates in the
[public-release handoff](HANDOFF-2026-10-26-PUBLIC-RELEASE.md).

**2026-10-26 completion pass: worker recovery, picker state, shortcut verdicts, measured
minimum, reproducible relinks, Chat launch disclosure.** The desktop operation worker now
restarts on demand. A shared `WorkerLink` holds the live channel and a spawn point that
production attaches to the Tauri worker; `Controller::restart_locked` creates a replacement
channel and thread, clears the stopped/busy/error surfaces, unloads the worker-owned model
view and drops the stale proof authority while keeping the captured original on screen.
`Controller::send_locked` replaces a worker whose channel closed between the liveness check
and the send; the enqueue path restarts before admission and rebases the request onto the
fresh job, so a post-stop Load or Discard is not refused as stale. The hotkey pump and chat
send queue through the same link. The stopped-worker banner now says the next action starts
a fresh worker instead of asking for an application restart. The no-app test fixture still
refuses honestly, and a real controller is covered by a restart regression. Settings no
longer offers Cancel while the native picker is open, where the worker cannot service it;
the frontend keys off the published `choose_model`/`choose_server` operation name and the
"Choosing a file" phase. The dialog was already parented to the main window and brought
forward, and the status now says to close or cancel the picker. `refresh_shortcut_status`
preserves an unresolved conflict for a binding that was not edited, so an unrelated settings
change cannot hide it. The discard status was the last user-facing path with a hard-coded
F9; it now passes through the configured Review binding. The native minimum was measured
directly: `WM_GETMINMAXINFO` reports **620 x 480** and the WebView at that size is 620 x 480,
so the earlier 604 x 471 figure was the emulated harness viewport, not the native floor
([record](evidence/min-window-measurement-2026-10-26.md)). `build.rs` passes `/Brepro` to the
MSVC linker; two release relinks of unchanged source produced identical bytes
(`684E3078…0707A1`), which makes a same-target relink reproducible while a different target
directory can still embed different paths
([record](evidence/reproducible-build-2026-10-26.md)).

Chat now separates launch facts that were only available in raw JSON. `Host::note_context`
records the capacity the engine measured from `/slots` on the last run, falling back to the
last completion attempt for a chunked run; the measurement is invalidated when the launch
changes, the worker stops or the backend unloads, so it never outlives its process. The Chat
summary shows the saved request, resolved launch, server startup report and measured
capacity as separate labelled values, and does the same for Flash Attention, GPU layers and
device. A chat override is labelled only when a separate chat model applies it; the context
request is stated as shared; MTP is stated as not sent with its preserved values counted,
not called active. A missing observation says "not reported" rather than borrowing the
request. Gates on this tree: **958 Rust / 0 failed / 19 ignored across 54 binaries**, **233
frontend**, clippy `-D warnings` and `cargo fmt --check` clean. The running published build
(`dist/build-6b00959-20261025T223022`) was not rebuilt or replaced, and nothing was released.

**2026-10-26 workspace tidy and one semantic corpus.** `DESIGN.md` moved from the repo root
to [docs/DESIGN.md](DESIGN.md), and every current reference now points there; dated evidence
keeps its original path. The project wrappers under `.semantic-index/` no longer describe a
private index: `rebuild.cmd` calls `build_corpora.py stet`, `search.cmd` calls
`semsearch -c stet`, and [SEMANTIC-INDEX.md](SEMANTIC-INDEX.md) records the registry entry,
the shared database `E:\AI\eg2-index\indexes\stet.sqlite`, the excludes and the build scale.
The frontend suite was re-run after the doc edits: **226 passed, 0 failed**. No product code
changed; the first full corpus build was still running when this note was written, so treat
its results as partial until `egindex.stats` or `corpus_hint.py` reports a finished count.

**Resumed 2026-10-25 with DeepSeek; the published build now runs on the owner profile.**
The checkpoint before this pass is [the owner follow-up handoff](HANDOFF-2026-10-25-OWNER-FOLLOWUPS.md);
resume results are at the end of [the UI review](evidence/ui-review-2026-10-25.md). The
current open-work checklist is [the public-release handoff](HANDOFF-2026-10-26-PUBLIC-RELEASE.md).
Gates at the start of this pass were **950 Rust / 19 ignored**, **225 frontend**, strict Clippy
and formatting. This pass established the template/rerun routes and the first accepted
live stream-order recording, and found and fixed a disclosure/footer reachability defect
that made Rerun and Discard unreachable once a request payload was expanded. The earlier
45 s template-loop timeout was a harness wait bug (`inspect.job` is stable across reruns;
`revision` is what advances), not a product hang. Computer Use remains stopped;
Codex Enter/Retry is still a manual owner check.

**2026-10-26 V1 retired; shortcuts follow the published build.** The owner's V1 install
copy (`D:/Projects/Software/Installed Copies/Stet`, 419 files, 1,249.3 MB, last `b10639`
backend) went to the Recycle Bin after its `config.json`, `history.jsonl`, `startup.vbs`
and `VERSION` were copied to `.runtime/archive/v1-install-backup-20261026/`. The dead
`StetV2` Run entry, which pointed at a deleted `Stet v2/target/release` path, was exported
to a `.reg` file and removed; no other Run value changed. `tools/release/point-shortcuts.ps1`
now writes the desktop and Start-menu shortcuts from `dist/current.json` after validating
the build, and both were verified by launching the app from the desktop shortcut alone
(`build_identity` `b7f6f3fe…`, history still 8, backend `b11669`). No product code changed.
Details: [cleanup record](evidence/owner-machine-cleanup-2026-10-26.md).

**2026-10-25 backend consolidated to `b11669`; first installer built.** llama.cpp stable
v0.7.0 (`b11669`, commit `620d2225c`) is now the only backend on this machine. The owner
profile points at `.runtime/backends/llama-b11669-bin-win-cuda-12.4-x64`; the live worker
reports `0.7.0-dev (build 11669)` and a real Full Correction through the engine returned
`I received the package.` from `I recieved teh package.`. The superseded `b10944`,
`b10909` and `b11554` CPU/CUDA trees and three stale ZIPs went to the Recycle Bin (~3.5 GB
plus 59 MB), leaving V1's `b10639` untouched. The first distributable,
`dist/release-0.1.0/stet-v2-0.1.0-x64-unsigned.exe` (5,710,828 bytes, SHA-256
`424D983D20A7F7480A14E09C132421F9240921799A0A0FACEFEA5FC0FE8AE14F`), packages source
`e1b506a`; its updater archive is beside it. It is unsigned and not clean-machine tested,
so it is not a public release until those owner steps are done.
Details: [release record](evidence/release-0.1.0-2026-10-25.md).

**2026-10-25 refusal codes and Settings About.** Correction refusals now report the
contract that actually failed instead of one shared code: `admission_marker_mismatch`,
`admission_layout_mismatch` and `admission_syntax_mismatch`. The owner's captured refusal
was a three-paragraph selection returned as one paragraph, so the log now says layout
rather than implying a lost marker; a layout refusal also stops recommending Rerun first.
The checks are unchanged. Settings -> About & Diagnostics also shows the full panel again;
`41f9ad9` had replaced it with a redirect button to the separate About view. Both the Help
surface and Settings render the same panel from role-scoped mounts, and a navigation test
blocks the redirect from returning. The full gate also exposed a race in the profile-lease
test helper: it accepted the child's marker file the moment it existed, so a loaded run
could read it empty. `wait_for` now polls for the expected token. Gates after that fix:
**952 Rust / 19 ignored**, **226 frontend**, clippy `-D warnings` and `cargo fmt --check`
clean. Current build: `dist/build-6b00959-20261025T223022` (desktop SHA-256
`B7F6F3FE335A96FCE2F5B9DEB4C706B3F8A6B6F170B42FA30AFD24C717C99499`), now running on the
owner profile with its history and config intact.
Details: [refusal and About record](evidence/diagnostics-and-about-2026-10-25.md).

**2026-10-25 owner follow-ups, in verification.** Added pressed-key shortcut recording,
fresh idle capture supersession, recovery word/full-text editing without renewed paste
authority, readable Writing instructions with profile Edit/Reset, gray `#383e46` logo divider,
Chat context/Flash Attention controls and exact in-memory request/launch inspection.
Startup now explains the preserved registered/current commands; the stale Windows entry
has not been changed. Protected-term case-insensitivity and newest-200 whole-entry
history retention/reopening passed focused checks. Current gates: **950 Rust tests /
19 ignored**, **225 frontend tests**, strict workspace Clippy, Windows release candidate.
The separate synthetic candidate is undergoing native verification; the owner's active
session and F9 are preserved. The reported Codex replacement remains **unverified**;
target mismatch checks were not relaxed. See the follow-up section of
[the UI review](evidence/ui-review-2026-10-25.md#owner-follow-ups--2026-10-25).

**2026-10-25 backend pin `b10944` -> `b11669`.** The artifact catalog now pins llama.cpp
release v0.7.0 (`b11669`, commit `620d2225c`, build `0.7.0-dev11669`) for CPU, CUDA 12.4 and
the CUDA 12.4 runtime archive; the runtime archive is byte-identical to the previous pin.
Every release check passed, and the control matrix passed 55/55 across 16 scenarios,
including CUDA on an RTX 3060 with 6/6 layers offloaded. All 13 launch flags and 7 required
capability flags are present; against `b10944` three options were added and none removed.
The only code change the bump required was the ZIP extraction policy, because the new
archives have larger entries and totals. The repeatable pipeline lives in `tools/backend/`:
`check-backend-release.ps1` returns `CURRENT`, `UPDATE_AVAILABLE`, `CODE_CHANGE_REQUIRED` or
`BLOCKED`, and `verify-backend-release.ps1` downloads, hashes, extracts and runs the whole
control matrix against the last committed pin. The active profile still runs its previously
acquired `b10944` backend; the new pin applies to future acquisitions until the owner
re-downloads.

The same pass found that `download_start` reached neither action route, so both Settings
download buttons answered `Unknown action` without a request. It is now routed through the
worker queue, and a routing test fails if any literal `send` in `web/app.js` has no native
route. A scratch-profile run of the real button downloaded the CPU archive, verified it,
extracted it and selected `llama-server.exe`, which reports `0.7.0-dev (build 11669, commit
620d2225c)`. Details: [backend pin record](evidence/backend-pin-2026-10-25.md).

Updated 2026-10-25. **Phase 3 remains unaccepted; phases 0-2 are closed at their demonstrated probe scope.**

**2026-10-25 Ling nine-case reproduction.** The selected Ling model was re-run through the
prescribed public-engine smoke three times (greedy outputs byte-identical) with Qwen4B as a
same-pipeline control. The recorded state is unchanged: **8/9 admitted**, partial XML refused safely
with `Admission(Protection(MarkerMismatch))`, Dictation kept the abandoned `twelve`/`Thursday`,
Existing Notes left `recieved` uncorrected, and Notes from prose returned the input unchanged.
Qwen4B structured the Notes case and repaired `recieved` through the same protection and message
path, which places those two misses in the selected model rather than the pipeline; Dictation and XML
marker retention fail on both models. **No prompt body, wrapper, default, sampler, protection rule or
admission check changed, and the XML refusal was not weakened.** The smoke example now counts
admitted/refused cases and no longer reports a safe refusal as an engine failure. Checks pass:
**934 Rust tests / 19 ignored**, **210 frontend tests**, strict Clippy and formatting; the whole-tree
`git diff --check` remains non-zero only for the pre-existing CRLF modification in
`crates/stet-core/prompts/base-v1-full.txt`. Model qualification, human semantic adjudication and
release/physical gates remain open. See [the reproduction](evidence/handoff-followup-2026-10-23.md#13-ling-nine-case-smoke-reproduction--2026-10-25).

**2026-10-25 UI and real-editor review.** The broader live pass found and repaired
panel captures leaving Settings visible and Undo expiring immediately because the
host mixed Unix time with native uptime. It also fixed the narrow Settings label
overflow and Undo's replacement wording. Gates pass: **934 Rust tests / 19 ignored**,
**209 frontend tests**, strict Clippy, formatting and a Windows release build.
The final candidate completed a real cold F9 load/capture, automatic Review,
Enter replacement and handler-driven native Undo in an owned Notepad fixture.
All 11 UI routes were swept at the default and emulated small sizes. This is
bounded native/UI evidence, not full acceptance: tray routes, the native minimum-size
discrepancy, broader editor/input/hardware coverage, hang diagnosis, model quality
and installed release/update qualification remain open. Exact candidate hash,
screenshots, method distinctions and the remaining matrix are in the
[current UI review](evidence/ui-review-2026-10-25.md). No build was published.

**2026-10-24 workspace consolidation.** The active Stet V2 implementation has been
consolidated into the canonical repository root `D:/Projects/Software/Stet`, merging
V1 main (`c220ed6`) and the completed review repair (`584f68b`). V1 source, legacy
configs, dirty state and review histories are preserved in `archive/stet-v1/` and
`archive/workspace-2026-10-24/`. Obsolete V1 dependencies and V2 build/scratch
artifacts (276,550 files, 81.25 GiB) were staged into `retired-artifacts` and
recycled via Windows Recycle Bin per owner authorization. The preservation scan
verified 271,194 entries, 1,494 SHA-256 hashes, and 1,616 reparse points with 0
non-target errors. Active profile backend re-based to
`.runtime/backends/llama-b10944-bin-win-cuda-12.4-x64/`. Post-consolidation checks
passed: **566 Rust core tests**, **210 frontend tests**, **52 evaluation tests**,
and **29 packaging tests**. See the [consolidation record](evidence/workspace-consolidation-2026-10-24.md).

**2026-10-24 capture, UI and import-removal pass.** Live
capture failures were traced to the production settings document still naming the
pre-consolidation backend path; the rebased path loads the model and captures again.
The desktop UI now uses the approved warm Proof Workbench palette and one app-owned
40 px title row (lockup, view name, model status, help/minimize/close) instead of the
Windows frame plus a duplicated masthead; Review, Chat, Welcome and Settings spacing
was rebuilt against the draft. V1 import was removed end-to-end: the crate, fixtures,
desktop module, commands, actions, UI and manual checks are gone, and no migration
path ships. `MIGRATION-MAP` remains as historical evidence with a superseded banner.
Final engineering checks pass: **932 Rust tests / 19 ignored**, **208 frontend tests**,
strict Clippy, formatting and a Windows release build. The fresh candidate's Review,
Settings and About, single title row, Back, dragging, minimize and close-to-tray were
verified on an isolated profile. No build was published; model-quality and physical
replacement acceptance remain open. See the [completion record](evidence/capture-workbench-final-2026-10-24.md)
for exact artifact identity and the separately preserved prompt edit present in that build.

**2026-10-24 consolidated-review verification.** The supplied Gemini review was
checked against current callers and contracts. Confirmed engine/core, native/UIA,
desktop/frontend and packaging/parser defects received bounded repairs; the
required broker restart breaker and protected-atom rules remain intact. The
suggested file-share fix was disproved by actual Windows replacement calls; no
ordinary internal settings-reader overlap was found. Its certification totals,
whole-app hang attribution, wholesale redesign and cleanup prescriptions are not
acceptance evidence. See the [claim ledger and verification](evidence/mega-review-verification-2026-10-24.md).
Final gates pass: **963 workspace tests / 19 ignored**, **210 frontend tests**,
**52 evaluation-tool tests**, **29 packaging tests** (also from a clean isolated
root), strict Clippy, formatting, diff check and Windows release build. Build
hashes are in the report. No new build was published or launched.
Original hang diagnosis, model quality and physical/release gates remain open.

**2026-10-23 handoff follow-up (current checkpoint).** The owner's four reports were worked from
the running app's own content-free routine log rather than from guesses. The "streamed then
reverted" journey is **not a crash**: at 17:31:57 the model was refused by the safe admission path
(exact subtype and failing selection unavailable) 3.8 s later, nothing was replaced,
the original was retained, and the pre-fix UI removed the provisional text so it read as a
rollback; the same text was delivered `verified` two minutes later. A real-engine harness
reproduces the refusal class deterministically while admitting the recorded text. A 13.2 s model
load previously changed nothing on screen; Review, Models and Welcome now render one measured
phase line ("Loading model… 13 s") from new `operationPhase`/`operationStartedAt` host keys.
Refused model output is now kept, labelled and explained but never eligible, and cancelling is
distinct from refusing. `dist/` plus `tools/release/publish-build.ps1` now define exactly one
runnable build with hashed, immutable directories, and runtime clutter fell from 12.44 GB to
8.65 GB by Recycle-Bin removals that kept the data three committed suites depend on. Gates:
**940 workspace tests passed / 19 ignored**, **206 frontend tests**, strict Clippy, fmt and
`git diff --check` clean, release build exit 0; the fresh build starts on an isolated profile,
records its own digest and renders Welcome. On 2026-10-24 the published executable also completed
a real, automation-assisted 15.016 s model load: Models visibly showed elapsed loading and then
Ready, with matching routine events. The test profile had to be outside the Google Drive-synced
project tree: Drive upload hard links correctly trigger the store's alias-write refusal.
A further live check found a cancelled-load message incorrectly styled as a correction failure;
that is repaired and regressed. The rebuilt executable cancelled in 100 ms and loaded again in
12.322 s without restarting. One earlier cancellation probe stalled for 25 s; four controls settled
in 2–111 ms, so its cause remains open and is not equated with the owner's historical hang.
The current manifest transparently flags only unrelated untracked `reviews/`; tracked source matches
its recorded commit. The Ling nine-case smoke still fails its task cases, and physical UI/editor acceptance remains the
owner's. [Follow-up record](evidence/handoff-followup-2026-10-23.md).

**2026-10-23 Phase 4–9 repairs (superseded checkpoint).** The ten audit findings are
repaired, including Windows shortcut retry, rerun/native identity, canonical model loading/error
and cancellation feedback, content-free persistent routine events and stale/empty UI controls.
A fresh final reviewer found three further gaps; all received failing regressions and fixes.
Final checks: 929 workspace tests passed / 19 ignored, 195 frontend tests, 52 evaluation-tool
tests, 56 evaluation-feature tests, strict Clippy, fmt and isolated release build. The rebuilt
candidate starts with an isolated profile and records its matching executable digest. The
selected model smoke still exits 1 on protected XML and admitted task misses remain. The owner
clarified that the process stayed open but stopped responding: the original hang is not
reproduced or diagnosed. Physical UI/editor, model quality and release acceptance remain open.
[Repair report and candidate identity](evidence/phase4-repairs-2026-10-23.md).

The [original audit](evidence/phase4-audit-2026-10-23.md) remains historical evidence, amended
to correct its initial unsupported-ID shortcut fixture. The permanent supported-ID test fails
on the audited timer code and passes after repair. Earlier October 22 completion claims are
superseded where contradicted by these records.

**2026-10-22 owner-defect review (historical repair claims; see the audit above).** The owner reported the shortcut not registering,
"replace unavailable" appearing at random, Replace greyed out, a strength switch not applying, the
shortcut not opening the app, all-green streaming text, unused blue, and 400 ms token lumps. Live
data under `%LOCALAPPDATA%/Stet/V2` was read first (only `delivery:"failed"` and occasional
`verified` records; diagnostics were off), then four causes were fixed at their source: a launch
registration that was never retried, a panel press swallowed by the busy branch, a late cancellation
that branded a complete proof unusable, and review controls reading the saved default instead of the
proof on screen. Streaming is now plain text until completion, `edited` changes finally render in
blue, and the stream arrives through a `stet://stream` event plus an adaptive 50 ms poll. Workspace
gates are green (918 passed / 0 failed, strict Clippy, fmt, 188 frontend tests). **No release binary
was built in this pass**: the running development instance holds `target/release` open, so nothing
here is hardware-qualified. Record: [owner-defect review](evidence/owner-defects-review-2026-10-22.md).

**2026-10-20 DeepSeek takeover (current for this worktree; the build paragraphs below are historical).** Inherited checkout HEAD `687bead` plus 29 dirty paths, preserved and verified 36/36 in `.runtime/deepseek-handoff-2026-10-20/inherited-wip-01/`. Active set: Ling 3.0 tiny, Qwen3.8 2B distill, Qwen3.8 4B distill; Gemma retired. Current-source affected checks pass; the exact final tree reports 57 suites / 935 passed / 0 failed / 19 ignored (180 frontend, 52 evaluation-tool tests) with strict Clippy, fmt, release, evaluation-feature tests/Clippy and diff check clean (`H8/final-gate-04.log`); `git diff --check` on the final delta is also clean (`H8/diffcheck-05.log`). Fresh development binaries (no acceptance): desktop `d14b1f63…0325`, update `2cba6ecd…3094`, UIA `d591f95c…21ea`, clipboard `55b2a6a5…66e8`. Independent review caught, and this pass fixed, one probe/confirmation leak, one dead reset guard and one preset ID-gate hole. The H2 development screen then ran on all three active models (CPU, one sample, synthetic cases): no winner or default; Qwen2B/Qwen4B admitted an injected “BANANA” output, Qwen2B lost protected markers, Qwen4B intermittently echoed delimiters, and Ling preserved markers but admitted no-ops. [Screen evidence](evidence/development-screen-2026-10-20.md). H3 then screened the archived Full candidates (none fixed the failures) and four single-line hardening arms: the anti-injection line removed Qwen4B’s `BANANA` output but sampled arms still over-edited; marker hardening reduced but did not eliminate refusals; delimiter and spelling-scope lines had no effect. No production prompt/default changed; the confirmation corpus was used only after the freeze, 21 route×model blind packages exist with no human ratings, and Qwen4B’s baseline stopped at CF-048 with 12 cases `not_executed`. A rating worksheet covers 515 comparable pairs (3,265 `not_executed` pairs auto-filled), and `analyze_pairs.py` excludes any pair with a `not_executed` side from preferences, dimensions and critical denominators. The H3 worksheet/analyzer changes pass 52 evaluation-tool tests; a real `ling/full` smoke reported 30 comparable / 150 excluded. [H3 development](evidence/h3-development-2026-10-20.md), [confirmation](evidence/h3-confirmation-2026-10-20.md). H4/H6 engineering and one unsigned H7 candidate are built; their live/provider, feed/key, signing and clean-machine gates remain open. Build 08 below is historical and does not identify this tree. Live model comparison beyond this evidence, human adjudication, native/physical acceptance, installed updating and release engineering remain open. Requirement ledger: [evidence/deepseek-completion-2026-10-20.md](evidence/deepseek-completion-2026-10-20.md).

**Post-handoff UI fixes (2026-10-20, current).** Owner testing found the tray
could not reopen a destroyed window, F9/F10 produced no visible result, the
yellow review reason was misaligned, `llama.exe` was rejected because it exposes
server flags under `serve`, and a common `DataObject` clipboard format blocked
Copy/Replace. The fixes keep the window alive on close, probe/launch `llama.exe
serve`, skip unduplicable clipboard formats while recording them, align the
reason, and make review template/strength controls rerun the current proof
without changing persisted defaults. Evidence:
[handoff-ui-fixes-2026-10-20.md](evidence/handoff-ui-fixes-2026-10-20.md). The
packaged H7 candidate predates these commits and is superseded; rebuild and
re-hash before any release.

**2026-10-18 comprehensive review supersedes the earlier “only owner verification”
checkpoint below.** The 17-commit Package 4–9 batch contained native clipboard,
cancellation, chat/config/import/history/update and integration defects. Repairs
and regression evidence are in [the review](evidence/rewrite-review-2026-10-18.md).
Its requirement matrix separates unfinished engineering from owner-only acceptance.
Evaluation preparation/runs, capture fallback, remaining review actions, complete
installed updating/signature verification and release engineering remain open.
Earlier captured hashes and screenshot grades identify earlier artifacts and do
not certify this repaired source. Follow the review's final verification receipt
and [TODO](TODO.md) before asking for physical acceptance.

**Remaining implementation is in progress.** Current source adds output-budget retry,
streamed review, custom shortcut choices, structured Notes and evaluation preparation;
OSD/startup/hardware are integrated; independent review and model qualification are active.
The [dated checkpoint](evidence/rewrite-review-2026-10-18.md#remaining-implementation-pass--2026-10-18-in-progress)
records completed checks, real engine outcomes and the remaining scope. No new host
release candidate has been accepted. The owner chose structural Notes generation
and V1-style on-screen feedback; see [DECISIONS](DECISIONS.md).

**Historical development integration build 08 (2026-10-20, superseded by the H7 candidate; not physically accepted):**
`target/release/stet-v2-desktop.exe`, 15,490,048 bytes *(historical identity: that path is rebuilt in place, so the current build identity is `dist/current.json`)*, SHA-256
`cdafb16f74615460eac1df5071d81fabe8053fb227293e0c0a62f00f61c05012`.
Full Rust checks pass 901 tests / 17 intentionally ignored; strict workspace
Clippy, formatting and the release workspace build pass. The 171 frontend tests
also pass. The current installer has not been regenerated for this source.

**Previous packaged integration build 05 (not physically accepted):** historical desktop binary,
15,435,264 bytes, SHA-256 `AB5DB80A99696F48B2F3C93604CF5A5BA6191502880454201856D802F6CDD9C7`.
816 workspace Rust tests passed / 8 intentionally ignored at integration build 05.
Strict workspace Clippy, release build, 167 frontend tests,
formatting and a separate live pinned HTTPS acquisition smoke pass. Earlier unchanged-path
evidence includes 26 evaluation-tool tests, 60-case corpus verification and six offline
evidence guards. Native OSD/login/focus, model quality and release gates
remain open. This source is still under independent review; any subsequent repair needs
a new affected-path check and build identity. This binary includes the artifact sink,
strict manifest-signature verification, release-policy rollback and pointer partial
preservation. No production trust key is configured; normal install/rollback fail closed.
It also includes profile-store held-handle writes, root-only path admission,
backup/quarantine and diagnostic file repairs, bounded no-follow reads, held-handle
pointer publication, retained-pointer recovery reporting and the HTTPS acquisition
foundation. Acquisition cancellation and producer-failure tests include retained senders.
Payload verification-to-publication, concurrent transaction authority, installed
updating and acquisition UI/catalog integration remain unfinished engineering.
The current offline dependency notice scan covers 324 packages with zero missing-text
blockers; 29 notice tests and nine packaging guards pass, including actual notice
bundling. The build-05 unsigned setup compiled and its eight ZIP entries match
the staged files byte for byte; the updater verifies all seven declared payload
files. These are engineering checks, not
physical, legal compatibility or distribution acceptance.

**Subsequent review checkpoint (2026-10-19):** full workspace run 08 failed two
desktop failure-injection cases with Windows sharing error 32; directory admission
interfered with unrelated sibling renames. The repaired root-only guard passes
full run 09 with the original desktop fixtures restored. Its independent probe
rerun passed all 73 observations. The store now refuses oversized documents whose schema cannot
be established, preserving current and backup bytes. Diagnostic reads use bounded
no-follow handles, including rotated slots; all 13 diagnostic contract tests pass.
These changes are represented by build 05; no physical acceptance is transferred.
Later updater source now publishes the held directory into a held destination,
verifies retained file identities through pointer commit, and serializes the
pointer decision with an exclusive prepared transaction. Independent focused
checks pass 271 store/update tests and strict Clippy. These changes are not
represented by build 05 and still need a new full integration build. Concurrent
profile transactions now have a physical-directory writer lease acquired before
desktop profile reads and retained until process termination. Independent exclusion,
publication and abandoned-owner tests pass; this coordinates participating desktop
instances, not arbitrary external writers. Hardware controls and candidate execution
pass the current automated integration checks; the exact prompt archive independently passes 51 tooling
tests. Development comparisons and confirmation remain open.
The nondefault core evaluation feature independently passes 53 default-build
tests and 56 evaluation-build tests, with strict Clippy clean in both. It keeps
each task's wrapper and admission policy while composing exact archived body
bytes. The evaluator now shares one execution loop, records the selected executable
and immediate companion DLL hashes, and retains structured startup-failure evidence.
Comparative inference remains open.

**Current source verification (2026-10-20):** 901 workspace Rust tests pass,
17 fixture/native tests remain intentionally ignored, and all 171 frontend tests
pass. Strict workspace Clippy passes. Candidate evaluator tests also pass with
the nondefault evaluation feature (21 tests). The trusted backend/model catalog
passes seven public API tests; download/onboarding integration remains open.
These source checks do not transfer physical acceptance or build-05 artifact identity.
The real upstream CPU backend ZIP now extracts with all 51 files byte-identical
to the archive after repairing stored-block DEFLATE input advancement. Release
engine smokes with Ling pass CPU, CUDA and Auto through Ready and an admitted
spelling correction. Backend reports distinguish CPU 0/25 layers / Flash off
from CUDA and Auto 12/25 layers / Flash on. This is local engineering evidence,
not model quality, native UI acceptance or a packaged/signable release claim.
Build-05 setup (packaging run 06): 5,572,952 bytes, SHA-256
`4F7898A63CA4659083F8F3F9AA37C771218E815ABC44D2A2D407DE86F7F2A72D`,
Authenticode `NotSigned`. No product installer was executed.
Inno Setup was installed with owner approval on 2026-10-19; the current installer
script compiled successfully using both build 02 and build 03. The earlier build-03
unsigned setup was 5,417,550 bytes, SHA-256
`9d7d5f5b26dcde7a04430729aa08f7e40799ffaa908e01cad3c1afbf397d44ac`.
Product install,
uninstall, clean-machine and signing qualification remain open.

**Previous follow-up review build:** `target/release/stet-v2-desktop.exe`, 14,852,608 bytes,
SHA-256 `077B683EFC10645103C78A4483662DDB354F74441106F18F975DE784C9BA2144`.
Root gates pass: **646 Rust tests passed / 7 intentionally ignored**, 8 evaluator
tests, 147 frontend tests, strict Clippy/check/fmt/release build, six packaging
guards and six offline evidence guards. See the review for helper hashes and
exact limits. This build has no transferred native/pixel acceptance. The isolated
clipboard probe compiled but was denied private-station creation before any
clipboard access; its behavior remains unexecuted.

The follow-up fixes additional handler/state/import/update/native defects and
completes Keep all original plus eligible contextual term protection. See the
[follow-up receipt](evidence/rewrite-review-2026-10-18.md#follow-up-review-after-fee5f0f).
Other engineering and physical acceptance gates remain open.

2026-10-18 Release correction: the prototype top tab strip is gone (contract §12 already excluded it; §14 G18
rules the removal), each secondary view — History, Settings, Chat, About — closes back to Review from its title
row, the tray is rebuilt to contract §7 with live state and rebuild-on-change, and the model pickers write through
dedicated single-path setters. Host review closed the remaining honesty gaps: Copy-last/Undo busy gates, a wrong
recent-model index, tray clicks that could refuse silently while the window was hidden, unminimize, a tray that
failed to build while claiming it had, and the header that now says "model not loaded". The inspector's first
pass added two more: the Welcome sample renders through the approved inline red/green diff wrapper
(`web/views/welcome.mjs:21`; guard `web/tests/structural.test.mjs:123`) and Settings · Models disables Load /
Unload / Restart backend with a state-matched reason (`web/app.js:767`, `web/tests/settings.test.mjs:12`).
Lead re-verification then caught two more on the interim build: a mount-time render exception (control-key mapping)
left About/Chat/Welcome empty, and the Tauri capability silently refused `stet://navigate`/`stet://notice`, so
tray navigation and host notices never reached the webview. Both are fixed — the final build renders every mount
with no runtime exceptions, and the navigate event was exercised end-to-end (`review`→`history`).
Per-change file:line citations and the non-claims are in [the report's §12](evidence/p6-product-surfaces-2026-10-17.md#12-addendum--2026-10-18-release-correction).

**Historical captured build identity: `target/release/stet-v2-desktop.exe`, 14,659,584 bytes,
SHA-256 `F07C73A7851050D42DAF1D82C062CEBD82F55766E1CC1FC15B057EA18FE92843`, built 2026-10-18 01:16:57.** That hash
identifies the captured artifact and nothing else, because a rebuild produces different bytes — Tauri re-embeds a
Windows resource on every link (`crates/stet-desktop/build.rs:2`), recorded as release hygiene in [TODO](TODO.md).
Evidence on that exact artifact: 21 product-view images (`.runtime/verify/views/manifest.json`, one
`exe_sha256`, tall/min labelled verification-only) and the native tray set (`.runtime/verify/tray/tray-menu.json`
+ 5 images); both sets share that hash and `audit-evidence-set.ps1 -RequireTray` returns pass / 0 warnings. Both
are local-only, gitignored rendered evidence. The independent design grade for this artifact: **passes for the
surfaces shown**; no blockers or should-fix remain, and the cosmetic/owner-physical residuals are listed in the
[report's §12.6](evidence/p6-product-surfaces-2026-10-17.md#126-owner-checklist).

**Root gates on the final tree** (re-run 2026-10-18 after the last change; the release binary was not rebuilt
afterwards, hash unchanged): `cargo fmt --all -- --check` 0; `cargo test --workspace --locked` **567 passed, 0
failed, 7 intentionally ignored**; `cargo clippy --workspace --all-targets --locked -- -D warnings` 0;
`cargo build --release --workspace --locked` 0; frontend `node crates/stet-desktop/web/tests/run.mjs` **128
pass, 0 fail** — the four tests added for this correction are the inline-diff model, the diff-wrapper structural
guard, the model-control states and the action-key map. Package 9 stays honest: nine `[ok]` packaging guards,
`[blocked] ISCC.exe absent`, nothing signed, no clean-machine run.

**Historical next step, superseded by the comprehensive review above:** the owner runs [OWNER-VERIFICATION](OWNER-VERIFICATION.md) — 101 checks with
steps and the observation that means pass, nothing claimed as passed — on the exact captured binary: hash it
first, and do not rebuild it afterwards (a rebuild changes the hash). The two product decisions still open are
Notes-from-prose (correction-only vs a generation mode) and whether silent mode's clipboard notice is enough
without an OS toast.

2026-10-17 (build since superseded) Product surfaces, Package 6 (and the wiring that makes the earlier mechanics visible): the app
is no longer the single-screen shell. It now has nav Review · History · Settings · Chat · About, six
settings destinations, first-run Welcome, a real Review with strength/template selection and honest
disabled reasons, History with consent + read-only detail, Chat with a provably no-native-authority
seam, About & Diagnostics with the V1 import flow (since removed 2026-10-24) and unsigned update staging, tray actions (incl.
Models ▸ Recents), table-driven hotkeys with conflict reporting, and an implemented silent mode
(verified result copied once with a notice; nothing replaced; no undo authority). Custom strengths/
templates, additional instructions and per-run sampling now actually run — through the same
protection/reconstruction path, with sampling validated and never clamped. Owner-visible state was
fixed from independent screenshot review: Notes-from-prose is visibly disabled with its reason on the
surface, the disabled Replace no longer looks armed and states why, Settings scrolls at 760×560,
Review fits at the 620×480 minimum with the binding-key footer visible at both sizes, and the idle state is named once, and Settings·About is populated (it had rendered empty).

**Superseded:** that build's byte identity, its 554-passed / 122-pass gate figures and its independent pixel
grade are recorded in the [report's §11](evidence/p6-product-surfaces-2026-10-17.md#11-addendum--final-build-and-final-evidence-2026-10-17-2305).
The grade does not transfer to the 2026-10-18 build; the residual list it produced is TODO §"Open
owner-visible defects".

2026-10-17 Non-blocking backlog push, Packages 4–9: all 12 Host board cards are closed. A new
`stet-store` boundary now writes versioned, atomic, recoverable documents with typed failures and
opt-in history/bounded diagnostics (54 tests); a new `stet-import` crate implemented the read-only V1
profile importer (16 tests over an 11-case synthesized corpus) on top of the V1 key-mapping audit that
verified `MIGRATION-MAP` against V1 `c220ed6d` (94/94 defaults mapped, six rule-level staleness
findings corrected append-only) — **retired 2026-10-24, no import path ships**; a new `stet-update` crate implements stage→verify→switch, never-delete
rollback and adversarial archive extraction (105 tests); protection coverage in `stet-core` closed four
measured editable-through defects; native Package 4 coverage added gates G7–G8 (144 native + 18
orchestration + 52 UIA tests); the engine closed lifecycle/finish-reason/SSE completeness and added
measured sequential chunking (33 + 12 tests); and Package 8's development screen is frozen (48 cases,
corpus `3be6b65f…`, manifest `abdd6d33…`, runner `73f91dcd…`) with **no model run, no winner and no
default declared**. Root gates pass: `cargo fmt --all -- --check`, `cargo check --workspace
--all-targets --locked`, `cargo test --workspace --locked` (**484 passed, 0 failed, 7 intentionally
ignored**), `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo build --release
--workspace --locked`. The owner-physical gates in [TODO](TODO.md) §"Owner testing — needs your hands"
are untouched and unclaimed; the closed cards were automated coverage, storage/import/packaging
mechanics and an evaluation freeze only. Details: [dated report](evidence/p4-p9-backlog-2026-10-17.md).

2026-10-15 Review repairs: the eight findings after `84c8a23` are repaired in source. Undo now binds the verified post-replacement document and actual UTF-16 range, re-reads it, uses a digest/runtime-ID-bound `select_range` request, then follows the normal single-attempt replacement path without a second focus restore; expiry is checked again at paste admission, its grant is consumed once and expiry is reflected in the UI. Core admission and clipboard delivery share CR/LF/CRLF normalization and preserve ordered separator runs. Diagnostic text is off on every launch, enabled only by the visible session checkbox, bounded to three 2 MiB files, and stops visibly when full without deleting records. DIB validation covers actual pixel/palette/mask/profile extents and top-down RGB; HDROP parses its double terminator without invented BOOL/coordinate restrictions. Replay again resolves against the desktop writer's workspace root.

The foreground environment override is removed. Explicit dev-only `test-support` fixtures supply per-session OS observations and cannot inject input; ordinary release builds always use real Win32 getters. G1 begins with a successful capture before target loss/reuse, G2 requires the password/elevated reason, and G3 reaches real child pipe failures and the three-restart circuit breaker. G6 drives undo with a different-length Unicode correction through selection and revalidation to the disabled injection boundary. G4/G5 now have actual live same-text re-copy and text/DIB/HDROP snapshot/publish/restore tests. See the new dated section in [journey evidence](evidence/p3-journey-2026-10-03.md#review-repairs-2026-10-15) for checks, artifact identity and the clipboard-fixture incident. Deterministic fixture checks do not establish physical browser/IME/mixed-DPI acceptance.

Evidence corrections: the earlier N1 "verification floor" change merely named the existing 1,000 ms budget, which already began after settlement; it fixed no demonstrated timing bug. The earlier replay-path diagnosis was also wrong: `<workspace>/crates/stet-engine/../../` already reaches the workspace root. The G1–G5 completion claims below are historical and superseded by this review. Phase 3 remains unaccepted pending its actual owner observations.

Final repair verification: **249 workspace tests passed, 0 failed, 4 intentionally ignored**; the replay example's path regression also passed separately. The two explicit live clipboard tests passed with the freshly built release clipboard helper (same-text re-copy plus text/DIB/HDROP exact supported-format restoration). Rustfmt, strict workspace/all-target Clippy, JavaScript syntax and diff whitespace checks passed. All three production executables compiled in Windows release mode using normal features. The repaired candidate is `.runtime/review-2026-10-15/candidate/stet-v2-desktop.exe`, **12,744,704 bytes**, SHA-256 `1677B4726C6CAA581BC2A74D37F9281768D5965A86B4D7B34E2160E5E2B44F50`, with the matching helpers beside it. Normal desktop dependencies do not enable `test-support`; none of the three candidate executables contains the removed foreground-override name. The previous executable remains byte-identical; no app process was terminated by this repair.

## Prior checkpoints (historical; the corrections above govern)

2026-10-14 Owner work consolidated into one list, and the rebuild decision surfaced: every open physical gate (Phase 3 browser postconditions and hardening verification plus the Phase 4 hardware-observed items) is gathered in one **Owner testing — needs your hands** section of [TODO](TODO.md), so the next session is a single batch instead of items scattered across three sections. The section opens with a rebuild note the docs had been quietly sitting on: `crates/stet-native/src/transaction.rs` now routes `GetForegroundWindow` through the env-overridable seam, so the on-disk `stet-v2-desktop.exe` (12,718,080 bytes, `694BC54C…3A5E58C3`, mtime 2026-10-13 11:32) is still byte-identical to the record the last admitted correction names, but a rebuild will produce different bytes. Owner can either test the existing artifact now (keeps Phase 3 observations comparable) or rebuild and test both lists together, stamping the new identity on the STATUS build line. Two further owner-test gaps were made explicit: a correction whose **model edit is visible** is still missing (the admitted run returned its input unchanged, so "it ran" is not "it corrected"), and a real `CF_DIB`/`CF_HDROP` clipboard round-trip has **no evidence at all** — the P2 trials only ever exercised plain text/locale.

2026-10-14 Physical Phase 4 gates now have an automated driver in a new `crates/stet-native-tests` integration crate (batches G1–G5 in [TODO](TODO.md)) that imports the real `stet-native` and drives its `capture`/`replace` path against a test-only sidecar stand-in plus a foreground seam (`STET_TEST_FOREGROUND_HWND`, unset in production). This was necessary because `spikes/p0-native` cannot exercise production: it owns parallel copies of `clip`/`state`/`token` and imports nothing from `stet-native`, and its fake-target speaks `set-text`/`select` while production needs `capture`/`read_range`/`ping` (zero overlap). G1 lost/reused target → `refused(target_lost)`, original retained; G2 password/elevated → refused before injection, no input, clipboard untouched; G3 sidecar crash/hang → never `verified`, hung broker refuses within budget (the stand-in reproduces `--hang`/`--slow` with `hang`/`crash_after_ping` ops because the real `stet-uia` rejects those flags with `exit(2)`); G4 same-text re-copy bumps the sequence and wins; G5 clipboard restore is authorized. G1–G3 run by default; G4–G5 are `#[ignore]`d behind `STET_GATE_CLIPBOARD=1` (they mutate the desktop clipboard). All 9 pass. Two deliberate, zero-shipping-impact API additions to `stet-native`: a crate-private `seam` module (sealed from `pub` after review, since nothing external calls it) and `NativeSession::start_with_config`, plus re-exports of `SidecarConfig`/`SidecarClient` and the clipboard decision surface. No shipping artifact rebuilt (`stet-v2-desktop.exe` unchanged, 12,718,080 bytes). The stand-in reproduces fault *conditions*; it does not prove user-facing behavior on real windows, which remains the owner's hardware observation.

2026-10-14 Phase 4 code-complete slice, batched so each batch is independently testable (batches N1–N3 in [TODO](TODO.md), automated only — no owner observation, no shipping artifact rebuilt): (1) the post-injection verification budget is floored at `READBACK_MIN_BUDGET_MS` because the read-back deadline was hardcoded to 1,000 ms while a legitimate clipboard settle may occupy up to `MAX_PASTE_MS` of 8,000 ms, so any slow-but-successful delivery reported `uncertain(verify_unavailable)` instead of `verified` and never minted its undo token; (2) `CF_DIB`/`CF_DIBV5`/`CF_HDROP` are validated as their own structures (`is_valid_dib`, `is_valid_hdrop`) rather than duplicated on §7's forbidden assumption that an arbitrary handle is bytes — a malformed payload now refuses as `malformed_representation` before the clipboard is touched, instead of being preserved and later re-issued as if it were the user's clipboard (the P2 trials snapshotted only plain text/locale, so this path had never been exercised); (3) the helper request-validation and reply paths gained containment tests. 134 native-crate tests pass. No physical Phase 4 gate was closed: the lost/recreated-target, password/elevated-target, crash, same-text-copy-attribution and live DIB/HDROP exits remain owner-observed items, listed separately in TODO.

2026-10-14 Replay loop exercised for real, and its default log path corrected: the documented `cargo run -p stet-v2-engine --example replay-refusal -- <server> <model> [index]` had never actually been run, and it failed with `no record ... carries an 'original'` because the default log path was built from `CARGO_MANIFEST_DIR`, which resolves inside `crates/stet-engine/../../` — i.e. the crate directory, not the workspace root. The live log is gitignored at `.runtime/`, so a fresh checkout would always have failed this way; every documented invocation needed a redundant `STET_REPLAY_LOG` override. The default is now resolved from the current directory and the empty/missing-log message names the resolved path and the real cause (example-only change; the shipping `stet-v2-desktop.exe` was not rebuilt and stays byte-identical to the owner's record at 12,718,080 bytes, mtime 2026-10-13 11:32). Re-verified against the owner's record: running the documented command from the workspace root loads the log, rebuilds the protection document from the recorded `original`, and reproduces the owner's last admitted multiline attempt (`ts 1791895197`, 510-byte original, 2 breaks) exactly — `masked 510 chars, original 510 chars`, `recorded user message == this replay's user message`, `ADMITTED; breaks 2 -> 2`. Build currency confirmed independently: the running `target/release/stet-v2-desktop.exe` is 12,718,080 bytes, matching the `exe_bytes` stamped on the owner's newest admitted record, so the artifact under test is not superseded. 228 workspace tests, fmt, strict workspace/all-target Clippy and the replay example release all pass. The physical owner gates (ordinary-browser Replace/Copy postcondition, minimum-size reachability) remain the only open Phase 3 items; no code gate was closed by this run.

2026-10-13 Refusal replay loop, and the stale-build finding behind the third report (code-complete): the owner's newest refusal (`corrections.jsonl` ts `1791875694`) came from the binary started 00:57 and superseded at 01:05, not from the build carrying the whitespace fix — the record named no build, so a stale failure read as a fresh one, which is exactly what made the fix look ineffective. `log_run` now stamps every line with the running `build` (executable bytes and mtime) and the untruncated `original`, and `cargo run -p stet-v2-engine --example replay-refusal -- <server> <model> [index]` replays any recorded attempt offline: it rebuilds the protection document from the record, prints the marker-to-atom map plus whether this build reproduces the recorded masking, runs the live model and exits `0` admitted / `1` refused (`STET_REPLAY_LOG` reads an archived record file instead of the live log; the candidate grid used for this run is `.runtime/p3-desktop/replay/tail-candidates.jsonl`). Replaying the owner's prose with each candidate tail against the saved Ling artifact: `" \n"`, `"\n "`, `"\n"`, `"  \n"`, `" \r\n"`, `"\t\n"` and a content atom all admit with the break count preserved — while the same loop against the pre-fix masking rule refuses `" \n"` with `Protection(MarkerMismatch)` and a `raw_output` byte-identical to the owner's recorded reply, so the masking rule, not the model, produced that refusal. The owner's next run then admitted on that build: record ts `1791895197` names `build` {exe_bytes 12718080, exe_modified 1791876746} (this artifact), its masked prompt holds **zero** markers, there is no `admission_error`, and the tail was restored from the original — the atom was a lone trailing space, not a space plus a break. The loop reproduces that record's user message byte-for-byte and admits it again. Correction quality on that run: the model returned the selection unchanged (`let's you tailor` left as written), so the pipeline no longer refuses but thi... (line truncated to 2000 chars)

2026-10-12 Multiline refusal, second cause removed (owner re-test, code-complete): making breaks literal fixed the break-only markers, but a span holding nothing *but* whitespace still became a marker — the owner's selection ended with a space before the break (or a break before a space) — and the model drops such markers, which the correction log shows directly in its `raw_output`. Whitespace-only spans are no longer masked at all (nothing in them to protect; the whitespace and breaks stay literal in the prompt), and admission now restores the original's **whole trailing whitespace run** rather than only a break run, because a chat template trims trailing whitespace from the reply wholesale (measured: a `"\n "` tail came back with neither the break nor the space). Through the real engine against the saved Ling artifact, `" \n"`, `"\n "`, `"  \n"`, `"\n"`, `"\n\n"` and CRLF tails all admit with the applied break count equal to the original's, and a reply that merges, splits or adds tail breaks is still refused with the original retained.

2026-10-12 Multiline correction fixed at its root cause (owner-reported `MarkerMismatch`, code-complete): line breaks were masked into the same `__STET_n_m__` tokens used for protected atoms, so the model deleted the break token and every selection spanning a line break was refused — the earlier "model capability" reading was wrong. Measured through the real engine against the saved Ling artifact, the model keeps the text's own line breaks when they are passed through literally: LF, CRLF, blank-line and three-line cases all return the exact break count, and only the trailing break run is trimmed by the chat template, which is restored from the original's known bytes rather than guessed. Breaks are now literal in the prompt (`LITERALS` no longer matches `\r?\n`, and break-only spans from the Markdown gap set are dropped), `reconstruct` verifies the applied break count exactly instead of trusting a token, and the syntax fingerprint compares syntax tokens rather than spacing so a model that spaces around a marker is not reported as a structure change. The owner's exact rejected two-paragraph selection now admits end to end through `OwnedBackend`, as do a three-line selection, a selection mixing a URL atom with a blank line and a code span, and a CRLF source; a model that merges, splits or adds breaks is still refused with the original retained and the backend Ready. The second cause — whitespace-only spans at the selection tail — surfaced on the owner's re-test and was removed the same day (see the entry above).

2026-10-12 Phase 3 hardening (code-complete, pre-physical-test): the scout defect list D1–D12 was fixed. F10 cancel no longer falls through to "Unknown operation" (the worker now settles it explicitly after the enqueue-time token cancellation). Explicit Copy reuses the native publisher's preallocate/rollback discipline (`stet_v2_native::copy_to_clipboard`), so a failed copy can no longer destroy the user's clipboard; the unused `clipboard-win` dependency was removed. `proof_view` bumps `revision` only when the proof segments actually changed, so a failed edit or a settled delivery no longer spuriously rejects a legitimate pending request as "The proof changed" (`correct()`'s deliberate stream-reset bump is retained). §8 undo is now real end to end: verified-only `mint_undo` + single-use 5-minute `UndoToken` (native), an `undo` action/worker arm with its own authorized native transaction, `undoAvailable`/`undoCopyOriginal` view keys, and an Undo replacement button shown only while the token is live; every undo refusal surfaces Copy original as the recovery path. The UIA broker's `hang` no longer answers; `decide_wait` returns `TimedOut` for unanswered/zero budget; the `CaptureMethod::ClipboardCapture` policy layer and the `decide_verification` document decision landed with pure refusal tests; one clipboard-verdict vocabulary now serves every Delivery site; the read-back's inert duplicate growth bound and the dead `newline_penalty_units` were deleted (the decision is `paste_text_matches` alone); the shadowed `:root` CSS palette was deduplicated. Automated gates: 221 workspace tests (13 desktop including two new regressions: undo token/revision gating and revision stability), fmt, strict workspace/all-target Clippy and workspace release all pass. Physical owner testing (ordinary browser, undo after a verified Replace, cancel messaging) is the remaining Phase 3 acceptance work.

2026-10-12 Multiline admission diagnosis (diagnosis-only, owner-reported `MarkerMismatch`): the production engine path was re-run against the saved Ling artifact. A single-line selection admitted; LF, CRLF and two-break selections each returned prose with the break marker deleted (e.g. `I received the package yesterday. It was supposed to arrive on Monday.`) and were refused `Protection(MarkerMismatch)` with the original retained and the backend still Ready. Raw per-case evidence: `.runtime/p3-desktop/marker-probe*/`. The same boundary-marker deletion reproduced on `Qwen3.8-4B-Q4_K_M` and `Qwen3.8-2B-Q8_0` (2B also abandoned mid-sentence markers); `gemma-4-E2B` and `MiniCPM5-2B` are refused at load by the exact template-identity gate. A strengthened system-prompt clause was tested against the real server and changed nothing; five alternative marker shapes showed token-string-flaky survival (`{{STET_0_0}}` deleted as a single break while `{{STET_7_0}}` and the three-marker form survived), so no prompt or marker-representation change was kept — the shipped prompt and `__STET_{nonce}_{id}__` format are byte-identical to the reviewed state. Boundary-marker retention tracks model capability, not an app defect: recorded control evidence has `Swift-Qwen3.8-27B-Q5_K_M` preserving the same separators. Single-line corrections with the saved Ling model work today. The multiline failure this exposed was not model capability alone: the break masking was the root cause, and it was fixed later the same day (see the line-break entry above).

2026-10-12 Window fit on smaller screens (code-complete): the main window is now clamped to the opening monitor's work area, re-asserts the configured logical size (so the page's CSS viewport matches configuration on scaled displays) and centers; the compact-height layout lets the review shrink instead of pushing the action row, status and footer below the fold. An independent review found the clamp ignored window decorations, so the measured decorated frame is now deducted before clamping (keeping the *outer* window inside the work area) with a regression test. Measured headless at 620x480/760x560/1000x700 with no overflow, clipping or overlap, plus a centered real-app launch recorded at `.runtime/p3-desktop/uifix-app-after.png`; desktop tests are 18 including five window-size cases. The exact trigger of the owner's 1.5x-scale capture was not reproduced, so the fix repairs the class (size re-assert + work-area clamp) rather than that one capture.

Previous development build, before the review repairs: `target/release/stet-v2-desktop.exe`, 12,718,080 bytes, SHA-256 `694BC54C04DC43C7B49F7CE5DD12C02B28F4BF74ADC718F60D6EB8153A5E58C3`, with both required helpers beside it; helper hashes are unchanged. It makes every correction record name its own `build` (executable bytes and mtime) and carry the untruncated `original`, so any recorded refusal replays offline through `cargo run -p stet-v2-engine --example replay-refusal`, on top of the whitespace-span fix and trailing-whitespace-tail restore, the literal line-break pass-through with exact break-count admission, the one-press cold F9 (load, then the capture that press asked for), the window work-area clamp with the decorated frame allowed for, centering, the compact-height layout fix, the clarified protected-marker refusal message and correction-attempt logging to `.runtime/p3-desktop/corrections.jsonl`; current automated gates are 228 workspace tests (19 desktop) with formatting, strict workspace/all-target Clippy and workspace release passing, and a launch smoke measured a 760×560 client inside a 776×599 outer window centered at (892,400) on this 100% 1440p monitor. It retains the compact dimensions and repairs unchanged-poll text-node replacement (selection flicker). Verified Replace hides the window; the next fresh F9 capture may supersede that verified review, retaining recovery text until fresh capture succeeds. Other retained reviews still require explicit Discard. The selected settings remain the owner's Ling artifact. Eleven affected desktop tests, frontend node-retention regression, formatting, strict affected Clippy and release passed; Final-artifact native checks passed verified replacement/window hiding, a visibly distinct next F9 correction without Discard, and a status highlight retained across 1.1 seconds of polling; root inspected the selection screenshots. Final minimum-size reachability also passed through the native titlebar Size menu; exact bro... (line truncated to 2000 chars)

Latest owner report: the multiline selection that used to refuse now corrects (record ts `1791895197`, admitted, no refusal); ordinary browser Replace worked once; Copy worked. No exact Delivery/Clipboard line or minimum-size reachability result was supplied, so those observations do not close every browser/minimum gate. Owner also reported multiline MarkerMismatch and selection flicker. Production-engine reproduction with the saved Ling model accepted single-line text but dropped the protected marker for LF, CRLF and blank-line cases, emitting joined sentences; all three were refused with the backend still Ready. Swift's matching three cases preserved exact separators and corrected both typos. This is bounded compatibility evidence, not a quality/default winner. Raw synthetic evidence lives in `evidence/p3-owner-report-2026-10-10/{ling-baseline,swift-control}/`. No marker safeguards, prompt or saved model were changed. The approved split-baseline icon is now configured as `icons/stet.ico` (seven sizes, 16–256 px). The icon-only workspace release passed; root inspected the running native titlebar and header screenshot. Prior functional checks remain tied to 98CB079F; correction code, prompt and native delivery policy are unchanged. Stet was left Ready with no review. The multiline part of this report was superseded the same day: the break masking, not the model, was the cause (see the two line-break entries above).

The selective V1 audit and ports are implemented: preserve typed reconstruction rejection, retain a healthy backend after admission/context refusal, retain the original and show explicit recovery without admitting rejected output. V1's Full Correction body was already embedded unchanged. Hidden fallback paste routes, partial-success assembly, phrase/ratio guards and fuzzy marker repair were excluded. [Reuse decisions](REUSE-STRATEGY.md#selective-v1-behavior-port-2026-10-09) and [port evidence](evidence/p3-journey-2026-10-03.md#selective-v1-behavior-port-and-real-control-run-2026-10-09).

Current recorded automated gates: formatting, workspace/all-target check, **226 workspace tests** (two intentionally ignored fixtures), strict workspace/all-target Clippy and affected desktop release passed. The first full-workspace release relink hit the running Windows executable lock; after ordinary closure of the owned app, the retry passed. Package-only release 535D54E4 and final workspace release 98CB079F are separately identified; helpers are unchanged. The frontend node-retention regression passed; prior 18 Enter, 10 click and 10 UI-state checks remain identified as earlier evidence. Earlier independent GPT-6.1 reviews found no concrete regression. Code-level checks alone are not physical acceptance.

Fresh-backend diagnostics reproduced the long repetitive input failing with `finish_reason: length`: Ling generated 2,314 characters from a 960-character source before exhausting its 482-token reservation. The decoder now reports `Admission(IncompleteOutput)` and keeps a healthy backend Ready; it never admits the unfinished result. A real fresh short job then succeeded on the same backend. Rerun also marks the model Ready immediately after successful reload, rather than displaying Loading throughout correction. No token budget, prompt, parser fallback or native delivery policy changed. [Diagnosis and fixed candidate](evidence/p3-journey-2026-10-03.md#resumed-desktop-qualification-2026-10-10).

The real eight-case runs use two different template hashes. Ling completed six reconstructions; Notes/XML omitted required markers and Dictation retained abandoned values. Swift completed all eight reconstructions with exact structure and no critical error in root's inspection of the crafted outputs. This demonstrates the early integration smoke, not a quality/default winner; blind comparative qualification belongs to Package 8, and Ling's affected task/model failures remain explicit. Swift's 11–39 s generation is not clean latency acceptance. No prompt, marker or saved-model change was made. Real Qwen context refusal then smaller-job recovery also passed on the same backend/model epoch. [Engine/recovery evidence](evidence/p3-journey-2026-10-03.md#real-overflow-recovery-and-current-phase-3-audit-2026-10-09).

On 2026-10-10 the updated `@oai/sky` Windows runtime became callable. Saved Ling reached Ready in 16 seconds. The earlier `0095EC79…` build passed owned Notepad Replace, edited-proof Enter, Edit/Save/Escape, exact Copy into a separate tab and Electron textarea Replace. Each replacement changed the intended source and reported `Delivery: verified · Clipboard: restored`. Root inspected the final source screenshots. Notepad automation accessibility retained stale typo text after actual delivery; foreground visual evidence superseded the initial failure interpretation. Independent prior-text clipboard restoration passed in the subsequent check below. The native helpers/frontend are unchanged in the new candidate; final live recovery/shell checks are running. [Current desktop evidence](evidence/p3-journey-2026-10-03.md#resumed-desktop-qualification-2026-10-10).

Computer Use stopped the browser-test turn before navigation/input because it could not confidently determine Edge's current URL for policy enforcement. Browser interaction remains blocked. A later continuation used the same guarded runtime for independent owned Stet/Notepad checks without resetting the guard or touching a browser; native state/actions were permitted. One fresh Replace on the earlier candidate verified the corrected source, and an independent paste into a new owned tab recovered exactly the seeded prior clipboard text `CLIPBOARD SENTINEL 20261010`. Root inspected that pasted sentinel. Other formats remain unverified.

Stale-source refusal passed: changing the captured source before Replace yielded `Delivery: refused(stale_original) · Clipboard: untouched`, and the changed source remained intact. Discard followed by fresh capture/correction/one Replace also passed; root inspected the foreground source `I received the package.`. Setup API errors and an F9 sent to Stet produced no replacement and are preserved as automation mistakes, not product failures.

Generation and loading cancellation passed on the earlier candidate with original retained and no proof. BFFE504D cold-F9/reselect and Ready-state rerun passed. Current compact candidate also passed one Notepad replacement (`verified/restored`), exact Arabic/emoji/combining-accent Edit/Save/Copy, a real 2,399-character completed review, scrolling and exact pointer-selected partial copy. Active cancellation retained the exact entire original and removed proof; actual reload/rerun completed Ready with full proof. The intermediate Ready-during-generation phase on that reload was not sampled. Root directly inspected results; stale accessibility and caller mistakes remain separate. Exact ordinary-browser postconditions remain open; final-artifact minimum-size reachability passed. Tauri is still a candidate. [Current evidence](evidence/p3-journey-2026-10-03.md#resumed-desktop-qualification-2026-10-10).

Owner mixed-DPI evidence identifies the external 1440p monitor at 100% and laptop 1440p display at 150%; movement/scaling worked as reported. The compact refinement (760 × 560 default, 620 × 480 minimum) passed affected checks and default-size visual inspection. Automated resizing was ineffective; an Alt+Space sizing attempt opened Gemini, so that route stopped without input to Gemini. A later native titlebar icon → Size menu route succeeded: 622 × 512 screenshot pixels, consistent with the configured 620 × 480 client plus chrome. Luna observed a fresh proof with enabled Copy/Replace, visible Rerun/Discard/status, and an Edit dialog with Cancel/Save without scrolling; canceled unchanged and discarded. Proof/dialog screenshots were not persisted; the final idle screenshot was saved and root inspected it. Japanese composing Enter/Escape and explicit Save/Copy passed on BFFE504D. English/direct mode restoration was not verified. The final Luna handoff discarded the synthetic review; Stet is Ready for a fresh capture, with Copy/Replace disabled until completion. Latest owner routing assigns computer use/trivial tasks to Luna; diagnosis/acceptance remains with root.

Next: obtain exact ordinary-browser source/clipboard postconditions. Minimum-size reachability and changed-lifecycle/highlight qualification are closed at their demonstrated scope. Browser automation previously stopped at the Computer Use URL-policy check. Preserve exact Delivery/Clipboard and source postconditions; do not infer a native bug from stale automation text. Phase 3 remains incomplete: the saved Ling model now corrects multiline selections (see the line-break entry), and the open gates are the owner's physical browser/minimum checks on this build plus the F9 one-press load-then-correct path.

Historical timeout, probe receipt, earlier build and shell findings remain in the [journey report](evidence/p3-journey-2026-10-03.md), [foundation report](evidence/p3-foundation-2026-10-03.md), [shell proof](../spikes/p3-shell/README.md) and [P2 checkpoint](P2-CORRECTNESS-CHECKPOINT.md). The Handy-derived native transaction and library reuse are retained; practical P2 closure did not relabel uncertain receipt/unsupported formats as passes. [TODO](TODO.md) owns open tasks; [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md) retains the full execution scope.
