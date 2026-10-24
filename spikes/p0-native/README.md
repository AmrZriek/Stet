# Package 2 — Disposable Native Capture/Clipboard/Target Probe

## 1. Overview and Purpose

`spikes/p0-native` contains the Package 2 native feasibility probe for Stet V2.

**Purpose:** This is a **disposable feasibility probe**, **not a shipping product**. Its role is strictly to establish empirical, verifiable boundaries for:
1. Native selection capture across Win32 editors, Web browsers, and Electron applications without causing clipboard clobbering or UI desynchronization.
2. In-place, receipt-sequenced clipboard paste (one Ctrl+V `SendInput` chord) and exact UIA read-back verification; see [§6a of the Package 2 scope](../../docs/P2-SCOPE.md).
3. Safe clipboard snapshotting and restoration with race detection (guaranteeing that newer user copies are never overwritten).
4. Out-of-process isolation for COM/UI Automation (UIA) to protect against UI thread hangs and deadlocks.

The probe enforces hard safety boundaries:
- **Scratch fixtures only:** Test against the provided fixtures in `fixtures/` or synthetic targets only; **never against real user documents**.
- **No production code or shipping dependencies:** All probe binaries and tools are completely excluded from shipping artifacts.

---

## 2. Workspace Layout

The workspace is organized into distinct crates and supporting directories:

- **`host/` (`stet-p0-native`)**: Main probe orchestrator containing the hotkey pump thread, transaction state machine, clipboard manager, injection engine, verification loop, and scenario runner.
- **`uia-sidecar/` (`stet-p0-native-uia`)**: Dedicated windowless MTA process for UI Automation inspection and text-range read-back with deadline enforcement and kill/restart recovery.
- **`fake-target/` (`stet-p0-native-target`)**: Controllable Win32 GUI fixture providing multiple controls (`edit-main`, `edit-second`, `edit-password`, `list-multi`, `label-status`) driven over JSON stdio.
- **`fixtures/`**: Disposable test documents including `notepad-scratch.txt`, `browser-scratch.html`, and the `electron/` standalone test app.
- **`tools/`**: PowerShell automation scripts (`p2-automated.ps1`) and interactive assisted runbooks (`p2-runbook.ps1`).
- **`evidence/`**: Runtime destination for structured JSONL logs and scenario summaries (`evidence/p2-<utc-stamp>-<scenario>/`).

---

## 3. The `probe-transform v1` Contract

To isolate capture and injection mechanics from text transformation logic, the probe uses a deterministic, trivial transformation function:

`probe-transform v1(s) = s.to_ascii_uppercase()`

- Converts ASCII lowercase letters (`a`-`z`) to uppercase (`A`-`Z`).
- Leaves all other code points (digits, punctuation, Arabic characters, emojis, whitespace) untouched.
- **No AI model, no network requests, no user configuration.**

---

## 4. Hotkeys and Trigger Semantics

Registered via `RegisterHotKey` with `MOD_NOREPEAT` on a dedicated message-only pump thread:

| Hotkey | Description |
|---|---|
| `F9` | Trigger full transaction: capture → transform → replace → verify |
| `Shift+F9` | Repeat transaction: requires fresh capture matching saved original text, else `refused(stale_original)` |
| `F10` | Cancel active transaction (aborts if injection has not started) |
| `Ctrl+Alt+F8` | Documented fallback binding if `F9` registration fails |

Only one transaction may be active at any given moment. Any hotkey trigger while a transaction is active reports `Busy` and never enqueues a secondary mutation.

---

## 5. Commands and CLI Interface

The host executable `stet-p0-native.exe` provides the following commands:

```text
stet-p0-native scenarios list
stet-p0-native scenarios run <scenario-name> [--live]
stet-p0-native scenarios run-all [--live]
stet-p0-native clip-seed [--live]
stet-p0-native clip-dump [--live]
stet-p0-native clip-publish [--live]
stet-p0-native clip-restore [--live]
stet-p0-native clip-materialize
stet-p0-native target-launch [--live]
stet-p0-native uia-ping
stet-p0-native listen [--live]
stet-p0-native regress
stet-p0-native regress --case pump_queued_busy_cancel
stet-p0-native regress --isolated-clipboard [--case <private-case>]
```

`listen` is the interactive mode: it registers the hotkeys above and runs one complete transaction
per key press against whatever window is foreground (no fixture process involved). It prints one
line per activation — `act-3 F9 verified verdict=pass` — and writes evidence under
`evidence/p2-<stamp>-listen/act-<n>/`. It is how the owner-assisted runbook cases (B1–B8: Notepad,
Edge, Electron, IME, elevated target, user copy race, held modifiers, focus loss) are executed, and
like every mutating command it requires `--live`. Before pasting it strictly snapshots *every*
clipboard format; an unsupported representation refuses without changing the clipboard. A delayed
`CF_UNICODETEXT` read receipt controls guarded restoration, but only exact document read-back
qualifies as `verified`.

### Correctness Regression Gate

`regress` runs the non-clipboard broker/protocol checks and a separately bounded interactive
hotkey worker. It validates interactive `WinSta0`, performs actual `RegisterHotKey` calls, posts
messages to the real pump queue, and checks queued Run/Busy/Busy/Cancelled decisions and the
cancellation boundary. It never reads or writes a clipboard, sends input, or accesses a document.
The worker uses a kill-on-close process job and waits for containment before registering.

The pump briefly reserves F9 (with the documented Ctrl+Alt+F8 fallback), Shift+F9 and F10. Close
active Stet listeners or conflicting bindings and avoid those keys during the check. All three
roles must actually register; conflicts or a noninteractive station fail nonzero, never pass or
silently skip. `regress --case pump_queued_busy_cancel` selects only this non-clipboard worker.

`regress --isolated-clipboard` runs only the private clipboard suite and requires an elevated
token to create fresh, verified noninteractive stations. Helpers/providers stay in that private
context; no unavailable-isolation path accesses WinSta0. Its `--case` selects only a private
case; the old `--isolated-clipboard --case pump_queued_busy_cancel` combination refuses and
names the non-clipboard command instead.

The root `tools/p2-regression.ps1` preset requires both commands. `-Mode broker` includes the
pump but omits private clipboard cases; `-Mode isolated` omits broker/pump checks. Either mode,
a single `-Case`, `-SkipLint`, or `-SkipBuild` is partial qualification only. A required failure
always fails nonzero. These checks do not replace physical-key or owner-application acceptance.

### Global Flags
- `--sidecar <path>`: Path to `stet-p0-native-uia.exe` (defaults to sibling executable in same folder).
- `--target <path>`: Path to `stet-p0-native-target.exe` (defaults to sibling executable in same folder).
- `--evidence-dir <dir>`: Root output path for evidence artifacts (defaults to `evidence/`).
- `--timeout-ms <ms>`: Global timeout budget for operations in milliseconds.
- `--live`: **Mandatory explicit acknowledgement.** Any command or scenario that creates real desktop windows, sends synthetic keyboard input, or modifies the system clipboard **refuses to run** unless `--live` is explicitly supplied.

---

## 6. Wire Protocols

### Host ↔ UIA Sidecar (`stet-p0-native-uia`)
Framed over `stdin`/`stdout` using newline-delimited JSON objects (≤ 1 MiB per line). Diagnostics go to `stderr`.
- **Requests:** `{"id": <u64>, "op": "capture"|"read_range"|"dump_element"|"ping"|"slow"|"hang"|"shutdown", ...}`
  - `capture`: `{"hwnd": <i64>, "pid": <u32>, "deadline_ms": <i64>}`
  - `read_range`: `{"hwnd": <i64>, "pid": <u32>, "start": <i64>, "end": <i64>, "expected_sha256": <string>, "deadline_ms": <i64>}`
- **Responses:** `{"id": <u64>, "ok": <bool>, "outcome": "<outcome>", "error": "<code>", "data": { ... }}`
  - Outcomes: `selected`, `empty`, `unsupported`, `ambiguous`, `multiple_ranges`, `truncated`, `protected`, `denied`, `target_lost`, `elevated`, `terminal`, `timeout`.

### Host ↔ Fake Target (`stet-p0-native-target`)
Spawned with `stet-p0-native-target --scenario <name> [--title <title>]`.
Communicates over newline-delimited JSON on `stdin`/`stdout` (≤ 1 MiB per line).
- **Commands:** `set-text`, `get-text`, `focus`, `select`, `select-all`, `get-doc-state`, `close-self`, `exit`.
- **Responses:** `{"id": <u64|null>, "ok": <bool>, "error": <string|null>, "data": <object|null>}`.

---

## 7. Evidence Artifacts

Every scenario run generates a timestamped directory `evidence/p2-<utc-stamp>-<scenario>/` containing:
1. `events.jsonl` — High-resolution transaction timeline, stage transitions, and budgets.
2. `clipboard.jsonl` — Clipboard snapshot, publication, sequence numbers, and restoration audit.
3. `document.jsonl` — Pre- and post-injection document state and SHA-256 hash read-back verification.
4. `pump.jsonl` — Hotkey message pump round-trip latency and queue responsiveness metrics.
5. `summary.json` — Final outcome, execution budgets, and verdict (`pass`, `fail`, or `unverified`).

*Invariant:* An `unverified` verdict is never upgraded by hand.

---

## 8. Safety and Isolation Rules

- **Fixtures Only:** Testing must be performed strictly against `fixtures/notepad-scratch.txt`, `fixtures/browser-scratch.html`, `fixtures/electron/`, or synthetic targets created by `fake-target`. Never run against personal files or production workspaces.
- **Explicit Live Flag:** Synthetic input and clipboard mutations are guarded by `--live`.
- **Clipboard Integrity:**
  - Clipboard snapshots are capped at 32 MiB aggregate.
  - Delayed-render formats use an isolated, killable helper process (`clip-materialize`) with a strict 1000 ms timeout.
  - Published data sets privacy markers (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`).
  - Sequence numbers are checked before restoration; any newer copy made by the user is preserved (`restore_skipped(newer_copy)`).
