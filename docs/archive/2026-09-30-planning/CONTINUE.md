# Continue the Stet V2 rewrite

Give this file to OMP when your weekly limit resets. Read it, then read the files it names.
Do not restart planning, re-derive the architecture, or reopen settled decisions.

## The goal

Execute `docs/GOAL.md`: carry the approved Stet V2 rewrite through all nine ordered packages
to a **verified Windows release candidate** plus a concrete release/cutover proposal. Packages
3–9 (correction slice, native integration, engine/model lifecycle, product surfaces, migration,
evaluation, packaging) have not started. Publishing/cutover still needs explicit owner
authorization; Mac release is a separate hardware gate.

## Where the real state lives

| File | Purpose |
|---|---|
| `docs/GOAL.md` | The objective, owner-involvement rules and the required pause-report format |
| `docs/HANDOFF.md` | §"Exact next action" is the authoritative current step |
| `docs/STATUS.md` | Current package state and evidence pointers |
| `docs/TODO.md` | Ordered package rows P2–P9 |
| `docs/P2-SCOPE.md` | The active package contract, scenario matrix, §6a paste amendment |
| `docs/evidence/p2-live-run-2026-09-29.md` | Full Package 2 run report with every activation id |
| `docs/DECISIONS.md` | Owner decisions; two 2026-09-29 entries matter (below) |

## Cautious review, 2026-09-30

The requested review is complete. Ponytail and Addy Osmani's code-simplification guidance were used conservatively: bounded defect fixes, shared clipboard-settlement reporting and equivalent UI branch consolidation, with no dependency changes or later-package implementation. Current checks: 189 native workspace tests, 26 UI tests, both builds, formatting and Clippy. Runtime proof exercised listener Busy/cancellation/stale-selection refusals, real broker restarts, capture-only native fixtures, actual UI hotkey ownership and the rendered UI surface. No clipboard content or owner document was changed.

Read [the current review in STATUS](docs/STATUS.md#cautious-code-review-2026-09-30) before another live clipboard package. Delayed clipboard providers can still block the snapshot STA; restore failures, receipt attribution, UIA range/document evidence and the validation-to-injection gap remain correctness blockers. The reviewed binary has not received new live owner acceptance. P0/B1/B2 acceptance remains historical; B3–B8/A9 and the mixed-DPI/native manual gates remain open. This review did not advance the rewrite.

## Where the work stopped on 2026-09-29 (historical)

Package 0 is closed. P0 (UI/hotkey proof) is **closed by owner acceptance 2026-09-29** with
recorded residuals. The mixed-DPI drag defect stays open at the V2 window-shell gate and is
tracked in `docs/TODO.md`; it is not a Package 2 blocker.

**Package 2 (disposable native capture/clipboard/target probe) is in flight:**

- Host suite **136/136**; `cargo fmt --check` and host clippy clean; workspace builds offline.
- Fresh full fixture matrix **22/23**; only A9 is unverified (`focus_lost-restore-succeeded`)
  because this desktop's foreground lock blocks the fixture's restore.
- Host change this session: `PasteSession::finish` and the receipt/quiet wait now run
  **before** UIA read-back (`host/src/listen.rs`, `host/src/clip.rs`). Edge originally read the
  document 31 ms after the chord and reported `readback_mismatch`; the after-read now happens
  after the clipboard receipt, which is what made B2 verifiable.
- **B1 Notepad: passed.** `p2-1790703838-listen/act-{1..4}`, four `verified/pass`.
- **B2 Edge: passed on both controls.** `p2-1790705369-listen/act-1` (textarea `155..211`) and
  `p2-1790706808-listen/act-1` (contenteditable `125..193`), both `verified/pass` with 4/4 paste
  events, clipboard receipt, restore and an exact uppercase UIA after-read SHA.
- **Open:** B3 Electron, B4 IME composition, B5 elevated `refused(elevated)`, B6 new user copy
  during a transaction, B7 held modifiers, B8 focus loss, and A9 with an external foreground lock.

## Historical next manual package: B3, Electron

These commands describe the prior next manual package, not a passed gate. Resolve the current review blockers before more live acceptance. Runtime/PID claims from the earlier checkpoint are historical: inspect current process state, do not reuse old PIDs, and never start a second listener while another owns F9.

1. `cd "D:\Projects\Software\Stet v2\spikes\p0-native\fixtures\electron"` then `npm start`
   (it prints `fixture-ready`).
2. From the repository root, run
   `.\spikes\p0-native\target\browser-check\debug\stet-p0-native.exe listen --live --evidence-dir spikes\p0-native\evidence`
   and confirm the first line says `capture active: F9`.
3. Owner selects `line three stays put` inside the upper `<textarea>`, presses F9 once; then
   selects `Second paragraph` inside the `contenteditable`, presses F9 once; reports both `act-N` lines.
4. Record the evidence, then continue with B4–B8 and A9, then record Package 2 acceptance and scope Package 3.

If `target/browser-check/debug` is missing, rebuild it:
`cargo build --offline --locked --target-dir target/browser-check -p stet-p0-native-host -p stet-p0-native-uia -p stet-p0-native-target`
from `spikes/p0-native`. Plain `target/debug` may be locked by a running listener.

## Operational rules learned the hard way

- **One listener at a time.** A second `listen` cannot take F9/Shift+F9/F10 and silently falls
  back to `Ctrl+Alt+F8`, which produced confusing evidence. Never start one while another runs.
- **Do not copy from a Chromium app into the clipboard right before F9.** Edge leaves unduplicable
  private formats (49161 `DataObject`, 49785 `Chromium internal source RFH token`), and the probe
  correctly refuses to overwrite them. This is §7 policy and must not be relaxed.
- The owner **explicitly authorized replacing/clearing the clipboard** for these disposable tests
  (2026-09-29). The lead set disposable plain text and confirmed formats 13,16,1,7. Keep the
  snapshot/restore policy itself unchanged.
- **AI-driven GUI selection is not available for acceptance.** Two throwaway dry-run drivers under
  `spikes/p0-native/evidence/automation/` (git-ignored) refused before sending any key because
  UIA could not resolve the exact control by automation id. A generic Edit fallback could target a
  browser address field, so it was rejected. Owner physical selection supplies the proof.
- The probe transform is `text.to_ascii_uppercase()` — a deterministic stand-in for the correction
  engine, not the engine itself.
- `fixtures/electron/index.html` was fixed this session: its test text had been a `<textarea
  placeholder>`, which is not selectable. It is now real textarea content.
- Throwaway scripts in `spikes/p0-native/evidence/automation/` are still on disk. They are
  git-ignored; delete only with owner approval, using the Recycle Bin protocol in
  `~/.omp/agent/AGENTS.md`.

## Standing rules from the owner

- **No permanent deletion.** Move to the Windows Recycle Bin with the approved PowerShell snippet.
- Ask before destructive, system/config, or non-workspace changes. Never weaken a safety gate to
  keep moving.
- **Never silently clear the owner's clipboard**; ask first, even though this session authorized it
  for disposable tests.
- Gemini subagents are good for bounded labor with explicit file scope and acceptance; diagnosis
  and design stay with the lead. Codex CLI works read-only via
  `codex exec -m gpt-6-luna -c model_reasoning_effort=medium --sandbox read-only --ephemeral`.
- The **token-by-token red/green review UI** is a later product requirement (Package 6) and is
  independent of the native one-paste transaction. Do not let it influence probe work. Recorded
  in `docs/DECISIONS.md` under "Owner clarification: streamed review and disposable computer
  interaction, 2026-09-29".

## The pause-report format the owner expects

**Reached** (outcome + evidence, current gate) · **Need from you** (exact artifact, numbered
actions, what to report) · **Why you** (capability limit or evidence that more agent work would
waste effort) · **Prepared** (files/build/checks already done) · **Resume** (next action, original
goal preserved). Record the same blocker in `docs/STATUS.md` and `docs/HANDOFF.md`. An unanswered
request is not approval or a pass.
