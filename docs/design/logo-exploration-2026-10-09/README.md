# Stet v2 logo exploration and UI review

## Current round: caret shapes in blue and gray

The open `index.html` shows three caret refinements, a muted-blue/off-white logo switch, and dark/light workbench surfaces. The selected split-baseline mark is now in the desktop app header. The app's interface accents and base surfaces use cool blue-gray values; the main action stays off-white. `caret-study.html` is the same design study. The original six directions are preserved in `round-1.html`; earlier verification reports below refer to that first round.

Recommendation: **Split baseline**, with a muted blue (`#abc4dc`) mark on cool charcoal (`#10151c`) and an off-white (`#dce5ee`) primary action. The gap follows the insertion point and remains two pixels wide at a 16 px symbol size. The classic retains maximum continuity; the notched version adds a more subtle distinction. Light surfaces use darker blue/charcoal marks for contrast, rather than placing near-white on white.

Nine editable symbols are named `caret-{classic,split,notch}-{blue,white,black}.svg`. `logo-kit/` contains black, white, brand-blue, square, favicon and app-icon masters with 64/256px PNGs. The app loads `crates/stet-desktop/web/stet-mark.svg`. `caret-refinements-board.png` is a standalone native SVG render, visually inspected. `build_caret_study.py` rebuilds this round. The design HTML received a clean Impeccable detector result. App source was updated for the header mark and cool palette; no executable or installer was rebuilt as the parallel capture/replacement repair remains in progress.

Created 9 October 2026. Open `index.html` to select a concept and view it on dark or light workbench surfaces. Six individual `.svg` files from the first round are editable studies; see `round-1.html` for that comparison.

## Design brief

Assumptions derived from the current app and design draft: Stet is a local text-correction tool with an in-context review and explicit delivery step. Its character should feel precise, editorial, restrained and under the writer's control. The first round held on to charcoal and amber; after comparing it with the emerging blue-gray interface, the selected direction shifts identity accents to muted blue and off-white. Prioritize monochrome, taskbar-scale recognition and the text workbench. Avoid generic AI sparkles, chat bubbles, pen nibs and checkmark badges.

Initial idea map: refined caret, opposing margins as S, S above stet dots, open proof brackets, folded S ribbon, linked t ligature, retained-line symbol, editorial seal, split wordmark, page-corner monogram. The first six were built to span continuity, letterforms and abstract proofreading symbols. The others added weaker ideas or details for small icons.

| Study | Rationale | Judgment |
| --- | --- | --- |
| Caret / refined | Sharper proportions for the existing caret and baseline | Best continuity; least change in meaning |
| Margin S | Opposing margin shapes resolve into an S | Recommended starting point; strongest balance of identity and small-size readability |
| Stet dots | S over three dots, recalling traditional proofreading notation | Most editorial; dots need reconsideration in a final 16 px cut |
| Open proof | Protective brackets around one precise insertion | Links strongly to the review workflow, though it can suggest a coding tool |
| Return stroke | Angular ribbon folded into S | Bolder and more geometric; could overpower a quiet interface |
| Proof ligature | Linked lowercase t forms from the name | Typographic route; abstract without the full wordmark |

The in-context name treatment is provisional Georgia, not finished proprietary lettering. Concept sheet shows literal 64/32/16 px marks. Symbols have no live text, gradients or raster dependencies. Geometry audit is heuristic, not proof of uniqueness or production readiness. No trademark search or legal clearance was performed.

## UI review

Two independent assessments examined the current frontend (`crates/stet-desktop/web/`) and the older workbench draft. Their outputs are in `review-a/` and `review-b/`. The static browser cannot execute the native Tauri bridge; model load, capture, clipboard delivery, replacement and runtime keyboard behavior were not acceptance-tested.

Strengths: inline deletions/insertions remain readable in context, each change can be kept or edited, and Copy/Replace make the delivery boundary explicit. The dark/amber foundation fits a proofreading tool.

Priorities:

1. **Give ready-model reviews their space back.** `index.html:6–10` keeps server/model paths and setup controls above every review. Keep initial setup visible, then offer a compact status and setup disclosure after readiness. This requires state-aware implementation and was not changed here.
2. **Explain delivery beside the decision.** `index.html:17–19` separates recovery/status from Replace; `app.js:23,34,66` exposes backend-oriented status. Present whether the source changed, what happened, and the available recovery action while preserving typed refusals.
3. **Make Enter discoverable.** `app.js:104–109` uses Enter to replace from the body/review; the visible help does not disclose this. Add shortcut wording and verify native keyboard behavior.
4. **Reduce persistent secondary choices.** Keep Copy/Replace prominent; expose retry when needed and group occasional original/rerun/discard actions. The proposal illustrates a quieter ready-state composition, not implemented state behavior.
5. **Repair short-window review collapse.** At the configured minimum 620×540, static geometry left 8.875 px of content height versus a 32.3 px line-height. The CSS fix described below addresses this confirmed issue.

Accessibility follow-ups: name the edit dialog (`index.html:23`); verify/restablish focus after revision rerenders and Keep/Save (`app.js:36–47,97–101`). These findings are separate from the visual proposal and were not patched without runtime verification.

## Implemented UI change

Only `crates/stet-desktop/web/style.css` changed in the application:

```css
@media (max-height: 680px) {
  main { overflow-y: auto; }
  .workbench { flex-shrink: 0; min-height: 280px; }
}
```

At 620×540 the review now retains 128 px of usable height and surrounding content scrolls. At 960×740 the review retains 196 px and main does not scroll. Repeated return to 620×540 produces the same result. No horizontal overflow was measured. This is static Chrome CSS evidence; Windows WebView/native window chrome remains unverified. The compact after screenshot is `current-ui-compact-after.png`.

## Verification and scope

- Visually inspected the first sheet, corrected the dots concept to read as S, and centered Return stroke. Earlier symbol iterations are retained as `*-v1.svg`.
- Inspected the final sheet and workbench proposal. Six selector states and the light/dark switch work. No concept-page overflow at 1440, 760 or 390 px; no concept-page JavaScript errors.
- `verification.json` records concept checks; `app-layout-verification.json` records current-app geometry checks. `verify_samples.cjs` can reproduce them with a static server on port 8766.
- SVG audit reviewed all six final marks. The concept detector's 11 px label warning was corrected to 12 px; its dash-count advisory counted repeated embedded SVG titles rather than visible prose.
- No build, release, installation, backend change or full icon kit was made. Pick a direction before final lettering, optical refinement, app-icon framing, small-size cut, export variants and brand guidelines.

Questions skipped for formal critique close: the user delegated creative direction; choose among the delivered logo studies before preparing a full kit.

## Native icon integration — 2026-10-10

The unchanged approved app-icon master now supplies the seven-size Windows ICO in crates/stet-desktop/icons/stet.ico. The workspace release 792F5B7D…4BBC918 passed; root inspected the running native titlebar and matching header in evidence/p3-owner-report-2026-10-10/icon-current-native.jpg. The earlier source-only build limitation above is historical. No installer was built or installed.
