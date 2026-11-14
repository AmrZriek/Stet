# Stet cover art

A designed marketing cover for Stet, built as a sibling of the EarGuard cover: a
paper "proofreading notice" rather than a product screenshot. It uses no generated
imagery.

The subject is the product: a selected sentence with one marked correction, and the
app's own caret mark standing at the end of the line like a proofreader's note.

## Placements and files

| Placement | File | Size |
|---|---|---|
| Gumroad cover | `exports/stet-cover-16x9-1280x720.jpg` | 1280 × 720 |
| Gumroad thumbnail / Instagram | `exports/stet-cover-square-1080x1080.jpg` | 1080 × 1080 |
| GitHub social preview | `exports/stet-cover-github-1280x640.png` | 1280 × 640 |
| Website OG / link preview | `exports/stet-cover-og-1200x630.jpg` | 1200 × 630 |
| Website app slideshow (square) | `exports/stet-cover-square-1080x1080.webp` | 1080 × 1080 |
| Wide placements | `exports/stet-cover-16x9.webp` | 1920 × 1080 |

## Masters

Keep these for future edits and larger placements. They are the 2× renders the
platform files were made from.

| File | Size |
|---|---|
| `exports/stet-cover-16x9-2560x1440.png` | 2560 × 1440 |
| `exports/stet-cover-square-2160x2160.png` | 2160 × 2160 |
| `exports/stet-cover-github-2560x1280.png` | 2560 × 1280 |
| `exports/stet-cover-og-2400x1260.png` | 2400 × 1260 |

The GitHub PNG is 95 KB (GitHub's limit is 1 MB). The OG JPEG is 39 KB.

## Where it is used

- Stet website app slideshow: `D:\Photos\Portfolio\Home Website\public\assets\apps\stet\cover-square.webp`.
- Stet website link preview: `D:\Photos\Portfolio\Home Website\public\assets\apps\stet\og-cover.jpg`.
- Gumroad cover and thumbnail: files are ready in `exports/`; attach them in the
  seller editor.

## Copy

- Headline: **A second look / before you send.**
- Sub: Stet marks the spelling and grammar it would change. You decide what to keep.
- Pills: LOCAL MODEL · OFFLINE AFTER SETUP · GPLv3
- Note: Illustrative correction. Compatibility depends on the app.

The claim language matches the Stet site. The app suggests corrections; it does not
promise perfect writing or work in every app, so the cover says "would change,"
"you decide," and "compatibility depends on the app."

## Design

- Paper `#FDFBF7`, ink `#1A1A1A`, gold `#A68D71` / `#796244`, correction red `#B44332`.
- Cormorant Garamond for the headline and wordmark; Montserrat for the small caps.
- The mark is the app's existing SVG wordmark, taken from the Stet site. It is not
  redrawn or recoloured.
- The proof line is typeset, not a fake app window: one sentence, a red wavy
  underline, the replacement written above it, and a hairline rule beneath.
- The wide and strip layouts use two headline lines; the square breaks the second
  line so the poster fills the taller canvas.
- The sub breaks at the sentence stop in the wide and square layouts, so the promise
  sits on its own line; the strip is wide enough to keep it on one.
- The page has a hairline frame, registration ticks, fine paper grain, and a soft
  top-left light so it reads as a printed object.

## Re-rendering

From this folder:

```powershell
node render.mjs
```

The script writes the masters and platform files into `exports/`. It uses the local
Playwright and Sharp install from `D:/Photos/Portfolio/Home Website`; if that
project moves, update `websitePackage` at the top of `render.mjs`. It launches the
installed Chrome and falls back to Edge. No browser download is needed.

For a quick look in a browser, open `cover.html` at the target viewport:

```text
cover.html?variant=wide     1280 × 720
cover.html?variant=square   1080 × 1080
cover.html?variant=strip    1280 × 640
```

## Editing

- Copy lives in `cover.html`.
- Layout and variants live in `cover.css`; the `html[data-variant="..."]` blocks at
  the bottom override the base wide layout.
- Change the source, then re-render. Do not hand-edit the PNG or JPEG exports.

## Assets

- `assets/fonts/` — Cormorant Garamond 300 / 300 italic / 500 and Montserrat
  400 / 500 / 600, from Fontsource (SIL Open Font License).
- The wordmark is inline SVG in `cover.html`; its path matches the mark on the Stet
  site.
