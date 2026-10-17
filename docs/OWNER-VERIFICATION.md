# Owner verification — remaining manual checks

Status: **living document, compiled by the Lead from every lane's manual-checklist fragment. Nothing on
this list has been performed, and nothing on it is claimed as passed.** Every item is a check only a human
at this machine can perform: an observation of the real window, a real external application, real
hardware, or a judgement call. Automated evidence is cited where it exists so you can see what is already
proven and only needs your eyes on the product.

Authority: `docs/contracts/DECISION-BRIEF.md` decisions 12–23, `docs/IMPLEMENTATION-PLAN.md` §6/§7/§9
exits, `docs/contracts/MIGRATION-MAP.md`, and the frozen execution seam
`crates/stet-desktop/UI-CONTRACT.md` (§3 state, §4 actions, §8 surface inventory, §13 manual checks).
Where this document and those disagree, they win and this document is the bug.

Related lists this supersedes for owner action, not for history:
`docs/TODO.md` §"Owner testing — needs your hands" (the Phase 3 physical and Phase 4 hardware gates are
carried into §15 and §16 below; TODO keeps the record of how they were written down),
`docs/contracts/EVALUATION-PLAN.md` (blueprint for the evaluation half) and
`docs/contracts/DECISION-BRIEF.md` §24 (the human judgement Package 8 needs).

---

## 1. How to run this batch

### 1.1 Use the build the Lead names

The build identity is recorded on the `docs/STATUS.md` build line, and **that line is final for this push**.
Confirm you are testing that exact binary before you start; a pass against a different binary does not count.

The final screenshot set was captured against that same binary: `.runtime\verify\views\manifest.json`
lists 21 images from a single executable hash. It is a local working file, not part of a clone, and it is
rendered-state evidence only — wherever an item below says `verify screenshot`, that is what it means, and it
never stands in for the behavioural observation the item asks you to make.

```powershell
$exe = 'D:\Projects\Software\Stet v2\target\release\stet-v2-desktop.exe'
(Get-FileHash $exe -Algorithm SHA256).Hash
(Get-Item $exe).Length
```

Record the two values next to your results — they are the identity of the build you actually tested. **The
identity that counts is the build line in `docs/STATUS.md`; read it there and use it here. This section
deliberately carries no hash of its own, because a copy in a document goes stale the moment the binary is
rebuilt.** If STATUS names no build line for this push, stop and ask the Lead before testing: a run against an
unidentified binary cannot be recorded as evidence.

Quit any other Stet instance first, including a V1 installation, so the global hotkeys belong to the
build under test. The owner's real V1 tree at `D:\Projects\Software\Stet` is read-only to this product;
nothing in this batch should modify it, and §12 asks you to prove that with hashes.

### 1.2 Data root and state hygiene

Development runs use `D:\Projects\Software\Stet v2\.runtime\p3-desktop\` for the settings document
(`config.v2.json`), history (`history.v2.jsonl`), migration archives (`migration\<id>\`) and logs
(`logs\`). Production will use `%LOCALAPPDATA%\Stet\V2\` — **do not** expect production paths in a
development run, and do not create a portable-profile expectation; there is no portable-profile UI in this
pass.

The verify lane uses a verification-only launch mode (`STET_VERIFY`, `STET_DATA_ROOT`,
`STET_VERIFY_VIEW`) to screenshot each view. **Do not set those variables** — run the app normally, so you
test the real data root and the real startup path. If you ever see `STET_VERIFY` accepted in a shell you
launched, close it and start again without it.

Two independent checks need a clean profile, so do them before you enable history or change settings:
§2 (first run) and §12.4 (the import run). To get a clean profile, rename the existing
`.runtime\p3-desktop\config.v2.json` and `history.v2.jsonl` aside (rename, never delete — they are your
own data) and relaunch.

### 1.3 What "pass" means

An item passes only when you observe the **Pass** observation written for it. "It seemed to work", a log
line, or an agent saying it works is not a pass. Where an item asks for a hash, a file path, a count or an
exact string, write the actual value down next to the item ID — those values are what the Lead records.

If an item fails, note the item ID (for example `OV-REV-03`), what you saw instead, and whether the app
stayed usable. Do not work around a failure by changing settings that hide it; the failure record is the
deliverable.

### 1.4 What this batch does and does not cover

Covered: the product surfaces in `UI-CONTRACT.md` §8 (Review, History, six Settings pages, Chat, About &
Diagnostics, Welcome), the tray, the V1 import entry point, update staging, and the carried Phase 3 physical
and Phase 4 hardware gates.

Not covered here, and still open: Package 8's blind human pairs and critical-case adjudication
(§17), and Package 9's clean-machine install and real code signing (§13). Both are separate blocking halves
with their own prerequisites; this document says what they need, it does not claim they are ready.

---

## 2. First run, launch and window (surface: app shell)

Evidence state: **pending host/frontend/verify fragments.** The verify lane captures screenshot evidence for
each view; those screenshots are automated evidence that a view *renders*, not that it behaves.

### OV-BOOT-01 — First run shows Welcome and does not block Review
Steps:
1. With no `config.v2.json` in the data root (§1.2), launch the app.
2. Read the first screen without clicking anything.
3. Press F9 with any text selected in another application (or use the tray's Open first if the window is
   hidden).

Pass: a Welcome view appears once, it says the sample text is illustrative, it offers model setup and the
local-history consent offer (off by default), and it has a Dismiss control. Review remains reachable —
dismissing or ignoring Welcome still lets you capture and correct.
Automated evidence: pending (frontend fragment) + verify-lane screenshot of the Welcome view.
Only you can judge: whether the sample is clearly labelled as a sample and whether the wording is honest
about what is stored locally.

### OV-BOOT-02 — Welcome does not come back after Dismiss
Steps: dismiss Welcome, quit, relaunch.

Pass: Welcome does not appear again; Review is the first view. `general.show_welcome` is false in
`config.v2.json` (open the file and read the value).
Automated evidence: pending host fragment (settings round-trip through `stet-store`).

### OV-BOOT-03 — Window size, position and DPI (carried Phase 3 gate)
Steps:
1. On the 150 %-scale display, launch cold.
2. Note the window's position and whether it fits the work area.
3. Resize to the minimum size, then use the OS to maximise and restore.

Pass: the window opens centred and fully inside the work area at 150 %, the minimum size is 620 × 480
client, every control needed for Copy/Replace/Rerun/Discard and Edit Save/Cancel is reachable without
scrolling at that minimum, and DPI changes do not move or scale the window unexpectedly.
Automated evidence: none — this is a real-display observation. Earlier mixed-DPI work is recorded in
[STATUS](STATUS.md) and the [P3 journey](evidence/p3-journey-2026-10-03.md); it does not qualify this build.
Only you can observe: what your displays actually do.

### OV-BOOT-04 — Cold F9 loads and corrects in one press (carried Phase 3 gate)
Steps:
1. Quit the app fully. Launch it and, before touching the window, select two sentences in Notepad and press
   F9.

Pass: one press produces a review window with a correction, without a second press, and without a stale
selection being applied from an earlier session.
Automated evidence: readiness/loading branches are covered by engine tests and recorded in
[STATUS](STATUS.md) and the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the physical one-press
experience is not.
Only you can observe: the real cold-start timing on your machine.

### OV-BOOT-05 — Startup preference is stored, not registered
Steps:
1. Open Settings · General and switch "startup at login" on.
2. Open Task Manager → Startup apps and Windows Settings → Apps → Startup.
3. Quit and relaunch the app.

Pass: the app's preference reads on after relaunch, the explanation next to it says the side-by-side trial
does not register startup, and **no** new Windows startup entry for Stet V2 appears. Any existing V1 startup
entry is untouched.
Automated evidence: pending host fragment (writes `general.startup_requested` only). The V1 side of this
choice is recorded in the [migration map](contracts/MIGRATION-MAP.md#verified-against-v1-source-c220ed6d-2026-10-17).
Only you can observe: what Windows' own startup lists show.

### OV-BOOT-06 — Minimum-size reachability on every view
Steps: resize the window to the minimum size (620 × 480 client), then visit Review (with a proof open), each
of the six Settings pages, History (empty and with an entry), Chat and About.

Pass: navigation, every settings control needed to change a value, the action rows, the status line and the
scroll affordance all remain reachable without clipping or hidden-behind-nothing controls at the minimum
size and at your current DPI.
Automated evidence: pending verify-lane screenshots at the minimum size.
Only you can observe: what clipping looks like on your real display.

---

## 3. Review (surface: Review)

Evidence state: **pending frontend/host fragments.** The review, undo, replace and native invariants are the
existing accepted behaviour; this pass adds the strength/template selector, the task-rerun notice and the
chunk/diagnostic line. The carried Phase 3/Phase 4 physical gates for replacement, undo and clipboard safety
are in §15 and §16 — run those too, they are not duplicated here.

### OV-REV-01 — Ordinary correction and one Replace, in an external application
Steps:
1. Open Notepad, type or paste three sentences with two clear errors (for example "him and me was late
   becuase the traffic was super bad.").
2. Select all of it, press F9. Read the review window: the strength and template shown, the red/green diff,
   the status line and the delivery/clipboard line.
3. Click Replace once. Return to Notepad and read the document.

Pass: the review shows red/green changes that you can point at word by word; the resulting Notepad text
contains the corrections and nothing else changed; Replace happens once and the window hides after a
verified replacement; the rendered document matches what the review displayed.
Automated evidence: replacement/undo/restoration invariants have extensive automated coverage recorded in
[STATUS](STATUS.md) and the [P3 journey](evidence/p3-journey-2026-10-03.md) — no automated assertion proves
the rendered external document text.
Only you can observe: the document as another application renders it.

### OV-REV-02 — A correction whose model edit is visible (carried Phase 3 gate)
Steps: repeat OV-REV-01 with a two-paragraph browser selection that has real problems (mixed tense, a
misspelling, a doubled word).

Pass: the model actually changes text — at least one word is demonstrably different in the rendered result
— and the review shows that change as an edit, not as "unchanged". "It ran" is not a pass.
Automated evidence: none for the visible-edit claim; the earlier hardening build refused and then admitted
a similar selection but returned it unchanged, recorded in [TODO](TODO.md#phase-3--physical-gates).
Only you can observe: whether this model on this text produces a real edit.

### OV-REV-03 — Task/template/strength change invalidates commit intent and reruns from the original
Steps:
1. Capture text and let a correction appear.
2. Before replacing, change the strength selector (for example Full Correction → Rewrite & Polish), and
   separately try selecting a different template.
3. Observe the notice, the proof state and the Replace/Keep buttons.
4. Rerun from the captured original; compare the new result with the text you originally selected.

Pass: a notice says the task/template changed and that a rerun is needed; the previous commit intent is gone
(Replace is not offered as if the old proof were still valid); the rerun starts from the text you originally
captured, not from the previously corrected text; the new diff corresponds to the original.
Automated evidence: pending host fragment (task invalidation policy tests).
Only you can observe: that the second result is a correction of your *original* words.

### OV-REV-04 — F10 silent mode during loading and generation does not replace (carried Phase 3 gate)
Steps:
1. Force a load (Settings · Models → Unload, then immediately capture and press F10).
2. While a correction is generating, press F10 again.
3. Watch the target document and the status surface.

Pass: nothing is replaced while loading or generating; there is no queued stale replacement; after
generation settles the reported delivery is honest (copied / attempted / uncertain / verified — never a
claim of verified without the app having observed it).
Automated evidence: engine lifecycle/finish-reason coverage in
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the physical silence of the target document is not.
Only you can observe: that your document did not change.

### OV-REV-05 — Explicit Copy failure safety (carried Phase 3 gate)
Steps: capture and correct, then trigger Copy corrected in a state where the clipboard cannot be written
(for example another process holds the clipboard open; or press Copy while a clipboard manager is
mid-operation).

Pass: the app reports the copy failure honestly and the clipboard is never left empty or holding a partial
value. The original clipboard contents are not destroyed by a failed copy.
Automated evidence: clipboard write/restore and refusal paths are covered by native tests recorded in
[STATUS](STATUS.md); a real external clipboard holder is not.
Only you can observe: what the clipboard holds afterwards.

### OV-REV-06 — Undo after a verified Replace (brief §8; carried Phase 3 gate)
Steps:
1. Replace a correction and let the window hide.
2. Reopen (tray → Open) and use Undo.
3. Press Undo a second time.
4. Repeat the whole sequence but wait past the undo window (five minutes) before pressing Undo.

Pass: Undo appears only after a verified Replace, restores the exact original text, works once and then is
unavailable, and after expiry or a refusal it falls back to Copy original rather than pretending to restore.
Automated evidence: undo authority, single-use and expiry are covered by core/native tests recorded in
[STATUS](STATUS.md) and the [P3 journey](evidence/p3-journey-2026-10-03.md); the observed restore in a real
application is not.
Only you can observe: that the document text came back.

### OV-REV-07 — A failed edit does not report "The proof changed" (carried Phase 3 gate)
Steps: capture, edit the correction in the review, make the edit invalid (for example delete all text), then
Save; also try a normal Save and Escape flow.

Pass: an invalid edit is refused with a message about the edit, not with "The proof changed"; Escape
discards the unsaved edit; Save applies it and the proof shows the edited text.
Automated evidence: pending frontend fragment (edit state machine tests).
Only you can observe: the message wording you actually see.

### OV-REV-08 — Streaming text is never copyable or replaceable
Steps: capture a long selection so the review streams, and during streaming try Copy corrected and Replace
(keyboard and mouse), then let it complete and retry.

Pass: during streaming, Copy and Replace are disabled or refuse with a reason; after completion they work.
No partial text ever reaches the clipboard or the document.
Automated evidence: pending frontend/host fragments (disabled-state rules) plus the completeness tests in
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md).
Only you can observe: that no partial text escaped.

### OV-REV-09 — Long, Unicode, RTL and emoji content renders and copies exactly
Steps: capture a 2,000+ character mixed passage including Arabic or Hebrew, emoji, combining accents and a
markdown list; read the diff, scroll, select part of it with the pointer, Copy selected, then Copy corrected.

Pass: no broken glyphs or split graphemes, the diff scrolls with visible affordance, pointer selection
copies exactly the characters selected, and Copy corrected matches the on-screen corrected text byte for
byte (paste into Notepad to compare).
Automated evidence: bounded-size and Unicode/RTL coverage is recorded in [STATUS](STATUS.md); maximum-scale
qualification is explicitly not claimed, and rendering is not.
Only you can observe: how your fonts and display render it.

### OV-REV-10 — Keyboard and pointer actions on the proof
Steps: with a proof open, use right-click on a changed word, Shift+F10, the keyboard action menu, and every
button once.

Pass: every keyboard path reaches the same action as the mouse path, focus is visible, and actions that are
unavailable are visibly unavailable rather than silently doing nothing.
Automated evidence: pending frontend fragment (keyboard/focus tests) + verify screenshots.
Only you can observe: real keyboard behaviour with your layout and IME.

### OV-REV-11 — Cross-surface long, Unicode and RTL text, and no HTML injection
Steps: put the same mixed content (RTL Arabic or Hebrew, emoji, combining accents, a long paragraph, and the
literal text `<b>not markup</b>`) through all three text surfaces: Review as a correction, the History
preview and detail, and a Chat message. Scroll each and copy from each.

Pass: no split scalars or broken glyphs in any of the three; the literal `<b>` text is shown as characters,
never interpreted as markup; `dir=auto` gives RTL text the right direction; history previews are bounded
without cutting a grapheme; scrolling works at 760 × 560 and at 620 × 480.
Automated evidence: pending frontend fragment (escaped rendering and grapheme-safe truncation tests) plus
verify screenshots; existing `dir=auto` coverage is recorded in
[STATUS](STATUS.md).
Only you can observe: rendering and direction in the real window.

---

## 4. History (surface: History)

Evidence state: **pending host/frontend fragments.** Automated storage behaviour (opt-in, cap 200,
disable-retains, clear, delivery states, no undo authority) is proven in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) §Package 6 and its tests; what it looks like and how it
behaves in the real window is not.

### OV-HIS-01 — Fresh profile has history off with honest consent text
Steps: with a clean profile (§1.2), open History before doing anything else.

Pass: history is off; the view states that enabling stores the original and corrected text locally, on this
machine only; the count is 0 and the cap shows 200; there are no sample rows pretending to be real history.
Automated evidence: host history tests + verify screenshot of the empty state.
Only you can decide: whether the consent sentence is clear enough to consent to.

### OV-HIS-02 — Enable records, disable retains, and the records are truthful
Steps:
1. Enable history. Make two corrections with different strengths; replace one, copy the other.
2. Read the entries: task/strength, delivery state, preview, undone flag.
3. Open one entry's detail (read-only).
4. Disable history; make another correction; reopen History.
5. Re-enable and confirm.

Pass: two entries appear with the right strength and a delivery state that matches what actually happened
(a copied correction is not labelled verified); the earlier two entries are still visible after disabling,
and the correction made while disabled is absent; the detail view is read-only (no edit or Replace control);
re-enabling does not rewrite history.
Automated evidence: delivery-state and retention semantics are covered by `stet-store` tests in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the rendering is not.
Only you can observe: whether the delivery label matches what happened on your screen.

### OV-HIS-03 — Explicit clear removes records and RAM undo, and never touches V1
Steps: with records present and a recent verified Replace available, choose Clear history; then try Undo.

Pass: the list empties; Undo from the RAM token is gone too; the files in the data root are retained (the
clear is not a file deletion you did not ask for); nothing under `D:\Projects\Software\Stet` changed
(re-run the hash check in §12.0).
Automated evidence: host history tests (clear semantics) + `stet-store` history tests.
Only you can observe: that the undo you expected is genuinely gone.

### OV-HIS-04 — Imported or legacy history carries no undo authority
Steps: after an import that carried history (§12.3), open History and try to act on an imported row.

Pass: imported rows are visibly marked as legacy/unknown delivery; no Undo, Replace or edit affordance is
offered from them; a fresh correction recorded after import can still be undone normally.
Automated evidence: proven at the storage and importer level — `record_imported` forces
`legacy_unknown`, `imported = true` and `is_undo_authority() == false` (see the
[importer report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md) and the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md)).
Only you can observe: that the UI does not offer the action it must not offer.

### OV-HIS-05 — Cap of 200 is enforced and visible
Steps: if you have not reached 200 records, read the displayed cap and count instead of manufacturing 200
corrections.

Pass: the view shows count and cap; the effective cap is 200 for an enabled profile; an imported `history.limit`
is preserved in `config.v2.json` and displayed read-only, and it never raises the cap.
Automated evidence: cap clamping is covered by `stet-store` history tests.
Only you can observe: the displayed numbers.

### OV-HIS-06 — History detail is served only while it is open (UI-CONTRACT §14 G2)
Steps: open an entry's detail; read the original and corrected text, task, strength, delivery, timestamp and
the undone flag; close the detail; make a new correction; reopen the detail for an entry that came from an
import.

Pass: the detail shows the full original and corrected text read-only; there is no Replace, Undo or edit
control in it; closing it removes the text from the view (nothing else in the app shows it); imported entries
are marked legacy/unknown and show `undoAuthority` false.
Automated evidence: pending host fragment (the detail is filled by `history_open {id}` and cleared by
`history_close`, with the text in the webview only while the detail is open).
Only you can observe: that the text is gone from the window once you close the detail.

---

## 5. Settings · General (surface: Settings → General)

Evidence state: **pending host/frontend fragments.**

### OV-SET-GEN-01 — Welcome, startup preference and history summary
Steps: open Settings · General and read every control; toggle "show welcome on startup" and relaunch.

Pass: the welcome toggle controls the first-run view; the startup-at-login control states that this pass
stores a preference only (it never registers) and that V1 keeps its own entry; the history summary shows the
current state and links to History; no sentence in the page promises something the app does not do.
Automated evidence: pending host fragment (settings paths) + verify screenshot.
Only you can decide: whether the wording is honest and understandable.

### OV-SET-GEN-02 — Every page persists its change across a restart
Steps: change one control on each page — a General toggle, one shortcut key, one protected term, one
temperature value, one model path, and the chat session mode — then quit and relaunch, and open each page.

Pass: every changed value is still shown after the restart and is present in `config.v2.json`; a reset on a
page returns that page's section to the built-in defaults without disturbing the other pages.
Automated evidence: pending host fragment (settings round-trip through `stet-store` per section) plus the
storage tests in the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md).
Only you can observe: the restored controls in the real window.

## 6. Settings · Shortcuts (surface: Settings → Shortcuts)

Evidence state: **pending host/frontend fragments.** Conflict detection is host behaviour with tests
planned; the real conflict against another application is yours to observe.

### OV-SET-KEY-01 — Every binding is visible with key, mode and task
Steps: open the page and read the rows for review, silent and rewrite; also check any custom binding.

Pass: each row shows the key combination, the mode (panel/silent) and the task it runs; the list matches what
the tray's Correct submenu offers; nothing is hidden behind a second screen.
Automated evidence: pending host fragment (§3 `shortcuts` state) + verify screenshot.

### OV-SET-KEY-02 — A conflict is reported and not applied
Steps:
1. Note the current silent binding (F10 by default).
2. Try to set the review binding to the same combination as the silent one.
3. Read the row, then try to use both hotkeys.

Pass: the attempt is refused with a visible conflict message naming the conflict; the binding is **not**
applied; the previous binding still works; the app remains usable.
Automated evidence: pending host fragment (conflict is reported in `conflict` and not applied).
Only you can observe: that the old hotkey still fires after a refused change.

### OV-SET-KEY-03 — Reset to default restores the built-in tuple
Steps: change a binding, then use Reset on that row; use Reset on a second row; relaunch.

Pass: each reset restores the shipped combination (F9 review/full, F10 silent/spelling, Shift+F9
review/rewrite), the change survives a relaunch, and resetting one row does not disturb the others.
Automated evidence: pending host fragment (shortcut_reset).

### OV-SET-KEY-04 — Silent mode: honest delivery, and the page explains its limit
Steps:
1. Read the silent-row explanation on Settings · Shortcuts; set the silent binding's task to a custom strength.
2. In an external editor select a sentence with typos and press the silent hotkey. Watch the document and the
   notice the app shows.
3. Repeat on text where the correction cannot be verified, and once while a correction is still generating.

Pass: the page says outright that silent mode is not semantic screening and explains what it does; the custom
task is what runs. On a **verified** result the corrected text is copied once, the app shows a notice, and
**nothing is replaced in the document**. On a **refused or uncertain** delivery nothing is copied — or if
something was already placed on the clipboard the app says the delivery was uncertain and why — and a refusal or
an unchanged result is never reported as a successful silent correction. Nothing is replaced in any case, and a
hotkey pressed during generation replaces nothing (cross-check OV-REV-04).
Automated evidence: silent mode is implemented in the source (the host lane is finishing its tests); it shares
the review path's delivery gates and has no replacement authority. The product rule is brief 19 and
`UI-CONTRACT.md` §8/§11.
Only you can observe: what the clipboard holds and what the document shows after each of the three runs.

### OV-SET-KEY-05 — A real conflict with another running application
Steps: start an application that owns a global hotkey you can spare (or run Stet V1, which owns F9/F10 by
default), then try to bind Stet V2 to the same combination.

Pass: V2 reports the conflict visibly, does not apply the binding, does not kill or reconfigure the other
process (V1 keeps working), and the rest of V2 keeps working.
Automated evidence: none — this needs a real competing hotkey owner.
Only you can observe: that the other application still owns its shortcut afterwards.

## 7. Settings · Writing (surface: Settings → Writing)

Evidence state: **core fragment received and gated** (task identities and bodies landed at commit `163298c`);
the host and frontend fragments are still outstanding. The storage and imported content is already proven.

The task identity set this build must expose, from the core lane's handover: `spelling`, `full`, `rewrite` are used by the three strengths;
`dictation`, `notes_prose`, `notes_existing`, `professional` are used by the templates. Two
consequences are owner-visible and are checked below rather than assumed:

- Spelling Only carries its own V2 body, **SOL-S1** (taken by script from
  `docs/contracts/PROMPT-ENGINEERING-REVIEW.md` §SOL-S1) — not V1's dictation body. See OV-RUL-07.
- `notes_prose` is published `available:false` with the exact-reconstruction reason, so the Notes
  template's prose route cannot run in this pass. See OV-SET-WRI-02 and the acceptance decision OV-RUL-08.

### OV-SET-WRI-01 — Three built-in strengths, read-only except the name, plus custom strengths
Steps: read the strengths list; try to edit a built-in's instruction; rename one; create a custom strength
with its own instructions; select that custom strength in Review and run a correction.

Pass: the three built-ins are present (Spelling Only, Full Correction, Rewrite & Polish); their instructions
cannot be edited but their display names can; a custom strength can be created, edited, used, and its
instructions demonstrably change the output; using an unused custom strength does not break the built-ins;
there is no delete path for strengths in this pass (the same documented limitation as templates, OV-RUL-02),
and the page says so rather than leaving its absence unexplained. Spelling Only carries its own V2 body (SOL-S1), **not** V1's dictation body — judge it in OV-RUL-07;
an earlier build that mapped the dictation body to Spelling Only was corrected before release, and nothing in
this checklist describes that old behaviour.
Automated evidence: the core lane's work is gated and committed at `163298c`: all seven task ids
resolve and every body is non-empty and byte-stable (per-body hashes go in the Lead's dated report when it
lands); the spelling body is the SOL-S1 excerpt. Importer preservation of custom rows is already proven in the
[importer report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md).

### OV-SET-WRI-02 — Templates: Dictation Cleanup, Notes, Professional Tone, plus custom — and the Notes routes
Steps:
1. Read the template list; confirm Dictation Cleanup, Notes and Professional Tone are present plus any
   imported custom templates (including My Style if your V1 profile had one).
2. Select Notes and run it on a Markdown note with headings, a bullet list, a link and frontmatter, using the
   "Edit existing notes" route.
3. Then try to select "Notes from prose" and read what the interface says.

Pass: the template selector shows the built-in templates and your custom rows; "Edit existing notes" keeps the
headings, links, bullets and frontmatter intact while editing the prose (structure preserved, not
reorganised); **"Notes from prose" is present but disabled with a stated reason** — it does not run, it does
not fall back to another behaviour, and nothing claims a note was generated from prose. Whether that disabled
state is acceptable for this release is the decision recorded in OV-RUL-08.
Automated evidence: the `notes_prose` route exists in the core crate and the host publishes it
`available:false` with that reason (UI-CONTRACT §14 G12(b)); protection of frontmatter/links/code is covered
in the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) §Package 5. The measured `"MarkerMismatch"` that
motivates the disabled route (original retained, nothing committed) is this pass's engine evidence and will be
linked from the dated report when the Lead lands it.
Only you can observe: whether your real notes kept their structure.

### OV-SET-WRI-03 — Protected terms add/remove, and a term really survives
Steps:
1. Add a protected term that appears in your test text (for example a company name with unusual casing, and
   separately a two-word phrase).
2. Correct a sentence containing that term with a strength that would otherwise change it.
3. Remove the term and repeat.

Pass: the term is listed, persists across relaunch, and is preserved byte-for-byte in the corrected output
(including its original casing); after removal the same text may be changed. A very long term and a
non-ASCII term are accepted rather than silently truncated.
Automated evidence: the importer preserves every stored term including ones V1 truncated (250-term fixture in
the [audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md)); the runtime
protection path is covered by protection tests. The UI round-trip is pending.
Only you can observe: that your exact term survived.

### OV-SET-WRI-04 — Additional instructions change the result and persist
Steps: add one unambiguous instruction (for example "Never use the word very."), run a correction on text
that would otherwise produce it, then relaunch and confirm the text is still there.

Pass: the instruction is stored, survives relaunch, and demonstrably influences at least one output; clearing
it restores the previous behaviour.
Automated evidence: pending host fragment (settings path) + core message assembly tests.
Only you can observe: whether the output actually changed.

### OV-SET-WRI-05 — Sampling: requested and effective are shown separately
Steps: change temperature, top_k, top_p and min_p; relaunch; read the labels.

Pass: each control shows what was requested and, separately, what is effective for the loaded model; the
values persist across restart; an imported correction value is not silently mixed with chat answering
sampling.
Automated evidence: the import precedence (correction sampling separate from base and chat) is proven — see
[MIGRATION-MAP](contracts/MIGRATION-MAP.md#verified-against-v1-source-c220ed6d-2026-10-17) and the
[audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md) probes P2–P4.
Only you can observe: that the displayed effective state matches what you configured.

## 8. Settings · Models (surface: Settings → Models)

Evidence state: **pending host/frontend fragments**; engine lifecycle coverage exists in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md).

### OV-SET-MOD-01 — The availability states are all reachable and honest
Steps: with no server path configured, read the state; then set a server, then a model, then load, then
unload, then load and press Stop during loading; finally point at a file that exists but is not a model.

Pass: you can see Missing (with a reason naming what is absent), Unloaded, Loading, Ready, Stopping and
Error (with the engine's reason); none of them is a bare spinner; a failed load leaves the previous state
truthful and never claims Ready.
Automated evidence: engine lifecycle tests (Missing/Unloaded/Loading/Ready/Error/Stopping) in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the rendering is pending.
Only you can observe: the real loading experience and its timing.

### OV-SET-MOD-02 — Paths are validated and missing files stay visible
Steps: try a server path that does not exist; try a model path that does not exist; use Recents to switch to
an older path that no longer exists; attempt a capture.

Pass: a nonexistent path is refused with a reason where the control writes it, or is stored and clearly
marked unavailable — never silently replaced with another file; a missing model at capture time produces an
honest setup message and no stale selection is applied; Recents shows the missing entry as unavailable
instead of hiding it.
Automated evidence: importer/store preserve and label unavailable paths (report finding F10; fixture 05-model-paths); the UI
behaviour is pending.
Only you can observe: that nothing was silently substituted.

### OV-SET-MOD-03 — Backend preference: requested, effective and capability
Steps: read the backend control; change it; read what is reported as effective; if the option is unavailable
on your hardware, read the inactive reason.

Pass: the requested value, the effective value and the capability state are shown as separate facts; an
unavailable preference is inactive **with a reason** and never rendered as if it were applied; on Windows the
preference is Auto or CPU (a GPU option appears only if the configured backend actually supports
it); an imported macOS-only value is shown inactive with a reason — see [MIGRATION-MAP](contracts/MIGRATION-MAP.md#verified-against-v1-source-c220ed6d-2026-10-17)'s verified correction,
which records that there is no CUDA value in this revision. A separate CUDA entry appears only if selecting it
really changes the backend.
Automated evidence: the import-side rule is proven (Windows halves of `backend_mode` are inert; see the
[audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md) F1); the live
selection is pending.
Only you can observe: which backend your machine actually reports.

### OV-SET-MOD-04 — Advanced hardware: requested vs effective, no silent success
Steps: set gpu_layers, context size and flash attention to values you know your hardware may not honour (for
example a layer count far above the model's count, a very large context); load; read the diagnostics line and
the reported effective values.

Pass: the app reports what it requested and what the backend actually applied; a clamped or unsupported value
is visible (for example the effective layer count differs from the requested one, or flash attention is
reported as unavailable), and nothing claims success that did not happen.
Automated evidence: engine capability/effective-state tests in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the UI is pending.
Only you can observe: what your GPU/CPU actually did.

### OV-SET-MOD-05 — Load, unload and restart, and their effect on the next capture
Steps: unload; capture; load; capture; start a generation and press restart mid-generation; capture again.

Pass: unload leaves the next capture asking for a load rather than failing silently; restart cancels the
running generation and does not paint its result later; the next capture uses the new model; no stale result
appears after the restart.
Automated evidence: model switch/restart/cancel/stale-result tests in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md).
Only you can observe: that the stale result never appeared.

## 9. Settings · Chat (surface: Settings → Chat)

Evidence state: **pending host/frontend fragments.**

### OV-SET-CHAT-01 — Conversation vs single-response is explicit and persists
Steps: switch the mode, ask two related questions, quit, relaunch and re-read the control.

Pass: the control names both modes plainly; conversation keeps the earlier turns in the Chat view; single
response does not; the choice survives relaunch; changing it does not lose the settings you already have.
Automated evidence: pending host fragment (`chat_mode_set`, `chat.conversationMode`).

### OV-SET-CHAT-02 — Separate model or inherit, with distinct sampling
Steps: read the separate-model control; switch it; read the sampling labels; if a separate model is
configured, load it and chat; switch back to inherit.

Pass: the page states which model chat uses (separate or inherited) and shows distinct sampling for chat
apart from correction sampling; an unsupported or missing separate model is disabled **with a reason**; chat
refuses with a disabled reason rather than answering from a model that is not loaded.
Automated evidence: the import-side separation is proven (chat answering vs correction sampling vs
transformation sampling — see the [audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md) F3/F4); the live page is pending.

### OV-SET-CHAT-03 — Chat never pastes
Steps: see OV-CHAT-02 in §10; this item only records that the settings page states it.

Pass: the page says chat cannot paste or edit your documents and that copying is an explicit action.
Automated evidence: pending host fragment (no native injection path from the chat module).

## 10. Chat (surface: Chat view, the conversation)

Evidence state: **pending frontend/host fragments.** The rule is absolute: chat has no native edit authority
(`UI-CONTRACT.md` §9), and every one of these checks is about proving that in the real app.

### OV-CHAT-01 — Enter sends only while the composer owns focus
Steps: open Chat; click into the message list; press Enter; then click into the composer and press Enter;
finally open a correction proof, focus the proof and press Enter.

Pass: Enter in the message list does nothing; Enter in the composer sends one message; Enter on a proof never
sends a chat message and accepts a complete pasteable correction only; during an edit or an open menu, Enter
does not accept anything.
Automated evidence: pending frontend fragment (composer focus rules) with Node tests.
Only you can observe: real focus behaviour combined with your keyboard/IME.

### OV-CHAT-02 — No path from a chat reply to the clipboard or the document
Steps: ask a question, then with the reply visible: press every likely shortcut (Ctrl+C, F9, F10,
Shift+F9, Enter, right-click → any copy item); then check the clipboard contents in Notepad; then check the
document you had selected earlier.

Pass: a chat reply never becomes a correction proof, never replaces text, and reaches the clipboard only when
you use an explicit Copy control; no hotkey turns a chat reply into a replacement; the earlier selected
document is unchanged.
Automated evidence: pending host fragment (compile-level separation of the chat module from native injection)
plus the frontend disabled-state tests.
Only you can observe: that your document and clipboard were untouched.

### OV-CHAT-03 — Cancel and mode changes behave
Steps: start a long answer, press Cancel; switch to single-response and ask again; clear the conversation.

Pass: Cancel stops the answer promptly, keeps the partial text visible as partial (or discards it clearly),
and the app stays usable; single-response replaces the transcript instead of appending; clearing empties the
conversation without deleting history records.
Automated evidence: pending host fragment (`chat_cancel`, `chat_clear`); engine cancellation coverage is
in the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md).

### OV-CHAT-04 — Disabled reasons are truthful
Steps: with no model loaded, open Chat; with a model loaded but a correction running, send a message; with
nothing selected, look at the "return to proof" affordance.

Pass: Chat shows a specific disabled reason (no model / loading / unavailable) instead of an empty box or a
silent failure; a shared-model busy state is explained; returning to the proof is always available when a
proof exists.
Automated evidence: pending frontend fragment (disabled-state rules).

### OV-CHAT-05 — Long, Unicode and RTL chat content
Steps: paste a long multi-paragraph question including Arabic/Hebrew and emoji; read the answer; copy part of
it with the pointer.

Pass: no broken glyphs, no HTML/script text rendered as markup from model output, the message list scrolls
smoothly, and pointer selection copies exactly what you selected.
Automated evidence: none for rendering; pending frontend fragment for escaping rules.
Only you can observe: how the text renders and whether anything from the model was interpreted as markup.

## 11. About & Diagnostics (surface: Settings → About & Diagnostics)

Evidence state: **pending host/frontend fragments**; diagnostics bounds and redaction are proven at the
storage layer in the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) §Package 6.

### OV-ABT-01 — Version, update check and honest signing status
Steps: read the version; press Check for updates; read the status line.

Pass: the version shown is the build you verified in §1.1; the check reports the installed version and
whether a staged payload exists **without any network access** (it must not contact anything); the page says
the build is unsigned in plain words and does not call a checksum a signature.
Automated evidence: updater staging/verification tests in the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md)
§Package 9; the page is pending.
Only you can observe: that no network activity happened while you watched.

### OV-ABT-02 — Diagnostics are off on every launch and bounded when enabled
Steps:
1. Read the diagnostics control on a fresh launch.
2. Enable it for the session, make some corrections, read the log preview.
3. Restart the app and read the control again.
4. With diagnostics enabled, keep working until the log rotates (or read the rotation statement), then use
   the redacted export and open the logs folder.

Pass: diagnostics are off on every launch and only the visible per-session opt-in turns them on; routine
logs contain event names, counts, durations and outcomes but **no prompt text, no selected text, no tailored
content and no path usernames**; the bound is 3 files × 2 MiB and the app stops visibly rather than deleting
records when full; the export is redacted and written where you choose; opening the logs folder deletes
nothing.
Automated evidence: the storage-level bounds/redaction and rotation tests are in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the toggle and the export UI are pending.
Only you can observe: what is actually in the log files and in the export.

### OV-ABT-03 — The limitations list is present and honest
Steps: read the bottom of the page.

Pass: the page lists the real limitations of this build: deferred screen-reader support, unsigned binaries,
the development WebView data path, and anything else the release lane could not qualify. It does not promise
capabilities the build lacks.
Automated evidence: pending frontend fragment.
Only you can decide: whether the list is complete enough to hand to another user.

### OV-ABT-04 — Support text and the V1 import entry point are reachable
Steps: read the Support text; use the Support control (see OV-RUL-06); find and open the import entry point.

Pass: support text is readable, stays inside the app and does not claim a support channel that does not
exist; the import entry point opens §12's flow rather than a placeholder.
Automated evidence: pending frontend fragment + verify screenshot.

### OV-ABT-05 — The redacted export is safe to hand to someone else
Steps: with diagnostics never enabled for this session, export diagnostics to a folder you choose and open
the file in a text editor; then enable diagnostics, make a correction containing a distinctive phrase, export
again and search the export for that phrase and for your Windows user name.

Pass: the first export contains no user text and no path usernames; the second contains the phrase only
because you opted in for that session, and even then paths are redacted; the export is written where you
chose and nothing is uploaded anywhere.
Automated evidence: redaction and bounded-log tests at the storage layer in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the export command is pending the host fragment.
Only you can decide: whether the file is safe to send to someone else.

---

## 12. V1 import (surface: Settings → About & Diagnostics → Import)

Evidence state: the importer itself is heavily proven — 16 tests over an 11-case synthesized corpus, and the
key mapping was audited against V1 `c220ed6d` in the
[audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md). What is **not**
proven is an import of your real profile through the real UI, and that is what these items are for.

> Your V1 tree at `D:\Projects\Software\Stet` is read-only to this product. The product opens it for
> reading only; nothing below should write to it. OV-IMP-07 proves that with hashes before and after.

### 12.0 Record the before-state (do this once, before any import)
```powershell
$v1 = 'D:\Projects\Software\Stet'
git -C $v1 status --porcelain
Get-FileHash "$v1\config.json" -Algorithm SHA256
Get-FileHash "$v1\history.jsonl" -Algorithm SHA256
```
Write both hashes and the status output down. If your V1 tree is a git checkout, the status lines are a second
witness: they must be identical afterwards.

### OV-IMP-01 — Source selection is explicit and validated
Steps: open the import entry point; cancel the picker once; then pick a folder that is **not** a V1 profile
(for example an empty folder); then pick your real V1 folder.

Pass: cancelling does nothing; a folder without `config.json` is refused with a reason naming what is
missing; your real folder is accepted and its path is shown before anything happens. The app never discovers
a profile by itself.
Automated evidence: `SourceProfile::select` tests (explicit selection, source_not_a_profile) in
[crates/stet-import](../crates/stet-import/src/lib.rs) — see the crate's test list in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) §Package 7.
Only you can observe: that no profile was picked without you choosing it.

### OV-IMP-02 — Preview writes nothing
Steps: with your real profile selected, run Preview; read the report (what would be imported, what is
preserved as unknown, what is skipped); re-run the hash commands from §12.0.

Pass: the preview lists imports/preserved-unknown/skips with counts and names the interesting ones (custom
templates, protected terms, unknown keys); the two V1 hashes and the git status are **identical**; no
`config.v2.json` appears in V2.
Automated evidence: "preview is free" is a crate-level guarantee (preview performs no writes) and is tested;
the report shape is the importer's own report.
Only you can observe: that nothing changed on disk.

### OV-IMP-03 — Consent is a real choice with two scopes
Steps: run the import once choosing settings only; inspect the V2 data root; then, on a fresh destination,
run it again choosing settings **and** history.

Pass: settings-only copies no history text anywhere (no `history.v2.jsonl`, no
`migration\<id>\source-history.jsonl`); settings-and-history copies the journal as legacy/unknown rows;
the consent choices are separate controls, not one checkbox; declining history is not silently overridden.
Automated evidence: consent scopes and the "no history text when declined" rule are proven in the crate's
tests (16 tests; the history test asserts no document and no archive when declined).
Only you can decide: whether you want your V1 history carried.

### OV-IMP-04 — The run reports what it did, and the imported content is really there
Steps: import into a fresh destination; read the report (counts, warnings, archived keys, unknown keys);
then open Settings and check five things against what your V1 had: your three strengths and any custom
strength, your templates including My Style, your protected terms, your model path, and chat sampling
distinct from correction sampling.

Pass: the report's counts add up and it names anything it could not use; the five spot checks match what V1
held (missing model paths are marked unavailable rather than substituted); unknown values are shown as
preserved/archived and are not active controls; built-ins are matched by body, so a built-in you had edited in
V1 stays your text instead of being replaced by the shipped body.
Automated evidence: mapping, built-in-by-body identity, protected-term preservation, model-path labelling and
the report are all covered by the crate's tests and the [audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md).
Only you can observe: that the values in the UI are the ones you actually had.

### OV-IMP-05 — Re-import converges, and your V2 edits win unless you ask for replacement
Steps:
1. Import once. Open a setting and change it in V2.
2. Import the same profile again, accepting the default (preserve V2 edits).
3. Read the report; then run the import again choosing the explicit replace option.

Pass: the first re-import reports that your V2 edit was detected and preserved (and does not overwrite it);
the explicit replace reports that it replaced it; importing an unchanged profile twice produces an identical
V2 document and no duplicate migration directories.
Automated evidence: idempotence and V2-edits-win are crate tests (byte-identical document on a converged
re-run; preserved vs replaced).
Only you can decide: whether to replace your V2 edits.

### OV-IMP-06 — A corrupt or future-schema profile is refused, not half-applied
Steps:
1. Copy your V1 `config.json` to a scratch folder outside the V1 tree (for example
   `%TEMP%\stet-import-check\config.json`).
2. Truncate that copy (delete the last ~200 bytes) and import that folder.
3. Separately, add `\"schema_version\": 99` to another copy and import it.

Pass: both are refused with a plain reason ("ends before a complete JSON value" / "declares a newer schema");
nothing is written into the destination (no `config.v2.json`); the refusal names the file; the app stays
usable. The copies are your scratch files; delete them yourself if you want.
Automated evidence: corrupt/truncated/future-schema/NaN refusal is covered by the crate tests over the
synthesized corpus (cases 02, 03, 04, 11).
Only you can observe: the refusal message and that the destination stayed empty.

### OV-IMP-07 — Your V1 tree is byte-identical afterwards
Steps: re-run §12.0's commands after every import in this section.

Pass: `config.json` and `history.jsonl` hashes are identical to the before-state, and the git status
lines are unchanged. Nothing was renamed, deleted or rewritten.
Automated evidence: the importer re-hashes the source before and after the commit and aborts on any change;
tests prove it against copies. The real-tree check is yours.
Only you can observe: that your installation is untouched.

### OV-IMP-08 — V1 still opens and keeps its own settings and history
Steps: after importing, launch your V1 app (if you have it installed); read its settings and history; quit it
without saving anything; relaunch V2.

Pass: V1 still has its own settings and its own history, unchanged and usable; V2 still has the imported copy;
importing again a third time converges as in OV-IMP-05. (This is the V1→V2→V1→V2 rehearsal with your own
data instead of a synthetic copy.)
Automated evidence: the rehearsal is a crate test against copies of the corpus; your installation is the
real rehearsal.
Only you can observe: that V1 still behaves as before.

---

## 13. Update, install, packaging and signing (surface: update flow + Windows install)

Evidence state: staging, verification, never-delete rollback, downgrade refusal and adversarial archive
extraction are proven in the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) §Package 9 (105 tests), and
the release path is documented with the exact commands and the clean-machine table in
`tools/packaging/README.md`. **Measured facts of this environment, not assumptions:**

- **Unsigned.** No Authenticode signature exists and the build script performs no signing; every hash it
  prints is integrity evidence. Do not read a SHA-256 as a signature.
- **Inno Setup is not installed on this machine**, so no installer can be built here; the script says so and
  exits 2 rather than faking a setup file. `stet-v2.iss` has therefore been lint-checked but never
  compiler-checked; the first real ISCC run is itself a gate.
- **The deployment data paths are fixed, and that finding is closed.** The data root is now chosen at
  runtime (`settings_store::data_root()`: `%LOCALAPPDATA%\Stet\V2` in production, the workspace
  `.runtime` in development) and there is a test named
  `the_data_root_is_chosen_at_runtime_not_from_the_build_checkout`; `tauri.conf.json` no longer points the
  WebView data directory at a development folder. Measured on 2026-10-17: `build-installer.ps1 -VerifyOnly`
  prints `[ok] payload binaries embed no build-machine or development data path`.
- **OV-UPD-03 and OV-UPD-04 are blocked on exactly three facts, and none of them is a code defect:**
  (a) **no installer was built**, because Inno Setup is absent on this machine — the same `-VerifyOnly`
  run passes every other check and stops on `[blocked] ISCC.exe was not found; no installer can be built`,
  exit code 2, with "Verify-only mode: nothing was built, nothing was written, no file was deleted" and
  "nothing was faked" in its own words; (b) **no clean-machine run exists** on Windows 10/11 x64; (c) **nothing
  is signed**, so there is no publisher signature to inspect. The data-path finding that used to appear here is
  resolved (previous bullet). When an installer exists and is signed, the owner steps in this section apply
  unchanged.

### OV-UPD-01 — Check and stage without a network, and see the honest status
Steps: in Settings · About & Diagnostics press Check for updates, then Stage a local archive built by the
release lane; then quit and relaunch.

Pass: Check reports the installed version and whether a staged payload exists, with no network call; Stage
verifies the archive (hashes and sizes, no traversal/symlink/bomb entries) and reports the staged version
separately from the current one; the app does not switch itself into the staged version in this pass; an
invalid archive is reported honestly rather than half-staged.
Automated evidence: stage→verify→switch with never-delete rollback is covered by the updater tests; the
in-app staging action is pending the host fragment. The equivalent CLI once a version is installed:
```powershell
$root = Join-Path $env:LOCALAPPDATA "Programs\StetV2"
& "$root\versions\0.1.0\stet-v2-update.exe" install $root .\stet-v2-0.2.0.zip 0.2.0 --development-unsigned
& "$root\versions\0.2.0\stet-v2-update.exe" status $root
```
Only you can observe: which version is actually running after relaunch.

### OV-UPD-02 — Check for updates performs no network access
Steps: with the network disconnected (or a packet monitor you trust), press Check for updates and also run
`stet-v2-update.exe status $root`.

Pass: both complete from local state only — installed version and staged/previous presence — and make no
network call. There is no hidden fetch, in the app or in the CLI.
Automated evidence: the rule is explicit in `UI-CONTRACT.md` §4 (`update_check`: no network) and
`tools/packaging/README.md` states the folder performs no download step; the observation is yours.

### OV-UPD-03 — Clean-machine install (Windows 10 or 11 x64) — **blocked: no installer exists yet**
Steps: on a clean Windows 10/11 x64 machine or VM with no Stet, no Rust toolchain and no V1 installed, run the
built installer as a normal user accepting the default location; then launch from the Start menu, make one
correction, quit, and uninstall.

Pass: install completes with **no elevation prompt**;
`%LOCALAPPDATA%\Programs\StetV2\current` exists and its second line reads `version <version>`;
`versions\<version>\` holds the host, the UIA helper, the clipboard helper, the updater CLI and the payload
manifest; a Start-menu entry exists; the first launch writes data under `%LOCALAPPDATA%\Stet\V2` and **not** a
path on the build machine; the installer neither creates nor changes `%LOCALAPPDATA%\Stet\V2`; uninstalling
removes the installed files and leaves the profile and models untouched with no dangling `current` pointer.
Automated evidence: none for the install itself. The build-side precondition is measured: `-VerifyOnly`
passes every guard and stops only for the absent Inno Setup, and the data-path guard now passes. The release
lane's README §"Owner step 2" carries the full clean-machine table (rows 1–3 and 7 apply here).
Only you can observe: behaviour on a machine that has never run it, including the SmartScreen prompt.

### OV-UPD-04 — Update keeps the old version; interruption and recovery delete nothing — **blocked with OV-UPD-03**
Steps: with version A installed and version B's archive available, run
`stet-v2-update.exe install <root> stet-v2-B.zip B --development-unsigned` from A's folder; then repeat and
kill the process between staging and switch (or point the archive at a truncated file); then run
`stet-v2-update.exe recover <root>`.

Pass: after a clean install `current` names B and `versions\A` is still present with its files, and
`status` lists both; after an interruption `current` still names A, `recover` reports the leftover staging
folder, and **nothing is deleted**.
Automated evidence: interruption/rollback/recover are covered by the updater tests; the physical kill is yours.

### OV-UPD-05 — Rollback returns to the previous version and keeps both
Steps: from the installed newer version run `stet-v2-update.exe rollback <root>`; launch; check profile and
models.

Pass: `current` names the newest older version again, the newer version directory is still on disk with its
files, the app starts from the older version, and profile/model data is unchanged.
Automated evidence: never-delete rollback is covered by the updater tests; the real switch is yours.

### OV-UPD-06 — Signing status is honest, and nothing pretends to be signed
Steps: right-click the setup and each installed executable → Properties → Digital Signatures; read the About
page's signing statement; note the SmartScreen prompt on first run on the clean machine.

Pass: either the binaries carry a real, valid publisher signature you can inspect, **or** the About page, the
release notes and `tools/packaging/README.md` say plainly that this build is unsigned and that a checksum is
not a signature. No "trusted"/"signed" wording anywhere unless Windows shows the signature. If you do sign, the
recorded commands are `signtool sign /fd SHA256 /tr <timestamp-url> /td SHA256 /a <file>` with the identity,
timestamp authority and resulting SHA-256 values kept with the release.
Automated evidence: none — signing requires your certificate and your decision.
Only you can decide: whether to ship unsigned or acquire signing.

### OV-UPD-07 — A malicious archive is refused
Steps: use the release lane's adversarial sample if one is provided (path traversal, absolute path, symlink or a
bomb entry); otherwise rely on the automated proof and record that you skipped it.

Pass: the archive is refused with a reason, nothing is extracted outside the staging directory, disk usage does
not blow up, and the app stays usable.
Automated evidence: adversarial extraction and bounded-extraction tests are in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) §Package 9 and
`pwsh -File tools/packaging/test-packaging-guards.ps1` covers the packaging guards.

### OV-UPD-08 — The release-build precondition (run this before asking for a clean machine)
Steps: from the workspace root run `pwsh -File tools/packaging/build-installer.ps1 -VerifyOnly` and read the
exit code and the `[ok]`/blocking lines.

Pass: exit 0 means every check passed and a setup file would only be missing because Inno Setup is absent;
exit 2 means checks ran but an open finding (currently the deployment-path finding above) stopped the build and
**nothing was faked**. Record which of the two you saw and the finding text. Do not publish an intermediate
build.
Automated evidence: the guard tests (version-directory overwrite refusal, profile-write refusal, verify-only
writes nothing) are in `tools/packaging/README.md` and run by
`pwsh -File tools/packaging/test-packaging-guards.ps1`.

### OV-UPD-09 — Downgrade is refused
Steps: with a newer `current` version installed, try to install an older archive.

Pass: the install is refused with a "not newer than the installed version" message and `current` is
unchanged.
Automated evidence: downgrade refusal is covered by the updater tests; the real attempt is yours.

---

## 14. Tray (surface: system tray menu)


Evidence state: **pending host fragment.** The rule is that the tray mirrors the approved actions and never
invents independent settings (`UI-CONTRACT.md` §7).

### OV-TRAY-01 — Open shows and focuses the main window on Review
Steps: let a verified Replace hide the window; then minimise it; use tray → Open from each of those states.

Pass: the window appears, takes focus, and switches to the Review view in both cases.
Automated evidence: pending host fragment (`open_view` + navigate event) + verify screenshot.

### OV-TRAY-02 — Correct ▸ each strength runs the same capture path as the hotkey
Steps: with a selection in another application, use tray → Correct → Full Correction; repeat for Spelling
Only and Rewrite & Polish; compare each with the corresponding hotkey result.

Pass: each runs the same pipeline, shows the same review surface, and the resulting strength/template matches
the menu entry you chose; nothing is silently downgraded.
Automated evidence: pending host fragment (tray shares the capture path).

### OV-TRAY-03 — History, Settings and About navigate to the right views
Steps: use each tray entry in turn.

Pass: each opens the expected view (History, Settings, About & Diagnostics) and the view reflects real state,
not a placeholder.

### OV-TRAY-04 — Copy last correction copies the same bytes as in-app Copy
Steps: replace a correction; use tray → Copy last correction; paste into Notepad; compare with the corrected
text shown in the proof before it closed.

Pass: the pasted text is exactly the corrected text from the last correction, with no extra prose and no
partial content; if there is no last correction the entry is unavailable rather than copying something else.
Automated evidence: pending host fragment (same clipboard path as `copy`).

### OV-TRAY-05 — Undo replacement is enabled only when it can work
Steps: with no verified Replace, open the tray menu and read the Undo entry; make a verified Replace; reopen
the menu; use Undo; reopen the menu again.

Pass: Undo is disabled when there is no verified replacement; enabled after one; single-use (disabled again
afterwards); it restores exactly the original text.
Automated evidence: undo eligibility and single-use are proven in the core/native tests recorded in
[STATUS](STATUS.md); the menu's enabled state is pending.

### OV-TRAY-06 — Models ▸ Load / Unload / Browse / Recents
Steps: use each entry; read the resulting Settings · Models state.

Pass: Load and Unload change the reported availability; Browse opens a native file picker and a chosen file
becomes the model; Recents switches to a recent path and a missing one is labelled unavailable.
Automated evidence: pending host fragment (tray → same actions as the Models page).

### OV-TRAY-07 — Update ▸ Check / Stage archive
Steps: use both entries; read the resulting About page state.

Pass: Check reports the installed version and staged-payload presence without a network call; Stage archive
opens the picker and stages/verifies the chosen archive (§13.1); a refusal is reported visibly.

### OV-TRAY-08 — Startup at login writes a preference only
Steps: toggle tray → Startup at login; check Windows' startup lists; relaunch and re-read.

Pass: the preference persists, Windows shows **no** new startup entry for V2, and the tray state matches the
stored preference after relaunch. (Cross-check OV-BOOT-05.)
Automated evidence: pending host fragment.

### OV-TRAY-09 — Quit shuts down cleanly and the app relaunches
Steps: quit from the tray; check Task Manager for leftover Stet V2 processes and any helper/backend child;
relaunch; press the hotkeys.

Pass: the app exits without leftover processes or orphaned backend children, hotkeys are released while it is
gone (another app can use them), and relaunch re-registers them and works first time.
Automated evidence: shutdown/unregister/join behaviour has automated coverage in
[STATUS](STATUS.md) and the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the physical check is
yours.
Only you can observe: Task Manager and the real hotkey ownership.

### OV-TRAY-10 — The tray does not grow its own settings
Steps: read the whole menu; compare each entry with the corresponding in-app control.

Pass: every tray entry either performs an action or navigates to a view; no tray entry stores a preference
that is invisible in Settings; toggling from the tray is reflected in the matching Settings control.
Only you can decide: whether anything in the menu is a second source of truth.

---

## 15. Carried Phase 3 physical gates (from `docs/TODO.md`)

These eight gates were written down before this push and none of them has been performed. The behaviour is
described generically in §3; run the named §3 item **under the physical condition in this table** and record
the result against the gate ID. Where the table adds a condition, that condition is the point of the gate.

| Gate (as carried) | Run item | The condition that makes it a physical gate | What to record |
|---|---|---|---|
| Ordinary browser capture, correction and one Replace | OV-REV-01 | The target is a **real browser** text field (not Notepad), on a real site page | the exact **Delivery/Clipboard line** the UI shows, the **rendered resulting text** in the browser, and whether the selection survived the round trip |
| A correction whose **model edit is visible** | OV-REV-02 | The selection must contain real problems and the model must actually change text | one concrete word/phrase that changed, and the review's rendering of that change — "it ran" is not a pass |
| F10 during loading/generation confirms no replacement | OV-REV-04 | F10 fired **while** loading and **while** generating | the document did not change; the delivery line that settles afterwards, quoted exactly |
| Explicit Copy failure safety: clipboard never left empty | OV-REV-05 | A real external clipboard holder makes the write fail | what the clipboard held afterwards, and whether the prior clipboard content survived |
| §8 Undo after a verified Replace (brief §8) | OV-REV-06 | Undo must be exercised on a **real verified Replace**, then after a refusal and after the five-minute expiry | appears / restores exact original / single-use / Copy-original fallback, each observed once |
| A failed edit does not report "The proof changed" | OV-REV-07 | An edit made invalid on purpose | the exact message you saw, and the state it left |
| Cold F9 loads and corrects in one press | OV-BOOT-04 | Cold start, nothing warmed, no window interaction first | one press produced a correction; how long it took is your observation |
| Window opens centred and fitting on the 150 %-scale display | OV-BOOT-03 | The 150 % display, cold launch | position, fit inside the work area, and that nothing needed scrolling at the minimum size |

If any of these fails, the failure is the evidence; do not retry it into a pass by changing settings that hide
the symptom.

---

## 16. Carried Phase 4 hardware-observed gates (from `docs/TODO.md`)

The automated native batch proves the production path's *verdict* under simulated fault. These are the same
conditions on real hardware, which the stand-in simulates but cannot prove. All four remain open.

### OV-P4-01 — A real lost target mid-replacement
Steps:
1. In Notepad, select a paragraph, press F9, let the correction appear.
2. Close the Notepad window (or close the document) between capture and pressing Replace.
3. Press Replace.

Pass: the app reports `refused(target_lost)` or an honest uncertain outcome, keeps the original text
available, and commits nothing to any other window; no paste lands in an unrelated application.
Automated evidence: the simulated verdict for this fault is covered by native gate G1 in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md); the real window close is not.
Only you can observe: what Windows did to the target and what the app said.

### OV-P4-02 — A real elevated or password target
Steps:
1. Open an elevated application (one running as administrator) with a text field; select text; press F9, then
   Replace.
2. Separately, open a password field and try to capture from it.
3. Check the clipboard afterwards.

Pass: the app refuses before any injection and says why (elevation/UIPI or protected field); nothing is written
to the target document and nothing is left on the clipboard from the attempt.
Automated evidence: scripted password/elevation replies are covered by native gate G2; a real elevated window
and a real password field are not.
Only you can observe: the real integrity boundary.

### OV-P4-03 — A real sidecar crash or hang mid-flight
Steps:
1. Start a correction with the native helper/sidecar in play (capture/replace path).
2. Kill the helper process (Task Manager) or suspend it during a replacement.
3. Continue, then recover.

Pass: the app reports uncertain with the original retained, does not replay the input, does not hang the UI,
and recovers on the next attempt (restart/retry as offered). No half-applied replacement is reported as
verified.
Automated evidence: crash/hang/pipe-error and the three-restart circuit breaker are covered by native gate G3;
a real process kill mid-flight is not.

### OV-P4-04 — A real CF_DIB / CF_HDROP clipboard round-trip from an external application
Steps:
1. Copy a real image in an external application (for example Paint), then use Stet; check the clipboard still
   holds your image afterwards.
2. Copy a real file list in Explorer, then use Stet; check the file list is still on the clipboard.
3. Also seed a clipboard with an unsupported/private format and try a correction.

Pass: the image/file-list clipboard survives the correction unchanged (paste it back), and an unsupported
format is refused rather than silently destroyed. Where the app cannot guarantee preservation, it says so
instead of pretending.
Automated evidence: owned fixtures round-trip real text/DIB/HDROP bytes through the helper (native gate G5);
an image/file list produced by a real external application is a separate compatibility observation.

---

## 17. Package 8 — the part only humans can do

This is not a product-surface check; it is the evaluation half that blocks any prompt/model/default claim.
Nothing is ready to run here until the evaluation lane says the frozen set and the blinded pairs exist. Read
`docs/contracts/EVALUATION-PLAN.md` and the freeze recorded in the
[P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) §Package 8 (48-case development screen, corpus
`3be6b65f…`, manifest `abdd6d33…`, runner `73f91dcd…`, **no model run, no winner, no default**).

### OV-EVAL-01 — Blind paired preference on the development screen
Steps: once the evaluation lane hands you the blinded set, read both outputs of each pair without seeing which
prompt/model produced them; choose A, B or tie; add a one-line reason where the pair is not obvious.

Pass: you completed the pairs without unblinding, and your choices plus reasons are recorded. A tie is a
legitimate answer and must be available.

### OV-EVAL-02 — Critical-case adjudication
Steps: the lane will bring you the cases it flagged as critical failures (repair, protection, protocol,
content-as-data). Decide for each whether it blocks that task/model/default.

Pass: each flagged case has an explicit decision and the affected task/model/default is blocked or excluded
accordingly. No automated judge may make this call for you.

### OV-EVAL-03 — Accept or reject any default/winner claim
Steps: read the held-out evidence report the evaluation lane presents, check its denominators, its
uncertainty analysis and whether the pairs were really independent, then decide.
Pass: you have seen held-out evidence with denominators and uncertainty, and you either accept a specific
default or accept that none is declared. Throughput, filenames and weight sizes are not evidence.
Only you can do this: it is a judgement about your product's output quality.

---

## 18. Release decisions only you can make

These are not observations; they are authorizations the brief reserves to you (brief 17, 20, 23;
plan §9). Nothing here is started.

### OV-REL-01 — Authorize cutover from V1
Steps: read the final release proposal (install/update/rollback, provenance, signing status, remaining
limitations) when the Lead presents it, then follow the documented safe order: keep V1 installed with its
profile untouched; install V2 per-user; import a profile only through the in-app read-only import after
previewing it; run both apps side by side long enough to finish this checklist, including one update and one
rollback; only then consider switching startup registration.

Pass: you explicitly authorize (or refuse) switching daily use to V2. Until you do, V1 remains the installed
product and its data is untouched.

### OV-REL-02 — Authorize V1 removal or startup-ownership transfer
Steps: read the final release proposal; check Windows' startup list, the hotkey ownership and whether the
V1 installation is still present; then state your decision explicitly.
Pass: you explicitly decide whether V1's startup entry, hotkeys and installation are changed. **V2 must never
do this automatically**; a pass here means it did not.

### OV-REL-03 — Authorize publishing and any destructive cleanup
Steps: read the release proposal's publishing and cleanup list; authorize or refuse each item separately
in writing; confirm afterwards that nothing was deleted without that authorization.
Pass: you have explicitly authorized each publish and each destructive cleanup separately. Deletion, if ever
authorized, goes to the Recycle Bin under the workspace rules — never a permanent delete.

### OV-REL-04 — Accept the release with its stated limitations
Steps: read the limitations list in About (OV-ABT-03) and the release evidence.

Pass: you accept the release with those limitations written down, or you list the ones that block it. The
currently known limitations are: an unsigned build, deferred screen-reader support, a development WebView data
path, the read-only advanced settings keys (OV-RUL-03), upsert-only templates (OV-RUL-02) and the disabled
Notes-from-prose route (OV-RUL-08) — accepting them is your call, not an engineering assumption.

---

## 19. Evidence index (automated work already done)

| Evidence | What it proves | What it does not prove |
|---|---|---|
| [STATUS](STATUS.md) | the current checkpoint, the root-gate results and the build line | any manual observation |
| [TODO](TODO.md) | the open gates and carried debt | completion |
| [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) | Packages 4–9 mechanics: native gates G1–G8, engine lifecycle/chunking, protection breadth, storage/history/diagnostics, importer, evaluation freeze, packaging mechanics | any product surface rendering, any real editor/hardware journey |
| [V1 audit + importer report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md) | the V1 key mapping verified against `c220ed6d`, the fixture corpus, and the importer's 16 tests | your real profile, through the real UI |
| [P3 journey](evidence/p3-journey-2026-10-03.md) | the Phase 3 journey build under test (Phase 3 is **not accepted** per [STATUS](STATUS.md)) and its repairs | this build's rendering, this build's physical gates |
| [P3 foundation](evidence/p3-foundation-2026-10-03.md), [engine readiness](evidence/p3-engine-readiness-budget-2026-10-03.md) | readiness states, budget policy, isolation | the new UI |
| [P2 qualification](evidence/p2-qualification-2026-10-02.md), [prerequisite audit](evidence/p2-prerequisite-audit-2026-10-02.md) | native probe scope and library qualification | anything after them |
| [tools/packaging/README.md](../tools/packaging/README.md) | the install layout, the exact build/update/rollback commands, the signing and clean-machine owner steps, and the current blocking finding | that any of it has been run on a clean machine |
| [tools/verify/README.md](../tools/verify/README.md) | the launch-and-screenshot harness (`capture-views.ps1`, `seed-data.ps1`, `launch.ps1`) and the rule that screenshots are evidence, not acceptance. **Final set delivered:** 21 images from a single executable hash, recorded in `.runtime\verify\views\manifest.json` (local working file) | interaction, focus, IME, DPI, or behaviour of any kind |
| [UI contract](../crates/stet-desktop/UI-CONTRACT.md) | the frozen seam this build must satisfy | that it was satisfied |

---

## 20. Contract rulings from UI-CONTRACT §14 that create owner checks

The seam rulings in `crates/stet-desktop/UI-CONTRACT.md` §14 resolved ambiguities between the host and
frontend lanes. Those that changed what the product is allowed to do are collected below; each creates a check
only you can make, and two of them are acceptance decisions rather than pass/fail tests (OV-RUL-02 and
OV-RUL-08). The ruling is named in each item.

### OV-RUL-01 — History text exists in the window only while detail is open (G2)
Steps: open and close a history detail with a correction on screen behind it; switch views away from History
while the detail is open; return to History.

Pass: the detail is the only place original/corrected text for a stored entry is shown; closing the detail or
leaving History removes it from the window; the list itself keeps only bounded previews; no other view
(Review, Chat, About) displays stored history text.
Automated evidence: pending host fragment (`history_open`/`history_close` and the state document's
`history.detail`) plus the storage tests that prove the records themselves.
Only you can observe: that the text is not left visible elsewhere.

### OV-RUL-02 — Templates are upsert-only this pass (G7)
Steps: create a custom template; edit its instructions; look for a delete control; try to edit a built-in
template's instructions and its name.

Pass: create and edit work and persist across a restart; built-ins cannot have their instructions edited (a
name change is the only permitted edit for them, per the ruling); **there is no delete path**, and the page
says so as a documented limitation rather than leaving its absence unexplained.
Automated evidence: pending host/frontend fragments (`template_upsert`, built-in read-only rules).
Only you can decide: whether a selectable-but-not-deletable template is acceptable for this release — it is
named here so it goes into your acceptance decision.

### OV-RUL-03 — Advanced keys render read-only and are never dropped (G5)
Steps: read the advanced areas of Settings · Models and Settings · Writing and find these values:
threads, batch, ubatch, parallel, the KV-cache types, the MTP values, the RoPE values, the history limit, the
large-selection warning threshold and the base inference sampling. Then open `config.v2.json` and confirm
your imported values are still in the document.

Pass: each value is visible in its section with a short reason, cannot be edited in this pass, and is still
present in the settings document (never silently deleted); changing anything else does not disturb them.
Automated evidence: the importer's preservation of these values is proven (see
[MIGRATION-MAP](contracts/MIGRATION-MAP.md#verified-against-v1-source-c220ed6d-2026-10-17) and the
[audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md), which records every
advanced key as imported/archived); the read-only rendering is pending the frontend fragment.
Only you can decide: whether losing the *ability to edit* these in this pass is acceptable. The values are
kept, which is the part brief 19 requires.

### OV-RUL-04 — Chat has its own model and sampling (G8)
Steps: set chat to inherit the correction model; then set a separate chat model and a chat sampling value
different from the writing sampling; relaunch and re-read both pages.

Pass: `chat_model_set` offers an explicit inherit (null) versus a chosen path; chat sampling is edited with
chat scope and does not change writing sampling; both survive a restart; Settings · Chat explains that
hardware is inherited unless overridden.
Automated evidence: pending host fragment (`chat_model_set`, `sampling_set {scope: chat}`); the import-side
separation of chat, correction and transformation sampling is proven in the
[audit report](evidence/v1-import-audit-2026-10-17/REPORT-v1-import-audit-2026-10-17.md) findings F3/F4.
Only you can observe: that a chat answer actually used the separate model (for example by loading a visibly
different model and seeing it respond).

### OV-RUL-05 — The silent binding's task is what silent mode runs (G4, G11)
Steps: on Settings · Shortcuts set the silent binding's task to each of the three built-in strengths in turn;
outside the app, press F10 on the same sentence each time; then capture a proof, change the strength or
template selection, and try to Replace without rerunning.

Pass: silent mode runs the task shown on the Shortcuts page (visible difference in the corrections); a hotkey
binding's task overrides the default selection for that invocation only; changing the selection after a
capture shows the rerun notice and Replace stays unavailable until you rerun from the captured original.
Automated evidence: pending host fragment (binding `taskId` precedence, invalidation policy).
Only you can observe: that the silent output corresponds to the task you selected — that is a quality
judgement, not a state check.

### OV-RUL-06 — Support is local: no external URL, no network (G10)
Steps: open Settings · About & Diagnostics and use the Support control; watch whether a browser, a network
request or an external document opens.

Pass: Support takes you to the Support section of About & Diagnostics inside the app; no browser window
opens, no external URL is fetched, and the text does not point at a support channel that does not exist.
Automated evidence: pending host fragment (`open_help` navigates to the About section) + the frontend
fragment; the rule is frozen in `UI-CONTRACT.md` §14 G10.
Only you can observe: that nothing left the machine when you pressed it.

### OV-RUL-07 — Spelling Only uses the review's SOL-S1 body, not V1's dictation body (G12a)
Steps: select Spelling Only; run it on a sentence that contains typos **and** filler words or hedges, for
example: "him and me was late becuase the traffic was super bad, like, really bad."; read the diff.

Pass: the typos, agreement and punctuation are fixed, and the fillers, hedges and word choice are left alone —
that is what a spelling-only strength is for; it must not clean the sentence up as if it were dictation. The
interface does not present the result as a dictation cleanup. You are judging the behaviour, not the wording of
the internal body.
Context you should not have to guess: the strength now uses the V2 initial candidate body **SOL-S1** (taken by
script from `docs/contracts/PROMPT-ENGINEERING-REVIEW.md` §SOL-S1, never hand-typed). An earlier mapping that
used V1's dictation body was corrected before release; if you tested such a build, its behaviour is not what
this item describes.
Automated evidence: the core body id/hash tests are gated and committed at `163298c` — seven ids with the
SOL-S1 spelling body — and the pinned hashes live in `crates/stet-core/tests/tasks.rs`; the body's provenance is
UI-CONTRACT §14 G12(a).
Only you can judge: whether "typos fixed, fillers untouched" is the behaviour you want from Spelling Only.

### OV-RUL-08 — Notes-from-prose is unavailable this pass: an explicit acceptance decision (G12b)
Steps: on Settings · Writing and in the Review template selector, try to choose "Notes from prose"; read the
disabled reason; then decide, and write your answer against this item.

Pass: the route is shown **disabled with a stated reason** — producing headings and bullets
requires inserting line breaks, and this pass's exact-reconstruction contract admits in-place edits only, so the
host publishes the route unavailable instead of weakening the gate or inventing a second admission mode.
Nothing falls back to another behaviour, and no note is rearranged or silently regenerated.
The decision (this item cannot pass as a test — it is an acceptance decision):
  - **(a) accept a correction-only Notes path for this release**: the Notes template edits existing notes; the
    prose-to-notes route stays disabled, documented and honest; or
  - **(b) approve a later pass that adds a generation admission mode** for tasks whose output is intentionally
    new structure. That is a contract change with its own gates, not a bug fix, and it must not be slipped in
    under "make Notes work".
Automated evidence: the route exists in the core crate and the host publishes it `available:false` with the
reason (UI-CONTRACT §14 G12(b)); the measured `"MarkerMismatch"` with the original retained is this pass's
engine evidence and will be linked from the dated report when the Lead lands it.
Only you can decide: (a) or (b), recorded as a decision — never as a passed test.

### 20.1 Coverage trace — the independent coverage audit's 21 items

Source: `.runtime/review/surface-coverage.md` §H (eval-lead, local working file — not part of a fresh
clone). Every line was merged; none was dropped. Where an audit line spans several checks it maps to several
items, and the items added during this merge are marked *new*.

| Audit item (surface) | Covered by | Note |
|---|---|---|
| 1 First run / Welcome | OV-BOOT-01 | merged as written |
| 2 Welcome does not reappear | OV-BOOT-02 | merged as written |
| 3 Settings persist across restart | OV-SET-GEN-02 | *new item* — the audit asks for one control per page, which no single item covered |
| 4 Shortcut conflict | OV-SET-KEY-02, OV-SET-KEY-05 | merged; added the real competing-owner case |
| 5 Silent-mode explanation | OV-SET-KEY-04 | merged as written |
| 6 Requested versus effective hardware | OV-SET-MOD-04 | merged as written |
| 7 Unavailable paths stay visible | OV-SET-MOD-02 | merged as written |
| 8 History consent and disable-retains | OV-HIS-01, OV-HIS-02 | split: consent text and the record/retain behaviour |
| 9 History clear drops RAM undo | OV-HIS-03 | merged as written |
| 10 History detail is read-only | OV-HIS-06, OV-RUL-01 | *new item* + the §14 G2 ruling |
| 11 Task switch invalidation | OV-REV-03, OV-RUL-05 | merged; the ruling adds the silent-binding case |
| 12 Chat Enter scope | OV-CHAT-01 | merged as written |
| 13 Chat never pastes | OV-CHAT-02 | merged as written |
| 14 Conversation versus single response | OV-CHAT-03, OV-SET-CHAT-01 | split: behaviour and the persisted control |
| 15 Diagnostics opt-in per session | OV-ABT-02, OV-RUL-03 | merged; §14 G9 keeps the switch global |
| 16 Redacted export | OV-ABT-05 | *new item* — export safety was previously folded into OV-ABT-02 |
| 17 Import a real V1 profile | OV-IMP-01 — OV-IMP-08 | merged as a section (the audit's single line needs eight steps to be checkable) |
| 18 Update check and stage | OV-UPD-01, OV-UPD-02, OV-ABT-01 | merged; added the no-network observation |
| 19 Tray completeness | OV-TRAY-01 — OV-TRAY-10 | merged as a section |
| 20 Long, Unicode and RTL text | OV-REV-09, OV-REV-11, OV-CHAT-05 | *new cross-surface item* added for the three-surface case |
| 21 Minimum-size reachability | OV-BOOT-03, OV-BOOT-06 | *new item* — the audit asks for every view, not just Review |

### 20.2 Deliberately not on this list — the agent-verifiable half

The audit names what an agent can verify and must report as automated evidence. These are **not** owner
checks, and the owner is not being asked to perform them; the lanes report them through the Lead:

| Agent-verifiable item | Where it is proven |
|---|---|
| Node-test coverage of the view and decision logic (render-model mapping, action payloads, disabled states) | `node --test "crates/stet-desktop/web/tests/*.test.mjs"` — final gate figure: 122 tests, 0 failures (Lead-reported; the 112 in earlier notes was the suite mid-flight) |
| The settings document round-trip through `stet-store` (write, atomic replace, reload, recovery) | host fragment + the store tests in the [P4–P9 report](evidence/p4-p9-backlog-2026-10-17.md) |
| Rejection of unknown action names and unknown `settings_set` paths | host fragment |
| Absence of the draft-only controls (`toggle-clean`, the prototype tab strip, sample-only affordances) | frontend fragment + verify screenshots |
| `textContent`-only rendering of model and user text (no HTML injection) | frontend fragment; OV-REV-11 only confirms what a human sees |
| Screenshot evidence of every view under the dev harness | final set: 21 images from a single executable hash in `.runtime\verify\views\manifest.json` (rendered-state evidence, not behavioural evidence) |

The owner-facing part of those claims is only the observation that the rendered product does not contradict
them; the mechanical proof belongs to the automated gates. §21 below lists only what no agent can do.

## 21. What an agent cannot verify, at all

Stated once, so nobody has to guess why these items are here:

- **What another application renders.** A browser, Notepad, Word or Electron app drawing the replaced text is
  an observation of a real document; no test asserts it.
- **Real focus, IME, keyboard layout and pointer behaviour.** Composition, dead keys, modifier ownership and
  hit-testing on your machine.
- **Hardware faults and OS security boundaries.** Elevation/UIPI, protected fields, a real process kill, real
  clipboard formats produced by other applications.
- **Displays.** DPI scaling, multi-monitor placement, the 150 % laptop, font rendering.
- **What is in the logs and the export.** Content-level privacy can only be confirmed by reading them.
- **Whether the wording is honest.** Consent text, limitation lists, disabled reasons and silent-mode
  explanations are judgement calls.
- **Output quality.** Whether a correction is good, whether a prompt/model wins, whether a critical case
  blocks a release.
- **Authorization.** Cutover, V1 removal, publishing, signing and destructive cleanup.

---

## 22. What is still missing from this document

This document is compiled as lanes hand over their manual-checklist fragments. At the time of this revision:

| Lane | Fragment received | Effect on this document |
|---|---|---|
| host (state, actions, tray, persistence) | no | §2–§14 items that depend on host behaviour are marked "pending host fragment"; their steps are written against `UI-CONTRACT.md` §3/§4 and stay valid, but the evidence column needs the lane's test names |
| frontend (shell, views) | **partly** — `web/views/*.mjs`, the shell and `web/tests/*.test.mjs` are on disk, and the node suite's final gate figure is **122 tests / 0 failures** (Lead-reported final gate; the 112 once observed was the suite mid-flight) | the lane has not handed over, so rendering-dependent items still say "pending frontend fragment" and no screenshot of the built app is cited; keyboard/focus/disabled-state evidence needs its handover to be final |
| core-tasks (task routes/bodies) | **yes** — gated and committed at `163298c` (seven task ids; the `spelling` body is SOL-S1) | §4.1 of the dated report and OV-RUL-07/OV-SET-WRI-01 cite the commit; the pinned body hashes are in `crates/stet-core/tests/tasks.rs` |
| verify (screenshots) | **yes** — final set delivered: 21 images from a single executable hash, recorded in `.runtime\verify\views\manifest.json` (local working file) | every "verify screenshot" reference now points at that set; it is rendered-state evidence only, and no item treats it as behavioural proof |
| release (installer/update) | **partly** — [tools/packaging/README.md](../tools/packaging/README.md) and its scripts landed, and §13 cites the real layout, commands, clean-machine table and signing position | OV-UPD-03/04 stay blocked on three facts only: no installer was built (Inno Setup absent), no clean-machine run exists, and nothing is signed. The earlier data-path finding is resolved — the guard prints `[ok] payload binaries embed no build-machine or development data path` |
| eval-lead (independent coverage audit) | **yes** — its 21 owner lines are merged and traced in §20.1 | §20.1 shows every audit line mapped to an item; five items were added because the audit asked for something no existing item covered |
| Lead | this revision | the build identity in §1.1 must be re-stated after the last lane lands |

Anything in this document that says "pending" is a gap in the *evidence link*, not in the check itself: the
check can still be run, and doing so is not wasted. Send results against the item IDs.

---

## 23. Recording results, and what this document does not claim

Record results as: item ID, date, build hash from §1.1, observed result, and pass/fail against the written
observation. Where an item asks for an exact string, a hash or a count, the value is the evidence.

**This document claims nothing.** No item here has been performed by an agent or by the owner. The automated
reports cited above prove the mechanics they name and nothing else. The Phase 3 physical gates, the Phase 4
hardware gates, the Package 8 judgement and the Package 9 clean-machine/signing half all remain open, and no
surface in `UI-CONTRACT.md` §8 is claimed as product-accepted until you have run its items.
