# Stet identity quick guide

## Selected mark

Use the split-baseline caret from `stet-mono-abc4dc.svg` on dark surfaces. The small gap sits directly below the caret's insertion point. Keep the symbol intact, in its native proportions and on a calm surface.

The app header currently displays `crates/stet-desktop/web/stet-mark.svg` before the visible “Stet” name. The icon is decorative because the adjacent word provides its name. This SVG is also shipped beside the webview HTML; keep the source path and asset file together.

## Palette

| Role | Color | Use |
| --- | --- | --- |
| Stet blue | `#ABC4DC` | Primary caret mark, selection and restrained status emphasis on dark surfaces |
| Cool charcoal | `#10151C` | Main dark canvas |
| Raised charcoal | `#1B232D` | Header, workbench chrome and secondary surfaces |
| Off-white | `#E8EDF2` | Reading text and reversed mark |
| Action surface | `#DCE5EE` | High-priority Replace action with dark text |
| Light-surface blue | `#3E6589` | Caret on a pale background |

Keep deletion and insertion colors separate: muted blue describes the brand; red and green retain their correction meanings. On light backgrounds use the dark blue mark; avoid the pale brand blue directly on white.

## Files and scale

The same-color masters include `stet-black.svg`, `stet-white.svg`, `stet-mono-abc4dc.svg`, `stet-square.svg`, `stet-favicon.svg`, and `stet-app-icon.svg`. PNGs are available at 64 and 256 pixels. The master is a one-color geometric SVG and stays legible at 16 pixels; keep the split at the center of the baseline when rescaling.

The Windows executable now selects `crates/stet-desktop/icons/stet.ico`, with PNG entries at 16, 24, 32, 48, 64, 128 and 256 px rendered from the unchanged `stet-app-icon.svg`. The pale split-baseline mark sits on the existing charcoal tile. The header retains the transparent muted-blue variant. The previous `reference.ico` remains as provenance.

Use square/app-icon masters where a container is required; use the transparent one-color SVG for the in-app header. Do not stretch, outline, shadow, or add the original gold as another mark color. At 28 CSS pixels in the current header, this is a visual concept now wired to the app source; qualify final raster/taskbar icon treatment with a Windows release build.

The initial blue value and app composition are exploratory. This guide records the selected v2 direction and gives reviewers a concrete starting point; it does not claim trademark clearance.
