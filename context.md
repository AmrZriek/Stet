# Stet V2 Context & State

Stet is a Windows desktop application for local text correction and refinement. Model quality, latency and application compatibility depend on the selected model, hardware and target.

For the staged build, the latest native verification and open acceptance, start at
[current status](docs/STATUS.md). For repository and retrieval entry points, see the
[engineering guide](docs/README.md).

## End-to-end hardening, GPU/CPU residency & UI polish (2026-12-01)

- **Pipeline routing & admission (`stet-core`, `stet-engine`)**: Multiline prose routes whole-paragraph first and falls back automatically to `each_line` (`correction_route: "each_line"`, surfaced as `"one per line"`) only on layout mismatch, while structured notes stay whole-document. Protection enforces bidi-control exactness, `Event::HardBreak`, `separator_runs`, and short-truncation floors (`>=24` document / `>=40` chunk), and `Lfm3` resets stream previews cleanly when chunk break reconciliation diverges and subdivides `ContextOverflow` chunks.
- **CUDA/NVML residency & degradation (`stet-engine`, `stet-desktop`)**: `OwnedProcess`/`OwnedBackend` track `host_has_cuda()`, NVML `process_uses_gpu`, `placement`, `fell_back_to_cpu`, `live_gpu_active`, and `is_cpu_degraded()`. `RegisterSuspendResumeNotification` prompts `recheck_cuda_device` / `verify_live_gpu_residency` so silent GPU loss transitions `Error(DeviceUnavailable)` with `GPU_LOST_MESSAGE`, while CPU fallback keeps `availability == "Ready"` (per contract G1) and surfaces amber `"Ready (CPU)"` warnings across app bar, Review chip, Tray, and Settings with `Load` re-enabled to retry GPU acceleration (`model_ready`/`cuda_recheck` logged to `events.jsonl` and `hardware` to `corrections.jsonl`).
- **Native proof consumption & sidecar budgets (`stet-native`, `stet-uia`)**: `Delivery::proof_consumed` mirrors `captured.consumed` (`view["delivery"]["proofConsumed"]`), preventing pre-paste `PasteSession::begin` refusals from spending the proof or triggering `stale_job` Retry loops. `observe`/`undo` use a bounded `2500 ms` sidecar budget with `warmup_ping`, `128`-hop UIA ancestor walks, normalized `SidecarError` refusal tokens, and `readback_*` mismatch diagnostics.
- **Desktop host, store & frontend (`stet-desktop`, `stet-store`, `web/`)**: `capture_and_protect`/`capture`/`rerun` clear stale review state atomically; `flush_stream(true)` renders trailing tokens; `is_streaming_view`, `offscreenStale`, `pollDelay`, and `armAccept` exclude load phases; `load_on_capture`/`QueueCapture` short-circuit `own_window` and coalesce hotkey repeats (`150 ms` / `400 ms` cap); `tray::copy_debug_info` forces redaction (`redact = true`); `Store::quarantine` reuses matching non-reparse `.rejected-*` copies; `UpdateState` retains `restart-required` across `check()`/`recover()`; Review/History/Chat/Settings preserve layout bounds (`760x560` & `620x480`), focus, `dir="auto"`, and incremental DOM streaming (verified release SHA-256 and Wave 3 counts recorded in [current status](docs/STATUS.md)).

## System Architecture

The application is decomposed into focused Rust crates:
- **`crates/stet-core`**: Pure logic engine for text protection, Markdown/prose parsing, syntax signature verification, chunking, and layout invariance (`break_runs`).
- **`crates/stet-native`**: Windows integration layer handling selection capture transactions, double-read verification tokens, and clipboard fallback.
- **`crates/stet-native-tests`**: Deterministic simulated integration tests and guarded clipboard qualification suites.
- **`crates/stet-uia`**: Standalone UI Automation (UIA) COM helper sidecar for out-of-process text pattern extraction and replacement.
- **`crates/stet-desktop`**: Desktop GUI host (Tauri 2 / WebView2), single-instance lease manager (`ProfileLease`), Win32 hotkey pump, and panic hooks.
- **`crates/stet-engine`**: Local inference supervisor managing compatible local inference backend processes, memory budgets, and CPU fallback.

## Texodus capture and close after a status reveal (2026-11-22)

The promo recording showed a capture refusal before Ling received any text.
Texodus hosts CodeMirror in WebView2, whose UI Automation element reports the
browser process as its owner. Stet checks the UI Automation ancestry, a native
child window owned by that process, and its integrity level. Replacement remains
bound to the original top-level window, control, selection, and document. The old
helper refused the recorded selection with `target_lost`. The repaired helper
read the full selection and document in Texodus.

A capture refusal may show Review without taking the editor's focus. That
Win32 reveal could leave the window framework's visibility flag stale. Both X
and native Close now hide the actual window, including in that state. The
[private Windows smoke](tools/verify/README.md) reproduces the reveal and checks
the actual window visibility after using X.

## Operational Invariants & Remediation Status (2026-11-13)

The preceding audit reconciled 74 capture failures across 659 logged events. Current source behavior is summarized below; synthetic tests do not establish compatibility with every Windows editor. Fresh verification and build identities belong to [the dated evidence](docs/evidence/verification-2026-11-13.md).

1. **Correction Admission & Formatting (`stet-core`, `stet-engine`)**:
   - `reconcile_body_breaks` / `reconcile_chunk_breaks` normalize blank-line density drift (`\n` <-> `\n\n` with matching block count, plus `break_runs` clamping runs > 2) back to the original's exact separator bytes, and permit benign fused-list / clause break insertions preserving CRLF/LF (while still refusing paragraph drops, paragraph collapses, restructuring hallucinations, and conversational preamble wrappers). `markdown_spans()` keeps `\n` before list/quote/heading markers literal so line boundaries stay intact, and `WireText::restore` / `Preview` preserve literal source breaks before multiline protected atoms.
   - `signature_token` trims leading and trailing prose punctuation marks (including `()`, `—`, `–`, `…`) from non-HTML/entity Markdown delimiter tokens while preserving `![` image prefixes; `syntax_signature_matches` + `xml_signature` admit unspaced prose comparisons (`a<b`) and newly exposed ordered-list numbers already within source occurrence budget while refusing invented list numbers, XML/entity mutations, link-vs-image changes, and unauthorized `~bold~` delimiter injection.

2. **Native Selection & Fallback (`stet-native`, `stet-uia`)**:
   - Double-read verification uses a 4-check loop (`MAX_VERIFY_CHECKS = 4`) with progressive backoff (25ms, 40ms, 55ms, ~120ms total) to accommodate DOM/UIA focus latency in Electron and VS Code.
   - `SidecarClient::read_range` and `outcome_for_error_code` preserve explicit sidecar refusal outcomes (`E_ELEVATED_TARGET`/`E_ELEVATED`, `Protected`, `Unsupported`, etc.) even when `frame.ok == true`, mapping un-errored non-`Selected` outcomes to canonical `E_*` codes recognized by `outcome_for_error_code` rather than unmapped `OUTCOME_*` labels. For `0..0` post-paste full-document readback (`range.start == range.end`), `read_range` permits `CaptureOutcome::Empty` (`E_EMPTY_SELECTION`) when `frame.data.is_some()` so readback verification and undo minting work while keeping non-empty range refusals strict.
   - Clipboard captures with a complete UIA witness verify live selection and full-document readback (`selectionVerified: true`, `verificationMode: "uia_readback"`). Clipboard-only captures without a UIA witness still support bounded `WindowOnly` fallback Replace (`replaceable: true`, `selectionVerified: false`, `verificationMode: "window_only"`), re-verifying top-level HWND, PID + `pid_start_time`, foreground ownership, and optional focused UIA runtime identity/non-terminal status; post-paste settles honestly as `uncertain(verify_unavailable)` with `undo_available: false` (never claiming `verified` or minting undo).
   - Global shortcuts carry `(foreground_hwnd, foreground_pid, focus_hwnd)` from the hotkey pump; `capture_from` verifies `(foreground_hwnd, foreground_pid)` so Chromium/WebView2 child `focus_hwnd` flicker does not abort capture. Cold-load sidecar capture uses a 2500 ms budget with one bounded retry on `SidecarError::Timeout` when target stability holds (1000 ms on `observe` revalidation).

3. **Desktop Lifecycle, Shutdown & Telemetry (`stet-desktop`)**:
   - Launching a second instance on `LeaseError::Busy` signals the active instance's profile-scoped Win32 auto-reset activation event (`Local\StetV2.Activate.<volume-serial>.<file-id>` via `AllowSetForegroundWindow(ASFW_ANY)` + `SetEvent`) and exits with code 0 instead of displaying a modal error dialog; the active instance's `ActivationListener` clears `view["windowDismissed"]`, records `single_instance_activated`, and brings forward the existing window (calling `unminimize()` only when `is_minimized()` is true).
   - Clean shutdown: `WindowEvent::CloseRequested` checks `GetSystemMetrics(SM_SHUTTINGDOWN) != 0` and bypasses `prevent_close()`, ensuring clean window destruction and preventing Tao line 371 `Destroyed` panics.
   - Deep content-free telemetry & panic logs: `RuntimeEvents` records sanitized panic locations (`process_panic`, stripping `Users\<account>` and user profile prefixes before `src` matching via `sanitize_panic_location`), hotkey lifecycle (`hotkey_startup`, `hotkey_reconfigure`, `hotkey_status_changed`), capture lifecycle (`capture_completed`, `capture_refused`, `capture_protection_refused`, `capture_retry_mismatch`), startup warnings (`startup_warning`), and `single_instance_activated` in `logs/events.jsonl`; `parse_refusal` bounds refusal codes to `<= 64` chars, and panics write only the sanitized panic location and a static redacted-payload notice (`panic recorded (payload redacted)`) to stderr and `logs/panic.log`.
   - Autostart registration & Windows Startup Apps approval (`startup.rs`, `tools/release/point-shortcuts.ps1`): `MAX_COMMAND_UNITS` is 1024 UTF-16 code units; status checks both `HKCU\...\Run\StetV2` and `HKCU\...\Explorer\StartupApproved\Run\StetV2` (reporting odd byte 0 as `effective: false, status: "windows_disabled"`), explicit enable resets `StartupApproved\Run\StetV2` to `[0x02, 0..]` with snapshot/readback/rollback parity, and `point-shortcuts.ps1` warns if `StartupApproved\Run\StetV2` is disabled.

4. **Global Shortcuts (`stet-desktop`)**:
   - Win32 error 1409 hotkey collisions use a bounded 5-attempt retry timer with exponential backoff (`[2000, 4000, 8000, 16000, 30000]` ms) before terminating the timer; Shortcut Recorder commands preserve `retry_attempts` and active timer backoff.

## Clipboard recovery deadlock and failed-replace eligibility (2026-11-26)

A deferred paste leaves the corrected text on the clipboard and retains the prior clipboard for
explicit restore/keep. The 2026-11-26 evidence showed that a retained snapshot which could no
longer be restored — a newer copy had taken the sequence — kept refusing every later copy and
replacement with `clipboard_error`, so Review could not paste or copy at all. Publication preflight
now re-checks the retained publication lineage first: a newer copy, a foreign owner or a changed
sequence releases the snapshot and the publication proceeds. A snapshot that can still be restored,
and one whose own restoration failed (no lineage to compare), still refuse with
`refused(clipboard_recovery_pending)` until the owner chooses in Review.

A replacement that inserted no input event (`Delivery::inserted_nothing`, `inserted_events == 0`)
did not edit the target. It no longer consumes the proof or marks `attempted`, so Replace stays
available after a clipboard preflight, snapshot or publication refusal instead of reporting "This
correction is not eligible for replacement." Retry is hidden for those refusals because Replace
already re-validates the target. Delivery events record the real verdict
(`uncertain_no_receipt`, `uncertain_readback_mismatch`) instead of collapsing every parenthesized
outcome into `unknown_delivery`.

## Hybrid offload reporting and post-paste surface (2026-11-26)

A 6 GiB laptop GPU cannot hold Ling 3.0 tiny's 5.34 GB MoE file: `--fit on` keeps the dense layers
on CUDA0 and leaves the expert tensors in system memory. The backend still prints
`offloaded 25/25 layers to GPU`, so a layer count alone reported a CPU-bound launch as fully on
GPU. The startup telemetry now also sums the `CPU_Mapped` and `CUDA<n>` model-buffer lines, and
Settings · Models reports device and system-memory model bytes beside the layer count. That state
was also observed to disappear between sessions (a healthy server with no CUDA context and
~1.5 GiB VRAM used), after which every correction ran at CPU speed until the app was restarted.

The post-paste Review no longer repeats "Replace unavailable" once a delivery has settled (the
footer line states the outcome), and the template chips wrap inside the strip instead of
overflowing past the frozen window width.

## Release audit repairs (2026-11-22)

The follow-up to the independent audit makes recording opt-in for new history
journals and makes journal consent authoritative on restart. Diagnostics preview
and export scrub credential fields even in older stored lines. A capture queued
during model loading keeps its original foreground target and reports any
refusal on Review even after model loading completes.
The update feed check preserves locally staged and restart-required states.
Verification on Windows passed 1,127 workspace tests (20 ignored), 269 web
tests, strict Clippy and the standalone native check. The release build
passed the private-desktop launch and close smoke after a nonactivating
status reveal. Physical clipboard, terminal and model testing remain open.

History clearing retains the previous journal as a backup and discloses that
in the confirmation. Diagnostic recording turns off immediately and reports a
failed preference save. The Windows packaging release mode signs staged
executables before manifest generation, verifies the Ed25519 manifest signature,
then signs and verifies the installer. See the [packaging guide](tools/packaging/README.md).

## November 15 verification

Build `build-cc5a762-20261115T152631` staged the November 15 changes. Its run
passed 1,102 workspace Rust tests with 20 ignored, 260 web tests, 52 Python
evaluation tests, strict Clippy and formatting. The real LFM3-1.7B-Q8_0 suites
passed 9/9 default and 24/24 edit cases. [November 13 baseline verification](docs/evidence/verification-2026-11-13.md).

## Model and prompt state

The catalog pins llama.cpp b12359. Ling 3.0 tiny Q4 (5.34 GB) is the first-run
recommendation for accuracy, with LFM3 1.7B Q8 (1.85 GB) offered as a smaller
option for lower-VRAM hardware; Qwen3.8 2B/4B remain alternatives. The default
recommendation is separate from saved model paths and explicit sampling-preset
application. Correction uses the constrained-JSON adapter (`lfm3::supports`) for
every job whose verified GGUF chat-template hash matches LFM3 or Ling, including
owner instructions. Other supported templates retain their existing route.
[The prompt contract](docs/contracts/PROMPT-ENGINEERING-REVIEW.md) owns wire
behavior; [dated verification](docs/evidence/verification-2026-11-13.md) owns
measured results and remaining semantic limitations.

## Permanent Adversarial Test Suites

Three permanent adversarial test suites safeguard these invariants against regressions:
- `crates/stet-core/tests/challenger_stress.rs`: Stress tests paragraph deletion rejection (including leading paragraphs), paragraph collapse rejection, extreme newline clamping, ordered list / link-vs-image / `~bold~` unauthorized delimiter guards, and markdown delimiter punctuation edge cases.
- `crates/stet-desktop/tests/adversarial_challenge.rs`: Concurrency races on `ProfileLease` (16-thread race), rapid sequential lease acquire/release cycles, deep startup paths up to 1024 units, and hotkey retry/reconfigure backoff.
- `crates/stet-native-tests/tests/challenger_stress_fallback.rs`: Non-UIA clipboard fallback edge cases (empty text, password protected, target loss on foreground switch or process exit, copy timeout, mid-transaction sidecar hang/crash refusal during fallback `replace`, and provenance verification).

## Canonical Documentation
- `README.md`: End-user overview and quickstart
- `crates/stet-core/README.md`: Core invariants and admission rules
- `crates/stet-native/README.md`: Native boundary and clipboard fallback
- `crates/stet-desktop/README.md`: Desktop lifecycle, telemetry, and shortcuts
- `docs/STATUS.md`: Detailed chronological project status and evidence logs

## Correction preview (2026-11-14)

The LFM3 structured adapter answers in one JSON object, so the engine used to discard
every streamed delta and hand the host the whole chunk at once: a correction that took
4.7 s showed nothing until the end, then the complete text. `lfm3.rs` now decodes the
reply's `text`/`notes` value as it arrives and emits only text no later delta can change
(an incomplete escape, a partial wire alias or a possible alias separator is held back),
restoring wire aliases and source breaks exactly as the final decode does. Frames
therefore append and never revise, their concatenation is the admitted text, and the
`errors` portion plus the model's own trailing whitespace are never shown. Every unit previews
optimistically; if a whole-object attempt is refused and falls back to a line-by-line retry, a
reset replaces the provisional preview with the admitted prefix before the retry. Spelling Only is a word map merged
across two views and still arrives as one chunk. Invariants and tests:
[crates/stet-core/tests/stream_preview.rs](crates/stet-core/tests/stream_preview.rs),
`crates/stet-engine/src/lfm3.rs` unit tests and
`context_tests::lfm3_preview_arrives_in_frames_that_only_ever_append`.

## Session repairs (2026-11-14, second pass)

- **Correction preview** — see the section above; the LFM3 adapter now streams decoded text.
- **Fallback evidence** (`crates/stet-native/src/transaction.rs`) — a window-only control is
  still admitted on window and process identity, but the record no longer presents the
  captured range, selection and document as freshly observed matches. `FallbackSource`
  distinguishes `ReadBack` from `WindowOnly`, and the window-only branch writes
  `admitted_on_window_only`, `content_carried_from_capture`, `document_reread: false`,
  `selection_reread: false` (plus the focused-identity comparison when one existed). The
  fabricated `window_stable: true` is gone; `RuntimeEvents` counts `admitted_on_window_only`
  and keeps `window_stable` for older logs. Pinned by
  `stet-native-tests::challenger_stress_fallback::non_uia_fallback_records_window_only_evidence_and_refuses_on_focus_loss`.
- **The two documented gates now pass** — `cargo fmt --all --check` (the three
  `crates/stet-desktop/src/main.rs` hunks from the previous session were unformatted) and
  `cargo clippy --workspace --all-targets -- -D warnings`
  (`crates/stet-desktop/src/review.rs` used `map_or(true, …)` instead of `is_none_or(…)`).
- **Open, needs an owner decision** — the live config still launches
  `.runtime/backends/llama-b12110-…/llama.exe` while `artifact_catalog.rs` pins `b12359`.
  The saved path predates the pinned build and the app never compares the two. `b12359` was
  smoke-tested here (`.runtime/scratch/probe-b12359.ps1`: health in 5 s, a constrained JSON
  completion returned `{"ok": true}`, clean stop), so switching the executable in Settings is
  safe; it was left alone because the desktop app was running and owns that file.

## Session repairs (2026-11-15)

- **Prompt & LFM3 refinement** (`crates/stet-core/prompts/base-v1-full.txt`, `crates/stet-engine/src/lfm3.rs`):
  Removed `"If the text is already correct, return it unchanged."` from `base-v1-full.txt`
  (updated `BASE-V1-FULL` SHA-256 in `crates/stet-core/tests/tasks.rs`), removed the stale
  `errors` JSON key wording from `Task::Dictation`, kept fragment preservation consistent in
  `Task::ExistingNotes`, tightened `REVIEW_CHUNK_BYTES` from `600` to `400`, removed dead
  preview/schema helpers, extracted `OwnedBackend::lfm3_previewed_completion`, and added
  unit/context tests (`lfm3.rs`, `context_tests.rs`).
- **Desktop `Enter` & focus restoration** (`crates/stet-desktop/src/hotkeys.rs`, `main.rs`,
  `web/app.js`, `web/tests/interactions.test.mjs`): Allowed foreground activation on
  `WM_HOTKEY`, added Win32 `activate_window` + `"stet://review-focus"` on `show(&app)`,
  unified `pending_capture` load/cancel helpers, added `focusReviewNeutral()` and
  close/minimize blur in `web/app.js`, filtered disabled/hidden/inactive controls in
  `enterOwnedByControl`, and added 7 JS + 3 Rust `silent_tests` regression cases.
- **Live telemetry observation**: With `build-cc5a762-20261115T152631`, live logs confirm
  progressive token streaming and working edits (`job 3`, `job 6`), though `LFM3-1.7B-Q8_0`
  at `temperature: 0.0, top_k: 1` can still occasionally emit valid verbatim JSON with zero
  edits on short informal/imperative inputs (`job 4` in `corrections.jsonl`, `242` input
  tokens, `67` completion tokens, `finish_reason: "stop"`). Live `config.v2.json` still
  points to `llama-b12110`.

## 2026-11-17: product naming drops the version suffix

- **Name is "Stet"** in all buyer-facing copy (Amr's direction). Removed "Stet 2" from `README.md`, `assets/fresh/README.md`, `assets/adapted/README.md`, the adapted promo source, and the Gumroad page and description.
- **Promo lockup** carried a separate `<div class="lockup-ver">2</div>` with a divider beside it, so a text search for "Stet 2" missed it in all three promo projects. The divider and version element are removed in `promo-2026-11`, `promo-paper-v2` and `promo-paper-v3`.
- **Re-rendered `promo-paper-v2`** (the cut the site serves) to MP4 and WebM, and rebuilt its poster from frame 19.5 s. A frame diff against the previous render confined the change to a 14x19 px region at the lockup. The new MP4 is 9.7 MB against 6.6 MB before, and the WebM 7.8 MB against 3.5 MB, from current encoder defaults; size was accepted over re-encoding, which would soften the text edges.
- **Live cover carried the old label.** The Gumroad image cover (slot 1) read "STET 2" in its eyebrow and its "STET 2 · WINDOWS 10 & 11 · GPLV3" footer, while the square thumbnail was already clean. Fixed in `App Marketing/Gumroad/covers/stet-cover.html` and re-rendered with the new `tools/render-stet-cover.mjs` (Playwright channel chrome, 2x PNG archive, 1280x720 JPEG at quality 92); new cover id `05d93cd9af51e64551f8f3bea3d0a46b`. The thumbnail still says "WINDOWS & MACOS" while the product is Windows only, which is a separate claim to settle.

## 2026-11-17: integrated V2 promo attempt

- Built `assets/promo-v2-integrated/` as an alternative to the paper cut: the archived V1 project's seven beats, cut points and interactive motion (hook wave, live typing, F9 press, scan-line correction, walking rails) are preserved, but every mockup is rebuilt as a live V2 app surface in the dark app palette (`#0a0b0d` / `#e0ad78`) with real Review/settings details and no version suffix.
- Delivered `stet-promo-v2-integrated.mp4` / `.webm` / poster plus the editable HyperFrames source and a README. `hyperframes check` passed with 0 errors, measured −20.1 LUFS / −2.8 dBTP, and both genuine captures are byte-identical to `assets/screenshots/`.
- This is an unreleased attempt. The site and Gumroad still serve the paper cut; wiring this file in stays Amr's decision.

### 2026-11-17: promo revision 2 after Amr's review

- Replaced the older DESIGN.md palette in `assets/promo-v2-integrated/` with the app's exact `web/style.css` tokens: bone `#d9d2c4` is the warm headline accent, amber `#e0ad78` is confined to affordances, and the Review diff uses the app's real red/green backgrounds.
- Removed both floating screenshot reveals. The demo beat now stays entirely in the animated Review window; the settings beat keeps its walking marker and adds a return sweep so it never holds still.
- Fixed the detached F9 focus ring, the three-line wrap of "Main UI Workspace", the settings rail overflowing the canvas, and the row dimming. `hyperframes check` reports 0 errors and 0 layout findings; re-rendered MP4 (4.1 MB), WebM (2.2 MB) and poster, −20.1 LUFS / −2.8 dBTP.

## 2026-11-20: startup recovery and LFM3 pipeline fixes

- Committed `889bc49` (`fix: resolve startup conflict and pipeline bugs`) with the core pipeline, startup recovery, and `docs/contracts/PROMPT-ENGINEERING-REVIEW.md` updates. Pre-existing `2026-11-17` promo notes in `context.md` (plus untracked `assets/promo-*` and `.runtime/`) were left uncommitted in the working tree.
- **Startup recovery (`startup.rs`, `state.rs`, `tray.rs`, `main.rs`, `web/`)**: distinguished known older Stet Run entries (`"stale"`) from foreign `"conflict"` entries, allowed the tray startup toggle to enable `"stale"` entries by auto-retargeting to the running executable, and added compare-and-swap `"startup_replace"` in Settings with `registered` target context.
- **LFM3 correction & integrity (`stet-core/src/correction.rs`, `stet-engine/src/lfm3.rs`, `stet-engine/src/lib.rs`, `stet-desktop/src/main.rs`)**:
  - Replaced LFM3 review `errors`+`text` schema with single-key `draft` -> `corrected` JSON and updated progressive preview.
  - Applied `repeat_penalty = 1.0` on LFM3 Review/Notes (`lfm3_previewed_completion`) while leaving `repeat_penalty` unset (`None`, GGUF default) on Spelling word-map requests.
  - Stripped stray mid-document `\u{feff}` BOMs, preserved ordinals/abbreviations in `sentence_boundaries`, enforced `SPELLING_MAX_WORDS = 48` chunking splits, prevented `each_line` splitting on `structured_notes`, replaced substring no-op checks with `is_chunk_noop`, added `has_prompt_or_identity_leak`, and added `OutputLengthAnomaly` (`check_output_length_integrity`) with custom/additional/structured-notes exemptions and LFM3 whole-to-chunk fallback.
- **Verification**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, 262 web tests (`node --test crates/stet-desktop/web/tests/*.test.mjs`), `tools/release/test-startup-target.ps1`, and live `llama-b12359` (`LFM3-1.7B-Q8_0.gguf`) regressions (9/9 default, 24/24 `lfm3-edit-cases.json`, and 6 real-log replay cases with `error: None`, zero prompt/BOM leaks, and zero truncation/refusal) all passed.
- Release build, shortcut/startup retargeting, and live backend cutover to `llama-b12359` follow from `889bc49`.

## 2026-11-21: LFM3 FullCorrection recall and Spelling null-echo fixes

- **Diagnosis from live `corrections.jsonl` (lines 113–119 on `build-889bc49`) + 3-round live `llama-b12359` ablations**:
  - `LFM3-1.7B-Q8_0.gguf` runs with thinking explicitly disabled (`--reasoning off --reasoning-budget 0`, and `stream.rs` refuses reasoning deltas); enabling `--reasoning on --reasoning-budget 256` was ~3.5x slower (3.1–3.9 s/chunk) and still missed typos.
  - Default `FullCorrection` missed typos/capitalization/terminal punctuation (28/64 = 44% across 6 real-log checks) because `889bc49` removed explicit sentence capitalization/punctuation rules, added a fragment clause (`Keep short headings...`) as the sole example, and sent compact `{"draft":"..."}` JSON without a colon space (fusing `":"` onto opening lowercase/non-ASCII tokens).
  - Keeping `repeat_penalty = 1.0` and `REVIEW_CHUNK_BYTES = 400` outperformed `repeat_penalty` `1.03`/`1.05`/`1.1` (which caused synonym/entity drift like `stores -> shops`, `Hy4 -> Hy5`) and `250B`/single-sentence chunking.
  - Also caught a latent `Route::Spelling` bug: at `SPELLING_MAX_WORDS = 48`, LFM3 echoed literal `"null"` strings from the `{"word":null}` input map, and `spelling()` substituted `"null"` into output (`applied isd unclear` -> `applied null unclear`).
- **Fixes (`crates/stet-engine/src/lfm3.rs`, `docs/contracts/PROMPT-ENGINEERING-REVIEW.md`)**:
  - Updated `review_system(Task::FullCorrection)` to a tighter proofreading prompt that explicitly requires fixing typos/swapped/extra/fused/split letters, sentence capitalization, and terminal punctuation while scoping fragment preservation to standalone colon labels and scores (`"Name:"`, `"10/10"`).
  - Serialized Review user JSON with a space after the colon (`review_user_json`: `{"draft": "..."}`), lifting real-log recall from 44% (28/64) to 86.5% (64/74) with 0 extra latency, 5/5 label safety, and L108 multiline safety.
  - Lowered `SPELLING_MAX_WORDS` from `48` to `24` and guarded `spelling()` against literal `"null"` placeholder echoes unless the source word starts with `"nul"`.
  - Added unit tests `spelling_ignores_literal_null_placeholder_echoes` and `review_draft_json_uses_spaced_key_value_separator`.
- **Verification**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, 262/262 web tests, `tools/release/test-startup-target.ps1`, live `correction-regression` (9/9 default, 24/24 `lfm3-edit-cases.json`), and live `prompt-matrix` (47/49 admitted; 0 refusals on Spelling/Full/Rewrite/Dictation/ExistingNotes).

## 2026-11-21: Ling default model, constrained JSON adapter, and UI/UX polish

- **Ling constrained-JSON adapter (`crates/stet-engine/src/lfm3.rs`)**: added `LING_TEMPLATE` (`ef75b06f1e94e0cabb4608d53bd07ac5c68345f8a816c80d2a246f64a65b9c92`) to `lfm3::supports()`. Previously, Ling fell through to the legacy bare-prose prompt without `WireText` protection aliasing, `Route::Spelling` word-map, or `chunk::plan` CRLF restoration (causing `15/24` regression failures, `39/49` matrix admissions, and live `\n` → `\n\n` `LayoutMismatch` refusals). With the constrained-JSON pipeline enabled, Ling passes **33/33** (`9/9` default + `24/24` `lfm3-edit-cases.json`) and **47/49** on `prompt-matrix` (`0` refusals on `spelling`, `full`, `rewrite`, `dictation`, `notes_existing`, and `professional/multiline`). Remaining observed Ling caveats (Arabic+French unicode translation on `"مرحبا بالعالم."`, occasional dropped phrase `"for code tasks"`, `2/49` bullet-notes refusals) are noted alongside its higher English typo/brand-preservation fidelity.
- **Default catalog recommendation (`artifact_catalog.rs`, `tests/`, `README.md`, `UI-CONTRACT.md`, `web/`)**: promoted `LING_MODEL_ID` (`"ling-challenger"`, `Ling-3.0-tiny-UD-Q4_K_XL.gguf`, 5.34 GB) to `ModelRole::Recommended` and index `0` in `MODELS`; moved `LFM3_MODEL_ID` (`LFM3-1.7B-Q8_0.gguf`, 1.85 GB) to `ModelRole::Challenger` as the lower-VRAM option.
- **UI/UX fixes (`index.html`, `dev.html`, `style.css`, `app.js`, `interactions.test.mjs`)**:
  - Left-clicking a `.change` word opens `#editor` directly (`editSegment`); right-clicking (`contextmenu`) opens `#actions` (`openMenu`); `.change` cursor updated to `pointer`.
  - Added header Settings button (`#app-settings` SVG cogwheel) in `.app-controls` beside `?` (hidden while inside Settings).
  - Added an above-the-fold `Keep loaded: On/Off` toggle button (`#model-keep-loaded-btn`, `toggle-keep-loaded`) in `Settings -> Models`, synced with `models.correction.keep_loaded`; disabled `#correction-idle` and `#chat-idle` inputs with explicit auto-release-off notes while `keep_loaded` is active.
  - Shortened the clipped `#chat-settings-model` placeholder (`"Inherits correction"`).

## 2026-11-22: capture press always answers on Review, and the pane stops drawing a focus ring

- **Wrong surface after a capture press (`main.rs`)**: a panel press only selected Review on the
  paths that reached `capture_view` at capture time, so a refused capture, a replacement retry, and
  a capture queued behind a settings-initiated model load all brought the window forward on the
  settings page the owner had left open (reproduced live: F9 with no live selection from
  Settings → window appeared on Settings with only a status-line reason). `select_review_for_capture`
  now selects Review when the worker accepts a `capture`/`retry_capture`/`load_on_capture` press,
  including a pending press taken inside the load loop; silent presses are unchanged, and a
  navigation made after the press is not overridden. The duplicate capture-time selections were
  removed because the press-time selection covers them.
- **Refusal banner (`web/views/review.mjs`)**: a refused capture never mints a job, so the review
  banner was suppressed (`job !== 0`) and the reason lived only in the status line. The banner now
  states "Nothing was applied" with the recorded capture reason; host failures that are not
  correction operations (a model load) still never paint the empty review as refused.
- **Yellow window edges (`web/app.js`, `web/style.css`)**: `focusReviewNeutral` focuses the review
  pane after every capture so Enter-to-replace has an owner. Once the page had seen keyboard input,
  Chromium matched `:focus-visible` on that pane and the global accent rule drew a 2px amber
  outline around the whole review document, which reads as a yellow border around the window (the
  report's "text window opens highlighted sometimes"). Neutral focus now passes
  `focusVisible: false`, and `.review-document:focus-visible` never paints the accent ring.
- **Tests**: `operation_tests::every_panel_capture_press_answers_on_review`, JS
  `neutral focus never asks the review pane for a focus ring`,
  `a refused capture with no correction states its reason on Review`, and the structural guard for
  the pane's focus rule. `cargo fmt --all --check`, `cargo clippy --workspace --all-targets
  --locked -- -D warnings`, `cargo test --workspace --locked` and 269 web tests pass; verified in
  the real WebView2 through CDP: hidden Settings + refused capture → Review with the banner, live
  selection + Enter → `Replacement verified.`, and no accent outline while `#review` held
  `:focus-visible`.

## 2026-11-23: clipboard preservation & runtime-bound control signature rules

- **Clipboard preservation (`crates/stet-native/src/clip.rs`, `crates/stet-desktop/src/main.rs`)**:
  - `REGISTERED_BYTE_FORMATS` expands the safe HGLOBAL registered byte format allowlist (Chromium metadata, `vscode-editor-data`, `PNG`/`image/png`/`JFIF`/`GIF`, `text/html`/`text/plain`, `UniformResourceLocator`/`W`, Shell/DropEffect/`FileName`/`W`, Mozilla URL/clipdata, `Clipboard Viewer Ignore`) while keeping OLE proxies (`DataObject`, `Ole Private Data`) as `FormatClass::Unsupported` so `GetClipboardData` never fetches them.
  - `Snapshot::require_restorable` uses best-effort preservation (preserving standard + allowlisted registered/Chromium formats and newer-copy protection while skipping non-allowlisted/unrendered formats with `partial_clipboard_restore` / `clipboard_partial_restore` reporting instead of refusing capture or Replace with `unsupported_clipboard_format`), paired with progressive `OpenClipboard` retry/backoff.
  - Clipboard-blocked replacement keeps the proof eligible (`!attempted`) in `main.rs` and updates the user-facing refusal message.
- **Runtime-bound control signature & terminal rules (`crates/stet-native/src/token.rs`, `transaction.rs`, `crates/stet-uia/src/{outcomes,uia}.rs`)**:
  - When a target is bound by `element_runtime_id`, `class_name` may change dynamically in Chromium/WebView2 controls while `element_runtime_id`, `control_type`, and `automation_id` remain invariant.
  - Dedicated terminal images remain blocked at process level; VS Code hosts (`code.exe`, `code - insiders.exe`, `vscodium.exe`) are discriminated via focused UIA terminal surface checks (`xterm*` / `workbench.panel.terminal`) so code editors are allowed while embedded terminals remain refused.

## 2026-11-24: streaming performance & transient backend recovery (`stet-desktop`, `web/`)

- **Transient backend recovery (`crates/stet-desktop/src/main.rs`)**:
  - After a failed `correct` or `converse` (`chat_turn`) attempt with `BackendState::Error(_)`, `main.rs` calls `OwnedBackend::recover_if_healthy()`. When `llama-server` is still alive and passes `/health`, `observe_backend_state` restores `Ready` (`"Model ready."`) and reports a transient retryable reason instead of telling the owner to reload the model.
  - `load_on_capture` checks `backend_matches` (executable, model, context, hardware `LaunchRequest` via `ChatBackendKey`) and `recover_if_healthy()` before stopping/reloading `llama-server`, skipping the 5.3 GB reload when the existing process is healthy and matches the active config.
- **Streaming & polling overhead (`crates/stet-desktop/src/main.rs`, `web/app.js`, `web/tests/interactions.test.mjs`)**:
  - `correct()` coalesces `preview.render(...)`, `shared.view["stream"]` / `streamSequence` updates, and `stet://stream` emission into one 32ms `flush_stream` window (forcing flush on `reset`).
  - `inspect_snapshot` skips `startup_command()`, `startup::SystemRegistry.read()` / `read_approval()`, and `clipboard_recovery_available()` while `is_streaming_view` is true, preserving cached view fields and still computing `streamSegments`.
  - `app.js` replaces `JSON.stringify` stream-preview and `modelRequests` signatures with lightweight field/summary comparisons (`lastStreamPreview`, `requestListKey`), defers off-screen view renders (`renderOffscreen`) only while actively streaming a correction (`Number(state.job || 0) !== 0`), and flushes immediately on view switch (`showView`) or completion.
  - Added `interactions.test.mjs` coverage (`streaming on Review skips off-screen renders and flushes on view switch or completion`); `node --test crates/stet-desktop/web/tests/*.test.mjs` passes 271/271 tests.

## 2026-11-25: StartupApproved autostart, cold-load capture, and guard tuning

- **Autostart (`startup.rs`, `state.rs`, `tray.rs`, `main.rs`, `web/views/settings.mjs`, `tools/release/point-shortcuts.ps1`)**: Inspects `HKCU\...\Explorer\StartupApproved\Run\StetV2` alongside `Run\StetV2`; odd byte 0 surfaces `effective: false, status: "windows_disabled"` instead of falsely reporting enabled, explicit enable resets `StartupApproved\Run\StetV2` to `[0x02, 0..]` with readback/rollback parity, and `point-shortcuts.ps1` warns if disabled.
- **Cold-load capture & settlement (`main.rs`, `web/app.js`, `web/views/review.mjs`)**: Offloads blocking capture inside `"load"`'s `tokio::select!` via `spawn_blocking`, preserves `view["lastFailure"]` on `"load"` settlement when `panel_capture_refusal_shown` is true, clears `backend_key` on `model_unload`, and restricts `offscreenStale` deferral in `app.js` to active correction jobs (`job !== 0`).
- **Edit & native guards (`stet-core`, `stet-engine`, `stet-native`, `stet-uia`)**: Reconciles blank-line density drift and benign fused-list breaks, preserves literal source breaks before multiline protected atoms in `WireText` and streaming `Preview`, clamps BOM + trailing-whitespace reconstruction bounds, restores bounded `WindowOnly` fallback Replace and best-effort clipboard snapshot preservation with `OpenClipboard` retry, discriminates VS Code terminals via focused UIA, loosens `capture_from` origin check to `(foreground_hwnd, foreground_pid)`, and raises capture sidecar budget to 2500 ms with one bounded retry on timeout.
- **Verification**: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (`1,168` passed, `0` failed, `20` ignored), `node --test crates/stet-desktop/web/tests/*.test.mjs` (`271` passed), and `tools/release/test-startup-target.ps1` all exit 0.
