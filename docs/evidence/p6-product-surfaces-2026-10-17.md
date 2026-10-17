# Package 6 product surfaces — execution report, 2026-10-17

What this file is: the dated record of the Package 6 product-surfaces push. It owns the **measured gaps**, the
**per-card changes**, the **defects before/after**, the **commands actually run**, and the **non-claims**. It
does not own anything else; where a fact lives elsewhere this report links to it and does not restate it.

Authoritative homes (do not maintain a second copy of any of these):

| Fact | Authoritative home |
|---|---|
| Current status, checkpoint, gate results, build line | [STATUS](../STATUS.md) |
| Open tasks, gates and carried debt | [TODO](../TODO.md) |
| Every remaining owner check (steps, expected observation, evidence) | [OWNER-VERIFICATION](../OWNER-VERIFICATION.md) |
| Seam: inspect keys, action names, surfaces, rulings G1–G17, STET_VERIFY hook | [UI-CONTRACT](../../crates/stet-desktop/UI-CONTRACT.md) §3/§4/§8/**§14**/§15 |
| Package 6 scope and exit intent | [IMPLEMENTATION-PLAN](../IMPLEMENTATION-PLAN.md) §6 |
| Decisions of record and supersession | [DECISIONS](../DECISIONS.md) |
| File navigation | [DOCUMENT-MAP](../DOCUMENT-MAP.md) |

**Status of this report: DRAFT.** Only the core slice is committed (`163298c`); the desktop crate did not
compile at the time of writing (transient, §8); no owner gate is claimed anywhere in it. A number is only
trustworthy in this file if it carries one of these tags:

| Tag | Meaning |
|---|---|
| **[re-run]** | I executed the command myself at the time quoted; output quoted |
| **[handover]** | reported by the lane in its handover, relayed by the Lead; not re-executed by me |
| **[file]** / **[manifest]** | read from a file or generated manifest on disk |
| **PENDING** | not delivered, or not currently true |

## 1. What the push set out to do

Package 6's deliverable is the product a person can use: three strengths, the four template routes, the
General/Shortcuts/Writing/Models/Chat/About surfaces, History, Chat, Welcome, a tray, settings persisted through
`stet-store` and task routes in `stet-core` — and, at the end, only a manual-verification list for the owner.
The previous push closed storage/import/updater/engine mechanics and the owner opened the app to find "nothing
looked different"; this push exists to make that false. Scope and exit intent:
[IMPLEMENTATION-PLAN §6](../IMPLEMENTATION-PLAN.md); work split:
[the plan](../superpowers/plans/2026-10-17-package-6-product-surfaces.md).

Two lanes editing one seam would invent different names for the same thing, so the Lead froze
[UI-CONTRACT](../../crates/stet-desktop/UI-CONTRACT.md) first: one window with in-page views, one `inspect`
state document, one `action` vocabulary, two events, a tray model, a per-surface inventory, the draft-only
controls that must not ship, and the ownership matrix. The rulings that resolved ambiguity are §14 G1–G17 and the
harness hook is §15; this report points at them and does not copy them.

## 2. Baseline

| Fact | Value | Source |
|---|---|---|
| Repository / branch | `D:\Projects\Software\Stet v2`, `master` | [file] |
| Baseline commit before the push | `c32720c` | [file] git log |
| Baseline workspace gate | 484 passed, 0 failed, 7 intentionally ignored; fmt/clippy/release clean | [STATUS](../STATUS.md) — authoritative |
| Commits made during the push | `163298c` "feat: add product task routes and bodies" only | [file] git log |
| Working tree at writing | 40 changed/untracked paths (host, frontend, tools, docs, engine-in-flight) | [file] git status |
| Shell / runtime | Windows, PowerShell 7, Rust 2024, Node v22.23.2 | [re-run] |

## 3. Measured gaps before the push

Each was measured, not assumed; the coverage audit's §A records the same baseline independently.

- **The state document did not exist.** `inspect` returned only the Package 3 review keys; every new §3 key
  (`availability`, `settings`, `surfaces`, `shortcuts`, `history`, `chat`, `import`, `update`,
  `tray`, `chunks`, `view`) was absent, so no new view had data to render [file `.runtime/review/report.md` C2].
- **The action surface did not exist.** `action` allowed twelve review-era names and rejected the rest with
  "Unknown action": no settings, shortcut, template, term, chat, history, import, update, welcome or view action
  [file `.runtime/review/surface-coverage.md` §A/§C].
- **Settings were a two-field legacy file.** `settings.json` held `{schema, server, model}`; the
  `config.v2.json` document, its paths and its `stet-store` write path did not exist [audit §A; review C1].
- **The libraries had no call sites.** `stet-store`, `stet-import` and `stet-update` were declared
  dependencies with zero uses in `crates/stet-desktop/src` [audit §A].
- **There was no product surface at all.** One screen; no nav, no settings pages, no History, Chat, About or
  Welcome; no tray construction although the `tray-icon` feature was enabled [audit §A].
- **The task routes were missing.** No stable task ids or bodies for Notes/Professional in `stet-core`; the
  baseline grep for the seven ids returned nothing [audit §A].
- **No screenshot or installer path existed.** Nothing could launch the built app and capture a view without
  injecting input, and there was no installer script or documented install layout [audit §A; file system].

## 4. What changed, per card

Cards carry their board id and owning lane. Test and command results are in §7; defects are consolidated in §5.

### 4.1 `4acf0c2e` — core task routes and bodies (core-tasks, **committed `163298c`**)

Seven stable task ids with pinned bodies: `spelling` (SOL-S1), `full`, `rewrite`, `dictation`,
`notes_prose`, `notes_existing`, `professional`. The ids, body ids and frozen sha256 values are pinned in
`crates/stet-core/tests/tasks.rs` (table `FROZEN: [(&str,&str,&str); 7]`, lines 104–140) and are not repeated
here. Files: `crates/stet-core/src/correction.rs` plus `tests/{tasks,instructions}.rs` [file]. Two
measurements shaped the result: the `spelling` body is the review's SOL-S1 wording extracted by script, not
V1's dictation body; and `notes_prose` was measured unusable under the exact-reconstruction contract
(MarkerMismatch, original retained) — see §6 and [UI-CONTRACT §14](../../crates/stet-desktop/UI-CONTRACT.md#14-seam-rulings-2026-10-17-binding-resolved-by-the-lead-from-the-coverage-audit) G12.

### 4.2 `86972cb3` — desktop host state, persistence, tray and surfaces (host, **board done; build PENDING**)

Ten new modules plus a rewritten `main.rs` (88,066 B): `settings_store.rs` (31,758 B), `state.rs` (30,602),
`models.rs` (12,573), `shortcuts.rs` (11,251), `history_ui.rs` (8,640), `chat.rs` (6,798),
`import_ui.rs` (4,627), `update_ui.rs` (5,242), `tray.rs` (5,114), `lib.rs` (664); `settings.rs` reduced
to a read-only legacy `settings.json` reader that seeds the new document once and never writes or deletes it
[file]. Present now: `config.v2.json` through `stet-store`, the full `inspect`/`action` surface, structural
invalidation (a proof carries its captured task identity), history consent and detail, chat with no native
injection path, the import consent flow, verify-only update state, tray with Recents, the STET_VERIFY hook and the
window title. Host suite [re-run] after the wiring landed: 32 (lib) + 12 (main) + 5 (host_surfaces) = **49 passed, 0 failed**.

### 4.3 `0602b748` — frontend product surfaces (frontend, **board running**)

`web/app.js` (67,126 B), `index.html` (24,283), `style.css` (20,483), eight view modules under
`web/views/`, nine `*.test.mjs` suites plus `fixtures.mjs`/`run.mjs`/`serve.mjs`, and the browser-only
`dev.html`/`dev-mock.js` pair which is not referenced from `index.html` [file]. All navigation, the six
Settings sub-views, History list and detail, Chat with the composer-owns-Enter rule, and Welcome render from the
`inspect` document only — the frontend reads no file and calls no native API. Its node suite is green at writing
(§7).

### 4.4 `f2f7f543` — installer script and owner release steps (release, **board done**)

`tools/packaging/{stet-v2.iss, build-installer.ps1, new-update-archive.ps1, test-packaging-guards.ps1,
README.md}` — install layout, build/verify/guard commands, the clean-machine owner table and an honest signing
position [file]. Measured: `-VerifyOnly` passes nine guards and stops on one open finding because Inno Setup is
absent (§7); no installer exists [re-run]. The earlier payload-path blocking finding is resolved; the README
paragraph that still calls it blocking is stale and the lane is correcting it [Lead].

### 4.5 `d278b7ab` — owner manual-verification document (this report's writer, **board running**)

`docs/OWNER-VERIFICATION.md` exists and is the single owner list — its content and validation rules live there,
not here. This report records only that it was created, that it merges the audit's 21 owner lines with an explicit
trace, and that four grading defects plus several authoring artefacts were fixed in it (§5).

### 4.6 `18935540` — launch/screenshot verification harness (verify, **board running**)

`tools/verify/` — thirteen scripts plus README: window wait/capture helpers, launch, single screenshot, view
capture, scrolled/sized/detail capture, scroll, seeded data, hook check, manifest annotation, UIA invoke [file].
It refuses a non-interactive session instead of producing black images, never injects input, and stops only the
process it started. Measured: twelve contracted views captured 22:20:55–22:22:52 with per-view sha256, exe sha256,
window 776 × 599 and title, recorded in `.runtime/verify/views/manifest.json` [manifest]; additional sets under
`.runtime/verify/{baseline, capability, ui, smoke, views}` [file]; the STET_VERIFY hook proven in both
directions (`hook-positive-*`/`hook-negative-*`); a deliberate `history.STALE-old-binary-…png` kept as proof
that a stale binary's capture was rejected [file].

### 4.7 `1ffdff34` — independent contract-compliance review (reviewer storage-lead, **board running**)

Four read-only passes in `.runtime/review/report.md`: baseline (C1–C3), frontend landing (D1–D9), host
settings/store landing (D10–D11, W1–W3), host modules + views (D5/D6/D10 resolved, C1 spelling route, C2 build)
[file]. Every finding has file:line and a proposed fix; ten were fixed before the gate (§5). Its pass 2 was
mid-flight and is not a gate.

### 4.8 `4247dd45` — settings-destination coverage audit (auditor eval-lead, **board running**)

`.runtime/review/surface-coverage.md`: per-key and per-action baseline tables, destination coverage per settings
surface, invariants, tray, eleven seam defects that became the §14 rulings, the 21 owner lines, and grading of the
owner document (§M/§N) [file]. Read-only; local file, not part of a clone. Its pass 2b is owed when the last lane
lands.

## 5. Defects found and fixed (before → after)

| # | Finder | Before | After |
|---|---|---|---|
| 1 | review C1 | host `task_route` had no `spelling` arm, so Spelling Only and the silent binding would publish unavailable; an earlier mapping also aliased Spelling to the dictation body | host routes `spelling` to its own core task; a test asserts it is its own body, never an alias |
| 2 | review C2 | desktop crate did not compile at the review snapshot (engine `EngineError::Sampling` landed before the host wiring) | fixed; the crate builds and the host suite is green (49 passed), measured after the wiring (§7) |
| 3 | review D1 | chat separate-model key drift against the frozen `modelPath` | fixed; §14 G8 freezes `modelPath` and drops the separate flag |
| 4 | review D2 | `sampling_set` sent without `scope`, able to write the wrong section | fixed; scope required and tested |
| 5 | review D3 | history detail test asserted the opposite of §14 G2 (never real text) | fixed; host serves the record's text only while the detail is open |
| 6 | review D4 | `settingsPaths`/`settingsReadonlyPaths` absent, so settable and unsupported controls were indistinguishable | fixed; both published and consumed; partial-state sweep added |
| 7 | review D5 | history timestamp unit ambiguity (seconds vs milliseconds) | fixed; host publishes milliseconds, conversion tested |
| 8 | review D6 | per-row `undoAuthority` could invite an undo that cannot work | fixed; host always publishes false |
| 9 | review D10 | strength/template read from `default_task`, so the UI followed the imported V1 value and never the selection | fixed; selections moved to `default_strength`/`default_template` (§14 G4) |
| 10 | review D11 | path leaves persisted as bare strings against the importer's object shape | fixed; §14 G13 freezes one shape and `unavailable` recomputation |
| 11 | review W1 | `settings_reset` accepted any section, able to destroy custom content | fixed; §14 G14 narrows reset to `general`/`shortcuts` |
| 12 | audit §G | eleven seam gaps (two model truths; no history-detail source; undefined path allow-list; two selection keys; preserved-but-uneditable values; partial-state crashes; no template upsert; chat sampling seam; diagnostics re-home; support entry point; silent strength) | each resolved by a §14 ruling; §6 lists the ones that changed behaviour |
| 13 | audit §M | owner document: a CUDA overclaim, an ambiguous preserved `history.limit`, an instruction to delete a strength with no delete path, circular tray steps | all four fixed in the owner document |
| 14 | self (authoring) | owner document carried a collapsed code fence, an escaping slip that wrote NUL/vertical-tab bytes, and placeholder leakage | rebuilt char-by-char; a control-character scan is now part of every validation of it |
| 15 | this report | release README still calls the now-fixed payload-path finding blocking | flagged to the Lead; release lane correcting it |

## 6. Rulings that changed behaviour (authoritative wording in UI-CONTRACT §14/§15)

The contract is the authority; this table only records which ruling forced a change here, so a reader can go
straight to the wording.

| Ruling | What it forced in this push |
|---|---|
| §14 G2 | history detail is served by the state document (`history_open`/`history_close`, text only while open) — it replaced a detail view that had no data source |
| §14 G3 | `settings_set` accepts only published schema leaves; dedicated-action leaves refuse a generic write |
| §14 G4 | the persisted selections are `default_strength`/`default_template`; `default_task` is read-only provenance — this replaced the two-key drift |
| §14 G5 | advanced keys render read-only with a reason and stay in the document |
| §14 G7 | templates are upsert-only this pass; no delete path ships |
| §14 G8 | chat has its own model path (`modelPath`, null = inherit) and `sampling_set` takes a scope |
| §14 G10 | Support is local: no URL, no network |
| §14 G12 | Spelling uses its own SOL-S1 body; Notes-from-prose is unavailable with the exact-reconstruction reason and becomes an owner decision |
| §14 G13 | path leaves keep the importer's shape; `unavailable` is recomputed, never a bare string |
| §14 G14 | `settings_reset` is limited to `general` and `shortcuts` |
| §14 G15 | invalidation is structural: the proof carries its captured task identity, so no later settle can re-enable Replace for a stale proof |
| §14 G16 | `stagedVersion` only after a verified stage; unverified staging is `pendingStaging` |
| §14 G17 | tray Models includes Recents |
| §15 | the STET_VERIFY/`STET_DATA_ROOT`/`STET_VERIFY_VIEW` hook is verification tooling only; unset behaviour is unchanged |

## 7. Commands actually run, and their real tails

All run from the repository root on 2026-10-17 between 22:0x and 22:4x.

```powershell
cargo test -p stet-v2-core --locked
```
→ `test result: ok. 18 passed` / `10 passed` / `10 passed` / `9 passed` plus two empty targets:
**47 passed, 0 failed** [re-run].

```powershell
cargo test -p stet-v2-desktop --locked
```
→ `running 32 tests … test result: ok. 32 passed` (lib), `running 12 tests … ok. 12 passed` (main), `running 5 tests … ok. 5 passed` (tests/host_surfaces) — **49 passed, 0 failed** [re-run].
Before the host wiring landed, the same command failed with `error[E0004]: non-exhaustive patterns: &EngineError::Sampling(_) not covered` at
`crates/stet-desktop/src/main.rs:120:11`; that transient state is recorded in §5 row 2 and §8.

```powershell
node --test "crates/stet-desktop/web/tests/*.test.mjs"
```
→ `# tests 118 / # pass 118 / # fail 0` [re-run]. (The directory form `node --test crates/stet-desktop/web/tests`
does not work on Node v22.23.2 — it resolves the directory as a module; the glob form above is the one that runs.)

```powershell
pwsh -NoProfile -File tools/packaging/build-installer.ps1 -VerifyOnly
```
→ exit **2**; nine `[ok]` guards including `[ok] payload binaries embed no build-machine or development data
path`, then `[blocked] ISCC.exe was not found; no installer can be built`; and the script's own words:
"signing status: UNSIGNED … do not label checksums 'signed'", "Verify-only mode: nothing was built, nothing was
written, no file was deleted.", "RESULT: VERIFIED WITH 1 OPEN FINDING(S) - nothing was faked." [re-run]

Evidence read back rather than derived: `.runtime/verify/views/manifest.json` (generated
`2026-10-17T22:22:52+04:00`; twelve contracted views, all `status: "captured"`, window 776 × 599, exe sha256
`f2d66c09afa9f8ff4066bd5c5ecb2f987d7381b6dfaee95ddc13d797e6ff8462`) [manifest]; the independent review's
passes and the audit's grading tables [file]. The owner document's own validation (encoding and control-character
scan, section numbering, duplicate ids, Steps/Pass presence, link resolution, fences, orphan gate-closure claims)
was run on every revision of it.

## 8. State at writing, limitations and PENDING

Current status and next steps belong to [STATUS](../STATUS.md); open tasks and carried gates to
[TODO](../TODO.md); this section is only the part of that state a reader of this report must not misread.

**At writing:** only the core slice is committed (`163298c`); 42 paths are uncommitted. The desktop crate did not
compile earlier in the push because the engine's `EngineError::Sampling` variant landed before the host wiring
that consumes it; the wiring has since landed and the crate now builds, with its suite green (49 passed, §7). The
Lead's framing throughout: a transient integration state, not a lane failure.

**Evidence freshness caveat:** the screenshot manifest was generated at 22:22:52 against release executable
`f2d66c09af…`, while the executable rebuilt at 22:25:05 is `D58272782060537B455D4637B3D96EADD66CD4D2C8D75784D47DAC5235EAF5F0`.
The screenshots are therefore evidence for the earlier binary and must be re-captured for the final one before
anyone treats them as covering the shipped build.

Limitations that are real now (each is a check in the owner document):

- `notes_prose` is unavailable by design this pass (measured MarkerMismatch; exact-reconstruction contract). The
  acceptance decision is the owner's.
- Custom strengths, additional instructions and sampling editing are still being wired — not claimed here.
- No installer exists: Inno Setup is absent, `stet-v2.iss` has never been compiler-checked, nothing is signed,
  and no clean-machine run exists.
- No screenshot shows a populated proof (a real correction with red/green changes); that needs a loaded model and
  a real correction, and stays owner-observable.
- No owner gate is claimed: the Phase 3 physical and Phase 4 hardware gates in TODO, and Package 8's human
  judgement, are untouched.

**PENDING list** (what a reader must not assume):

| # | Pending | Blocked on |
|---|---|---|
| 1 | ~~desktop crate compiles; host suite runnable~~ — **resolved**, 49 passed (host wiring landed) | — |
| 2 | ~~host test count re-verified~~ — **resolved**, 32 + 12 + 5 = 49 measured | — |
| 1a | screenshots re-captured against the final executable (current set is for the earlier binary) | final rebuild |
| 3 | custom strengths / additional instructions / sampling editing end-to-end | host and frontend wiring in flight |
| 4 | frontend, verify, review and audit cards closed | their completion and the Lead's gate |
| 5 | installer artefact | Inno Setup 6 on a build machine |
| 6 | signing and clean-machine evidence | owner certificate and a clean Windows 10/11 x64 machine |
| 7 | final release executable identity | rebuild after wiring; the Lead sends the sha |
| 8 | `tools/packaging/README.md` data-path paragraph corrected | release lane |
| 9 | populated-proof rendering evidence | a loaded model and a real correction |

## 9. Where the owner starts

[docs/OWNER-VERIFICATION.md](../OWNER-VERIFICATION.md) is the single list of every remaining check, with steps,
the observation that means pass, the automated evidence that already exists and what only the owner can observe.
It states plainly that nothing on it is performed or claimed. Run it against the build the STATUS build line
names; do not use an intermediate binary.

## 10. Source appendix

| Claim group | Source |
|---|---|
| Baseline state, 484 tests, baseline commit | [STATUS](../STATUS.md), [TODO](../TODO.md), git log |
| §3 gaps | `.runtime/review/surface-coverage.md` §A/§C/§D; `.runtime/review/report.md` C1–C3 |
| Task ids, body ids, frozen hashes | `crates/stet-core/tests/tasks.rs:104-140` (committed at `163298c`) |
| Core suite, desktop build error, node suite, packaging `-VerifyOnly` | commands I ran, tails quoted in §7 |
| Screenshot inventory and exe hash | `.runtime/verify/views/manifest.json` (2026-10-17T22:22:52+04:00) |
| Review findings D1–D11, C1–C3, W1–W3 | `.runtime/review/report.md` |
| Audit §A–§J, §M/§N, 21 owner lines | `.runtime/review/surface-coverage.md` |
| Host 49 tests, frontend inspector fixes, packaging 6 guard tests | lane handovers relayed by the Lead — tagged [handover], not re-executed |
| Ruling wording | [UI-CONTRACT](../../crates/stet-desktop/UI-CONTRACT.md) §14/§15 |
| Owner list | [OWNER-VERIFICATION](../OWNER-VERIFICATION.md) |

---

Written 2026-10-17 by the import lane's lead at the Lead's instruction. A draft: it becomes the record only when
the Lead records the terminal outcome of every card and the final release identity. Nothing in it is an
acceptance, a signature or an owner-gate closure.
## 11. Addendum — final build and final evidence (2026-10-17, 23:05)

This section supersedes the INTERIM/PENDING identity and screenshot citations above. The current
state and next steps live in [STATUS](../STATUS.md); open defects live in [TODO](../TODO.md); owner
checks live in [OWNER-VERIFICATION](../OWNER-VERIFICATION.md). This addendum adds only what happened
after the earlier draft.

- **Final build identity:** `target/release/stet-v2-desktop.exe`, 14,516,224 bytes, SHA-256
  `545D39A58AC060B928D53D0C84C80254E5A0BD94779397AC2BAE080598C84EE5`, built 23:08 (after the final layout/idle/history polish). This build carries
  the frontend min-size/Models/silent-copy fixes, silent-mode behaviour (10 host tests), and the
  custom-instruction/sampling wiring.
- **Final evidence set:** 21 images from that one binary, `capture_set.single_binary=true`, every entry
  with requested/observed view, data root, `data_root_proven=true` and exe sha; tall-window captures are
  labelled verification-only; `settings.png` is byte-identical to `settings.general.png` and is not
  independent evidence. The set is local-only (`.runtime/verify/views/manifest.json`) and is not a
  tracked claim. `.runtime/verify/ui/*.png` are dev-harness browser captures, **not** app evidence.
- **Root gates on this tree:** fmt 0, `check --workspace --all-targets` 0, `test --workspace`
  554 passed / 0 failed / 7 intentionally ignored, strict workspace clippy 0, release workspace build 0;
  frontend `node --test` 122 pass.
- **Defects the independent review found in this build** (open, owner-visible, each with its image) are
  enumerated in TODO §"Open owner-visible defects"; the largest are cosmetic (history off-state count,
  clipped model paths, repeated chat helper, Review header lamp/footer at the normal size).
- **Resolved since the draft:** the desktop crate compiles and its suite runs; Screenshot freshness is
  resolved (one binary for the whole set); Settings·About is populated; Notes-from-prose is visibly
  disabled with its reason on both surfaces; Review fits at 620×480 and Settings scrolls at 760×560;
  the packaging data-path finding is closed by the guard.
- **Still PENDING / not claimed:** an installer artefact (Inno Setup absent here), signing and a
  clean-machine run; populated proof and populated Chat pixels (no model/no honest seed); Notes-from-
  prose product decision; silent-mode UX judgement; real tray, keyboard/focus/IME/DPI and scrolled-state
  observation. These are owner checks, not agent tasks.