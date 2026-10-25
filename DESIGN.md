# Stet desktop design

The Proof Workbench HTML remains the structural reference for the app bar, Review,
Writing rows and settings navigation. The owner's 2026-10-25 feedback supersedes its
warm mixed surface colors: use a consistent neutral gray interface. The logo divider
matches the gray border, not the blue edited-text accent.

| Role | Color | Use |
| --- | --- | --- |
| Canvas / input | `#111317` | App background and editable fields |
| Surface / document | `#1a1d22` | App bar, panels, correction paper and OSD |
| Raised control | `#252a31` | Hover and raised controls |
| Border | `#383e46` | All ordinary borders and logo divider |
| Quiet border | `#2b3037` | Internal separators |
| Main text | `#f0f1f3` | Reading and primary labels |
| Secondary text | `#c7cbd1` | Explanations |
| Muted text | `#a5adb8` | Supporting metadata |
| Primary control | `#d9dce2` | Neutral light primary button |
| Link / selection | `#c4cbd4` | Neutral actions and selected labels |
| Keyboard focus | `#9bb7d0` | Visible focus ring |

Red, green and blue are reserved for removed, corrected and manually edited text,
with their corresponding quiet diff backgrounds. Green/yellow/red status indicators
carry actual readiness/loading/refusal states. Do not introduce another accent or
independent text-box/border color. Legacy CSS token names `bone` and `amber` map to
the neutral primary/action roles above; they are not additional palette colors.

Instruction text uses a full-width row below its name/actions. It wraps naturally,
including long unbroken content. Edit/Reset/Save/Cancel stay reachable through the
settings scroll area. Model-request inspection uses selectable wrapping text and a
bounded scroll region so opening it cannot hide Review actions.

Review must show the active instruction/template name. Rerun preserves that route
unless the owner explicitly chooses another. Pushed preview frames and poll snapshots
have monotonic ordering; an older snapshot cannot repaint an earlier correction.
