# Stet promo — paper v2 storyboard

Canvas 1920×1080 @ 30 fps · duration 36.923 s · seamless loop · music `assets/audio/bgm.wav`
(104 BPM, 16 bars, 36.923 s, six transition whooshes already inside the bed).

This is the **v1 cut rebuilt**: same seven windows, same transitions, same audio, same loop
contract, new art direction. The motion is v1's; the page is the site's.

Design tokens (from `Home Website/src/styles/global.css`, verbatim):

| role | value |
|---|---|
| paper | `#fdfbf7` |
| card | `#ffffff` |
| ink | `#1a1a1a` · ink-2 `#4a4a4a` · muted `#70695f` |
| gold | `#a68d71` · gold-light `#dfc196` · gold-dark `#796244` |
| plate | `#382423` |
| hairline | `#e6e0d4` |
| correction red | `#b44332` |
| display | Cormorant Garamond 300 / 400 / 500 |
| micro-caps | Montserrat 400 / 500 / 600 at 0.16 em |

Frame: 2 px `#e6e0d4` hairline at 30 px inset, four 34 × 34 px `#a68d71` L-brackets with 4 px
arms starting 58 px from the canvas edge. Persistent on all 36.9 s, drawn above every scene.

Loop contract: the ambient layers run on periods that divide 36.923 exactly (9.23075 s × 4 and
6.153833 s × 6, both yoyo, both ending on their start value), the running head is absent at both
ends, and scene 7 is faded out by 36.65 s. State at t=0 equals state at t=36.923: paper, frame,
brackets, nothing else.

## 01 — Logo open · `compositions/scene-logo-open.html` · 0.0–4.2
- rules: ambient-glow-bloom, spring-pop-entrance (badge), SVG stroke-draw, shockwave rings,
  wordmark rise, tagline rise, badge-line spring, idle hover
- beat: white card badge with the two-stroke mark, "Stet", "A local writing assistant for
  Windows.", `OFFLINE · PRIVATE · LOCAL`
- v1 timings kept: glow 0.1 (1.6 s power2.out), badge 0.15 (1.0 s back.out(1.6), y 50,
  rotateX 25, scale 0.82), strokes 0.2 / 0.35, ink 0.85, rings 0.85 / 1.05,
  wordmark 0.45 (y 44, scale 0.94, 1.0 s power3.out), tagline 0.9, badges 1.15
  (back.out(1.4)), hover at 1.5

## 02 — Works everywhere · `compositions/scene-everywhere.html` · 3.6–8.4
- rules: waterfall-entry (headline lines x −50 / −35), rule draw (scaleX), Ken Burns panel
  entrance (x +60, scale 0.95), row stagger, six-row wave, keycap press + ring
- beat: "Fix typos / *in any app*", "Global hotkeys F9 & F10 · No plugins to install",
  card "Where you write" with Gmail / Word / Chrome / VS Code / Obsidian / Notepad

## 03 — Proof, then the real window · `compositions/scene-demo.html` · 8.0–15.8
- rules: typed-text reveal (proxy tween, 46 chars in 1.15 s), proof-mark reveal, hotkey spring
  pop (back.out(1.8)) + press, 0.9 s light sweep across the sheet, sheet-out / plate-in handoff,
  Ken Burns 1.0 → 1.02
- beat: "See *Stet* in Action" · manuscript sheet "The paragraph as written" · red wavy
  underlines with italic corrections above · `F9 / Press F9 to review` · then
  `Fig. 01 · Real capture — Review`

## 04 — Full control · `compositions/scene-main-ui.html` · 15.4–23.6
- rules: waterfall headline, feature stagger, v1's 3D plate entrance (scale 0.94, y 35,
  rotateX 6 → 0, 0.8 s power3.out), gold rail scaleY, Ken Burns 1.0 → 1.012 over 6.4 s
- beat: "Full Control / *Main UI Workspace*", three ruled features, `Settings → Writing`,
  `Fig. 02 · Real capture — Settings`

## 05 — Correct / Rewrite / Polish · `compositions/scene-correct.html` · 23.2–28.0
- rules: waterfall headline (y 40, x −15, 0.15 stagger), row stagger, cascading highlight wave
  down four rows, left on 03
- beat: three-line headline, four rules (Spelling Only, Full Correction, Rewrite & Polish,
  Custom instructions), note "Three strengths · custom instructions"

## 06 — Privacy · `compositions/scene-privacy.html` · 27.6–32.4
- rules: headline stagger (y 35, x −15), sub and label rises, panel entrance (x +50,
  scale 0.95), row stagger from x 20, connector draw, strike-through of CLOUD at 1.55
- beat: "Your words / never leave / *your machine.*", "No cloud. No account. No API keys.",
  card "Your machine / ~~Cloud~~" with Select · Correct · Review and the network note

## 07 — Close · `compositions/scene-logo-close.html` · 32.0–36.923
- rules: mirror of 01 — glow, badge spring, stroke-draw, rings, wordmark, tagline, badges,
  CTA spring (back.out(1.5)), url fade, idle hover; host faded out 35.8 → 36.65
- beat: the lockup, then the `#382423` plate "Download for Windows" with the arrow cell, then
  `github.com/AmrZriek/Stet`

## Soundtrack
Unchanged: `assets/audio/bgm.wav` copied byte-for-byte from v1 (`297a625b…`), played at 0.9 with
v1's six ducking dips at 3.55, 7.95, 15.35, 23.15, 27.55 and 31.95 s. No SFX added, no re-score.

## Never invented
Every app window in the film is a real capture placed at native size in a white mat. No window
chrome, no tray, no HUD, no toast, no buttons are drawn anywhere.
