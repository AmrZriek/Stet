# Package 2 — issued scope: disposable native capture/clipboard/target probe

Issued 2026-09-29 by the implementation lead. Authority: the current [IMPLEMENTATION-PLAN](IMPLEMENTATION-PLAN.md), with original scope provenance in the
[archived baseline plan](archive/2026-09-30-consolidation/reference/std-v2/IMPLEMENTATION-PLAN.md),
[DECISION-BRIEF](contracts/DECISION-BRIEF.md) §§6–11 (native transaction contract), and the
native-relevant rows of [AUDIT-RESOLUTION](archive/2026-09-30-consolidation/reference/std-v2/AUDIT-RESOLUTION.md): L16 (restore race),
L17 (rich clipboard preservation), L18 (copy attribution / known empty), L19 (Enter-focus gate),
L20 (unsafe undo), L21 (duplicate paste fallback), L31 (blocking pump), L32 (STA/MTA confusion),
L53 (hotkey ownership: `RegisterHotKey` only + modifier observation + conflict test), L54 (capture
before window), L55 (real UIA child with spawned deadline/kill/restart gate).

This document is the per-task allowlist and interface contract. It is the tie-breaker for parallel
work: where an implementation detail is not fixed here, the implementing task chooses the boring,
documented-Win32 option and reports the deviation.

**2026-09-30 continuation amendment:** [P2-CORRECTNESS-PLAN](P2-CORRECTNESS-PLAN.md) governs the active repair, and [REUSE-STRATEGY](REUSE-STRATEGY.md) governs later component selection/production promotion. Keep this dependency graph stable while the repair writer/integrator works. The offline/no-other-crate restriction below is not a permanent production policy. A justified probe substitution requires a separate scoped task after a stable repair checkpoint, explicit manifest/lock ownership and affected requalification; it cannot weaken this transaction contract or silently invalidate another writer's workspace. Record ordinary clipboard and full-document/fallback capabilities before claiming broad usability.

**Compaction pause, 2026-09-30:** latest implementation/contract clarifications and native failures are in [P2-CORRECTNESS-CHECKPOINT](P2-CORRECTNESS-CHECKPOINT.md). The issued transaction contract is preserved, not rewritten around failing code. Reconcile current owner amendments at resumption. Package 2 is unaccepted; no old receipt/success wording substitutes for current proof.

## 1. Exit criteria (plan row 2)

Evidence for: native editor, browser and Electron success; `empty` / `unsupported` / `ambiguous` /
`truncated` / `denied` / `target-lost` cases; terminal refusal; clipboard format round-trip;
deadlines and focus/selection changes. **Any mismatch, unsafe partial mutation, false success, or
undocumented unsupported case blocks the vertical slice** — refine the probe/contract, never the
outcome labels. No owner documents are touched: only fixtures opened deliberately for the probe.

## 2. Workspace, pins, ownership

```
spikes/p0-native/
  Cargo.toml            # virtual workspace, resolver 3      [LEAD: do not edit]
  Cargo.lock            # generated, offline-locked          [LEAD: do not edit]
  rust-toolchain.toml   # 1.98.1 + rustfmt, clippy           [LEAD: do not edit]
  README.md             # probe overview + commands          [P2-A]
  host/                 # stet-p0-native           (bin)      [P2-A]
  uia-sidecar/          # stet-p0-native-uia       (bin)      [P2-B]
  fake-target/          # stet-p0-native-target    (bin)      [P2-B]
  fixtures/             # scratch documents + electron/       [P2-A, P2-C]
  tools/                # runbook + automated wrappers        [P2-A]
  evidence/             # runtime evidence output             [runtime]
```

Dependency pins: Rust 1.98.1; `windows` **=0.61.3** only (verified resolvable and compilable
offline from the local registry cache). No other crate. A crate may adjust **its own** feature list
(features do not change `Cargo.lock`); nobody edits versions, the workspace manifest or the lock.

Required commands (from `spikes/p0-native/`), per-crate while parallel, workspace-wide at integration:

```powershell
cargo fmt -p <crate>                       # never --all while another crate is mid-edit
cargo check --offline --locked -p <crate>
cargo test  --offline --locked -p <crate>
cargo clippy --offline --locked -p <crate> --all-targets
```

## 3. Probe semantics (probe-only; no product claim)

`probe-transform v1` is the deterministic stand-in for the correction engine: `text.to_ascii_uppercase()`
(ASCII letters only; every other code point unchanged). No model, no network, no config.

Hotkeys (probe mapping, mirroring the P0 fixture's registration approach):

| Key | Meaning |
|---|---|
| `F9` | capture → transform → replace → verify (one transaction) |
| `Shift+F9` | repeat: requires a *fresh* capture equal to the saved original, else `refused(stale_original)` |
| `F10` | cancel the active transaction (no injection if not yet attempted) |
| fallback | if `F9` cannot be registered, `Ctrl+Alt+F8`; registration status is published before any activation |

`MOD_NOREPEAT` on every binding. Only one transaction may be active: any trigger while active reports
`Busy` and never enqueues a second capture or a second injection (L21).

## 4. Capture outcome taxonomy (brief §6)

`selected`, `empty`, `unsupported`, `timeout`, `ambiguous`, `truncated`, `multiple_ranges`,
`protected`, `denied`, `target_lost`, `elevated`, `terminal`.

* `empty` — UIA positively reports a zero-length selection on a text-capable element. **Never**
  copy-current-line; **no** clipboard fallback.
* `unsupported` — control exposes no usable text/selection pattern. Only this outcome may use the
  single clipboard fallback.
* `ambiguous` — text pattern exists but the selected range cannot be resolved to exactly one
  contiguous range and is not a positive multi-range result.
* `multiple_ranges` — UIA reports more than one selected range (multi-selection refusal).
* `truncated` — selected text exceeds `MAX_CAPTURE_BYTES = 65536` (UTF-8) of the selected range.
* `protected` — UIA `IsPassword`/protected field.
* `denied` — UIA/COM access denied for the target element/process.
* `elevated` — target process integrity level is higher than the probe's.
* `terminal` — console host (`ConsoleWindowClass`, `CASCADIA_HOSTING_WINDOW_CLASS`) or equivalent
  policy refusal **before** any `Ctrl+C` is sent.
* `target_lost` — window/element/process disappeared or the process lifetime changed.

Clipboard capture fallback (only from `unsupported`): snapshot current clipboard (with sequence
number) → send `Ctrl+C` to the verified target → poll `GetClipboardSequenceNumber` for change with a
bounded deadline → read Unicode/ANSI/OEM text preferring `CF_UNICODETEXT` (with `CF_LOCALE`) →
attribute the copy to this capture (sequence change + target binding) → restore the pre-capture
snapshot only if the sequence still matches (never overwrite a newer user copy). No reply with
unchanged sequence ⇒ `timeout`; sequence changed but no supported text ⇒ `ambiguous`.

## 5. Target token and pre-injection verification (brief §7)

Token fields (recorded per job): `pid`, `pid_start_time` (`GetProcessTimes`), `hwnd`, `element_runtime_id`,
`control_signature` (control type + class name + automation id), `selection_range{start,end}`,
`original_text`, `original_sha256`, `capture_method` (`uia` | `clipboard_capture`), `focus_epoch`,
`input_epoch`, `captured_at_ms`. When a target is bound by `element_runtime_id`, control-signature
matching treats `element_runtime_id`, `control_type`, and `automation_id` as invariant and tolerates
dynamic `class_name` changes (e.g., Chromium/WebView2 focus/hover class transitions).

Before injection: wait for physical trigger/Shift/Ctrl/Alt release (`GetAsyncKeyState` poll, ≤500 ms,
else `refused(keys_held)`) → if foreground is not the captured window, restore captured focus **once**
(`SetForegroundWindow`; no `AttachThreadInput` default) → re-verify foreground `hwnd`, `pid` +
lifetime, focused control signature, and that the live selected text equals `original_text`
(≤1 retry of the *check* only). Any failure ⇒ `refused(...)` and **no edit**. The remaining
verify→inject OS race is documented and tested, never called atomic.

## 6. Transaction outcomes, injection, verification (brief §8)

States: `prepared` → `injecting` → `attempted` → `verified` | `uncertain` | `refused(reason)` | `failed(reason)`.

Injection = `SendInput` with Unicode `KEYBDINPUT` (UTF-16 code units, surrogate-pair safe), one
commit attempt. Event accounting: 0 inserted events ⇒ `failed(no_input_events)`; fewer than expected
⇒ `uncertain(partial_input)`; full count ⇒ `attempted` only. Verification observes the live range
through UIA read-back (or a fresh capture when read-back is unavailable): observed bytes equal to the
expected transformed bytes ⇒ `verified`; otherwise `uncertain` with the observed bytes recorded.
Never replay, never alternate chord, never fall back to a paste. Only `verified` creates an in-memory
undo token (single use, ≤5 min, live range must still match); no history is edited by the probe.

### §6a. Owner-approved Windows paste cutover (after live Notepad evidence)

The original one-batch Unicode-per-character `SendInput` injection above
is superseded for the live Windows transaction. The owner selected a
**safe Rust clipboard paste adaptation** after the real Notepad probe
queued every character but produced a visibly incorrect full-document
edit with missing line breaks. Keep the capture/token/focus checks and
exact UIA document read-back; publish the transformed text as
`CF_UNICODETEXT` with §7 privacy formats and a delayed-render read
receipt, then issue **one** Ctrl+V keyboard chord. The read receipt
proves clipboard consumption, **not** that the target applied the edit:
only an exact document read-back can yield `verified`. No replay or
Unicode-typing fallback. A missing receipt or unavailable read-back is
uncertain, never upgraded to verified.

The clipboard transaction MUST use §7's strict full-format snapshot
before mutation; private-only or un-duplicable-only clipboards refuse
without touching it, while auxiliary OLE/synthesized formats are skipped
when primary content is captured. Restore
only under the publication sequence+marker guard so a newer user copy
wins, and keep the owner alive long enough for a delayed consumer read.
This applies to temporary capture, Replace and Undo. Explicit Copy may
replace the clipboard at the owner's request even if a private format is
unavailable to the snapshot. A bitmap derived from a captured DIB can be
restored through the DIB representation.
This deliberately does **not** import Handy's default fixed-delay,
text-or-image-only clipboard snapshot, which could discard formats and
overwrite a later copy. Source consulted:
`Handy-main/src-tauri/src/{clipboard.rs,input.rs,paste_tx/windows.rs,paste_tx/mod.rs}`
(MIT, copyright 2025 CJ Pais).

## 7. Clipboard policy (brief §§9–10)

Supported detached formats for snapshot/restore: `CF_UNICODETEXT` (+`CF_LOCALE`), `CF_TEXT`,
`CF_OEMTEXT`, `HTML Format`, `Rich Text Format`, `CF_DIB`, `CF_DIBV5`, `CF_HDROP`, common
safe HGLOBAL registered byte formats (Chromium custom MIME/source metadata, `vscode-editor-data`,
`PNG`/`image/png`/`JFIF`/`GIF`, `text/html`/`text/plain`, `UniformResourceLocator`/`W`,
Shell/DropEffect/`FileName`/`W`, Mozilla URL/custom clipdata, `Clipboard Viewer Ignore`), and
the privacy markers. OLE proxy formats (`DataObject`, `Ole Private Data`) are never fetched via
`GetClipboardData`. Auxiliary un-duplicable OLE/private/GDI formats are skipped when at least
one non-marker content format is captured; a clipboard holding only un-duplicable/private
formats (and no content) refuses mutation (`refused(unsupported_clipboard_format)`).

Caps (explicit limits to test, not measurements): `MAX_SNAPSHOT_BYTES = 32 MiB` aggregate;
`MATERIALIZE_TIMEOUT_MS = 1000`. Delayed rendering (`SetClipboardData` with a null handle) may call
another process, so any format needing materialization is fetched through a **killable helper
process** (`stet-p0-native clip-materialize`), never on the OLE STA thread and never in the host
worker. Helper timeout ⇒ `refused(materialization_timeout)` and no clipboard mutation. An empty
clipboard is a valid state and is preserved as empty.

Publication sets, on every text publication: `ExcludeClipboardContentFromMonitorProcessing`;
`CanIncludeInClipboardHistory` = DWORD 0; `CanUploadToCloudClipboard` = DWORD 0.

Restore race (L16, brief §10): record `GetClipboardSequenceNumber` at publication; restore only when
the current sequence equals the published sequence **and** the clipboard still carries the probe's
publication marker; otherwise `restore_skipped(newer_copy)` — the newer copy always wins, and the
prior snapshot stays in RAM only, briefly. Clipboard read-back verifies **publication only**, never
paste consumption: an unobserved consumption is reported `restore_deferred`, never guessed.

A deferred publication retains the prior snapshot for explicit recovery (`clipboard_restore` /
`clipboard_keep`). Before a new publication the retained snapshot is re-checked against its
publication lineage: a newer copy, a foreign owner or a changed sequence proves the guarded restore
can only skip, so the snapshot is released and the publication proceeds. A still-restorable
snapshot, or one whose own restoration failed (no guard), still refuses the new publication with
`refused(clipboard_recovery_pending)` until the owner chooses.

## 8. Threading / event loops (brief §11; L31, L32, L53, L54)

| Thread/process | Owns |
|---|---|
| main/console thread | CLI, scenario runner, evidence writing, host window |
| hotkey pump thread | `RegisterHotKey` (NULL hwnd, `MOD_NOREPEAT`), `GetMessageW` loop, immediate target/modifier/tick snapshot, unbounded channel send (never blocks) |
| input transaction worker | bounded orchestration: capture → token → verify → inject → verify → outcome |
| OLE STA thread | `CoInitializeEx(APARTMENTTHREADED)` + own HWND; all clipboard calls |
| helper process | delayed-format materialization (inherited anonymous stdio, framed bounded messages, killable) |
| `stet-p0-native-uia` process | windowless MTA UIA (`COINIT_MULTITHREADED`), spawned child, deadline/kill/restart |

The pump increments `input_epoch` on every activation and records activation→enqueue latency. A
separate focus poll (≤100 ms) increments `focus_epoch` when foreground/focused control changes. The
UIA sidecar's first-response budget is **250 ms**; the host kills and restarts the child on timeout
(≤3 restarts per process lifetime, then `refused(hung_broker)`). Measure and record per-stage budgets
plus pump round-trip latency (`PostThreadMessage` self-ping) throughout, including while busy.

## 9. Wire protocols

### 9.1 host ⇄ `stet-p0-native-uia` (one JSON object per line, ≤1 MiB, stderr = diagnostics)

Request: `{"id":<u64>,"op":"capture|read_range|dump_element|ping|slow|hang|shutdown", ...}`
`capture`: `{"hwnd":<int>,"pid":<u32>,"deadline_ms":<int>}`.
`read_range`: `{"hwnd":<int>,"pid":<u32>,"start":<int>,"end":<int>,"deadline_ms":<int>}`.
`slow`: `{"ms":<int>}`; `hang`: `{}` (never answers — deadline/kill/restart test).

Response: `{"id":<u64>,"ok":<bool>,"outcome":"<capture outcome>","error":"<code>","data":{...}}` where
`data` for `selected` carries `pid, hwnd, element_runtime_id[], control_type, class_name, name,
automation_id, is_password, selection_ranges[], text, text_utf8_len, capture_method` and for
`read_range` carries `text, text_utf8_len, matches_expected` (when `expected_sha256` was supplied).
The child never guesses: an unresolved case returns `ambiguous`/`unsupported`, not a default range.

### 9.2 host ⇄ `stet-p0-native-target` (one JSON object per line over stdio, stderr = diagnostics)

Startup: `stet-p0-native-target --scenario plain|two-controls|password|multiselect|destruct [--title <t>]`.
Controls: `edit-main` (multiline edit), `edit-second` (same process, different control), `edit-password`
(`ES_PASSWORD`), `list-multi` (extended-select listbox), `label-status`. Commands (stdin) with a
response line each: `set-text{control,text}`, `get-text{control}`, `focus{control}`, `select{control,start,end}`,
`select-all{control}`, `get-doc-state` (all control texts, focus, selection, HWND, PID),
`close-self{delay_ms}`, `exit`. Unimplemented/unknown control ⇒ `{"ok":false,"error":"..."}`.

## 10. Evidence artifacts

Runtime output under `spikes/p0-native/evidence/p2-<utc-stamp>-<scenario>/`:

* `events.jsonl` — `{ts_ms, stage, detail, budget_ms, notes}` with stages `hotkey, snapshot, capture,
  decision, publish, inject, verify, restore, outcome`.
* `clipboard.jsonl` — `{ts_ms, phase: capture|publish|restore|readback, seq, formats:[{name,id,size,sha256,head_hex}], outcome}`.
* `document.jsonl` — `{ts_ms, phase: before|after, source: uia|clipboard_readback, utf8_len, sha256, expected_sha256, match}`.
* `pump.jsonl` — `{ts_ms, pump_roundtrip_ms, queue_depth, ui_thread_ms}`.
* `summary.json` — per scenario `{scenario, expected, observed, verdict: pass|fail|unverified, budget_ms{}, artifacts[]}`.

`verdict` is never upgraded by hand: `unverified` means the required observation did not happen.

## 11. Scenario matrix

Automatable (probe drives its own disposable fixtures; run as an explicit step, never inside headless tests):

| # | Scenario | Expected |
|---|---|---|
| A1 | `success-verified` — `edit-main` selection `Hello world` | `verified`; document UIA read-back `HELLO WORLD`; clipboard untouched |
| A2 | `empty-selection` — caret in `edit-main`, no selection | `refused(known_empty)`; document unchanged; clipboard untouched |
| A3 | `unsupported` — `list-multi` focused | `refused(unsupported)`; no copy-line fallback |
| A4 | `password` — selection in `edit-password` | `refused(protected)` |
| A5 | `multiple-ranges` — two selections/items | `refused(multiple_ranges)` |
| A6 | `truncated` — selection > 65536 UTF-8 bytes | `refused(truncated)` |
| A7 | `target-lost` — `close-self` scheduled between capture and inject | `refused(target_lost)`; no partial mutation |
| A8 | `same-process-other-control` — focus moves to `edit-second` before inject | `refused(target_mismatch)` |
| A9 | `focus-lost` — foreground switches away; focus restore fails | `refused(focus_lost)`; no edit |
| A10 | `keys-held` — Shift held during trigger | `refused(keys_held)`; no partial mutation |
| A11 | `busy` — F9 repeat + Shift+F9 while active | `Busy`; exactly one injection |
| A12 | `hung-broker` — sidecar `--hang` | deadline → kill → ≤3 restarts → `refused(hung_broker)`; pump stays responsive |
| A13 | `slow-broker` — sidecar `--slow 400` | capture deadline honored; `refused(timeout)`; no edit |
| A14 | `hotkey-conflict` — F9 pre-registered by a second host instance | documented status + fallback binding, no silent failure |
| A15 | `clipboard-format-roundtrip` — seed Unicode/ANSI/OEM+locale/HTML/RTF/DIB/DIBV5/HDROP | all formats restored byte-identical (sha256 per format) |
| A16 | `clipboard-unsupported-format` — private/delayed/unknown handle present | `refused(unsupported_clipboard_format)`; clipboard untouched |
| A17 | `clipboard-size-cap` — >32 MiB aggregate | `refused(snapshot_too_large)`; clipboard untouched |
| A18 | `clipboard-delayed` — provider delays 2 s | helper timeout ⇒ `refused(materialization_timeout)`; clipboard untouched |
| A19 | `restore-race` — external `clip-seed` writes a newer copy before restore | `restore_skipped(newer_copy)`; newer copy intact |
| A20 | `publication` — publish corrected text with privacy markers | seq recorded; three privacy formats present; read-back equals publication (`restore_deferred` if consumption unobserved) |
| A21 | `uncertain-partial` — reduced event count (test mode) | `uncertain(partial_input)`; no replay |
| A22 | `pump-budget` — 100 activations while busy | `pump.jsonl` present; no stall beyond the recorded per-stage budgets |
| A23 | `terminal-refusal` — console window target | `refused(terminal)`; no `Ctrl+C` sent |

Owner-assisted (guided by `tools/p2-runbook.ps1`; recorded in the same evidence format):

| # | Case | Expected |
|---|---|---|
| B1 | Notepad + `fixtures/notepad-scratch.txt`, real selection (mouse + keyboard) | `verified`; document read-back matches; Copy corrected = explicit recovery only — **passed 2026-09-29**: `p2-1790703838-listen/act-{1..4}`, four `verified/pass` |
| B2 | Edge + `fixtures/browser-scratch.html`, `<textarea>` and `contenteditable` selection | `verified` — **passed 2026-09-29**: `p2-1790705369-listen/act-1` (textarea `155..211`) and `p2-1790706808-listen/act-1` (contenteditable `125..193`), both `verified/pass` |
| B3 | Electron fixture (`fixtures/electron/`), `<textarea>` and `contenteditable` selection | `verified` |
| B4 | IME composition in the target, trigger mid-composition | documented outcome, no partial mutation |
| B5 | Elevated target (owner-run `runas`) | `refused(elevated)` |
| B6 | New user copy during an active transaction (owner presses `Ctrl+C` elsewhere) | newer copy wins; published clipboard intact; transaction outcome honest |

## 11a. Amendment 2026-09-29 (integration) — hotkey listening mode

The issued CLI had no command that reacts to a **real** key press, so the owner-assisted rows
B1–B8 (Notepad, Edge, Electron, IME, elevated, new copy, held modifiers, focus loss) had no way to
be executed: they are driven by a human pressing F9 in a real application. `stet-p0-native listen
[--live] [--evidence-dir <dir>] [--max-activations <n>] [--seconds <n>]` is therefore required and
belongs to the same contract as the scenario runner: it registers the §3 hotkeys, runs one complete
transaction per activation against the **current foreground** target (no fake target), prints one
owner-readable line per activation (`act-<n> <binding> <observed> verdict=<v>`), and writes the §10
artifacts per activation under `evidence/p2-<utc-stamp>-listen/act-<n>/`. `F9` = full transaction,
`Shift+F9` = repeat only when a fresh capture equals the saved original, `F10` = cancel before
injection. It must share one transaction implementation with the A1 arm, never a second copy, and it
requires `--live`.


## 12. Boundaries

No production app, no model, no config/profile access, no V1 edit, no owner documents, no OS setting
change, no synthetic-input loops against the P0 UI fixture. Physical runs are explicit opt-in steps;
they are never hidden inside headless tests. The probe and its fixtures are disposable and stay
excluded from any shipping path.
