# Package 6 product surfaces — Implementation Plan

> **Superseded in part, 2026-10-24:** the V1 importer (`stet-import`), its actions and its surfaces
> were removed; Stet ships no import or migration path. Importer steps and constraints below are
> kept as the record of that build only. See `docs/contracts/MIGRATION-MAP.md` and the contract §3–§6.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the Package 3 single-screen host into the approved Package 6 product — six settings destinations, History, Chat, Welcome, tray, settings persisted through `stet-store`, task routes in `stet-core` — and leave only a documented manual-verification list for the owner.

**Architecture:** Two disjoint lanes over one frozen seam: `crates/stet-desktop/web/**` renders `inspect` state and dispatches `action` names (contract §3–§4); `crates/stet-desktop/src/**` owns all state, persistence, tray, engines and native authority. A third lane adds the missing task routes/bodies in `stet-core`; a fourth runs the built app and captures screenshot evidence; a fifth produces the installer/update script. One Lead integrates, gates and commits.

**Tech Stack:** Rust 2024, Tauri 2.11.5 (tray-icon feature enabled), the existing no-framework web frontend (HTML/CSS/ES modules, Node 22 for logic tests), `stet-store`/`stet-import`/`stet-update` as already built, `stet-core` task bodies.

**Spec:** `crates/stet-desktop/UI-CONTRACT.md` (frozen names/state/actions) plus `docs/contracts/DECISION-BRIEF.md` decisions 12–23, `docs/contracts/MIGRATION-MAP.md` §"Surface coverage outside config keys", and `docs/IMPLEMENTATION-PLAN.md` §6. Visual direction: `docs/design/ui-draft-proof-workbench.html` (+ its JS and the four screenshots beside it) — appearance only; behaviour comes from the contract and the brief.

## Global Constraints

- Only `inspect` state and `action` names cross the seam; the frontend never reads files, never calls native APIs, never computes a delivery verdict.
- Existing behaviour is not weakened: one correction transaction, one active proof, serialized commit/undo, streaming text never copyable/replaceable, actions require a complete correction, no native edit authority for Chat/History.
- Typed state honesty: requested vs effective vs unsupported is displayed, never flattened; unavailable paths/backends stay visible with a reason.
- History is off for fresh profiles, consent-gated, cap 200, disable-retains, clear also drops RAM undo, imported/legacy entries carry no undo authority.
- Diagnostics off every launch, per-session opt-in, 3 × 2 MiB rotation, redacted preview/export, no text unless opted in.
- Importer and updater are consumed through their existing public APIs; V1 stays read-only; no network fetch anywhere in this pass.
- No new external dependency without the Lead's approval; the desktop crate manifest already has the tray feature and path deps to store/import/update.
- Every lane ends with `cargo fmt -p <crate> -- --check`, `cargo clippy -p <crate> --all-targets --locked -- -D warnings` and `cargo test -p <crate> --locked`; the Lead runs workspace gates.
- Documentation is part of done: 8-part handover to the Lead plus a **manual-checklist fragment** (surface, exact steps, expected observation) for the owner document.

## Review Focus

1. **State that silently lies** — a control that shows "effective" when the backend never applied it, or a delivery that claims verified without a receipt. Owners cannot debug this.
2. **Consent boundaries** — history enabling, diagnostics enabling, importing a real V1 tree. Any path that writes user text without the explicit choice is a critical finding.
3. **Task/strength/template invalidation** — changing a task after a capture must rerun from the captured original and drop commit intent; a stale proof must never replace.
4. **Chat escaping its authority** — any path where a chat reply reaches the clipboard or the target document without an explicit user Copy/Replace.
5. **Long/Unicode/RTL content in the new views** — history previews, protected terms, additional instructions, chat messages. Truncation must not split a scalar; no HTML injection from model text.

---

### Task 1: Core task routes and bodies

**Lane:** core-tasks · **Card:** P6-core

**Files:**
- Modify: `crates/stet-core/src/correction.rs` (task enum/routes), `crates/stet-core/prompts/*`
- Test: `crates/stet-core/tests/tasks.rs` (new)

**Interfaces:**
- Produces: stable task ids `spelling`, `full`, `rewrite`, `dictation`, `notes_prose`, `notes_existing`, `professional` with exact bodies + wrappers; a `Task` lookup by id; template→task mapping used by the host.

- [ ] **Step 1:** Write failing tests: each id resolves; every body is non-empty and byte-stable (hash); existing four bodies unchanged; unknown id is a typed error.
- [ ] **Step 2:** Run them; confirm failure.
- [ ] **Step 3:** Add the three missing bodies/routes (Notes from prose, Edit existing notes, Professional Tone) and the lookup; do not touch `full`/`rewrite`/`dictation` bytes.
- [ ] **Step 4:** Run tests + scoped fmt/clippy; report hashes of every body for the frozen eval manifest.
- [ ] **Step 5:** Handover with manual-checklist fragments (task selector correctness is owner-observable through output quality only).

### Task 2: Host state, persistence and the action surface

**Lane:** host · **Card:** P6-host

**Files:**
- Modify: `crates/stet-desktop/src/main.rs` (compose, keep under control — extract modules)
- Create: `src/settings_store.rs`, `src/state.rs`, `src/tray.rs`, `src/chat.rs`, `src/history_ui.rs`, `src/import_ui.rs`, `src/update_ui.rs`, `src/models.rs`
- Test: `crates/stet-desktop/tests/*.rs` (new; pure state/decision tests, no window)

**Interfaces:**
- Consumes: contract §3/`§4; `stet-store` (`Store`, `DocumentSpec`, `History`, `ContentDiagnostics`); `stet-import` public API; `stet-update` staging/verify API; core task ids from Task 1.
- Produces: `inspect` payload of contract §3 and every action in §4; `stet://navigate`/`stet://notice` events; tray menu; settings document at the contract's paths with one-time dev migration from `settings.json`.

- [ ] **Step 1:** Write failing tests for: settings document round-trip through `stet-store`; `settings_set` path validation; shortcut conflict is reported and not applied; history enable/clear semantics; import preview writes nothing and import run reports counts; chat never calls a native injection path (compile-level proof via a narrow adapter trait + a test double).
- [ ] **Step 2:** Implement the modules behind those tests; wire `inspect` and `action`; keep the existing review/undo/replace code paths byte-behaviour-identical.
- [ ] **Step 3:** Tray: build from contract §7, navigate via event, Correct runs the same capture path, Undo only when eligible, Quit.
- [ ] **Step 4:** Run scoped tests + fmt + clippy; build release; report any lock/manifest need to the Lead before adding.
- [ ] **Step 5:** Handover with manual-checklist fragments per surface (model states, tray, conflicts, import, update, history, diagnostics).

### Task 3: Frontend shell and all views

**Lane:** frontend · **Card:** P6-ui

**Files:**
- Modify: `crates/stet-desktop/web/index.html`, `web/style.css`, `web/app.js` (split)
- Create: `web/views/*.js` (pure render/decision modules), `web/tests/*.test.mjs`, `web/dev.html` + `web/dev-mock.js` (browser-only iteration harness, not referenced by the app)
- Reference (read-only): `docs/design/ui-draft-proof-workbench.html`, its JS, and the four `docs/design/*.png` screenshots.

**Interfaces:**
- Consumes: contract §3 state, §4 actions, §6 events.
- Produces: nav (Review, History, Settings, Chat, About, Welcome), all six settings sub-views, history list/detail, chat surface, about/diagnostics/import/update panels; keyboard/accessible controls; no draft-only controls (no clean-view toggle, no duplicate ledger, no prototype tab strip).

- [ ] **Step 1:** Write failing Node tests for the pure view modules: state→render-model mapping, action payload shapes, disabled-state rules (busy/ineligible/streaming), shortcut conflict display, history empty/off/uncapped states, chat composer focus rule.
- [ ] **Step 2:** Build the shell + Review view from the existing markup, keeping every current id the polling code uses or updating both sides together with the host lane (message before renaming an id the host emits).
- [ ] **Step 3:** Build Settings (six pages), History, Chat, About, Welcome, tray-independent notices; match the design screenshots for layout without inventing behaviour.
- [ ] **Step 4:** Run `node --test web/tests`, verify with `web/dev.html` mock; report screenshots to the Lead/verify lane.
- [ ] **Step 5:** Handover with a manual-checklist fragment per view (focus order, keyboard, empty/error/long-text states).

### Task 4: Verification harness and screenshot evidence

**Lane:** verify · **Card:** P6-verify

**Files:** `tools/verify/launch.ps1`, `tools/verify/screenshot.ps1`, `tools/verify/README.md`, output under `.runtime/verify/**

**Interfaces:** builds the release desktop binary, launches it with the dev data root, captures the window bitmap, closes it; returns paths + a pass/fail table per view.

- [ ] **Step 1:** Capture the current (pre-change) app window as a baseline.
- [ ] **Step 2:** After the host/frontend lanes report ready, relaunch and capture every view; inspect each screenshot and report what renders.
- [ ] **Step 3:** Re-freeze the eval corpus only if Task 1 changed routes: update manifest route list, re-pin, run the runner's verify mode, report hashes to the Lead (do not edit the frozen case files).
- [ ] **Step 4:** Handover: screenshot inventory, what is visually verified vs owner-only, and manual-checklist fragments.

### Task 5: Installer script and update staging steps

**Lane:** release · **Card:** P6-release

**Files:** `tools/packaging/build-installer.ps1`, `tools/packaging/stet-v2.iss`, `tools/packaging/README.md`

- [ ] **Step 1:** Produce an Inno Setup script for the per-user install layout (`%LOCALAPPDATA%\Programs\StetV2\versions\<v>\`) and a build script that reports clearly when `ISCC.exe` is absent — never pretends to have built an installer.
- [ ] **Step 2:** Document the signed/unsigned status honestly and the exact owner steps for clean-machine install/update/rollback and signing.
- [ ] **Step 3:** Handover with the owner-step checklist.

### Task 6: Manual verification document

**Lane:** Lead · **Card:** P6-docs

- [ ] **Step 1:** Compile every lane's manual-checklist fragment into `docs/OWNER-VERIFICATION.md`, grouped by surface, each item with exact steps + expected observation + which evidence already exists.
- [ ] **Step 2:** Update `docs/TODO.md` §"Owner testing" to point at it, `docs/STATUS.md` checkpoint, `docs/DOCUMENT-MAP.md`, and the dated evidence report.
- [ ] **Step 3:** Run the full root gates and commit task-scoped.
