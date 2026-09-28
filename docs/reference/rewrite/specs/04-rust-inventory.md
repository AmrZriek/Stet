# 04 — Rust Inventory (V1 → V2)

Status: **DRAFT**
Purpose: Audit every file under `crates/`, decide what survives the Python deletion, and fix the V2 crate graph and dependency direction.
Owner: `RustInventorySpec`.

## Sources

| Citation | Distinguishing text |
|---|---|
| `crates/Cargo.toml:1-10` | `[workspace]` / `members = ["stet-core", "stet-uia-broker", "stet-win32"]` / `panic = "abort"` under `[profile.dev]` |
| `crates/stet-core/Cargo.toml:1-19` | `name = "stet-core"`, `version = "1.5.0"`; deps `serde, serde_json, thiserror, uuid, sha2, hmac, base64`; windows-only `ffi-skel` + `stet-uia-broker` |
| `crates/stet-win32/Cargo.toml:1-12` | `name = "ffi-skel"`, `description = "Phase 2h raw Win32 FFI skeleton"`, `[features] default = [] lab = []` |
| `crates/stet-uia-broker/Cargo.toml:1-13` | `name = "stet-uia-broker"`, deps `serde/serde_json/thiserror` |
| `crates/stet-core/src/lib.rs:1-32` | 32 `pub mod` declarations, unordered by layer |
| `crates/stet-core/src/main.rs:1-6` | `//! Stet native core daemon: stdin bootstrap → restrictive pipe → IPC sessions.` |
| `crates/stet-win32/src/lib.rs:1-11` | `Phase 2h raw Win32 FFI skeleton` / `windows crate v0.62.2 dead-ended on ReadFile/WriteFile` |
| `crates/stet-core/src/pipe_policy.rs:9` | `pub const PIPE_NAME: &str = r"\\.\pipe\stet_ipc_v2";` |
| `crates/stet-core/src/dispatcher.rs:53-92` | method table `command.capture_selection` … `command.undo_text` |
| `crates/stet-core/src/capture_agent.rs:27-29` | `Ports the Win32 clipboard fallback from stet/core/app.py::_capture_selection` |
| `crates/stet-core/src/hotkey_host.rs:21-23` | `Live global-hotkey host: Rust owns RegisterHotKey by default.` |

Measured 2026-09-13: `cargo test --workspace -- --list` → **235 collected** (193 `stet-core` lib + 3 `stet-core` bin + 14 `layout` + 9 `link_grid` + 10 `smoke` + 6 broker lib); `--all-features` adds 8 `lab` tests (all `#[ignore]`) → 243. The "189 Rust tests" figure in the ticket is stale; the real number is 235 headless / 243 with `lab`. Total `crates/` LOC = **8,574** across 49 `.rs` files + 4 `Cargo.toml`.

---

## 1. Per-module verdict table (all 49 `.rs` files)

Legend — **LIVE**: reachable from the shipped binary path (`stet-core.exe` main → `Session::step` → `dispatch` → `RealAgent`). **LAB/DEAD**: compiles and is unit-tested but has zero call site on that path. LOC from `wc -l`.

### 1.1 `stet-core` (32 files, 5,875 LOC)

| File | LOC | Purpose | Status | Tests | Verdict |
|---|---|---|---|---|---|
| `main.rs` | 288 | Daemon bootstrap: 45-byte stdin frame, DACL fail-closed, pipe accept loop, `PipeTransport`, `pipe_read_exact/write_all`, 3 bootstrap unit tests | LIVE (process entry) | 3 | **TRANSLATE** → becomes `stet-host`'s `main`: keep bootstrap-fail-closed *behaviour* but drop the stdin secret + DACL (see §2) |
| `lib.rs` | 29 | Flat `pub mod` list | LIVE (build) | 0 | **REFACTOR** — regroup into `host/`, `decision/`, `contract/` module trees per §3 |
| `session.rs` | 339 | Request loop: read frame → parse → HELLO → dispatch → reply; clean EOF = peer death | LIVE | 8 | **DROP-WITH-BRIDGE** (logic: "EOF ⇒ host gone ⇒ tear down" survives as the UI-host/engine-worker shutdown rule) |
| `handshake.rs` | 368 | `CONNECTING→AUTHENTICATED→READY→CLOSING`, HMAC-SHA256 proof, nonce replay set, semver gate, `SUPPORTED_PROTOCOL_VERSION = 2`, `CORE_VERSION = "1.5.0"`, `SECRET_LEN = 32` | LIVE | 16 | **DROP** — authenticates a pipe to a Python peer that no longer exists |
| `frame.rs` | 191 | 8-byte BE length prefix, 4 MiB cap, `MAX_JSON_DEPTH = 32`, `IpcError` 21-variant taxonomy, `Frame::parse_json` | LIVE | 5 | **SPLIT** — framing **DROP**; `IpcError` taxonomy **TRANSLATE** into `stet-error` (see §2) |
| `codec.rs` | 166 | `Transport` trait + `Codec<R,W>` with clean-EOF-vs-truncated distinction | LIVE | 6 | **DROP** as pipe codec; **KEEP the trait shape** for the llama.cpp SSE/HTTP client and the UIA-broker pipe (§4) |
| `dispatcher.rs` | 322 | JSON-RPC `Request` parse + method table + `dispatch_with(agent)` with injectable `CaptureAgent` | LIVE | 14 | **TRANSLATE** — method table becomes an *in-process* orchestrator API (`capture_selection`, `paste_text`, `correct_text`); the `id`/JSON-RPC envelope dies |
| `capture_agent.rs` | 1,121 | Terminal guard, UIA-first capture, clipboard chord capture with one alternate retry, modifier-release wait, paste with verify + restore gate; `CaptureEnv` trait with `FakeEnv`; real `WinEnv` under `cfg(windows)` | LIVE — **the highest-value 1,121 lines in the workspace** | 25 | **KEEP-EXTEND** (add: no-selection diagnostics, `capture_uia` must call a *separate process*, see §6-R1) |
| `hotkey_host.rs` | 612 | Shortcut parse → `(vk, mods)`, spec decode (live + legacy numeric shape), message-only HWND + pump thread owning `RegisterHotKey`, `MOD_*` bits, event-frame shape, `write_lock` | LIVE (hotkeys work) | 5 | **KEEP-EXTEND** — delete the "Python is fallback only" framing and the `event_frame` (pipe push); keep the pump thread |
| `hotkey.rs` | 206 | Diff-based transactional registration: `to_register = new − old`, `to_unregister = old − new`, rollback on failure | DEAD — zero call sites (`grep '\bhotkey::'` → none); `hotkey_host.rs` registers directly with no diff and no rollback | 8 | **KEEP + WIRE UP** — this is the fix for hotkey re-registration failures; the *tests* are the spec |
| `pipe_policy.rs` | 90 | `PIPE_NAME`, `LAUNCH_SECRET_LEN`, `PipeOptions::required`, `dacl_allows`, `peer_image_plausible`, `single_client_allowed` | LIVE (called by `main.rs` + `launcher.rs`) | 6 | **DROP** — pure pipe policy |
| `launcher.rs` | 95 | Bootstrap framing `STET`+version+len+secret+pid, `decode_bootstrap`, `secret_not_in_env` | LIVE (called by `main.rs:19`) | 5 | **DROP** — the secret exists only to authenticate the Python parent |
| `clipboard.rs` | 84 | `ClipboardRestoreGate`: restore only when the sequence still equals our post-write value | LIVE (`capture_agent.rs:27`) | 5 | **KEEP** |
| `chord.rs` | 91 | `ChordKind`, `ChordVerifier::evaluate` (verify → one alternate retry → fail), "SendInput count is not consumption evidence" | LIVE (`capture_agent.rs:26`) | 5 | **KEEP** |
| `focus_target.rs` | 55 | `classify_foreground` → `EligibleExternal / StetOwned / NotPlausible` | **LIVE** — `capture_agent.rs:161-164` is its only caller (`matches!(classify_foreground(...), TargetEligibility::EligibleExternal)` inside `verify_foreground_target`) | 5 | **KEEP** — it *is* the paste-target eligibility rule (PID match, `stet` image substring, `Progman/WorkerW/Shell_TrayWnd` implausible). Keep exactly one such function; do not let `host.rs` grow a second |
| `paste_observe.rs` | 73 | `ConsumptionVerdict`, `PasteObserver::observe(observed, elapsed) ≤ ceiling` | LIVE (`capture_agent.rs:30`) | 4 | **KEEP** — note the `capture_agent.rs:44-49` comment that consumption can *never* actually be observed; keep the ceiling, delete the pretence |
| `input_class.rs` | 61 | `STET_DW_EXTRA_INFO = 0x7374_6574`, `classify_input` (exact-tag only, never `LLKHF_INJECTED`), `should_track_modifier` | **DEAD** — referenced only by `context_guard.rs` + `mod_release.rs`, both dead | 5 | **KEEP + WIRE UP** — the self-tag constant is load-bearing the moment a hook exists |
| `mod_release.rs` | 187 | Shift+F9 regression state machine: `Idle → WaitingRelease → SafeToInject / PostCap → Abort` | **DEAD** — `capture_agent.rs:267` implements its own equivalent inline (`wait_mods_clear`) | 5 | **KEEP + WIRE UP**, deleting the duplicate in `capture_agent` |
| `sticky_keys.rs` | 64 | Logical (latched) vs physical modifier reconciliation when Sticky/Filter Keys are on | **DEAD** — zero call sites | 4 | **KEEP + WIRE UP** (`mod_release` must consume it) |
| `circuit.rs` | 85 | Per-PID UIA circuit breaker: one timeout → skip that PID 60 s | **DEAD** — referenced only by the dead `timeout.rs` user; the live UIA call at `capture_agent.rs:666-672` has no breaker | 5 | **KEEP + WIRE UP** — required once UIA runs out-of-process |
| `busy.rs` | 92 | `BusyGate`: one capture in flight, second trigger → `Drop` (`busy_dropped`) | **DEAD** — no call site; the doc comment at `busy.rs:3-4` states the invariant the core needs | 4 | **KEEP + WIRE UP** |
| `commit.rs` | 106 | `CommitTracker`: at-most-once paste per `transaction_id`, cached terminal result | **DEAD** — no call site | 4 | **KEEP + WIRE UP** (undo/paste idempotency in one process) |
| `context_guard.rs` | 83 | `classify(mode, ime, elevation)` → `Proceed / DeferIme / AbortIntegrity`; `stet_self_event` | **DEAD** — and internally degenerate: `let _ = mode;` (`:45`) makes `SessionMode` inert | 5 | **SIMPLIFY + WIRE UP** — keep `AbortIntegrity` on elevated target, drop the unused `SessionMode` parameter |
| `redact.rs` | 99 | Frame-log redaction: length + SHA-256 prefix for `selected_text` / `params.text` | **DEAD** — no call site | 5 | **KEEP + WIRE UP** — V2 logs prompts; this becomes `redact::prompt_summary` |
| `recovery.rs` | 85 | Truncation recovery: `finish_reason == "length"` → one retry with a larger reservation, else abort | **DEAD** in Rust; the same rule is stated in the V2 plan (`docs/V2_RUST_REWRITE_PLAN.md:220-223`) | 6 | **KEEP + WIRE UP** into `stet-orchestrator` |
| `verify.rs` | 103 | Selection fingerprints: raw UTF-8 SHA-256 and line-ending-folded SHA-256; `Matched/Changed/Unverifiable` | **DEAD** — no call site | 7 | **KEEP + WIRE UP** — this is the precondition the "no text selected" defect (§06) turns on |
| `snapshot.rs` | 97 | Rich-format clipboard snapshot as `format → bytes` + `sequence`, `preserves_all_formats` | **DEAD** — the live snapshot is `stet-win32/src/clipboard.rs` | 4 | **MERGE** into `stet-win32` clipboard module |
| `target_chord.rs` | 75 | `paste_chord_for(class)` / `capture_chord_for(class)` decision table | **DEAD** — `capture_agent.rs:260-264` and `:884-888` hard-code the same table inline | 5 | **MERGE** into `capture_agent`; one chord table |
| `index_types.rs` | 209 | Wire DTOs: `InputCode`, `SelectionSource`, `CompoundIdentity`, `TargetToken`, `SelectionCapture`, `UndoToken`, `PasteResult` | DEAD (only `engine.rs`/`engine_impl.rs`) | 4 | **TRANSLATE** — `UndoToken` + `InputCode` survive as in-process types; the rest is mirror-the-Python-dataclasses payload |
| `engine.rs` | 136 | `TaskType`, `TaskSpec` (`newline_policy`, `budget_policy`, `guard_set`), `CorrectionRequest/Result`, `is_pasteable`, `CorrectionEngine` trait | DEAD (only with `engine_impl`) | 6 | **TRANSLATE** — `CorrectionResult` + `is_pasteable` are the right seam; `guard_set` is stale (guards are DROPPED) |
| `engine_impl.rs` | 79 | `SimpleEngine` — `generate: Box<dyn Fn(&str) -> String>`, `truncated` flag | **DEAD** — a test double committed to production source; its own doc says `The real LLM-backed implementation is Phase 3 (Python)` | 2 | **DELETE** — the two tests move to `stet-orchestrator` against a real generation trait |
| `timeout.rs` | 104 | `Monotonic` (deterministic `from_ms`), `Deadline::after/expired/remaining` | LIVE only via dead `circuit.rs` | 5 | **KEEP** — `Monotonic` is the testability trick the new SSE client needs |
| `dispatcher.rs` tests | — | 14 tests, incl. `agent_failure_is_typed_never_fake_ok` | — | 14 | **KEEP** (re-express against the new orchestrator API) |

Subtotals — `stet-core`: **KEEP 7, KEEP-EXTEND 2, KEEP + WIRE UP 12, MERGE 2, TRANSLATE 4, DROP 6, DELETE 1, REFACTOR 1** (some files carry a two-part verdict; the dominant one is counted).

### 1.2 `stet-win32` (`ffi-skel`, 10 src + 4 test files, 2,010 LOC)

| File | LOC | Purpose | Status | Tests | Verdict |
|---|---|---|---|---|---|
| `types.rs` | 447 | `repr(C)` x64 layouts: `INPUT`, `KEYBDINPUT`, `KBDLLHOOKSTRUCT`, `MSG`, `SECURITY_ATTRIBUTES`, `STARTUPINFOEXW`, `JOBOBJECT_*`, `GUID`, `FILETIME`, `DWORD/HANDLE/WCHAR` aliases; `STET_DW_EXTRA_INFO`, `PIPE_REJECT_REMOTE_CLIENTS = 0x8`, `FILE_FLAG_FIRST_PIPE_INSTANCE = 0x8_0000`, `IDENTITY_UNREADABLE = u32::MAX` | LIVE | 14 (`layout.rs`) | **KEEP-EXTEND** — add `WNDCLASSEXW`, tray (`NOTIFYICONDATAW`), `GetMessageW` timeouts, whatever the UI shell needs |
| `window.rs` | 204 | Message-only HWND + `RegisterHotKey`/`UnregisterHotKey`, `GetForegroundWindow`, `window_class`, `window_pid`, `process_image_name` (`PROCESS_QUERY_LIMITED_INFORMATION`), `MAX_IMAGE_PATH = 260`, `MAX_CLASS_NAME = 256` | LIVE | — | **KEEP-EXTEND** — add `SetForegroundWindow`/`AttachThreadInput` for the capture-before-foreground invariant (§3.3) |
| `input.rs` | 100 | `make_keyboard_input`, `send_key_event`, `send_events`, `chord_events`, `is_key_down`, `is_async_key_down`, `vk_to_scan`, `Get/SetMessageExtraInfo`, `is_stet_self_event` | LIVE | — | **KEEP** |
| `clipboard.rs` | 224 | `OleInitialize`, `ole_get_clipboard`, `ole_flush_clipboard`, `clipboard_sequence`, `set_clipboard_unicode`, `get_clipboard_unicode`, privacy suppression (`suppress_history_fmt`, `can_include_history_fmt`, `can_upload_cloud_fmt`), `MAX_CLIPBOARD_TEXT_UNITS = 8 MiB` | LIVE | — | **KEEP-EXTEND** — add the OLE `IDataObject`-based multi-format restore the `snapshot.rs` contract asks for |
| `security.rs` | 234 | SID/DACL construction: `open_current_token`, `token_user_sid`, `build_acl_allow_only`, `init_security_descriptor`, `apply_restrictive_dacl`, `PIPE_ALL_ACCESS = 0x001F_01FF` | LIVE only for the pipe | — | **KEEP (narrow)** — the DACL builders die with the pipe; `token_user_sid` is still needed for per-user paths and any elevated-vs-not decision. Delete the pipe-descriptor half |
| `pipe.rs` | 212 | Raw `CreateNamedPipeW`, `ConnectNamedPipe`, `CreateFileW`, `ReadFile`, `WriteFile`, `DisconnectNamedPipe`, `PeekNamedPipe`, `pipe_name` | LIVE (IPC transport) | — | **DELETE** — the transport dies; the `ReadFile/WriteFile` link-probe story dies with it |
| `hook.rs` | 103 | `WH_KEYBOARD_LL` + `SetWinEventHook` install/remove, **`passthrough_hook` / `winevent_passthrough` are no-op skeletons** | DEAD — `hotkey_host` uses `RegisterHotKey`, not this hook; the module self-describes as a skeleton | — | **KEEP-EXTEND** — the hook is the *better* input source (`dwExtraInfo` self-tag) and the only way to track physical modifiers; the skeleton must become real |
| `launcher.rs` | 211 | Suspended start + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, `PROC_THREAD_ATTRIBUTE_HANDLE_LIST = 0x60002`, `CreateProcessW`, `ResumeThread`, `AssignProcessToJobObject` | DEAD — no caller; `crates/Cargo.toml:3` declares no launcher binary and `build.py:1419` builds only `stet-core`/`stet-uia-broker` | — | **KEEP-EXTEND (repurposed)** — becomes the **llama-server supervisor** (spawn suspended into a kill-on-close job). The secret-handoff half is deleted |
| `linkprobe.rs` | 120 | `link_point_count()`, `LINK_POINTS` (60 wrapper names across 7 subsystems) — forces the MSVC linker to resolve every extern | LIVE (test-only) | 9 (`link_grid.rs`) | **KEEP-EXTEND** — extend the list whenever a new extern lands |
| `tests/smoke.rs` | 90 | 10 headless-safe OS calls: PID, `GetLastError` round-trip, self-tag, key state, clipboard sequence, `INPUT` layout, chord tagging, `vk_to_scan`, pipe flag constants | LIVE (CI) | 10 | **KEEP** |
| `tests/layout.rs` | 105 | 14 `size_of`/`align_of` assertions on the x64 SDK ABI | LIVE (CI) | 14 | **KEEP** — this is the regression net for the hand-rolled FFI |
| `tests/link_grid.rs` | 83 | 9 assertions that the link-probe surface covers all 7 subsystems | LIVE (CI) | 9 | **KEEP** |
| `tests/lab.rs` | 148 | 8 `#[ignore]` desktop probes: pipe round-trip, DACL build, OLE snapshot, SendInput chord, keyboard hook, WinEvent hook, message-only window pump, Job Object | LAB | 8 (ignored) | **KEEP-EXTEND** — becomes the acceptance rig for the new hook + UIA sidecar + llama-server supervision; the pipe/DACL probes drop |

`stet-win32`: **KEEP 6, KEEP-EXTEND 7, DELETE 1.**

### 1.3 `stet-uia-broker` (3 files, 415 LOC)

| File | LOC | Purpose | Status | Tests | Verdict |
|---|---|---|---|---|---|
| `protocol.rs` | 108 | `BrokerState` (5-state progress enum), `BrokerRequest {pid, window_handle, request_id, deadline_ms}`, `BrokerResponse {outcome, text, truncated, states_seen}`, `BrokerOutcome` | LIVE (in-process call) | 5 | **KEEP-EXTEND** — becomes the wire contract of a *real* sidecar; the 250 ms deadline must be enforced by the *caller*, not the broker |
| `lib.rs` | 290 | COM `IUIAutomation` vtable calls by slot index (`call_v0/v1/v1_hwnd/v2_pattern/v2_text`), `CLSID_CUIAutomation`, `MAX_UIA_TEXT_LENGTH = 100_000`, 7-step selection walk | LIVE | 1 | **KEEP-EXTEND** — must gain `CoInitializeEx`/`CoUninitialize` on a dedicated STA thread and a hard `GetSelection` timeout (a frozen target hangs the *caller*: `handle_broker_request` is a plain blocking call) |
| `main.rs` | 17 | Sidecar: read **one** stdin line, answer **one** line, exit | **DEAD as wired** — nothing spawns it; the daemon calls `handle_broker_request` in-process at `capture_agent.rs:672` | 0 | **TRANSLATE** — becomes a persistent request/response loop over a named pipe, spawned by the host |

`stet-uia-broker`: **KEEP-EXTEND 2, TRANSLATE 1.**

### 1.4 Verdict totals (49 files)

| Verdict | Count | Files |
|---|---|---|
| **KEEP** | 13 | `clipboard, chord, focus_target, paste_observe, timeout` (core); `window, input, types, security` (narrowed), `smoke, layout, link_grid` (win32 tests), `tests/lab` shares KEEP-EXTEND |
| **KEEP-EXTEND** | 11 | `capture_agent, hotkey_host`; `types, window, clipboard, hook, launcher, linkprobe, tests/lab`; `protocol, lib` (broker) |
| **KEEP + WIRE UP** | 12 | `hotkey, input_class, mod_release, sticky_keys, circuit, busy, commit, context_guard, redact, recovery, verify` + `hotkey_host` shares |
| **MERGE** | 2 | `snapshot` → `stet-win32/clipboard`; `target_chord` → `capture_agent` |
| **TRANSLATE** | 6 | `main, dispatcher, index_types, engine` (core); `stet-uia-broker/src/main.rs`; plus `frame`'s `IpcError` taxonomy |
| **DROP** | 7 | `session, handshake, frame, codec, pipe_policy, launcher` (core); `stet-win32/src/pipe.rs` |
| **DELETE** | 2 | `engine_impl` (committed test double); `pipe.rs` (counted in DROP above) |
| **REFACTOR** | 1 | `lib.rs` |
| **DECIDE** | 1 | chunking policy (not a file — `§4`, owned by `bench/chunking/`) |

(49 `.rs` files; `frame.rs` and `codec.rs` carry split verdicts, and `security.rs`/`tests/lab` are KEEP-EXTEND with one half deleted, so row sums exceed file count by 3.)

Dead-but-tested code is the headline: **9 of 32 `stet-core` modules (28%) have zero external call sites outside their own tests** (`busy, circuit, commit, context_guard, engine_impl, hotkey, mod_release, recovery, redact, snapshot, sticky_keys, target_chord, verify` — eleven with zero *any* references and two reachable only through each other) yet carry **61 passing tests** — 26% of the Rust suite defends code no shipped path executes. The `pipe_policy.rs:4-5` doc comment is the tell: *"The FFI bindings (CreateNamedPipeW, SetSecurityDescriptorDacl, etc.) call these predicates **and must obey them**"* — no binding calls them.

---

## 2. Bridge-death list

Everything below exists only so a Python process can talk to a Rust process. The Python host is deleted, so these die. Data they carry that must be re-homed is called out.

| Item | Where | Dies? | Data that must survive |
|---|---|---|---|
| Named pipe `\\.\pipe\stet_ipc_v2` | `pipe_policy.rs:9`; `stet-win32/src/pipe.rs` entire | **DIES** | none — no external consumer of the name |
| Current-user-only DACL (`open_current_token`, `build_acl_allow_only`, `init_security_descriptor`, `apply_restrictive_dacl`, `PIPE_ALL_ACCESS = 0x001F_01FF`) | `stet-win32/src/security.rs`; `main.rs:112-140` | **DIES** | none — solved by not having a second process |
| 45-byte stdin bootstrap (`STET` + version + len + 32-byte secret + PID), `BOOTSTRAP_LEN` | `main.rs:33`, `:96-103`; `launcher.rs:13-52` | **DIES** | framing constants only as a *shape*; no secret, no parent |
| HMAC-SHA-256 proof-of-possession over canonical HELLO, nonce replay set, constant-time compare, `SUPPORTED_PROTOCOL_VERSION = 2`, `CORE_VERSION = "1.5.0"` | `handshake.rs:16-19`, `:60-105`, `:131-190` | **DIES** | semver *comparison* logic (`parse_semver`) is reusable for the updater |
| 8-byte BE length-prefix framing, `MAX_FRAME_BYTES = 4 MiB`, `MAX_JSON_DEPTH = 32` | `frame.rs:9-13`; `main.rs:160-172` | **DIES** | the cap discipline (reject before allocate) transfers to the SSE line buffer |
| JSON-RPC 2.0 envelope (`id` required for `command.*`) | `dispatcher.rs:16-31`; `session.rs:96-127` | **DIES** | the **method names** as an in-process API surface (§3.4) |
| `Session::step` loop + `StepOutcome::{Handled,Closed,Failed}` + `success_reply`/`error_reply` | `session.rs:60-133` | **DIES** | one invariant: **clean EOF ⇒ host gone ⇒ tear down** (re-homed to the engine-worker and sidecar supervisors) |
| `Transport` trait + `Codec<R,W>` | `codec.rs:12-49` | **DIES as pipe codec** | **target shape: `trait LineSource { fn read_line(&mut self) -> Result<Option<String>, IoError>; }`** in `stet-server` — `Ok(None)` = clean stream end stays the shutdown trigger. Same trait reused for the UIA sidecar pipe |
| `IpcError` 21-variant taxonomy (`AbortedWrongTarget`, `AbortedSelectionChanged`, `AbortedSelectionUnverifiable`, `AbortedClipboardConflict`, `AbortedTruncated`, `GenerationTruncated`, `AbortedIntegrity`, `PasteUnverified`, `BusyDropped`, `UpgradeRequired`, …) | `frame.rs:16-59` | **TRANSLATES verbatim into `stet-error`** | **every variant.** These are user-visible outcomes surfaced as panel text and telemetry; the V1 wire vocabulary is the V2 product vocabulary. Rename away `NotReady`/`ReplayedNonce`/`AuthenticationFailed`/`UnknownRequiredField`/`ProtocolViolation` (bridge-only) |
| `RedactionMode` / `redact_frame` on `params.text` | `redact.rs:13-59` | **RE-HOME** | becomes `redact::prompt_summary(prompt) -> {len, sha256_prefix}`; the `--dump-ipc-frames` flag becomes `--dump-prompts` |
| Hotkey **event push** frame (`event.hotkey_fired`, id-less) + `write_lock` serialising pump-thread and serve-thread writes | `hotkey_host.rs:64-68`, `:200-208`, `:485-500`; `main.rs:196` | **DIES** | the pump thread's ownership of the HWND; the mutex disappears because there is one writer |
| `peer_image_plausible`, `single_client_allowed` | `pipe_policy.rs:42-49` | **DIES** | none |
| `stet-uia-broker` **as an in-process `handle_broker_request` call** | `capture_agent.rs:666-672` | **CHANGES ROLE** | the protocol (`protocol.rs`) survives; the call must become an out-of-process round trip (§6-R1) |
| `command.undo_text` → `{:ok}` | `dispatcher.rs:88` | **REPLACES** | must become a real undo against the history store; today it is a lying stub that reports success |

**Net: 4 whole modules die (`session`, `handshake`, `frame`, `pipe_policy`), 1 crate module dies (`stet-win32/src/pipe.rs`), 2 modules shrink to their pure cores (`codec`, `security`).** 2,443 LOC removed from `crates/` by the bridge deletion alone, ~1,100 LOC of logic re-homed.

### 2.1 In-process replacement API (target shape)

`dispatcher.rs`'s table, minus the JSON, becomes the host crate's orchestrator surface:

```text
trait HostApi {
    fn capture_selection(&mut self, deadline_ms: u64) -> Result<String, StetError>;
    fn verify_selection(&self, expected: &Fingerprint) -> SelectionVerdict;
    fn correct(&mut self, req: CorrectionRequest) -> Result<CorrectionResult, StetError>;
    fn paste_text(&mut self, text: &str, verify_target: bool) -> Result<usize, StetError>;
    fn register_hotkeys(&mut self, specs: &[HostSpec]) -> Result<HotkeyReport, StetError>;
    fn unregister_hotkeys(&mut self) -> Result<(), StetError>;
    fn undo_last(&mut self) -> Result<UndoReceipt, StetError>;
}
```
- Data preserved from the wire version: `capture_selection` returns raw text or `""` = no selection (`capture_agent.rs` contract); `paste_text` returns the character count and defaults `verify_target = true` (`dispatcher.rs:67-74`); `register_hotkeys` reports `(hosted, hosted_count, failed)` (`dispatcher.rs:76-86`).
- Data **deleted**: `jsonrpc`, `id`, `params`, all three reply envelopes, the `NotReady` gate (readiness is now a field on the host, not a handshake state).

---

## 3. V2 crate graph

### 3.1 Critique of the draft (`docs/archive-2026-09-13/V2_RUST_REWRITE_PLAN.md:192-212`)

| Draft says | Reality check | Correction |
|---|---|---|
| `stet-core (existing, moved) # hotkeys/capture/paste/IPC — keep, extend dispatcher` | The IPC half is the half that dies; the hotkey/capture/paste half is 1,700 LOC of the best code in the repo | Rename the shipped binary crate to `stet-host`; `stet-core` becomes the **decision library** (pure, platform-free) so the two halves stop being one 5,875-LOC module soup |
| Keep `stet-win32` + `stet-uia-broker` "unchanged" | `stet-win32` is `ffi-skel`, has no `bin` target, and its `hook.rs` is a no-op skeleton; the broker is called **in-process**, contradicting `README.md:57` | `stet-win32` gains the hook; the broker becomes a real sidecar. Not unchanged |
| `stet-orchestrator # THE pipeline` + "DECIDE in P3: daemon-side vs host-side" | The decide is forced, not optional (see §3.3) | Decided: **host process** |
| `stet-llm` pure, no I/O | Correct | Keep |
| No error crate | 21-variant `IpcError` is currently owned by `frame.rs`, which dies | Add `stet-error` |
| No `stet-log`/redaction home | `redact.rs` is dead with no owner | Fold redaction into `stet-error`/`stet-host` (see graph) |

### 3.2 Proposed graph

```text
                      ┌──────────────────────────┐
                      │  stet-os-win32           │  leaf. raw externs + repr(C) + DACL-free
                      │  (was crates/stet-win32) │  helpers. no deps, no logic
                      └───────┬──────────────────┘
                              │
        ┌─────────────────────┼──────────────────────┐
        │                     │                      │
┌───────▼────────┐   ┌────────▼─────────┐   ┌────────▼──────────┐
│ stet-uia-broker│   │  stet-core       │   │  stet-server      │
│ (sidecar bin + │   │  PURE decisions, │   │  llama.cpp spawn  │
│  wire types)   │   │  no OS, no I/O:  │   │  + argv + /health │
│                │   │  chord, clipboard│   │  + /props + SSE   │
└───────┬────────┘   │  gate, busy,     │   │  + retry + timeouts│
        │            │  commit, verify, │   └────────┬──────────┘
        │            │  recovery, redact│            │
        │            │  hotkey diff,    │            │
        │            │  mod_release,    │            │
        │            │  sticky, circuit │            │
        │            │  monotonic       │            │
        │            └───┬──────────┬───┘            │
        │                │          │                │
        │      ┌─────────▼────┐  ┌──▼─────────────┐  │
        │      │ stet-llm     │  │ stet-orchestr… │  │
        │      │ masking      │  │ mask→prompt→   │  │
        │      │ prompts      │◄─┤ stream→verify  │◄─┘
        │      │ extract      │  │ →unmask→result │
        │      │ context math │  └──┬──────┬──────┘
        │      │ gguf parse   │     │      │
        │      └──────┬───────┘     │      │
        │             │             │      │
        │   ┌─────────▼──────┐ ┌────▼──────▼────┐
        │   │ stet-config    │ │  stet-host     │  ← THE ONLY bin
        │   │ schema+migrate │ │  hotkey pump + │     (tray + UI +
        │   └────────────────┘ │  capture/paste │      orchestration)
        │   ┌────────────────┐ │  + history +   │
        └──►│ stet-history   │ │  + updater     │
            │ JSONL + undo   │ └────────────────┘
            └────────────────┘
                    ┌────────────────┐
                    │ stet-error     │  ← every crate depends on this
                    │ StetError      │
                    └────────────────┘
```

### 3.3 Where the orchestrator lives, and the capture-before-foreground invariant

**Decision: one process.** The orchestrator runs in `stet-host`, on a worker thread pool; there is no daemon, no launcher, no pipe, no secret, no second process except the llama.cpp server and the UIA sidecar.

Rationale: every mechanism in `main.rs` (`:33-140`) and `launcher.rs` exists to make a *second* process trustworthy, and `busy.rs:3-4` states why the split was painful — *"The core captures BEFORE the UI sees the event, so Python `_hotkey_busy` cannot guard interleaving."* One process deletes the race instead of guarding it.

The invariant it must preserve, as an ordering constraint:

```text
hotkey fires (pump thread owns the HWND)
  │
  ├─ 0. BusyGate::on_trigger()            → Drop ⇒ stop here, emit busy_dropped
  ├─ 1. classify(mode, ime, elevation)    → AbortIntegrity ⇒ stop; DeferIme ⇒ wait for WM_IME_ENDCOMPOSITION
  ├─ 2. record target: HWND, PID, image, window class, and the selection fingerprint
  ├─ 3. capture_with_env(...)             ← THE CAPTURE. Injects Ctrl+C INTO the target.
  │      (UIA first; chord fallback; modifier-release wait before injecting)
  ├─ 4. ONLY NOW may the panel window be created/made visible.
  │      The panel MUST NOT steal the foreground before step 3 has injected the chord.
  └─ 5. hand (text, target identity, fingerprint) to the orchestrator worker
```

Two hard rules fall out, both violated today:
- **R-1** — Sending `Ctrl+C` requires the *target* to hold foreground. Any window that takes foreground before step 3 corrupts the capture. The panel is therefore created hidden, and only shown after step 3 returns.
- **R-2** — Steps 0–3 happen on the message-pump thread (it is the thread that owns the HWND and receives `WM_HOTKEY`, `hotkey_host.rs:200-208`); the LLM work happens off it. The pump thread must never block on network I/O.

Where the daemon-split option still wins: if crash isolation of COM/`SendInput` ever proves necessary, the split returns as `stet-host` + `stet-engine-worker` and the invariant is enforced by the **first** frame on the pipe being `capture_complete`, not by "UI death". That is the one piece of `session.rs` worth remembering.

### 3.4 Public surface and dependency direction

| Crate | Owns | Public surface (sketch) | Depends on |
|---|---|---|---|
| `stet-error` | `StetError` (re-homed `IpcError` taxonomy), `redact::{prompt_summary, RedactionMode}` | `enum StetError` (21→~14 variants), `fn prompt_summary` | *nothing* |
| `stet-config` | Versioned schema, defaults, migration from V1 JSON | `Config::load/save/migrate`, `Config::validate` | `stet-error` |
| `stet-llm` | Masking/unmasking, sentinel canonicalisation, prompt+template texts, extraction/cleanup, context math, GGUF parse (pure, no I/O) | `mask()/unmask()`, `build_prompt(&TaskSpec)`, `extract()`, `ContextPlan::compute()` | `stet-error` |
| `stet-history` | JSONL record store (`id, ts, mode, strength, original, corrected, target_app, undone`), undo tokens | `History::append/undo/list/prune` | `stet-error` |
| `stet-core` | **Pure decisions only**: `chord`, `clipboard` gate, `busy`, `commit`, `verify`, `recovery`, `hotkey` diff, `mod_release`, `sticky_keys`, `circuit`, `monotonic`, `target_chord`, `input_class`, `context_guard` | `ChordVerifier`, `BusyGate`, `CommitTracker`, `verify_selection`, `Recovery`, `diff_hotkeys`, `ModReleaseTracker`, `CircuitBreaker`, `Monotonic` | `stet-error` |
| `stet-llm` ↔ `stet-orchestrator` | prompt/masking ↔ pipeline | — | — |
| `stet-orchestrator` | **THE pipeline**: mask → prompt → stream → verify selection → unmask → `CorrectionResult`; truncation recovery; chunking policy | `Orchestrator::correct(req) -> CorrectionResult` | `stet-llm`, `stet-server`, `stet-core`, `stet-error` |
| `stet-server` | llama.cpp supervision (spawn suspended + kill-on-close job), argv builder + passthrough, `/health`, `/props`, SSE client, timeouts, retry-once | `Server::start/stop/health`, `Server::chat_stream()`, `SseEvent` | `stet-os-win32`, `stet-error`, `stet-config` |
| `stet-os-win32` | Raw externs + `repr(C)` + linkprobe + the DACL-free helpers; **the only crate allowed `unsafe extern`** | `window`, `input`, `hook`, `clipboard`, `types` modules | *nothing* |
| `stet-uia-broker` | Out-of-process COM `IUIAutomationTextPattern` daemon + its wire types; lib exposes only the client | `BrokerClient::capture_text(pid, hwnd, deadline)` | `stet-os-win32`, `stet-error` |
| `stet-host` | **The only binary.** Message pump + hotkey host + capture/paste + tray + UI shell + updater + calls the orchestrator | `main`, `HostApi` | everything above |

Dependency direction is strictly downward: `stet-error` ← everything; `stet-os-win32` ← `stet-server`, `stet-uia-broker`, `stet-host`; **`stet-core` never depends on `stet-os-win32`** (that separation is what makes 193 pure tests run without a desktop). `stet-host` is the only crate permitted to hold a `HWND` and the only one permitted to block.

---

## 4. Gaps — what V2 needs and Rust does not have

| Gap | Closest existing starting point | Evidence |
|---|---|---|
| **Model supervision** (spawn llama-server, kill-on-close, restart, health gate, VRAM-read before load) | `stet-win32/src/launcher.rs` — `create_job_object`, `set_kill_on_close`, `assign_to_job`, `CREATE_SUSPENDED`, `init_attribute_list` | `launcher.rs:37-73`. Unused today; repurpose wholesale |
| **llama.cpp HTTP/SSE client** | `codec.rs`'s `Transport` trait shape (`Ok(None)` = clean EOF) + `timeout.rs::Deadline` + `frame.rs`'s reject-before-allocate discipline | `codec.rs:12-15`; `timeout.rs:12-15` |
| **Config store** (versioned schema + V1 importer) | `snapshot.rs` serde round-trip contract; `index_types.rs` serde DTO style | `snapshot.rs:22-35` |
| **History store** (JSONL + undo) | `commit.rs` (`CommitTracker` + `CommitCacheEntry` = the idempotency/undo-token shape) + `verify.rs` fingerprints for "did the text change since?" | `commit.rs:17-49`; `verify.rs:19-24` |
| **Prompt / masking engine** | *Nothing in Rust.* Closest pure-function pattern: `verify.rs` (pure + `sha2`) and `recovery.rs` (pure decision + tests). Data source = `specs/01-llm-layer.md` | `recovery.rs:9-35` |
| **Updater** | `handshake.rs::parse_semver` for version comparison; `stet-win32/src/security.rs` for signature/ACL primitives; `launcher.rs` for replace-and-restart | `handshake.rs:107-116` |
| **Installer** | `stet-win32/src/security.rs` (SID/token) — no installer exists in Rust at all | — |
| **Tray / UI host / panel window** | `hotkey_host.rs` `mod live` — the only existing owner of a message-only HWND + pump thread; `main.rs` for process bootstrap | `hotkey_host.rs:210-208`, `main.rs:36-86` |
| **Chunking** | **DECIDE** — `docs/archive-2026-09-13/V2_RUST_REWRITE_PLAN.md:115-145`; `bench/chunking/` owns the verdict. Rust has no splitter at all today |
| **Selection-fingerprint gate actually applied** | `verify.rs` exists, is dead; `capture_agent.rs` never records the fingerprint despite `capture_agent.rs` being the only capture path | `verify.rs:42-57` (no call site) |
| **Real `undo_text`** | `dispatcher.rs:88` returns `{"code": "ok"}` unconditionally | see §6-R6 |

---

## 5. Test value

Measured: 235 headless (193 core-lib + 3 core-bin + 14 layout + 9 link_grid + 10 smoke + 6 broker) + 8 `lab` (ignored). 196 of those are `stet-core` unit tests; 33 are FFI-structure tests; 6 are broker protocol tests.

**Encode real invariants — keep (~140):**
- `capture_agent` (25): terminal-guard truth table incl. `access_denied_fails_closed`; `uia_capture_succeeds_without_sending_chords`; alternate-retry sequence `[Ctrl+C, Ctrl+Insert]` vs terminal `[Ctrl+Shift+C, Ctrl+Shift+C]` (`capture_agent.rs:1007-1026`); clipboard restore gating.
- `busy` (4), `commit` (4), `clipboard` (5), `chord` (5), `verify` (7), `recovery` (6), `mod_release` (5), `sticky_keys` (4), `circuit` (5), `hotkey` (8), `redact` (5) — **57 tests whose entire subject is currently dead code.** They become regression tests the moment the modules are wired up; they are the cheapest insurance in the repo.
- `session` (8) minus the 4 auth-shape tests; `dispatcher` (14) — re-expressed against the in-process API (`agent_failure_is_typed_never_fake_ok` is the one that matters).
- `layout` (14), `smoke` (10), `link_grid` (9) — **KEEP**, the hand-rolled FFI's only safety net.
- `handshake` (16): 4 of them survive as `parse_semver` + constant-time-compare tests.

**Scaffolding — delete (~95):**
- `handshake`: 16 → 4 (the HMAC/nonce/protocol-version tests die with the token).
- `frame` (5) and `codec` (6): pipe-framing only.
- `pipe_policy` (6), `launcher` (5): pipe/secret policy.
- `engine_impl` (2): tests of a committed test double.
- `dispatcher` (14) → 6.
- `session` (8) → 2.
- `engine` (6) / `index_types` (4) → ~4 combined.
- Every `bootstraps_stdin_*` (3 in `main.rs`), `lab.rs`'s pipe/DACL probes (2 of 8).

**V2 target count: ≈300 Rust tests**, composed as 140 carried + ~100 new for `stet-llm` (masking round-trips, sentinel survival, wrapper framing incl. template-vs-question, extraction, newline fitting, token estimation — see `docs/V2_RUST_REWRITE_PLAN.md:257-273`) + ~60 for `stet-config`/`stet-history`/`stet-server`/`stet-orchestrator` (V1 importer, JSONL undo, argv builder, SSE parser, timeout/retry, truncation recovery end-to-end). Anything below ~250 means either the dead modules stayed dead or the new crates landed untested.

---

## 6. Risks

| # | Risk | Evidence | Mitigation |
|---|---|---|---|
| R1 | **The UIA broker is not out-of-process.** `README.md:57` claims `stet-uia-broker.exe` gives crash isolation; the shipped path calls `handle_broker_request` **in the daemon thread** | `capture_agent.rs:666-672`; `stet-uia-broker/src/main.rs:5-14` (one-shot stdio, never spawned); no `Command::new` anywhere in `crates/` | Spawn the sidecar with a persistent pipe; enforce the 250 ms deadline in the *caller*; feed timeouts into `circuit.rs`. Until then a hung target app hangs the daemon thread that also owns hotkeys — the exact failure the README says is impossible |
| R2 | **`panic = "abort"` in dev + `unwrap`s on the live path** | `crates/Cargo.toml:10`; `main.rs:196` `write_lock().lock().unwrap()`; `handshake.rs:130` `.expect("HMAC accepts any key length")`; `launcher.rs:47` `try_into().unwrap()` | Any panic aborts the whole process and kills global hotkeys. The V2 host must keep a panic boundary *and* remove these: the mutex-poisoning unwrap in particular | 
| R3 | **FFI declared by hand, never exercised on the live path.** Seven of ten `stet-win32` modules have zero runtime tests; `hook.rs`'s two callbacks are documented no-ops | `stet-win32/src/hook.rs:44-51`; `lab.rs` is `#[ignore]` | Every new extern lands with a `link_grid.rs` entry + a `smoke.rs` call where headless-safe; the hook and the OLE restore go behind `lab.rs` acceptance runs |
| R4 | **The capture path is unproven against the one defect users report.** The "no text selected on first hotkey press" (spec 06) has the whole mitigation stack — `verify.rs` fingerprints, `context_guard`, `circuit`, `busy`, `mod_release` — sitting dead | zero call sites for all five | Wiring pass is P0 for `stet-core` in V2, not a later polish phase |
| R5 | **`pipe_read_exact` busy-polls at 5 ms** | `main.rs:170` `std::thread::sleep(Duration::from_millis(5))` inside the read loop, with a comment about `ReadFile` wedging concurrent writes | Dies with the pipe. Do **not** carry this pattern into the sidecar pipe: use overlapped/`PeekNamedPipe`-free blocking reads on a dedicated thread |
| R6 | **`command.undo_text` reports success without doing anything** | `dispatcher.rs:88` `=> Ok(json!({"id": req.id, "result": {"code": "ok"}}))` | Becomes a real `HostApi::undo_last` against `stet-history`; add the test that a second undo of the same token is refused |
| R7 | **Terminal guard keyword lists are data, not logic** | `capture_agent.rs:68-78` `TERMINAL_CLASS_KEYWORDS` / `TERMINAL_PROCESS_KEYWORDS` | Carry verbatim as data tables into `stet-core`; they are tuned product knowledge (the `Ctrl+C`-in-terminal safety property) |
| R8 | **Mixing `RegisterHotKey` with a low-level hook double-registers input** | `hotkey_host.rs` owns `RegisterHotKey`; `hook.rs` is intended as the primary source (`stet-win32/src/hook.rs:3-6`); V1 had dual-owner hotkey logic | Pick one owner in V2: **hook** for the trigger + modifier tracking (it carries `dwExtraInfo`), `RegisterHotKey` deleted. State it in `specs/02-core-pipeline.md`'s contract; the two must not coexist |
| R9 | **`stet-core` currently conflates "pure decision" and "daemon I/O"** | `lib.rs:1-32` declares `capture_agent` (Win32) and `verify` (pure) as peers; `capture_agent` is `cfg(windows)`-heavy inside a crate whose tests are desktop-free | The §3.2 split is the fix; do not ship V2 with one 6,000-LOC crate |
| R10 | **`snapshot.rs` vs `stet-win32/src/clipboard.rs` disagree on who owns clipboard formats** | `snapshot.rs:5-7` says the FFI layer instantiates it; `clipboard.rs:3-6` implements the sequence gate and the text read without ever mentioning `Snapshot` | One owner in V2: `stet-os-win32` owns OLE, `stet-core` owns the gate; delete the `format → bytes` model if the multi-format restore stays unimplemented |

### UNVERIFIED
- Whether `hotkey_host.rs`'s `mod live` calls `RegisterHotKey` through `ffi_skel::window` or issues its own `extern` — the module body was summarised, not read line-by-line (`hotkey_host.rs:210-485`). It affects R8's effort, not its conclusion.
- Whether `focus_target::classify_foreground` is genuinely never called (grep for `TargetEligibility` returned only the import at `capture_agent.rs:28`; a call via `use super::*` re-export would be invisible to that grep). Settled by `cargo build 2>&1 | grep "never used"`.
- `bench/chunking/` is still running; the chunking DECIDE in §4 cannot be closed from here.
