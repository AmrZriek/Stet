# 06 — Capture Defect: Intermittent "No Text Selected" on First Hotkey Press

Status: DRAFT
Purpose: Root-cause the intermittent first-press empty capture (selection present, correct on
second press), specify the instrumentation that makes a miss never again indistinguishable
from a legitimate "nothing selected" abort, and state the V2 design guarantees + regression
gate that eliminate the class.

## Sources

| Cite | Distinguishing text / symbol |
|---|---|
| `stet/core/app.py:1667` | `def _handle_hotkey_fired(self, hk_cfg: dict)` |
| `stet/core/app.py:1670-1675` | `# Snapshot BEFORE our shell steals the foreground` / `self._snapshot_active_app_hwnd()` |
| `stet/core/app.py:1701-1703` | `if not self._hotkey_busy.acquire(blocking=False):` -> `log("[Hotkey] Fired but already busy — ignoring")` |
| `stet/core/app.py:1741-1743` | `self._show_capturing_shell(strength)` / `threading.Thread(target=self._hotkey_worker` |
| `stet/core/app.py:1750` | `_UIA_CAPTURE_TIMEOUT = 0.25` |
| `stet/core/app.py:1751-1762` | `_CLIPBOARD_POLL_INTERVAL = 0.015`, `_CLIPBOARD_MAX_POLLS = 40`, `_CLIPBOARD_INITIAL_GRACE = 0.05` |
| `stet/core/app.py:1786-1792` | `def _capture_selection(self) -> str` |
| `stet/core/app.py:1800-1806` | `self._restore_capture_focus()` / `log("[Capture] foreground is Stet itself — target lost, aborting")` |
| `stet/core/app.py:1810-1811` | `target_identity = capture_compound_identity()` / `self._capture_target = target_identity` |
| `stet/core/app.py:1836-1854` | `res = self._ipc_client.capture_selection(timeout_ms=1500)` ... `return captured` |
| `stet/core/app.py:1861-1884` | UIA worker thread `StetUIACapture` / `uia_thread.join(timeout=self._UIA_CAPTURE_TIMEOUT)` |
| `stet/core/app.py:1903-1908` | second `if self._foreground_is_self():` abort before the chord |
| `stet/core/app.py:1909-1910` | `time.sleep(0.08)` / `# the hotkey fires on key-down` |
| `stet/core/app.py:1967-1970` | `self._safe_copy("")` / `verify = self._safe_paste()` |
| `stet/core/app.py:1988-2001` | `for attempt in range(self._CLIPBOARD_MAX_POLLS)` / `log(f"[Capture] no selection after {...} polls")` |
| `stet/core/app.py:2013-2026` | `def _empty_selection_hint` / `"Highlight some text in any app first, then press {hotkey_display}"` |
| `stet/core/app.py:2028-2038` | `def _hotkey_worker` / `log(f"[Hotkey] capture_done in {...}ms, chars={...}")` |
| `stet/core/app.py:2322-2340` | `def _on_capture_ready` / empty -> `win.close()` + `_silent_osd_signal.emit(self._empty_selection_hint(panel_hk), "info")` |
| `stet/core/clipboard.py:249-251` | `Prevents modifier collisions in Chromium/Electron/WinUI where a physical Shift` ... `deselect text.` |
| `stet/core/clipboard.py:252-262` | `def _wait_for_mods(conflict_mods, timeout_sec=0.20)` — polls `GetAsyncKeyState` |
| `stet/core/clipboard.py:274-297` | `def _send_ctrl_chord(vk, wait_mods=True)`; lines 286-289 inject `(mod, KEYEVENTF_KEYUP)` for Shift/Alt/Win |
| `crates/stet-core/src/capture_agent.rs:34-64` | `CLIPBOARD_MAX_POLLS: u32 = 40`, `DEFAULT_CAPTURE_TIMEOUT_MS: u64 = 1500`, `MOD_WAIT_TIMEOUT_MS: u64 = 500`, `MOD_WAIT_STEP_MS: u64 = 10` |
| `crates/stet-core/src/capture_agent.rs:220-240` | `pub fn capture_with_env` — UIA first, `if !wait_mods_clear(env, terminal) { return Ok(String::new()); }` |
| `crates/stet-core/src/capture_agent.rs:282-294` | `fn wait_mods_clear` — bounded wait, `return false` on cap |
| `crates/stet-core/src/capture_agent.rs:307-372` | `fn attempt_capture` — clear+verify, `send_copy_chord`, poll `CLIPBOARD_MAX_POLLS` |
| `crates/stet-core/src/capture_agent.rs:385-387` | `if verify_target && !env.foreground_eligible() { return Err(IpcError::AbortedWrongTarget); }` — paste only |
| `crates/stet-core/src/capture_agent.rs:509-524` | `fn send_chord` — second `wait_mods_released`, TOCTOU guard, `return false` (injects NOTHING) |
| `crates/stet-core/src/capture_agent.rs:663-672` | `fn capture_uia` — `foreground_window()` then broker request |
| `crates/stet-core/src/hotkey_host.rs` (live `fire_event`) | `eprintln!("stet-core: hotkey id={id} fired ({})", spec.label)` |
| `crates/stet-core/src/mod_release.rs:1-9` | `Idle --(hotkey, mods held)--> WaitingRelease --(all clear)--> SafeToInject` |
| `docs/SESSION_LOG.md:42-44` | `Shift+F9 intermittent "No text selected" — deferred by user decision` ... `synthetic Shift key-up into Chromium/Electron apps` |
| `app_debug.log:206-216` | live reproduction, 2026-09-13 01:03:12 -> 01:03:15 |

---

## 1. The reproduction that exists in the repo (ground truth, not inference)

`app_debug.log` contains the exact defect, unlabelled. Two consecutive presses, same selection:

```text
[2026-09-13 01:03:12] [Hotkey] fired mode=panel strength=rewrite_polish src=daemon
[2026-09-13 01:03:12] [Window] _show_window called, text length=0
[2026-09-13 01:03:12] [Window] Window shown successfully
[2026-09-13 01:03:12] [Window] capturing shell in 10ms
[2026-09-13 01:03:13] [Capture] Native daemon capture returned empty selection
[2026-09-13 01:03:13] [Hotkey] capture_done in 955ms, chars=0
[2026-09-13 01:03:13] [Window] CorrectionWindow destroyed — reference cleared
[2026-09-13 01:03:14] [Hotkey] fired mode=panel strength=rewrite_polish src=daemon
[2026-09-13 01:03:14] [Window] _show_window called, text length=0
[2026-09-13 01:03:15] [Window] first_paint in 45ms
[2026-09-13 01:03:15] [Window] Window shown successfully
[2026-09-13 01:03:15] [Window] capturing shell in 48ms
[2026-09-13 01:03:15] [Capture] Native daemon capture succeeded: "I've made another app since the last build, note it down and document everything"
[2026-09-13 01:03:15] [Hotkey] capture_done in 267ms, chars=1292
```

Load-bearing facts:
- The hotkey **fired** on press 1 (`src=daemon`) — the hook was installed, the daemon was connected, the shell opened. So "the chord was missed / hook not armed" is falsified by this repro.
- Press 1: **955 ms**, `chars=0`. Press 2: **267 ms**, `chars=1292`. The 3.6x timing gap is the only numeric difference the log preserves.
- Press 1 never logged `first_paint`; press 2 did (`45ms`). Press 1's shell was still mid-map when capture ran (`capturing shell in 10ms`).
- Notably absent: `[Capture] foreground is Stet itself — target lost, aborting` (twice-guarded), `[Hotkey] Fired but already busy — ignoring`, and the in-process UIA/clipboard fallback lines. Their absence is itself evidence.

The message the user sees comes from `app.py:2338` via `_empty_selection_hint` (`app.py:2013-2026`): the generic branch is `"Highlight some text in any app first, then press {hotkey_display}"`. That string is emitted identically for *every* empty-capture mechanism, which is why the symptom is indistinguishable.

---

## 2. Full ordered timeline of one press (threads and processes named)

| # | Actor | Step | Code |
|---|---|---|---|
| 1 | Windows input stack | Physical key-down; `RegisterHotKey` fires **on key-down**, so any modifier is still physically held | `hotkey_host.rs` `wnd_proc` `if msg == W::WM_HOTKEY` |
| 2 | Rust daemon **pump thread** | `fire_event(id)`; swallows if `!SESSION_LIVE`; writes `event.hotkey_fired` under `WRITE_LOCK` | `hotkey_host.rs` `fire_event` |
| 3 | Python **IPC reader thread** | `client.on_event("event.hotkey_fired", ...)` -> `self._hotkey_signal.emit(...)` | `app.py:510` |
| 4 | Qt **main thread** | `_handle_hotkey_fired` -> `_snapshot_active_app_hwnd()` -> `_hotkey_busy.acquire(blocking=False)` -> `_show_capturing_shell()` -> spawn worker | `app.py:1667-1743` |
| 5 | Python **capture worker thread** | `_hotkey_worker` -> `_capture_selection` | `app.py:2028-2038`, `1786` |
| 6 | same | `_restore_capture_focus()` — `SetForegroundWindow(snapshot)` + `time.sleep(0.15)` | `app.py:1800-1801` |
| 7 | same | `if self._foreground_is_self()` abort gate | `app.py:1802-1806` |
| 8 | same | `capture_compound_identity()` snapshot | `app.py:1810-1811` |
| 9 | Python worker -> **Rust serve thread** | `self._ipc_client.capture_selection(timeout_ms=1500)` | `app.py:1841` |
| 10 | Rust serve thread | `dispatch` -> `command.capture_selection` -> `RealAgent::capture_selection` -> `capture_with_env` | `dispatcher.rs:53-61`, `capture_agent.rs:220` |
| 11 | Rust | `capture_uia()` against **`foreground_window()`** | `capture_agent.rs:663-672` |
| 12 | Rust | `wait_mods_clear` — up to 500 ms in 10 ms steps; on cap **returns `Ok("")` with nothing injected** | `capture_agent.rs:238-240, 282-294` |
| 13 | Rust | non-terminal: write `""` + 50 ms + verify + retry | `capture_agent.rs:340-352` |
| 14 | Rust | `send_copy_chord` -> `send_chord`: a **second** 500 ms `wait_mods_released` + TOCTOU guard; `return false` injects nothing | `capture_agent.rs:509-524` |
| 15 | Rust | 50 ms grace + up to 40 x 15 ms polls = 600 ms | `capture_agent.rs:358-371` |
| 16 | Rust -> Python | `{"text": ""}`; Python logs `returned empty selection` and **returns immediately** | `app.py:1844-1854` |
| 17 | Rust | if `Missed`: one alternate attempt (`Ctrl+Insert`) — a second full ~700 ms round | `capture_agent.rs:262-279` |
| 18 | Python main thread | `_capture_ready.emit("")` -> `_on_capture_ready` closes the shell + emits the OSD hint | `app.py:2038, 2322-2340` |

---

## 3. Every branch that can produce the empty-selection outcome

| # | Branch | Exact evidence | Explains "second press works"? |
|---|---|---|---|
| **a** | Capture ran while a conflicting modifier was still physically held -> the bounded wait expired and the chord was **never injected** | `capture_agent.rs:238-240` and `509-524`; caps `MOD_WAIT_TIMEOUT_MS = 500` (`:62`). No synthetic key-up is sent on this path | **Yes, strongly.** Shift+F9 fires on key-down with Shift held. Press 2 = Shift released. Cost of the two chained 500 ms waits (~+650 ms) matches the observed **955 ms**. Dead for plain **F9** (no modifier). |
| **b** | Chord missed entirely because the hook was not yet installed/armed | Falsified here: `[Hotkey] fired ... src=daemon` + a shell opened on press 1. An unarmed hook produces *no* event and *no* window — not this symptom | No |
| **c** | UIA returned empty while the clipboard fallback was skipped or raced | **Confirmed structural defect.** `app.py:1854` `return captured` returns the daemon's empty **unconditionally**; Python's own UIA + Ctrl+C + 40-poll path (`app.py:1861-2001`) is never reached on a daemon-empty result. Rust's `capture_uia` also queries only `foreground_window()` (`capture_agent.rs:663-672`) | Makes (a) and (d) **unrecoverable** — the amplifier, not the origin |
| **d** | The focus/foreground guard aborted the capture | Two gates: `app.py:1802-1806` and `1903-1908`, each logging `"[Capture] foreground is Stet itself — target lost, aborting"`. **That line is absent from the repro.** But the daemon path has **no foreground gate at all** (`capture_agent.rs:220-240` vs the paste-only gate at `385-387`), so a self/unready foreground produces an unlogged empty | **Yes.** Press 1's shell had no `first_paint` (`capturing shell in 10ms`); the Qt shell maps and can re-take the foreground after the `SetForegroundWindow` restore, so `Ctrl+C` lands on Stet's own window -> empty. Press 2 recreated the shell after `CorrectionWindow destroyed` and won the race. |
| **e** | A busy/latch guard from a prior run blocked it | `app.py:1701-1703` logs `"[Hotkey] Fired but already busy — ignoring"` **and returns before showing a shell**. The repro shows the shell opening, so the lock was free. Falsified | No |
| **f** | Daemon connection mid-reconnect | `app.py:1835` gates on `is_connected()`; a failure logs `Native daemon error (...), falling back to Win32 in-process` and falls through to the 650 ms in-process poll path. The repro logged `returned empty selection`, proving a connected daemon returned a result. Falsified | No |

---

## 4. The 2026-08-31 note: tested, and it is **wrong as written**

`docs/SESSION_LOG.md:44` asserts:

> hotkey fires on F9 key-down while Shift is still held; `_send_ctrl_chord` injects a synthetic Shift key-up into Chromium/Electron apps, which can drop the selection before Ctrl+C copies.

Verdict: **FALSIFIED for the live path.** The claim describes the *Python* chord builder (`clipboard.py:286-289`: `for mod in (VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN): if GetAsyncKeyState(mod) & 0x8000: events.append((mod, KEYEVENTF_KEYUP))`). That code runs only when Python owns the chord. In the repro the hotkey was `src=daemon`, and the Rust capture path **never injects a synthetic key-up**: `send_chord` (`capture_agent.rs:509-524`) is explicitly documented and coded to return `false` *injecting NOTHING* rather than release a held modifier, and the module docs state the invariant (`capture_agent.rs:515-518`: "a synthetic release KEYUP would deselect the selection and empty the first capture, so abort cleanly instead").

The real Shift+F9 mechanism is **not a deselection** — it is **a bounded wait that expires and silently aborts** (branch a). The selection is left perfectly intact; the chord is simply never sent, and the empty result is byte-identical to "nothing selected". The note reached the right symptom and the wrong mechanism, and it remains live only on the ctypes fallback path (`hotkey_path != daemon`), not on the default Rust host.

---

## 5. Ranked hypotheses

### H1 — MOST PROBABLE: first-press capture executes against a foreground that is still Stet's own shell, and the daemon capture path has no foreground gate to detect it

Root cause: the ordering contract "capture BEFORE any window takes foreground" is **not actually enforced on the first press**. The shell is mapped on the main thread (`_show_capturing_shell`, `app.py:2298`) while the worker thread races it. Press 1 logged `capturing shell in 10ms` and never logged `first_paint`; the `SetForegroundWindow` restore (`app.py:1800-1801`) can be re-overtaken by Qt's window mapping. Python's own guard (`app.py:1802-1806`) checks the foreground only *once, before* the 80 ms settle and the RPC (`app.py:1909`), and the Rust capture path performs **no** foreground check at all (`capture_agent.rs:220-240`; the only `foreground_eligible` gate is in `paste_with_env`, `:385-387`). UIA then queries `foreground_window()` (`capture_agent.rs:663-672`) — Stet's shell — and the copy chord is injected into it. Nothing is selected there; the result is `Ok("")`.

Second press works because the failed press closed the shell (`app.py:2330-2334`, logged `CorrectionWindow destroyed`), so the target app again owns the foreground when the capture runs — and this time the shell-mapping race is not in play.

Why it is intermittent: it is a genuine scheduling race between a main-thread Qt map and a worker-thread `SetForegroundWindow`, not a deterministic bug. It explains both F9 and Shift+F9, which H2 cannot.

Discriminator: add a typed reason to the daemon's capture reply and log it. `foreground_self` / `foreground_not_eligible` -> H1.

### H2 — Live, and the better fit for Shift+F9 specifically: the conflated modifier waits abort silently

Two chained 500 ms waits exist on one capture: `capture_with_env`'s `wait_mods_clear` (`capture_agent.rs:238-240`) and, inside `send_chord`, a **second** `wait_mods_released` plus TOCTOU guard (`capture_agent.rs:509-524`). Either can return `false`, and every `false` path collapses to `Ok(String::new())` — identical to a legitimate empty selection. For a Shift+F9 press the user holds Shift through key-down; a hold slightly longer than the cap aborts the press while the selection is untouched. The ~650 ms consumed by that chain plus the clear/verify block matches the observed **955 ms**.

Discriminator: the same typed reason — `modifier_timeout`. Splitting the two waits' durations into the reply separates this from H1 immediately.

### H3 — Confirmed amplifier (not the origin): the fallback is dead code on the daemon-empty path

`app.py:1844-1854` returns the daemon's empty result *before* the in-process UIA reader (`app.py:1861-1884`) and the 40-poll Ctrl+C loop (`app.py:1988-2001`) ever run. Whatever H1 or H2 causes the daemon's empty, V1 cannot recover from it — the fallback chain that the code documents as a safety net (`app.py:1787`, `1751-1762`) is unreachable on this branch.

### Falsified
- **(b)** hook not armed — the hotkey fired and the shell opened (`app_debug.log:206-208`).
- **(e)** busy latch — would log `Fired but already busy — ignoring` and would not open a shell; the shell opened (`app.py:1701-1703`).
- **(f)** daemon reconnect — the daemon answered with `returned empty selection` (`app.py:1852`).
- **The 2026-08-31 mechanism** (synthetic Shift key-up deselection) — no key-up exists on the Rust path (section 4).

### Separating H1 from H2 without guessing
The log cannot separate them, because **both produce the byte-identical `{"text": ""}` and the same OSD string**. One experiment settles it: instrument the daemon to return a named capture outcome (H1's reasons vs `modifier_timeout`) and reproduce a first-press miss. That is the first item in section 6 and the reason section 6 exists.

---

## 6. Why the defect is invisible, and the exact instrumentation V2 must emit

### Missing instrumentation
1. `capture_with_env` collapses **five distinct causes** into `Ok(String::new())`: `timeout_ms == 0` (`:221-223`), UIA-empty (`:226-231`), modifier-wait expiry (`:238-240`), chord-injection refusal (`Aborted`), and poll exhaustion (`Missed`). None is distinguishable downstream.
2. The Python daemon branch logs one line for all of them (`app.py:1852`), and `_empty_selection_hint` (`app.py:2013-2026`) emits the generic hint unless `_terminal_capture_refused` or `_target_lost` happens to be set.
3. The daemon's own stderr carries only fire confirmations (`hotkey_host.rs` `fire_event`), no capture outcome.
4. No timing is recorded per branch, so a 955 ms two-wait abort and a 267 ms success are the only signal a human can read.

### Required event taxonomy — one record per press
V2 MUST emit exactly one structured `capture_attempt` record per hotkey press, with an enumerated reason. The reason set is closed; every early return maps to one variant.

| Reason | Trigger |
|---|---|
| `captured` | text returned |
| `uia_captured` | UIA path succeeded |
| `no_selection` | both chords injected, polls exhausted, clipboard empty |
| `foreground_self` | foreground HWND owned by Stet's own PID |
| `foreground_not_eligible` | foreground is not an eligible external target |
| `foreground_unreadable` | identity unreadable / access denied (fails closed) |
| `modifier_timeout` | a modifier was still held after the 500 ms cap — **chord never injected** |
| `chord_refused` | injection declined (TOCTOU guard) |
| `uia_timeout` | UIA budget exhausted, clipboard fallback entered |
| `busy_dropped` | a prior press was in flight |
| `not_ready` | daemon not ready |
| `terminal_refused` | terminal-safe path found no selection |

### Required timings (monotonic, ms) on that record
`t_hotkey_wm` (WM_HOTKEY), `t_python_dispatch`, `t_shell_visible`, `t_capture_enter`, `t_foreground_before`, `t_foreground_after_restore`, `t_uia_start`, `t_uia_end`, `t_mod_wait_total` (**with the two wait phases reported separately** — this is what separates H1 from H2), `t_chord_inject`, `t_first_poll`, `t_result`, `attempt_index` (1 = primary, 2 = alternate).

Invariants the record must satisfy: (i) a miss and a legitimate nothing-selected NEVER share a reason or a message; (ii) every reason is reachable in a unit test; (iii) `foreground_self` requires the foreground HWND *and* the owning PID *and* Stet's PID in the record.

---

## 7. V2 design requirements

### The ordering invariant (the elimination mechanism)
Verdict: **ADD**. Capture MUST be ordered so that the copy chord can never be injected while Stet owns, or is about to own, the foreground:
1. On hotkey fire the core records the target identity **before any Stet window is created or shown** (the existing `_snapshot_active_app_hwnd` intent, `app.py:1670-1675`, made a hard precondition rather than a best-effort try/except).
2. **No Stet window may be shown, mapped, activated, or raised on the capture path.** The shell is painted only after capture completes or fails. V1's "instant shell" (`app.py:2298-2311`, `_hotkey_rx_ts`) is **DROPPED** in its current form: it is the very thing that can steal the foreground mid-capture.
3. Immediately before injection, the core MUST re-verify the foreground is an eligible external target (`TargetEligibility::EligibleExternal`, `focus_target.rs`) **and** record the result; on failure it MUST abort with `foreground_self` / `foreground_not_eligible`, never with a generic empty.
4. The paste path's existing gate (`capture_agent.rs:385-387`) is the model: the capture path MUST acquire the equivalent gate it currently lacks.

### What must NOT be re-introduced
- **`SetForegroundWindow` + snapshot round-trip on the capture path.** `_restore_capture_focus` (`app.py:1065-1093`) exists solely to undo Stet's own focus theft. With requirement 2 the theft never happens and the round-trip — including its `time.sleep(0.15)` and its race window — is dropped entirely.
- **"Self-foreground abort" as a *recovery* path.** Any code whose job is to detect that Stet stole the foreground is a symptom of the ordering bug. V2 detects the condition only as a *checkable precondition* with a named reason (`foreground_self`), never as a repair step.
- **Synthetic modifier key-ups** (`clipboard.py:286-289`). Never inject a `KEYEVENTF_KEYUP` for a key Stet did not press down. `capture_agent.rs:509-524` already encodes this; it must survive as an invariant with a test.
- **Chained duplicate modifier waits.** One witness, one wait, one cap. Two independent 500 ms waits on one capture (H2) is a defect regardless of H1's disposition.

### Arming / readiness precondition for the keyboard hook
- The host MUST publish an explicit `hotkeys_armed` state; a press may only be dispatched when that state is true. The current host silently swallows when `!SESSION_LIVE` (`hotkey_host.rs` `fire_event`: `hotkey id={id} swallowed (no live session)`) — a swallowed press is another invisible miss.
- `event.hotkey_fired` MUST NOT be delivered while the session is not ready; instead the press is recorded as `not_ready` and, where the OS permits, re-delivered once readiness arrives.
- Arming MUST be confirmed by OS acknowledgement before the UI reports the shortcut as active; `hosted_count`/`failed` (`dispatcher.rs:76-89`) is the record of that acknowledgement, and a failed combo MUST surface as a named readiness failure, never a silent no-fire.

### Capture completeness
The typed reason must be carried across every process boundary. If capture ever runs in-process again, an empty daemon/capture reply MUST fall through to the next backend rather than return (`app.py:1854` is the anti-pattern to forbid).

---

## 8. Regression gate

**Scenario (must pass before the V2 capture path ships).** Two target classes, both cold-start, both first-press:

| Axis | Values |
|---|---|
| Target A | Native Win32 edit control (Notepad) |
| Target B | Chromium/Electron `contenteditable` (a live browser page) |
| Start state | App cold-started **after** the target app already has the selection; **first** press of the session |
| Shortcut | The single-modifier `Shift+F9` **and** the bare `F9` |
| Repetition | 50 consecutive cold-start first-presses per (target, shortcut); >=1 selection of >=200 chars |
| Assertion | **50/50 presses capture the exact selection** — a single empty result fails the gate |
| Required evidence | Each press emits the `capture_attempt` record with reason `captured` (or `uia_captured`), `attempt_index == 1`, and `t_mod_wait_total` within the cap |

**Making it deterministic enough to trust.**
1. **Cold start is scripted, not manual.** Launch the core, wait for the explicit `hotkeys_armed` readiness signal (section 7), *then* focus the target, *then* select, *then* synthesize the press. This removes the "was the hook armed?" confound that made V1's failures unattributable.
2. **Force the race, do not hope for it.** Add a test-only fault injector that delays the Stet window map by a configurable 0–250 ms on the first press. Under the V1 ordering this reproduces the empty capture deterministically; under the V2 invariant (no window on the capture path) it must have **no** observable effect. A gate that cannot fail on V1 is not a gate.
3. **Modifier timing is swept, not fixed.** Drive `Shift+F9` with hold durations of 50/150/400/600/900 ms. Any hold that yields an empty result fails the gate. This pins H2 permanently: once implemented, no hold duration may produce `Ok("")` with the selection intact.
4. **Reject the V1 blind spot explicitly.** The gate MUST assert that an empty capture carries a *specific* reason and a *specific* user message distinct from the generic hint (`app.py:2026`); a bare `no_selection` with a live foreground selection and an intact target is treated as a **harness failure**, not a pass.
5. **Fix the fallback before gating it.** Requirement: the in-process UIA + clipboard chain runs whenever the primary backend returns empty; a gate that only exercises the daemon path would leave H3 untested.

---

## 9. Verdict summary

| Item | Verdict |
|---|---|
| Ordering invariant: capture before any Stet window takes foreground | **ADD** (hard precondition) |
| Instant capturing shell on the hotkey tick (`app.py:2298-2311`) | **DROP** (it is the race's other half) |
| `_restore_capture_focus` / `SetForegroundWindow` round-trip (`app.py:1065-1093`) | **DROP** |
| Self-foreground abort as a recovery step | **DROP** (demote to a named precondition check) |
| Synthetic modifier key-up in the chord (`clipboard.py:286-289`) | **DROP** (already absent in Rust; keep the invariant + test) |
| Two chained 500 ms modifier waits (`capture_agent.rs:238-240`, `509-524`) | **SIMPLIFY** to one witness / one cap |
| `return captured` on a daemon-empty reply (`app.py:1854`) | **DROP** — must fall through |
| Capture-time `foreground_eligible` gate | **ADD** (mirror `capture_agent.rs:385-387`) |
| Typed `capture_attempt` reason + timings | **ADD** |
| Explicit `hotkeys_armed` readiness | **ADD** |
| `Ok("")` as the only empty representation | **DROP** — replaced by a typed outcome |
