# Stet V2 implementation plan — continuation ledger

> **For agents:** Execute only the next unblocked task. This ledger does not replace the approved [DECISION-BRIEF](../../Stet/std%20v2/DECISION-BRIEF.md), [IMPLEMENTATION-PLAN](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md), [HANDOFF](../../Stet/std%20v2/HANDOFF.md), or their source allowlists. Check [TODO](TODO.md) for current completion and [STATUS](STATUS.md) for evidence. Use bounded workers for independent slices; the lead owns integration, safety and acceptance.

**Goal:** Deliver the approved standalone Rust rewrite without touching V1, bypassing an empirical gate, silently changing the design, or losing session history.

**Architecture:** Isolated iced UI/hotkey fixture first, disposable native probe second, then a safe Full Correction vertical slice. Shared application policy and native adapter boundaries are developed only as their gates permit. The Rust fixture is *not* a product skeleton or a native input probe.

**Stack currently exercised:** Rust 1.98.1; iced 0.14.0; tray-icon 0.25.1; unicode-segmentation 1.12.0; windows-sys 0.61.2; standalone pinned Cargo workspace at `D:/Projects/Software/Stet v2/spikes/p0-ui-hotkey/`. Verify actual pinned manifest/lock before changing dependencies. Newer releases are not implicitly qualified.

## Global constraints

- The owner explicitly chose `D:/Projects/Software/Stet v2/` as the implementation root on 2026-09-27; the `std v2/HANDOFF.md:17-30` package-1 **file kinds and safety boundaries** remain binding, with source/checkpoint paths interpreted under the sibling implementation root. See [DECISIONS](DECISIONS.md). Preserve both trees and all untracked user data; no file move, deletion or unapproved outside-workspace edit.
- P0 UI: fixed in-memory fixture, no system clipboard or real selection, model, config, user documents or V1 changes; in-memory Copy is not OS clipboard proof.
- P0 acceptance requires actual desktop evidence for clickable and selectable inline diff, edit, keyboard/right-click actions, graphemes/RTL/IME, 100k, 100/150/200% DPI and multiple monitors, real tray, hotkey responsiveness. No painted selection, fake app, mock-only pass or fabricated hardware result.
- Preserve the owner's explicit **do not waive Maximize** choice. Do not disable Maximize to hide the defect. Do not add an unsafe Win32 subclass/window-procedure hook or change OS scaling as an unreviewed quick fix.
- Production/native probe starts only after a reviewed, accepted UI P0. Do not create a production scaffold just to signal progress. Separately authorize release, deployment, cutover and destructive actions.

## Package 1 — current, not accepted

### P0-A. Implementation-root reconciliation — completed 2026-09-27

The owner selected **“Keep Stet v2”** when shown the approved `Stet/std v2/` path versus the only built `Stet v2/` fixture. Continue at `D:/Projects/Software/Stet v2/spikes/p0-ui-hotkey/` and maintain this `docs/` checkpoint; `Stet/std v2/` remains binding planning authority. The `std v2` empty spike skeleton is not an active copy. No files were moved or deleted, and this decision does not waive P0, authorize native input/clipboard work or alter V1. [DECISIONS](DECISIONS.md) is the evidence of the amendment.

### P0-B. Fix the inline change and popup interaction, after P0-A

**Current files likely touched:** `spikes/p0-ui-hotkey/src/main.rs` and its focused existing tests, fixture [README](../spikes/p0-ui-hotkey/README.md), [desktop evidence](../spikes/p0-ui-hotkey/evidence/); adjust paths if the owner approves relocation. No new dependency or visual redesign. [HTML draft](../../Stet/rewrite/design/ui-draft-proof-workbench.html#L74-L80), [current UI](../spikes/p0-ui-hotkey/src/main.rs#L209-L245) and [binding brief §19](../../Stet/std%20v2/DECISION-BRIEF.md#L31) are the comparison points.

1. Diagnose click-versus-drag-selection and editor cursor action order. Prove the reported wheel behavior with focused event evidence; do not guess which nested widget consumes it. Preserve existing `Change` identity on right click and keyboard navigation.
2. Prove a failing *consumer-visible* inline click/menu case before editing. Implement the smallest root-cause change so click on the displayed changed span opens the correct change's menu, selection/copy remains usable, and an unrelated word does not open a ghost menu. Remove the redundant bottom `Change #` row only after inline action reachability is established.
3. Diagnose popup dimensions/parent bounds and wheel routing separately, then use a layout that keeps all actions reachable without trapping preview scrolling. Exercise short, 100k, narrow/secondary-display viewports, pointer and keyboard; prove edit focus and Escape do not leak to another app.
4. **Acceptance:** user can activate a change inline, read/select/scroll review text under pointer, view or intentionally scroll *all* menu items, edit only the selected replacement, dismiss safely, and reach full-document actions. Compare one actual desktop capture to the HTML's interaction structure; do not claim pixel-level visual parity in P0.
5. **Checks after source mutation:** from the chosen spike root run `cargo fmt --all -- --check`, `cargo check --locked`, `cargo test --locked`, `cargo build --locked`, then launch the exact rebuilt binary and observe click, wheel, menu, edit and 100k. Document commands, counts, screenshots and failures; tests alone do not prove UI.

### P0-C. Diagnose the mixed-DPI boundary, after P0-A; independent of P0-B investigation

**Files likely touched:** only spike `src/main.rs`, relevant spike tests/evidence/README if a root cause is confirmed; no OS settings or native platform hook by default.

1. Treat the owner's report as fact: first drag sticks halfway with scale flicker; release/re-drag succeeds. Differentiate window geometry transitions from content repaint/scale-change notifications using narrowly scoped event/rectangle/DPI evidence without interfering with user windows. Keep Maximize overflow as a separate already observed failure.
2. Read the pinned iced/winit implementation path before claiming upstream causality. A related external issue is not proof of the same defect or a fix. Test one falsifiable hypothesis at a time; after three unverified hypotheses stop and record what additional OS/runtime evidence is needed.
3. **Acceptance:** uninterrupted drag between the existing screens, stable DPI/scale per destination, no control clipping after normal move or user Maximize, and usable popover on each display. If iced cannot meet this criterion through a maintainable supported API, record a failed criterion and assess a replacement framework against **selectable colored inline text**, not styling alone. Do not quietly waive the gate.
4. **Checks:** focused Rust checks above if source changes, followed by **user-like physical drag and title-bar maximize/restore**, rectangle+DPI observations, and screenshots; do not manipulate OS scaling.

### P0-D. Finish physical gates and review acceptance

Owner offers to check the real tray Show/Quit, IME composition/Arabic+graphemes, 200% OS display scale (owner changes/restores settings only if comfortable), and Escape isolation with another disposable application. Capture distinct observed results; do not turn an unanswered check into a pass. The prior 100k and 150% evidence remains valid only for the exact recorded revision/path. Review every [STATUS](STATUS.md#open-empirical-gates) item before marking P0 accepted. If any criterion fails, repair/document and repeat its focused check; do not start package 2.

## Packages 2–9 — locked sequence and acceptance source

| Package | Begin only when | Scope and proof to read before implementation |
|---|---|---|
| 2 P0 native probe | UI P0 accepted and separate probe allowlist issued | [Plan row 2](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L13), [HANDOFF:46–50](../../Stet/std%20v2/HANDOFF.md#L46-L50): deliberately disposable documents; capture, permissions, identity, clipboard preservation, focus races and refusal paths. No product code and no extension of the UI-spike allowlist. |
| 3 safe Full Correction slice | Both P0 proofs accepted | [Plan row 3](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L14): capture → protect → owned local backend → unprotect → inline review → one verified commit or explicit recovery. |
| 4 native transaction integration | Package 3 contracts usable | [Plan row 4](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L15): typed outcomes, at-most-once delivery, guarded focus/clipboard, platform thread/process owners. |
| 5 engine/protection | Stable slice | [Plan row 5](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L16): lifecycle, readiness/template probes, exact protected-marker restoration, context budget. |
| 6 product UI/data | Stable transaction interfaces | [Plan row 6](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L17): visual workbench, settings, templates, chat, history, shortcuts, storage. Only here build full product surfaces; respect visual draft and brief where they agree. |
| 7 migration/rollback | V2 schema and isolated profiles ready | [Plan row 7](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L18): read-only V1 import; interrupted/corrupt/idempotent/downgrade rehearsals; preserve V1 data. |
| 8 evaluation | End-to-end integration smoke works | [Plan row 8](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L19): frozen prompts/models/corpus hashes, independent cases, no unmeasured winner. |
| 9 packaging/cutover proposal | All previous gates pass | [Plan row 9](../../Stet/std%20v2/IMPLEMENTATION-PLAN.md#L20): installer/update rollback, provenance, clean-install, platform gates; no automatic release/cutover or deletion. |

For **each** later package, reread its full authoritative row, issue a fresh exact file allowlist and acceptance checklist, run its focused tests and actual end-to-end scenario, have the lead review evidence, then update this folder. A row here is not a substitute for the canonical detailed acceptance contract.
