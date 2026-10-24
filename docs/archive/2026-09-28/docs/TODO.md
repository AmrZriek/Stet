# Task ledger — one active package

**Last reconciled:** 2026-09-27. Task IDs are stable; update the checkbox and attach evidence rather than rewriting history. `[blocked]` is not `[done]`. Details, file scopes and exact acceptance references: [implementation plan](IMPLEMENTATION-PLAN.md) and the [approved plan](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md). Current package is **1 (P0 UI/hotkey fixture)**; package 2+ is gated.

## Next decision / investigation

- [x] **P0-01 [owner decision recorded 2026-09-27]:** Owner chose **“Keep Stet v2”** when presented the original `Stet/std v2/` allowlist versus actual `Stet v2/` source. Source stays `Stet v2/spikes/p0-ui-hotkey/`; checkpoint stays `Stet v2/docs/`. `Stet/std v2/` remains binding for product decisions, file-kind restrictions and gates; no files were moved or deleted. [DECISIONS](DECISIONS.md) records the amendment.
- [ ] **P0-02 [compiled; physical check pending]:** Rebuilt source opens a floating popup for an inline changed-word click and removed the `Change #` row; 26 Rust tests pass, initial window screenshot confirms the row is gone. Owner or reliable non-agent operator must now click the changed word and verify correct action, click/double-click/drag text selection while popup opens/closes, click outside without a wrong action, and test right-click/Shift+F10. **Acceptance:** changed text remains selectable and actions target the chosen change, without ghost popup or unintended restore; compare the [draft](../../Stet/rewrite/design/ui-draft-proof-workbench.html#L74-L80) and [brief §19](../../Stet/std%20v2/DECISION-BRIEF.md#L31). Synthetic input failed its in-app control in the coordinator session, so that run proves only the initial visual state, not clicks.
- [ ] **P0-03 [source layout changed; live result pending]:** Rebuilt popup is no longer inside the short preview's widget tree; verify all four menu actions and edit controls visibly fit on each physical display. Owner chose **context-dependent wheel routing**: scroll review text under the pointer, or popup actions when the pointer is over the open popup. The text editor captures wheel events, the popup has its own scrollable, and the page has no outer scroll; the previous small-fixture injected-wheel run did not establish large-mode behavior. **Acceptance:** owner can scroll the intended surface under pointer, select text, reach all popup actions, navigate 100k, and preserve edit focus on 100/150/200% setups; no fake outer-scroll wrapper.
- [ ] **P0-04 [independent diagnosis]:** Investigate owner-observed mixed-DPI first-drag stall and scale flicker. Keep separate measurement of title-bar Maximize overflow; owner declined waiver/unsafe hook. **Evidence:** uninterrupted physical drag both ways, stable final scaling and visible controls after actual user Maximize; if iced cannot meet this through supported API, record a failed criterion and prove a selectable diff in any fallback before switching. No agent-initiated OS display setting changes.

## Owner physical checks; not substitutable with previous screenshots

- [ ] **P0-05 [owner]:** In the actual Windows taskbar/notification overflow, inspect real icon, choose Show (restores/focuses window) and Quit (exits only fixture). Record actual outcomes.
- [ ] **P0-06 [owner]:** In edit popover, compose Arabic using actual IME/candidate UI, mix English and a multi-codepoint grapheme, edit/save/reopen/cancel; report selection/caret/corrected text. Do not use a real external document.
- [ ] **P0-07 [owner]:** If comfortable, set a display to actual Windows **200% OS scale**, verify window, inline selection, popover, scrolling and controls, then restore previous scale. Agents must not change system settings without explicit approval.
- [ ] **P0-08 [owner or safe desktop operator]:** With a disposable second application, press Escape while fixture popover has focus; fixture closes its popover and the other app remains unchanged. Record foreground focus and effect. Previous subagent attempt ended in provider 429, not a pass.
- [ ] **P0-09 [conditional]:** If delayed `x` display reappears during editing, record exact input timing, frame/focus and investigate root cause. Previous controlled F9/`q` pass does not explain historical anomaly.

## P0 acceptance checkpoint

- [ ] **P0-10 [blocked by P0-01..08 and any observed P0-09 defect]:** After repairs, run `cargo fmt --all -- --check`, `cargo check --locked`, `cargo test --locked`, `cargo build --locked` at the authorized spike root and inspect the rebuilt executable on Windows. Record results and real screenshots for click, scroll, edit, tray, IME, 100k, 100/150/200% DPI, multi-monitor drag/Maximize, cross-app Escape and hotkey responsiveness. One controlled screenshot or compile-only pass cannot accept P0.
- [ ] **P0-11 [blocked by P0-10]:** Lead reviews all required evidence against `std v2/HANDOFF.md:44` and `IMPLEMENTATION-PLAN.md:12`; record explicit accepted/unaccepted verdict and any framework decision in [STATUS](STATUS.md) and [DECISIONS](DECISIONS.md). Default remains **UNACCEPTED**.

## Ordered later packages — no early execution

- [ ] **P2 [blocked by accepted P0-11]:** Lead issues a fresh exact disposable native-probe allowlist; follow approved plan row 2. No real user document, unmanaged clipboard experiment or production integration.
- [ ] **P3 [blocked by accepted P2]:** Safe Full Correction vertical slice with observed end-to-end recovery and at-most-once commit.
- [ ] **P4 [blocked by P3 contracts]:** Native transaction/platform integration and failure-path tests.
- [ ] **P5 [blocked by stable slice]:** Owned backend, engine/model readiness, exact protection and context budget.
- [ ] **P6 [blocked by stable transaction]:** Product UI, settings, chat, history and data using draft visual reference and binding functional inventory.
- [ ] **P7 [blocked by V2 schema]:** Read-only V1 import, interrupted/corrupt recovery, rollback rehearsal; V1 unchanged.
- [ ] **P8 [blocked by working integration]:** Frozen prompt/model comparison; no unmeasured winner.
- [ ] **P9 [blocked by earlier gates]:** Packaging and verified update/rollback, provenance and platform evidence; proposed cutover needs separate authorization.

## Documentation maintenance on every task

- [ ] Before starting: read [HANDOFF](HANDOFF.md), this task row, its authoritative spec section and the current source; identify exact file allowlist and whether user authorization is needed.
- [ ] After a meaningful work session: append a dated fact/evidence entry to [STATUS](STATUS.md), change only proved checkboxes here, add any actual choice to [DECISIONS](DECISIONS.md), adjust plan only if a recorded decision changes it, and set one exact next action in [HANDOFF](HANDOFF.md). Preserve failed checks and paths. No claim of P0 acceptance until P0-11.
