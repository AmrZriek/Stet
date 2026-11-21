# Stet promo — V2 integrated rebuild

`promo-v2-integrated` · produced 2026-11-17 · 1920×1080 · 30 fps · 36.933 s

A third answer to the same brief as `promo-2026-11` and `promo-paper-v2/v3`. The paper cuts restyled
the OG film into the cream website language and, in doing so, turned the app into a still photograph
beside a headline. This cut keeps the OG's **integrated, animated UI** and changes its **art
direction to the V2 app**: dark surfaces, amber affordances, real app chrome and live motion. It is
the "recolour the old film" interpretation rather than the "design a new film" one.

## What came from the OG

The source is `archive/stet-v1/marketing/promo-video/`, the editable HyperFrames project behind the
archived `stet_promo.mp4`. Preserved:

- seven beats and their cut points: 0.0 / 3.6 / 7.9 / 15.3 / 23.1 / 27.5 / 31.93;
- the interactive mechanics: a hook wave that walks six app tiles, live typing with spellcheck
  marks, an F9 hotkey pop and mechanical press, a scan line that performs the correction, a toast,
  a walking settings rail, a walking strength selector, a privacy flow with a struck-out Cloud;
- camera and entrance grammar: `power2/3.out` rises, staggered rows, `back.out` on the key press,
  no bounce on headlines;
- the original music bed, the eleven SFX cues at their original times, and the master chain
  (+10 dB lift into a −2 dBTP true-peak limiter).

## What changed

Every mockup is rebuilt as a live, animated **V2 application surface**, not a static image. The two
genuine captures remain, byte-identical, as end-of-beat evidence inside the same window language.

| Beat | OG (V1) | This cut |
| --- | --- | --- |
| 01 | cosmic glow, orbit rings, Archivo Black wordmark | same glow and rings; Segoe UI Bold lockup in the V2 app badge |
| 02 | invented "Universal Desktop Hooks" panel with neon HUD | "Universal hooks" app window, six real app marks, a wave that lifts each tile and updates a green "Active hook" status |
| 03 | fabricated Windows shell, typed typos, laser scan, toast | a V2 **Review** window: Full Correction select, template chips, Removed/Correction/Edited legend, typed sentence, red wavy marks, F9 pop, scan line, live red-strike/green-correction diff with the app's own diff backgrounds, green Ready toast, bone "Replace selection" button |
| 04 | invented workspace shell and model name | animated **Writing settings** window with tabs, strength select, template chips and protected terms; an amber marker walks the three features and back, so the beat never holds still |
| 05 | four dark mode cards | V2 correction-strength selector; an amber bar walks the four modes |
| 06 | dark three-step panel with green glow | V2 local-pipeline card, "Cloud" struck at 29.15 s, pulsing LOCAL status chip |
| 07 | tan gradient CTA pill | bone primary button "Download for Windows" on the dark ground |

Copy was rewritten to V2 truth: review/copy/replace instead of "in-place rewrite" and "zero clipboard
touch"; local model instead of a named V1 model; three strengths plus custom instructions instead of
four modes; "No cloud. No account. No API keys." with the honest note that downloads and updates can
use the network. No "Stet 2" suffix anywhere.

## Design tokens

Taken verbatim from `crates/stet-desktop/web/style.css`: base `#0a0b0d`, frame `#111317`,
panel `#181b20`, raised `#22262c`, field `#0e1013`, rule `#383e46`, rule-soft `#2b3037`, ink
`#f4f5f7`, sub `#d2d6dc`, muted `#b9c0ca`, bone `#d9d2c4`, amber `#e0ad78`, focus `#f5c28c`,
document `#1a1b1b`, document-rule `#52504b`. Diff colours and their quiet backgrounds are also
verbatim: removed `#ee9b91` / `#382725`, corrected `#a8d5a2` / `#26352b`, edited `#a7c7e8` /
`#253441`. Headlines are ink with bone emphasis; amber is confined to affordances (keycaps, rings,
active row markers, focus), exactly as the app uses it. Display is Segoe UI Bold, labels Cascadia
Mono.

## Files

| Path | What it is |
| --- | --- |
| `stet-promo-v2-integrated.mp4` | 5.0 MB, H.264 High, 1920×1080, yuv420p, 30/1, 1,108 frames, AAC LC 48 kHz stereo |
| `stet-promo-v2-integrated.webm` | 2.4 MB, VP9, Opus 96 k |
| `stet-promo-v2-integrated-poster.webp` | 1920×1080 still at 19.4 s (Full Control beat) |
| `source/promo/index.html` | Editable HyperFrames project: all seven beats, tokens, chrome, audio |
| `source/promo/assets/` | Fonts, GSAP, bed, SFX, two genuine captures, app marks |

Both captures are unchanged from `assets/screenshots/`: SHA-256 `0b8044ef…` (review) and
`770e927e…` (settings). Fonts are Windows system fonts copied into the project and git-ignored.

## Reproduce

```bash
cd source/promo
npx --yes hyperframes@0.8.210 check --json
npx --yes hyperframes@0.8.210 render --fps 30 --quality delivery --format mp4 -o ../../stet-promo-v2-integrated.mp4
```

Poster and WebM are encoded from the delivered MP4 with FFmpeg (VP9 CRF 32 / Opus 96 k, WebP q90).

## Verification actually run

- `hyperframes check --json`: `ok: true`, **0 errors**. Structural warnings only: one single-file
  composition and seven nested-section rows, the same warnings the adapted project carries; one
  `text_below_floor` warning for the deliberately small mono labels. Layout and contrast audits ran
  on 9 / 5 samples with no findings.
- Decoded contact sheets from the snapshots and from the **delivered MP4** at nine timestamps, plus
  a full-resolution frame at 12.4 s. No blank frame, no clipped headline, no dark gutter, no
  scene overlap; the diff at 12.4 s reads clearly.
- `ffprobe`: 36.933333 s, 1,108 frames, 1920×1080, H.264/AAC.
- `ebur128` on the delivered track: **−20.1 LUFS** integrated, **−2.8 dBTP** true peak, identical to
  the adapted master.

## Honest limits

- The audio was measured, not auditioned.
- Browser autoplay/loop on the site was not tested; nothing here is wired into the site.
- This is an attempt, not a replacement: the currently published promo is untouched. Wiring this
  file into `Home Website/public/assets/apps/stet/` and the Gumroad cover is a separate decision.

## Revision 2 (2026-11-17), after Amr's review

Three corrections from the first render:

1. **Palette.** Replaced the older `docs/DESIGN.md` values with the app's current CSS custom
   properties. Bone is now the warm headline accent; amber is reserved for interactive
   affordances, and the diff uses the app's real quiet backgrounds. The film no longer reads as a
   generic amber tech promo.
2. **No summoned screenshots.** Both floating evidence images were removed. In the demo beat the
   animated Review window is the only product surface, so nothing pops in over the action buttons.
   The settings beat keeps its window and walking marker instead of revealing a still capture.
3. **Layout.** Fixed the F9 focus ring (it was floating below the keycap), the three-line wrap of
   "Full Control / Main UI Workspace", the settings rail that translated outside the canvas, and
   the row dimming that made the settings panel look disabled. Added motion after 19.2 s so the
   settings beat no longer holds still. `hyperframes check` now reports **0 layout findings**.

## Revision 3 (2026-11-21), design & accuracy pass

- **Beat 05 (`#s-strengths`).** Scoped `#opt-bar` inside `.opt-list` with uniform `118px` rows so the active indicator bar aligns flush with each mode instead of straddling dividers or the panel header; removed trailing dead space under row `04`.
- **Beat 03 (`#s-demo`).** Corrected footer hotkeys from `F6 / F7 / F8` to `F9 review · F10 silent · Shift+F9 rewrite` and cleared stale `Dictation Cleanup` chip activation while `Full Correction` is active.
- **Beat 04 (`#s-control`) & Beat 06 (`#s-privacy`).** Removed the stray outer `#settings-rail` border stripe, aligned `#set-highlight` inside `.set-body` to each row, and converted `#privacy-win` to content-hugging height to remove the empty lower void.
- Regenerated `stet-promo-v2-integrated.mp4` (`4,211,022` bytes, `36.933333 s`), `.webm`, and `-poster.webp`, and inspected decoded MP4 frames.
