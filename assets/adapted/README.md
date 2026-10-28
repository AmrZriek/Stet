# Stet 2 — adapted cover and promo

The v1 cover and 37-second promo, rebuilt in the Stet 2 visual language. The
old composition, wording and cut points are preserved; only v1-only product
claims were updated to match the V2 app.

## Files

| Path | What it is |
| --- | --- |
| `cover-1920x1080.png` | 16:9 cover, 1920×1080 |
| `cover-1280x640.png` | 2:1 cover, 1280×640 |
| `stet-promo-adapted.mp4` | 1920×1080, 30 fps, H.264/AAC, 36.933 s |
| `source/cover/render_cover.py` | Cover renderer (Pillow, drawn at 2× and downsampled) |
| `source/promo/` | Editable HyperFrames project (HTML + GSAP timeline) |
| `source/promo/index.html` | The whole promo: seven scenes, chrome, audio cues |
| `source/promo/assets/img/` | Real V2 screenshots used in the film |
| `source/audio/make_bed.py` | Procedural music-bed source |
| `source/promo/assets/sfx/CREDITS.md` | SFX attribution |

## Promo beats

| Time | Beat |
| --- | --- |
| 0.00 | Cosmic intro / Stet title |
| 3.57 | Fix typos in any app |
| 7.93 | See Stet in Action — Notepad selection → Review |
| 15.30 | Full Control · Main UI Workspace |
| 23.10 | Correct. Rewrite. Polish. — three strengths + custom instructions |
| 27.50 | Your words never leave your machine. |
| 31.93 | Outro — Download for Windows |

The four requested beats are **0.00, 3.57, 7.93 and 15.30**. The strengths,
privacy and outro sections carry over the old promo's full arc and its cut
points. Scene windows overlap by 0.15 s around each cut, so a scene can be
visible a few frames before its beat time:

`intro 0–3.75 · hook 3.6–8.05 · demo 7.9–15.45 · control 15.3–23.25 ·
strengths 23.1–27.65 · privacy 27.5–32.08 · outro 31.93–36.933`

## Cover

Both sizes are separate layouts, not scaled copies. The mark sits left inside
two quiet orbits; the headline, badge row and correction window sit right.
Type is Georgia for display, Segoe UI for body and Cascadia Mono for labels.
The V2 palette is `#0a0b0d` ground, `#1a1b1b` paper, `#e0ad78` accent.

Re-render both covers from the repository root:

```powershell
python assets/adapted/source/cover/render_cover.py
```

The script asserts text and window fit before saving, so a clipped headline
fails the build instead of shipping.

## Promo

Re-render from `assets/adapted/source/promo`:

```powershell
# FFmpeg is not on PATH on this machine; add its bin directory first.
$env:PATH = "C:\Users\Amrzr\AppData\Local\Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-9.0.2-full_build\bin;" + $env:PATH

npm run check
npx --yes hyperframes@0.8.210 render --fps 30 --quality delivery --format mp4 -o ../../stet-promo-adapted.mp4
```

`package.json` pins HyperFrames 0.8.210, so the render is reproducible. Call the
pinned `npx` directly rather than `npm run render -- …`: npm 11 parses
`--format` as its own config flag and exits before the render starts. Preview
with `npm run dev`; inspect frames with:

```powershell
npx hyperframes snapshot --at "1.8,5.5,11.5,19,25.5,29.5,34.5" --no-end
```

To rebuild the music bed (run from the repository root):

```powershell
python assets/adapted/source/audio/make_bed.py
```

### Picture

- 1920×1080, 30 fps, H.264 High, yuv420p, 1,108 frames.
- Real V2 captures: `review-complete.jpg` for the demo and
  `writing-settings-clean.jpg` for the workspace beat. No v1 chrome.
- Fonts are read from `source/promo/assets/fonts/` at render time. Those files
  are Microsoft system fonts (Georgia, Segoe UI, Segoe UI Semibold) plus
  Cascadia Mono; they are git-ignored because they are not redistributed with
  this repository. Copy them from `C:\Windows\Fonts` before re-rendering.
  GSAP is vendored locally.
- Stars are generated from a seeded PRNG, so every render is identical.

### Sound

- **Music bed:** synthesized locally, 36.933 s, 48 kHz stereo. A minor 9 →
  F major 7 → C major 9 → G6 → A minor 9, built from sine/triangle partials,
  a soft sub and sparse plucks. No sample library or model is required.
- **SFX:** 11 cues resolved through HyperFrames `media-use` — transition
  whooshes, a title pop, a key press, a review chime and a CTA click. All cues
  in the final mix are bundled HyperFrames UI sounds. A CC BY whoosh
  (`whoosh-short.mp3`, Brsjak) remains in the source folder but is not used;
  its attribution is in `source/promo/assets/sfx/CREDITS.md`.
- **Mix:** the bed is automated down at each cut (0.34 → 0.18–0.20) so
  transitions sit forward without a ducking compressor. SFX sit at
  0.13–0.26. The master chain is a +10 dB lift into a true-peak limiter at
  −2 dBTP (5 ms lookahead, 120 ms release).

Measured on the delivered file:

| Measurement | Result |
| --- | --- |
| Integrated loudness | −20.1 LUFS |
| True peak | −2.8 dBTP |
| RMS | −23.4 dBFS |
| Clipping | none; no sample at 0 dBFS |
| Silence | only the final 0.88 s fade-out |

That is deliberately quiet for a promo — the bed supports the UI sounds and
copy rather than driving them.

## Verification

```powershell
$ff = "C:\Users\Amrzr\AppData\Local\Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-9.0.2-full_build\bin"

& "$ff\ffprobe.exe" -v error -show_entries format=duration,size `
  -show_entries stream=codec_name,width,height,r_frame_rate,avg_frame_rate,channels,sample_rate `
  -of json assets/adapted/stet-promo-adapted.mp4

& "$ff\ffmpeg.exe" -hide_banner -nostats -i assets/adapted/stet-promo-adapted.mp4 `
  -map 0:a:0 -af "ebur128=peak=true" -f null -

& "$ff\ffmpeg.exe" -ss 11.5 -i assets/adapted/stet-promo-adapted.mp4 `
  -frames:v 1 -y frame-11.5.png
```

Checked: both covers at full size, and rendered frames at 1.8, 5.5, 6.72,
11.5, 19.0, 25.5, 29.5, 34.5 and 36.8 s (the 6.72 s frame confirms the F9
focus ring lands on the keycap). `hyperframes check` passes with 0 errors;
its remaining warnings are the small texture labels inside the UI screenshots
and the deliberately short typo-demo line.

## Deviations from v1

- **Visual language only.** Layout, wording and pacing follow the old cover and
  promo; the chrome, palette, type scale and surfaces are V2.
- **Claims updated for V2 accuracy.** “Zero clipboard touch” / “in-place
  rewrite” became review/copy/replace language, because V2 captures a selection
  and asks before replacing. The v1 model name became “local model”. The four
  modes became three correction strengths plus custom instructions.
- **Privacy copy** now says “No cloud. No account. No API keys.” and notes that
  downloads and updates can use the network.
- **Four-item rhythm preserved.** The strengths beat shows the three built-in
  strengths plus a Custom instructions row, so the old four-mode beat still
  reads as four items.
- **Music** is synthesized rather than a licensed track; SFX come from
  HyperFrames `media-use`.
