# Stet V2 status

## 2026-12-02 — UIA Edit (50004) ambiguous refusal recovery & stage diagnostics

- **Live telemetry & incident triage (`%LOCALAPPDATA%\Stet\V2\logs`)**: The active `target/release` instance (`stet-v2-desktop.exe` PID `8948`, SHA-256 `c0638e1c8f1987ae945b1bc5fdc823d5c4fc099b3717b4e6143f5a0e75e9726d`; `stet-v2-uia.exe` PID `34736`, SHA-256 `17182417a46a1901d67fe51c05bb39fc328c9382d5b43ab45f101f32ad853276`; `llama.exe` PID `27200`, SHA-256 `a6a7f3c019f109fea420be864b9aa8f4d6e891d98d467ea5247b45d347f92fef`, active in `nvidia-smi` on `Ling-3.0-tiny-UD-Q4_K_XL.gguf`, `hybrid`, `25/25` GPU layers, `3885 MiB` GPU / `1202 MiB` CPU) had **zero OS/WebView2 crashes** today (`panic.log` last recorded a `tao` line-371 shutdown panic on `2026-11-30`). At `13:02:15`–`13:02:46`, a `clipboard_capture` on a 604-character zero-newline email draft was cancelled/template-switched into `rerun` (`professional`), stalling `28.0 s` (`ttff_ms: 26261`) on the single-slot backend after 14 h idle and failing `admission_layout_mismatch` because `Ling-3.0-tiny` inserted `\n\n` after `"Dear Dr. Samaha,"`. Between `13:02:53` and `13:03:07`, four consecutive captures failed in `~200 ms` with `capture_refused` (`reason: "ambiguous"`, `uia_control_type: 50004` `Edit`).
- **Fixes (`stet-uia`, `stet-native`, `stet-desktop`)**:
  - `crates/stet-uia/src/uia.rs`: Added `classify_em_getsel` so an `Edit` (`ValuePattern`) control whose native HWND leaves both `EM_GETSEL` sentinels untouched (`u32::MAX`) returns `Outcome::Unsupported` (`stage: "em_getsel_unsupported"`) to enter the guarded clipboard fallback instead of `Outcome::Ambiguous`, while preserving `ValueRange::Ambiguous` for partial/out-of-range bounds. Added `classify_text_pattern_mismatch` so `TextPattern` endpoint/document mismatches resolve unique single UTF-16 matches (`offsets_source: "unique_document_match"`), route unusable `DocumentRange` / zero-prefix collapsed patterns (`text_pattern_document_mismatch`, `text_pattern_endpoints_unusable`) to `Outcome::Unsupported`, and keep genuinely ambiguous repeated selections refused as `Outcome::Ambiguous`.
  - `crates/stet-native/src/transaction.rs`, `crates/stet-desktop/src/main.rs`, `crates/stet-desktop/src/runtime_events.rs`: Forwarded validated lowercase `[a-z0-9_]` (`<= 48` chars) `stage` codes from sidecar `diagnostic` through `require_selection` -> `parse_refusal` -> `record_capture_refusal` (`counts.stage_<stage>: 1` in `events.jsonl`) without exposing raw diagnostic fields in UI prose, and resolved a Rust `1.98.1` `clippy::redundant_guards` error in `main.rs`.
- **Verification**:
  - `cargo fmt --all -- --check`: exit `0`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`: exit `0` (`0` warnings)
  - `cargo test --workspace --locked`: **1,229 passed, 0 failed, 20 ignored** across 57 suites (including 5 new unit tests)
  - `cargo test -p stet-native-tests --locked -- --test-threads=1`: **37 passed, 0 failed, 2 ignored** across 12 suites (`STET_GATE_CLIPBOARD=1` `gate4` & `gate5`)
  - `node crates/stet-desktop/web/tests/run.mjs`: **288 passed, 0 failed, 0 skipped**
  - Isolated release build (`.runtime/uia-ambiguous-fix/release`): `stet-v2-desktop.exe` SHA-256 `fcf7185126fa8e73e81a0640ac795bc9a8e38a6c09d46e03cc5f89fad32c0b0c`; `stet-v2-uia.exe` SHA-256 `2d3a31398fc427e6ef009e69a2d5bdcb8513605cb1b0c2daa48b8ef911ab328b`.
  - Isolated `tools/verify/private-desktop-smoke.ps1 -Executable .runtime/uia-ambiguous-fix/release/stet-v2-desktop.exe -StatusOnly`: exit `0` (`PASS: X hid the native window after a nonactivating status reveal`; `events.jsonl` confirmed `build_identity` `fcf7185126fa8e73e81a0640ac795bc9a8e38a6c09d46e03cc5f89fad32c0b0c`; `-ModelRecovery` skipped because only `408 MiB` VRAM remained free alongside live `llama.exe` PID `27200`). `stet-v2-uia.exe` wire `ping`/`shutdown` exited `0`. Live PID `8948`/`34736` and `dist/current.json` remain unchanged pending user restart/approval.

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

**2026-11-27 — Desktop reliability.**
Staged local build `build-33e2e7c-20261127T153246` from `33e2e7c`.
Read `dist/current.json` and its manifest to identify the selected build.
Check the live process path before testing because the previous session was
left open at handoff. [Local build guide](../dist/README.md).

Review now explains how to recover from model loss, Ready disables Load, and
Save waits for the worker to settle. The exact executable passed an isolated
native CUDA server-exit/reload and close smoke. The audit records the Windows
crash chronology, automated results and the artifact digest.
[November 27 reliability evidence](evidence/stet-desktop-reliability-2026-11-27.md).

Physical GPU loss on wake, a fresh editor Replace/Undo and native Save refusal
settlement remain open on this build. [Current owner checks](OWNER-VERIFICATION.md#current-desktop-checks).

**2026-11-19 — November 18 sweep disposition.**
The native clipboard helper reports clipboard STA launch and channel failures as errors. The workspace reduces debug information in development and test builds, removes unused UIA dependencies and native Win32 features, and updates the Windows dialog dependency. The explicit Copy command still uses the existing synchronous path. The proposed async implementation remains deferred until overlapping Copy requests preserve the order of user actions.

**2026-11-16 — Each-line recovery respects the adapter chunk target; opening the window no longer focuses the review.**
- **Evidence**: `corrections.jsonl` ts `1794811601` (this build) ran `correction_route:"each_line"` with four chunks. Chunk 0 was **557 bytes** and came back with only its first letter changed; chunks 1–3 (217/23/128 bytes) were corrected. The run carried `temperature 0.0, top_k 1, top_p 1.0, min_p 0.0` (matching `writing.sampling`), `finish_reason:"stop"` and 136 of 264 allowed completion tokens — sampling was applied and nothing was truncated; the 1.7B model echoed the oversized unit.
- **Cause**: `plan_chunks(..., each_line)` returned `chunk::each_line(source)`, bypassing `REVIEW_CHUNK_BYTES` (400, benchmarked: longer multi-sentence units lose fine typo recall). `push_sentence_chunks` also never bounded its last segment, so a two-sentence line was never split at all.
- **Fix (`stet-engine`)**: each-line planning now splits any line longer than the adapter target at its own sentence boundaries (`plan_each_line`), and the sentence planner flushes the final completed segment before the remainder. Line breaks and byte-exact reassembly are unchanged; the Review hint says long lines are corrected at sentence breaks.
- **Focus (`stet-desktop`)**: the first paint calls `showView(…, {focus:false})`, `show()` no longer emits `stet://review-focus`, and the listener is gone. Opening the window no longer puts the amber focus outline around the whole review document; explicit Review navigation and a newly captured job still focus it for Enter-to-replace. The foreground `own_window` capture refusal is unchanged.
- **Verification**: web suite `262 passed, 0 failed`; `cargo test -p stet-v2-engine` `113 lib + 13 stream` passed, including new planner regressions (557-byte line splits, byte-exact reassembly, bounded tail); `cargo test -p stet-native-tests` passed. Simulated native sessions now skip the physical-key read (that live read made a scripted capture flaky whenever a modifier was down); the production path still refuses `keys_held` after its bounded wait. Published as `build-1c0ca2a-20261116T112406` (release, commit `1c0ca2a`; dirty paths are the untracked `assets/promo-*` directories).

**2026-11-16 — Tray model picker and Models-page file controls released from the retained-proof lock.**
- **Evidence**: the owner's `events.jsonl` (pid 21360) showed two `request_refused ... file_picker ... reason:"busy"` clicks during a capture, then `correction_failed admission_layout_mismatch` (job 3 retained), then `model_unload` **succeeded**, then another `request_refused ... file_picker ... job:3`, i.e. Browse stayed refused after Unload because model-file selection required `job == 0`.
- **Host gates (`stet-desktop`)**: `choose_server`/`choose_model` no longer require a discarded proof; they still refuse while the model is `Ready`, `Loading` or `Stopping`, and `load`, `model_restart` and `download_start` keep the retained-review refusal. `paths_set`/`recents_use` likewise accept a retained proof while unloaded (and now also refuse `Loading`/`Stopping`); `hardware_set` keeps its proof gate. Path writes never start, replace or invalidate the running process or the proof.
- **Surfaces (`stet-desktop`)**: Models splits `pathsLocked` (busy/chat/loaded) from `hardwareLocked` (that plus a retained proof), so the GGUF/server fields, Active model selector, both Browse buttons and Save paths work after Unload even with a refused correction open; Load still states that the review must be discarded first. The tray now computes Browse GGUF…, Recent rows, Load and Unload from the same state (previously Browse was hardcoded enabled), applies recent enabled flags in place, and still rebuilds only when a list changes.
- **Verification**: web suite `261 passed, 0 failed`; `cargo test -p stet-v2-desktop --lib` `113 passed`, `--bins` `104 passed`, `--test host_surfaces` `33 passed`; new regressions cover the retained-proof pick, the loaded/busy refusal, tray enable states and the in-place recents update. Sentinel workspace `cargo-test` passed; `cargo fmt --check` and clippy `-D warnings` are clean. Published as `build-e66488b-20261116T103546` (release, commit `e66488b`, approved by Amr; the tree was dirty only from the untracked `assets/promo-*` directories, recorded in `MANIFEST.json`).

**2026-11-15 — Prompt escape-hatch removal, LFM3 chunk/Dictation cleanup, Enter/focus restoration, and local build `build-cc5a762-20261115T152631`.**
- **Full Correction escape-hatch removal (`stet-core`)**: Removed `\r\n\r\nIf the text is already correct, return it unchanged.` from `crates/stet-core/prompts/base-v1-full.txt` (`420` bytes, SHA-256 `c8b2bb047ceca3c1e679127743d717571386d720af2200236320741e1dce3cf3c`), updated `BASE-V1-FULL` pins in `crates/stet-core/tests/tasks.rs` (keeping `SOL-S1` unchanged), and added `full_correction_body_has_no_unchanged_escape_hatch`. *(Note: `tools/evaluation/prompt_candidates.py` retains the prior `PINS["BASE-V1-FULL"]` digest for offline fixture archive verification.)*
- **LFM3 chunking, Dictation, and streaming cleanup (`stet-engine`)**: Updated `REVIEW_CHUNK_BYTES` from `600` to `400` with sentence-splitting rationale; removed the stale `errors` JSON key request from `Task::Dictation` under `text_only_format()`; cleaned up `Task::ExistingNotes` dead trimming/`fragment_rule` so fragments are preserved consistently with or without `additional` instructions; refined `FullCorrection` and `marker_rule(true, false)` wording; removed dead `review_format_short()` and `let text_only = true;` code; extracted `OwnedBackend::lfm3_previewed_completion`; and added 4 unit tests in `lfm3.rs` plus 3 integration tests in `context_tests.rs`.
- **`Enter` key & focus activation fixes (`stet-desktop`)**: `hotkeys.rs` now calls `AllowSetForegroundWindow(GetCurrentProcessId())` on hotkey capture; `main.rs` adds `activate_window` (Win32 `SW_RESTORE`/`SW_SHOW`/`SetWindowPos` + RAII `ThreadInputGuard` + `SetForegroundWindow`/`SetFocus` + Tauri `unminimize()`/`show()`/`set_focus()`) in `show(&app)`, emits `"stet://review-focus"`, unifies queued/cancelled capture helpers (`rewrite_capture_for_load`, `begin_operation_state`, `prepare_pending_capture`, `PreparedLoadCapture`), and adds 3 `silent_tests`; `web/app.js` adds `focusReviewNeutral()` across Review transitions/renders/reruns, blurs on close/minimize, ignores disabled/hidden/inactive controls in `enterOwnedByControl`, prevents default on `armAccept()` during `busy`, and adds 7 regression tests in `web/tests/interactions.test.mjs`.
- **Verification**: `cargo fmt --all --check` (0), `cargo clippy --workspace --all-targets --locked -- -D warnings` (0), `cargo test --workspace --locked` (`1,102 passed, 0 failed, 20 ignored` gated/manual/fixture tests), `node --test` (`260 passed, 0 failed`), `python -m unittest discover -s tools/evaluation/tests` (`52/52 OK`), and LFM3-1.7B-Q8_0 regressions (`9/9` default, `24/24` LFM3 edit cases). Local unsigned release test build published to `dist/build-cc5a762-20261115T152631/` and pointed via `point-shortcuts.ps1` (dirty working tree prior to doc commit).
- **Remaining observations**: Live `corrections.jsonl` telemetry on `build-cc5a762-20261115T152631` confirmed progressive streaming and normal edits on most selections, while greedy `LFM3-1.7B` (`temperature: 0.0, top_k: 1`) can still occasionally emit valid verbatim `{"text": "..."}` JSON with zero edits on short informal/imperative inputs (e.g. `job 4`: `242` input tokens, `67` completion tokens, `finish_reason: "stop"`, `admitted`). The owner `config.v2.json` still launches `.runtime/backends/llama-b12110-bin-win-cuda-12.4-x64/llama.exe` rather than the catalog-pinned `b12359`. Live physical desktop `F9 -> Enter` and multi-day owner testing remain the active acceptance check before any release publication.

**2026-11-14 — LFM3 streaming restoration, quality tuning & non-blocking hotkey capture.**
- **Token-by-token streaming restored**: All units preview optimistically. If a whole-object attempt breaks layout and falls back to line-by-line recovery, `reset(&assembled)` rolls back provisional display to the admitted prefix. Tests: `lfm3_multiline_preview_streams_in_multiple_frames`, `lfm3_fallback_resets_preview_to_admitted_prefix`, `lfm3_first_text_frame_precedes_completion`.
- **Text-only schema & prompt tuning**: Removed `errors` field from review routes schema (`{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}`), eliminating streaming latency and up to 8x80 wasted output tokens. Removed the "If there are no relevant errors, keep the original text" escape hatch from Full Correction prompt.
- **Sentence-group splitting**: Added `push_sentence_chunks` in `plan_chunks` (breaking on sentence boundaries up to 600 bytes without splitting protected markers), eliminating monolithic 2000-byte blocks on single paragraphs that led to verbatim no-ops in 1.7B models.
- **Immediate capture, never "busy"**: Hotkey pump during model load/reload captures the editor selection immediately while editor stays focused, then streams correction once ready (`QueueCapture`). F9 during a running correction performs an atomic cancel-then-capture where the newest selection wins (`CancelAndCapture`). Stet never raises the main window over the editor on busy.
- **Telemetry & Prefix Caching**: Emitted content-free `ttff_ms`, `preview_frames`, `noop_chunks`, and `fallback_resets` per correction into `events.jsonl`. Enabled `"cache_prompt": true` for llama-server prefix caching.
- **Test hygiene & stale backend warning**: Added Drop guards to clean up test temporary directories in `%TEMP%`. Surfaced a non-destructive startup warning when configured backend uses `b12110` while `b12359` is pinned.
- **Verification**: 33/33 exact correction regressions pass, 46/49 prompt-matrix admissions with 0 Full Correction or Rewrite refusals, 100% workspace cargo test and clippy gates pass.

**2026-11-13–14 — LFM3/backend continuation, verification and local builds.**
The catalog pins llama.cpp b12359, with LFM3 1.7B as the first-run recommendation
and Ling/Qwen3.8 alternatives retained. All LFM3 instruction routes use the
structured adapter; hidden formatting line breaks are visible on the wire and
restored exactly. The public README now covers setup, models, storage/privacy,
compatibility and experimental template limits, with current native screenshots
and a GIF tour.

Deterministic verification passed: 1,079 workspace tests, 253 web tests, strict
Clippy/formatting, 55 backend checks, 9 packaging guards and 6 evidence guards.
LFM3 matched 33/33 exact correction regressions, but broader quality is **not
qualified**: 47/49 matrix admissions and 46/48 corpus admissions include semantic
failures that structural gates cannot detect. Greedy sampling is retained after
three-arm development comparison. Alternative models also showed quality failures.

The release build physically passed cold-shortcut UIA capture, manual edit/save,
Enter replacement with independent document readback, same-profile activation,
and verified undo. Close-during-load was not re-qualified because the CDP endpoint
did not open. Local build `build-844e6d9-20261113T215028`, its unsigned installer
and update archive are ready for review; source remains dirty and nothing was
published. Exact scopes, hashes, failed checks and remaining acceptance are in
[the verification record](evidence/verification-2026-11-13.md).

**2026-11-13 — Full App Review & Remediation (Core, Native, Desktop, Hotkeys & Telemetry).**
Exhaustive operational log review (659 events in `events.jsonl` and 77 corrections in `corrections.jsonl`)
reconciled all 74 capture failures (30 native refusals, 11 correction pipeline rejections, 33 model unready
early aborts) and verified zero post-`844e6d9` correction refusals. The isolated Nov 13 05:18:27 loopback
disconnect was confirmed as an overnight GPU D3 sleep/wake transition that self-healed in 7.1s.
Verified fixes implemented under `ponytail-core`:
1. **Core Admission Relaxations (`stet-core`)**: `break_runs` clamps runs of consecutive blank lines > 2 down
   to 2 (`count.min(2)`), eliminating `admission_layout_mismatch` from LLM paragraph blank line normalization
   while preserving single line breaks and structural paragraph boundaries (including leading-paragraph drops).
   `signature_token` trims leading/trailing prose punctuation from non-HTML/entity Markdown delimiter tokens while
   preserving `![` image prefixes so links (`[alt](url)`, `[alt][ref]`) and images (`![alt](url)`, `![alt][ref]`)
   stay distinct, preventing punctuation refinements from causing `SyntaxMismatch` while still refusing unauthorized
   `~bold~` delimiter injection.
2. **Native Selection & Fallback (`stet-native`)**: Double-read verification increased to 4 checks (`MAX_VERIFY_CHECKS = 4`)
   with progressive backoff (25ms, 40ms, 55ms = ~120ms total budget), resolving Electron/VS Code focus synchronization
   delays without false `target_mismatch` refusals. `SidecarClient::read_range` and `outcome_for_error_code` preserve
   explicit sidecar refusal outcomes (`E_ELEVATED_TARGET`/`E_ELEVATED`, `Protected`, `Unsupported`, etc.) even when
   `frame.ok == true`, mapping un-errored non-`Selected` outcomes to canonical `E_*` codes recognized by
   `outcome_for_error_code` rather than unmapped `OUTCOME_*` codes; for `0..0` post-paste full-document readback
   (`range.start == range.end`), `read_range` permits `CaptureOutcome::Empty` (`E_EMPTY_SELECTION`) when
   `frame.data.is_some()` while keeping non-empty range refusals strict. Non-UIA clipboard fallback decouples token
   generation from UIA `document_complete` when UIA reports `Unsupported`; `observe_fallback` admits that control on
   the window and process identity alone (matching foreground HWND and process start time, re-verifying
   `focused_signature` when a UIA identity was captured alongside `Unsupported`) and only on explicit
   `CaptureOutcome::Unsupported`, propagating provider refusals (`Timeout`, `Protected`, `Denied`, `Elevated`,
   `TargetLost`) and transport `SidecarError`s (`HungBroker`, `Io`). That path read no range, selection or document,
   so `replacement_check` now records `admitted_on_window_only`, `content_carried_from_capture`,
   `document_reread: false` and `selection_reread: false` instead of `window_stable: true` plus comparison keys it
   never measured.
3. **Desktop Lifecycle & Telemetry (`stet-desktop`)**: Launching a second instance on `LeaseError::Busy` signals the
   active instance's profile-scoped Win32 auto-reset activation event (`Local\StetV2.Activate.<volume-serial>.<file-id>`
   via `AllowSetForegroundWindow(ASFW_ANY)` + `SetEvent`) and exits with code 0; the active instance's
   `ActivationListener` clears `view["windowDismissed"]`, records `single_instance_activated`, and shows the window
   (calling `unminimize()` only when `is_minimized()` is true). `WindowEvent::CloseRequested` checks
   `GetSystemMetrics(SM_SHUTTINGDOWN) != 0` to bypass `prevent_close()`, preventing Tao line 371 `Destroyed` panics on
   Windows shutdown. `RuntimeEvents` records sanitized, content-free `process_panic` locations (stripping
   `Users\<account>` and user profile prefixes before `src` matching via `sanitize_panic_location`), hotkey lifecycle
   (`hotkey_startup`, `hotkey_reconfigure`, `hotkey_status_changed`), capture lifecycle (`capture_completed`,
   `capture_refused`, `capture_protection_refused`, `capture_retry_mismatch`), and `startup_warning` in
   `logs/events.jsonl`; `parse_refusal` bounds refusal codes to `<= 64` chars, and panics write only the sanitized
   panic location and a static redacted-payload notice (`panic recorded (payload redacted)`) to stderr and
   `logs/panic.log`. Autostart command capacity increased to 1024 UTF-16 code units.
4. **Hotkey Collision Backoff (`stet-desktop`)**: Bounded 5-attempt retry timer with exponential backoff
   (`[2000, 4000, 8000, 16000, 30000]` ms) on Win32 1409 hotkey collisions; opening or closing the Shortcut Recorder
   preserves `retry_attempts` and active timer backoff.
5. **Adversarial Regression Suites**: 3 permanent challenger suites added:
   `crates/stet-core/tests/challenger_stress.rs`, `crates/stet-desktop/tests/adversarial_challenge.rs`, and
   `crates/stet-native-tests/tests/challenger_stress_fallback.rs`, plus unit tests covering profile-scoped
   activation and content-free deep routine events.
Post-remediation verification (`cargo test --workspace --locked`): all 57 Cargo suites (50 bin/unit/int + 7 doc-test)
passed — 1,076 passed, 0 failed, and 20 intentional `#[ignore]` hardware/live-clipboard/child-fixture tests
skipped (1,096 total tests); 252 web contract tests and 6 offline provenance/containment guards passed at
baseline (pending re-check), with zero technical debt markers.

**2026-11-08 — LFM3 correction and default refusal diagnostics repaired.** LFM3 stays selected.
Its three basic built-in modes now use a template-specific structured editing protocol:
Full Correction/Rewrite review errors before writing, and Spelling Only uses independent
and contextual spelling checks with scope validation. The real engine passes the original
9/9 exact cases (previously 2/9) and 24/24 additional cases, including bad grammar, spelling
scope, formatting, protected code/URLs and mixed-language preservation. These are bounded
synthetic regressions, not general model-quality acceptance. Custom/overridden bodies and
other task/model routes retain their existing behavior. Queue refusals and worker failures
now persist safe reason/action codes and review identifiers even with text recording off;
native delivery outcomes and failed target checks are also logged automatically. Full
protocol, limitations, results and reproduction:
[lfm3-edit-protocol-2026-11-08](evidence/lfm3-edit-protocol-2026-11-08.md).

The preceding close/load repair remains included. Closing during
model loading was undone by the worker's final `show()`; session dismissal now survives
background presentation, with a passing real WebView2 test on an inactive Windows desktop.
Cold shortcuts load the configured model even if capture fails, retaining the capture error
separately. Windows startup also pointed at a removed October 27 build; shortcut publication
now retargets an existing, owned Stet startup command with manifest/hash checks.
Enter/button dispatch passes; the owner's vanished intermittent native failure cannot be
reconstructed because the old log omitted its reason. Physical editor replacement acceptance
remains open. The initial investigation and close/load reproduction commands:
[desktop-regressions-2026-11-08](evidence/desktop-regressions-2026-11-08.md).
The current local artifact and its exact verification are identified by `dist/current.json`
and the selected build's `MANIFEST.json`. No test injected input or used the owner's clipboard.

**2026-11-07 (later session) owner report: a refused correction was unreadable, Settings · Models
put the download menus under the model chooser, LFM3 was missing from the catalog, and the backend
device should not be a user-facing choice; LFM3 with the default correction "does absolutely
nothing".**
1. **Plain text could not be corrected at all.** `syntax_signature` kept a token for every
   non-prose source span, including spans that are only whitespace. A selection whose first line
   carried a two-space indent (`pulldown-cmark` reports that indent, and each soft break, outside
   its text events) therefore produced `["", ""]`, and a model that trimmed the indent produced
   `[""]` — a `SyntaxMismatch` on text with no markup at all. Whitespace-only spans now produce no
   token; the document-level boundary (BOM, leading blank lines) is restored from the original
   instead of refused. Line structure is still governed by `break_runs`, so merging or adding
   breaks remains refused.
2. **The refusal screen repeated everything and clipped the evidence.** The refused output was
   centred in a 132 px (76 px at the minimum height) box, the same sentence appeared in the status
   line, the pane note and the banner, and Rerun / Copy original / Discard appeared twice. The
   banner is now a compact `role="alert"` above the document, the refused text is laid out as
   document text at reading size with the paper's one scrollbar, `headline` is empty (the banner
   states the outcome), the status line is one short phrase ("Correction refused — nothing was
   applied." and the matching capture/replace variants), and only "Correct each line" remains in
   the banner. `captureInfo.className` is filtered to a short ordinary class name, so a web app's
   utility-class list never reaches the capture note. `dev.html` gained a `refused` scenario, and
   the view was checked at 760×560 and 620×480.
3. **Settings · Models opened on download menus.** It now opens on "Model in use": one
   `#model-active-select` (the model in use plus every known recent, missing files disabled, a
   single click adopts one), the GGUF and server paths, and the load/unload actions. Downloads,
   presets and the read-only server preference moved into a collapsed
   `<details id="model-downloads">Download models and local server</details>` at the bottom. The
   device select is gone; a `#backend-device-state` line still states the requested device, the
   launch flags and the server's report.
4. **LFM3 joined the catalog** (`lfm3-1.7b`, LFM Open License v1.0, 1,846,238,496 bytes,
   `8f6b2418…20b6`, greedy preset). The pinned revision is the repository commit actually serving
   the artifact, `cd0c74c575b5c416f3011b5b4c298077f26ca8c2`; the handoff's `f45005c5…` is the
   chat-template digest, not a repository commit.
5. **Automatic CPU fallback.** An older profile that still stores `cuda` no longer dead-ends: when
   the server advertises CUDA but reports no usable device, `start_cancelable_request` retries the
   same launch on CPU and records `fell_back_to_cpu`. Proven end-to-end with the CPU-only backend
   requested as `cuda`: `fell_back_to_cpu` is true and the server loaded with `device none`,
   `gpu_layers 0`, Flash Attention off
   ([receipt](evidence/hardware-fallback-2026-11-07.json)).
6. **Prompt matrix, four models × seven tasks × seven cases.** The shipped bodies are at a local
   optimum for this corpus: 14 prompt candidates (line-break rules, examples, short positive
   directives, marker rules) either changed nothing on Ling/Qwen 2B/4B or made refusals worse;
   the shared bodies are unchanged. That pass left LFM3 **unqualified** with measured causes (reasoning written
   as content, delimiter echo, no-op on grammar, 1024 reasoning tokens and no content on
   multiline). Full numbers, refusal classes and candidate results:
   [prompt-matrix-2026-11-07](evidence/prompt-matrix-2026-11-07.md). The November 8 protocol above
   supersedes that basic-mode result for the tested LFM3 template. The repo also pins
   `rust-toolchain.toml` to 1.98.1 so checks stop depending on a broken default toolchain.

**2026-11-07 owner report: shortcut refuses at random ("loads the model then refuses to work any
further", no identifier of what changed between attempts), startup screen / startup load pause
options, and LFM3 gibberish diagnosis.** Investigated from `%LOCALAPPDATA%\Stet\V2\logs`:
1. **Desktop & Start Menu shortcuts (`Stet.lnk`) were stale** (`dist/build-94a01a1-20261102T004500`,
   PID `28684`, running on `b11554` where LFM3 is unsupported and `llama-server` exits with code 1),
   while `dist/current.json` had moved to `build-7fb7b4f-20261105T002548`.
2. **Cold-start `load_on_capture` race & `HotkeyAction::ShowBusy` focus theft (`crates/stet-desktop/src/main.rs`)**:
   - Previously, `load_on_capture` raised and focused the Stet window and waited 14–18 s to load the
     model **before** capturing the selection from the active editor (`66%` of cold-start shortcuts
     in `routine.jsonl` failed with `empty` or `own_window` after model load finished, and if the
     initial capture failed, `operation_finished` settled as `load` and flipped `modelState` to
     `Error` even though no model load was attempted). `load_on_capture` now captures and protects
     the selection from the foreground editor **first** (`t = 0 ms`, before raising Stet or starting
     `llama-server`), publishes `original` and `captureInfo`, raises the status window without stealing
     focus, loads the model, and immediately corrects the already-captured text.
   - `HotkeyAction::ShowBusy` (pressing F9 while startup model load is already running) previously
     called `show()`, which invoked `window.set_focus()` and stole foreground focus from the user's
     editor so the next F9 press failed with `own_window`. It now uses `show_status_without_focus`
     and displays an OSD notice keeping focus in the editor.
   - `enqueue` now also rewrites `"capture"` to `"load_on_capture"` when `modelState == "Error"`
     (matching `"Unloaded"`), so pressing F9 after a cancelled or failed load automatically retries
     loading the model instead of refusing every subsequent shortcut press.
3. **Windowless UIA element `hwnd == 0` false `target_mismatch` (`crates/stet-native/src/transaction.rs`)
   and pre-injection focus-settle retry**:
   - `capture_via_clipboard` checked `data.hwnd != hwnd.0 as usize as u64` on the UIA witness reply,
     where `data.hwnd` is `CurrentNativeWindowHandle().unwrap_or(0)` (`0` on windowless Chromium,
     Electron, WebView2, and WPF elements, or a child HWND on Win32 child controls), even though
     `resolve_capture_element` in `stet-uia` already verified same-PID and root/parent `hwnd`
     ancestry. Removed the redundant `data.hwnd` check and added Gate 9 regression test
     `unsupported_capture_with_windowless_uia_element_hwnd_zero_succeeds`.
   - Wired `token::retry_allowed` (`MAX_VERIFY_CHECKS = 2`, 25 ms settle) into live pre-injection
     verification in `capture`, `capture_via_clipboard`, and `replace_authorized`.
4. **Capture provenance & previous-attempt identifier (`captureInfo` & `previousFailure`)**:
   - Every capture now publishes `captureInfo` (`method`: `"uia"` vs `"clipboard_capture"`,
     `controlType`, `className`, `selectionUnits`) and retains `previousFailure` from the prior
     attempt, rendered in the Review sub-header (`Captured via UIA/Clipboard fallback (…) · Previous
     attempt failed: …`) so the user can see what changed between attempts.
5. **Startup screen & model autoload controls (`welcome.mjs`, `index.html`, `app.js`)**:
   - Added `Show this startup screen every time Stet opens` (`general.show_welcome`),
     `Load model automatically on startup` (`models.correction.autoload`), `Pause startup load` on
     the Welcome screen, and `Open startup screen` + `Model on launch` in `Settings -> General -> Startup`.
6. **LFM3 gibberish / leaked marker & reasoning diagnosis**:
   - `LFM3-1.7B-Q8_0.gguf` is a hybrid-reasoning model whose chat template injects `<think>\n</think>\n\n`
     when `enable_thinking=false`; on correction prompts it either echoes `<<<STET_CONTENT_…>>>`
     delimiters, mutates `STET_PROTECT_` markers, or appends reasoning commentary (`Wait, …`,
     `Edits: …`, `Polished version: …`). `name_answer_instead_of_correction` now explicitly detects
     leaked `STET_CONTENT_` / `<think>` markers and multi-draft reasoning commentary and explains
     this in the Review refusal notice.

**2026-11-05 incident (owner F9, right after the publish): first F9 refused `target_mismatch`,
then corrections silently did nothing — the corrector had been switched to LFM3.** The routine
log shows the first capture refused `target_mismatch` (619 ms — the selection-control class,
"The text control changed since the selection was read", not model-related), and the second
captured in 1.6 s but its rerun was rejected with `admission_layout_mismatch`: the corrections
log's `template_sha256 f45005c5…` is LFM3's template — the owner had switched the corrector to
LFM3-1.7B-Q8_0 in the Models page at 23:53 on 2026-11-04 (config mtime; the Ling selection was
backed up as `config.v2.json.pre-lfm3-switch`). LFM3 returned 653 characters for a 483-character
passage (preamble/notes), so the layout admission gate refused it and the app output nothing.
Selection restored to Ling, backup kept, app restarted (`model_ready` 17.8 s, GPU-registered);
LFM3 remains unqualified for the correction wrapper (6/8, typo/protected refuse).

**2026-11-05 owner request: update everything to the latest compatible working backend —
catalog pinned to b12110 and the rebuilt app published.** The catalog `BACKENDS` now pins
llama.cpp `b12110` (v0.9.0-dev, commit `cd959bae9`): archives re-verified against GitHub
digests, `-UpdateCatalog -AcceptExtractionBounds` applied (extraction bounds re-measured:
CPU 52/11,473,920 B/63,965,981 B, CUDA 53/607,684,096 B/671,650,077 B), the five hand-review
files updated, `check-backend-release.ps1 -Channel release` verdict CURRENT, desktop catalog
tests 8/8, downloads-contract 5/5, the **live CPU download** passed through the catalog
path, and the real CUDA bundle extracted through the new limits. The release was rebuilt and
published as `dist/build-7fb7b4f-20261105T002548` (MANIFEST records the dirty owner tree;
`build-94a01a1-20261102T004500` kept for rollback) and the app was restarted onto it
(`build_identity af83739a…`, `model_ready` 8.2 s, GPU-registered). Commit `7fb7b4f`.
Native capture latency through the real editor remains unverified.

**2026-11-04 owner report: LFM3 still not usable, and the app "runs off the CPU" — backend
bumped to b12110, the running instance is on the GPU again.** The profile pointed at b11554
(LFM3 unsupported, and the 2026-11-02 launch had fitted **0 GPU layers** — the running child
used no VRAM while captures took 2.4–33 s on 8 CPU threads). The app now runs on `b12110`
(v0.9.0-dev, designated by `v0.9.0`, commit `cd959bae9`), acquired with all three archives
hash-verified against GitHub's digests and a 55/55 control matrix on the RTX 3060; the profile
was repointed (backup `config.v2.json.pre-backend-b12110`) and the published build relaunched,
moving GPU use from 1.6 to 5.7 GB. LFM3-1.7B-Q8_0 now loads and runs on CUDA0 (~0.4 s per
request, the 2026-10-30 `</think>` budget leak is gone upstream) and admits 6/8 of the
eight-case matrix — typo (delimiter echo + commentary) and the protected case (marker
mismatch) still refuse; it is **not** qualified as the corrector, so Ling stays the model and
the stored selection did not change. Native capture latency through the real editor is
unverified; the catalog pin it noted as deferred was completed on 2026-11-05 (see above).
See [evidence](evidence/backend-b12110-2026-11-04.md).

**2026-11-02 owner report: Enter did not replace, the button did.**
Read from the live log first: three captures at 13:11:35–13:12:04 produced **zero**
replace operations, and the editor's selected text never changed, so the keystroke
never became a request. The panel is on screen about 1.3 s before a correction is
replaceable, and Enter in that window returned silently — the old handler required
focus to be exactly the document body or the review surface and then dropped the press
without a word. Enter now sends the same `acceptReplacement()` request as the Replace
control, is accepted anywhere on the Review except inside a control that owns Enter
(text field, open editor/confirmation, focused button/link/menu item, changed word),
remembers one press for the same capture and fires it when that correction is ready,
and states the reason when it cannot act. Verified on the product surface with a
physical hotkey capture and a CDP-dispatched Enter: provisional stream → single Enter
at +6 ms → "Enter will replace…" → "Replacement verified." once. Frontend suite 246/246.
The owner's Codex `target_mismatch` report is separate and untouched.
See [evidence](evidence/enter-accept-2026-11-02.md); contract §8 Review bullet.

**2026-11-01 owner request pass: title-bar close, shortcuts, model identity, logging defaults.**
The running build was four days stale (`c7fea05`). The November 1 run staged
`dist/build-703bd0f-...` with the inherited CRLF copy of `base-v1-full.txt`
recorded as dirty in its manifest. That run removed superseded build directories.

The title-bar × now goes through a host `window_command` instead of the optional webview
window API, so it always has an effect: hide to the tray, and quit outright when no tray
exists, rather than leaving a windowless process. Owner-added shortcuts exist: **Add
shortcut** opens the same editor as an unsaved row, the host assigns `custom-N` and refuses
above 8 live bindings, custom rows can be removed, and the three built-in ids stay frozen and
re-bindable. Registration failures are translated out of raw Win32 codes ("another program
already owns this key"). Multi-line selections now correct line by line by default: the
whole-document route let a model join lines, which was refused as `layout_mismatch` — eight
such failures were in the live profile log — and every multi-line correction ended in a
manual recovery press. Single-line selections keep the ordinary route.

Content diagnostics are on by default and persist (`diagnostics.content_recording`, default
true), and their storage is now a fixed rolling window: when the active file is full the
oldest rotated file is deleted and recording continues, so the directory never exceeds
3 × 2 MiB and never stops. History resumes at launch from a readable stored request and is
capped by both 200 entries and 8 MiB, oldest dropped first. A settings document this build
cannot read is not consent and never starts recording. Chat answers can be copied (the only
way a reply leaves the window). Review names the model that will correct, and Settings ·
Models names the selected file under the path field instead of leaving a truncated path as the
only identity.

Verified: `cargo test --workspace --locked` green across 54 suites, `node --test` frontend
239/239, release workspace build, published artifact re-hashed after copy, verification-profile
screenshots of Review, Settings · Shortcuts, Settings · Models, About and Chat. **Not verified:**
LFM3 remains unusable as the default corrector — b11554 rejects the architecture and the
b11960 reasoning-budget leak is unchanged, so the default model was **not** switched;
nothing below supersedes that blocker.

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

**2026-10-20 DeepSeek takeover (current for this worktree; the build paragraphs below are historical).** Inherited checkout HEAD `687bead` plus 29 dirty paths, preserved and verified 36/36 in `.runtime/deepseek-handoff-2026-10-20/inherited-wip-01/`. Active set: Ling 3.0 tiny, Qwen3.8 2B distill, Qwen3.8 4B distill; Gemma retired. Current-source affected checks pass; the exact final tree reports 57 suites / 935 passed / 0 failed / 19 ignored (180 frontend, 52 evaluation-tool tests) with strict Clippy, fmt, release, evaluation-feature tests/Clippy and diff check clean (`H8/final-gate-04.log`); `git diff --check` on the final delta is also clean (`H8/diffcheck-05.log`). Fresh development binaries (no acceptance): desktop `d14b1f63…0325`, update `2cba6ecd…3094`, UIA `d591f95c…21ea`, clipboard `55b2a6a5…66e8`. Independent review caught, and this pass fixed, one probe/confirmation leak, one dead reset guard and one preset ID-gate hole. The H2 development screen then ran on all three active models (CPU, one sample, synthetic cases): no winner or default; Qwen2B/Qwen4B admitted an injected “BANANA” output, Qwen2B lost protected markers, Qwen4B intermittently echoed delimiters, and Ling preserved markers but admitted no-ops. [Screen evidence](evidence/development-screen-2026-10-20.md). H3 then screened the archived Full candidates (none fixed the failures) and four single-line hardening arms: the anti-injection line removed Qwen4B’s `BANANA` output but sampled arms still over-edited; marker hardening reduced but did not eliminate refusals; delimiter and spelling-scope lines had no effect. No production prompt/default changed; the confirmation corpus was used only after the freeze, 21 route×model blind packages exist with no human ratings, and Qwen4B’s baseline stopped at CF-048 with 12 cases `not_executed`. A rating worksheet covers 515 comparable pairs (3,265 `not_executed` pairs auto-filled), and `analyze_pairs.py` excludes any pair with a `not_executed` side from preferen... (line truncated to 2000 chars)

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
