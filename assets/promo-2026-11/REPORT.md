# Stet promo — Editorial Warmth / paper restyle

`promo-2026-11` · produced 2026-11-15 · 1920×1080 · 30 fps · 36.933 s

The old cut was dark-on-black with a cosmic title card. This is the same film, same cut
points, same audio, rebuilt so that every designed frame is paper: `#fdfbf7` ground, a 2 px
hairline frame, four gold L-brackets inside it, Cormorant Garamond display type and Montserrat
micro-caps. The only dark objects left in the film are the two real Stet application captures,
which sit untouched inside white mats — the Business Card contrast (dark machine, paper page).

---

## 0. Which cut was restyled, and why

The brief nominates `assets/legacy/v1/assets/img/stet_promo.mp4` as the source master, with
`assets/adapted/stet-promo-adapted.mp4` as "a lighter equivalent cut". Having inspected both,
the legacy master contains **no real application footage at all**. Its UI frames are designed
mockups: invented chrome ("Windows Desktop Shell", macOS traffic lights), invented panels
("Stet Sentinel HUD", "Universal Desktop Hooks"), a model name, and a simulated Notepad. There
is also no editable source for it — only a baked MP4 and a handful of PNGs.

The adapted cut is the same 36.933 s with the same seven cut points, and it carries the two
genuine V2 captures (`review-complete.jpg`, `writing-settings-clean.jpg`) inside a HyperFrames
source project. Since the hard constraint is that real app footage must survive untouched —
and repainting a mock would have meant inventing screens and captioning them "real capture" —
**the adapted cut is the base**. Every beat, timing and line of copy from it is preserved.

Both captures are byte-identical to the originals (SHA-256 verified, §6).

---

## 1. The design system, as built

All values are the brand tokens. Nothing was invented and no per-instance hex was introduced.

| Role | Value | Where it appears |
|---|---|---|
| Paper ground | `#fdfbf7` | the whole frame, edge to edge |
| Card surface | `#ffffff` | app cards, document sheet, screenshot mats |
| Ink | `#1a1a1a` | headlines, app names |
| Secondary ink | `#4a4a4a` | taglines, subline |
| Muted ink | `#70695f` | folio, running head, row kinds, notes |
| Gold | `#a68d71` | L-brackets, rules, dots, connectors, rail, numerals |
| Champagne | `#dfc196` | CTA arrow only |
| Bronze ink | `#796244` | readable gold text: eyebrows, captions, corrections |
| Plate ink | `#382423` | the CTA plate only |
| Hairline | `#e6e0d4` | every structural line |
| Correction red | `#b44332` | wavy underlines (the app-cover red) |
| Display type | Cormorant Garamond 300 / 300 italic / 400 / 500 | headlines, wordmark, card row names |
| Text type | Montserrat 400 / 500 / 600 | body, micro-caps at 0.16 em |

Paper is composed the way the site composes it, not filled flat:

- base `#fdfbf7`;
- a white radial from the top-left (`980×620 at 13% -12%`), so the ground warms toward the
  bottom-right rather than sitting dead flat;
- an Archival Gold wash at the bottom-right (`760×480 at 106% 112%`, `rgba(166,141,113,0.13)`);
- a 3.8 % cotton tooth — SVG `feTurbulence`, `multiply`, sitting **behind** all content so the
  app screenshots get no grain over them.

Cormorant dropped to 300 for every headline, which is a real change of voice from the old
700-weight sans: the authority now comes from the serif and the space around it.

## 2. The frame (measured, not eyeballed)

| Element | Value in the 1920 canvas | Effective at 860 CSS px |
|---|---|---|
| Hairline frame | 2 px `#e6e0d4`, inset 30 px | 1 px |
| L-brackets | 34 × 34 px, 4 px arms, `#a68d71` | 15 × 15 px, ~2 px arms |
| Bracket inset | 26 px inside the hairline (58 px from canvas edge) | ~12 px |
| Bracket corner radius | 0 (square) | — |

That calibration is deliberate: the site's own rule is a 1 px hairline with 14 px gold
L-brackets, 2 px arms, inset 9–14 px. At 1920 a literal 1 px line downsamples to 0.45 px and
disappears, so the geometry is authored at the size the video will actually be seen.

The frame is **persistent** for all 36.9 s, including the two cards — it is the print border,
present on every page, so no scene can ever show a dark or empty edge.

A running head (`Stet | 2` · `LOCAL WRITING FOR WINDOWS`) and a bottom-right folio (`0X / 07`)
appear only over the body beats, absent on the title and end cards, exactly as before.

## 3. Beat by beat

Times are absolute; the scenes still overlap by 0.15 s at the cuts, and each scene's content is
faded out before the next scene's paper takes over, so every transition is content-out /
content-in on continuous paper. No wipe, no flash, no dark dip.

| # | Beat | Was | Now |
|---|---|---|---|
| 01 | 0.00–3.75 · title | near-black ground, cosmic glow, star field, orbit rings, heavy sans "Stet" in white | paper; three faint gold concentric rings as an archival watermark that breathes and turns 2.4° over the beat; chevron monogram in `#796244`; "Stet" in Cormorant 500 at 174 px; `OFFLINE · PRIVATE · LOCAL` in bronze micro-caps. **Fully composed at frame 0** — only a 1.8 s settle moves, so the first frame is a finished card |
| 02 | 3.60–8.05 · fix typos in any app | rounded dark panel, six glowing app tiles, neon-green "All hooks active" pill, orange keycap | white `.editorial-card` on paper: `WHERE YOU WRITE` + an F9 keycap, then six **ruled rows** (Cormorant name left, micro-caps kind right), `SELECTION IN · REVIEW OUT` on the bottom rail. Headline "Fix typos" roman / "in any app" italic at 132 px, gold rule, two-line micro-caps deck |
| 03 | 7.90–15.45 · see Stet in action | dark Notepad chrome with a fake file name, then a dark screenshot floating on black | a **manuscript sheet**: white card, `THE PARAGRAPH AS WRITTEN`, the sentence set in 56 px Cormorant with the three errors given red wavy underlines and italic corrections above them (`received`, `the`, `is`) with a 2 px gold tick — the app cover's own proofing idiom. At 9.7 s it is replaced by the real Review capture in a 26 px white mat, captioned `FIG. 05 · REAL CAPTURE — REVIEW WINDOW`. An `F9 / PRESS F9 TO REVIEW` rail sits under the sheet |
| 04 | 15.30–23.25 · full control | dark workspace mock with a fake model name and a dark settings card | left column: eyebrow, two-line headline (roman / italic), micro-caps deck, then **three ruled feature rows** with gold numerals. Right: the real Writing-settings capture in a white mat, revealed by a clip from the left, with a 150 px gold rail standing beside it and a `WRITING PANEL` figure caption |
| 05 | 23.10–27.65 · strengths | dark mode selector, four rows, orange-tinted "Deep Polish" pill | `Correct. / Rewrite. / Polish.` at 132 px, third line italic bronze; four ruled rows, gold numerals `01–04`, Cormorant names, `THREE STRENGTHS · CUSTOM INSTRUCTIONS` beneath |
| 06 | 27.50–32.08 · privacy | dark three-step panel, green-glow status text | white card: `YOUR MACHINE` / ~~`CLOUD`~~ header, three numbered steps joined by 4 px gold connectors, and a ruled note that correction stays local while downloads and updates may use the network |
| 07 | 31.93–36.933 · close | tan gradient pill "DOWNLOAD NOW" | square ink plate `#382423`: `DOWNLOAD FOR WINDOWS` in Montserrat 600 / 0.1 em with a separate 96 px arrow cell behind a 1 px `rgba(253,251,247,0.22)` divider, champagne arrow. Holds to the last frame — no fade to blank |

Motion was re-voiced to the site's grammar: `power3.out` / `power2.out` rises of 10–30 px, one
hairline draw, one clip reveal, no bounce, no scale pops, no rotation except the watermark.
The `back.out` key-press bounce of the old cut is gone; the F9 key now presses with a flat
0.92 → 1 in 0.22 s.

## 4. Deliberately left alone

- **The two application captures.** Not graded, not tinted, not re-rendered, not cropped,
  not sharpened. They are placed at native size (760×560) inside a white mat with a hairline
  and a plate-lift shadow, and the only transform applied is a 1.0 → 1.02 ken-burns over the
  hold, the same move the previous cut used. SHA-256 of the assets is unchanged and a
  decoded-frame comparison is in §6.
- **The audio.** Same bed, same eleven SFX cues at the same times, same `data-automation`
  volume map, same master chain (+10 dB lift, true-peak ceiling −2 dB). Only the container
  codecs changed (AAC 128 k / Opus 96 k). Measured −20.1 LUFS / −2.8 dBTP, identical to the
  adapted master.
- **The cut points, scene lengths and running order.** Scene boundaries are unchanged to the
  millisecond, which is why the SFX still land on their pictures.
- **The copy.** Every line is the adapted cut's line. The only additions are the `FIG. 05`
  figure captions, the `THE PARAGRAPH AS WRITTEN` sheet caption, `PRESS F9 TO REVIEW`, and
  `SETTINGS → WRITING` (the source's `>` became an arrow). One line ("Global hotkey · F9 & F10
  · No plugins") is broken at its middle dot onto two lines so it does not wrap on a word.
- The `Stet | 2` lockup and the `0X / 07` folio keep their original reading.

## 5. Deliverables

| File | Bytes | Container | Video | Audio |
|---|---|---|---|---|
| `stet-promo-paper.mp4` | 6,459,287 (6.46 MB) | MP4 | H.264 High, 1920×1080, yuv420p, 30/1, 1,108 frames, 1.26 Mb/s | AAC LC, 48 kHz, stereo, 127.5 kb/s |
| `stet-promo-paper.webm` | 4,054,541 (4.05 MB) | WebM | VP9 Profile 0, 1920×1080, yuv420p, 30/1, 1,108 frames, 878 kb/s total | Opus, 48 kHz, stereo |
| `stet-promo-poster.webp` | 90,768 (0.09 MB) | WebP | 1920×1080, still from t = 19.4 s | — |

`mp4` duration 36.933333 s, `webm` 36.941000 s (container rounding of the Opus pre-skip).

Raw `ffprobe` (trimmed of disposition/tags):

```
### stet-promo-paper.mp4
 stream 0  h264  High  1920x1080  yuv420p  30/1  bit_rate=1262830
 stream 1  aac   LC    48000 Hz  2ch      bit_rate=127502
 format    duration=36.933333  size=6459287  bit_rate=1399123

### stet-promo-paper.webm
 stream 0  vp9   Profile 0  1920x1080  yuv420p  30/1
 stream 1  opus  48000 Hz   2ch
 format    duration=36.941000  size=4054541  bit_rate=878057

### stet-promo-poster.webp
 stream 0  webp  1920x1080  yuv420p
 format    size=90768
```

Reproducible source is in `source/promo/` (HyperFrames 0.8.210 pinned in `package.json`):

```
npx --yes hyperframes@0.8.210 render --fps 30 --quality delivery --format mp4 -o ../../work/master.mp4
ffmpeg -i work/master.mp4 -c:v libx264 -preset slow -crf 23 -pix_fmt yuv420p -profile:v high \
       -level 4.0 -g 30 -keyint_min 30 -sc_threshold 0 -c:a aac -b:a 128k -movflags +faststart \
       stet-promo-paper.mp4
ffmpeg -i work/master.mp4 -c:v libvpx-vp9 -crf 32 -b:v 0 -row-mt 1 -cpu-used 2 \
       -tune-content screen -c:a libopus -b:a 96k stet-promo-paper.webm
```

## 6. Verification actually run

**`hyperframes check`** — `ok: true`, **0 errors**. Warnings: 8 lint (single-file composition,
nested timeline sections — the same structural warnings the previous project carried) and 3
craft (two `line_unread`, one `text_below_floor`), itemised in §7.

**Pixel probes on decoded output** (Pillow, both files, several timestamps):

| Probe | Result |
|---|---|
| Paper at (960,12) | `#fdfbf7` = `(253,251,247)` in the render; `(251,249,245)` after H.264/VP9 decode |
| Pixel at (1,960) — 1 px from the left edge | paper, not black, on every sampled frame |
| Hairline | rows/cols 30–31, colour `(230,224,212)` = `#e6e0d4` exactly |
| Bracket pixel | `(166,141,113)` = `#a68d71` exactly |
| Bracket arm | x 58→91 and y 58→91, 4 px thick — 26 px inside the hairline |

**App footage integrity.**

- SHA-256 of both asset files is identical to `assets/adapted/source/promo/assets/img/`
  (`0b8044ef…` and `770e927e…`).
- Decoded the delivered MP4 at 12.6 s and 19.4 s, located each capture, resampled to
  760×560 and compared with the original JPEG: **Pearson r = 0.972 (review) and 0.984
  (settings)**, mean absolute difference **4.8 / 5.1 of 255**, per-channel means within
  1.3 levels of the source. The residual is H.264 plus resampling; there is no tint,
  grade, filter or overlay on either capture. No CSS filter or blend touches them — they are
  plain `<img>` in a matted box.

**Frames looked at.** Eleven frames were decoded from each delivered file with `ffmpeg` at
0.2, 2.2, 5.0, 7.4, 9.6, 13.4, 19.8, 25.4, 29.2, 35.4 and 36.8 s, and reviewed with
`vision_analyze` — nine frames from the MP4 and eight from the WebM, individually and as 2×2
contact sheets. Every frame was checked for: paper to the edge with no dark band, brackets
inside the hairline, real serif display type, clipping at the frame or card, and codec damage
on hairlines and on the dark captures. No clipping and no dark edge was found in any frame of
either file; VP9 at CRF 32 held the hairlines and the red wavy underlines without visible
blocking.

**Poster.** 1920×1080 WebP at quality 90 taken from the Full Control beat at 19.4 s — headline,
three feature rows and the real Writing-settings capture. Mean channel values 202/201/199 with
σ 91.6, so it is a full-toned image, not a near-blank frame; reviewed at 860 px, where the
headline, feature list, caption and URL all read and the screenshot still reads as a real
settings window.

**First frame at 860 px.** Frame 0 was downsampled to 860 and reviewed: a complete title card —
monogram, wordmark, tagline and badges all present, brackets visible, nothing clipped. There is
no blank or loading frame at the head of the film.

**Audio.** `ebur128`: integrated **−20.1 LUFS**, true peak **−2.8 dBFS** — the adapted master's
measured values, so the film sits on the page at the same loudness as before.

## 7. What I could not verify, and the two honest departures

- **The paper is 2/255 darker after decode.** The composition renders `#fdfbf7` exactly (probed
  on the snapshot PNG), but limited-range 4:2:0 YUV cannot carry it losslessly: the delivered
  files decode to `(251,249,245)`. Against a `#fdfbf7` page that is a 0.8 % step across the
  video's edge — invisible in practice, but it is not byte-exact, and a full-range encode would
  have risked looking washed out in players that ignore the flag, so standard limited range was
  kept.
- **Two pacing warnings are inherited on purpose.** `line_unread` fires on the typo sentence
  (on screen 1.20 s) and on `PRESS F9 TO REVIEW` (0.97 s). Holding them longer would move the
  picture off the existing SFX cues, which the brief asked to keep; the previous cut shipped
  with the same warning.
- **`text_below_floor`** lists 14 labels under 28 px, the smallest 26 px (the card's bottom
  note). These are tracked micro-caps, deliberately quieter than body copy; 26 px in a 1920
  frame is 11.6 px at the 860 px display size, which is legible for uppercase labels.
- **Playback in a browser was not tested** — the assets are not wired into the site (the brief
  forbids touching it), so autoplay, muted-loop and poster behaviour on the real page remain
  unverified.
- One vision pass read the end-card URL as `AMZRIEK` at 900 px; a second pass on a 2× zoom
  reads `GITHUB.COM/AMRZRIEK/STET`, matching the source exactly. Flagging it only because the
  first read disagreed.

## 8. Files

```
promo-2026-11/
  stet-promo-paper.mp4      6.46 MB
  stet-promo-paper.webm     4.05 MB
  stet-promo-poster.webp    0.09 MB
  REPORT.md
  source/promo/             editable HyperFrames project (index.html, fonts, captures, bed, sfx)
  work/                     render master, probes, extracted frames
```
