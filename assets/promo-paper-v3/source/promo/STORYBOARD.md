# Stet promo — paper v3 storyboard

Canvas 1920×1080 @ 30 fps · duration 36.923 s · seamless loop · music `assets/audio/bgm.wav`
(104 BPM, 16 bars, 36.923 s, six transition chimes inside the bed).

Take 3 is **take 2 refined, not re-architected**: same seven pages, same paper, same two genuine
captures, same bed, same loop contract. What changed is motion — every page now carries a camera
that never stops, the logo entrance is one continuous settle, and the proof page actually performs
the correction instead of cutting to its result.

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
ends, and the close is faded out by 36.65 s. State at t=0 equals state at t=36.923: paper, frame,
brackets, nothing else.

## The motion rule of this cut

No interval longer than ~1.2 s without visible motion. Every page therefore owns a **camera**:

- pages with a capture (`03`, `04`) run a slow linear push, 1.000 → 1.048 / 1.036, from the first
  frame to the last — a drift too slow to notice and too continuous to freeze;
- text pages (`02`, `05`, `06`) run a 1.000 → 1.022 push plus a highlighted element that keeps
  travelling (row wave, bar walk, node pulse);
- the two logo pages run 1.000 → 1.030 over their whole length.

Everything is `ease: "none"` so the drift is constant, and every camera is an `opacity: 1`
wrapper (never a `.clip`), because the frame contract forbids animating transforms on `.clip`.

## 01 — Logo open · `compositions/scene-logo-open.html` · 0.0–3.6

- rules: camera push, ambient bloom, SVG stroke-draw, card lift, ring bloom, **one continuous
  type settle**, badge-line settle
- beat: white card badge with the two-stroke mark, "Stet", two-line descriptor
  "A local writing assistant / for Windows.", `OFFLINE · PRIVATE · LOCAL`
- timeline: caret draw 0.08 (0.40 s), frame draw 0.20 (0.36 s), stroke draw 0.44 (0.32 s),
  badge 0.06 (0.34 s power2.out), rings 0.46 / 0.62, wordmark 0.36 (0.86 s `sine.out`,
  scale 0.60 → 1, y 14 → 0, opacity 0.42 s), descriptor 0.70 (0.95 s `sine.out`, scale 0.55 → 1,
  opacity 0.42 s), badge line 1.34 (0.60 s power2.out, scale 0.90 → 1)
- why: the wordmark and the descriptor **overlap** — the descriptor starts while the wordmark is
  still growing — so the lockup arrives as one accelerating-then-settling gesture. There is no
  `back.out` anywhere in the entrance, so nothing bounces; every curve is a decelerating settle.

## 02 — Works everywhere · `compositions/scene-everywhere.html` · 3.6–8.0

- rules: camera push, waterfall headline (x −50 / −35), rule draw (scaleX), Ken Burns panel
  entrance (x +60, scale 0.95), six-row stagger, keycap press + ring, **a highlight that walks
  the row list for the whole page**
- beat: "Fix typos / *in any app*", "Global hotkeys F9 & F10 · No plugins to install",
  card "Where you write" with Gmail / Word / Chrome / VS Code / Obsidian / Notepad

## 03 — Proof, then the real window · `compositions/scene-demo.html` · 8.0–15.9

- rules: camera push, sheet lift, **left-to-right set of the sentence** (a wipe, not a
  typewriter), proof marks already on the line, **three corrections performed one after
  another**, hotkey spring pop + press, sheet-out / plate-in overlap, Ken Burns 1.0 → 1.048
- beat: "See *Stet* in Action" · manuscript sheet "The paragraph as written" · red wavy
  underlines · `F9 / Press F9 to review` · then `Fig. 01 · Real capture — Review`
- the correction, per word (`#dm-e1` at 2.5 s, `#dm-e2` at 3.3, `#dm-e3` at 4.1):
  strike draws in `#b44332` (0.24 s) → correction sets above it (0.34 s, +0.16) → the strike
  turns gold (+0.30) → the wavy underline retires (+0.24) → the word steps back to muted
  (+0.32) → the wash decays (+0.36). Three errors resolve in 2.0 s, each one legible on its own.
- the capture arrives **after** the third correction has landed (4.94), and the proof sheet
  leaves underneath it (4.86) — the capture is the evidence, not a substitute for the beat.

## 04 — Full control · `compositions/scene-main-ui.html` · 15.9–21.0

- rules: camera push, waterfall headline, feature stagger, plate entrance (scale 0.94, y 35,
  rotateX 6 → 0, 0.8 s power3.out), gold rail scaleY, **a feature row that walks down the list**,
  Ken Burns 1.0 → 1.036
- beat: "Full Control / *Main UI Workspace*", three ruled features, `Settings → Writing`,
  `Fig. 02 · Real capture — Settings`

## 05 — Correct / Rewrite / Polish · `compositions/scene-correct.html` · 21.0–26.6

- rules: camera push, waterfall headline (y 40, x −15, 0.15 stagger), row stagger, **a gold bar
  that walks the four strengths for the whole page**
- beat: three-line headline, four rules (Spelling Only, Full Correction, Rewrite & Polish,
  Custom instructions), note "Three strengths · custom instructions"

## 06 — Privacy · `compositions/scene-privacy.html` · 26.6–32.0

- rules: camera push, headline stagger (y 35, x −15), sub and label rises, panel drift,
  node stagger, connector draw, strike-through of CLOUD at 1.55, **node pulse that never stops**
- beat: "Your words / never leave / *your machine.*", "No cloud. No account. No API keys.",
  card "Your machine / ~~Cloud~~" with Select · Correct · Review and the network note
- headline set at 100 px against the piece's 132 px display size: this page is the quiet one and
  must not out-shout the pages either side of it.

## 07 — Close · `compositions/scene-logo-close.html` · 32.0–36.923

- rules: mirror of 01 — camera push, bloom, stroke-draw, rings, the same continuous type settle,
  CTA plate spring, url fade; host faded out 35.8 → 36.65
- beat: the lockup, then the `#382423` plate "Download for Windows" with the arrow cell, then
  `github.com/AmrZriek/Stet`

## Handoffs

Scene hosts are cross-faded **on the boundary**, not across it: a host only exists inside its own
`[data-start, data-start + duration)`, so the page leaving is finished at `b.at` (0.44 s fade) and
the page arriving begins at `b.at` (0.46 s fade). Nothing is ever faded while unmounted, which is
what produced the dark dips in take 2.

## Soundtrack

`assets/audio/bgm.wav` is regenerated by `scripts/synth_bgm.py` from the v1 source with **only the
six chime times changed** to the new page boundaries — 3.55, 7.95, 15.85, 20.95, 26.55, 31.95 s.
The pad, sub, kick, limiter and gain code is unchanged from v1. Measured onsets in the
delivered file land +0.081…+0.088 s after each boundary (the chime's own attack), and the bed
correlates with the source at r = 0.9983.

## Never invented

Every app window in the film is a real capture placed at native size in a white mat. No window
chrome, no tray, no HUD, no toast, no buttons are drawn anywhere.
