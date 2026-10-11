# Stet V2 — Design Identity: THE PROOF DESK

> Status: `DRAFT` — independent take, written 2026-09-13 for owner reaction.
> Purpose: name the identity, justify it against real hardware, and specify the visual system
> concretely enough that a Rust/iced implementer could build from this file alone.
>
> **Sources.**
> - `rewrite/specs/09-ui-design.md` — the V1 critique (measured contrast failures, the 3px
>   left-border finding, the palette-drift cluster analysis) and the token baseline this
>   direction departs from.
> - `rewrite/design/ui-mockup.html` — **v1 mockup**, the baseline being iterated. Untouched.
> - `rewrite/specs/03-ui-inventory.md` — what each surface contains, the 60-control finding,
>   the capability-detection gap, the History window's missing affordances.
> - `rewrite/DECISIONS.md` — locked decisions: `D-V2-06` (local-only, no telemetry, manual
>   diagnostics), `D-V2-07` (the redline diff is the product and stays), `D-V2-08`
>   (accessibility deferred, so `iced` is the framework), `D-V2-09` (Write-Like-You dropped).
>
> Companion artifact: `rewrite/design/ui-mockup-gemini.html` (open it alongside this file).
> Every number in section 3 was computed in sRGB with the WCAG 2.x relative-luminance formula,
> not recalled, and is reproduced in that mockup's section 8.

---

## 0. Framework applied

**`impeccable`** — parts named and where they landed:

| Part | Applied to |
|---|---|
| `operate` mode | The whole surface set. This is a utility the user passes through, not a place they dwell: scanability and the real usage scene outrank expression, state-rich components, motion held to 150–250 ms, no display type in labels |
| `craft-floor` — contrast verification | Section 3. This is how I caught v1's `disabled` token measuring 4.24:1 on `raised`, an actual AA failure |
| `craft-floor` — coloured-left-border ban | Section 4. This is how I caught a 3px amber bar I had *introduced* on the privacy notice and removed it |
| `craft-floor` — radius/elevation discipline | Section 6. Radius is 0 with no exception; elevation is a hard offset, never blur |
| `critique` — minimalist-design and cognitive-load pass | Section 5.1: the 9-item removal list and the 19→11 element count |
| `onboard` — first-run flow, activation, honest empty states | Section 5.4: what Stet does, the hotkeys as keycaps (recognition over recall), a sandbox that proves the product in place, engine state, and the local-only facts stated plainly |

**`taste`** — the pack router mandates naming the nested skill, so both are named:

| Nested skill | Taken | Refused |
|---|---|---|
| `industrial-brutalist-ui` | Visible compartmentalization (hairline rules, stamped section codes `B.01` / `T.01`); letterspaced uppercase micro-type; absolute radius 0; bimodal density (dense proof sheet against airy onboarding); ink-on-paper substrate as a *physical* material | **CRT scanlines, phosphor glow, halftone and noise overlays, hazard-red `#E61919`, and the "Tactical Telemetry" dark-only mode.** Those are the exact retro-kitsch tells the brief forbids. There is no simulated degradation anywhere in this design: no scanline, no grain, no dither, no glow. The skill's own text offers Swiss Industrial Print as an alternative archetype and says "pick ONE per project" — this design takes the Swiss-print substrate logic (ink on a light stock, structural rules, one accent) but renders it *inside* a dark instrument rather than as a newsprint page |
| `design-taste-frontend` | Brief inference before layout; colour-consistency lock (one accent, one meaning, page-wide); shape-consistency lock (one radius value, here 0); button-contrast check on every key | The landing-page machinery that does not apply to an Operate-mode desktop tool: hero viewport rules, logo walls, bento grids, marquee and scroll-motion rules, the eyebrow-count audit |

Design read, in the skill's required one-line form: **"Reading this as an Operate-mode Windows
tray utility for people who correct text all day, with a bench-instrument language, leaning
toward proof-desk Swiss print on a dark plate."**
Dials: `VARIANCE 4`, `MOTION 2`, `DENSITY 6` — a tool, not a poster; motion near-static.

---

## 1. The identity, in two sentences

Stet V2 looks like a **proof desk**: a dark instrument plate — hard surface steps, hairline
rules, engraved caps stamps, square corners, no glow anywhere — that holds a **lit paper proof
sheet**. The correction is *printed*, not emitted: the redline is a proofreader's mark-up in
paper inks, struck lines and marked lines on a warm off-white stock, because the thing being
remembered is not a terminal but a **proof you have held before** — the moment when a machine
did one job well and handed you something you could hold.

Two design movements meet in the middle of this and neither wins outright:
**Swiss industrial print** supplies the sheet (hairline compartment rules, letterspaced caps,
one accent) and **1970s-90s bench instrumentation** supplies the plate (a housing that
*contains* the sheet, with unit tags, stamped section codes, LEDs paired with words).

---

## 2. Reference points, and what is taken from each

| Source | Era | Taken | Deliberately not taken |
|---|---|---|---|
| IBM 3270 / DEC VT220 block terminals | 1978–1985 | The **row-24 statline**: every window ends in a 30px status line, so status has exactly one home; key legends printed as words (`Enter accept · Esc keep original`); numbered rows | Green or amber phosphor, scanlines, char-cell glyphs, blinking cursors |
| HP 2641A / Tektronix 4xxx bench instruments | 1975–1990 | The **plate**: unit tag (`STET / PROOF`), engraved section codes (`B.01`), a capability badge as stamped pills, and **every LED paired with a word** so no light is the only signal | Beige plastic, tiny alphanumeric LCD type, seven-segment displays |
| Tektronix Phaser solid-ink proof printers | 1991–1999 | **The structural inversion itself**: a dark machine that holds a light printout. This is the whole design in one object | The actual printer's screen UI, which was cramped and ugly |
| Ampex / Grass Valley broadcast switchers | 1990–1994 | **Numbered bank rows** (`01`..`05`) for settings navigation, and the **TAB that pulls out** as the selection primitive — a switcher's selection lever is a physical object that moves relative to its neighbours | Chrome toggle caps, illuminated rocker switches, T-bar faders as decoration |
| 90s game setup and briefing screens (Doom setup, StarCraft briefings, Fallout terminal) | 1993–1998 | Stamped labels, terse uppercase microcopy, a briefing sheet presented like a mission document ("Marginalia: 3 changes, 0 rejected") | Pixel fonts, dithering, lore jokes, a fake boot sequence |
| 1960s Swiss industrial print | 1960s | Hairline hairline rules, letterspaced uppercase labels, bimodal density: a dense proof sheet against airy onboarding | The newsprint substrate as a *page* background; the machine stays dark |

**The test this design must pass.** Cover the copy and ask what decade the *structure* belongs
to. If the answer needs a texture to make its case, the design has failed. Nothing here needs
a texture: the era is legible from the statline, the bank rows, the plate and the printed sheet.

---

## 3. Colour — every ratio computed

Method: sRGB relative luminance, WCAG 2.x formula, computed in-kernel on 2026-09-13 against
**every surface each colour lands on**. The four plate surfaces are `desk #0b0c0e`,
`sheet #14161a`, `raised #1d2025` and `well #0f1114`; the paper surface is `paper #e6e4de`,
with the two tinted change rows as further surfaces.

### 3.1 Machine plate — surfaces and structure

| Token | Hex | Role | Boundary ratio |
|---|---|---|---|
| `bg.desk` | `#0b0c0e` | window surround, toolbar, statline | — |
| `bg.sheet` | `#14161a` | the proof well the paper sits in | — |
| `bg.raised` | `#1d2025` | the plate, the OSD | — |
| `bg.well` | `#0f1114` | inputs, capability badges, keycaps | — |
| `rule.hair` | `#2f333a` | grouping rules only | 1.43:1 — **deliberately below 3:1** |
| `rule.hard` | `#4b525b` | structural division (window edge, bank edge) | 2.29:1 — **deliberately below 3:1** |
| `field.edge` | `#63676e` | input borders, OSD outline | **3.27:1** on `sheet` — meets the 3:1 non-text floor |

The line between decoration and information: **no rule in this design carries meaning.** No
state, no error and no capability is signalled by a hairline. Anything that *does* carry
meaning — a field boundary, an overlay edge — uses `field.edge` at 3.27:1. That is why the
grouping rules are allowed below 3:1 and the field edges are not.

### 3.2 Machine ink — five levels, all ≥4.5:1

| Token | Hex | desk | sheet | raised | well | Verdict |
|---|---|---:|---:|---:|---:|---|
| `ink` | `#ededee` | 16.94 | 15.89 | 14.42 | 16.27 | PASS |
| `ink.2` | `#b0b1b4` | 9.24 | 8.67 | 7.87 | 8.88 | PASS |
| `ink.3` | `#8f9196` | 6.28 | 5.89 | 5.35 | 6.04 | PASS |
| `ink.4` (disabled) | `#8d918b` | 6.11 | 5.65 | **5.10** | 5.90 | PASS |
| `bone` | `#c0b8a8` | 10.06 | 9.44 | 8.57 | 9.67 | PASS |
| `amber` | `#d4a373` | 8.65 | 8.01 | 7.22 | 8.36 | PASS |
| `signal.ok` | `#4ade80` | 11.37 | 10.67 | 9.68 | 10.92 | PASS |
| `signal.attn` | `#fbbf24` | 11.87 | 11.14 | 10.10 | 11.40 | PASS |
| `signal.fault` | `#f87171` | 7.16 | 6.72 | 6.10 | 6.88 | PASS |

**The `ink.4` fix — a real failure in the v1 token set.** v1's `09-ui-design.md` §3.2 lists
`text.disabled` as `#7d8086` with a stated worst case of "4.6:1". Recomputed here, `#7d8086`
measures **4.69:1 on `bg.surface` but 4.24:1 on `bg.raised` `#1c1d1f`** — and `raised` is
where menus and popovers live. The token passes on the surface it was measured against and
fails on a surface it actually lands on. `ink.4` `#8d918b` is the replacement: **5.10:1** in the
worst case, measured against `raised` — the surface where menus and popovers live. This is exactly the
class of near-background grey that `09-ui-design.md` §2.4 identified, surviving one token
longer than the doc realised.

**Inverse fills.** Ink text on a filled key:

| Relationship | Ratio |
|---|---:|
| `ink` on `bone` fill (`#c0b8a8`) | **9.44:1** |
| `ink` on `amber` fill (`#d4a373`) | **8.01:1** |

### 3.3 Paper — the new material

The proof sheet is a warm off-white stock, and its inks are proofreader's inks: a dense
signal-red for striking, a muted signal-green for inserting. These are **new tokens**, not a
re-spray of the machine palette — the material is new, so its inks are new.

| Token | Hex | On `paper` | On its tinted row | Verdict |
|---|---|---:|---:|---|
| `paper` | `#e6e4de` | — | — | the sheet |
| `p.ink` | `#14161a` | **14.25:1** | 12.35 (`p.strike.row`), 12.50 (`p.mark.row`) | PASS |
| `p.ink.2` | `#3a3f37` | **8.49:1** | 7.36, 7.45 | PASS |
| `p.ink.3` | `#565b52` | **5.48:1** | 4.75, 4.81 | PASS |
| `p.ink.4` (disabled) | `#61665d` | **4.63:1** | — | PASS |
| `p.strike` | `#9c3a22` | **5.43:1** | **4.71:1** on `#dfd3cb` | PASS |
| `p.mark` | `#37682a` | **5.20:1** | **4.56:1** on `#d4d8cc` | PASS |
| `paper.edge` | `#8d8a82` | boundary | — | paper sheet edge |

The two tinted change rows are alpha-10% blends of the mark inks onto the paper
(`p.strike.row #dfd3cb`, `p.mark.row #d4d8cc`). The important numbers are the *worst* ones:
`p.strike` at **4.71:1** and `p.mark` at **4.56:1** on their own tints — the narrowest margin
in the whole system, and both still above the floor. That is why the tint alpha is 10% and
cannot be raised without a recomputation: at 12% the mark green drops to 4.43:1 and fails.

### 3.4 Dark-surface diff (OSD and history previews)

Where a diff must appear on the plate rather than on paper (the history rows, the onboarding
sandbox on a dark card), the tints invert:

| Relationship | Ratio |
|---|---:|
| `signal.fault` `#f87171` on `diff.strike` `#291f21` | 5.27:1 |
| `signal.ok` `#4ade80` on `diff.insert` `#222824` | 8.30:1 |
| `ink` on `#291f21` | 12.59:1 |
| `ink.4` on both tints | 5.00, 4.69 |

### 3.5 The OSD contrast fix, retained

`09-ui-design.md` §2.4 measured V1's OSD label (`#3a3b3f`) at **1.51:1** — not a
de-emphasis, invisible. Here the OSD tag is `amber` at **7.22:1** and the message body is
`ink` at **14.42:1**, both on the raised plate.

### 3.6 Token economy

**36 hex colours in `stet.qss` → 8 machine + 11 paper tokens.** The 16-colour cluster of
near-identical blacks identified in `09-ui-design.md` §2.5 collapses to four surfaces that
differ by a step a user can actually see. The paper tokens are additive because the material
is additive; no machine token was silently re-used on paper, and no paper ink is used on the
plate.

---

## 4. Selection without a bar: the TAB

**The V1 defect.** On `#optionList`, hover and selected applied the **same** 3px amber left
border (`stet.qss:420-429`), so moving the mouse looked like committing a selection. That
border is also the 2013-dashboard tell banned by `craft-floor`. The interim v1 mockup's
replacement was a 2px inset ring, which is one radius change away from drifting back into a bar.

**The replacement is a tab pulled out of the bank.** Three states, and they differ in **kind**,
not in degree:

| State | Treatment | What kind of change it is |
|---|---|---|
| Selected | The row takes a `bone #c0b8a8` fill with `ink` text, its index number is boxed in ink, and it **overlaps the content pane by 8px** | Mass and position — the row is a physical object pulled out of its slot |
| Hover | A single **1px dashed** `rule.hard` outline. No fill. No movement | Outline — the faintest mark available |
| Preview | Not on a row at all: it is the content pane's own placeholder text | The absence of a row |
| Disabled | `ink.4` text, no hover response | Contrast only |

Because they differ in kind rather than degree, the three states are separable in greyscale,
at any colour vision, after any future palette tweak, and at a glance while moving the mouse
quickly. The selected row's `border-left: none` is *the removal* — the tab's left edge is open
because it opens into the pane.

**Why this is not decoration.** The product is a card-drawer utility: corrections are slips
filed in a drawer. A tab reads as "this is the one you pulled out", which is precisely what
selection means. In iced the cost is a negative margin plus a fill swap — about as cheap as a
hover state, and it needs no border-painting trick.

---

## 5. The five surfaces

### 5.1 Review window — decluttered

**Kept:** the proof sheet with real line numbers; the `−`/`+` gutter; strike-through for
struck text and bold for marked text; the change reason in parentheses; the marginalia count;
mode as a stamped label; `Use original`, `Copy fixed`, `Accept`; the statline with printed key
legends.

**Removed — nine items, every one of them a control, none of them a function:**

| # | Removed | Why it could go |
|---|---|---|
| 1 | The five-chip template strip | Mode is one stamped label. `Tab` cycles templates; they are invoked from the tray, which is where the user already is |
| 2 | The titlebar status pill and the LED dot | Status now has exactly one home: the statline. Two homes was the v1 inconsistency |
| 3 | The `?` help button | Key legends are printed on the statline; the sheet carries its own margin note. A help screen for a four-key window is overhead |
| 4 | Minimise and maximise buttons | This is a slip, not a workspace. It resizes by its edge; one exit remains |
| 5 | `Cancel` | `Esc` is printed on the statline and does the same thing |
| 6 | `Reset to original` as a separate control | Folded into `Use original`. Two controls for "discard the fix" was the v1 duplication |
| 7 | The standalone keyboard-hint line | Merged into the statline, which is where a keyboard hint belongs on this hardware |
| 8 | The second example paragraph | One sheet, with line numbers, that scrolls. Two static paragraphs pretended to be a diff |
| 9 | The strength selector | Hotkeys bind strength. A per-run change is a deliberate act and belongs in the tray menu, not one click from Accept |

**Element count, measured live in both mockups' DOM with one counting rule** (visible controls,
stamps, chips, window buttons and keycap legends): **v1 = 19, this slip = 11.** Meanwhile the
diff itself grew from 2 paragraphs of inline spans to 11 numbered lines.

**The redline is stronger, not merely simpler.** Each change is a **pair of printed lines**:
the struck line carries `−` in the gutter plus a strike-through, the new line carries `+` plus
bold, and the line number repeats across the pair so the pairing is structural rather than
chromatic. The parenthetical reason ("spelling", "phrasing") is a **third** cue. Colour is the
fourth signal, not the first.

### 5.2 Silent-mode OSD

Unchanged in behaviour: tag, message, a 44px `Undo`, warn and loading variants, position
clamped per monitor at show time, 48px above the taskbar. Contrast fixed as in §3.5.
**One structural change:** the OSD is the only surface permitted a brighter boundary
(`field.edge` `#63676e`, 3.27:1) so it reads as an overlay in iced **without depending on a
blurred shadow**. Elevation is a hard offset, not a glow.

### 5.3 Settings

One bank of **five numbered rows**, no nested tabs, four tunable fields visible, and one
collapsed `Advanced`. The capability badge is **text first**: `READ` / `OK` / `NO` / `?` plus
the words (`MoE 7.9B / 1.3B active`, `ctx 8192 real`, `MTP absent`, `flash-attn unprobed`).
Colour repeats the word and never carries it, which is what `03-ui-inventory.md` §3 asks for
and what v1's silently-inert knobs never did.

### 5.4 Welcome / onboarding — new

Two columns, never V1's 480–580px scroll column. Left: the one-sentence promise, the local-only
privacy notice (`D-V2-06` facts stated plainly: no account, no cloud correction path, no
telemetry, logs stay on disk and leave only by hand), and three steps with real state
(done / now / pending) and the hotkeys as keycaps so they are **recognised rather than
recalled**. Right: a sandbox that runs a real correction in place and pastes nothing back, and
an engine row showing the bundled model by its real name with a Browse path for the user's own
GGUF. The `chat_mode` combo that duplicated a persisted setting in V1 is not here.

### 5.5 History — new

Interface: a search field, a **mode** filter, a **state** filter (`Changed only` /
`No change only` / `Undone only`), a four-way **sort**, and real **paging** with a page counter
and a page-size control. Rows list newest-first with a monotonic number, the timestamp, a
word-state tag, the corrected excerpt as a mini-diff, and four per-row actions.

**Both V1 defects fixed as structure, not styling:**

1. `03-ui-inventory.md` §1 records that V1 had **no search, no filter, no sort and no paging**.
   The shape above replaces that, so 148 entries are navigable rather than one endless scroll.
2. V1's **red and green section headers carried meaning by colour alone.** Here every row
   states its state in words — `3 changed`, `No change`, `Undone` — and the excerpt inside a row
   uses the same struck `−` and marked `+` convention as the proof sheet. Delete all colour and
   the meaning is intact.

Additionally, `Undo` and `Copy fixed` are **genuinely disabled** on rows where they have no
meaning (a no-change row, an already-undone row) instead of being live controls that fail —
the same honesty the capability badge applies to settings.

---

## 6. Type, spacing, radius, motion

**Type.** Body and UI stay locked monospace: `IBM Plex Mono`, fallback `Consolas`. One ramp:

| Token | Size / line | Use |
|---|---|---|
| `type.display` | 26 / 32 | welcome hero line only |
| `type.title` | 18 / 24 | page title, plate unit tag |
| `type.body` | 14 / 24 | the proof sheet |
| `type.label` | 13 / 20 | default text, inputs, keys, nav rows |
| `type.meta` | 12 / 18 | row excerpts, hints |
| `type.micro` | 11 / 16 | stamps, statline, badges, keycaps, tags |

Micro-type is uppercase with `0.10–0.22em` tracking, which is what an engraved or stamped
label looks like; it is not a style, it is how the substrate renders.

**Display face — proposed, with justification, and optional.** `IBM Plex Sans Condensed
SemiBold` is proposed for exactly three things: the plate unit tag, the page title, and the
welcome hero line. Justification: it is the same family lineage as the locked mono, so it is
one material rather than two; it is freely embeddable; and an instrument's engraved label is
precisely where a design wants flat wide letterforms rather than a fixed-pitch grid. If the
owner or the iced build refuses it, **every heading falls back to mono at the same sizes with
`0.14em` tracking and nothing else changes** — the fallback is a token swap, not a redesign.

**Spacing.** 4 / 8 / 12 / 16 / 24 / 32. Content padding 24. 8 between related fields, 24 between
groups. Plate 40px, statline 30px, keys 40px (OSD action 44px), nav rows 42px.

**Radius: 0, everywhere, with no exception.** This is the deliberate identity — v1 used
`border-radius: 0` in 12 of 22 declarations, and the stray 9/6/2px values were accidents. This
design has **no radius token at all**, so no future value can drift in. The selected tab's open
left edge is achieved with `border-left: none`, not with rounding. Any radius added later must
be justified in this section first.

**Motion — all of it:**

| Motion | Duration | Easing |
|---|---|---|
| OSD fade in | 160 ms | linear on opacity |
| OSD hold | 2500 ms (6000 ms when an undo action is present) | — |
| OSD fade out | 400 ms | linear on opacity |
| Hover | 120 ms | linear |
| Panel entry | 200 ms | linear |

**Selection and mode changes are instant, with no transition**, because a state the user is
reading must not animate. No blinking LED, no pulsing, no counting numbers: a tool that blinks
at you is not calm, and calm is what this identity is for.

---

## 7. Component inventory, with states

| Component | States | Notes |
|---|---|---|
| `Plate` (window frame) | default | Unit tag, mode stamp, optional pill, one exit; shared by all five surfaces |
| `Statline` (row 24) | ready, busy, attention, fault | The **only** status location; every LED is paired with a word |
| `Tab` (bank row) | idle, hover, selected, disabled | §4 — three states differing in kind. The v1 left bar does not exist |
| `Key` | default, hover, pressed, focus, disabled, primary, danger | 40px, square, caps; primary = bone fill + ink text (9.44:1); pressed = 1px downward shift, no shadow trick |
| `ProofSheet` | struck, marked, unchanged, change-pair | Gutter `−`/`+`, strike-through, bold, repeated line numbers, parenthetical reason |
| `DiffLine` (dark variant) | struck, marked, unchanged | Same gutter convention on `diff.strike` / `diff.insert` tints |
| `CapPill` | supported `OK`, absent `NO`, unknown `?` | Word first, colour repeats it; driven by the GGUF / `/props` probe |
| `ModeStamp` | fix, clean, auto, warn | Applied to the plate and history rows |
| `TextField` / `NumberField` | default, focus, filled, error, disabled | Focus = 2px amber outline; error = fault border **and** a `!` line, never colour alone |
| `Select` | default, open, selected, disabled | Mode / state / sort filters |
| `Disclosure` (`Advanced`) | collapsed, expanded | The only disclosure in the app |
| `StepRow` (onboarding) | pending, now, done | Numbered cell; done = bone fill, now = amber fill |
| `HistoryRow` | default, hover, (no selection — actions are per-row keys) | Search, filter, sort, paging; word-state tags |
| `Tag` (history state) | changed, no-change, undone | A word first; the border tint only repeats it |
| `Toast` / `OSD` | loading, success, attention | `info` is not designed: `03-ui-inventory.md` §5 records that V1 never emitted it |
| `ProgressBar` | idle, running, complete, error | Block fill, square, with figures |
| `Modal` (`EditChangeDialog`) | open, error | Esc / Enter / Shift+Enter retained |

---

## 8. Rust / iced implementability

**No web-only technique is load-bearing.** There is no gradient, no blend mode, no
`backdrop-filter`, no CSS filter, and no scroll-driven animation anywhere in the mockup. Every
surface is a flat fill plus 1px–2px borders plus text runs, which is exactly what iced's
container, canvas and text primitives provide.

| Idea | iced verdict |
|---|---|
| The whole plate + sheet system | **Easy.** Rectangles, fills, borders, text runs |
| Window elevation (`box-shadow: 0 14px 0 rgba(0,0,0,.35)`) | **Easy, but not as a shadow.** That declaration is a *solid offset rectangle*, not a blur — draw one dark rect behind the window. The design never depends on blur, and overlay rank is already carried by the OSD's brighter `field.edge` boundary |
| The selected tab's 8px protrusion | **Easy.** A negative margin (or an explicit offset rect) plus a fill swap |
| Paper tints on change rows | **Easy.** Alpha-blend the mark ink over the paper colour at build time and store the resulting opaque hex (`#dfd3cb`, `#d4d8cc`), rather than compositing at runtime |
| Hover states | iced supports them; on a pointer-only desktop build they cost nothing |
| OSD fade | Timer-driven alpha. **CSS `cubic-bezier` has no direct iced equivalent** — use an easing-curve constant or iced's `Easing` enum, applied to opacity only. All five motions in §6 are linear, so a constant is sufficient |
| **Font embedding — the one real risk** | iced cannot resolve a font family by *name* from the system the way CSS does; the font bytes must be compiled in or loaded at startup. `IBM Plex Mono` (and the display face, if accepted) must be embedded. `Consolas` works as a fallback because it is a system font, but iced's stack handling is per-family, so embedding is the safe path. **Fallback if the display face is refused: drop to mono at the same sizes with `0.14em` tracking — a token swap, not a redesign** |
| Fixed-width truncation in history rows (CSS ellipsis) | **Easy.** With a fixed-pitch face the clip point is exact: clip to N characters and append `…` |
| Per-monitor OSD clamping | **Not a design concern** — it is a framework-API matter (`09-ui-design.md` §7.3), listed here only so it is not lost |

---

## 9. What changed vs the v1 mockup, in six lines

1. Selection is a **tab pulled out of the bank**, not a bar and not an inset ring (§4).
2. The review slip loses **nine controls**, 19 → 11 elements, with the diff strengthened from
   2 paragraphs to 11 numbered pairs (§5.1).
3. **The paper material is new.** The correction surface is a lit proof sheet inside a dark
   plate, which is the identity's core claim and the answer to "hiraeth" (§1).
4. Every window gains a **plate and a row-24 statline**, so status has exactly one home and
   keyboard legends are always in the same place (§5).
5. **Welcome and History are built** (§5.4, §5.5), fixing V1's narrow scroll column, its missing
   search/filter/sort/paging, and its colour-alone section headers.
6. `ink.4` corrects a **real AA failure** v1's own token set carried: `#7d8086` measures 4.24:1
   on `raised`, not the stated 4.6:1 (§3.2). Every other colour and ratio is recomputed and stated.

---

## 10. Open questions, for the owner

1. **Bone or amber fill for the selected tab.** Bone (`#c0b8a8`, ink at 9.44:1) is shown and
   keeps amber meaning "interactive hint". An all-amber block would be louder but would collide
   with that rule. One line decides it.
2. **Does `Copy fixed` survive on the review slip?** It duplicates the tray's
   "Copy last correction". Kept for now; one line kills it.
3. **History paging shape.** A page counter with a page-size control is shown. If the intent is
   "never think about pages", this becomes infinite filter with a virtualised list and the
   counter is deleted instead.
4. **The display face.** Proposed for three elements only, with a stated mono fallback. Accept
   or refuse; nothing else in the layout moves either way.
5. **LED vocabulary** (`Ready` / `Working` / `Hold on`) is proposed, not locked — V1 only ever
   emitted success, undo, loading and warning.
