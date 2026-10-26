# Stet desktop design

The Proof Workbench HTML remains the structural and material reference for the app bar,
Review, Writing rows and settings navigation. Its four-level surface ladder and single
warm accent carry over. Its page metrics do not: the 19px/1.9 prose, 30px document
padding and 285px paper minimum are a wide scrolling-page treatment, while this is a
fixed 760x560 window that sizes the paper to the remaining height.

Chrome and UI text stay neutral. Warmth is confined to the document paper, the `--amber`
affordances and the apricot `--focus` ring. Warm text on cool chrome is not
reintroduced: the likely meaning of the earlier "warm mixed surface colours" objection.

| Role | Color | Use |
| --- | --- | --- |
| Page | `#0a0b0d` | Surround behind the window card |
| Input / footer | `#0e1013` | Editable fields, window footer, Settings rail |
| Card | `#111317` | Review card and panels behind the paper |
| App bar / dialog | `#181b20` | App bar, dialogs, raised bands |
| Raised control | `#22262c` | Hover and raised controls |
| Paper | `#1a1b1b` | Correction paper, chat surface, history document |
| Paper hairline | `#52504b` | Inner rule on the paper (decorative) |
| Border | `#383e46` | All ordinary borders and logo divider |
| Quiet border | `#2b3037` | Internal separators |
| Main text | `#f0f1f3` | Reading and primary labels |
| Secondary text | `#c7cbd1` | Explanations |
| Muted text | `#a5adb8` | Supporting metadata |
| Primary control | `#d9d2c4` | Bone primary button fill |
| Accent | `#e0ad78` | Links, field focus border, selection, checkbox accent, progress, selected row, change hover |
| Keyboard focus | `#f5c28c` | Visible focus ring |
| Meta on selected row | `#4c4b48` | Secondary text on a bone-filled row |

Red, green and blue are reserved for removed, corrected and manually edited text,
with their corresponding quiet diff backgrounds. Green/yellow/red status indicators
carry actual readiness/loading/refusal states. The accent is not a second diff colour:
it marks interaction and selection, never a change. The lockup's mark and wordmark use
the main text colour `#f0f1f3` so they read as text, not as a warm badge. The logo
divider matches the gray border `#383e46`, not the blue edited-text accent.

Instruction text uses a full-width row below its name/actions. It wraps naturally,
including long unbroken content. Edit/Reset/Save/Cancel stay reachable through the
settings scroll area. Model-request inspection uses selectable wrapping text and a
bounded scroll region so opening it cannot hide Review actions.

Review must show the active instruction/template name. Rerun preserves that route
unless the owner explicitly chooses another. Pushed preview frames and poll snapshots
have monotonic ordering; an older snapshot cannot repaint an earlier correction.
