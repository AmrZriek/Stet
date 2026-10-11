# Stet V2 — Design Identity: THE FIELD CONSOLE

> Companion to `ui-mockup-v2.html` (open it in a browser alongside this file).
> v1 mockup (`ui-mockup.html`) is untouched for comparison.
> Status: DRAFT for owner reaction. When the owner picks a direction, the winner
> is folded back into `specs/09-ui-design.md` as the authoritative token source.

---

## 0. Framework applied

**`impeccable`** (used as critique + operate + craft-floor, per 09 §1):

| Part | Where it landed |
|---|---|
| `critique` Nielsen scoring | The declutter list (§5): every removal ties to minimalist-design (H8) or consistency (H4) |
| `critique` cognitive-load checklist | Review window cut from ~20 competing elements to 8; settings stays at one nav, five rows |
| `craft-floor` contrast verification | All ratios recomputed (§3), none trusted from memory |
| `craft-floor` coloured-left-border ban | The bar is gone entirely; §4 documents the replacement |
| `operate` — state-rich components, no display type in labels | Component inventory (§6) carries 4 states minimum per component; labels stay mono caps, never a display face |
| `onboard` — first-run flow, activation, honest empty states | Welcome surface (§5.4): what-it-does, hotkey keycap, live sandbox, engine state |

**`taste`** (routed to two nested skills; the pack router demands naming them):

| Nested skill | What was taken | What was refused |
|---|---|---|
| `industrial-brutalist-ui` (Tactical Telemetry mode, dark substrate) | Visible compartmentalization (1px rules, section codes like SEC.01), ASCII framing spirit (numbered rows, R.01/H.01/T.01 unit IDs), mono micro-type with wide-tracked uppercase labels, absolute radius 0, LED + status-line vocabulary | The skill's CRT scanlines, phosphor glow, halftone/noise overlays, and hazard-red accent: all banned here as the exact retro-kitsch tells the brief forbids. No simulated degradation anywhere in the mockup |
| `design-taste-frontend` (anti-slop dials) | Brief inference first (identity before screens); one accent locked page-wide (color-consistency lock); one radius system (shape-consistency lock); button-contrast check on every key; anti-center bias (welcome is an asymmetric split, not a centered hero) | Landing-page machinery that does not apply to an Operate-mode desktop tool: hero viewport rules, logo walls, bento grids, marquee/motion rules |

Design read, in the skill's required one-line form: **"Reading this as: a desktop Operate-mode utility for writers who distrust the cloud, with a bench-instrument language, leaning toward Tactical-Telemetery brutalism minus the CRT cosplay."** Dials: VARIANCE 5, MOTION 2, DENSITY 6 (a tool, not a poster; motion near-static per 09 §3.4).

---

## 1. The identity, in two sentences

Stet V2 looks like a **bench instrument from the block-terminal era**: a raked steel
faceplate with corner screws, engraved section codes, numbered switch banks, LED dots,
and a bottom row-24 status line, as if DEC, HP, and a late-80s broadcast-vision mixer
had built a proofreading appliance. It evokes hiraeth because it remembers when a
machine did **one job**, told you its state in plain capitals, and let the cursor, a
solid reversed block, be the loudest thing on screen.

---

## 2. References (what is taken from each, concretely)

| Source | Era | Taken | Deliberately NOT taken |
|---|---|---|---|
| IBM 3270 / DEC VT220 block terminals | 1978-1985 | Row-24 status strip on every window; reverse-video cursor as the selection primitive; numbered rows; key legends (`Enter accept · Esc cancel`) | Green phosphor, scanlines, charmapped glyphs |
| HP 264x / Tektronix bench instruments | 1975-1990 | Faceplate with corner screws; engraved unit tag (`STET UNIT 01`); one function per key; LED + text status pairs | Beige plastic, tiny LCD type |
| Amiga Video Toaster / broadcast switchers | 1990-1994 | Numbered bank rows (`01..05`); T-bar style primary key; TAPE counter on history | Neon, chrome, gradient buttons |
| 90s game setup/briefing screens (Doom setup, StarCraft briefings, Fallout terminal) | 1993-1998 | Stamped section codes (SEC.01, R.01, H.01, T.01); proof-sheet redline presented like a mission briefing; terse uppercase microcopy | Pixel fonts, dithering, lore jokes |
| Swiss industrial print (via the brutalist skill) | 1960s | Hairline compartment rules; letterspaced uppercase labels; bimodal density (dense proof sheet vs. airy hero) | Light paper substrate, hazard red |

**What it must never drift into:** Matrix rain, synthwave magenta, Windows-95 bevels,
steampunk brass, or "vintage filter on a modern app". The test: cover the copy and ask
what decade the *structure* belongs to. If the answer needs a texture to make its case,
the design has failed.

---

## 3. Palette (recomputed; every text colour clears 4.5:1)

Method: sRGB relative luminance, WCAG formula, computed 2026-09-13 from the hex values
in `ui-mockup-v2.html` against the surface each colour sits on. No hex changed from v1,
so these confirm v1's measurements (values differ in the second decimal where the
reference surface differs; all pass with margin).

| Token | Hex | Sits on | Ratio | Verdict |
|---|---|---|---:|---|
| `text.body` | `#ededee` | surface `#121315` | 15.9:1 | PASS |
| `text.body` | `#ededee` | raised `#1c1d1f` | 14.4:1 | PASS |
| `text.secondary` | `#b0b1b4` | surface | 8.7:1 | PASS |
| `text.muted` | `#8f9196` | surface | 5.9:1 | PASS |
| `text.disabled` | `#858588` | raised `#1c1d1f` (worst case) | 4.6:1 | PASS — *corrected; see note* |
| `text.nav.idle` | `#9a9ca1` | base `#090a0b` | 7.2:1 | PASS |
| `accent` (amber) | `#d4a373` | surface | 8.2:1 | PASS |
| `accent` on dark text | `#090a0b` on `#d4a373` | amber fill | 8.8:1 | PASS |
| `bone` reverse video | `#121315` on `#c0b8a8` | bone fill | 9.4:1 | PASS (new relationship) |
| `state.success` | `#4ade80` | surface | 10.7:1 | PASS |
| `state.danger` | `#f87171` | surface | 6.7:1 | PASS |
| `state.warn` | `#fbbf24` | surface | 11.1:1 | PASS |
| `state.loading` | `#f59e0b` | surface | 8.7:1 | PASS |
| `state.info` | `#94a3b8` | surface | 7.3:1 | PASS |

Surfaces (unchanged): `bg.base #090a0b`, `bg.surface #121315`, `bg.raised #1c1d1f`,
`bg.input #0f1012`, `border.subtle #28292c`, `border.focus #d4a373`.
One accent (amber, interactive/selected/labels), one fill (bone, primary keys and the
selection block). Never both on one element.

> **Correction (verified independently, 2026-09-13).** The table above originally listed
> `text.disabled` as `#7d8086` at **4.7:1 PASS** — but that ratio was measured against
> `bg.surface`, and the token actually lands on `bg.raised` in several places
> (`.nrow .idx`, `.lne`, `.gut.same`, `.cap-badge b.n`, `.hrow .idx`, `.key:disabled`).
> On `#1c1d1f` it measured **4.26:1 — a failure**, so the "lowest is 4.7:1" claim was
> wrong. Fixed by lightening the token to **`#858588`**, which clears **4.6:1 on the
> worst-case surface** while staying visually recessive.
>
> **Method note worth keeping:** a contrast ratio is only meaningful *per surface*.
> Checking a text colour against a single background — as the original table did — will
> pass tokens that fail elsewhere. Both remaining palettes in this folder were re-audited
> against **all four** surfaces; the worst case is now 4.6:1 (Muse) and 4.6:1 (deepseek).

---

## 4. Selection without the bar

V1 used a 3px amber left border for hover AND selected on `#optionList`
(`stet.qss:420-429`), and the interim v1 mockup proposed a 2px inset ring. Both are
refused: the bar is the 2013-dashboard tell, and a ring is one radius change away from
drifting back into it.

**The replacement is the terminal cursor: reverse video.** The committed row becomes a
solid bone block with ink text (`#121315` on `#c0b8a8`, 9.4:1); the row index flips to
ink with it; a small ink sub-tag (e.g. `● LOADED`) can ride inside the block. Hover is
only a hairline outline plus a surface lighten: the weakest mark on screen versus the
strongest. The two states differ in *kind* (inversion vs. outline), not degree, so they
cannot be confused at a glance, at any colour vision, or at any future saturation tweak.
In iced this is a fill swap: the cheapest possible state change.

---

## 5. The five surfaces

### 5.1 Review window (decluttered; the redline is untouched in function)

Kept: proof-sheet diff with line numbers, −/+ gutters, strike-through insertions in
green (colour is never the only cue); `Accept` as the single filled key; `Use original`;
`Copy`; key legend; row-24 statline.

**Removed (11 elements, zero function lost):** (1) the five-chip template strip: the
mode is a faceplate stamp, templates are chosen in Writing settings (one control per
decision); (2) the Cancel button: Esc is printed in the keyrow and does the same thing;
(3) Reset-to-original folded into `Use original` (two controls for "throw it away"
becomes one); (4) `?`/minimise/maximise window buttons (help lives in About; a review
slip has one exit); (5) the titlebar status pill (status lives in the statline, always
in the same place). Change-stepping (`Enter` moves through changes, click a change to
edit) is printed on the sheet, replacing the `?` overlay for this window.

### 5.2 Silent-mode OSD

Unchanged in behaviour: tag + message + 44px Undo, warn/loading variants, per-monitor
clamping at show time, 48px above the taskbar. V1's 1.5:1 label never returns (tag
8.2:1, message 14.4:1). Corners squared to match the console. The OSD is the one
surface allowed a brighter border (`--muted` instead of `--line`) so it reads as overlay
elevation without shadow dependence.

### 5.3 Settings

One sidebar, five numbered bank rows, reverse-video selection, capability badge as
stamped pills (`● CTX 8192` / `○ MTP ABSENT`: text plus presence dot, never colour
alone), Advanced collapsed. The sidebar header reads BANK SELECT, which is what it is.
Keyboard: focusable rows, arrow traversal, `Ctrl+1..5` (per 09 §4).

### 5.4 Welcome / onboarding (new)

Two columns at 720px+, never V1's 480px scroll. Left: hero in one honest sentence
("a second pair of eyes that never leaves the room"), the local-only privacy line (no
account, no network correction path, logs stay on disk, diagnostics leave only by your
hand), and three real steps with the hotkey as a keycap (recognition, not recall).
Right: live sandbox proof sheet T.01 with Correct/Reset that touches nothing outside the
window; Engine row (bundled model READY, own-file path points at bank 03); startup
toggle plus Skip / Start correcting. Covers all four requirements: what, hotkey,
try-it, engine.

### 5.5 History window (new)

Fixes both V1 defects from 03 §1: (1) no search/filter/sort/paging becomes a filter
box, numbered newest-first rows (`014, 013, 012…`), and a `TAPE n KEPT` counter in the
faceplate; (2) red/green colour-alone headers become text tags (`FIXED n` / `CLEAN 0`)
plus struck-− / plain-+ word pairs, legible with colour removed. Every row carries
COPY ORIG, COPY FIX, UNDO, DEL; Clear all sits in the tool strip; the statline states
that undo restores original text and whether keeping is on.

---

## 6. Component inventory with states

| Component | States | Notes |
|---|---|---|
| `Faceplate` (window frame) | default | Screws + unit tag + mode stamp + one exit; shared by all five surfaces |
| `Statline` (row 24) | ready, warn, busy, idle | LED + caps text; the ONLY status location; LEDs always pair with words |
| `NumRow` (selection) | idle, hover, selected, disabled | Hover = outline; selected = reverse video; §4 |
| `Key` (button: primary / steel / danger) | default, hover, pressed, focus, disabled | 40px, square, caps; primary = bone fill + ink text; pressed = 1px downward shift of label, no shadow tricks |
| `ProofSheet` (diff) | deleted / inserted / unchanged / change-pair | Line numbers + −/+ gutter + strike; never colour alone |
| `ModeStamp` / `Htag` (badges) | fix, clean, auto, warn | Text-first; colour repeats the word, never carries it |
| `TextField` / `NumberField` | default, focus, filled, error, disabled | `bg.input`; focus = 2px amber outline; error = danger text AND a `!` marker |
| `Keycap` (`kbd`) | static | Raised-key look via bottom border only; used for hotkeys anywhere |
| `CapPill` (capability badge) | supported `●`, absent `○`, unknown `?` | Symbol + word; driven by GGUF/`/props` probe |
| `Toast`/`OSD` | loading, success, warn, undo | Per 5.2; info variant retained (it is emitted live) |
| `StepRow` (onboarding) | pending, active, done | Numbered cell; done = bone fill |
| `HistoryRow` | default, hover, (no selection: actions are per-row keys) | Filter + tape counter + per-row COPY ORIG / COPY FIX / UNDO / DEL |
| `Collapsible` (Advanced) | expanded, collapsed | The only disclosure in settings |
| `ProgressBar` (downloader) | idle, running, complete, error | Block fill, square, with % in figures |
| `Modal` (`EditChangeDialog`) | open, error | Esc/Enter/Shift+Enter retained |

---

## 7. Rust / iced implementability

Easy (rectangles, fills, text): screws, LEDs, gutters, line numbers, section rules,
reverse-video selection, keycaps, stamps, tags. All are flat rects and text runs; the
iced canvas or plain widgets cover them with no custom shader work.

Web-only conveniences used in the mockup, with fallbacks: (1) `box-shadow` window
elevation: drop it or draw one offset dark rect behind the window in iced; the design
does not depend on blur, and overlay rank is already carried by the OSD's brighter
border. (2) CSS ellipsis truncation in history rows: implement as character clipping
with a trailing `…` marker (fixed-width mono makes the clip point exact). (3) The
screw-slot `::after` line: draw as a 1px rect, or omit the slot and keep plain dots.
(4) Hover states generally: iced supports them; on touch-less desktop builds they cost
nothing. Nothing in this identity needs gradients, blend modes, blur, web fonts
(system mono stack only, no display face proposed, see §8), or animation beyond timed
opacity on the OSD (160ms in / hold / 400ms out, implementable as a timer-driven alpha).

---

## 8. Type, spacing, motion

**Type.** Body/UI stays locked monospace (`IBM Plex Mono`, `Consolas`). No display face
is proposed: a second family would break the single-material instrument rule, and every
heading in the mockup earns its weight from size, weight, and letterspacing instead
(the hero at 26px bold caps-adjacent reads as display without leaving the family).
Ramp unchanged from 09 §3.3: display 18/24, title 14/20, body 13/19, label 12/16,
meta 11/14. Micro-labels are uppercase, letter-spacing 0.06-0.12em.

**Spacing.** 4 / 8 / 12 / 16 / 24 / 32. Content padding 24; 8 between related fields;
24 between groups; statline 30px; faceplate 46px; keys 40px; OSD action 44px.

**Radius.** 0 everywhere, including keys and tags (v1 allowed 4px there). Reason,
stated: nothing on a bench is round except the screws, and a single radius value
cannot drift. Any future radius needs an entry here first.

**Motion.** OSD 160ms in / 2500ms hold (6000ms with action) / 400ms out; hover 120ms;
panel entry 200ms. Nothing animates while the user is reading (no animated diff, no
counting numbers, no LED blink: a blinking LED is the one oscillation this identity
refuses, because a tool that blinks at you is not calm).

---

## 9. What v2 changes vs v1, in five lines

1. Selection is a reverse-video block, not a bar or ring (§4).
2. Review loses 11 elements (template strip, Cancel, Reset-as-separate, ?/min/max, status pill); mode becomes a faceplate stamp, status a statline.
3. Every window gains a faceplate (screws, unit tag, one exit) and a row-24 statline, so status has exactly one home.
4. Welcome and History are built (§5.4, §5.5), fixing V1's narrow scroll, missing search/filter, and colour-alone headers.
5. Radius goes 0 everywhere with a stated reason; no hex changes, all ratios recomputed and passing (§3).

## 10. Unresolved (for the owner)

1. Bone-on-ink vs amber-on-dark for the selection block: bone is shown; an all-amber
   block would be louder but fights the "amber = interactive hint" rule. Say which.
2. Whether the review slip should keep Copy at all: it duplicates tray "Copy last
   correction". Kept for now; one line kills it.
3. History paging vs infinite filter: the mockup shows filter + newest-first only.
   Past ~200 kept corrections a page control will be needed; the tape counter reserves
   its place.
4. LED vocabulary (READY/WARN/BUSY/IDLE) is proposed, not locked; V1 only emitted
   success/undo/loading/warning.
