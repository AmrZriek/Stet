# 05 — Test Map: `tests/` + `scripts/` → V2 Rust test suite

Status: DRAFT
Purpose: classify every V1 test file and harness (PORT / DROP / REPLACE / MIGRATE),
extract the invariants worth re-creating as Rust tests, and specify what the V2
suite and CI gate must contain.

## Sources

All line numbers are V1 as of 2026-09-13 and drift; the quoted text is the durable key.

| Ref | Citation | Distinguishing text |
|---|---|---|
| S1 | `pytest.ini:1-9` | `testpaths = tests`, `markers = live: ... requires a live local llama-server`, `slow:` |
| S2 | `.github/workflows/ci.yml:36-48` | `test-mac:` … `python -m pytest tests/ -v`; `test-win:` job |
| S3 | `tests/conftest.py:98-141` | `def mock_llm_post` — `STRENGTH_KEYWORDS`, `MOCK_STRENGTH_RESPONSES`, `/apply-template` benign default |
| S4 | `tests/conftest.py:143-183` | `def block_model_load` — nodeid allow-list (`TestServerLaunchCommand`, `TestMtpLoadingAndFallback`, `TestAuditEnhancements`, `TestGpuOomFallback`, `test_gpu_`) |
| S5 | `tests/conftest.py:185-208` | `block_native_daemon`, `suppress_first_run_and_update` |
| S6 | `tests/conftest.py:210-247` | `isolate_debug_log`, `isolate_config` (monkeypatches `CONFIG_FILE`, `APP_DATA_DIR`, `MODELS_DIR`) |
| S7 | `tests/conftest.py:249-268` | `mock_osd_show`, `mock_macos_system_tray` |
| S8 | `tests/conftest.py:270-330` | `mock_llm_get`, `artifact_hygiene` (preserves `live_matrix*`, wipes `tests/.artifacts`) |
| S9 | `tests/conftest.py:332-347` | `_cleanup_qt_events_and_gc` — `gc.collect()` after `processEvents()` |
| S10 | `pytest.ini:2` + `tests/test_live_matrix.py:1-45` | opt-in `--run-live` (`BASE|FULL`), `STET_LIVE_MODELS`, `STET_LIVE_JUDGE_URL` |
| S11 | `tests/test_live_matrix.py:47-104` (`SETTING_CELLS`) and `106-199` (`CORPUS`) | setting axis × behaviour corpus, `must_contain` / `must_not_contain` / `smoke` |
| S12 | `tests/test_live_matrix.py:201-215` | `JUDGE_SYSTEM` self-judge prompt (1–5 score + `preserved_meaning` + `introduced_errors`) |
| S13 | `tests/test_live_matrix.py:280-300` | `_judge()` — `temperature: 0.0, top_k: 1, max_tokens: 384` |
| S14 | `tests/test_live_matrix.py:392-400` | judge-hallucination filter: `out_low`, `unverified_claims` |
| S15 | `tests/test_live_matrix.py:401-407` | `judge_ok = judge["preserved_meaning"] and not verified` — gate is NOT the 1–5 score ("perfect outputs scored 1 and 3 in validation") |
| S16 | `tests/test_live_matrix.py:419-437` | `pass_rate`, `mean_score`, `_diff_against` regression/improvement diffing vs `live_matrix_baseline.json` |
| S17 | `tests/test_hallucination_real_llm.py:1-8` | `THESE TESTS CALL THE ACTUAL LLM and are slow` |
| S18 | `tests/test_hallucination_real_llm.py:30-140` | `REAL_TEST_CASES` with `min_drift` / `max_drift` / `heavy` that are **never asserted** |
| S19 | `tests/test_hallucination_real_llm.py:175-215` | `for i, case in enumerate(REAL_TEST_CASES[:10])` — only 10 of 20 cases; prints results |
| S20 | `tests/test_hallucination_real_llm.py:200,270,340` | `assert len(results) > 0` — the only assertions in the file |
| S21 | `tests/test_hallucination_real_llm.py:160-166` | `is_model_running()` probes `http://localhost:8080/health` with `timeout=0.1` and `pytest.skip`s — suite emits **vacuous passes** |
| S22 | `tests/test_model_manager_mock.py` (82 tests) | e.g. `test_session_has_http_adapter_with_pool_8`, `test_has_lock`, `test_has_signals`, `test_gpu_launch_command_has_reasoning_budget` |
| S23 | `tests/test_app_coverage.py:1` | `Coverage expansion tests for stet/core/app.py` |
| S24 | `tests/test_full_coverage.py:1` | `Comprehensive integration tests targeting uncovered branches in Stet.` |
| S25 | `tests/test_wiring.py:1-2` | `Source-level wiring assertions` |
| S26 | `tests/test_crash_prevention.py:9-12` | `_handle_hotkey_fired should use _is_window_alive() instead of direct isVisible() call` |
| S27 | `tests/test_update.py:1` | `Unit tests for the AppUpdateChecker version comparison logic` + 10 `read_text()` source-text greps |
| S28 | `tests/test_ci_gate.py:18-30` | asserts `"continue-on-error: true" not in text` and `"test-win" in text` |
| S29 | `tests/test_qt_gc_fixture.py:1-4` | `Regression guard for the autouse Qt cleanup fixture` |
| S30 | `tests/test_hotkeys.py:1` | `Hotkey tests — compatibility, lifecycle, edit widget, stress, and manual edit` |
| S31 | `stet/core/app.py:235-253` | `def compute_hotkey_diff(old, new) -> tuple[list[str], list[str], list[str]]` |
| S32 | `stet/core/app.py:217-233` | `def parse_hotkey_string(combo)`, `_VK_MAP`, `_MOD_MAP`, `MOD_NOREPEAT` |
| S33 | `stet/core/app.py:318-330` | `def _is_terminal_or_ide(hwnd)` — "Ctrl+C would send SIGINT and kill a running process" |
| S34 | `stet/core/clipboard.py:25-36` | `class UiaCapture`, `MAX_TEXT_LENGTH = 50000` (`clipboard.py:22`) |
| S35 | `stet/core/clipboard.py:245-290` | `_wait_for_modifiers_released(timeout_sec=0.20)`, `_send_ctrl_chord` |
| S36 | `stet/core/text_utils.py:44-70` | `build_user_protection_re(terms)` — whole-term matcher; cap `200` |
| S37 | `stet/core/text_utils.py:1150-1249` | `_chunk_text_by_sentences(text, max_words) -> list[tuple[str, str]]` |
| S38 | `stet/core/text_utils.py:1049-1055` | `_ABBREVIATIONS`, `_INITIAL_RE = ^[A-Z]\.$` |
| S39 | `stet/core/text_utils.py:1073-1141` | `_split_oversized_fragment(sent, sep, max_words)` |
| S40 | `stet/core/text_utils.py:697-757` | `recover_sentinels(corrected, expected)` |
| S41 | `stet/core/text_utils.py:19-34` | `_INLINE_HAZARD_RE` (code fences, inline code, `https?://｜ftp://｜ssh://｜file:///`) |
| S42 | `stet/core/text_utils.py:688-689` | `_INLINE_SENTINEL_RE`, `_INLINE_SENTINEL_CAPTURE_RE` |
| S43 | `stet/core/text_utils.py:1382-1469` | `_REWRITE_MARKER_RE = <<<START>>>…<<<END>>>`, `_extract_rewritten_sentence` |
| S44 | `stet/core/text_utils.py:1724-1737` | `_REFUSAL_PATTERNS`, `_is_refusal_or_empty` |
| S45 | `stet/core/text_utils.py:1774-1800` | `_NO_CHANGE_PHRASES`, `_is_no_change_declaration` |
| S46 | `stet/core/text_utils.py:1049`, `1063-1072`, `1150-1249` | abbreviation merge inside `_chunk_text_by_sentences` |
| S47 | `stet/core/text_utils.py:188-211` | `_COMPILED_THINKING_PATTERNS` / `_COMPILED_UNCLOSED_PATTERNS` (`stet/llm/utils.py`) |
| S48 | `stet/core/text_utils.py:913-970` | `_remove_introduced_duplicate_sentences`, `_loses_meaningful_repetition` |
| S49 | `stet/llm/model_manager.py:383-419` | `_get_session()` persistent `requests.Session` with `HTTPAdapter(pool_maxsize=8)`; `close_session()` |
| S50 | `stet/llm/model_manager.py:428-437` | `_slot_tokens()`, `_request_timeout(max_tokens)` = `max(60, min(300, 15 + tokens/tps))`, tps 100 cuda / 12 cpu |
| S51 | `stet/llm/model_manager.py:1347-1370` | `_recycle_server()` single-owner CAS `_recycle_in_progress` |
| S52 | `stet/llm/model_manager.py:1372-1402` | `ensure_context_for_tokens(token_count)` — per-slot invariant |
| S53 | `stet/llm/model_manager.py:575-1310` | `load_model()` — GPU-OOM single CPU retry, flash-attn fallback, ctx derivation, `--n-gpu-layers` clamp |
| S54 | `stet/llm/model_manager.py:466-489` | `_build_correction_messages()` — one message shape for patch + streaming |
| S55 | `stet/llm/model_manager.py:490-552` | `_warmup_prompt_cache()` — `max_tokens=1`, `cache_prompt=True`, one POST per slot |
| S56 | `stet/llm/utils.py:13-38`, `40-119` | `_model_size_billions`, `_find_mtp_draft_model`, `_supports_mtp` |
| S57 | `stet/llm/utils.py:272-374` | `query_free_vram_mb`, `estimate_model_vram_mb`, `suggest_gpu_layers`, `VRAM_RESERVE_MB = 768` |
| S58 | `stet/llm/gguf_info.py:63-267` | `_read_gguf_binary` streaming parser, `_is_reasoning_capable`, `read_gguf_info`, `get_gguf_info_cached` |
| S59 | `stet/core/history.py:23-48` | `class UndoToken` (`is_expired`, `consume`), RAM-only |
| S60 | `stet/core/history.py:66-86` | `CorrectionHistory.add()` gated on `_enabled and _consent_granted` |
| S61 | `stet/core/config.py` (via `tests/test_config.py:93-200`) | threshold migration/reset to `[0.45, 0.75, 0.97]`, rewrite-prompt generation migration |
| S62 | `stet/constants.py:17` | `APP_VERSION = "1.5.0"` |
| S63 | `stet/constants.py:132-151` | `LLAMA_BACKEND_VERSION = "b10639"`, `LLAMA_BACKEND_HASHES`, `RECOMMENDED_MODEL_*` |
| S64 | `scripts/eval_matrix.py:1-12` | `Run a small live correction matrix across correction strengths` / `--offline` |
| S65 | `scripts/eval_punct_ab.py:1-30` | `A/B harness for the deterministic trailing-punctuation restore` (two sites, monkey-patch toggles) |
| S66 | `scripts/stress_test_samples.py:1-6` | `26 detailed multi-mode test scenarios` (emails, texts, code blocks, URLs, logs, markdown tables) |
| S67 | `scripts/eval_stress_test.py:1-10` | TPS/latency/prompt-token tracking per model |
| S68 | `tests/benchmark_patch_matrix.py:1-10` | `Matrix benchmark: chunk-size × pre-filter × text-length × error-density` |
| S69 | `tests/benchmark_patch.py:1-40` | `MODES`, `LENGTHS`, `TEXT_TYPES`, `CHUNK_SIZES`, `WORKERS`, `mock_post` — "Benchmarking the chunking architecture" |
| S70 | `tests/fixtures/__init__.py:1-12` | `build_all(out_dir: Path) -> dict[str, Path]` — malicious/benign ZIP fixtures |
| S71 | `scripts/debug_chunk_loss_e2e.py:1-10` | repro: chunk whose first sentence starts with `The corrected version …` had the phrase deleted |
| S72 | `scripts/debug_version_truncation.py:1-6` | probes "does the pipeline truncate version numbers (1.2.2 -> 1.2.)?" |
| S73 | `scripts/ci_checks/test_doc_anchor_symbols.py:1-20` | doc anchor lint — every `(\`symbol\`, \`path\`)` pair must exist in the target file |
| S74 | `ruff.toml:1-10` | `select = ["E","F"]`, `ignore = ["E402","E501"]`, `line-length = 100` |

## Verdict summary

| Verdict | Files | LOC | Test funcs | Meaning |
|---|---:|---:|---:|---|
| PORT | 24 | 5,887 | 305 | invariant re-created as a Rust unit test |
| PORT/DROP | 10 | 3,888 | 225 | a subset of the file ports; the rest is killed (enumerated in §4) |
| MIGRATE | 6 | 1,969 | 94 | behaviour moves to a Rust **integration** test (needs Win32/process/fs) |
| REPLACE | 15 | 6,675 | 7 | intent moves to the new `eval/` harness (§6) |
| DROP | 45 | 12,638 | 617 | Qt/plumbing/implementation-pinning/coverage-farming/duplicate |
| **Total** | **100** | **31,057** | **1,248** | every `.py` under `tests/` and `scripts/`, including non-test scripts |

Notes on the accounting: the tree contains **82 `.py` files in `tests/`
(25,156 LOC)** and **21 in `scripts/` (6,498 LOC)**; 103 files in total, all 103
are classified below (three are zero-test helpers counted in the infrastructure
row). Measured on this tree: 24 PORT files / 5,887 LOC, and a **DROP mass of
12,638 LOC across 45 files** that exists for no reason other than raising a Python
coverage number (§4).

The V1 suite contains **1,293 `def test_` functions across 85 test modules**, of
which **651 functions live in 32 PyQt6-importing files** — i.e. 50 % of the suite
cannot exist in V2 in any form.

---

# 1. Classification table — `tests/`

Columns: **Loc** / **Tests** (`def test_` count) / **Verdict** / Reason.
Split files list what ports and what dies in §4.

## 1.1 Infrastructure

| File | Loc | Tests | Verdict | Reason |
|---|---:|---:|---|---|
| `tests/conftest.py` | 348 | 0 | REPLACE | Its 12 autouse fixtures are Python-plugin plumbing (S3–S9); the parts that matter — real config isolation, artifact dir hygiene, "never hit a live server by accident" — become harness guarantees in §6, not fixtures. |
| `tests/__init__.py` | 1 | 0 | DROP | Package marker, meaningless in Rust. |
| `tests/fixtures/__init__.py` | 109 | 0 | PORT | Builds malicious/benign ZIP fixtures on the fly: path-traversal member, symlink member, absolute path, benign control (S70: `build_all(out_dir: Path)`). Zip-slip defence must be re-tested in Rust. |
| `tests/live_test.py` | 94 | 0 | DROP | A standalone `requests` script against `localhost:8080`, not collected by pytest (no `test_` prefix). Duplicate of the other four live entry points (§4.4). |
| `tests/verify_ui_live.py` | 84 | 0 | DROP | `Instantiates and exercises all updated Qt components live:` — WelcomeWindow, SettingsDialog/ServerPage, HistoryWindow, installer CompletionPage (`tests/verify_ui_live.py:1-24`, `run_live_ui_verification()` at `:25`). Not collected; manual eyeball tooling for widgets that no longer exist. |
| `tests/benchmark_patch_matrix.py` | 797 | 0 | REPLACE | `Matrix benchmark: chunk-size × pre-filter × text-length × error-density` with `argparse --output results.csv` (S68). Not collected. The axis definitions are worth keeping as chunking-benchmark inputs (D-V2-03); the file is not. |
| `tests/benchmark_patch.py` | 177 | 0 | DROP | Not collected (no `test_` functions); a `__main__` chunk-size × workers × text-type sweep with a mocked POST (S69). Duplicate of `benchmark_patch_matrix.py` and superseded by the chunking benchmark (D-V2-03). |

## 1.2 LLM layer

| File | Loc | Tests | Verdict | Reason |
|---|---:|---:|---|---|
| `test_model_manager_mock.py` | 1669 | 82 | PORT/DROP | ~40 real invariants (prompt shape, chunk caps, GPU-OOM fallback, ctx derivation, timeout math, pipeline losslessness) mixed with ~42 mock-echo/plumbing tests (`test_has_lock`, `test_has_signals`, `test_session_has_http_adapter_with_pool_8`, `test_server_process_is_none`). Ports enumerated in §2.1, kills in §4. |
| `test_llm_utils.py` | 375 | 43 | PORT | Pure functions: model-size parsing, VRAM estimation, MTP detection, thinking/preamble strip, GGUF magic. No Qt, no I/O except tmp files. |
| `test_correction_modes.py` | 513 | 23 | DROP | 23 tests over the `correction_modes` config list + `_rewrite_sentence_chunk` prompt selection, all driven through the conftest strength-keyword mock (`mock_llm_post`, S3). That config list is replaced by the mode/template set in `07-templates.md`; the behaviour is asserted again, better, by the template tests. |
| `test_prompts.py` | 218 | 13 | PORT | Structural prompt-builder invariants: structural-rules presence, mode-awareness, word budget, marker-comment discipline (`_wrap_correction_prompt`, `_STRUCTURAL_RULES`, `_REWRITE_STRUCTURAL_RULES`), the tool-call output rejection. |
| `test_strength_routing.py` | 290 | 12 | DROP | 8 of 12 tests assert that the **mock** returns strength-appropriate text ("Verify each strength produces a different final output"); the routing contract itself is covered by `test_correction_modes` (also dropped) and reappears as a template-selection unit test. |
| `test_repetition_safety.py` | 80 | 6 | PORT/DROP | 2 port (`_remove_introduced_duplicate_sentences` must not delete a duplicate that was already in the original; must not touch user-repeated words in `spelling_only`); 4 are mock-driven acceptance tests for the dropped guards. |
| `test_hallucination_guard.py` | 173 | 11 | PORT/DROP | Port `_hallucination_ratio` semantics as an *observability* function; the threshold-acceptance and dict-prepass-scoping tests die with the guard (D-V2-02). |
| `test_hallucination_real_llm.py` | 394 | 4 | DROP | Replaced. Superseded by the eval harness; see §6.4. |
| `test_marker_extraction.py` | 142 | 17 | PORT | `_extract_rewritten_sentence` / `strip_meta_commentary` preamble handling — but half the cases are preamble-vs-original echo, which is core masking/prompt-safety behaviour. Ports enumerated in §2.1. |
| `test_input_token.py` | 149 | 9 | PORT | `sha256_fingerprint`, canonical selection (CRLF→LF **only**), `CompoundIdentity`, `TargetToken`, `SelectionCapture` — the capture/paste identity contract. |
| `test_llm_worker.py` | 234 | 9 | PORT | `StreamWorker` streaming contract: token→done ordering, error-not-crash, stop mid-stream, watchdog timeout, watchdog cancel on token. |
| `test_llamacpp_wiring.py` | 87 | 3 | PORT | Settings→CLI plumbing: penalty flags and sampling defaults must reach the argv; `tfs_z` must never be sent. |

## 1.3 Text pipeline

| File | Loc | Tests | Verdict | Reason |
|---|---:|---:|---|---|
| `test_text_utils.py` | 263 | 19 | PORT/DROP | Chunking/meta-commentary/no-change detection ports; the conversational-question and `looks_like_prose` heuristics are the thin end of the post-guard layer (D-V2-02) and die. |
| `test_url_masking.py` | 870 | 38 | PORT | The single most valuable file in the suite: masking, sentinel recovery (mangled/bare/underscore variants), docx-shape markdown links, inline code, span recovery, `CorrectionResult` outcome contract, streaming anchor validation. Masking is KEPT and always-on (D-V2-02). |
| `test_chunking_edge_cases.py` | 156 | 14 | PORT | `_chunk_text_by_sentences` boundaries: empty, whitespace-only, paragraph packing, word budget, run-on sub-split, clause-boundary sub-split, reassembly identity, `\r\n`/`\r` normalisation. |
| `test_chunking_sentence_order.py` | 190 | 8 | PORT/DROP | 2 port (abbreviation merge, and abbreviation merge never crosses a blank-line paragraph break); 6 test the dropped hunk guard ("A 1-word typo expanding into a long invented clause is reverted"). |
| `test_protected_terms.py` | 57 | 11 | PORT | `build_user_protection_re`: empty/none, case-insensitive, whole-word (`Stetson` must not match `Stet`), longest-first alternation, punctuation terms (`C++`), multi-word phrases, trim, 200 cap. |
| `test_dict_prepass.py` | 47 | 8 | PORT/DROP | `_edit_dist` (Levenshtein) ports as a utility; `_dict_prepass` case preservation ports as behaviour, but the typo dictionary itself is DROPPED in V2 (`rewrite/README.md` hotspot table: `stet/core/typos.py` 4,391 L "dict pre-pass — DROP"). Re-test only if V2 keeps a deterministic typo pass. |
| `test_templates.py` | 129 | 6 | PORT/DROP | Config-migration invariants for templates (legacy default regeneration, custom-name preservation, ampersand migration, emoji stripping with CJK name preservation). The emoji/CJK sanitisation is UI-string policy; port the migration/identity contracts only. |
| `test_vocabulary.py` | 42 | 5 | PORT | Canonical action vocabulary: exactly three product verbs, chat parameters excluded, culling preserves order. Small and load-bearing for menu/UI naming. |

## 1.4 Core app / pipeline

| File | Loc | Tests | Verdict | Reason |
|---|---:|---:|---|---|
| `test_app_coverage.py` | 2183 | 150 | DROP | The archetype of the noise problem (S23): builds a full `StetApp` and asserts tray-icon colours, menu item text, OSD widgets, `QFileDialog` return values, `QTimer` wiring. Zero Rust equivalents. |
| `test_app_helpers.py` | 175 | 21 | PORT/DROP | Ports `parse_hotkey_string` and the VK/modifier tables; the `WinHotkeyFilter` callback-registration tests die with Qt's native event filter (Rust owns the hook). |
| `test_crash_prevention.py` | 102 | 8 | DROP | All 8 use `inspect.getsource` to assert *source text* (S26: "should use `_is_window_alive()` instead of direct `isVisible()`"). Pins Python implementation; the underlying issue (a dead Qt window handle must not be dereferenced) is a Rust ownership property, not a test. |
| `test_startup.py` | 279 | 14 | MIGRATE | Run-at-startup registry/HKLM + Windows Task Scheduler legacy cleanup + pythonw/Nuitka command construction. Rust integration test against the real registry (temp key) and the real argv builder. |
| `test_hotkeys.py` | 878 | 36 | MIGRATE | Registration retry on `ERROR_HOTKEY_ALREADY_REGISTERED`, debounce window, migration of legacy `hotkey`/`silent_hotkey` keys to `hotkeys`, panel/silent dispatch strength, quit path. The `HotkeyEdit` widget half (≈18 tests) dies with Qt. |
| `test_hotkey_diff.py` | 39 | 4 | PORT | `compute_hotkey_diff(old, new) -> (to_unregister, to_register, unchanged)`, sorted, set semantics (S31). Exact port. |
| `test_log_rotation.py` | 115 | 8 | PORT/DROP | 4 log-rotation tests port (create, rotate at 2 MB to `.1`, replace existing `.1`, survive a vanished file mid-race); the 4 tray-menu tests die with Qt. |
| `test_auto_detect.py` | 237 | 7 | PORT | Model/server auto-detection on disk plus the download-completion poll that triggers first-run flow/model load. |
| `test_boot_autoload.py` | 338 | 11 | PORT | Boot-time load/retry state machine: load when `model_path` set, skip when empty, legacy `ac_same_as_chat` path sync both ways, error-status retry triggers, exponential backoff, max-retry stop, counter reset on success. |
| `test_terminal_capture_guard.py` | 183 | 10 | MIGRATE | Fail-closed contract is a safety invariant (S33): unknown/unreadable identity ⇒ treat as terminal ⇒ never synthesise plain Ctrl+C. Needs a real window/process identity, so integration. |
| `test_tray_model_reload.py` | 85 | 5 | DROP | Tray menu routing and status-label/icon updates; all Qt. |
| `test_frozen_compat.py` | 262 | 18 | DROP | Nuitka/PyInstaller freeze layout, `.vbs` launcher, CUDA DLL list, build metadata. Died with the Python packaging story. |
| `test_remediation_fixes.py` | 259 | 17 | PORT | Response-shape robustness: tool-call unwrapping (single/double quotes, escapes, alternate param names, JSON envelope, truncated), `reasoning_content` fallback, and load-cancellation flags on unload. |
| `test_cli_launch.py` | 306 | 20 | MIGRATE | Single-instance lock + boot logging + excepthoot installation. In V2 this is one Rust integration test over the named mutex and the log file. |
| `test_ci_gate.py` | 36 | 2 | REPLACE | Asserts the *YAML text* of `ci.yml` (S28). Becomes a factual statement in `Cargo.toml`/CI config, not a test (§7). |
| `test_wiring.py` | 61 | 6 | DROP | `Source-level wiring assertions` (S25) — greps Python source to prove which VK is used. Pure implementation pinning. |
| `test_full_coverage.py` | 626 | 21 | DROP | "Comprehensive integration tests targeting uncovered branches" (S24): constructs `StetApp` + `SettingsDialog` + `MainWindow` to touch branches. Coverage farming. |

## 1.5 UI (Qt)

| File | Loc | Tests | Verdict | Reason |
|---|---:|---:|---|---|
| `test_main_window_coverage.py` | 1139 | 91 | DROP | Widget internals, tab order, button focus, chat-bubble HTML, strength combo cycling. |
| `test_main_window_helpers.py` | 316 | 15 | PORT/DROP | Ports the two pure helpers: strength→label mapping and `split_opcodes_by_nl` (difflib opcode splitting by newline: pure delete, pure insert, mismatched counts, consecutive replace). The lifecycle/stress tests die with Qt. |
| `test_ui_fixes.py` | 780 | 31 | DROP | Regression tests for past widget bugs (scrollbar handle contrast, drag-drop mode, list heights, left-arrow icon, grid layout). Nothing survives. |
| `test_welcome_window.py` | 608 | 29 | DROP | Welcome-window widget tree + chat transcript HTML. |
| `test_settings_ui.py` | 354 | 30 | DROP | Settings dialog pages, sidebar nav, drag events, stylesheet strings. |
| `test_ui_settings_save.py` | 33 | 1 | DROP | One widget-level save-path assertion. |
| `test_ui_utils.py` | 45 | 6 | DROP | CSS helpers (`_checkbox_css`, `no_scroll`, `_IgnoreWheelFilter`). |
| `test_window_resizing.py` | 155 | 4 | DROP | `nativeEvent` `WM_NCHITTEST` 8-edge hit testing on 4 Qt windows. Rust will own window chrome; re-test only if V2 hand-rolls hit testing. |
| `test_diff_phase4.py` | 332 | 13 | DROP | Diff view toggle, edit popover, context menu. |
| `test_diff_context_menu.py` | 300 | 10 | DROP | Diff context-menu policy (Keep my original / Never change). |
| `test_diff_interactions.py` | 58 | 1 | DROP | Diff legend widget styling. |
| `test_diff_restore.py` | 210 | 9 | PORT | Pure diff-state engine: hunk→anchor classification, `restore_corrected_anchor` splice, multi-restore round-trip, newline preservation with no orphan spaces, punctuation-exact restore, re-index across renders. |
| `test_freeze_auto_recovery.py` | 413 | 10 | PORT | Server freeze recovery: single-owner CAS on `_recycle_in_progress`, flag cleanup in `finally`, ReadTimeout→recycle→rebind→succeed, no infinite loop, and "a timeout while `/health` is 200 must NOT kill the server". |
| `test_history.py` | 201 | 20 | PORT | History store + undo tokens: round-trip, newest-first, cap trim, corrupt-line tolerance, mark-undone, remove, clear, disabled no-op, identical/empty not recorded, reload persistence, `UndoToken` never writes JSONL / single-use / expiry, consent gating. |
| `test_constants_and_osd.py` | 72 | 8 | DROP | `DEFAULT_TEMPLATES` shape (2) + OSD widget instantiation (6, Qt). The two constant tests are re-expressed by config-schema tests. |
| `test_downloader.py` | 92 | 4 | DROP/PORT | `format_bytes` ports trivially; dialog init and Qt-worker tests die. Tar-symlink rejection belongs to the updater's archive hardening (`test_update` port set). |
| `test_qt_gc_fixture.py` | 39 | 2 | DROP | Guards the conftest Qt-GC fixture (S29) — a Python test-infrastructure test. |

## 1.6 Platform (macOS / Win32 / backend)

| File | Loc | Tests | Verdict | Reason |
|---|---:|---:|---|---|
| `test_macos_support.py` | 322 | 9 | DROP | macOS is out of scope for V2 (blocked on hardware). |
| `test_macos_startup.py` | 83 | 4 | DROP | macOS login-item (SMAppService) automation. |
| `test_macos_update.py` | 89 | 6 | DROP | macOS bundle-safe self-update. |
| `test_clipboard.py` | 268 | 12 | MIGRATE | Clipboard round-trip (unicode/emoji/empty), UIA read bounds (50,000 chars, S34), clipboard sequence number, modifier-release before chord synthesis, cloud-suppression clipboard format registration. Rust integration against the real clipboard. |
| `test_capture_integrity.py` | 66 | 3 | PORT | `UiaCapture` truncation flag at `MAX_TEXT_LENGTH`, exact whitespace preservation (never stripped/collapsed). |
| `test_input_synth.py` | 55 | 2 | MIGRATE | `_send_ctrl_chord` key-down/key-up ordering — must be observed through the real input stack. |
| `test_backend_manager.py` | 242 | 12 | PORT/DROP | Manifest normalisation, backend-failure classification, numeric release ordering (`b10068 > b10016`, "a lexical sort gets this wrong"), verify-binary rejection of non-executable/foreign. macOS/Metal/Rosetta tests die with the platform. |
| `test_backend_edge_cases.py` | 732 | 15 | PORT | Pipeline contract on hostile input: empty/whitespace short-circuit (no HTTP call), prompt-injection-shaped input, unicode-heavy chunk/reassemble, garbage output rejection, few-shot echo rejection, network timeout, mid-request cancellation, GPU-detected-vs-CPU-fallback from log/`/props`/`--list-devices`, `\r\n` preservation. |
| `test_gguf_info.py` | 271 | 16 | PORT | Offline GGUF metadata: field round-trip, legacy `llama.context_length` fallback, reasoning-capability from template, missing keys → `None`, invalid file/missing package → error, cache invalidation on mtime/size change, and "header parse is sub-second without mmap". |
| `test_audit_enhancements.py` | 295 | 9 | PORT | ctx derivation auto/manual, flash-attn fallback, VRAM pre-check warning, `--n-gpu-layers` clamping to free VRAM, multi-mode warmup over all distinct prompts, sentinel-regex behaviour. |
| `test_config.py` | 272 | 14 | PORT | Config migration + threshold hygiene: fresh-install defaults, value preservation, drifted builtin thresholds reset to `[0.45, 0.75, 0.97]`, deliberate custom thresholds NOT reset, non-finite/out-of-range reset, backup-on-corruption (S61). |
| `test_utils_coverage.py` | 153 | 14 | PORT/DROP | Ports `log()` (write, timestamp, append, unwritable path, thread safety) and release-asset ZIP selection (windows/macos name match, fallback-to-any, none). The `friendly_name` suffix tests are trivial. |
| `test_phase1_contracts.py` | 162 | 11 | DROP | IPC wire protocol: 8-byte frame codec, HMAC `stet-hello-v1`, `IPCClient` defaults. The bridge dies in V2; nothing replaces it. |
| `test_native_daemon.py` | 546 | 30 | DROP | Rust↔Python daemon bootstrap, 45-byte handshake layout, request framing/demux. All of it is bridge-only. |

## 1.7 Packaging / release

| File | Loc | Tests | Verdict | Reason |
|---|---:|---:|---|---|
| `test_installer.py` | 826 | 55 | DROP | Tests for `stet/windows_installer_payload.py` — a 1,587-LOC Python-based QWizard installer. Anti-pattern; replaced by an MSI/NSIS artifact with no Python. |
| `test_uninstaller.py` | 155 | 11 | DROP | Same payload family (`stet/uninstall.py`). |
| `test_update.py` | 799 | 55 | PORT/DROP | High-value security hardening ports (SHA256SUMS verification mandatory, refuse unsigned by default, `--allow-unsigned` override, HTTPS-only URLopen + downgrade refusal, tag validation, zip path-traversal/symlink/absolute refusal, `mkdtemp` staging, no raw-exception leakage). Dies: the 10 source-text greps ("`update_app()` must NOT raise NameError", "`_base_pyinstaller_cmd` includes…") and all PyInstaller/Nuitka/updater-helper build assertions. |
| `test_build_metadata.py` | 226 | 18 | DROP | PyInstaller command construction, macOS signing flags, resource-version tuples, build step counting. |
| `test_bump_version.py` | 82 | 4 | DROP | Tests `scripts/bump_version.py`, itself dropped. |
| `test_release_script.py` | 48 | 3 | DROP | Greps `release.ps1` for strings. |

---

# 2. Invariant extraction (PORT verdicts)

Format per entry: **crate · invariant · input → expected**. Inputs are data; shapes
are exact so the test can be written without reading Python.

## 2.1 `stet-core` (pure logic)

### Chunking — `_chunk_text_by_sentences(text, max_words) -> Vec<(String, String)>`
Returns `(chunk_text, separator)` pairs; concatenating `chunk+sep` for all pairs
**must reproduce the input byte-for-byte** (S37).

| # | Invariant | Input → Expected |
|---|---|---|
| C1 | Empty in, empty out | `""`, 100 → `[]` |
| C2 | Whitespace/newlines-only never panics | `"\n\n\n"`, 100 → `[]` or single empty chunk; must not panic |
| C3 | Blank line is the only forced split | `"Line 1.\n\nLine 2.\nLine 3."`, 100 → `[("Line 1.", "\n\n"), ("Line 2.\nLine 3.", "")]` (single `\n` packs) |
| C4 | Reassembly identity | any multi-paragraph input → `concat(chunk+sep) == input` |
| C5 | CR normalisation | `"a\r\nb\r\n\r\nc"` → reassembled `"a\nb\n\nc"` (CRLF/CR → LF, then chunk) |
| C6 | Word budget | paragraph > `max_words` → ≥2 chunks, each ≤ `max_words` words |
| C7 | Run-on sub-split | one 300-word sentence with no punctuation, `max_words=60` → every chunk ≤60 words |
| C8 | Clause-boundary preference | oversized sentence → split at `;` `:` `,` `—` `-` before falling back to whitespace |
| C9 | Digit-led sentence not merged | `"… 1440p …"` / `"1080p"` / `"2026"` after a sentence-ending word must not merge across the period |
| C10 | Abbreviation merge | `"Dr."`, `"e.g."`, middle initial `"John F."`, decimals (`_DECIMAL_PRE_RE = \b\d+\.$`) do not split at the period (S38, S46) |
| C11 | Paragraph barrier for merge | abbreviation merge must **not** cross a blank-line paragraph break (S46) |
| C12 | Regression corpus | the real user "mat scale" document (`tests/test_chunking_edge_cases.py:150-156`) must produce no chunk >60 words and must reassemble exactly |

### Masking / sentinels (KEPT, always on)
| # | Invariant | Input → Expected |
|---|---|---|
| M1 | Hazard classes masked | code fences ```` ```…``` ````, inline `` `code` ``, `https?://`/`ftp://`/`ssh://`/`file:///` URIs, file paths, e-mail addresses each become `__STET_PROTECTED_<n>__` (S41, S42) |
| M2 | Index stability | N hazards → sentinels `1..N` in left-to-right order; masked text has no raw hazard left |
| M3 | URI-at-line-start | `"file:///C:/x"` at position 0 (no preceding space) is still masked |
| M4 | Mixed schemes in one text | `https`, `file`, `ftp`, `ssh` in one string all masked independently |
| M5 | Markdown link protected as one atom | `[text](__STET_PROTECTED_1__)` survives span recovery; markdown link must never be mangled by span-only recovery |
| M6 | Exact restore | `recover_sentinels` on unmodified text returns the original hazards, byte-exact |
| M7 | Mangled restore | underscore-stripped (`_STET_PROTECTED_1_`), case-collapsed, bare `STET_PROTECTED_1`, and `[REF1]` alias all restore to `__STET_PROTECTED_1__` (S40) |
| M8 | No false positives | text containing no sentinel is returned unchanged; `recover_sentinels(text, [])` is a no-op |
| M9 | Unrecoverable sentinel | fully deleted sentinel + no mangled variant ⇒ no recovery attempt (`test_url_masking_missing_sentinel`) — the outcome must be a failure, not a silent paste |
| M10 | Multiple indices | two hazards mangled differently in one text are each recovered independently |
| M11 | Streaming anchor validation | streamed output with duplicated / reordered / missing anchors is rejected |

### Protected terms — `build_user_protection_re(terms)`
| # | Invariant | Input → Expected |
|---|---|---|
| P1 | Empty/`None` → no matcher | `[]`, `None` → `None` |
| P2 | Case-insensitive, whole-word | `["Stet"]` matches `stet`/`STET`/`Stet`; does **not** match `Stetson` |
| P3 | Longest-first alternation | `["New York","New"]` on `"I live in New York City"` → match is `"New York"` |
| P4 | Regex metachar terms | `["C++"]`, `["MegaCorp Inc."]` compile and match literally |
| P5 | Trimming | `["  hello  ", ""]` → matches `"hello"` |
| P6 | Cap | 300 terms accepted without error; effective cap is 200 (S36) |

### Response extraction / meta-commentary
| # | Invariant | Input → Expected |
|---|---|---|
| E1 | Marker extraction | `<<<START>>>X<<<END>>>` → `X`; missing/one-sided/extra-whitespace variants behave deterministically (S43) |
| E2 | Preamble strip with no original | `"Here is the corrected version: X"` with `original=""` → `X` |
| E3 | Preamble echo preserved | original itself starts with `"Okay …"`/`"Sure …"`/`"Here is …"`/`"The corrected version …"`/`"---"` → **prefix preserved** |
| E4 | Preamble strip when original differs | model-added lead-in with non-matching original → stripped |
| E5 | Refusal detection | marker-wrapped "please provide the text", "I didn't receive", "no input detected" → classified as refusal; refusal text is never pasted (S44) |
| E6 | No-change declaration | "the text is already correct", "this text is grammatically correct" declarations are flagged; a real correction that merely mentions correctness is not (S45) |
| E7 | Thinking strip | `strip_thinking_tokens` removes closed and unclosed `<think…>`, `<thinking…>`, `<reasoning…>`, `<thought…>` blocks (S47) |

### Diff engine
| # | Invariant | Input → Expected |
|---|---|---|
| D1 | Hunk classification | hunk → `insert` / `delete` / `replace` / `sentence` / `replace+delete` with the anchors the UI needs |
| D2 | Restore splice | `restore_corrected_anchor(corrected, change)` inserts the original span at the right offset |
| D3 | Multiple restore round-trip | restore N changes in any order ⇒ `original`-equivalent text |
| D4 | Newline discipline | restore never adds orphan spaces and preserves `\n` placement at hunk edges |
| D5 | Punctuation-exact restore | `".", "!", "?"` restores are byte-exact (no smart-quote or ellipsis substitution) |
| D6 | Cross-render re-index | after re-render, `change_at(index)` addresses the same change |
| D7 | Line-endings preserved | CRLF input ⇒ CRLF output through accept and through streaming completion |
| D8 | `split_opcodes_by_nl` | difflib opcodes split by newline: empty line both sides, pure delete, pure insert, mismatched line counts (delete + insert) all produce the documented hunks |

### Hotkeys (pure part)
| # | Invariant | Input → Expected |
|---|---|---|
| H1 | `parse_hotkey_string` | `"ctrl+shift+f9"` → `(MOD_CONTROL\|MOD_SHIFT, VK_F9)`; `"f9"`, `"pause"`, `"alt+space"`, `"win+f10"`, letters, digits, punctuation |
| H2 | `MOD_NOREPEAT` always set | every successful parse has `MOD_NOREPEAT (0x4000)` OR-ed in |
| H3 | Invalid → nil | `(0, 0)` on unparseable input, never a panic |
| H4 | `compute_hotkey_diff` | `{f9,f10} × {f9,shift+f9}` → unregister `[f10]`, register `[shift+f9]`, unchanged `[f9]`; both-empty, empty→X, X→empty; all three lists sorted (S31) |

### Strength / mode / template
| # | Invariant | Input → Expected |
|---|---|---|
| S1 | Label mapping | canonical strength keys → canonical UI labels, legacy aliases (`conservative`, `smart_fix`, `aggressive`) → new names, unknown → passthrough (no crash) |
| S2 | Action vocabulary | exactly the three product verbs are canonical; chat parameters are not; culling removes non-product actions and preserves order |
| S3 | Template migration | legacy default template names regenerated; user-customised names preserved; `&`-style legacy entries migrated; emoji stripped while CJK names survive |
| S4 | Prompt structure | `_STRUCTURAL_RULES` present in correction prompts; rewrite modes get the rewrite variant (formatting-preservation) and **not** the strict sentence-order prohibition; prompts stay inside the word budget |
| S5 | Prompt injection containment | text between `CONTENT_BEGIN`/`CONTENT_END` is declared non-instruction; the model is told not to execute content or emit tool-call syntax |
| S6 | Streaming/patch message parity | both routes build identical message shape (one builder, no second code path) (S54) |

### Mistake/ratio observability (post-guard)
| # | Invariant | Input → Expected |
|---|---|---|
| R1 | `_hallucination_ratio` | identical whitespace-differing text → `0.0`; completely different → `1.0`; monotone in edit size; character-level (not word-level) so a single-char typo fix is well below a grammar rewrite |
| R2 | `_edit_dist` | Levenshtein: `("", "abc")→3`, `("abc","abcd")→1`, `("kitten","sitting")→3` |

### History + undo
| # | Invariant | Input → Expected |
|---|---|---|
| Y1 | Round-trip | `add` then `list` returns the entry |
| Y2 | Ordering | `list` is newest-first |
| Y3 | Cap | exceeding `limit` trims the oldest |
| Y4 | Corruption tolerance | a corrupt JSONL line is skipped, not fatal |
| Y5 | Identity gate | identical original/corrected or empty original is not recorded (S60) |
| Y6 | Consent gate | writes only when `enabled AND consent_granted`; explicit `consent=False` never writes |
| Y7 | Persistence | entries survive a store reload |
| Y8 | `UndoToken` | RAM-only (never creates/writes the JSONL), single-use (`consume` twice → second false), expiry honoured (S59) |
| Y9 | Undo ordering | `mark_undone` / `remove` on a missing id are no-ops returning false |

### Config
| # | Invariant | Input → Expected |
|---|---|---|
| G1 | Fresh install | all defaults present, schema-valid |
| G2 | Migration preserves values | existing user values survive migration |
| G3 | Threshold hygiene | drifted builtin thresholds (`[0.7, 1.0, 1.0]`) reset to `[0.45, 0.75, 0.97]`; a deliberate custom-mode threshold is **not** reset; non-finite/out-of-range reset; valid thresholds idempotent across reloads (S61) |
| G4 | Corrupt config | backed up, then defaults restored |
| G5 | Legacy key migration | `hotkey`/`silent_hotkey` → `hotkeys` list, legacy keys removed, `ac_same_as_chat` path sync both directions |

## 2.2 `stet-llm` (process + HTTP orchestration)

| # | Invariant | Input → Expected |
|---|---|---|
| L1 | Session pooling | one persistent HTTP session per manager; adapter pool size 8; `close_session` idempotent and safe when never created (S49) |
| L2 | Timeout math | `_request_timeout(tokens) = clamp(15 + tokens/tps, 60, 300)`, `tps=100` when backend is CUDA else 12 (S50) |
| L3 | Slot math | `_slot_tokens()` = live `/props` `n_ctx` when known, else configured ctx ÷ `parallel`; `parallel` floors at 1 (S50) |
| L4 | Context invariant | `ensure_context_for_tokens(n)` guarantees per-slot capacity — the invariant is per slot, not per server (S52) |
| L5 | Warmup shape | exactly one warmup POST per parallel slot, `max_tokens=1`, `cache_prompt=true`, sharing the real correction message shape; a failing warmup never fails the load (S55) |
| L6 | GPU-OOM fallback | GPU launch + immediate exit + GPU evidence in the log ⇒ exactly one CPU retry; non-GPU immediate exit ⇒ no retry; unreadable/empty log ⇒ normal failure (no retry) |
| L7 | Flash-attn fallback | launch with flash-attn fails ⇒ retry once with flash-attn disabled |
| L8 | VRAM clamp | requested `--n-gpu-layers` is clamped to what free VRAM minus `VRAM_RESERVE_MB = 768` allows; `file_size_bytes`/layer metadata absent ⇒ ratio fallback; no GPU ⇒ 0 (CPU) |
| L9 | ctx derivation | user-set ctx always wins; untouched default `12800` derives from GGUF `n_ctx_train` clamped into `[2048, 12800]` |
| L10 | Startup model list | options are in the same order as the parse of `llama-server --version` output; the model list is derived non-destructively, with `vocab_only` |
| L11 | MTP | self-draft skipped when the model has no MTP layers; `--spec-draft-p-min` and default 3-tokens-ahead @0.75 appear on the CLI; MTP startup failure falls back to non-speculative **once** |
| L12 | Reason suppression | the launch argv contains `--reasoning off --reasoning-budget 0`; stream/patch request bodies carry **no** reasoning fields (S22) |
| L13 | Length-retry | a `finish_reason=length` with empty content but non-empty `reasoning_content` does **not** trigger a length retry (reasoning burn) |
| L14 | Trailing punctuation | per-chunk restore fires only for single-chunk input; multi-chunk input is reconciled post-reassembly; never duplicates an already-present terminal mark |
| L15 | Rewrite chunk cap | in `rewrite_polish`, a paragraph >250 words splits at sentence boundaries; with per-slot budget <2048 tokens the cap drops to 120 words; ≥2048 keeps the profile cap |
| L16 | Freeze recovery | `_recycle_server` is single-owner via CAS (second concurrent call returns false), clears its flag in `finally`, and is **not** triggered when `/health` is 200 despite the timeout (S51) |
| L17 | No infinite loop | a persistent ReadTimeout on the retry fails gracefully (returns no result) instead of looping |
| L18 | Lossless pipeline | chunk → parallel rewrite → join must never delete text: verbatim echo is identity; a first sentence starting with a preamble-like phrase survives; version numbers (`1.2.2`) survive |
| L19 | Garbage rejection | tokenizer-garbage output, few-shot example echoes, `<|tool_call_start|>[…]` payloads, and no-change declarations are rejected and never become the pasted output |
| L20 | Cancellation | a set cancel event makes `_rewrite_sentence_chunk` return no result mid-request; load cancellation flags are cleared on unload |
| L21 | Output length ceiling | `_MAX_REWRITTEN_CANDIDATE_CHARS = 3000` bounds an accepted rewritten candidate |

## 2.3 `stet-gguf` (metadata)

| # | Invariant | Input → Expected |
|---|---|---|
| F1 | Field round-trip | all parsed fields equal the fixture's stored values |
| F2 | Legacy key | `llama.context_length` read when the modern key is absent |
| F3 | Reasoning capability | template containing `<think`/`<|start_of_thought`/`[think` etc. ⇒ reasoning-capable; template without ⇒ not |
| F4 | Missing keys | absent name/template/context keys ⇒ `None`, no error |
| F5 | Error contract | missing file / invalid magic / package unavailable ⇒ a typed error, never a panic |
| F6 | Cache | same path unchanged ⇒ same instance; mtime bump or size change ⇒ re-read; file deleted ⇒ cache evicted |
| F7 | Performance | header parse completes sub-second without memory-mapping the multi-GB file (streaming reader) |
| F8 | Block count | block-count present/absent/malformed (non-numeric) all handled |

## 2.4 Win32 / clipboard (unit-testable parts)

| # | Invariant | Input → Expected |
|---|---|---|
| W1 | `UiaCapture` contract | `truncated = (len(text) >= MAX_TEXT_LENGTH=50000)`; `text` is never stripped or collapsed; `newline_normalized` reflects CRLF→LF only |
| W2 | Modifier release | before synthesising a chord, a physically-held Shift/Alt/Win is released first; when nothing is held the batch is the plain 4-input form (S35) |
| W3 | Cloud suppression | the clipboard cloud-upload-suppression format is registered on startup |
| W4 | Fingerprints | `sha256_fingerprint` is deterministic hex; canonical form changes **only** CRLF/CR→LF and never strips or collapses whitespace; raw and canonical fingerprints differ for CRLF input |
| W5 | Identity structs | `CompoundIdentity` / `SelectionCapture` / `TargetToken` carry all captured fields incl. dual fingerprints; an unsupported platform returns a no-op identity rather than failing |

## 2.5 Updater (security-critical)

| # | Invariant | Input → Expected |
|---|---|---|
| U1 | Checksum mandatory | missing `SHA256SUMS.txt` ⇒ refuse; asset not listed ⇒ refuse; hash mismatch ⇒ abort with clean message |
| U2 | Unsigned override | an explicit `--allow-unsigned` bypasses only the missing-file refusal |
| U3 | HTTPS only | `http://` asset URL ⇒ refuse **before** the request; a redirect that lands on `http://` ⇒ refuse |
| U4 | Tag validation | malformed tags (path separators, whitespace, `..`) are rejected before any URL is built |
| U5 | Archive hardening | ZIP with `../` members, symlink members, absolute-path members ⇒ refuse before extraction; benign ZIP extracts |
| U6 | Staging | a fresh `mkdtemp` per run, never a fixed shared path |
| U7 | Error hygiene | a urllib failure surfaces a clean message, never the raw exception repr |
| U8 | Version ordering | `parse_version` handles `X.Y.Z`, `X.Y`, `vX.Y.Z`, `Release_vX.Y.Z`; ordering by major/minor/patch; equality |
| U9 | ZIP-safe extraction | `_safe_extract` allows a member whose target equals the destination root and rejects traversal (also `test_installer.py:test_safe_extract_allows_target_equals_dest`) |

## 2.6 Boot / disk state

| # | Invariant | Input → Expected |
|---|---|---|
| B1 | Boot loads when configured | `model_path` set ⇒ a load is started |
| B2 | Boot skips when empty | `model_path` empty ⇒ no load, no error |
| B3 | Retry triggers | retry scheduled on *any* failure status (`not found`, `Server exited`), not just one |
| B4 | Backoff | second retry delay > first |
| B5 | Retry cap | after max retries no further retry is scheduled |
| B6 | Reset | on success the retry counter resets |
| B7 | Auto-detect | GGUF/server discovered on disk ⇒ config updated; nothing found ⇒ no change |
| B8 | Download completion | a completed download poll triggers exactly one follow-up action (first-run flow or model load) |
| B9 | Log rotation | create on first write; rotate to `.1` above 2 MB; replace an existing `.1`; survive the file vanishing between check and rotate; timestamped; append-only; unwritable path never raises; concurrent writers never corrupt |

---

# 3. Invariant extraction (MIGRATE verdicts)

These need real OS resources; they are Rust **integration** tests, not unit tests.
Each runs single-threaded (one global hotkey/clipboard/singleton owner) and is
excluded from the default `cargo test` profile on CI runners that lack a desktop
session (see §7).

| # | Test target | Invariant | Setup → Expected |
|---|---|---|---|
| I1 | `stet-win32::hotkey` | registration retry on `ERROR_HOTKEY_ALREADY_REGISTERED` (1409); a fixed number of retries then a user-visible warning; never panic | temp process, register an already-owned combo → retries, then a single warning |
| I2 | `stet-core::hotkeys` | debounce: two registration calls inside 500 ms ⇒ the second is skipped; forced registration (settings save) bypasses the window; a call after the window is allowed | call seq `t=0, t=100ms, t=600ms` with force on the third |
| I3 | `stet-core::hotkeys` | legacy config keys migrate to the `hotkeys` list, once, without duplicating entries |
| I4 | `stet-core::dispatch` | silent-mode hotkey dispatches a correction with the profile's strength and auto-pastes without a panel; panel-mode hotkey carries the profile strength into the window |
| I5 | `stet-core::singleton` | second launch exits 0 without creating a window; boot writes a start line with timestamp to the app log; a crash during boot is logged and re-raised |
| I6 | `stet-win32::capture` | terminal guard fail-closed: `hwnd` null/0 → not-terminal (nothing to kill); stale hwnd with pid 0 → not-terminal; `OpenProcess` `ERROR_ACCESS_DENIED` → **terminal**; other open error → not-terminal; handle opens but the image name is unreadable → **terminal**; any inspection exception → **terminal** |
| I7 | `stet-win32::capture` | terminal refusal path never synthesises plain Ctrl+C — only the Shift+Ctrl+C safe chord may be sent — and it sets a refusal flag that produces terminal-specific hint text |
| I8 | `stet-win32::clipboard` | round-trip exactness for ASCII, unicode, emoji (astral plane), mixed, and empty strings |
| I9 | `stet-win32::clipboard` | UIA read requests at most 50,000 chars; a selection at/over the limit reports truncated |
| I10 | `stet-win32::input` | `_send_ctrl_chord("c")` emits key-down Ctrl, key-down C, key-up C, key-up Ctrl in that order; `"v"` likewise; modifier-release batch precedes when a modifier is physically down |
| I11 | `stet-core::startup` | run-at-startup toggle writes/removes the correct registry value with the correct command string; legacy scheduled task is cleaned up and an exception during cleanup does not propagate |
| I12 | `stet-core::updater` | end-to-end install from a local HTTP(S) fixture: refusal on missing hash, success with matching hash, refusal on `http://`, refusal on traversal ZIP, staging in a fresh temp dir |
| I13 | `stet-core::backend` | real binary verification: reject missing file, non-executable file, foreign-architecture binary; accept the real `llama-server.exe` |

---

# 4. Kill list — what dies and why

Total: **43 DROP files / 12,460 LOC / 617 test functions**, plus enumerated
subtests inside the 10 PORT/DROP files. Five categories, in descending order of waste.

## 4.1 Coverage-farming suites (the biggest single block)

| File | Loc | Why it is noise |
|---|---:|---|
| `test_app_coverage.py` | 2183 | Its own docstring says it: "Coverage expansion tests" (S23). 150 tests construct a full `StetApp` and assert tray icon colours, menu labels, timer wiring, `QFileDialog` returns. 100 `mock.assert_called*` assertions and 6 private-attribute assertions pin the Python call graph, not behaviour. |
| `test_full_coverage.py` | 626 | "Comprehensive integration tests targeting uncovered branches" (S24). Branch-touching as a goal. |
| `test_main_window_coverage.py` | 1139 | Same pattern for the Qt main window; asserts widget identity, tab order, HTML strings. |
| `test_ui_fixes.py` | 780 | 31 regression tests each pinned to a specific past widget tweak (scrollbar contrast, list heights, arrow icon, grid vs form layout). Any Qt rewrite invalidates all of them; V2 will not be Qt. |
| `test_strength_routing.py` | 290 | 12 tests, 8 of which assert the **conftest mock** returns a different canned string per strength — the mock's echo, not the product. |
| `test_correction_modes.py` | 513 | Same mock-echo pattern across a config list that V2 replaces wholesale (`07-templates.md`). |

## 4.2 Implementation pinning / source-text assertions

| File | Loc | Evidence |
|---|---:|---|
| `test_crash_prevention.py` | 102 | 9 `inspect.getsource` calls; asserts `_handle_hotkey_fired` "should use `_is_window_alive()` instead of direct `isVisible()`" (S26) and that a `try/except` exists. Testing that code *contains* a construct is not a test. |
| `test_wiring.py` | 61 | "Source-level wiring assertions" (S25): greps which VK constant the Python uses. |
| `test_update.py` (≈14 of 55) | — | "Source-level guard: the version-compare block must define both …", "must NOT raise NameError", "`_base_pyinstaller_cmd` includes all shared PyInstaller flags", "build.py's macOS datas tuple must no longer reference the removed entry". Greps `read_text()` for code text. Rename a local variable and the suite fails while the product is unchanged. |
| `test_ci_gate.py` | 36 | Asserts the CI YAML text contains a job name and does not contain a string (S28). |
| `test_qt_gc_fixture.py` | 39 | Tests the test fixture (S29) — infrastructure testing infrastructure. |
| `test_frozen_compat.py` | 262 | Asserts packaging layout constants and that `startup.vbs` is "copied to the portable directory". |
| `test_build_metadata.py` | 226 | 18 tests over generated PyInstaller command lists. |
| `test_release_script.py`, `test_bump_version.py` | 130 | Grep `release.ps1` / exercise a dropped script. |
| `test_prompts.py` (2 of 13) | — | `getsource`-adjacent: asserts a specific rule string is present in a prompt and that "both routes share one prompt builder" — the latter is a *design* claim, better held by a single shared function. |

Counted across the suite: **14 `getsource` calls, 60 `read_text()` source-grep uses,
220 `mock.assert_called*` assertions, 41 private-attribute equality assertions, 21
widget-collection-index assertions.** None of these can fail for a reason a user
would care about.

## 4.3 Dead-code tests (the code they test is deleted)

`test_native_daemon.py` (546 L / 30 tests), `test_phase1_contracts.py` (162 L / 11)
— named pipe `\\.\pipe\stet_ipc_v2`, 8-byte BE frame codec, HMAC `stet-hello-v1`,
45-byte handshake layout, request demux by id. The bridge dies in V2 and nothing
replaces it (`rewrite/README.md`: "Rust owns the whole process"). Testing a protocol
that no longer exists has negative value: it inflates the LOC count and hides the
real coverage.

Same category: `test_installer.py` (826 L / 55), `test_uninstaller.py` (155 L / 11)
test a 1,587-LOC Python QWizard installer that V2 replaces with a real installer
artifact; `test_macos_*` (494 L / 19) test a platform that is explicitly out of scope.

## 4.4 Duplicated suites

- `test_diff_phase4.py` (332) / `test_diff_context_menu.py` (300) /
  `test_diff_restore.py` (210) / `test_diff_interactions.py` (58) — 900 LOC over one
  feature, of which only the pure engine (`test_diff_restore.py`) has a Rust future.
- `test_window_resizing.py` (155) re-tests `nativeEvent` hit-testing already covered
  in `test_main_window_coverage.py` / `test_welcome_window.py` / `test_settings_ui.py`.
- `benchmark_patch.py` (177) vs `benchmark_patch_matrix.py` (797) vs
  `scripts/benchmark_chunk_size.py` (168) vs `scripts/benchmark_optimal_settings.py`
  (135): four chunk/settings harnesses, none of which produces a comparable number.
- `scripts/eval_matrix.py` (3,587) vs `scripts/eval_spelling_matrix.py` (67) vs
  `scripts/eval_stress_test.py` (487) vs `tests/test_live_matrix.py` (465) vs
  `tests/test_hallucination_real_llm.py` (394): **five** live-eval entry points,
  5,000 LOC, no shared corpus, no shared scoring, no shared artifact schema. This is
  the single clearest expression of the "massive dead/redundant code" complaint.
- `test_macos_support.py` overlaps `tests/test_clipboard.py` and
  `tests/test_input_synth.py` on the chord/round-trip contracts.

## 4.5 Mock-echo tests (assert the stub, not the product)

`tests/conftest.py:98-141` installs an **autouse** fixture that answers any
`localhost` chat-completions POST with one of three canned strings chosen by
keyword-matching the system prompt (S3). Any test that asserts a correction result
under that fixture asserts the fixture. The worst offenders:
`test_strength_routing.py::test_mock_returns_*` (3 tests whose names say it),
`test_correction_modes.py::test_rewrite_chunk_uses_mode_prompt_override`,
`test_model_manager_mock.py`'s `test_sends_minimal_post_with_cache_prompt` family
(those test the *request shape*, which is legitimate — the distinction is whether the
assertion is on the outgoing request or the incoming canned reply).

Additionally, the allow-list in `block_model_load` (S4) keys on node ids
(`TestServerLaunchCommand`, `TestMtpLoadingAndFallback`, `test_gpu_`) — a test that
silently depends on its own class name to disable a global mock is a maintenance
trap that has already been patched four times.

Every enumerated subtest killed inside a PORT/DROP file is listed in §1 — the
authoritative list is the "Reason" cell, not a second table.

---

# 5. Harness audit — `scripts/` (6,478 LOC)

`pytest.ini:4` excludes `scripts` from collection (`norecursedirs … scripts`), so
none of this is gated today. It is 21 % of the repo's test-side code and produced no
comparable result.

| Script | Loc | Verdict | Reason |
|---|---:|---|---|
| `eval_matrix.py` | 3587 | REPLACE | The largest single file on the test side. Live matrix across strengths with `--offline` mode; superseded by the eval harness (`08-eval-harness.md`). 3,587 LOC is a signal that the axis definitions, corpus and reporting all live in code rather than data. |
| `eval_stress_test.py` | 487 | REPLACE | Instruction-following + TPS/latency/prompt-token tracking (S67). The metric set is right; the file is a script with `argparse` and print output — the eval harness must own this. |
| `eval_punct_ab.py` | 438 | DROP | A/B harness that **monkey-patches production functions to toggle them** (S65: patch site 1 in `model_manager._rewrite_sentence_chunk`, site 2 in `_apply_post_fixes`). Measuring a behaviour by mutating the code under test proves nothing about the shipped path; the punctuation-restore contract ports instead (§2.2 L14). |
| `summarize_punct_ab.py` | 79 | DROP | Aggregates the above. |
| `stress_test_samples.py` | 165 | REPLACE | "26 detailed multi-mode test scenarios covering text formats (emails, texts, code blocks, URLs, logs, markdown tables)" (S66). This is the corpus skeleton for the eval harness — the *data*, not the script, is what carries. |
| `benchmark_chunk_size.py` | 168 | REPLACE | Imports PyQt6, builds a `StetApp`-adjacent harness around `ModelManager`. The chunk-size question is `bench/`'s job (D-V2-03). |
| `benchmark_optimal_settings.py` | 135 | REPLACE | Launch-argv sweep with `psutil`. Feeds the same decision. |
| `eval_spelling_matrix.py` | 67 | REPLACE | A smaller spelling-only matrix; duplicate axis with `eval_matrix.py`. |
| `debug_chunk_loss.py` | 137 | REPLACE | Probes three named hypotheses (H1 dedup fires on verbatim text, H2 false-positive dedup, H3 the per-chunk word-ratio gate accepts a dropped sentence). Excellent method, wrong home: chunk-loss is an eval-harness regression class. |
| `debug_chunk_loss_e2e.py` | 112 | REPLACE | The real repro behind the preamble-strip defect (S71). Must survive as a named corpus case in the harness. |
| `debug_version_truncation.py` | 95 | REPLACE | Probes "does the pipeline truncate version numbers (1.2.2 → 1.2.)?" (S72). Becomes a unit test (C-group) plus a corpus case. |
| `capture_ui.py` | 43 | DROP | Screenshot helper for a Qt window. |
| `smoke_test_build.py` | 202 | DROP | Runs a Nuitka-compiled `Stet.exe` and checks config load. No Python build in V2. |
| `bump_version.py` | 91 | DROP | Rewrites `stet/constants.py` `APP_VERSION` + README badge + release URLs. |
| `apply_backend_edit.py` | 96 | DROP | Edits constants.py/build.py/config.json/`benchmark_backend_version.ps1` to bump the llama.cpp backend. V2 should derive the backend pin in one place (see `04-rust-inventory.md`). |
| `macos/verify_bundle.py` | 276 | DROP | macOS bundle verifier; platform out of scope. |
| `ci_checks/test_build_artifacts.py` | 42 | 1 | REPLACE | Assertions about produced artifacts. Artifact verification belongs in the release pipeline, not a Python check. |
| `ci_checks/test_defender_scan.py` | 25 | REPLACE | Triggers Windows Defender. Release-pipeline step. |
| `ci_checks/test_e2e_launch.py` | 104 | REPLACE | Launches the built app and probes it. Belongs in the release pipeline as a real smoke job. |
| `ci_checks/test_doc_anchor_symbols.py` | 149 | DROP | Doc-anchor lint (S73) for V1 docs that are being deleted. This spec set deliberately carries quoted text alongside `file:line` (README convention), which is the durable form; the lint's own motivation is removed. |

---

# 6. The two live harnesses being replaced

Both are being replaced, and the reasons are the requirement source for the new
eval harness (`08-eval-harness.md`).

## 6.1 `tests/test_hallucination_real_llm.py` (394 L, 4 tests) — DROP

**What it is.** Four tests that call a running llama-server and *print* measurements
(S17). Its only assertions are `assert len(results) > 0` and
`assert "spelling_only" in all_results` (S20). It cannot fail for a quality reason.

**Defects, precisely.**

1. **Selection: it does not select.** `test_real_llm_typo_fixes` slices
   `REAL_TEST_CASES[:10]` (S19) — the first ten cases, which happen to be the
   easiest (all "simple typo" cases, `max_drift 0.3`). The interesting categories
   (wrong-word, grammar, multiple fixes, heavy edits) are never run by that test.
   `test_full_regression_run` runs all 20 but asserts nothing about them.
2. **The oracle is dead data.** Each case carries `min_drift` / `max_drift` (S18) and
   these are **never read** — the script computes `drift` and prints it. So the
   "expected drift band" is decoration, and no case can fail.
3. **It measures the wrong quantity.** `_hallucination_ratio(input, output)` measures
   *change*, not *correctness*. A correct heavy rewrite has high drift; an unchanged
   wrong output has zero drift. `test_find_optimal_conservative_threshold` then finds
   the threshold that makes the most outputs merely *differ* from their inputs — a
   threshold sweep with no ground truth. Worse, this is the tuning procedure behind
   the guard that V2 drops (D-V2-02), so its output is not even useful history.
4. **Strength argument is wrong.** Both threshold tests call `correct_text_patch`
   with one strength and then compute the ratio with `strength="spelling_only"`
   (S19–S20 region: `_hallucination_ratio(case["input"], result.strip(), "spelling_only")`
   in the `full_correction` test). Normalisation therefore differs from the pipeline's.
5. **Skip or vacuous pass, never a signal.** the fixture skips when
   `http://localhost:8080/health` does not answer within 0.1 s (S21) — which is the
   normal case — so in CI this file always "passes" without touching a model.
   Selecting it by hand gives printed text, not a verdict.
6. **Not comparable over time.** Results are printed, never persisted, never keyed to
   a model or a settings cell. Two runs cannot be diffed.

**Consequence for the new harness.** A live test MUST score *correctness against a
labelled expectation*, MUST persist a machine-readable artifact keyed by
(model, settings, case), and MUST be able to fail.

## 6.2 `tests/test_live_matrix.py` (465 L, 1 test) — REPLACE

**What it is.** A genuinely better design than 6.1 — an opt-in matrix over a
settings axis × a behaviour corpus with deterministic gates and a model judge, plus
baseline diffing (S10–S16). It is replaced because of four concrete flaws, all of
which the new harness must fix.

1. **The judge is the model under test.** `_judge()` asks the same server (only
   `STET_LIVE_JUDGE_URL` overrides) to grade its own output (S12, S13). The file
   already documents the consequence: "Guard against judge hallucination (observed on
   small QAT models: fixed ORIGINAL typos reported as 'introduced')" (S14) and "small
   -model scores are noisy (perfect outputs scored 1 and 3 in validation)" (S15).
   Self-judging a 2B model with a 2B model is not measurement. **Requirement:** the
   judge is either a fixed, larger, separately-pinned model, or scoring is
   deterministic (canonical-form comparison against labelled output).
2. **The pass gate is a rubric, not an expectation.** A case passes when
   `must_contain`/`must_not_contain` hold AND the judge says `preserved_meaning` and
   lists no *verifiable* introduced error (S15). The `must_contain` strings are
   substrings, not canonical text: `must_contain: ["The", "definitely", "occurred"]`
   passes as long as those substrings appear anywhere. There is no case-level
   expected output, so two models can pass the same case with different texts and the
   diff is meaningless. **Requirement:** each case carries a labelled canonical
   expectation (or an explicit "any of these" set), so a case's pass/fail is
   reproducible without a judge.
3. **Comparison across runs is unsafe.** `_diff_against` compares
   `(model, setting, case)` → `passed` (S16), and the run wipes "noisy" state it does
   not preserve. `pass_rate` is computed over whichever case subset ran
   (`smoke=True` cases in base mode, the full corpus only with `--run-live=full`), so
   a base-mode run and a full run produce different `pass_rate`s for the same cell
   and the baseline diff reports phantom regressions. `mean_score` averages the noisy
   1–5 judge number, which the file itself disqualifies as a gate — it is retained as
   a ranking signal, which is exactly the kind of number that should not drive a
   regression decision. **Requirement:** identical case set per mode, a stated case
   count, and a comparison signature (model hash + quantisation + backend build +
   sampling cell + corpus version) stored in the artifact so mismatched runs are
   refused rather than diffed.
4. **Sampling-axis cells are not hermetic.** Setting cells mix *request* parameters
   (`correction_temperature`, `top_k`, `min_p`, penalties, `seed`, kv cache type)
   with *server-relaunch* parameters (`disable_mtp`, `disable_flash_attn`) in one
   dict (S11), and the manager cache key only includes `server_kwargs` (S11:
   `sig = (model_path, json.dumps(SETTING_CELLS[cell_name]["server_kwargs"]))`). Two
   cells that differ only in request parameters therefore share one server and rely on
   per-request overrides being re-read — while the cell's `overrides` are applied to
   the config *after* load, so any code path that cached a parameter at launch reads
   the previous cell's value. **Requirement:** split the axes explicitly — a
   `server_flags` axis (relaunch, one cell each) and a `sampling` axis (per-request,
   asserted to reach the request body).

**What the new harness must keep from it:** the deterministic `must_contain` /
`must_not_contain` gates as a cheap pre-filter; the per-case `similarity` number as a
diagnostic; per-case latency; a persisted JSON artifact; an explicit baseline and a
printed regression/improvement list; and opt-in execution that never runs in the
default suite.

## 6.3 Why the results are not comparable today (summary)

| Axis | Today | Needed |
|---|---|---|
| Selection | first 10 corpus cases (6.1); `smoke` subset vs full corpus (6.2) | one pinned corpus + corpus version, same set per mode |
| Judgement | self-judge with a noisy 1–5 score; `must_contain` substring gates; assertions that cannot fail | labelled expectation per case; judge pinned separately or removed; every case can fail |
| Explanation | printed prose each run | persisted artifact keyed by (model, backend, cell, case) + comparison signature |
| Tuning target | threshold that maximises *difference* from input | quality against labelled expectation |
| Model identity | file path string | path + size + sha256 + quantisation + backend build |

---

# 7. Coverage targets for V2

## 7.1 What must exist per crate

### `stet-core` — pure logic, no OS, no process
Target: **the whole of §2.1**, i.e. ≥250 unit tests. All of it runs in
`cargo test` with no fixtures beyond in-memory strings and a temp dir. This is where
the V1 suite's real value was buried, and it is the only category that should be
large.
Required coverage, by module:
- chunking (C1–C12), masking/sentinels (M1–M11), protected terms (P1–P6)
- response extraction / meta-commentary / refusal / no-change (E1–E7)
- diff engine (D1–D8), hotspots: opcode splitting and restore splicing
- hotkey parsing/diff (H1–H4)
- strength/mode/template selection and prompt structure (S1–S6)
- ratio observability (R1–R2)
- history + undo (Y1–Y9), config (G1–G5)
- boot/retry state machine (B1–B8) with an injected clock and an injected loader

### `stet-llm` — HTTP orchestration
Target: **§2.2 (L1–L21)**. Server process control is tested against a **stub
llama-server** (a tiny local HTTP server the test controls: it can answer `/health`,
`/props`, `/v1/chat/completions`, emit a fake log line, and exit on cue). This is
what makes L5–L8, L12–L18 testable at all — V1 could only reach them by patching
`subprocess.Popen` (S4), which is why those tests pin node names.
Also required: an argv golden test — the exact launch argv for a given config,
including `--reasoning off --reasoning-budget 0`, the sampling flags, the context
size, and the gpu-layer clamp.

### `stet-gguf` — §2.3 (F1–F8), fixture files checked into `crates/*/tests/data/`.
A tiny hand-built GGUF with known metadata plus three malformed variants.

### `stet-win32` — §2.4 (W1–W5) as unit tests where the FFI boundary permits
(fingerprints, identity structs, capture struct construction, chord-plan
construction) and **§3 I1, I3–I10** as integration tests.

### `stet-uia-broker` / window layer
No unit tests ported. If V2 hand-rolls window hit-testing or DPI handling it earns
new tests; V1's are Qt-shaped and worthless.

## 7.2 What must never be a CI test

| Category | Why | Where it lives instead |
|---|---|---|
| Anything requiring a loaded GGUF / live llama-server | needs a multi-GB model + GPU; non-deterministic; 10s–minutes per case | `eval/` harness, opt-in, artifact-producing (§6). Never a `cargo test` target. |
| Real global hotkey registration on CI | CI runners have no interactive desktop session; registration can succeed but never deliver | opt-in integration profile (`--features integration`) on a self-hosted/Windows desktop runner |
| Real clipboard read/write on CI | same; the clipboard may be owned by another session | as above |
| Single-instance named mutex | parallel test processes collide by design | explicit serialised integration test, one process |
| Network access (GitHub API, updater download) | flaky, rate-limited, and mutates the environment | local fixture server + `#[ignore]`d real-network smoke |
| Anything that asserts UI text/layout/widget identity | V2 UI is new; such tests pin the wrong thing permanently | visual verification by hand (`impeccable`/browser-style review), not a test |
| Anything asserting source text or that a function "contains" a construct | cannot fail for a user-visible reason | code review / lint |

## 7.3 Test-count budget

| Layer | Target | Rationale |
|---|---:|---|
| `stet-core` unit | ~250 | §2.1; the only place a bug is cheap to catch |
| `stet-llm` unit + stub-server integration | ~80 | §2.2 |
| `stet-gguf` unit | ~20 | §2.3 |
| `stet-win32` unit | ~30 | §2.4 |
| Integration (hotkey/clipboard/singleton/updater/backend) | ~20 | §3 |
| **Total gated `cargo test`** | **~400** | vs 1,293 Python test functions, of which ~300 were load-bearing |
| Opt-in eval (not gated) | corpus of ~40 labelled cases × cells | §6, artifacts only |

---

# 8. CI implications

## 8.1 What today's CI does that must be reproduced

`ci.yml` (S2) runs `python -m pytest tests/ -v` on `macos-latest` and
`windows-latest` on every push/PR to `main`/`master`, and both jobs block the
release (the Windows job is contractually forbidden from
`continue-on-error: true` — S28).

Must survive into `cargo test`:

| Property | Current mechanism | V2 mechanism |
|---|---|---|
| Test suite blocks merge on both target behaviours | `test-win` / `test-mac` jobs, failing pytest | `cargo test --workspace` (Windows job mandatory). macOS is out of scope. |
| A silent green must be impossible | `test_ci_gate.py` asserts no `continue-on-error: true` | Delete the test; the gate is the required-check configuration itself. Stating it in the workflow, not asserting it in code, is the only durable form. |
| Lint gate | `ruff.toml` `select = ["E","F"]`, `line-length = 100` (S74) | `cargo fmt --check` + `cargo clippy -- -D warnings` on the workspace. Keep the "must fail, not warn" posture. |
| Isolation from the developer's machine | `conftest.py` autouse fixtures redirect `CONFIG_FILE`, `APP_DATA_DIR`, `MODELS_DIR`, the debug log and the artifacts dir to `tmp_path` (S6, S8) | Each test crate uses an explicit temp root injected into the config; no test may read a real user config path. Enforced by making the config path a parameter, not a global (this is the single most valuable thing conftest.py did). |
| Live tests never run by accident | `pytest.ini` marker + `--run-live` gate (S1, S10) | Separate binary/feature (`--features live-eval`) plus a distinct cargo target that is not part of `cargo test --workspace`; the default profile must not even compile the live client. |
| Deterministic ordering-independence | implicit (pytest collects alphabetically, but autouse fixtures isolate) | Rust tests are parallel by default; §2 tests must be pure. The ~20 integration tests require an explicit serial harness (a single-threaded binary or a mutex-guarded global). |

## 8.2 What disappears

- **The entire Python toolchain in CI**: `setup-python`, `pip install -r
  requirements-dev.txt`, `cache: pip`. Replaced by a pinned Rust toolchain and
  `cargo` caching.
- **PyQt6 offscreen plumbing**: `QT_QPA_PLATFORM=offscreen`, the `mock_osd_show`,
  `mock_macos_system_tray`, `suppress_first_run_and_update`,
  `suppress_background_welcome_poll`, `_cleanup_qt_events_and_gc` fixtures
  (S7, S9) — five test-infrastructure fixtures that exist only because a GUI
  application runs headless. In V2 the logic under test does not construct a window.
- **`block_model_load` / `block_native_daemon` / `mock_llm_post` / `mock_llm_get`**
  (S3–S5, S8): four global patches whose allow-lists are keyed on node names. A stub
  server + an injected transport makes them unnecessary.
- **`scripts/` as an ungated second test tree** (`norecursedirs … scripts`, S1).
  Its useful data (corpus, stress samples) moves into the eval harness under a single
  versioned corpus; the rest is deleted.
- **`tests/fixtures/builder`** as a generator: the ZIP fixtures become static test
  data committed next to the updater tests (§2.5 U5), or a Rust builder in the test.
- **The Windows/macOS split of the test job.** macOS support is out of scope; the
  matrix collapses to a single Windows job plus optional opt-in eval runners.
- **`test_ci_gate.py`, `test_qt_gc_fixture.py`, `test_wiring.py`** — three files
  whose only subject was the test/CI infrastructure itself.

## 8.3 Gate summary to carry into `PLAN-V2.md`

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # ~400 tests, unit + stub-server + non-UI integration
cargo test --workspace --features integration-serial   # ~20 tests, one desktop session
# NOT in CI: cargo run --bin eval (live model), needs a GPU runner and a GGUF
```

---

# 9. UNVERIFIED

| Item | Why | What would settle it |
|---|---|---|
| Exact `def test_` count per file (used in §1) | derived by regex over `^\s*def test_`; parametrised tests inflate the real collected count (one function can become N cases). Total 1,293 functions is a floor, not the collected count. | one `pytest --collect-only -q` run against V1 before deletion |
| `test_model_manager_mock.py` port/kill split | I read the 82 test names and docstrings, not all 1,669 lines; the ~40/42 split in §1 is a name-level judgement. | re-read `tests/test_model_manager_mock.py:1-1669` when writing the Rust tests |
| `test_auto_detect.py` "duplicate" | two entries with identical 7 test names appear in the tree; I verified the names, not that both files are byte-identical or that one is stale. | `diff` the two files |
| Per-file LOC totals in §1 vs `rewrite/README.md` | README says `tests/` = 25,074; my read of the tree gives 24,668 for `tests/` (my raw count adds `scripts/`). Windows/CRLF counting and the `.artifacts` exclusion explain a small gap. | `wc -l` over `tests/**/*.py` with the same file list |
| Whether V2 keeps any deterministic typo pass | §2.1 `test_dict_prepass` port decision depends on it; `rewrite/README.md` marks `stet/core/typos.py` as DROP but D-V2-02 leaves "the remaining detector layer … under audit". | `specs/01-llm-layer.md` §5 |
| The chunking corpus value of `test_chunking_edge_cases.py::test_chunking_user_reported_mat_scale_document` | I ported the *invariant* (>60 words, exact reassembly) but not the document text itself — the literal is in the file and must be copied as test data. | `tests/test_chunking_edge_cases.py:150-156` |
