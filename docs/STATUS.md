# Stet status

## 2026-12-19 - Stet 2.0.0 reviewed, packaged and tagged

Full workspace verification passed before the release commit: 1,238 Rust tests (0 failed, 20 ignored, 57 suites), 290 web tests, 52 evaluation tests, 9 packaging-guard cases, clean `cargo fmt`, and clean `cargo clippy --workspace --all-targets -D warnings`. The pending V2 fixes, the new OSD treatment, the README media pass, and the Windows test-fixture path normalization were committed as `13606d9`; `origin/main` was then reconciled with a merge commit (`95044fc`) using the V2 tree, so the remote history is no longer diverged. This supersedes the 2026-12-10 note that reconciliation and uncommitted changes blocked a v2.0.0 tag.

The OSD now matches the app chrome: `stet-lockup.svg`, regular-weight Segoe UI, a flat 7 px square lamp, no left-edge accent stripe, no glassy gradient, and no halo/glow. The card hugs its content (263.14 px measured for "Corrected text copied.") instead of stretching to a fixed window; the window estimate is 298.7 px and still ellipsizes at the 720 px cap. The README now uses cursor-free artwork with current "Stet" branding and links the 37-second dark product film and the cream editorial cut. Fresh native captures from the current build are still missing; see the open list below.

Release artifacts: unsigned setup `stet-v2-2.0.0-x64-unsigned.exe` (6,005,783 bytes, SHA-256 `794b8f20803fa0838d25efc45415a00aecf56bbf361850b488828ae438146f84`) and updater archive `stet-v2-2.0.0.zip` (6,937,618 bytes, SHA-256 `d27d2c2a1f049c2cb1d5eddbaf3cabac987e770c76dcde015f7dad2548b2c7e7`). The staged local build is `build-95044fc-20261219T101455`; its desktop SHA-256 is `86bbd518ac206b08afb1b8ad927a9c27e30604a637d9b9ccb2f45cb5b726edb9`. The live instance (PID 28156/27472, llama PID 13912) was left running and untouched, so the private native smoke and real-editor pass remain open.

Still open: Authenticode signing, a clean-machine install/update/rollback/uninstall rehearsal, a private native smoke against this exact build, and fresh native screenshots/promo footage without the blue automation cursor. Full record: [release-2.0.0-2026-12-19](evidence/release-2.0.0-2026-12-19.md).

## 2026-12-10 - F10 silent-apply confirmed as shipped behaviour; docs aligned

The owner confirmed on 2026-12-10 that the F10 silent-mode fix is the intended shipped behaviour: a changed, admitted silent result is applied in place through the same guarded native replacement as Review's Replace (`crates/stet-desktop/src/main.rs` `silent_finish`, verified by read-back before success is reported); a replacement refused before any paste falls back to one clipboard copy and says so; an unverified paste asks the owner to check the editor; an unchanged result reports "No changes found." and touches neither document nor clipboard; silent mode never mints or keeps an Undo grant. This entry supersedes every earlier copy-only description of silent mode (including the 2026-12-03 entry's "not exercised against a real editor" caveat below, which it leaves as the dated record of that day's verification state). Documentation was aligned to this behaviour on 2026-12-10 (root README, DECISIONS, TODO, OWNER-VERIFICATION, UI-CONTRACT §17) and left uncommitted in the working tree for owner review; no build, test run, commit or release accompanied the doc alignment.

Still open (unchanged by this entry): the macOS decision (this tree is Windows 10/11 x64 only — see README "Models and hardware"), Authenticode signing for a public release (packaging currently produces unsigned artifacts), and reconciliation of the diverged `main` branch (ahead/behind origin) plus the uncommitted working-tree changes before any v2.0.0 tag or release.

## 2026-12-03 - Silent mode applies in place

Silent mode (F10) copied the corrected text to the clipboard, so it looked like nothing happened. A changed, admitted result is now applied in place through the same guarded native replacement as Review's Replace, and the on-screen card reports success only after read-back verification. A replacement refused before any paste falls back to one clipboard copy and says so; an unverified paste asks the owner to check the editor. Unchanged results still report “No changes found.” Silent mode never keeps an undo grant. The Shortcuts page text, the “Apply corrected text silently” label and `UI-CONTRACT.md` were updated.

Verification: `cargo clippy` clean, `cargo test --workspace --locked` 1,234 passed / 20 ignored, web suite 289 passed. Candidate `.runtime/candidate-target/release/stet-v2-desktop.exe` SHA-256 `8afb23264048ffe00946842df06b15b7bb1e85a3f9d96e14ed58afea47173244`; `private-desktop-smoke.ps1 -StatusOnly` passed. The live process (PID 9340) still runs the earlier build; the in-place apply was not exercised against a real editor.

## 2026-12-03 — Ling silent spelling fix & Proof Workbench OSD redesign

- **Live incident diagnosis (`%LOCALAPPDATA%\Stet\V2\logs\corrections.jsonl`, `Ling-3.0-tiny-UD-Q4_K_XL.gguf`)**:
  - Live `F10` (`mode: "silent"`, `task: "spelling"`) record `#254` (`19:27:59`, `3,470 ms`, `3` chunks) ran `Route::Spelling` (the 2-pass 24-word isolated bag-of-words protocol built for LFM3-1.7B). Without sentence context, Pass 1 fixed only `presentaion` -> `presentation` and echoed `"im":"im"`, skipping Pass 2 for contractions (`im`), fused/split words, and wrong-word keyboard typos (`or rubric or now?`, `advice me`), while `Full Correction` on the identical selection completed in `1,117 ms` (`1` chunk).
- **Pipeline & prompt fix (`crates/stet-engine/src/lfm3.rs`, `crates/stet-engine/src/context_tests.rs`)**:
  - Scoped `Route::Spelling` strictly to `TEMPLATE` (LFM3-1.7B) so `LING_TEMPLATE` (`Ling-3.0-tiny`) `Task::Spelling` routes through single-pass contextual `Route::Review(Some(Task::Spelling))` (`400`-byte chunks, `{"draft": ...}` -> `{"corrected": ...}`, `WireText` protection, streaming preview, and length/layout admission).
  - Added an explicit `Some(Task::Spelling)` prompt arm in `review_system` targeting misspellings, swapped/extra/missing letters, fused/split words, missing apostrophes in contractions (`dont` -> `don't`, `im` -> `I'm`, `cant` -> `can't`), and obvious wrong-word typos while keeping grammar, punctuation, fragments, regional spellings, and original language unchanged; added unit and `context_tests.rs` integration coverage (`ling_spelling_routes_to_contextual_review_while_lfm3_keeps_word_map`, `spelling_review_system_covers_typos_contractions_fused_words_and_preserves_grammar`, `ling_spelling_uses_single_pass_contextual_review_route`).
- **OSD redesign & centering (`crates/stet-desktop/web/osd.html`, `osd.css`, `src/osd.rs`, `tests/osd.rs`, `web/tests/osd.test.mjs`, `crates/stet-desktop/UI-CONTRACT.md`)**:
  - Aligned the OSD card with the Proof Workbench shell: `stet-mark.svg` lockup, monospace `STET` label, `1 px` rule divider, `7×7` square status `.lamp` with semantic tint halo and `2 px` left accent stripe, `"Segoe UI"` message typography, and a `40 px` framed card inside a `54 px` logical window (`4 px / 10 px / 10 px` transparent shadow gutter). Updated `MIN_WIDTH = 240.0`, `FIXED_CHROME_WIDTH = 148.0`, `ASCII_ADVANCE = 6.8`, `WIDE_ADVANCE = 12.5`, and OSD unit/DOM tests.
- **Verification (live `PID 9340` in `target/release` left running untouched)**:
  - `cargo fmt --all -- --check && cargo clippy --workspace --all-targets --locked -- -D warnings`: exit `0` (`0` warnings)
  - `cargo test --workspace --locked`: **1,232 passed, 0 failed, 20 ignored** across 57 suites
  - `cargo test -p stet-native-tests --locked -- --test-threads=1`: **37 passed, 0 failed, 2 ignored** across 12 suites
  - `node crates/stet-desktop/web/tests/run.mjs`: **289 passed, 0 failed, 0 skipped**
  - Headless Chromium OSD probe (`.runtime/osd-probe-2026-12-03.png`): `5/5` states (`loading`, `success`, `info`, `warning`, clipped `720×54`), `0` console/page errors, `stet-mark.svg` loaded, `40 px` card height, horizontal center delta `0.00–0.02 px` across unclipped states, vertical center delta `0 px` on all elements.
  - Isolated candidate release build (`.runtime/candidate-target/release/`): `stet-v2-desktop.exe` SHA-256 `70f4aacd867ba619980595b4893305a4df2b9bbf6798791fb89fcfc616d556f7`, `stet-v2-uia.exe` SHA-256 `f25956f745f82cd3b0277730f486594ba16bc5bfbf67d9c32dc6cdd94cd561cd`; `tools/verify/private-desktop-smoke.ps1 -StatusOnly`: **PASS** (`X` hid native window after non-activating reveal, evidence `%LOCALAPPDATA%\Temp\stet-native-smoke-d0dbf5c889d2448ea22e4722cf2acf90`).

## 2026-12-02 — Release rebuild, UIA 50004 fix, ModelRecovery smoke & workflow overhaul

- **Live deployment & incident triage (`%LOCALAPPDATA%\Stet\V2\logs`, commit `2742b66`)**:
  - **Incident root cause (prior `PID 8948` telemetry)**: Zero OS/WebView2 crashes occurred today (`panic.log` last recorded a `tao` line-371 shutdown panic on `2026-11-30`). At `13:02:15`–`13:02:46`, a `clipboard_capture` on a 604-character zero-newline email draft was cancelled/template-switched into `rerun`, stalling `28.0 s` (`ttff_ms: 26261`) and failing `admission_layout_mismatch`; four subsequent captures (`13:02:53`–`13:03:07`) failed in `~200 ms` with `capture_refused` (`reason: "ambiguous"`, `uia_control_type: 50004` `Edit`).
  - **Rebuilt & relaunched live `target/release` (`--start-in-tray`)**: `stet-v2-desktop.exe` (`PID 31936`, SHA-256 `597e4a0882246bfd159b6eb80a88e9e93141a0adfc966e8ba30280964e664b33`), `stet-v2-uia.exe` (`PID 6716`, SHA-256 `c6dbb7a3ccbfbe97f0527dc28c4b0aec040b70b90e36616817ed397becf3cc6b`), and `llama.exe` (`PID 35216`, registered active NVIDIA compute app in `nvidia-smi`, `Ling-3.0-tiny-UD-Q4_K_XL.gguf`, `hybrid`, `25/25` GPU layers, `3885 MiB` GPU / `1202 MiB` CPU, `live_gpu_active: 1`). `dist/current.json` remains pointed at `build-33e2e7c-20261127T153246` unless re-staged.
- **Fixes (`stet-uia`, `stet-native`, `stet-desktop`, verification scripts)**:
  - `crates/stet-uia/src/uia.rs`: Added `classify_em_getsel` so an `Edit` (`ValuePattern`) control whose native HWND leaves both `EM_GETSEL` sentinels untouched (`u32::MAX`) returns `Outcome::Unsupported` (`stage: "em_getsel_unsupported"`) to enter the guarded clipboard fallback instead of `Outcome::Ambiguous`, while preserving `ValueRange::Ambiguous` for partial/out-of-range bounds. Added `classify_text_pattern_mismatch` so `TextPattern` endpoint/document mismatches resolve unique single UTF-16 matches (`offsets_source: "unique_document_match"`), route unusable `DocumentRange` / zero-prefix collapsed patterns (`text_pattern_document_mismatch`, `text_pattern_endpoints_unusable`) to `Outcome::Unsupported`, and keep genuinely ambiguous repeated selections refused as `Outcome::Ambiguous`.
  - `crates/stet-native/src/transaction.rs`, `crates/stet-desktop/src/main.rs`, `crates/stet-desktop/src/runtime_events.rs`: Forwarded validated lowercase `[a-z0-9_]` (`<= 48` chars) `stage` codes from sidecar `diagnostic` through `require_selection` -> `parse_refusal` -> `record_capture_refusal` (`counts.stage_<stage>: 1` in `events.jsonl`) without exposing raw diagnostic fields in UI prose, and resolved a Rust `1.98.1` `clippy::redundant_guards` error in `main.rs`.
  - `tools/verify/private-desktop-smoke.ps1` & `tools/verify/triage-live.ps1`: Opened JSONL/log streams with `FileShare.ReadWrite | FileShare.Delete` via `StreamReader` instead of PowerShell `Get-Content` (which omits `FileShare.Delete`), preventing Windows `ERROR_SHARING_VIOLATION` collisions against `stet-store`'s `open_write_file` (`GENERIC_WRITE | DELETE`, `FILE_SHARE_READ`).
- **Verification**:
  - `cargo fmt --all -- --check`: exit `0`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`: exit `0` (`0` warnings)
  - `cargo test --workspace --locked`: **1,229 passed, 0 failed, 20 ignored** across 57 suites (after `.gitattributes` LF normalization, confirming byte-pinned `-text` fixtures untouched)
  - `node crates/stet-desktop/web/tests/run.mjs`: **288 passed, 0 failed, 0 skipped**
  - `tools/verify/private-desktop-smoke.ps1 -Executable target/release/stet-v2-desktop.exe -ModelRecovery` (`Ling-3.0-tiny-UD-Q4_K_XL.gguf`): exit `0` — initial NVIDIA compute backend `42584` -> `backend_failed` (`server_exited`) -> recovered backend `34144`, `X` hid the Win32 window after non-activating reveal, `events.jsonl` confirmed `build_identity` `597e4a0882246bfd159b6eb80a88e9e93141a0adfc966e8ba30280964e664b33`.
- **Agent workflow, docs & index overhaul**:
  - Tightened [AGENTS.md](../AGENTS.md), condensed [context.md](../context.md) with exact symbol/section line maps for large files, trimmed [STATUS.md](STATUS.md) while archiving 2026-10-18–2026-11-27 checkpoints verbatim to [STATUS-ARCHIVE-2026-11.md](STATUS-ARCHIVE-2026-11.md), and updated [DOCUMENT-MAP.md](DOCUMENT-MAP.md) & [SEMANTIC-INDEX.md](SEMANTIC-INDEX.md).
  - Added [tools/verify/triage-live.ps1](../tools/verify/triage-live.ps1), project skill [.agents/skills/stet-workflow/SKILL.md](../.agents/skills/stet-workflow/SKILL.md), pre-tool hook guard ([.agents/hooks.json](../.agents/hooks.json) + [.agents/scripts/pre-tool-guard.py](../.agents/scripts/pre-tool-guard.py)) for locked `target/release/` & `< 2,200 MiB` VRAM `-ModelRecovery` protection, `.cbmignore` noise exclusions, `.gitattributes` text EOL rules, and archived all 8 completed `.planning/` plans.

## 2026-12-01 — Silent correction

The live CUDA-backed desktop (`target/release`, PID 32704) took 5.4 seconds
for Spelling and 1.5 seconds for Full Correction on the same 181-character
selection. The profile assigned these tasks to F10 and Shift+F10 respectively.
Spelling now sends only independently flagged words for contextual confirmation.
On the same Ling model, a synthetic 173-character selection gave the same
corrected text with 145 completion tokens instead of 253.

The Windows release candidate in `.runtime/silent-release-9477e820/release`
passed the private native close smoke. Its desktop SHA-256 is
`f93d134105eed7edf2e1314c057d88937099f11a4fa306a006b0462dc398c0f6`.
The workspace passed 1,224 Rust tests with 20 ignored, 288 web tests and 13
exact Ling cases. The Chromium OSD probe measured centered short and clipped
messages. The candidate was built from the current working tree. The active
production process and `dist/current.json` still select earlier binaries.

## 2026-12-01 — End-to-end remediation & Wave 3 verification

**Release binary status**: The Wave 3 `target/release/stet-v2-desktop.exe` binary (SHA-256 `56417ee2eee50b306b68fd14c58eb16c4931cbfcf20fd3e20ee916ed33300fe3`, not yet staged into `dist/`) predates both the streaming flicker fix and the template-switch / cancel-keep-model fix; live user instance `PID 9428` currently holds `target/release/stet-v2-desktop.exe` open so a release rebuild was held pending user closure. Read `dist/current.json` for the previously staged build pointer.

- **Pipeline & admission (`stet-core`, `stet-engine`)**: Preserved literal blank/hard-break boundaries (`Event::HardBreak`, `separator_runs`, `xml_spans` link-scan blanking), bidi-control protection, `>=24` doc / `>=40` chunk short-truncation floors, `Preview::restore_breaks` reset recovery, multilingual/byte-bounded chunk splitting, depth-bounded `ContextOverflow` subdivision, and whole-paragraph-first multiline prose with automatic `each_line` fallback (`correction_route: "each_line"`).
- **GPU/CUDA residency & lifecycle (`stet-engine`, `stet-desktop`)**: Expanded `REQUIRED_FLAGS` to all 17 server flags, classified `CPU`/`CPU_REPACK`/`CUDA_Host` buffers and `placement`, added NVML `process_uses_gpu` probing + `RegisterSuspendResumeNotification` (`PBT_APMRESUMESUSPEND`) rechecks, `GPU_LOST_MESSAGE` error publication, `is_cpu_degraded()` recovery/reload in `load`/`chat_turn`, `model_ready`/`cuda_recheck`/`corrections.jsonl` hardware logging, and non-silent amber `"Ready (CPU)"` warnings (app bar, Review chip, Tray, Settings banner) with `Load` enabled on CPU fallback while keeping healthy GPU `Ready` disabled.
- **Native capture/delivery (`stet-native`, `stet-uia`)**: Synchronized `Delivery::proof_consumed` with `captured.consumed` so pre-paste `PasteSession::begin` errors never consume proofs or trigger `stale_job` loops; added `readback_*` counts on mismatch, 128-hop UIA ancestor walks, `50030`/`50032` empty-selection fallback to clipboard, `Ghostty`/`Kitty`/`Warp`/`Rio` terminal guards, `a6481ef` unrendered-clipboard guard, stale snapshot expiry, `N-4` `initial_sequence` retry, bounded sidecar startup warmup (`2500 ms` `observe`/`undo` budget), and normalized `SidecarError` codes.
- **Host, store & WebView (`stet-desktop`, `stet-store`, `web/`, `UI-CONTRACT.md`)**: Delivered `proofConsumed` UI/host wiring, `flush_stream(true)` + rendered rejection evidence, `is_streaming_view`/`offscreenStale`/`pollDelay`/`armAccept` load-phase exclusions, `load_on_capture`/`QueueCapture` `own_window` short-circuit & 150 ms/400 ms-capped debounce, `applyStreamEvent` rerun revision sync, `requestListKey` full payload keying, H-2/H-3 cancellation & `download_start` state clearing, S-5 panic redaction & S-6 forced-redacted `copy_debug_info`, D-4 identical-corrupt quarantine dedup, H-7/A-2 `restart-required` retention across `check()`/`recover()`, and UI layout/focus/RTL polish (`W-1`, `W-4`..`W-9`).
- **Streaming flicker & mid-correction template switching (`stet-desktop`, `web/`, `stet-engine`)**: Added `streamSegments` via `review::streaming_snapshot` to `flush_stream` (`"stet://stream"`) and applied it in `applyStreamEvent` so `.pending-source` stays stable between 32 ms stream pushes and 50 ms `inspect_snapshot` polls; replaced the two-step C-9 break update in `lfm3.rs` `flush_preview` with a single atomic `reset(&(prefix + corrected))`; updated `correct_routed` so cancelling a correction keeps a healthy model `Ready` instead of calling `self.stop()`; enabled template chips during active `"Correcting"` (`canSwitchTemplateWhileBusy`, `pending_rerun`, `try_queue_rerun_while_busy`) to cancel the in-flight pass and immediately rerun the chosen template against the captured original.

**Verification (current working tree)**:
- `cargo fmt --all -- --check`: exit `0`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: exit `0` (`0` warnings)
- `cargo test --workspace --locked`: **1,222 passed, 0 failed, 20 ignored** across 57 suites (exit `0`)
- `node crates/stet-desktop/web/tests/run.mjs`: **288 passed, 0 failed, 0 skipped** (exit `0`)
- Headless Chromium probe (`crates/stet-desktop/web/dev.html`, `760x560`): confirmed available `#template-chips` enabled while `#strength-select` stays disabled during `"Correcting"`, real click dispatches `rerun` with `{ templateId: "notes" }`, focus returns neutrally to `#review`, and `Cancelled + Ready` retains enabled template chips & `Rerun` with zero console/page errors or horizontal overflow.

**Verification (Wave 3 baseline, prior to streaming flicker edit)**:
- `cargo check -p stet-v2-native --locked`: exit `0`
- `cargo test --workspace --locked`: **1,220 passed, 0 failed, 20 ignored** across 57 suites
- `cargo test -p stet-native-tests --locked -- --test-threads=1`: **36 passed, 0 failed, 2 ignored** (`STET_GATE_CLIPBOARD=1` `gate4` & `gate5`)
- `node crates/stet-desktop/web/tests/run.mjs`: **286 passed, 0 failed, 0 skipped**
- `py -3 -B -m unittest discover -s tools/evaluation/tests`: **52 passed, 0 failed**
- Headless Chromium UI probe (`crates/stet-desktop/web/dev.html`): **9/9 passed** (`W-1` at `760x560` and `620x480`, `W-4` History focus, `W-5` license link focus, `W-6` `#actions` `Tab`/`Shift+Tab`/`Escape`, `W-7` `dir="auto"`, `W-8` in-place Chat stream, `W-9` wrapping at `620x480`, CPU-degraded `Ready (CPU)` banner/warning/controls)
- Release smoke (`tools/verify/private-desktop-smoke.ps1 -ModelRecovery`, `llama-b12359` + `LFM3-1.7B-Q8_0.gguf`): exit `0` — initial NVIDIA compute process `8364` -> `server_exited` recovery to `22820`, X-hide after non-activating reveal, `events.jsonl` confirmed `build_identity` `56417ee2eee50b306b68fd14c58eb16c4931cbfcf20fd3e20ee916ed33300fe3` and `model_ready` (`hybrid`, `25/25` layers, `gpu_mib: 1753`, `cpu_mib: 266`, `live_gpu_active: 1`).

## Earlier checkpoints

Earlier checkpoints (2026-10-18 through 2026-11-27) live verbatim in [STATUS-ARCHIVE-2026-11.md](STATUS-ARCHIVE-2026-11.md).
