# Rust reuse and behavior disposition

Status: adopted module decisions, 2026-09-26. Existing Rust source stays intact. COPY means copy into the new independent workspace when its first application caller is implemented, retaining meaningful tests; ADAPT means the listed contract changes are mandatory first. No V1 file is deleted. File enumeration is complete for the current 49 Rust files; detailed source evidence is in EVIDENCE.md and the older inventory. Some pure modules are approved reuse candidates based on their interfaces/inventory, not newly runtime-verified implementations.

## Production boundaries

Begin only the crates needed by the safe vertical slice; do not create empty layers in advance. Target layout under `std v2/crates/`: `stet-core` (pure task/transaction/protection/context/diff contracts plus config/history schema logic), `stet-server` (owned backend/HTTP/SSE, parameter structs independent of config schema), `stet-os-win32`, later `stet-os-macos`, `stet-uia-broker`, and `stet-host` (UI, application state, async composition and persistence I/O). A clipboard-materialization helper binary can live in the Win32 crate when required; no extra general daemon.

Dependencies flow host→core/server/native adapter; server→core value types if needed; adapters→core platform contracts. Core imports no OS/UI/network/process libraries. Native cfg selection stays at host/module composition, not scattered through policy. Prompt/GGUF parsing is pure core code fed bytes/metadata; disk/HTTP belongs host/server. Do not introduce separate config/history/error crates merely because the older plan named them; split a module only when an actual independent boundary warrants it.

## Per-file table

| Existing source | Verdict | Destination | Required change / evidence gate |
|---|---|---|---|
| `crates/stet-core/src/busy.rs` | ADAPT | `stet-core/transaction` | One active correction; expose Busy, no stale queue. Integrate public path. |
| `crates/stet-core/src/capture_agent.rs` | REWRITE / extract pure helpers | `stet-core + stet-os-win32` | Keep trait/test ideas; new target token and outcomes, safe fallback, snapshots, owned child broker. Do not copy live algorithm. |
| `crates/stet-core/src/chord.rs` | REWRITE | `stet-os-win32/input` | No automatic alternate paste or late-copy retry; keep intent that inserted events are not consumption. |
| `crates/stet-core/src/circuit.rs` | ADAPT | `stet-core/transaction` | Key by process lifetime, not reusable PID only; caller timeout feeds breaker. |
| `crates/stet-core/src/clipboard.rs` | ADAPT | `stet-core/transaction` | Version decision only; replace capture-last-sequence shortcut with proven transaction evidence. OS lock/restore belongs adapter. |
| `crates/stet-core/src/codec.rs` | LEAVE BEHIND | `none` | Python daemon/IPC/bootstrap-only; new helper protocol is private bounded inherited stdio, not this public named pipe. |
| `crates/stet-core/src/commit.rs` | ADAPT | `stet-core/transaction` | At-most-once tracker; stronger verified/uncertain states, bounded lifetime and acknowledgment cleanup. |
| `crates/stet-core/src/context_guard.rs` | ADAPT | `stet-core/transaction` | Keep IME/integrity decisions; remove ignored SessionMode argument. Do not inject during composition. |
| `crates/stet-core/src/dispatcher.rs` | LEAVE BEHIND | `new in-process commands` | Keep behavioral intents as new tests; undo fake-ok stub excluded. |
| `crates/stet-core/src/engine.rs` | REWRITE | `stet-core/correction` | Public correction API with structural outcomes; no guard_set or old route flags. |
| `crates/stet-core/src/engine_impl.rs` | LEAVE BEHIND | `test fixture only` | Production test double does not become engine. |
| `crates/stet-core/src/focus_target.rs` | ADAPT | `stet-core/transaction` | Preliminary filter only; self-process identity replaces image-substring authority; exact target/range still required. |
| `crates/stet-core/src/frame.rs` | LEAVE BEHIND | `none` | Python daemon/IPC/bootstrap-only; new helper protocol is private bounded inherited stdio, not this public named pipe. |
| `crates/stet-core/src/handshake.rs` | LEAVE BEHIND | `none` | Python daemon/IPC/bootstrap-only; new helper protocol is private bounded inherited stdio, not this public named pipe. |
| `crates/stet-core/src/hotkey.rs` | COPY + INTEGRATE | `stet-core/shortcuts` | Useful pure registration diff and rollback behavior/tests; verify duplicate and failure outcomes through adapter. |
| `crates/stet-core/src/hotkey_host.rs` | ADAPT | `stet-os-win32/hotkeys` | RegisterHotKey pump and parser; replace IPC event frames with channels. Pump snapshots then dispatches only. |
| `crates/stet-core/src/index_types.rs` | REWRITE | `stet-core/contracts` | New task/transaction/target/outcome types; no serialized Python DTO compatibility. |
| `crates/stet-core/src/input_class.rs` | COPY + INTEGRATE | `stet-os-win32/input` | Exact self-event tag; foreign injected/RDP events are not automatically Stet-owned. |
| `crates/stet-core/src/launcher.rs` | LEAVE BEHIND | `none` | Python daemon/IPC/bootstrap-only; new helper protocol is private bounded inherited stdio, not this public named pipe. |
| `crates/stet-core/src/lib.rs` | NEW composition | `stet-core` | Expose cohesive modules only as introduced by vertical slices. |
| `crates/stet-core/src/main.rs` | LEAVE BEHIND | `new stet-host entry` | Daemon bootstrap is not new host startup. |
| `crates/stet-core/src/mod_release.rs` | ADAPT | `stet-core/transaction` | Single release witness/deadline, no nested second waits; physical and latched state. |
| `crates/stet-core/src/paste_observe.rs` | REWRITE | `platform input modules` | Clipboard equality cannot verify target consumption. Observe document or return uncertain. |
| `crates/stet-core/src/pipe_policy.rs` | LEAVE BEHIND | `none` | Python daemon/IPC/bootstrap-only; new helper protocol is private bounded inherited stdio, not this public named pipe. |
| `crates/stet-core/src/recovery.rs` | ADAPT | `stet-core/correction` | One larger-budget generation retry only if fits. Missing/unknown/error finish no longer Acceptable; no windowed policy. |
| `crates/stet-core/src/redact.rs` | REWRITE | `stet-core/diagnostics` | Counts/status metadata, no content hash prefixes or routine prompt logging. |
| `crates/stet-core/src/session.rs` | LEAVE BEHIND | `none` | Python daemon/IPC/bootstrap-only; new helper protocol is private bounded inherited stdio, not this public named pipe. |
| `crates/stet-core/src/snapshot.rs` | REWRITE | `platform clipboard modules` | Map of bytes is not generic native format support; detached all-format ownership contract. |
| `crates/stet-core/src/sticky_keys.rs` | ADAPT | `stet-core/transaction` | Keep accessibility-key state invariants; verify native observation integration. |
| `crates/stet-core/src/target_chord.rs` | ADAPT | `stet-os-win32/input` | One generic terminal safety policy; no app-name additions or automatic paste retries. |
| `crates/stet-core/src/timeout.rs` | COPY + INTEGRATE | `stet-core/time` | Monotonic injectable deadlines, no speculative timeout increases. |
| `crates/stet-core/src/verify.rs` | ADAPT | `stet-core/transaction` | Preserve exact/canonical fingerprint helpers in RAM; full identity/range needed. Canonical newline comparison only for known adapter normalization. |
| `crates/stet-uia-broker/src/lib.rs` | REWRITE / reuse reviewed extraction | `stet-uia-broker` | Use proper MTA, typed empty/unsupported/multiple/protected outcomes, exact range identity and no truncated success. |
| `crates/stet-uia-broker/src/main.rs` | REWRITE | `stet-uia-broker` | Real spawned child, private framed stdio loop, parent lifecycle and caller killable deadline. |
| `crates/stet-uia-broker/src/protocol.rs` | ADAPT | `stet-core/platform protocol` | Version/request ID/target/method/caps and size bounds; no claim broker enforces its own hung-call deadline. |
| `crates/stet-win32/src/clipboard.rs` | REWRITE / retain reviewed FFI | `stet-os-win32/clipboard` | Owned HWND, valid privacy names, detached supported formats, exact return values and atomic restore gate; old writer unsafe. |
| `crates/stet-win32/src/hook.rs` | ADAPT | `stet-os-win32/input` | Skeleton becomes modifier/focus/input-epoch observation only; never a second shortcut trigger. |
| `crates/stet-win32/src/input.rs` | ADAPT | `stet-os-win32/input` | Retain tagged INPUT construction; propagate zero/partial event counts, synthetic key cleanup must not release physical keys. |
| `crates/stet-win32/src/launcher.rs` | ADAPT | `stet-os-win32/process` | Suspended launch/job containment and explicit inherited handle allow-list; no old secret bootstrap. |
| `crates/stet-win32/src/lib.rs` | NEW composition | `stet-os-win32` | Native API ownership stays behind adapter. |
| `crates/stet-win32/src/linkprobe.rs` | ADAPT | `stet-os-win32/test support` | Keep actual link coverage for retained/new externs; no dead bridge links. |
| `crates/stet-win32/src/pipe.rs` | LEAVE BEHIND | `none` | No public named pipe; do not copy bridge transport. |
| `crates/stet-win32/src/security.rs` | ADAPT narrowly | `stet-os-win32/security` | Token/integrity/handle security helpers only; retain relevant tests. Private helper handles avoid old DACL public endpoint. |
| `crates/stet-win32/src/types.rs` | ADAPT | `stet-os-win32/ffi` | Retain only used ABI types/constants with x64 layout tests; no wholesale unused extern surface. |
| `crates/stet-win32/src/window.rs` | ADAPT | `stet-os-win32/window` | Owned windows/hotkeys plus process lifetime/focused-control evidence and scoped focus restoration. |
| `crates/stet-win32/tests/lab.rs` | ADAPT tests | `stet-os-win32/tests` | Retain observable ABI/layout/link/smoke checks for retained APIs; exclude obsolete pipe probes. Desktop/lab tests are explicit opt-in with disposable fixtures. |
| `crates/stet-win32/tests/layout.rs` | ADAPT tests | `stet-os-win32/tests` | Retain observable ABI/layout/link/smoke checks for retained APIs; exclude obsolete pipe probes. Desktop/lab tests are explicit opt-in with disposable fixtures. |
| `crates/stet-win32/tests/link_grid.rs` | ADAPT tests | `stet-os-win32/tests` | Retain observable ABI/layout/link/smoke checks for retained APIs; exclude obsolete pipe probes. Desktop/lab tests are explicit opt-in with disposable fixtures. |
| `crates/stet-win32/tests/smoke.rs` | ADAPT tests | `stet-os-win32/tests` | Retain observable ABI/layout/link/smoke checks for retained APIs; exclude obsolete pipe probes. Desktop/lab tests are explicit opt-in with disposable fixtures. |

## Other V1 assets

| Asset | Carry decision |
|---|---|
| Python orchestration/Qt/ctypes daemon bridge | Behavior reference only; no runtime/import dependency in V2. |
| Existing Rust meaningful tests | Copy/adapt with modules; then prove application-level use. Passing isolated tests is insufficient. |
| Python tests | Extract observable regressions and fixtures; no source-grep, private-widget-index or mock-call-count port. Preserve diff context actions and Mac behavior despite old DROP rows. |
| Security/update tests | Re-express HTTPS, downgrade redirects, hash mismatch, archive traversal/symlink/absolute path/bomb, failure rollback with adversarial fixtures. |
| Prompts, wrappers, regexes | Versioned baseline data; candidates are separate artifacts. No old prompt becomes winner automatically. |
| Timing constants | Keep measurement provenance and test initial values under real workflows; budgets shared rather than accumulated. |
| Chunking corpus/results | Keep measured evidence and sequential overflow policy. No 60/250-word caps or new tuning study. |
| Eval corpus and punctuation A/B method | Preserve useful inputs/invariants; replace old runner/pass rule, no mock quality or self-judge. |
| Native Mac Python/test files | Preserve as behavior evidence for AX, event taps, pasteboard changeCount, permission/startup/update paths; Rust adapter plus hardware tests required. |
| UI HTML/SVG/sample and rejected logo | Read-only visual references in this pass. Functional requirements live in brief, migration map and implementation plan. |
| Build tooling | New Rust packaging; Inno Setup can remain installer tool. No PyInstaller/Python payload. |

## Reuse acceptance

Each copied/adapted module records original path/revision and changed invariants in its task report. Test the external behavior with the production composition: removing the integration must make the corresponding regression fail. Preserve raw FFI ABI/link tests if hand-written externs survive. Do not chase historical test counts or assert every new V2 schema test must fail against V1. Record which specific legacy defect is reproduced where a comparable V1 path exists.
