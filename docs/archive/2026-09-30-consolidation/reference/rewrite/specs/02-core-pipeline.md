# 02 — Core Pipeline (Hotkey → Capture → Present → Paste, Config, History, Lifecycle, Updater)

Status: **DRAFT**
Purpose: Behaviour spec for every non-UI, non-LLM runtime behaviour of V1 so a Rust engineer can write NEW V2 code; evidence base for the settings cull and for the capture-defect investigation.

## Sources

| Ref | Where | Distinguishing text |
|---|---|---|
| `stet/core/app.py:432-679` | `class StetApp` `__init__` (boot wiring) | `self._max_hotkey_retries = 12` |
| `stet/core/app.py:217-253` | hotkey parse + diff | `def parse_hotkey_string(combo: str) -> tuple[int, int]:` |
| `stet/core/app.py:255-283` | WM_HOTKEY filter | `class WinHotkeyFilter(QAbstractNativeEventFilter):` |
| `stet/core/app.py:318-430` | terminal guard | `def _is_terminal_or_ide(hwnd) -> bool:` |
| `stet/core/app.py:1046-1121` | focus snapshot/restore | `def _restore_capture_focus(self) -> bool:` |
| `stet/core/app.py:1277-1562` | hotkey registration/ownership | `def _reconcile_hotkey_owner(self) -> None:` |
| `stet/core/app.py:1667-1758` | fire dispatch | `def _handle_hotkey_fired(self, hk_cfg: dict):` |
| `stet/core/app.py:1749-1758` | capture timing constants | `_UIA_CAPTURE_TIMEOUT = 0.25` |
| `stet/core/app.py:1786-2000` | capture path | `def _capture_selection(self) -> str:` |
| `stet/core/app.py:2002-2026` | empty-capture messaging | `def _empty_selection_hint(self, hotkey_display: str) -> str:` |
| `stet/core/app.py:2028-2055` | panel worker | `def _hotkey_worker(self):` |
| `stet/core/app.py:2057-2181` | silent worker | `def _silent_hotkey_worker(self, strength: str, custom_prompt: str = ""):` |
| `stet/core/app.py:2184-2212` | readiness / wait | `def _is_model_ready(self) -> bool:` |
| `stet/core/app.py:2322-2369` | instant-shell fill | `def _on_capture_ready(self, text: str, strength: str):` |
| `stet/core/app.py:2399-2465` | window show / foreground | `def _show_window(self, text: str, initial_strength: str = "full_correction", activate: bool = True):` |
| `stet/core/app.py:2527-2620` | paste mechanics | `def _paste_text(self, text: str):` |
| `stet/core/app.py:2622-2672` | undo | `def _undo_correction(self, entry_id: str):` |
| `stet/core/app.py:3536-3599` | teardown | `def _quit(self):` |
| `stet/core/app.py:3603-3661` | update check thread | `class AppUpdateChecker(QThread):` |
| `stet/core/clipboard.py:22` | UIA cap | `MAX_TEXT_LENGTH = 50000` |
| `stet/core/clipboard.py:106-110` | privacy formats | `"ExcludeClipboardContentFromClipboardHistory"` |
| `stet/core/clipboard.py:245-334` | modifier waits + chords | `def _send_ctrl_chord(vk: int, wait_mods: bool = True) -> None:` |
| `stet/core/clipboard.py:390-533` | UIA COM capture | `def _read_selection_uia_struct() -> UiaCapture \| None:` |
| `stet/core/input.py:24-64` | wire error taxonomy | `ABORTED_WRONG_TARGET = "aborted_wrong_target"` |
| `stet/core/input.py:108-136` | shortcut normalization | `_MODIFIER_ORDER = ("command", "control", "option", "shift")` |
| `stet/core/input.py:222-247` | compound identity | `def capture_compound_identity() -> CompoundIdentity:` |
| `stet/core/config.py:113-507` | config manager | `class ConfigManager:` |
| `stet/core/history.py:25-160` | history store | `class CorrectionHistory:` |
| `stet/core/ipc_client.py:1-612` | IPC client | `DEFAULT_PIPE_NAME = r"\\.\pipe\stet_ipc_v2"` |
| `stet/core/native_daemon.py:21-226` | daemon launch | `BOOTSTRAP_MAGIC = b"STET"` |
| `stet/core/utils.py:29-66` | log + asset pick | `_LOG_MAX_BYTES = 2 * 1024 * 1024` |
| `stet/main.py:20-229` | boot + instance lock | `_win_lock_key = f"Global\\{_lock_key}"` |
| `stet/constants.py:17-427` | version, URLs, DEFAULT_CONFIG | `DEFAULT_CONFIG: dict = {` |
| `stet/update.py:1-550` | updater + installer CLI | `def _safe_extract(zip_ref: zipfile.ZipFile, dest: Path):` |
| `stet/uninstall.py:1-209` | uninstaller | `def _create_cleanup_bat(install_dir: Path, purge: bool) -> Path:` |
| `stet/windows_installer_payload.py:58-1587` | installer wizard | `class InstallWorker(QThread):` |
| `startup.vbs:1-44` | source-build launcher | `shell.CurrentDirectory = scriptDir` |
| `run.bat:1-93` | dev launcher | `if /i "%~1"=="--admin" (` |

---

## 0. Executive findings

1. **The capture path has five distinct "nothing selected" exits**, only two of which mean "the user did not select text". The first-press defect lives in the focus-restore window (`app.py:1800-1812`, `app.py:1902-1909`) — see §2.7.
2. **The clipboard is written or cleared on every single capture attempt**, non-terminal path always does `_safe_copy("")` first (`app.py:1967`). Any user copy during the capture window is destroyed.
3. **Two owners fight over `RegisterHotKey`** (`app.py:1277-1354`), with a 5 s watchdog reconciling them and a 12-attempt retry ladder for error 1409. All of it dies with the bridge.
4. **9 of 94 default config keys are dead or never reach a consumer**; a further 30 are sampling knobs written only by the settings UI and never sent to llama-server (LLM layer owns those verdicts — see `01-llm-layer.md`).
5. **The updater is the security-good part of V1** — HTTPS chokepoint, mandatory SHA-256, hardened ZIP extraction (`update.py:78-107`, `update.py:202-234`). Must be reproduced, not simplified away.

---

## 1. Hotkey model

### 1.1 Config shape

A hotkey profile is a heterogeneous list under key `hotkeys` (`constants.py:314-318`):

```json
"hotkeys": [
  {"shortcut": "f9",       "mode": "panel",  "strength": "full_correction"},
  {"shortcut": "f10",      "mode": "silent", "strength": "spelling_only"},
  {"shortcut": "shift+f9", "mode": "panel",  "strength": "rewrite_polish"}
]
```

Field semantics (all four read at `app.py:1691-1694`, plus `custom_prompt` consumed at `app.py:1694`):

| Field | Type | Values | Notes |
|---|---|---|---|
| `shortcut` | string | `mod+...+key`, lowercase-normalized | `.lower().strip()` at `app.py:1364`, `app.py:1432` |
| `mode` | string | `panel` \| `silent` | anything else falls through to the panel branch (`app.py:1737` tests `== "silent"`) |
| `strength` | string | `spelling_only` \| `full_correction` \| `rewrite_polish` \| `custom_patch` \| custom-mode name | index into `correction_modes` |
| `custom_prompt` | string | free text | overrides the mode prompt for this fire only |

Legacy shape (migrated away, `config.py:174-197`): scalar keys `hotkey`, `silent_hotkey`, `silent_strength`. Also dead: `correction_mode` 0/1 (`config.py:164-172`).

### 1.2 Parse / serialize rules

Parse — `parse_hotkey_string` (`app.py:217-233`):

```
PSEUDO parse_hotkey_string(combo):
  mods = MOD_NOREPEAT (0x4000)                  # always set
  vk   = 0
  for part in split(combo, "+") after lower/trim:
    if part in MOD_MAP:  mods |= MOD_MAP[part]  # ctrl|control, alt, shift, win|windows|super
    elif part in VK_MAP: vk = VK_MAP[part]
    else: return (0, 0)                         # UNKNOWN TOKEN KILLS THE WHOLE COMBO
  return (mods, vk)
```

Data (verbatim, `app.py:180-215`) — modifier map `{ctrl,control→MOD_CONTROL; alt→MOD_ALT; shift→MOD_SHIFT; win,windows,super→MOD_WIN}`; key map covers `f1..f12`, `space,enter,tab,escape,backspace,delete,insert,home,end,pageup,pagedown,up,down,left,right,pause,scroll lock,print screen,numlock,capslock`, punctuation (`period/.`, `slash//`, `comma/,`, `semicolon/;`, `equal/=`, `minus/-`, `tilde/backtick`, `bracketleft/[`, `bracketright/]`, `backslash/\`, `quote/'`), plus generated `a..z` → `0x41+c` and `0..9` → `0x30+c`.

Facts: a bare key (`"f9"`) is legal and yields `mods = MOD_NOREPEAT` only. A modifier-only combo (`"ctrl+shift"`) yields `vk == 0` and is rejected at the call site (`app.py:1504`: `if vk == 0: continue` — note: silently skipped, NOT surfaced to the user). Serialize: none — the stored string is written back verbatim by the settings UI.

### 1.3 Conflict handling and the dual-owner logic

`hotkeys` is owned by exactly one of two hosts. Selection input: `hotkey_host` ∈ {`rust`, `python`} (`constants.py:330`), plus daemon connectivity.

```
PSEUDO register_hotkeys(force):
  if force is False and monotonic() - _last_register_ts < 0.5: return   # debounce, app.py:1416-1419
  desired = { shortcut -> hk_cfg }                                      # app.py:1430-1436
  if hotkey_host == "rust" and daemon_connected:
      if daemon.register_hotkeys(specs) returns hosted_count > 0:
          release all ctypes handles         # app.py:1445
          owner = "daemon"; cancel retry timer; RETURN
  if hotkey_host != "rust" and daemon_connected:
      daemon.unregister_hotkeys()            # app.py:1461
  (to_unreg, to_reg, unchanged) = diff(registered, desired)             # app.py:1464-1465
  UnregisterKey(None, id) for to_unreg                                  # app.py:1470-1481
  for shortcut in to_reg:                                               # app.py:1485-1521
      hotkey_id = 1000 + index
      RegisterHotKey(None, id, mods, vk)  # 0 => OSError(GetLastError())
      filter.register_callback(id, -> emit hk_cfg with _src="ctypes")
```

`compute_hotkey_diff` (`app.py:235-253`) returns sorted `(old-new, new-old, old&new)`; unchanged combos are never touched. The docstring states the intent verbatim: *"unchanged combos are left alone (zero churn), which avoids the unregister/re-register churn that causes 1409 collisions and single-instance lock issues"*.

**Failure handling is deliberately non-atomic** (`app.py:1530-1558`): successful registrations are kept even when a sibling combo fails — the code comments `# keep successful registrations (no rollback of working hotkeys)`. Only if the error is `1409` / `"already registered"` does it retry:

```
retry_count < 12:
   retry_count += 1
   delay_ms = min(1500 * retry_count, 4000)      # 1.5s,3s,4.5s..capped 4s, 12 attempts ≈ 47s
   single-shot timer -> register(force=True, is_retry=True)
else: tray warning "Could not register hotkey '<sc>'. Try running as administrator or change it in settings."
```

Non-1409 failures go straight to the same tray warning, no retry (`app.py:1552-1558`).

**Owner watchdog** — `_hotkey_owner_timer.start(5000)` (`app.py:586`), reconciled by `_reconcile_hotkey_owner` (`app.py:1325-1354`): computes `want = "daemon" if (hotkey_host=="rust" and connected) else "ctypes"`, compares against `_path_stats["hotkey_owner"]`, and re-registers with `force=True` on drift, releasing the daemon side first when flipping to ctypes. A `_hotkey_reconciling` flag prevents re-entry.

Dispatch sources (`_src`), three today: `daemon` (event `event.hotkey_fired`, `app.py:510`), `ctypes` (native event filter, `app.py:1517`), `tray` (`app.py:1126`). **Precedence is by ownership, not priority**: whichever host holds the combos is the only one that fires; the tray path is out-of-band and bypasses registration entirely. Both daemon and ctypes paths converge on `_hotkey_signal.emit(hk_cfg)` → `_handle_hotkey_fired`.

**Verdicts.** `hotkey_host` — DROP (one owner in V2: `stet-core`). `use_native_daemon` — DROP. `_register_hotkeys_via_daemon` / `_release_ctypes_hotkeys` / `_reconcile_hotkey_owner` / `_path_stats` owner field / `WinHotkeyFilter` / the ctypes registration ladder — DROP (bridge-only). Diff-based registration, the 1409 retry ladder, and the 0.5 s debounce — KEEP in `stet-core`. `parse_hotkey_string` VK table — TRANSLATE to a Rust `FromStr`; SIMPLIFY by returning a typed error instead of `(0,0)` so a bad combo is user-visible.

---

## 2. Capture path — hotkey fire to text-in-hand

### 2.1 Ordered steps, panel mode

```
 1. _handle_hotkey_fired(hk_cfg)                                   app.py:1667
    a. _snapshot_active_app_hwnd()  (record foreign foreground hwnd; never self/explorer)
    b. _target_lost = False
    c. auto-detect model; spawn load if none                    app.py:1676-1682
    d. bump path stat; log "[Hotkey] fired mode=.. src=.."
    e. FAST PATH: if _is_window_alive() or _window_opening -> focus it and RETURN  app.py:1713-1718
    f. acquire _hotkey_busy non-blocking; on failure log "already busy — ignoring" + RETURN
    g. re-check window under lock; release + RETURN if it appeared
 2. panel branch                                                    app.py:1740-1752
    _window_opening = True; _hotkey_rx_ts = monotonic()
    _pending_panel_strength = strength; _pending_panel_custom_prompt = custom_prompt
    _show_capturing_shell()   # paints empty popup, activate=False, SW_SHOWNOACTIVATE
    spawn thread _hotkey_worker
 3. _hotkey_worker (background)                                     app.py:2028
    selected = _capture_selection()
    _capture_ready.emit(strip(selected), strength)                  # to main thread
    finally: restore clipboard (if _old_clip); release _hotkey_busy
 4. _on_capture_ready(text, strength)  (main thread)                app.py:2322
    empty  -> close shell (only if shell has no original text); throttled OSD info; RETURN
    large  -> emit large-doc warning if words > large_doc_warning_words
    alive  -> set_captured_text + _activate_window_to_foreground
    else   -> _show_window(text, strength)
```

### 2.2 `_capture_selection` — exhaustive ordered branch table

Backends are tried in this exact order (`app.py:1786-2000`):

| # | Guard / step | Line | Abort result |
|---|---|---|---|
| P0 | `_restore_capture_focus()` then `_foreground_is_self()` | `1800-1806` | `_target_lost=True`, bump `empty`, **return `""`** |
| P1 | `capture_compound_identity()` → `_capture_target`; `_terminal_capture_refused=False` | `1810-1813` | — |
| B1 | macOS backend | `1815-1824` | returns its own text/"" (out of scope: macOS blocked) |
| B2 | IPC daemon `capture_selection(timeout_ms=1500)` | `1825-1845` | `res["text"]` (possibly `""` → bump `empty`, **return `""`**); `res["error"]` → fall through to UIA; exception → fall through |
| B3 | UIA in daemon thread, `join(0.25)` | `1848-1884` | thread still alive → log `UIA capture timed out — falling back to clipboard`, `uia_text=""` |
| B3a | UIA text non-empty | `1885-1900` | bump `uia`; if `_last_capture_truncated` log WARNING; **set `_old_clip = read()`**; return text |
| P2 | `_is_terminal_or_ide(GetForegroundWindow())` | `1902-1908` | sets `terminal_safe_copy` / `_target_is_terminal` only |
| P3 | `_foreground_is_self()` re-check | `1909-1916` | `_target_lost=True`, bump `empty`, **return `""`** |
| W1 | `sleep(0.08)` "message queue settle" | `1920` | — |
| W2 | `_old_clip = read()` | `1922` | — |
| T1 | **terminal branch**: `_send_ctrl_shift_chord(VK_C)`; `sleep(0.05)`; 40 × (`sleep(0.015)`; read) returning first non-empty `clip != _old_clip` | `1925-1950` | falls to T2 |
| T2 | last-resort non-empty-and-different read | `1952-1960` | else `_terminal_capture_refused=True`, bump `empty`, restore `_old_clip`, **return `""`** |
| N1 | **non-terminal**: `_safe_copy("")`; `sleep(0.05)`; verify read; if non-empty retry once (`sleep(0.05)`, clear, `sleep(0.05)`, read); log `clipboard clear STILL failed — proceeding anyway` | `1967-1982` | never aborts |
| N2 | `_send_ctrl_chord(VK_C)`; `sleep(0.05)` grace | `1984-1986` | — |
| N3 | 40 × (`sleep(0.015)`; read) returning first **non-empty** clip | `1988-1997` | — |
| N4 | poll exhausted | `1999-2005` | bump `empty`; restore `_old_clip`; **return `""`** |

### 2.3 UIA path detail

`_read_selection_uia_struct` (`clipboard.py:390-533`) — hand-rolled COM by vtable index, `CoInitializeEx(NULL, COINIT_MULTITHREADED)`:

| Step | Call | vtable idx | GUID / value |
|---|---|---|---|
| 1 | `CoCreateInstance` | — | `CLSID_CUIAutomation {ff48dba4-bf32-4f70-a61e-f3b2f166a537}`, `IID_IUIAutomation {30cbe57d-d9d0-4a2a-ab13-7ac5ac4825ee}`, `CLSCTX_INPROC_SERVER=1` |
| 2 | `GetFocusedElement` | 8 | → `p_elem` |
| 3 | `GetCurrentPattern` | 16 | pattern id `10014` = `TextPattern` |
| 4 | `GetSelection` | 3 | → `IUIAutomationTextRangeArray` |
| 5 | `get_Length` | 3 | `<= 0` → None |
| 6 | `GetElement(0)` | 4 | first range only |
| 7 | `GetText(maxLength=50000)` | 12 | BSTR via `SysFreeString` |

Every failure returns `None` → caller falls back. Returns `UiaCapture(text, truncated = len>=50000, selection_range_count, document_range_match=True, newline_normalized = "\r\n" in text or "\r" in text)`. Note `document_range_match` is **hardcoded True** (`clipboard.py:527`) — it carries no information; do not port it as a signal.

### 2.4 Clipboard-copy fallback + timing

Values (`app.py:1750-1757`) as data:

```
_UIA_CAPTURE_TIMEOUT      = 0.25     # s — bounds a frozen target COM/UI thread
_CLIPBOARD_POLL_INTERVAL  = 0.015    # s between polls
_CLIPBOARD_MAX_POLLS      = 40       # 40 attempts = 600 ms
_CLIPBOARD_INITIAL_GRACE  = 0.05     # s before first poll
```

Worst case ≈ 0.08 (settle) + 0.05 + 0.05 + 0.05 (clear-verify retry) + 0.05 (grace) + 0.60 (polls) ≈ **0.88 s**, plus up to 1.5 s in the daemon and 0.25 s in UIA when those are tried first. The code comment records the predecessor value: `# 50 ms + 40 * 15 ms = 650 ms worst case (was 230 ms, which timed out on modern web/Electron apps)`.

Terminal branch deliberately **never clears the clipboard**; comment at `app.py:1927-1933` explains why: `Clearing the clipboard deselects text in terminal apps, which means the subsequent Ctrl+Shift+C copy has nothing to capture`.

### 2.5 Terminal detection (`_is_terminal_or_ide`, `app.py:318-430`)

Decision table, **fail-closed**:

| Signal | Outcome |
|---|---|
| `hwnd == 0` | `False` (no window to harm) |
| class contains any of `consolewindowclass`, `cascadiahostingwindowclass`, `cascadia`, `vte`, `mintty`, `conhost`, `putty` | `True` |
| `GetWindowThreadProcessId` → pid == 0 | `False` |
| `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` fails with `ERROR_ACCESS_DENIED (5)` | **`True`** (elevated terminal) |
| `OpenProcess` fails otherwise | `False` |
| `QueryFullProcessImageNameW` fails while handle is open | **`True`** |
| exe name contains any of `cmd.exe, powershell.exe, pwsh.exe, conhost.exe, wt.exe, windowsterminal.exe, wsl.exe, bash.exe, sh.exe, zsh.exe, fish.exe, git-bash.exe, wezterm.exe, wezterm-gui.exe, alacritty.exe, hyper.exe, tabby.exe, cmder.exe, conemu.exe, conemu64.exe, kitty.exe, mintty.exe` | `True` |
| otherwise | `False` |
| any exception in the process-name path | **`True`** |

IDEs and runtimes are deliberately excluded (comment `app.py:327-333`: `IDEs, code editors, and runtimes ... are NOT blocked — Ctrl+C is a safe copy operation in those apps`).

### 2.6 Modifier release handling (`clipboard.py:245-334`)

```
_wait_for_mods(conflict_mods, timeout_sec=0.20)
    deadline = perf_counter() + 0.20
    while now < deadline:
        if no mod in conflict_mods has GetAsyncKeyState & 0x8000: return True
        sleep(0.01)
    return (no mod still down)

_wait_for_modifiers_released(timeout=0.20)  -> Shift, Alt, LWin, RWin       # used by _send_ctrl_chord
_wait_for_alt_win_released(timeout=0.20)    -> Alt, LWin, RWin              # used by _send_ctrl_shift_chord
```

`_send_ctrl_chord(vk, wait_mods=True)` builds ONE `SendInput` array:
1. prepend `KEYUP` for each of `Shift/Alt/LWin/RWin` currently down;
2. `[Ctrl↓, vk↓, vk↑, Ctrl↑]`.
`_send_ctrl_shift_chord(vk, wait_mods=True)`:
1. prepend `KEYUP` for each of `Alt/LWin/RWin` currently down (Shift deliberately NOT released — the chord needs it);
2. `[Ctrl↓, Shift↓, vk↓, vk↑, Shift↑, Ctrl↑]`.
Structures: `INPUT{type=1, u.ki}` with `_KEYBDINPUT{wVk, wScan=0, dwFlags, time=0, dwExtraInfo=0}`; `SendInput(n, arr, sizeof(INPUT))`. Rationale (docstring `clipboard.py:296-300`): *"Windows merges the physical Shift state with synthetic Ctrl+C, resulting in Ctrl+Shift+C (which opens DevTools / Inspect Element in browsers instead of copying)."*

### 2.7 Branch audit — what can produce "nothing selected"

| # | Abort | Real meaning | Current user-visible message |
|---|---|---|---|
| A1 | `_foreground_is_self()` at P0 | focus restore failed before any backend ran; **target never actually reached** | OSD: `Stet couldn't reach the app holding your selection — click the app, reselect the text, and press the shortcut again` (`_target_lost` branch, `app.py:2020-2024`) |
| A2 | `_foreground_is_self()` at P3 | same, after terminal classification | same as A1 |
| A3 | daemon returns `text: ""` | daemon ran and found no selection **or** the daemon's own focus restore failed (opaque to Python) | generic: `Highlight some text in any app first, then press <HK>` |
| A4 | terminal poll exhausted | chord sent to a real terminal with no selection | OSD: `Terminal window detected — capture is disabled here to protect the running process (Ctrl+C would interrupt it).` (`app.py:2016-2020`) |
| A5 | non-terminal poll exhausted | genuine empty selection **or** the target ignored the injected Ctrl+C **or** clipboard-lock contention | generic hint |

**Load-bearing defect observations for the sibling investigation:**
- A1/A2 are entered whenever `_last_active_app_hwnd` is `None` or stale. The snapshot is refreshed by a **2 Hz poll** (`_active_app_timer.start(500)`, `app.py:596`) AND at fire time (`app.py:1670-1672`). On the *first* hotkey after boot the 500 ms poll may not have ticked yet, so the only snapshot is the fire-time one — taken **before** the shell exists, which is correct; but `_show_capturing_shell` runs on the same main-thread tick, and `_restore_capture_focus` runs later in a worker thread, so the race is between the shell's foreground steal and the worker's restore.
- `_restore_capture_focus` (`app.py:1065-1093`) calls `AllowSetForegroundWindow(os.getpid())` then `SetForegroundWindow(hwnd)` and `sleep(0.15)` — note it calls `AllowSetForegroundWindow` on *our own* pid, which grants nothing (the API grants the right to a *different* process to set foreground); this is a plausible no-op that leaves `SetForegroundWindow` subject to the foreground lock.
- `_snapshot_active_app_hwnd` refuses to record `explorer.exe` / `Shell_TrayWnd` / `NotifyIconOverflowWindow` (`app.py:1053-1060`); a tray-menu-initiated fire therefore depends entirely on the poll having captured a foreign app earlier.
- A5 is the only path where a *previously working* combination silently fails: the daemon's `1500 ms` budget (`app.py:1826`) and the UIA `250 ms` budget both run **before** the clipboard fallback, so a slow target spends up to 1.75 s before the first `Ctrl+C` is ever sent.

Nothing in the logs distinguishes A3 from A5: both log `no selection after 40 polls` / `capture returned empty selection`, and both bump the same `capture.empty` counter.

### 2.8 User-visible messages (exact data, `app.py:2013-2026`)

```
terminal_capture_refused: "Terminal window detected — capture is disabled here to protect the running process (Ctrl+C would interrupt it)."
target_lost:              "Stet couldn't reach the app holding your selection — click the app, reselect the text, and press the shortcut again"
default:                  f"Highlight some text in any app first, then press {hotkey_display}"
```

Empty notifications are throttled to one per 1.5 s globally (`_last_empty_notify_ts`, `app.py:2334-2345`, and the same guard in the silent worker at `app.py:2067-2076`).

---

## 3. Panel mode and silent mode end-to-end

### 3.1 Panel mode

| Phase | Behaviour | Line |
|---|---|---|
| Foreground at fire | Empty shell is shown **without activating** (`WA_ShowWithoutActivating=True`, `ShowWindow(hwnd, SW_SHOWNOACTIVATE)`) so capture can still target the real app | `app.py:2300-2310`, `app.py:2455-2462` |
| Capture | Runs in `_hotkey_worker` thread while the shell is visible | `app.py:2028` |
| Fill | `_on_capture_ready` flips `WA_ShowWithoutActivating=False`, `set_captured_text`, then `_activate_window_to_foreground(win)` — the panel takes foreground **only after capture** | `app.py:2352-2360` |
| Foreground steal | `_activate_window_to_foreground` (`app.py:2467-2515`): `show/raise_/activateWindow`, then Win32 fallback `AttachThreadInput(fg_thread,cur_thread,True)` + `keybd_event(0,0,0,0)` + `BringWindowToTop` + `SetForegroundWindow` + `SetActiveWindow`, then detach | `app.py:2481-2510` |
| Paste trigger | `CorrectionWindow.accepted` signal → `_paste_text` | `app.py:2423-2427` |
| Target verification | `_foreground_identity_matches()` compares live `capture_compound_identity()` HWND and PID against `_capture_target`; mismatch aborts | `app.py:1607-1630` |
| Undo token | Built in `_paste_text` with `expires_at = monotonic() + 300`; `_last_replacement_target = _capture_target` | `app.py:2548-2560` |

### 3.2 Silent mode

```
_capture_selection()
if not text.strip():  throttled OSD hint (1.5 s) + tray notify, RETURN          app.py:2067-2076
if not _is_model_ready():
    load_model(); if still loading -> _wait_for_model_ready()  (up to 180 s)     app.py:2087-2092
if not _is_model_ready() and should_retry_load():
    OSD "Loading model…"; sleep(5); load_model(); maybe wait again               app.py:2094-2102
if not _is_model_ready(): restore clipboard; OSD "Model not ready"; RETURN      app.py:2104-2111
result = ac_model.correct_text_patch(text, custom_sys|None, strength, custom_prompt|None)
result is None      -> restore clipboard; OSD "Correction failed, try again"    app.py:2121-2130
result == text      -> restore clipboard; OSD "No changes needed" (success)     app.py:2132-2142
else                -> _paste_text(result)                                       app.py:2156
                       history.add(mode="silent", ...)                            app.py:2157-2162
                       UndoToken(original, corrected, title_hash, sha256(result), +300s)
                       OSD "Silently corrected" (success_undo → Undo button)      app.py:2165-2175
finally: release _hotkey_busy
```

Window behaviour: silent mode **never** opens a window; the only foreground interaction is the paste, which does *not* verify/reactivate — it relies on `_foreground_identity_matches()` as the sole gate (`app.py:2594-2599`). Ordering relative to capture: model readiness is checked **after** capture, so a not-ready model still costs a full capture cycle and clipboard write.

### 3.3 Paste mechanics (`_paste_text`, `app.py:2527-2620`)

```
1. history dedupe: key = (window.original, text); skip if == _panel_history_recorded_key
2. if window and window.original: build UndoToken(+300 s); _last_replacement_target = _capture_target
3. daemon path (dies in V2): client.paste_text(text, verify_target=True), status=="pasted" -> done
4. _bump_path("paste","win32")
5. TIERED TARGET GATE: not _foreground_identity_matches() ->
       notify "The original app changed while correcting. Paste aborted to avoid overwriting the wrong window." ; RETURN
6. background thread:
       _safe_copy(text); sleep(0.15)
       if _target_is_terminal: _send_ctrl_shift_chord(VK_V) else _send_ctrl_chord(VK_V)
       sleep(0.1)
7. if _old_clip and _old_clip != text:
       QTimer.singleShot(500, restore-if-unchanged)
       restore-if-unchanged: if read() == text: write(_old_clip)
                             else log "[Paste] Clipboard was modified externally or text changed — skipping restore"
```

### 3.4 Undo mechanics (`app.py:2622-2672`, `app.py:1129-1160`)

Two paths, RAM token first:

| Path | Behaviour | Line |
|---|---|---|
| Tray "Undo last replacement" | token expired → OSD `Undo token expired (5m window)`; no token → OSD `Nothing to undo`; else background: `SetForegroundWindow(token target hwnd)`; `sleep(0.10)`; re-verify identity → else OSD `Target app changed — undo aborted`; `_safe_copy(original)`; `sleep(0.12)`; `_send_ctrl_chord(VK_V)`; clear token; OSD `Correction undone` | `app.py:1129-1160` |
| OSD "Undo" button (`_undo_signal` → `_undo_correction`) | `token.consume()` (single-use, expiry-checked) → else OSD `Undo no longer available`; fallback to `history.jsonl` **only if `history.consent_granted`**; paste original; `sleep(0.12)`; Ctrl+V; `sleep(0.08)`; `sleep(0.5)`; restore clipboard; `mark_undone` | `app.py:2622-2672` |

---

## 4. Clipboard discipline

### 4.1 Every read/write site

| Site | Line | Operation | Notes |
|---|---|---|---|
| `_open_clipboard_retry` | `clipboard.py:136-141` | `OpenClipboard` 10 × 0.01 s | every read and write goes through this |
| `_clipboard_read_text` | `clipboard.py:143-169` | `GetClipboardData(CF_UNICODETEXT)` → `GlobalLock` → `wstring_at` | UTF-16-LE; `""` on any failure |
| `_clipboard_write_text` | `clipboard.py:181-243` | `EmptyClipboard` → normalize `\r\n\|\r\|\n → \r\n` → UTF-16-LE + NUL → `GlobalAlloc(GMEM_MOVEABLE)` → `SetClipboardData` | **`EmptyClipboard` unconditionally wipes all formats.** Failure paths call `GlobalFree` and leave the clipboard EMPTY |
| privacy: history exclusion | `clipboard.py:236-237` | `SetClipboardData(_fmt_exclude, NULL)` | `ExcludeClipboardContentFromClipboardHistory` |
| privacy: history inclusion flag | `clipboard.py:238-249` | `SetClipboardData(_fmt_cloud, hGlobal)` with 4 zero bytes | `CanIncludeInClipboardHistory = 0` |
| privacy: cloud upload | `clipboard.py:170-185` (`_set_cloud_suppression`) | `SetClipboardData(_fmt_cloud_upload, hGlobal)` 4 zero bytes | `CanUploadToCloudClipboard = 0` |
| capture: read old clip | `app.py:1889`, `app.py:1922` | `_safe_paste()` | UIA success path also saves it |
| capture: clear + verify | `app.py:1967-1982` | write `""`, read, maybe repeat | non-terminal only |
| capture: poll | `app.py:1935`, `app.py:1989` | read | 40 × 15 ms |
| capture: give up | `app.py:1957`, `app.py:2003` | restore `_old_clip` if non-empty | |
| worker finally | `app.py:2047-2055` | `if self._old_clip: _safe_copy(self._old_clip)` | panel path restores on EVERY exit |
| silent-mode aborts | `app.py:2104-2111`, `2121-2130`, `2132-2142` | restore | |
| paste | `app.py:2603` | write corrected text | |
| paste restore gate | `app.py:2612-2619` | read; write `_old_clip` if `read() == text`; `QTimer.singleShot(500)` | |
| undos | `app.py:1150`, `app.py:2660` | write original | |
| copy-last-correction | `app.py:1183` | `QApplication.clipboard().setText(text)` — **Qt path, bypasses the privacy formats entirely** | privacy leak: Win+V history is NOT suppressed on this path |

### 4.2 Failure modes

| Scenario | Result |
|---|---|
| User copies something during capture (non-terminal) | The capture's `EmptyClipboard` already destroyed it. If the user copies *after* the clear, the poll reads **the user's text** as the "selection" and corrects it. Nothing detects this: there is no clipboard sequence-number check in the Windows capture path (`_clipboard_sequence_number` exists at `clipboard.py:120-127` and is **never called**). |
| Clipboard locked by a manager/AV | `_safe_copy("")` silently no-ops; the poll then reads the **stale previous clipboard** as the selection. The code logs `clipboard clear STILL failed — proceeding anyway` and continues. |
| `GlobalAlloc`/`GlobalLock` fails on write | `GlobalFree` + return, leaving the clipboard **empty** (the previous content is already gone). |
| User copies during correction (between capture and paste) | `_old_clip` restore is gated on `read() == text`, so the user's copy survives — but the corrected text was already pasted over their selection. |
| macOS | separate multi-format snapshot/restore (`_mac_clipboard_snapshot`, `_mac_clipboard_change_count`, `app.py:1632-1642`) with `PASTEBOARD_CHANGED_EXTERNALLY` handling. Out of scope (macOS blocked on hardware). |

**Verdict:** clipboard clear-before-copy is SIMPLIFY-away (it is the main data-loss vector and can be replaced by a sequence-number gate + change-detection). Privacy suppression formats KEEP (all three) and ADD to the Qt/OSD copy path. Sequence-number discipline ADD (`GetClipboardSequenceNumber` is already imported and unused).

---

## 5. Config — complete key schema

Storage: `CONFIG_FILE = SCRIPT_DIR / "config.json"` on Windows (`constants.py:79`), `APP_DATA_DIR/config.json` on macOS (`constants.py:97`). `load` = `deepcopy(DEFAULT_CONFIG)` then `cfg.update(saved)` — a **shallow** per-key overwrite, no schema validation, no type coercion (`config.py:113-121`). Unknown saved keys survive.

### 5.1 Full key table

`R` = read by, `W` = written by. "Dead" = no consumer outside the settings UI.

**Startup / shell**

| Key | Type | Default | R | W | Verdict |
|---|---|---|---|---|---|
| `show_welcome_on_startup` | bool | `true` | `app.py:3113`, `welcome_window.py:966` | settings, welcome | KEEP |
| `chat_thinking_enabled` | bool | `false` | **none** (only the migration list `config.py:346`) | — | **DROP (dead)** — locked off by decision 2026-08-18 |
| `startup_on_login` | bool | `false` | `app.py:3262,3279`, `welcome_window.py:764` | `app.py:3256-3310` | KEEP (registry `Run\Stet`) |
| `has_shown_tray_osd` | bool | *absent* | `app.py:2710` | `app.py:2711` | KEEP as runtime flag; ADD to schema (currently written without a default) |

**Model / server**

| Key | Type | Default | R | W | Verdict |
|---|---|---|---|---|---|
| `llama_server_path` | str | `LLAMA_CPP_DIR/llama-server.exe` | `model_manager.py:640-663`, `app.py:2987,3093,3116` | settings, first-run | KEEP |
| `backend_mode` | enum `auto\|metal\|cpu` | `auto` | `settings.py:983` (macOS only), `backend_manager.py:637` | `settings.py:1084` | **DROP on Windows** (never read there); KEEP only if a macOS backend returns |
| `model_path` | str | `""` | `app.py:461,982,1211,...`, `config.py:154-159` | settings, auto-detect | KEEP |
| `recent_models` | list[str] | `[]` | `settings.py:975`, `app.py:998` | `config.py:498-503` (cap 10) | KEEP |
| `server_host` | str | `127.0.0.1` | `model_manager.py:446` | — | KEEP (SIMPLIFY: not user-settable, could be a constant) |
| `server_port` | int | `8080` | `model_manager.py:447,756` | `settings.py:793,1082` | KEEP; chat instance uses `+1` via `port_offset` (`model_manager.py:440-443`) |
| `chat_model_path` | str | `""` | `app.py:462,652,1221,1267`, `model_manager.py:364,441,2190` | settings, migration | KEEP |
| `chat_use_separate_model` | bool | `false` | 6 modules | settings, migration | KEEP |
| `chat_keep_loaded` | bool | `false` | `app.py:485,651`, settings | settings | KEEP |
| `chat_idle_timeout_seconds` | int | `60` | `app.py:486` | settings | KEEP |
| `keep_model_loaded` | bool | `true` | `app.py:467,478`, `model_manager.py:304,2468` | settings | KEEP |
| `idle_timeout_seconds` | int | `300` | `app.py:479`, `model_manager.py:305` | settings | KEEP |

**LLM sampling — sampling keys are owned by `01-llm-layer.md`; entry here is for the cull only**

`temperature, top_k, top_p, min_p, seed, typical_p, tfs_z, mirostat, mirostat_tau, mirostat_eta, repeat_penalty, frequency_penalty, presence_penalty, rope_freq_base, rope_freq_scale` and their `chat_*` twins — KEEP/SIMPLIFY per LLM spec. Confirmed dead: `tfs_z` and `chat_tfs_z` — **never sent**; comment `model_manager.py:2212-2216`: `TFS-Z sampler removed upstream — bundled llama-server parses no tfs_z key (0 hits in llama-server-impl.dll / llama-common.dll)`. The UI knob is disabled (`settings_pages.py:584-587`).

`correction_temperature, correction_top_k, correction_top_p, correction_min_p` — **read only as the correction-mode override path** (`model_manager.py:2194-2208`) and never written by settings; equivalent to the base keys with correction values. SIMPLIFY: delete, hardcode the correction profile.

**Context / GPU / batching**

| Key | Type | Default | R | W | Verdict |
|---|---|---|---|---|---|
| `context_size_auto` | bool | `true` | `config.py:382`, `model_manager.py:694`, settings | settings, migration | KEEP |
| `context_size` | int | `12800` | `model_manager.py:332,432,695` | settings | KEEP |
| `gpu_layers` | int | `999` | `model_manager.py:673`, `app.py:469` | settings | KEEP |
| `threads` | int | `-1` | `model_manager.py:757` | `settings.py:1118` | KEEP |
| `threads_batch` | int | `-1` | `model_manager.py:782` | settings | KEEP |
| `batch_size` / `ubatch_size` | int | `1024` / `512` | `model_manager.py:758-759` | settings | KEEP |
| `flash_attn` | bool | `true` | `model_manager.py:760,1295` | settings | KEEP |
| `kv_cache_type_k` / `_v` | enum `q8_0`… | `q8_0` / `q8_0` | `model_manager.py:832,836` | settings | KEEP |
| `parallel` | int | `1` | `model_manager.py:424` | settings | KEEP |
| `cache_prompt` | bool | `true` | `model_manager.py:542,2224,2457` | — | KEEP (internal; drop the UI knob) |
| `mtp_enabled` | bool | `true` | `model_manager.py:761`, `app.py:3101` | settings, first-run | KEEP |
| `mtp_max_draft` / `mtp_min_draft` | int | `3` / `0` | `model_manager.py:762-763` | settings | KEEP |
| `mtp_p_min` | float | `0.75` | `model_manager.py:764` → `--spec-draft-p-min` (`model_manager.py:857,874`) | — | KEEP (no UI) |
| `chat_mtp_p_min` | float | `0.75` | only via `_get_param` prefix resolution | — | **SIMPLIFY to shared** — duplicate of `mtp_p_min` |
| all remaining `chat_*` twins (`chat_context_size`, `chat_context_size_auto`, `chat_gpu_layers`, `chat_threads`, `chat_batch_size`, `chat_ubatch_size`, `chat_flash_attn`, `chat_kv_cache_type_k/v`, `chat_mtp_enabled`, `chat_mtp_max_draft`, `chat_mtp_min_draft`, `chat_parallel`, `chat_threads_batch`) | various | mirror base | `model_manager.py:363-367` prefix resolver | `settings.py:1086-1114` | **DUPLICATE SET — DECIDE.** Every one of them is resolvable from the base key by the prefix rule; 15 near-identical key pairs. Recommend: delete all, keep base keys, add per-instance overrides only where they are genuinely needed (context size, gpu layers). |

**Hotkeys / correction behaviour**

| Key | Type | Default | R | W | Verdict |
|---|---|---|---|---|---|
| `hotkeys` | list[obj] | 3 entries | `app.py:1009,1364,1433,2003` | settings, migration | KEEP |
| `streaming_strength` | enum | `full_correction` | `app.py:472,2536`, `model_manager.py:511` | settings | KEEP as fallback default |
| `correction_method` | `"patch"` | `patch` | **none** (`app.py:470` only *logs* the literal) | migration only | **DROP (dead)** |
| `system_prompt` | str | `""` | `app.py:2111,2859`, `main_window.py:2863` | settings, welcome | KEEP |
| `custom_templates` | list[{name,prompt}] | 4 built-ins | `app.py:1029,2853`, `main_window.py:1284` | settings | KEEP |
| `correction_modes` | list[{name,prompt,hallucination_threshold,builtin,enabled?}] | 4 entries | `model_manager.py:1536,2058`, `main_window.py:825,1979`, settings | settings, migration | KEEP shape; `hallucination_threshold` — **DROP** with the hallucination guard decision |
| `protected_terms` | list[str] | `[]` | `model_manager.py:373`, `main_window.py:2689` | settings | KEEP (masking/link-protection stays) |
| `large_doc_warning_words` | int | `1000` | `app.py:2345` | — | KEEP (no UI knob today) |
| `chat_mode` | `single\|conversation` | `conversation` | `main_window.py:176,2472` | settings | KEEP |

**History / privacy**

| Key | Type | Default | R | W | Verdict |
|---|---|---|---|---|---|
| `history_enabled` | bool | `true` | `app.py:552`, `history_window.py:281,401` | settings | KEEP |
| `history_consent_granted` | bool | `true` | `app.py:553,558` | `app.py:558`, settings | KEEP |
| `history_limit` | int | `200` | `app.py:560` | — | KEEP (no UI knob) |

**Legacy / bridge**

| Key | Type | Default | R | W | Verdict |
|---|---|---|---|---|---|
| `use_native_daemon` | bool | `true` | `app.py:501` | — | **DROP** (bridge-only) |
| `hotkey_host` | `rust\|python` | `rust` | `app.py:1332,1441` | — | **DROP** (bridge-only) |
| `chat_thinking_enabled` | bool | `false` | — | — | DROP (dead) |
| `backend_mode` | str | `auto` | macOS only | settings | DROP on Windows |
| `ac_same_as_chat`, `ac_model_path`, `model_path` legacy pair, `hotkey`, `silent_hotkey`, `silent_strength`, `correction_mode` | legacy | — | migration only | migration | DROP after one-shot migration |

**Removed from V1 upstream and must NOT reappear:** none to add; `correction_method` and `tfs_z` are the two "knob exists, nothing behind it" cases the user flagged.

### 5.2 Dead-key summary (settings cull input)

Definitively dead (no consumer at all): `chat_thinking_enabled`, `correction_method`, `tfs_z`, `chat_tfs_z`.
Write-only duplicates: the 15 `chat_*` twins where the base key already resolves via `_get_param`.
Never-sent: `mtp_p_min` is sent (`--spec-draft-p-min`); `chat_mtp_p_min` is a duplicate that resolves to the same value.
Kept-but-unwired: `backend_mode` on Windows.

### 5.3 Migration rules (`config.py:139-388`)

Applied on every load, in order:

1. **Corrupted file** → copy to `config.json.corrupt.<YYYYmmdd-HHMMSS>.bak` plus a stable `config.json.corrupt.bak`; continue with defaults (`config.py:122-139`).
2. `_reset_drifted_thresholds` (`config.py:66-110`): for **builtin modes only**, if `hallucination_threshold` is not a finite float in `[0,1]` **or** is in the known-drift set, reset to the default. Drift data (verbatim, `config.py:47-51`): `{0: {0.35, 0.4, 0.55, 0.7}, 1: {0.65, 1.0}, 2: {0.90, 1.0}}`. Comparison uses `math.isclose(rel_tol=1e-9, abs_tol=1e-9)`.
3. `chat_model_path` absent → derive from `ac_same_as_chat` + `model_path` + `ac_model_path`; drop both legacy keys (`config.py:147-161`).
4. `correction_mode` (0/1) → `correction_method` + `streaming_strength` (`0 → spelling_only`) (`config.py:164-172`).
5. Legacy `hotkey`/`silent_hotkey`/`silent_strength` → `hotkeys` list (`config.py:174-197`).
6. macOS default-hotkey upgrades — two exact-match rewrites, custom combos untouched (`config.py:199-229`).
7. `custom_templates`: replaced wholesale if empty or only legacy names; otherwise emoji stripped from names (`config.py:231-292`), plus the old Rewrite-&-Polish prompt renamed `Professional Tone`.
8. `correction_modes`: pad to 4 from defaults; replace three known old prompts; add missing `name` for indices ≥ 3 (`Custom Patch` / `Custom Mode N`) (`config.py:294-320`).
9. Any prompt containing `RULES (non-negotiable):` or `EXAMPLES:` → `_strip_structural_rules()` (`config.py:322-329`).
10. Missing `show_welcome_on_startup` / `chat_thinking_enabled` / `startup_on_login` → defaults; **`startup_on_login` is probed from the registry** `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `Stet` (`config.py:331-378`).
11. `context_size_auto` absent → `context_size == 12800`; same for `chat_context_size_auto` (`config.py:380-387`).

### 5.4 Validation / coercion

There is **no general validation**. The only coercion is `_is_valid_threshold` (rejects `bool`, non-numerics, NaN/Inf, out-of-`[0,1]`). Everything else is trusted: a string in `server_port` reaches the URL builder, a bad enum reaches the sampler as-is. `auto_detect()` (`config.py:421-483`) rewrites `model_path`, `recent_models`, `chat_model_path`, `llama_server_path` when a path is missing or invalid, scanning `MODELS_DIR` then `SCRIPT_DIR` for `*.gguf` (excluding `mtp-`/`mtp_`/`draft-`/`draft_` prefixes) and validating with `_is_valid_gguf`. `set()` (`config.py:485-497`) has two coupling rules: setting `model_path` mirrors it into `chat_model_path` when `chat_use_separate_model` is false; setting `chat_use_separate_model=false` resets `chat_model_path` to `model_path`.

**Save discipline** (`config.py:389-419`): write to a `tempfile.mkstemp` sibling, `flush` + `fsync`, then `os.replace` with 5 retries on `WinError 5` / `"Access is denied"` at `0.02 * (attempt+1)` s. Fallback: direct non-atomic write. **Verdict:** TRANSLATE to a Rust typed config with `serde` + explicit `#[serde(default)]` and a single migration chain; every knob in the cull list above must map to a real consumer (user requirement).

---

## 6. History

Store: `APP_DATA_DIR / "history.jsonl"` (`history.py:52`), append-only JSONL, default `limit=200` (`history.py:53`), guarded by a `threading.Lock`.

### 6.1 Record shape (`history.py:80-91`)

```json
{"id":"<uuid4 hex>","ts":"2026-09-13T12:34:56","mode":"panel|silent",
 "strength":"full_correction","original":"...","corrected":"...",
 "target_app":"","undone":false}
```

### 6.2 Write / read rules

- `add()` gates on **three** conditions (`history.py:78-79`): `_enabled` **and** `_consent_granted` **and** `original != ""` **and** `original != corrected`; otherwise returns `None` — callers use `None` as "not recorded" (`app.py:2555`, `main_window.py:1727`).
- `add()` re-reads the whole file, appends, trims to `entries[-limit:]`, rewrites the file. **`_load_unlocked()` is O(file) and `_save_unlocked` is a full rewrite, per insertion** (`history.py:92-98`).
- `_load_unlocked` skips blank lines and JSON-decode failures silently; keeps only dicts with an `id` (`history.py:131-146`).
- `_save_unlocked`: write to `<name>.jsonl.tmp`, then `tmp.replace(path)` with 5 attempts × `0.025 s` (`history.py:148-159`); OSError logged, never raised.
- `list(limit=200)` returns **reverse file order** (newest first) (`history.py:100-102`). `get`, `mark_undone`, `remove`, `clear` are all whole-file read-modify-write.

### 6.3 Undo-token semantics

Two distinct types:

| Type | Where | Storage | Lifetime | Use |
|---|---|---|---|---|
| `history.UndoToken` | `history.py:25-46` | **RAM only** | `expires_at = monotonic() + 300` | preferred undo; `consume()` is single-use (`_consumed` flag + expiry) |
| `input.UndoToken` | `input.py:189-196` | RAM | none enforced | contract stub; carries `TargetToken` + `replacement_fingerprint` |

Token fields: `original, corrected, target_identity_hash, replacement_fingerprint = sha256_fingerprint(text), expires_at`. The docstring is explicit that it *"never reads or writes `history.jsonl`"* (`history.py:27-28`) — the safe undo works even when history is consent-gated off. `input.TargetToken` (`input.py:161-186`) carries the full compound identity plus **dual fingerprints** (`selection_fingerprint` canonical, `raw_selection_fingerprint` exact) under `fingerprint_policy = "line_endings_only_v1"`; neither fingerprint is verified anywhere in V1's undo path — they are contract-only.

### 6.4 Consent flag

`CorrectionHistory.__init__` defaults `consent_granted=True` (`history.py:56`). `main.py`/`app.py:552-558` heal legacy opt-ins: if `history_enabled` is true but consent false, consent is forced true and persisted. `grant_consent()` exists (`history.py:61-62`) but has no caller.

**Verdict:** JSONL shape KEEP; cap KEEP (make configurable per-file, not per-load). Full-rewrite-per-insert SIMPLIFY → append + periodic compaction. `mark_undone` SIMPLIFY → an append-only tombstone record instead of a full rewrite. `input.UndoToken`/`TargetToken`/`CompoundIdentity` TRANSLATE (they are the right V2 shapes); dual fingerprints ADD verification (currently dead metadata).

---

## 7. Process lifecycle

### 7.1 Single-instance lock (`main.py:139-200`)

```
key = env STET_LOCK_KEY or "StetSingleInstanceLock"
Windows: QSharedMemory(f"Global\\{key}")
    attach() succeeds        -> another instance; write %TEMP%/stet_show_welcome.flag; exit 0
    attach() error != NoError-> retry with per-user key (no "Global\\" prefix)
    create(1) fails          -> another instance; flag; exit 0
macOS:  fcntl.flock(tempdir/<key>.lock, LOCK_EX|LOCK_NB)   # kernel releases on crash
```

The `Global\` namespace is deliberate (`main.py:157-160`): *"A bare per-session name lets an elevated and a non-elevated instance both boot, and they then collide on RegisterHotKey (Win32 error 1409)."* The "already running" signal to the live instance is a temp flag file `stet_show_welcome.flag`, polled by `_welcome_poll_timer` at 150 ms (`app.py:677-679`, `app.py:2789-2797`).

### 7.2 Boot sequence (`main.py:206-229`, `app.py:452-679`)

```
main()
  1. windowed-build file unblock: walk SCRIPT_DIR, remove "<file>:Zone.Identifier"  (background thread)  main.py:206-222
  2. install sys.excepthook + threading.excepthook (log to both app_debug.log and stet log)          main.py:224-245
  3. acquire single-instance lock                                                                     main.py:139
  4. QApplication; setStyle("Fusion"); app icon                                                       main.py:203-211
  5. StetApp():
     a. ConfigManager()  -> load + migrate + auto_detect + save                                       app.py:460
     b. two ModelManagers (AC: model_path; Chat: chat_model_path)                                     app.py:474-487
     c. native daemon launch + IPC connect (timeout 3000 ms)                                          app.py:501-519
     d. history store (with consent healing)                                                          app.py:549-565
     e. QTimers: hotkey retry, hotkey-owner watchdog 5 s, active-app poll 500 ms, idle 60 s           app.py:572-586
     f. signal wiring                                                                                 app.py:600-618
     g. _build_tray(); _register_hotkey()                                                             app.py:627-628
     h. idle timer 60 s                                                                               app.py:630-632
     i. model-retry wiring, then AC load in a daemon thread (retry_missing_path=True)                  app.py:635-646
     j. chat load if chat_use_separate_model and chat_keep_loaded                                       app.py:650-656
     k. singleShot 2000: _cleanup_legacy_startup_task   (schtasks /delete /tn "Stet Startup" /f)        app.py:660
     l. singleShot 100:  _check_first_run_downloads                                                      app.py:663
     m. singleShot 0:    _prewarm_ui                                                                     app.py:667
     n. singleShot 5000: _check_app_update; 24 h recheck timer                                           app.py:672-675
     o. welcome flag poll timer 150 ms                                                                   app.py:677-679
  6. qapp.exec()
```

Tray availability has its own ladder: 30 retries × 2 s = 60 s, then a forced `show()` (`app.py:897-923`).

### 7.3 Deferred model retry (`app.py:705-764`)

Trigger: `ac_model.status_changed` whose lowercased message contains any of `not found`, `load error`, `server did not start`, `server exited` **and** the model is neither loaded nor loading. Backoff: `min(15_000 * 2^n, 60_000)` ms, max 3 attempts, one timer in flight (`_retry_scheduled`). `_deferred_model_retry` re-checks state, spawns the load in a daemon thread, and either re-arms (via the next status signal) or cancels. Cancelled by `_cancel_model_retry()` on settings-save, model select, manual load/unload.

### 7.4 Idle unload (`app.py:694-700`, `model_manager.py:2467-2477`)

60 s timer (`_idle_timer.start(60_000)`). If the correction window is alive, both models get `mark_used()`. Then each manager checks idle: `if cfg.get(keep_loaded_key, True): return` — i.e. **`keep_model_loaded=true` disables idle unload entirely**; otherwise unload when `now - last_used > idle_timeout`. AC uses `keep_model_loaded`/`idle_timeout_seconds`; Chat uses `chat_keep_loaded`/`chat_idle_timeout_seconds` (`app.py:479-486`).

### 7.5 Shutdown / teardown (`app.py:3536-3599`)

```
_quit():
  1. disconnect + interrupt + wait(2000) the update-checker thread
  2. restore tray dot if an update was pending
  3. stop hotkey retry timer
  4. UnregisterHotKey for every handle; clear maps and filter callbacks; removeNativeEventFilter
  5. IPC client close() (join reader 1.0 s); daemon process terminate() + wait(1.0)
  6. ac_model.unload_model(); chat_model.unload_model()
  7. qapp.quit()
```

### 7.6 Orphan prevention + Job Objects (`native_daemon.py:60-226`)

- `_terminate_stale_daemons()` (`native_daemon.py:60-103`): `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS)`, kill every process whose exe name is `stet-core*` other than self, via `OpenProcess(PROCESS_TERMINATE)` + `TerminateProcess(1)`. Runs **before** every launch.
- `_attach_job_object` (`native_daemon.py:106-166`): `CreateJobObjectW(NULL,NULL)` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE (0x2000)` via `SetInformationJobObject(JobObjectExtendedLimitInformation=9)` + `AssignProcessToJobObject`. The returned handle is stashed on the `Popen` object (`proc._job_object`) to keep it alive.
- Secret handling: 32 random bytes over **stdin**, never argv/env/log. 45-byte frame = `b"STET"` + `0x01` + `<I 32>` + secret + `<I client_pid>` (`native_daemon.py:31-43`).
- `CREATE_NO_WINDOW (0x08000000)`; stderr redirected to `logs/daemon_stderr.log`.
- Launch order: kill stale → locate binary (`crates/target/debug/stet-core.exe`, then `./stet-core.exe`) → spawn → write bootstrap → close stdin → verify alive → return `(proc, secret)`; **any failure returns `None`**, and the caller falls back to in-process ctypes (`app.py:512-519`).

**Verdict for V2 (Rust owns the process, so the client half dies):** single-instance lock KEEP (as a named mutex, no `QSharedMemory`). Boot ordering TRANSLATE. Deferred model retry, idle unload KEEP. Job Object KILL_ON_JOB_CLOSE KEEP — it is the correct mechanism and V2 needs it for the **llama-server** child. Bridge-only and DROPPED: `_terminate_stale_daemons`, the 45-byte bootstrap, `IpcClient`/`FrameCodec`/HMAC handshake/pipe name, the daemon-vs-ctypes fallback ladder, `app.py`'s `_daemon_proc`/`_ipc_client` teardown steps.

---

## 8. Updater / installer

### 8.1 What runs today

| Component | File | Trigger |
|---|---|---|
| `AppUpdateChecker(QThread)` | `app.py:3603-3661` | boot +5 s and every 24 h; manual from tray/settings. Throttled to 1 GitHub hit/hour (`UPDATE_THROTTLE_SECONDS = 60*60`, `app.py:450`) |
| GitHub query | `app.py:3610-3618` | `GET GITHUB_RELEASES_API` with `User-Agent: Stet-update-checker`, timeout 10 s |
| Asset choice | `utils.py:8-25` | prefer `.zip`/`.dmg` whose name contains the OS keyword; fall back to any `.zip` |
| Version compare | `app.py:3637-3655` | strip non-`[0-9.]`, parse to int tuple padded to 3 |
| `_updater_command` | `app.py:3450-3488` | frozen: copy `StetUpdater.exe` into `tempfile.mkdtemp(prefix="StetUpdate_")` and run `--app --install-dir <dir> --wait-pid <pid> --restart`; source: `python stet/update.py` (no `--wait-pid`) |
| Launch | `app.py:3490-3534` | confirm dialog, then `Popen(cmd, cwd=SCRIPT_DIR, shell=False, creationflags=CREATE_NEW_CONSOLE)`, then `_quit()` |
| `update_app()` | `update.py:262-499` | the real work |

### 8.2 What V2 must reproduce (security-relevant)

| Check | Line | Behaviour |
|---|---|---|
| HTTPS-only chokepoint `_safe_urlopen` | `update.py:78-107` | refuses non-`https://` input; re-checks `resp.geturl()` after redirect; refuses if `geturl()` itself throws. **All** network calls go through it |
| Tag validation | `update.py:110-126` | `^[vV]?\d{1,4}\.\d{1,4}(\.\d{1,4})?([\-+][A-Za-z0-9.\-]{0,32})?$`, max 64 chars |
| Asset filename validation | `update.py:334-337` | reject empty, NUL, `/`, `\` |
| Download | `update.py:342-367` | manual chunked GET (64 KiB blocks), streams to disk, `Content-Length` progress |
| **Mandatory SHA-256** | `update.py:369-441` | fetch `<release-dir>/SHA256SUMS.txt`; missing file, missing entry, or malformed hash ⇒ **refuse to install** unless `--allow-unsigned`; mismatch ⇒ `RuntimeError` (fatal) |
| Hardened ZIP extraction | `update.py:202-234` | per-member: reject symlinks (`stat.S_ISLNK` from `external_attr>>16`), reject absolute (`/`, `\`) and drive-relative (`^[A-Za-z]:[\\/]`) names, then require `target == dest or dest in target.parents` after `resolve()`. Rejects the whole archive on the first bad member |
| Atomic file replace | `update.py:244-259` | copy to `<name>.updating`, then `os.replace` |
| Preserve user data | `update.py:236-243` | skip `*.gguf`, `*.onnx`, `config.json`, `server_log.txt`, `app_debug.log*` |
| Wait for app exit | `update.py:176-199` | Windows: `OpenProcess(SYNCHRONIZE)` + `WaitForSingleObject(120_000)`; else poll `os.kill(pid,0)` every 0.25 s for 120 s; then `sleep(0.5)` |
| Restart | `update.py:494-498` | `Popen(<root>/Stet.exe)` |

Layout requirement: the ZIP must contain a directory holding `Stet.exe`, or `Stet.exe` at the root (`update.py:465-478`).

### 8.3 What may be dropped

- **Wizard ceremony** (`windows_installer_payload.py:534-1587`): 6 pages (`Welcome, License, Destination, Ready, Progress, Completion`), custom dark stylesheet (`_apply_stylesheet`, `windows_installer_payload.py:1441-1538`), a hand-written SVG checkbox (`_installer_checkbox_css`, `:1392-1439`) written to `%TEMP%`, sidebar logo loading (`:1339-1363`). DECIDE: keep Destination + Progress only, or ship a portable-first model (ZIP + `run`-style launcher) and drop the wizard.
- `update_python_deps()` (`update.py:145-165`) — DROP with Python.
- `_run_download_script_impl` and the `download_model.bat` / `download_backend.bat` console-window flow (`app.py:3144-3190`) — DROP; the in-app `DownloadProgressDialog` path already covers it.
- Legacy scheduled-task cleanup (`schtasks /delete /tn "Stet Startup" /f`, `app.py:3213-3222`) — KEEP for one release as a migration, then DROP.

### 8.4 What must be preserved exactly

Registry contract (`windows_installer_payload.py:177-215`, read back by `uninstall.py:32-42`):

```
HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Stet
  DisplayName="Stet"  DisplayVersion=<VERSION>  Publisher="Stet"
  InstallLocation=<dir>  UninstallString="<dir>\StetUninstall.exe"
  QuietUninstallString="<dir>\StetUninstall.exe" --silent
  DisplayIcon="<dir>\Stet.exe,0"  EstimatedSize=dword  NoModify=1  NoRepair=1
  InstallDate=YYYYMMDD
HKCU\Software\Microsoft\Windows\CurrentVersion\Run  value "Stet" = startup command
```

Uninstall (`uninstall.py:57-140`): kill `Stet.exe` and `stet-core.exe` via `taskkill /F`; delete everything in the install dir **except** the uninstaller, `_uninstall_cleanup.bat`, `config.json` (unless `--purge`) and `*.gguf` (unless `--purge`); then write `%TEMP%\stet_uninstall_cleanup.bat` that waits 2 s, deletes itself's leftovers, both shortcuts, both registry keys, and the directory (`rd /q` normally, `rd /q /s` for purge), then deletes itself. Flags: `--silent`, `--purge`.

Downloads during install/first-run use the same SHA-256 discipline (`windows_installer_payload.py:266-320`), with pinned hashes in `constants.py:139-151`: llama.cpp backend `D2A9263AE118E514B6FC61329D5AB7A588A17D600B96DF07CB723C820151A22A`, CUDA runtime `8C79A9B226DE4B3CACFD1F83D24F962D0773BE79F1E7B75C6AF4DED7E32AE1D6`, Gemma-4-E2B `b52f438017efaec5debf1c0d8be690571e212a07c312f1102bbce927258cfc32`, MTP draft `9eba819938efccfd6044f8af84e3bbfddc639a2bcf32ebc36420e6a649191919`.

**Unverified:** P2 (API/backend source availability for the `b10639` build) and C++ artifact signing are outside this document; `UNVERIFIED` whether releases currently publish `SHA256SUMS.txt` (the code path exists and is mandatory-capable, but no released asset was inspected). What would settle it: fetch the latest release's asset list from `GITHUB_RELEASES_API`.

---

## 9. Timing-constant table

`Bridge` = exists only for the Rust↔Python IPC layer or PyQt event loop and dies with it.

| Value | Location | Meaning | Verdict |
|---|---|---|---|
| `0.5 s` | `app.py:1418`, `app.py:1361` | hotkey registration debounce | KEEP (OS discipline) |
| `min(1500*n, 4000) ms`, `n≤12` | `app.py:1544`, `app.py:579` | 1409 retry ladder (~47 s total) | KEEP |
| `5000 ms` | `app.py:586` | hotkey-owner watchdog tick | **DROP (bridge)** |
| `3000 ms` | `app.py:507` | IPC connect timeout | **DROP (bridge)** |
| `1500 ms` | `app.py:1826` | daemon capture budget | **DROP (bridge)** |
| `2000 ms` | `ipc_client.py:498,504,510` | daemon command budgets (paste/register/unregister) | **DROP (bridge)** |
| `15 ms` | `ipc_client.py:188` | pipe-open retry interval | **DROP (bridge)** |
| `5 ms` | `ipc_client.py:260,276,279,289,447` | reader/reply poll | **DROP (bridge)** |
| `25 ms` | `ipc_client.py:390` | reply waiter slice | **DROP (bridge)** |
| `1000 ms` | `ipc_client.py:532` | reader-thread join on close | **DROP (bridge)** |
| `4 MiB` | `ipc_client.py:30` | max JSON frame | **DROP (bridge)** |
| `8 B` BE / `>Q` | `ipc_client.py:32,96` | length prefix | **DROP (bridge)** |
| `32 B` secret / `45 B` frame | `native_daemon.py:23-24` | bootstrap secret + frame | **DROP (bridge)** |
| `0.25 s` | `app.py:1750` | UIA capture budget | KEEP (OS discipline) |
| `0.015 s × 40` | `app.py:1755-1756` | clipboard poll interval / count | KEEP |
| `0.05 s` | `app.py:1757` | clipboard initial grace | KEEP |
| `0.08 s` | `app.py:1912` | settle before Ctrl+C | KEEP |
| `0.05 s` ×3 | `app.py:1968,1973,1975` | clipboard-clear verify and retry | KEEP |
| `50000` | `clipboard.py:22` | UIA `GetText` cap / truncation flag | KEEP (raise for V2? DECIDE) |
| `0.20 s` / `0.01 s` | `clipboard.py:252,260` | modifier-wait timeout / poll | KEEP (OS discipline) |
| `10 × 0.01 s` | `clipboard.py:136` | `OpenClipboard` retry | KEEP |
| `0.15 s` | `app.py:1088` | after `SetForegroundWindow` before capture | KEEP (replace with a real foreground wait) |
| `0.10 s` | `app.py:1145` | undo `SetForegroundWindow` settle | KEEP |
| `0.12 s` | `app.py:1150,2660` | clipboard settle before paste | KEEP |
| `0.08 s` | `app.py:2662` | post-paste settle | KEEP |
| `0.5 s` | `app.py:2664` | post-undo clipboard restore delay | KEEP |
| `0.15 s` | `app.py:2604` | clipboard settle before paste | KEEP |
| `0.1 s` | `app.py:2609` | post-paste settle | KEEP |
| `500 ms` | `app.py:2619` | paste clipboard-restore gate | KEEP |
| `0.15 s` | `app.py:2327` | OSD dismiss / throttle window | UI |
| `1.5 s` | `app.py:2069,2334` | empty-selection notify throttle | KEEP |
| `300 s` | `app.py:2173,2558` | undo-token expiry | KEEP |
| `5 s` | `app.py:2098` | model-load retry before silent re-attempt | KEEP |
| `1 s`, max 180 | `app.py:2205` | model readiness health poll | KEEP |
| `min(15000*2^n, 60000) ms`, `n≤3` | `app.py:736`, `app.py:637` | deferred model retry backoff | KEEP |
| `60_000 ms` | `app.py:632` | idle-check timer | KEEP |
| `500 ms` | `app.py:596` | foreground-app 2 Hz poll | KEEP (V2: event-hook based, DECIDE) |
| `2000 ms` | `app.py:660` | legacy startup-task cleanup delay | DROP after migration |
| `100 ms` | `app.py:663` | first-run download check | KEEP |
| `0 ms` | `app.py:667` | UI prewarm | **DROP (UI)** |
| `5000 ms` | `app.py:672` | first update check | KEEP |
| `24 h` / `1 h` | `app.py:449-450` | update recheck / GitHub throttle | KEEP |
| `150 ms` | `app.py:679` | welcome-flag poll | SIMPLIFY (IPC/event in V2) |
| `30 × 2 s` | `app.py:898` | tray-show retry ladder | **DROP (UI/tray)** |
| `2 MB` | `utils.py:29` | log rotation threshold, 1 backup | KEEP |
| `0.025 s × 5` | `history.py:158` | JSONL replace retry | KEEP |
| `0.02*(n+1) s × 5` | `config.py:415` | config replace retry | KEEP |
| `2.5 s` hold / `800 ms` pulse | `osd.py:132,184` | OSD auto-dismiss / dot pulse | UI |
| `120 s` | `update.py:188,193` | wait for app exit | KEEP |
| `0.25 s` | `update.py:199` | exit-poll interval | KEEP |
| `0.5 s` | `update.py:271` | post-exit settle | KEEP |
| `15 s / 60 s / 10 s` | `update.py:276,342,374` | API / download / checksum HTTP timeouts | KEEP |
| `64 KiB` | `update.py:346` | download chunk | KEEP |

---

## 10. Keep / Kill / Translate table

| Module | Symbol group | Verdict | Reason |
|---|---|---|---|
| `main.py` | boot logger, excepthooks, `main()` ordering | TRANSLATE | ordering + crash-log-before-import discipline is worth keeping; PyQt launcher is not |
| `main.py` | `QSharedMemory Global\` lock | TRANSLATE | concept correct (cross-integrity-level), mechanism replaced by a named mutex |
| `main.py` | `_macos_instance_lock_path` / `flock` | DROP | macOS blocked |
| `main.py` | windowed-build Zone.Identifier unblock walk | **DROP** | Windows-only workaround for a signed-later build; V2 ships signed, and the walk touches model files |
| `core/app.py` | `parse_hotkey_string`, `_VK_MAP`, `_MOD_MAP`, `MOD_NOREPEAT` | TRANSLATE | pure data; V2 wants a typed error instead of `(0,0)` |
| `core/app.py` | `compute_hotkey_diff` | KEEP | diff-based registration is the fix for 1409 churn |
| `core/app.py` | `WinHotkeyFilter` (Qt native event filter) | **DROP (bridge/UI)** | Qt-hosted `WM_HOTKEY` pump; `stet-core` has its own `window.rs` pump |
| `core/app.py` | `_register_hotkeys_via_daemon`, `_release_ctypes_hotkeys`, `_reconcile_hotkey_owner`, `_hotkey_owner_timer`, `_path_stats`, `_bump_path`, `_path_stats_line` | **DROP (bridge-only)** | exists solely to arbitrate Rust-vs-ctypes ownership; one owner in V2 |
| `core/app.py` | ctypes `RegisterHotKey` ladder, `_hotkey_retry_timer`, `_max_hotkey_retries`, `_register_hotkey`, `_retry_register_hotkeys`, `_unregister_hotkey` | TRANSLATE | ladder policy KEEP, ctypes mechanism DROP (lives in `stet-core`) |
| `core/app.py` | `_is_terminal_or_ide` + keyword data | KEEP | genuine OS-safety discipline; the exact class/process lists are data worth carrying |
| `core/app.py` | `_window_class_name`, `_window_process_name` | KEEP | needed by the terminal guard |
| `core/app.py` | `_snapshot_active_app_hwnd`, `_restore_capture_focus`, `_foreground_is_self`, `_focus_existing_window` | TRANSLATE | logic carries; replace the poll with a foreground/event hook and fix the `AllowSetForegroundWindow` misuse |
| `core/app.py` | `_capture_selection` branch ladder | TRANSLATE | the ordered ladder + all four abort exits are the spec; SIMPLIFY away the clipboard clear |
| `core/app.py` | UIA worker thread + bounded join | TRANSLATE | the `0.25 s` bound is real; implement natively (the `stet-uia-broker` already exists) |
| `core/app.py` | `_hotkey_busy` re-entrancy guard, fast-path window focus | KEEP | prevents overlapping fire threads (documented feedback-loop bug) |
| `core/app.py` | `_hotkey_worker`, `_silent_hotkey_worker` | TRANSLATE | both flows fully specified here |
| `core/app.py` | `_is_model_ready`, `_wait_for_model_ready` | TRANSLATE | `/health` gating is correct; 180 s bound is a policy decision |
| `core/app.py` | `_paste_text` | TRANSLATE | tiered target gate + conditional restore KEEP; drop the daemon branch |
| `core/app.py` | `_undo_correction`, `_undo_last_replacement` | TRANSLATE | RAM token path KEEP; collapse the two implementations into one |
| `core/app.py` | `_show_window`, `_activate_window_to_foreground`, `_prewarm_ui`, `_on_capture_ready`, `_show_capturing_shell` | TRANSLATE | instant-shell UX is the product win; the Qt mechanisms are new code |
| `core/app.py` | `_build_tray`, `_rebuild_*_menu`, `_show_notify`, `_show_model_warning`, `_on_large_doc_warning`, `_tray_*` | TRANSLATE (UI spec owner) | behaviour listed for completeness |
| `core/app.py` | `_check_first_run_downloads`, `_build_first_run_download_dialog`, `_run_download_*`, `_show_backend_download_prompt`, `_browse_model`, `_select_model` | TRANSLATE | first-run download with pinned hashes stays; the `.bat` console flow dies |
| `core/app.py` | `_check_download_processes`, `_download_timer`, `_check_welcome_flag`, `_welcome_poll_timer`, `_show_first_run` (deprecated stub) | SIMPLIFY | process-poll replaced by a real download task; `_show_first_run` is a dead alias |
| `core/app.py` | `_update_startup_action`, `_toggle_startup`, `_sync_welcome_startup_cb`, `_cleanup_legacy_startup_task` | TRANSLATE | registry `Run\Stet` contract stays |
| `core/app.py` | `AppUpdateChecker`, `_check_app_update`, `_updater_command`, `_start_app_update`, `_quit` | TRANSLATE | see §8 |
| `core/app.py` | `_mac_*`, `MACOS` branches, `NullInputBackend`, `input_macos`, `clipboard_macos`, `macos_startup`, `macos_permissions` | **DROP** | macOS blocked on hardware |
| `core/clipboard.py` | `_send_ctrl_chord`, `_send_ctrl_shift_chord`, `_wait_for_mods`, `_wait_for_*_released`, INPUT/`_KEYBDINPUT` shapes | KEEP | exact `SendInput` shape + modifier pre-release is load-bearing |
| `core/clipboard.py` | `_clipboard_read_text`, `_clipboard_write_text`, `_open_clipboard_retry` | TRANSLATE | CRLF normalization is required for Word; add sequence-number gating |
| `core/clipboard.py` | `_fmt_exclude`, `_fmt_cloud`, `_fmt_cloud_upload`, `_set_cloud_suppression` | KEEP | privacy discipline; must also be applied on the Qt copy path |
| `core/clipboard.py` | `_clipboard_sequence_number` | KEEP (currently **unused**) | ADD: the missing "did the clipboard change" gate |
| `core/clipboard.py` | `_read_selection_uia_struct`, `call_com_method`, `release_com_ptr`, `_guid`, GUID constants, `UiaCapture` | TRANSLATE | replace ctypes COM with the existing `stet-uia-broker`; keep the pattern-id `10014` walk. `document_range_match` DROP (hardcoded) |
| `core/clipboard.py` | `pyperclip` fallback | DROP | non-Windows |
| `core/input.py` | `InputCode`, `Outcome`, `SelectionSource`, `PermissionState`, `HotkeySpec`, `normalize_shortcut`, `AppIdentity`, `ClipboardSnapshot`, `AppIdentity`, `PasteboardRepresentation` | TRANSLATE | the wire error taxonomy is the best-designed artefact in V1 — port as a Rust enum; macOS-only types DROP |
| `core/input.py` | `sha256_fingerprint`, `canonical_selection`, `CompoundIdentity`, `TargetToken`, `SelectionCapture`, `SelectionResult`, `PasteResult`, `HotkeyResult`, `capture_compound_identity` | KEEP | these ARE the V2 contracts; `capture_compound_identity` becomes native |
| `core/input.py` | `InputBackend` protocol, `NullInputBackend` | SIMPLIFY | collapses to one Rust trait |
| `core/config.py` | `ConfigManager._load` migration chain, `_reset_drifted_thresholds`, `_is_valid_threshold`, `save` retry, `auto_detect`, `set` coupling | TRANSLATE | all 11 migration rules are data; drop the drift-set once thresholds go |
| `core/config.py` | `_OLD_*_PROMPT` literals | **DROP** | migration-only constants; complete for one V1→V2 migration file, then delete |
| `core/history.py` | `CorrectionHistory` JSONL + cap + corrupt-line skip | TRANSLATE | SIMPLIFY to append + compaction |
| `core/history.py` | `UndoToken` (consume/expiry) | KEEP | single-use RAM token is the right design |
| `core/utils.py` | `log`, rotation, lock | TRANSLATE | keep the 2 MB/1-backup rotation policy |
| `core/utils.py` | `friendly_name` | SIMPLIFY | move to the LLM/model layer; the string map is data |
| `core/utils.py` | `_release_zip_asset` | TRANSLATE | asset-selection policy for the updater |
| `core/ipc_client.py` | **entire file** | **DROP (bridge-only)** | `FrameCodec`, `MAX_FRAME_BYTES`, `MAX_JSON_DEPTH`, `LENGTH_PREFIX_BYTES`, `SUPPORTED_PROTOCOL_VERSION`, `canonical_hello_payload`, `compute_auth_proof`, `verify_auth_proof`, `IpcClient`, `ConnectionState`, `IpcError`, `DEFAULT_PIPE_NAME`, `DEFAULT_MIN_CORE_VERSION`, reader thread, waiters, `_peek_available` |
| `core/native_daemon.py` | **entire file** | **DROP (bridge-only)** except the Job Object policy | `BOOTSTRAP_MAGIC/VERSION/SECRET_LEN/TOTAL_BYTES`, `encode_bootstrap`, `find_daemon_binary`, `_terminate_stale_daemons`, `launch_daemon`, dev/installed binary paths |
| `core/native_daemon.py` | `_attach_job_object` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` | KEEP | reuse for the llama-server child |
| `stet/update.py` | `_safe_urlopen`, `_validate_tag`, `_safe_extract`, `_copy_file_atomic`, `_should_skip_update_file`, `_wait_for_pid`, `update_app`, `get_local_version` | KEEP (rewritten in Rust) | the security core of §8.2 |
| `stet/update.py` | `update_python_deps`, `pip_path`, `VENV_PY`, `run`, `banner` | **DROP** | Python-only |
| `stet/uninstall.py` | registry paths/values, preserve rules, cleanup-bat strategy, `--silent`/`--purge` | KEEP | the bat-deferral is genuinely required to delete a running exe |
| `stet/windows_installer_payload.py` | `InstallWorker` download + hash verify, `_safe_extract`, `write_arp_registry`, shortcut creation | KEEP | |
| `stet/windows_installer_payload.py` | 6-page wizard, `_apply_stylesheet`, `_installer_checkbox_css`, logo/sidebar loading, `create_shortcut` via PowerShell COM | SIMPLIFY / DECIDE | ceremony; see §8.3 |
| `startup.vbs` | whole file | **DROP** | source-build launcher; V2 has no Python interpreter and no `venv` |
| `run.bat` | venv bootstrap, `--admin` elevation, dependency check | **DROP** | all four steps exist only to install/launch Python |

### 10.1 Explicitly bridge-only (dies with `stet/core/ipc_client.py` + `native_daemon.py`)

Named, so nothing is silently re-added:

1. `\\.\pipe\stet_ipc_v2` and every socket transport path (`ipc_client.py:35`).
2. The 45-byte stdin bootstrap frame, `b"STET"` magic, `0x01` version, the 32-byte secret, and the env fallback `STET_CORE_SECRET` (`native_daemon.py:21-43`, `ipc_client.py:150`).
3. The `stet-hello-v1` HMAC-SHA-256 hello payload layout, `auth_proof` base64, `min_core_version` negotiation (`ipc_client.py:43-88`).
4. 8-byte big-endian `>Q` length prefix, the 4 MiB frame cap, the 32-level JSON depth guard, JSON-RPC 2.0 method names `handshake.hello`, `command.capture_selection`, `command.paste_text`, `command.register_hotkeys`, `command.unregister_hotkeys`, event `event.hotkey_fired` (`ipc_client.py:490-519`).
5. `hotkey_host`, `use_native_daemon` config keys (`constants.py:326,330`).
6. `_register_hotkeys_via_daemon`, `_release_ctypes_hotkeys`, `_reconcile_hotkey_owner`, `_hotkey_owner_timer`, `_path_stats`/`_bump_path`/`_path_stats_line` cutover counters (`app.py:1277-1354`, `app.py:1760-1784`).
7. Daemon branches in `_capture_selection` (`app.py:1825-1845`) and `_paste_text` (`app.py:2576-2593`).
8. `_terminate_stale_daemons`, `find_daemon_binary` dev/installed resolution, `_ipc_client`/`_daemon_proc` teardown in `_quit` (`app.py:3587-3597`).
9. `WinHotkeyFilter` (Qt native event filter that merely relays `WM_HOTKEY` from `stet-core`'s pump).

---

## 11. Open items

| Item | Status | What settles it |
|---|---|---|
| Clipboard clear-before-copy removal | DECIDE | needs a sequence-number gate proven on terminals + Electron; terminal branch already demonstrates the change-detection pattern |
| `_restore_capture_focus` `AllowSetForegroundWindow(os.getpid())` correctness | UNVERIFIED | needs a live trace logging `GetForegroundWindow()` before/after and `SetForegroundWindow`'s BOOL return; settle alongside `06-capture-defect.md` |
| Chunking policy | OPEN | `bench/chunking/` (owned by ChunkBench) |
| Whether releases actually publish `SHA256SUMS.txt` | UNVERIFIED | fetch the latest release's asset list from `GITHUB_RELEASES_API` |
| `MAX_TEXT_LENGTH` 50 000 for V2 | DECIDE | larger selections currently truncate silently with only a log WARNING (`app.py:1886-1887`); the `truncated` flag is never surfaced to the user |
