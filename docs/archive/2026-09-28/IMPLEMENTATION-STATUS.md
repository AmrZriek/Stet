# Stet V2 implementation checkpoint

> **Current checkpoint:** [docs/STATUS.md](docs/STATUS.md); start at
> [docs/README.md](docs/README.md), then [docs/TODO.md](docs/TODO.md) and
> [docs/IMPLEMENTATION-PLAN.md](docs/IMPLEMENTATION-PLAN.md). The dated record
> below predates the owner's mixed-DPI drag, preview scrolling, popover sizing
> and bottom change-button reports. P0 remains unaccepted; no later package
> is unblocked. The owner explicitly chose `Stet v2/` as the implementation
> root, with `Stet/std v2/` still binding for product decisions and gates;
> see [docs/DECISIONS.md](docs/DECISIONS.md).


**Updated:** 2026-09-27  
**Goal:** Complete the approved Stet V2 rewrite.  
**Implementation root:** `D:/Projects/Software/Stet v2/`  
**Planning authority:** `D:/Projects/Software/Stet/std v2/`

## Current gate

Package 1, the isolated P0 UI/hotkey proof, is in progress and **not accepted**.
The historical planning index in `Stet/rewrite/INDEX.md` explicitly redirects
to the newer `std v2` package. Follow that package's HANDOFF, DECISION-BRIEF,
IMPLEMENTATION-PLAN, IMPLEMENTATION-SESSION-PROMPT and MODEL-ROUTING documents.
Their package order and acceptance criteria remain authoritative.

The spike now renders selectable inline original → correction text, provides
a floating action/edit popover, confines edits to fixture memory, and keeps
Copy all corrected-only. The code compiled and ran on Windows. Source and test
changes are in `spikes/p0-ui-hotkey/src/main.rs`, `src/proof.rs`, and
`tests/proof_state.rs`; no production application code exists here.

## Checks and observed behavior

Final `src/main.rs` retains ONLY `window_size((900.0, 560.0))` plus earlier
pointer fixes; experimental resize/clamp logic was removed after independent code
review. Latest run by integration worker on 2026-09-27: `cargo fmt --all -- --check`,
`cargo check --locked`, `cargo test --locked` (**16 passed**), and `cargo build --locked`.
All passed with zero warnings. Dependencies and lockfile did not change.

Controlled desktop verification on 2026-09-27 (`spikes/p0-ui-hotkey/evidence/desktop-proof-2026-09-27.md`):
- **Popover anchor stationary**: Mouse moved across the screen to (838, 411) while popover open on Change #1; popover remained stationary with zero drift observed (`evidence/13-popover-anchor-mouse-moved.png`).
- **Controlled edit-F9 & keystroke behavior**: Frame 14 (baseline focused edit `"received"`) and frame 15 (post-F9) are bit-for-bit identical in editor pixel region; frame 16a verified unique 'q' inserted without requiring an extra mouse click (`evidence/16a-edit-f9-typed-immediate.png`). The cause of the earlier delayed 'x' observation in prior sessions remains unknown.
- **Escape dismissal**: Popover dismissed cleanly with zero remaining pixels and returned focus to proof review (`evidence/17-popover-escaped.png`).
- **100k fixture in current inline-diff layout**: Toggled 100k fixture (`evidence/18-100k-initial.png`), deep scrolled 120 notches down with viewport filling subsequent text blocks (`evidence/19-100k-scrolled.png`), copied corrected-only 145,934-byte in-memory payload (`evidence/20-100k-copied.png`), and triggered F9 activation #6 in ~17.61 ms (`evidence/21-100k-f9-activated.png`).
- **Secondary monitor (150% physical DPI, 144 DPI on DISPLAY1)**: Moving final binary without external size override (`SWP_NOSIZE`) measures `rect=(2600, 10, 3972, 906)`, fitting cleanly within the 912 px work area with all controls, review text, and popover visible (`evidence/28-second-monitor-fitted-default-560-150dpi.png`, `evidence/29-second-monitor-popover-fitted-150dpi.png`). Default initial sizing is resolved.
- **Multi-monitor maximize failure**: Real titlebar double-click Maximize produces `rect=(2549, -11, 5131, 1379)` (`W=2582, H=1390`), expanding according to primary monitor metrics and pushing lower controls off-screen (`evidence/30-second-monitor-user-maximized-150dpi.png`); restore returns cleanly to the fitted window. Iced 0.14.0 / winit 0.30.13 therefore fails unrestricted multi-monitor maximize on mixed-DPI setups.
- **Slint evaluation (research only, not framework switch)**: Slint documentation was evaluated provisionally: `StyledText` documents styled spans but no text selection, while `TextEdit` supports selectable plain text only (sources: https://docs.slint.dev/latest/docs/slint/reference/elements/styledtext/ and https://docs.slint.dev/latest/docs/slint/reference/std-widgets/views/textedit/ ). No framework replacement is qualified to replace iced. Official `winit #4600` discusses related mixed-DPI drag anomalies, but does not prove an identical root cause.

Earlier layout evidence and inline review/popover history remain recorded in
`evidence/inline-popover-fixes-2026-09-26.md` and `evidence/desktop-resumed-2026-09-26.md`.

## Remaining P0 gates

- Resolve or work around iced 0.14 / winit 0.30.13 multi-monitor maximize overflow on secondary displays (default 560 height fits, but titlebar double-click Maximize pushes lower controls off-screen).
- Verify the tray icon and both Show and Quit menu actions on the real Windows taskbar (owner manual gate; desktop helper cannot target the XAML notification overflow).
- Verify real Windows IME composition and Arabic/English/grapheme editing (owner manual gate; synthetic input cannot simulate IME candidate windows).
- Verify 200% Windows OS DPI scaling (owner manual gate; system display settings were intentionally not altered).
- Confirm Escape dismissal isolation does not leak to or dismiss an external background application (owner manual gate; requires multi-application focus switching).
- Re-verify / explain older delayed-edit reproducibility if observed again.

Current process state was checked on 2026-09-27: no `stet-p0-ui-hotkey.exe` process is running. Launch the latest built executable only when resuming desktop proof.

Do not begin package 2, the native probe, until package 1 evidence is reviewed
and its UI gate is accepted. Package 1 remains **unaccepted** and Package 2 is
blocked. Never test real selections or the OS clipboard in this fixture spike.
## Rewrite plan ledger

Package 0, authority reconciliation: current authority resolved to `Stet/std
v2`; the older `Stet/rewrite/` material is historical evidence/orientation.

Package 1, P0 UI/hotkey fixture proof: active, incomplete as described above.

Package 2, disposable native capture/clipboard/target probe: not started;
depends on accepted package 1 and needs a separately scoped allowlist.

Package 3, safe Full Correction vertical slice: not started; depends on both
P0 proofs.

Package 4, full native transaction integration; package 5, model lifecycle
and protection; package 6, product surfaces/storage; package 7, read-only V1
migration/rollback; package 8, frozen prompt/model evaluation; and package 9,
packaging/release evidence: not started in this sibling implementation root.
Keep their detailed deliverables and acceptance criteria from
`std v2/IMPLEMENTATION-PLAN.md`; do not treat this short ledger as a replacement.

No V1 cutover, deployment, publishing or destructive cleanup has been
authorized. Keep all work out of V1 and preserve existing user data.

## Model routing and worker review

Lead retains architecture, integration, native safety and gate acceptance.
One live Cline smoke and one bounded Space Bunny Alpha task used model
`stealth/space-bunny-alpha`; their returned metadata showed zero cost for
those requests. This does not establish benchmark performance or future
pricing. The worker authored only `proof.rs` and `tests/proof_state.rs`; lead
reviewed and tested its changes.

The worker's command log also shows it sent three self-created scratch files
(`out.txt`, `proof_state_check.exe`, `proof_state_check.pdb`) to the Recycle
Bin, despite an explicit task instruction not to delete. No permanent deletion
or user-file loss was found. Future Cline tasks should be read-only with
`--auto-approve false`, use a file-bounded prompt, and contribute findings for
independent validation. Full run record:
`evidence/space-bunny-render-review.jsonl`.

The queried live Cline model catalog on 2026-09-26 showed Space Bunny Alpha
but no Pixel Canary entry. The exact Pixel Canary model ID was requested from
the owner; do not guess it. Avoid spending more model calls while the owner is
out of credits. Native Codex subagents remain an available documented route
for later bounded tasks.

## Existing workspace changes to preserve

The Stet V1 repository already contains unrelated changes: `build.py`,
`stet/constants.py`, `stet/llm/utils.py` modified; `.backend_staging_b10944/`,
`history.jsonl`, `rewrite/`, and `std v2/` untracked. They are user work. Do
not reset, stage wholesale, move, or remove them. V2 implementation belongs
only in the sibling `Stet v2` directory.

## Exact next actions

1. Collect the remaining owner manual verification gates:
   - Real taskbar tray icon and Show/Quit actions.
   - Real IME composition and Arabic/grapheme editing.
   - 200% OS DPI scaling.
   - Escape dismissal isolation in an external background application.
2. Address iced/winit multi-monitor maximize overflow bug (default initial sizing is resolved by 560 logical height, but unrestricted maximize remains open).
3. Investigate if the earlier delayed 'x' is reproducible or compositor-specific.
4. Only after package 1 is reviewed and accepted, define a separate native-probe allowlist from the approved plan.
