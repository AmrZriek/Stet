# Stet V2 Context & State

Stet is a Windows desktop application for local text correction and refinement. Model quality, latency, and application compatibility depend on the selected model, hardware, and target editor.

Start at [current status](docs/STATUS.md) for the active build/verification pointer, [engineering guide](docs/README.md) for work rules, and [retrieval guide](docs/SEMANTIC-INDEX.md) for code-graph and semantic index lookups.

## Crate Architecture

- `crates/stet-core`: Pure protection, Markdown/prose chunking, syntax/XML signatures, layout invariance (`break_runs`), and `reconcile_chunk_breaks`.
- `crates/stet-engine`: `llama.exe` process lifecycle, constrained JSON adapter (`lfm3.rs` for LFM3 and Ling-3.0-tiny), streaming preview, NVML GPU residency checks, and CPU fallback.
- `crates/stet-native`: Windows UIA capture/replace transaction state machine, double-read verification (`MAX_VERIFY_CHECKS = 4`), clipboard snapshot/restore, and `WindowOnly` fallback.
- `crates/stet-native-tests`: Deterministic simulated sidecar (`standin_sidecar`), Gate 1–9 suites, and `challenger_stress_fallback`.
- `crates/stet-uia`: Out-of-process MTA UIA COM helper (`stet-v2-uia.exe`) for `capture`, `focused_signature`, `read_range`, and `select_range`.
- `crates/stet-desktop`: Tauri 2 / WebView2 host (`stet-v2-desktop.exe`), `ProfileLease` single-instance activation, Win32 hotkey pump, tray, telemetry (`events.jsonl`), and `web/` vanilla ES-module UI.
- `crates/stet-store`, `crates/stet-update`, `crates/stet-wire`: Settings/history/diagnostic JSONL store, signed update manifests, and wire framing.

## Active Operational Invariants (2026-12-02)

- **Pipeline & Admission (`stet-core`, `stet-engine`)**: Constrained JSON (`lfm3::supports`) serves both LFM3 and Ling-3.0-tiny; multiline prose tries whole-paragraph first and falls back automatically to `each_line` on layout mismatch while keeping `structured_notes` whole-document. Spelling (`Route::Spelling`) merges independent + contextual passes capped at `SPELLING_MAX_WORDS = 24`. Cancel keeps a healthy `llama.exe` child `Ready` rather than stopping the server.
- **GPU/NVML Residency (`stet-engine`, `stet-desktop`)**: `OwnedProcess`/`OwnedBackend` track `placement` (`hybrid`/`gpu`/`cpu`), `layers_on_gpu`, `cpu_model_bytes`, `gpu_model_bytes`, NVML `process_uses_gpu`, and `is_cpu_degraded()`. `RegisterSuspendResumeNotification` triggers live CUDA rechecks; silent GPU loss transitions `Error(DeviceUnavailable)` while CPU fallback keeps `Ready (CPU)` warnings visible with `Load` enabled.
- **UIA Capture & Clipboard Fallback (`stet-uia`, `stet-native`)**: `uia::capture` recovers `TextPattern` drift on unique UTF-16 matches (`offsets_source: "unique_document_match"`), routes unusable `DocumentRange` / zero-prefix collapsed patterns and unanswered `EM_GETSEL` (`u32::MAX, u32::MAX`) on `Edit` (`50004`) controls to `Outcome::Unsupported` for guarded `capture_via_clipboard`, and preserves `Outcome::Ambiguous` for genuinely repeated selections. `Delivery::proof_consumed` mirrors `captured.consumed`, `observe`/`undo` use a `2500 ms` budget, and content-free `stage` codes flow through `require_selection` -> `parse_refusal` -> `events.jsonl` (`stage_<stage>: 1`).
- **Desktop Lifecycle & Streaming (`stet-desktop`, `web/`)**: `"stet://stream"` emits `streamSegments` in lockstep with `inspect_snapshot` and atomic `reset(&(prefix + corrected))` to avoid flicker; template chips remain switchable during `"Correcting"` via `pending_rerun`; `WindowEvent::CloseRequested` checks `SM_SHUTTINGDOWN != 0` to avoid `tao` line-371 panics; `RuntimeEvents` and `panic.log` redact all user paths and text payloads.

## Hot-File Navigation Map (use `codebase-memory-mcp` or `rg -n`, read `<=150` lines)

| File | Key Symbols / Sections |
|---|---|
| `crates/stet-desktop/src/main.rs` | `parse_refusal`, `explain_capture_failure`, `capture_and_protect`, `inspect_snapshot`, `main`, `mod operation_tests`, `mod silent_tests` |
| `crates/stet-native/src/clip.rs` | `classify_format`, `Snapshot`, `live_publish_text`, `PasteSession`, `mod tests` |
| `crates/stet-engine/src/lfm3.rs` | `supports`, `Preview`, `flush_preview`, `plan_chunks`, `correct_lfm3`, `mod tests` |
| `crates/stet-native/src/transaction.rs` | `NativeSession`, `capture_from`, `capture_via_clipboard`, `observe`, `observe_window_only`, `replace_authorized`, `require_selection` |
| `crates/stet-desktop/web/app.js` | `showView`, `renderReview`, `renderSettings`, `render`, `applyStreamEvent`, `enterOwnedByControl`, `acceptReplacement` |
| `crates/stet-uia/src/uia.rs` | `classify_text_pattern_mismatch`, `classify_em_getsel`, `resolve_capture_element`, `value_capture`, `capture`, `focused_signature`, `read_range` |

## Permanent Adversarial Test Suites & Canonical Docs

- **Adversarial Suites**: `crates/stet-core/tests/challenger_stress.rs`, `crates/stet-desktop/tests/adversarial_challenge.rs`, `crates/stet-native-tests/tests/challenger_stress_fallback.rs`
- **Canonical Docs**: [README.md](README.md), [crates/stet-core/README.md](crates/stet-core/README.md), [crates/stet-native/README.md](crates/stet-native/README.md), [crates/stet-desktop/README.md](crates/stet-desktop/README.md), [docs/STATUS.md](docs/STATUS.md), [docs/STATUS-ARCHIVE-2026-11.md](docs/STATUS-ARCHIVE-2026-11.md)
