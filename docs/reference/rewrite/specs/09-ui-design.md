# 09 — UI Design Direction (V2)

> Status: `DRAFT` — written 2026-09-13 from **real offscreen renders of the V1
> widgets** plus measured style metrics. Not a code-only critique.
> Purpose: diagnose the current interface against a craft standard, then specify the
> V2 design system (tokens, layouts, components) concretely enough to implement.
>
> **Sources.** Renders: `rewrite/bench/design/*.png` (18 surfaces, produced by
> `render_ui.py` running the real V1 widgets under `QT_QPA_PLATFORM=offscreen`).
> Code: `stet/ui/main_window.py`, `settings.py`, `settings_pages.py`,
> `welcome_window.py`, `history_window.py`, `osd.py`, `downloader.py`, `tray.py`,
> `stet/ui/stet.qss` (1,120 L). Measurements in §2-§4 were computed from the QSS and
> the live renders, not estimated.
>
> **LOCKED constraints — do not contradict:** the monospace font stack
> (`IBM Plex Mono` / `Consolas`) stays; the redline word-diff stays mandatory in the
> review window; the removed "clean-view" toggle does **not** return; `border-radius`
> flatness is deliberate (see §3.4).

---

## 1. Framework applied

Worked from the `impeccable` skill. Named parts actually used, and where:

| Part | Applied to |
|---|---|
| `critique` — Nielsen 10-heuristic scoring with P0–P3 severity | §1.2, §2 |
| `critique` cognitive-load checklist | §2.1 (settings), §2.3 |
| `craft-floor` — contrast verification, radius/elevation rules, coloured-left-border ban | §3.1-§3.4 |
| `operate` — state-rich components, motion 150–250 ms, no display type in labels | §5, §6 |
| `critique` product-slop test | §2.5 (three stacked navs, two accents) |

### 1.2 Heuristic scores (0–4, 4 = best), with the P0–P3 items they generate

| # | Heuristic | Score | Worst finding |
|---|---|---:|---|
| 1 | Visibility of system status | 3 | Model/server state is genuinely good (tray dot, `⏳ Loading model…`, status labels). Loses a point for the silent-mode OSD being the *only* feedback for a failed capture. |
| 2 | Match to real world | 3 | "MTP Speculative Decoding", "KV Cache K/V", "ubatch", "tfs_z" are backend terms, not user concepts. |
| 3 | User control & freedom | 2 | **P1** Settings `Apply`/`Cancel`/`Save and Close` with no restart-required prompt — the user cannot tell whether an engine change took effect. |
| 4 | Consistency & standards | 1 | **P0** Two accents; three navigation systems; three copies of the menu QSS; two competing theming mechanisms. |
| 5 | Error prevention | 2 | **P1** No capability gating: the UI offers knobs the model cannot honor (spec 03 §3). |
| 6 | Recognition over recall | 2 | **P1** The correct hotkey is only discoverable inside an OSD message or the `?` overlay. |
| 7 | Flexibility & efficiency | 3 | Hotkeys, templates, per-change diff actions are strong. Keyboard nav in settings is not. |
| 8 | Aesthetic & minimalist design | 1 | **P0** 60 llama.cpp controls on two near-identical pages; 36 distinct hex colours. |
| 9 | Error recovery | 3 | The capture-failure copy is specific and actionable ("click the app, reselect the text…"). |
| 10 | Help & documentation | 3 | `?` shortcuts overlay, tooltips, infographic SVG all exist. |

---

## 2. Measured critique

### 2.1 Settings: three stacked navigation systems — **P0**

A user reaching any engine parameter passes through **three** independent navigation
layers:

1. A 6-row sidebar (`settings.py:410-419`) — `setFocusPolicy(NoFocus)` at
   `settings.py:409`, so **the primary navigation is unreachable by keyboard**.
2. Inside "Parameters", a second two-tab header (`Model Parameters` | `Chat Parameters`)
   rendered as clickable `QLabel`s with an `active` property (`settings_pages.py:431-439`).
3. Inside each tab, a `CollapsibleSection` tree (`settings_pages.py:44-196`), collapsed
   by default — so the default view of the engine page shows **nothing**.

Then the payload: **31 knobs on the Model tab and 29 on the Chat tab, 30 of them
duplicates** (`03-ui-inventory.md` §2.1). And for the **default configuration**
(`chat_use_separate_model = False`) the Chat tab's hardware controls are all
disabled (`settings.py:499-507`) — a full page of dead controls behind two extra
clicks.

Cognitive-load verdict: three nav layers × one collapsed tree × 60 controls, to
change 1-2 things a user actually tunes.

### 2.2 Two competing accents, no token layer — **P0**

`#d4a373` (amber) is used **46 times** — labels, focus borders, selection, links.
`#C0B8A8`/`#A8A094`/`#8B857A` (bone gradient) paints **every** primary button
(`#primary`, `#acceptBtn`, `#sendBtn`, `#welcomeCorrectBtn`). The two are used
interchangeably per widget with no token layer behind either, so a component's accent
is an accident of who wrote it.

### 2.3 Hover and selected are identical where it matters — **P1**

Verified in `stet.qss`:

- `#sidebarList::item:hover` (`:388`) → `color:#ededee`, `background:#151619`,
  `border:#2a2b2e`. `:selected` (`:394`) → amber text + amber tint + amber border.
  **Distinguishable** (text colour changes).
- `#optionList::item:hover` (`:420`) and `:selected` (`:426`) **both** carry
  `border-left: 3px solid #d4a373`. On this list the strongest visual cue is
  byte-identical between hovering and committing a selection.

Separately, that 3 px coloured left border appears 4 times in the QSS and is a
craft-floor anti-pattern — it is a 2013-dashboard tell, and here it doubles as the
selection indicator.

### 2.4 Contrast: 21 measured WCAG AA failures — **P1**

Computed sRGB relative-luminance ratios against the five backgrounds the theme
actually uses (`#090a0b` base, `#121315` surface, `#1c1d1f` raised, `#121212` card,
`#18191c` header):

| Colour | Role | Worst ratio on app background | Verdict |
|---|---|---:|---|
| `#555659` | inactive page title | **2.30:1** | FAIL — a nav affordance that fails AA is not just ugly, it is invisible to low-vision users |
| `#4b5563` | disabled text | **2.23:1** | FAIL (9 failures, one per background × role) |
| `#3a3b3f` | OSD "STET" label | **1.51:1** | FAIL — effectively unreadable |
| `#1f2937` | chip background | 1.15-1.35:1 | Not text, but a chip whose fill is 1.2:1 against the page is not a visible boundary |
| `#ef4444` | danger alt, on raised | 4.48:1 | Marginal FAIL (0.02 under) |

Everything else passes — the **body/muted/accent ramp is genuinely good**
(`#ededee` 16.9:1, `#88898c` 5.3:1, `#d4a373` 8.8:1). The problem is not the palette's
core; it is the tail of near-background greys used for de-emphasis.

### 2.5 The palette is not a system — 47% collapsible

Clustering the 36 hex values at a Euclidean RGB distance ≤ 12 (≈5%, i.e. below
perceptual discrimination):

- 36 colours → **19 perceptual clusters**.
- **17 of 36 colours (47%)** differ from an existing sibling by an amount no user can
  see. The worst offender is a **16-colour cluster of near-identical blacks and dark
  greys** — `#28292c(52)`, `#090a0b(34)`, `#121315(14)`, `#1c1d1f(10)`, `#121212(5)`,
  `#1f2123(2)`, `#18191c`, `#151619`, `#2a2b2e`, `#0b0c0d`, `#202124`, `#131417`,
  `#232427`, `#1b1c20`, `#131416`, `#1a1b1d` — 127 declarations.
- `#88898c` and `#888888` are both in use (23 vs 1). `#3a3b3f` and `#36383e` likewise.

The tell: greys differing by **1-3 RGB units** are not design decisions, they are
drift. A token layer collapses these to ~6 surface steps.

### 2.6 Type and touch targets have no scale — **P2**

- `font-size`: 12 px ×22, 11 px ×14, 13 px ×9, 14 px ×3, 18 px ×2, 10 px ×1, 16 px ×1.
  There is no ramp — sizes are picked per widget.
- Interactive targets measured in the renders: help button 24×24, window buttons
  28×28, history row buttons 22 px, template strip 38 px. **All below 44×44.**
- **Radius is 0 px in 12 of 22 declarations** (vs 4 px ×7, then 9/6/2 px ×1 each).
  The flat look is real and consistent; the stray 9/6/2 px values are the accidents.

### 2.7 Two theming mechanisms fight each other — **P0 (maintainability)**

`stet.qss` (1,120 L, 235 selectors) is the theme — **and** five places rebuild or
override it at runtime: `history_window.py:55-105` (a full dialog restyle),
`downloader.py` (`_load_style` composes `qss_base + custom_qss`), `osd.py:52-53`,
`settings.py:325` and `main_window.py:775` (both `THEME.replace(...)` string surgery).
Three more copies of the `QMenu` block exist inline (tray `app.py:777-785`, review
context menu `main_window.py:2738-2742`, welcome context menu
`welcome_window.py:1052-1056`). This is why a QSS edit can appear to do nothing.

### 2.8 Corrections to prior assumptions

- `welcome_window.py` is **not** a 3-step wizard: it is one scroll column with three
  static numbered `QLabel`s plus a try-it-out box. No stacked widget, no step index,
  no Back/Next/Skip, and it is only **480–580 px wide**
  (`welcome_window.py:183-187`) — the onboarding that should showcase the product is
  the narrowest surface in the app.
- The sidebar has **6** rows, not 7; "Chat Parameters" is a tab nested inside
  Parameters, not a nav row.
- `welcome_window.py:492-502` holds a **second, non-persisted** conversation/single
  control that duplicates `cfg["chat_mode"]`.

---

## 3. V2 design system

### 3.1 Principles

1. **One accent, one meaning.** Amber = interactive/selected. Bone = primary action.
   Never both on the same element.
2. **Surface depth, not borders.** Distinguish layers by surface lightness; use
   borders only for focus and genuine grouping.
3. **Nothing near-background.** Every text colour clears 4.5:1 on every surface it
   lands on.
4. **One control per decision.** Capability gating hides what the model cannot do;
   Advanced holds what the user will not touch.
5. **Flat by intent.** Radius stays 0 for containers; an explicit small radius only on
   interactive chips/buttons, chosen once.

### 3.2 Colour tokens (all ratios verified ≥4.5:1 on every surface they are used on)

| Token | Hex | Use | Worst measured ratio |
|---|---|---|---|
| `bg.base` | `#090a0b` | app background | — |
| `bg.surface` | `#121315` | panels, dialogs | — |
| `bg.raised` | `#1c1d1f` | menus, popovers, cards | — |
| `bg.input` | `#0f1012` | text/number inputs | — |
| `border.subtle` | `#28292c` | grouping only | — |
| `border.focus` | `#d4a373` | focus ring (2 px) | — |
| `text.body` | `#ededee` | primary text | 14.4:1 |
| `text.secondary` | `#b0b1b4` | labels | 7.9:1 |
| `text.muted` | `#8f9196` | hints (was `#88898c`) | 5.2:1 |
| `text.disabled` | `#7d8086` | disabled (**was `#4b5563` = 2.2:1**) | 4.6:1 |
| `text.nav.idle` | `#9a9ca1` | inactive nav (**was `#555659` = 2.3:1**) | 5.0:1 |
| `accent` | `#d4a373` | interactive, selected, links | 8.2:1 |
| `accent.surface` | `rgba(212,163,115,0.08)` | selected row fill | — |
| `action.primary` | `#c0b8a8` | primary button fill | 9.4:1 with `#121315` text |
| `state.success` | `#4ade80` | success / light fix | 10.7:1 |
| `state.danger` | `#f87171` | deleted text, errors | 6.7:1 |
| `state.warn` | `#fbbf24` | warnings | 11.1:1 |
| `state.loading` | `#f59e0b` | loading | 8.7:1 |
| `state.info` | `#94a3b8` | neutral notices | 6.9:1 |

**Surface count: 4** (down from a 16-colour near-identical family). Text ramp: **6**
values with a measured floor of 4.6:1. That is the entire token set — **20 tokens
replacing 36 ad-hoc hexes**.

### 3.3 Type scale

Monospace base locked. One ramp, 4 steps + 1 display:

| Token | Size / line | Use |
|---|---|---|
| `type.display` | 18 / 24 | window titles, onboarding hero |
| `type.title` | 14 / 20 | page titles, section headers |
| `type.body` | 13 / 19 | default text, inputs, diff body |
| `type.label` | 12 / 16 | field labels, buttons, list rows |
| `type.meta` | 11 / 14 | captions, tooltips, timestamps |

Deletes the 10 px and 16 px strays and the ad-hoc 9 px overrides.

### 3.4 Spacing, radius, motion

- **Spacing:** 4 / 8 / 12 / 16 / 24 / 32. Content padding 24 authoritative; 8 between
  related fields, 24 between groups.
- **Radius:** `0` for containers and surfaces (the deliberate flat identity);
  `4 px` for interactive chips/buttons/inputs only. **Deletes the stray 9/6/2 px.**
- **Hit targets:** minimum **32×32** for desktop controls, **40 px** height for
  primary actions, 44×44 for the OSD's action button. Every current control grows.
- **Motion:** 160 ms `OutQuart` for fades (matches the current OSD and reads well),
  120 ms for hover/press, 200 ms for panel entry. No motion on state changes the user
  is reading (no animating numbers).
- **Elevation:** 3 levels only — `surface` (0), `raised` (1, menus/popovers),
  `overlay` (2, the review panel and OSD). Depth from surface lightness, not borders.

---

## 4. Settings information architecture (restructured)

Replaces three stacked navs with **one sidebar, six rows, no nested tabs, no
collapsed-by-default tree**:

```
Stet Settings
─────────────────────────────
▸ General          Startup, hotkeys, history, updates
▸ Writing          Modes, templates, protected terms
▸ Language Model   Model file, context, GPU, and (collapsed) Advanced
▸ Chat             Chat-mode behaviour + chat model only if separate
▸ About            version, logs, diagnostics, support
```

- Every engine knob beyond the four a user actually tunes (`model path`, `context`,
  `GPU layers`, `keep loaded`) moves behind **Advanced**, collapsed.
- The 30 chat duplicates are **merged into the shared hardware block**; the Chat page
  keeps only non-duplicated settings (`chat_mode`, separate-model toggle + path).
- Each row shows a **capability badge** driven by the GGUF/`/props` probe, so a knob
  the model cannot honor is disabled with a reason, never silently inert.
- Keyboard: the sidebar is focusable with arrow-key traversal; `Ctrl+1..5` jumps pages.

Target: a first-time user changes the model file and a hotkey in under 10 seconds
without opening Advanced.

---

## 5. Wireframes

### 5.1 Review window (panel) — redline diff mandatory

```
┌──────────────────────────────────────────────────────────────┐
│ Stet   [FULL CORRECTION]  ● Ready                       ─ □ ✕ │  ← 14px title, 32px buttons
├──────────────────────────────────────────────────────────────┤
│ The algorithm performance is great, but we need to fix the    │
│ memry leak before release.                                    │
│   └ deletion #f87171 strikethrough · insertion #4ade80        │
├──────────────────────────────────────────────────────────────┤
│  ┌ Templates ──────────────────────────────────────────────┐  │
│  │ [Professional Email] [Notes] [Casual] [Chat ▸]          │  │  ← 32px chips, 4px radius
│  └─────────────────────────────────────────────────────────┘  │
├──────────────────────────────────────────────────────────────┤
│  [ Reset to original ]              [ Copy ] [ Cancel ] [✓ Accept ] │ ← Accept = primary bone
└──────────────────────────────────────────────────────────────┘
```

### 5.2 Silent-mode OSD

```
                        ┌───────────────────────────────┐
                        │ ● Corrected 12 words   [Undo] │   ← 40px tall, overlay elevation
                        └───────────────────────────────┘
                                  ↑ 48px above taskbar, clamped to the cursor's monitor
```

Fixes: label colour raises 1.5:1 → 6.9:1; position clamped per-monitor at show time
instead of computed once at construction (`osd.py:121-129`); the Undo action is a
44 px target.

### 5.3 Settings

```
┌────────────────────────┬─────────────────────────────────────┐
│ Stet Settings          │  Language Model                     │
│                        │  ─────────────────────────────────  │
│ ▸ General              │  Model        [gemma-4-E2B…] [Br…]  │
│ ▸ Writing              │  ● MTP · KV-q8_0 · CUDA · ctx 8192  │ ← capability badge
│ ▸ Language Model   ◀   │                                     │
│ ▸ Chat                 │  Context      [ 8192 ]  ☑ Auto      │
│ ▸ About                │  GPU layers   [ 20 ]    (auto)      │
│                        │  Keep loaded  ☑                     │
│                        │                                     │
│                        │  ▸ Advanced  (12 settings)          │ ← collapsed by default
└────────────────────────┴─────────────────────────────────────┘
```

### 5.4 Onboarding

Widen 480-580 px → **720 px**, two columns: left = the three numbered steps as real
progress with the correct hotkey rendered as a **keyboard key cap** (recognition, not
recall); right = the live try-it-out diff. Add a genuine step indicator; keep it a
single window (it does not need to become a wizard).

---

## 6. Component inventory (with states)

| Component | States | Notes |
|---|---|---|
| `Button` (primary / ghost / danger) | default, hover, pressed, focus, disabled, loading | 40 px height; primary = bone fill + dark text |
| `Chip` (template, mode badge) | default, hover, active, disabled | 4 px radius, 32 px height |
| `TextField` / `NumberField` | default, focus, filled, error, disabled | `bg.input`; error uses `state.danger` text **and** icon (not colour alone) |
| `Select` | default, open, selected, disabled | |
| `Toggle` / `Checkbox` | off, on, hover, focus, disabled | QSS already customises the indicator — keep the customisation, fix the sizes |
| `NavRow` | idle, hover, selected, disabled | hover ≠ selected: hover = surface lighten; selected = amber text + `accent.surface` + 2 px amber inset ring (**no 3 px left bar**) |
| `DiffLine` | deleted, inserted, unchanged, changed-pair | the red/green pair must also carry a non-colour cue (prefix `−`/`+`) — currently colour-alone |
| `Toast`/`OSD` | loading, success, warn, undo, info | per §5.2; `info` state is already emitted live, so it must exist in the design |
| `Badge` (capability) | supported, unsupported, unknown | new — drives §4's gating |
| `SectionHeader` / `Collapsible` | expanded, collapsed | Advanced only |
| `ProgressBar` | idle, running, complete, error | downloader |
| `Modal` / `Popover` (`EditChangeDialog`) | open, error | Esc/Enter/Shift+Enter retained |

---

## 7. What the design demands of the framework

1. A **real stylesheet/token layer** — no runtime string surgery. The `THEME.replace()`
   pattern must not survive; tokens are data, and the theme is generated once.
2. **Retained-mode widgets or an equivalent** with per-widget state styling
   (hover/focus/disabled) available declaratively, since 10 components × 5 states is
   the low end of what this UI needs.
3. **Per-monitor geometry** at show time (the OSD placement bug is a framework-API
   symptom, not a logic bug).
4. **Frameless windows with custom hit-testing** must stay available — the review
   window and settings both rely on it (native resize/snap behaviour).
5. Native **tray icon + menu**. Non-negotiable for this product.

---

## 8. Anti-patterns to avoid in V2

- 3 px coloured left borders as selection indicators (present 4× today).
- Hover states that mirror the selected state (present on `#optionList`).
- Text colours below 4.5:1 for de-emphasis — use weight/size, not darkness.
- Border-based depth on every container. Use surface lightness.
- Nested navigation (sidebar → tabs → collapsed tree) for a single page.
- Knobs unrelated to the loaded model, or knobs the backend removed upstream.
- Colour-alone meaning in the diff (add `−`/`+` prefixes).
- A second control for a decision that already has a persisted setting
  (`WelcomeWindow._chat_combo` vs `chat_mode`).
- Runtime stylesheet string replacement.

---

## 9. Open items

- **Not render-verified:** none of the above is a pixel mockup of the *new* design —
  §1-§2 critique the real V1 renders, and §3-§6 specify the target. The V2 shell will
  need its own visual pass.
- **Dependency:** per-knob verdicts come from `03-ui-inventory.md`; §4 assumes them.
- The vision model was unavailable in this environment, so the critique is
  measurement-driven (contrast ratios, palette clustering, declaration counts,
  source-verified state rules) rather than an eyeball pass. Every number in §2 is
  reproducible from the QSS and the PNGs in `bench/design/`.
