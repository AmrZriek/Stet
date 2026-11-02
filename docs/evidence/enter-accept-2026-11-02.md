# Enter did not replace: the arriving window and the silent drop

Owner report, 2026-11-02: "the enter key does not paste the text but the replace
selection button works fine — tried it three times, then it worked when I clicked
Replace selection." This record is the evidence for the fix; it is not acceptance of
native input behaviour on the owner's desk.

## 1. The log says the request never left the page

`%LOCALAPPDATA%\Stet\V2\logs\events.jsonl`, published build `d30c9ef8…`
(`dist/build-94a01a1-20261102T004500`), pid 39504:

| local time | event | detail |
|---|---|---|
| 13:11:35.603 → 13:11:45.164 | capture started → finished | 9,561 ms, completed |
| 13:11:49.194 → 13:11:55.515 | capture started → finished | 6,321 ms, completed |
| 13:11:58.106 → 13:12:04.259 | capture started → finished | 6,152 ms, completed |
| 13:12:06.206 → 13:12:06.712 | **replace** started → finished | 505 ms, completed |

Three corrections were produced; **zero replace operations** were attempted before the
button. `corrections.jsonl` shows the three model jobs admitted at 45 s, 55 s and 64 s
with identical originals (478 characters) — the selected text in the editor never
changed, so the Enter keystrokes did not reach that editor either.

## 2. The panel is on screen before the correction can be replaced

Measured on the shipped web bundle inside WebView2 (760 × 560, real model, one capture,
150 ms sampling of the review DOM):

| t after the panel switched to the new capture | review state | Replace |
|---|---|---|
| 0 ms | "Selected text" | disabled |
| ~450 ms | provisional stream, "Wait for Correcting…" | disabled |
| ~1,350 ms | correction complete, diff | enabled |

The panel is shown as soon as the selection is captured (`capture_view` + `show` before
`correct`), so a user who presses Enter when the panel appears is inside that window
every time. The old keyboard path returned without a word (`if
(!actions.replace.available) return;`), which is indistinguishable from a broken key.

## 3. What changed

`crates/stet-desktop/web/app.js`:

- The Replace control and Enter now call one `acceptReplacement()`, so the pointer and
  the keyboard cannot send different envelopes or revisions.
- The keyboard no longer depends on focus being exactly `document.body` or `#review`.
  It belongs to any control that owns Enter — a text field, an open editor or
  confirmation, a focused button/link/menu item, or a changed word (whose own Enter
  opens its action menu) — and is accepted everywhere else on the Review.
- A press inside the arriving window is remembered for that same capture and sent once,
  through the same host-validated replace path, when the correction is ready. It is
  dropped instead of applied late when the capture, the view or a dialog changes.
- A press that cannot be honoured now states the reason in the status line.

Contract: `UI-CONTRACT.md` §8 Review bullet. Tests: `web/tests/interactions.test.mjs`
("Enter on the review sends the Replace control's own request", "Enter keeps its owner
inside a field, a changed word or an open editor", "Enter while the correction is
arriving replaces once when it lands", "Enter on a correction that cannot be replaced
states the reason"). Frontend suite 246/246.

## 4. Reproduced and verified on the product surface

Method: the debug build from this tree, `STET_VERIFY=1` with an isolated
`STET_DATA_ROOT` and `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port`,
review bound to **Ctrl+Alt+K** so the owner's F9 was untouched, text selected in Notepad
and captured with a physical hotkey, key events dispatched through CDP
`Input.dispatchKeyEvent` (trusted, same path as the keyboard).

Run 2026-11-02 13:31:44, same capture:

| t | observation |
|---|---|
| 6,087 ms | provisional stream, Replace disabled, "Wait for Correcting…" |
| 6,093 ms | **single Enter** dispatched |
| 6,137 ms | status: "Correcting… Enter will replace the selection as soon as the correction is ready." |
| ~9,650 ms | correction complete, diff painted |
| 10,484 ms | status: "Replacement verified." |

One press, one replacement, applied only after the correction existed. The same Enter on
an already-ready correction also dispatches ("Replacement was refused before any paste"
on a deliberately stale target, which is the host refusal, not a missing request).

## 5. Limits

- The owner's own hands are still the acceptance for F9 and Enter in their editor; this
  pass used a synthetic target and a CDP-dispatched key.
- The separate Codex `target_mismatch` report is not explained here and was not
  weakened: fresh-target validation, one attempt and no replay are unchanged.
- A second clean-profile rerun was blocked by the harness, not the product: the scratch
  profile under `D:\Projects` lives on a Dev Drive, and the store refused to stage
  `logs/corrections.jsonl` because dedup had given it multiple hard links ("unsafe
  storage path … staging document has multiple hard links"). That refusal is the
  documented link-attack guard; the profile was moved off the Dev Drive afterwards.
- No capture-family evidence was regenerated; screenshots are not part of this change.
