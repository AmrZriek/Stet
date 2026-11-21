# Stet promo — take 2: v1 motion, paper art direction

`promo-paper-v2` · produced 2026-11-15 · 1920×1080 · 30 fps · 36.923 s · seamless loop

The base is the **original v1 HyperFrames project**, not a re-cut of a finished MP4:
`archive/stet-v1/marketing/promo-video/`. Its seven scenes, their windows, its entrances and its
loop contract are preserved to the frame; its dark art direction and every fabricated app window
are gone. The page is the site's: `#fdfbf7` paper, a 2 px hairline frame with four gold
L-brackets, Cormorant Garamond display, Montserrat micro-caps. The only dark objects left are
the two genuine Stet captures, sitting untouched inside white mats.

---

## 1. What was carried over, and what was replaced

v1's file → v2's file. Timings and eases below are the ones actually written into the timelines.

| # | v1 source | Motion carried over (unchanged) | Art direction replaced |
|---|---|---|---|
| 01 | `scene-logo-open.html` | **The whole logo entrance, number for number:** gold bloom 0.1 s (opacity 0→1, scale 0.7→1.05, 1.6 s `power2.out`); badge 0.15 s (opacity 0→1, y 50→0, **rotateX 25→0**, scale 0.82→1, 1.0 s **`back.out(1.6)`**); mark stroke-draw 0.2 / 0.35 s, ink takes hold 0.85 s; two shockwave rings 0.85 / 1.05 s (scale 0.7→3.2 and 0.7→2.6); wordmark 0.45 s (y 44, scale 0.94, `power3.out`); tagline 0.9 s; micro-caps line 1.15 s `back.out(1.4)`; idle hover y −8 at 1.5 s | dark rounded-square icon with an amber caret and a black drop-shadow → a **white business-card badge** (1.5 px `#e6e0d4`, 24 px radius, mat lift) holding the site's two-stroke mark; Archivo Black 240 px → **Cormorant Garamond 500 at 176 px**; amber neon glow → a **gold light bloom** (α 0.20 → 0); mono pill → tracked caps with gold dots; the line "Local AI text correction · zero clipboard touch" → "A local writing assistant for Windows." |
| 02 | `scene-everywhere.html` | waterfall headline at v1's offsets (line 1 x −50 at 0.12, line 2 x −35 at 0.28, 0.75 s `power2.out`); rule draw `scaleX` at 0.55; label rise at 0.75 (y 14); panel entrance x +60 / scale 0.95 at 0.25 (0.85 s); six-row stagger 0.06 at 0.45; **the six-step wave** walking every row; keycap press + expanding ring at the end | rounded dark panel, six glowing app tiles, a neon-green "All hooks active" pill and an orange keycap → a white editorial card of six **ruled rows** (Cormorant name left, tracked caps right). The wave's tile lift (y −8, scale 1.04, gold border + glow) → **a short gold rule drawn under the row name** with a 5 % warm ground and a −6 px lift: an editorial mark instead of a hover state. Wave cadence compressed 0.45 s → 0.35 s to leave room for the key press inside the same 4.8 s window |
| 03 | `scene-demo.html` | **the typewriter** (proxy tween, 46 characters over 1.15 s — v1 typed 87 over 1.7 s); the spellcheck-mark reveal; **the F9 badge spring `back.out(1.8)`** then the mechanical press (scale 0.92 at 0.08 s); **the 0.9 s light sweep** (v1: `x 0→1100`, `power1.inOut`; v2: `x 0→1150`, same ease); the sheet-out / next-in handoff; Ken Burns 1.0 → 1.02 | a fake Windows desktop, tray icon, "Stet Sentinel HUD", simulated Notepad and a toast → **a manuscript sheet**: "The paragraph as written", the sentence set at 54 px Cormorant, red wavy underlines with italic corrections above each error (the app cover's own proofing idiom), a footer rail "66 characters · one chunk", and `F9 / Press F9 to review`. The fake editor's in-place text morph was **dropped, not faked**: after the sweep the sheet gives way to the real Review window, which is the same correction shown by the product itself |
| 04 | `scene-main-ui.html` | **v1's 3D plate entrance** — `{opacity 0, scale 0.94, y 35, rotateX 6}` → 0, 0.8 s `power3.out` (v1 applied it to its invented workspace card; here to the genuine capture's mat); layered headline rise + stagger; Ken Burns on the plate | invented workspace shell, fake model name, template chips, a chat input, a cursor glide with click ripples and an "Accept and Paste ⏎" button → a left column of type (eyebrow, two-line headline, deck, three ruled features, `Settings → Writing`) and the **real Writing-settings capture** in a white mat with a 3 px gold rail beside it |
| 05 | `scene-correct.html` | waterfall headline at v1's values (y 40, x −15, 0.75 s, 0.15 stagger); row stagger at 0.45; **the cascading highlight wave** down the four rows, each reverting except the last | dark mode selector, four dark cards, an orange "Deep Polish" pill → `Correct. / Rewrite. / Polish.` at 132 px with the third line italic bronze, and four ruled rows with gold numerals. The wave's card tint + scale pop → a warm 7 % ground, a **3 px gold bar drawn at the row's left edge** (scaleY) and the row's name inked to `#382423`. v1's updating "Mode: …" badge is gone — it needed a UI badge; the gold bar carries the same information |
| 06 | `scene-privacy.html` | headline lines at v1's offsets (y 35, x −15, 0.8 s, 0.15 stagger); sub at 0.65; label at 0.85; **panel entrance x +50 / scale 0.95** at 0.25 (0.85 s); row stagger from x 20; **the masking beat** — what is removed gets struck out | dark three-step panel with green-glow status text and a breathing shield icon → a white card headed `Your machine / ~~Cloud~~`, three numbered steps on 4 px gold connectors, and an honest note: correction stays on this machine, downloads and updates can use the network. The token-masking animation → a 2 px `#b44332` line drawn through CLOUD at 1.55 s |
| 07 | `scene-logo-close.html` | the mirror of 01, same phases and eases, plus **the CTA spring `back.out(1.5)`** (y 20, scale 0.9), url fade at 1.7, idle hover at 1.9; host faded 35.8 → 36.65 so the last frames return to bare paper | tan gradient "DOWNLOAD NOW ➔" pill with a glow → a **`#382423` ink plate** "Download for Windows" with a separate 92 px arrow cell behind a 1 px `rgba(253,251,247,0.22)` divider and a champagne arrow; mono "OPEN SOURCE · 100% PRIVATE" → `github.com/AmrZriek/Stet` |
| bg | `background.html` | the ambient **breathing** on even periods (v1: 6.154 / 4.615 / 9.23 s; v2: 9.23075 × 4 and 6.153833 × 6), always-on, looping exactly | paper gradients + 3.8 % cotton tooth; the 65-particle canvas, the perspective grid and the dark vignette are gone — they are the sci-fi layer |
| root | `index.html` | **the seven windows exactly** (0.0–4.2, 3.6–8.4, 8.0–15.8, 15.4–23.6, 23.2–28.0, 27.6–32.4, 32.0–36.923); v1's directional host transitions (x ±25 for 2 / 5 / 6, y ±20 for 3 / 4, scale for 1 / 7) at v1's absolute times; v1's six audio ducking dips | no dark ground, no glow, no grid; the frame, the running head and the brackets are added above the scenes |

Nothing from v1's fabricated UI survives in any form: no window chrome, no traffic lights, no
tray, no HUD, no toast, no invented buttons, no invented model names. Neither do the 21 designed
1920×1080 plates in v1's `media/`.

## 2. The design system, as built

All values are the brand tokens; no per-instance hex was invented.

| Role | Value | Where |
|---|---|---|
| Paper ground | `#fdfbf7` | the whole frame, edge to edge, every frame |
| Card surface | `#ffffff` | sheets, mats, badges |
| Ink / secondary / muted | `#1a1a1a` / `#4a4a4a` / `#70695f` | headlines / taglines / captions, folios, kinds |
| Gold / light / dark | `#a68d71` / `#dfc196` / `#796244` | brackets, rules, ticks, numerals / CTA arrow / eyebrows, captions, corrections |
| Plate ink | `#382423` | the CTA plate, drawn row names |
| Hairline | `#e6e0d4` | every structural line |
| Correction red | `#b44332` | wavy underlines, the CLOUD strike |
| Display | Cormorant Garamond 300 / 400 / 500 | headlines, wordmark, row names |
| Micro-caps | Montserrat 400 / 500 / 600 at 0.16 em | eyebrows, captions, labels, folios |

Paper is composed, not filled: base + white radial from the top-left (980 × 620 at 13 % −12 %) +
a gold wash at the bottom-right (760 × 480 at 106 % 112 %, α 0.13) + a 3.8 % SVG `feTurbulence`
tooth in `multiply` behind all content, so the captures get no grain over them.

**Frame, measured in the delivered file** — 2 px hairline at 30 px inset (rows 30–31), L-brackets
34 × 34 with 4 px arms starting at x / y = 58 and 1862, i.e. 26 px inside the hairline. Calibrated
the way the site's 1 px / 14 px rule has to be at 1920: a literal 1 px line downsamples to 0.45 px
and disappears, so the geometry is authored for the size it is seen at.

## 3. The genuine captures

| File in this project | Copied from | SHA-256 | Where it appears |
|---|---|---|---|
| `assets/img/review-complete.jpg` (760 × 560) | `D:/Projects/Software/Stet/assets/screenshots/review-complete.jpg` | `0b8044ef696787…aa3637c` | Scene 03, 11.5–15.1 s, native size in a 26 px white mat, `Fig. 01 · Real capture — Review` |
| `assets/img/writing-settings-clean.jpg` (760 × 560) | `…/assets/screenshots/writing-settings-clean.jpg` | `770e927ea9f980c4…de982048` | Scene 04, 15.7–23.2 s, native size in a 26 px white mat, `Fig. 02 · Real capture — Settings` |

Both files are byte-identical to the source images (verified above with `sha256sum`). Nothing is
graded, tinted, cropped, sharpened or filtered; each is a plain `<img>` in a matted box, and the
only transform is a 1.0 → 1.02 Ken Burns over the hold.

Considered and **not** used: `assets/fresh/stet-v2-native-*.png` — the folder's own README records
that both carry the automation cursor and that the review capture predates a diff-colour fix; the
models capture also shows the owner's local model and server paths, which is not something a
public promo should publish. `review.jpg` is the pre-correction window ("No correction yet"), so
it proves nothing; `stet-v2-hero/before-after/writing-modes.png` are designed plates, not captures.

## 4. Deliverables

| File | Bytes | Video | Audio |
|---|---|---|---|
| `stet-promo-paper-v2.mp4` | 6,629,514 (6.63 MB) | H.264 High, 1920×1080, `yuv420p`, 30/1, 1,108 frames, 1.30 Mb/s | AAC LC, 48 kHz, stereo, 128.9 kb/s |
| `stet-promo-paper-v2.webm` | 3,506,690 (3.51 MB) | VP9 Profile 0, 1920×1080, `yuv420p`, 30/1 | Opus, 48 kHz, stereo |
| `stet-promo-paper-v2-poster.webp` | 89,772 (0.09 MB) | WebP, 1920×1080, still from t = 19.4 s | — |

`ffprobe` (trimmed of tags and dispositions):

```
### stet-promo-paper-v2.mp4
 stream 0  h264  High      1920x1080  yuv420p  30/1  nb_frames=1108  bit_rate=1298216
 stream 1  aac   LC        48000 Hz  2ch                         bit_rate=128937
 format    duration=36.933333  size=6629514  bit_rate=1435995

### stet-promo-paper-v2.webm
 stream 0  vp9   Profile 0 1920x1080  yuv420p  30/1
 stream 1  opus            48000 Hz  2ch
 format    duration=36.941000  size=3506690  bit_rate=759414

### stet-promo-paper-v2-poster.webp
 stream 0  webp            1920x1080  yuv420p
 format    size=89772
```

`mp4` 36.933333 s against the project's 36.923 s: the encoder writes 1,108 frames at 30 fps,
which is 36.933 — the 10 ms is the frame grid, not a retime. `webm` reads 36.941 s, the Opus
pre-skip rounding.

Loudness: **−14.3 LUFS** integrated, true peak **−3.8 dBFS** (mp4) / **−4.6 dBFS** (webm). That is
v1's bed at v1's 0.9 gain with v1's ducking; nothing was re-mastered.

## 5. Verification actually run

**`npx hyperframes@0.8.210 check --json` → `ok: true`, 0 errors.** Remaining warnings, all
deliberate:

- `audio_volume_tween_overrides_gain` — v1's mix is a `data-volume="0.9"` bed plus absolute
  GSAP volume tweens (0.72 / 0.9) at the six transitions. Kept as v1 wrote it.
- `first_frame_empty` — frame 0 is bare paper **because the loop contract requires it**: state at
  t=0 must equal state at 36.923, so the title cannot be pre-composed. The poster covers the
  thumbnail case.
- 2 × `line_unread` — the typed proof sentence (11 words on screen 1.7 s) and "Press F9 to review"
  (1.35 s). Holding them longer would move the picture off v1's whooshes; the same warning
  shipped in the v1 project and in take 1.

**Pixel probes on the delivered MP4** (Pillow, frame at 19.4 s):

| Probe | Result |
|---|---|
| Paper at (960, 4) — 4 px from the top | `(252, 250, 246)` |
| Paper at (960, 1075) — 5 px from the bottom | `(251, 249, 245)` |
| Paper at (4, 540) and (1915, 540) | `(252, 250, 246)` / `(251, 249, 245)` |
| Hairline rows 30 and 31 at x = 700 | `(228, 221, 214)` / `(229, 222, 215)` — `#e6e0d4` after decode |
| Four L-brackets at (60, 60), (1858, 60), (60, 1018), (1858, 1018) | `(167,139,114)` `(157,140,121)` `(171,137,109)` `(168,137,110)` — `#a68d71` |

No frame has a dark band, a black gutter or a paper gap: the ground is painted by the ambient
composition at every edge, and the frame and brackets are drawn above every scene.

**Loop contract.** Decoded the delivered MP4 at 0.10 s and at 36.80 s and compared:
**mean absolute difference 0.178 / 255, max 23, 0.0056 % of pixels differ by more than 8** — the
residual is H.264 noise on an identical image. Both frames are warm paper, hairline frame, four
brackets, nothing else. The ambient washes end on their start value because both periods divide
36.923 exactly.

**Audio.** Decoded the delivered MP4's track to 8 kHz mono and cross-correlated its high-frequency
envelope against `assets/audio/bgm.wav`: **best lag 0 frames at 20 ms resolution, correlation
0.9864** — the bed is the same music at the same offsets, not a re-score and not a retime. The six
whooshes peak at 3.68, 8.04, 15.48, 23.28, 27.68 and 32.08 s in the bed itself — 0.13 s after
v1's 3.55 / 7.95 / 15.35 / 23.15 / 27.55 / 31.95 transition times, which is where a whoosh swell
peaks when it is triggered on the beat. The visual cuts are still at those times.

**Frames looked at.** Eighteen frames were decoded from the delivered MP4 (0.3, 0.9, 1.6, 2.4,
5.6, 7.0, 9.0, 10.4, 13.0, 16.2, 19.4, 24.0, 25.2, 28.6, 30.6, 33.4, 34.8, 36.8) and four from the
WebM, and **fourteen of the MP4 frames plus the WebM at 19.4 s and the poster were reviewed with
`vision_analyze`**, several of them cropped for detail. Confirmed in the delivered files: warm
paper to the very edge at 0.3 s and at 36.8 s; the hairline and all four brackets present in
every body frame; Cormorant display intact and unclipped (title, "Fix typos / in any app",
"See Stet in Action", "Full Control / Main UI Workspace", "Correct. / Rewrite. / Polish.",
"Your words / never leave / your machine."); the badge mid-pop at 0.3 s and fully assembled at
1.6 s; the sentence caught mid-word ("…yesterda") at 9.0 s, proving the typewriter; the light
sweep and both proof idioms at 10.4 s; the real Review window sharp in its mat at 13.0 s; the
gold rule under the walked row at 5.6 s; the CLOUD strike in rust at 30.6 s; the ink plate with
its arrow cell at 34.8 s; bare paper at 36.8 s. No invented UI appears in any frame of either
file. VP9 (CRF 32) held the 2 px hairline, the tracked caps and the paper gradient with no visible
blocking, ringing or banding.

**Poster.** 1920×1080 WebP q90 from the Full Control beat at 19.4 s: headline, three feature rows
and the real Writing-settings capture. Mean 202 / 201 / 198 with σ 93.3, so it is a full-toned
image, not a near-blank frame.

## 6. What I could not verify, and two honest notes

- **I did not listen to the audio.** The claims about the bed and the whooshes are measurements
  (lag-0 envelope correlation, swell peaks, −14.3 LUFS), not an audition.
- **Playback in a browser was not tested.** Nothing is wired into the site (the brief forbids
  touching it), so autoplay, muted-loop and poster behaviour on the real page are unverified.
- **VP9 stream metadata**: `ffprobe` reports no `nb_frames` for the WebM streams; the 36.941 s
  duration and a frame-by-frame review are the evidence, not a frame count.
- **The paper is about 2/255 darker after decode.** The composition renders `#fdfbf7` exactly, but
  limited-range 4:2:0 cannot carry it losslessly: the delivered files decode to `(251, 249, 245)`.
  Invisible in practice, not byte-exact.
- **The poster is a page, not a thumbnail.** At feed size its small caps and the screenshot go to
  texture; it is a substantive frame, not an optimised YouTube thumbnail.
- **One cadence was compressed.** v1 walked its six scene-02 tiles 0.45 s apart; here it is 0.35 s,
  because the same 4.8 s window also has to hold the keycap press. Everything else in scene 02
  keeps v1's offsets.
- **Scene 04's headline direction was reversed** (v1 entered its title from above at y −20; the
  paper build enters from below at +24). The waterfall cadence is v1's; the direction follows the
  paper grammar used in the other body beats.

## 7. Reproducing

```
cd source/promo
npx --yes hyperframes@0.8.210 check
npx --yes hyperframes@0.8.210 render --fps 30 --quality delivery --format mp4 -o ../../work/master.mp4

ffmpeg -i ../../work/master.mp4 -c:v libx264 -preset slow -crf 23 -pix_fmt yuv420p -profile:v high \
       -level 4.0 -g 30 -keyint_min 30 -sc_threshold 0 -c:a aac -b:a 128k -movflags +faststart \
       ../../stet-promo-paper-v2.mp4
ffmpeg -i ../../work/master.mp4 -c:v libvpx-vp9 -crf 32 -b:v 0 -row-mt 1 -cpu-used 2 \
       -tune-content screen -c:a libopus -b:a 96k ../../stet-promo-paper-v2.webm
ffmpeg -ss 19.4 -i ../../work/master.mp4 -frames:v 1 -c:v libwebp -quality 90 \
       ../../stet-promo-paper-v2-poster.webp
```

Editable source: `source/promo/` — `index.html` (tokens, paper frame, running head, seven hosts,
audio, root transitions), `compositions/` (one file per scene plus `background.html`),
`assets/fonts`, `assets/img` (the two captures), `assets/audio/bgm.wav`, `STORYBOARD.md`.
Take 3 is an edit here, not a rebuild: every scene's copy and timings are readable in its own
file, and the design tokens live in one `:root` block.
