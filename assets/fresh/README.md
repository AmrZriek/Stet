# Stet 2 screenshots and artwork

`stet-v2-review-preview.png`, `stet-v2-models-preview.png` and
`stet-v2-preview-tour.gif` show the current web interface in its browser-only
development preview, with synthetic state and model paths. They are not native
application captures or evidence of actual inference. The preview demonstrates
the red/green model changes and blue manual-edit styling without a cursor.

`stet-v2-native-review.png` and `stet-v2-native-models.png` are captures of the real
Windows review window and model settings from the local build
`build-844e6d9-20261113T215028` (desktop SHA-256
`31f7f185f54cc39082d0c1e35a1e1f0cda0a9e6fd337a8f7c0079542a76b8520`).
They use an isolated profile and a synthetic document. The model corrected two
spelling errors; the agreement edit was made manually in Stet. The Review image
therefore demonstrates review and editing, not a model-only accuracy claim.
These older captures include the automation cursor. The Review capture also
predates the fix for whole-document edits incorrectly marking all suggestions
as manually edited, so it does not demonstrate the intended diff colors.

`stet-v2-native-tour.gif` alternates those two actual captures. It is an animated
screenshot tour, not a recording of capture, inference or replacement. Re-encode
with an installed FFmpeg from the repository root:

```powershell
ffmpeg -f concat -safe 0 -i assets/fresh/source/native-tour.concat.txt -filter_complex "[0:v]fps=5,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=3" -loop 0 new-output.gif
```

The older `stet-v2-hero.png`, `stet-v2-before-after.png` and
`stet-v2-writing-modes.png` are designed presentation graphics; their source is
`source/render_fresh.py`. They are not new verification receipts for this build.
