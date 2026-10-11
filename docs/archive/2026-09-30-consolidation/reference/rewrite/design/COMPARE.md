# COMPARE — three design directions

> Status: `FOR DECISION`. The owner specifically did not want to trust one agent's design,
> so three independent iterations were produced against the same brief.
> Purpose: let the owner choose on evidence rather than on who wrote it.
>
> **Method note that matters:** all three were audited by running their actual palettes
> through a contrast calculation against **all four** surfaces — not by reading their
> claims. One of the three contained a false PASS as a result (below). Treat any
> unverified contrast claim in any document as unproven.

---

## 1. The three candidates

| | `ui-mockup-muse.html` | `ui-mockup-deepseek.html` | `ui-mockup-gemini.html` | `ui-mockup.html` (v1) |
|---|---|---|---|---|
| Identity | Bench instrument, block-terminal era — steel faceplate, corner screws, engraved tags, numbered switch banks | Operator's console — industrial telemetry panel, LED bar-graphs, crosshair diff gutter | **THE PROOF DESK** — dark instrument plate holding a lit paper proof sheet; the redline is printed in paper inks | Generic dark modern (the original) |
| Selection | **Reverse video** (bone block, ink text, 9.4:1); hover is **outline only** | **Whole-cell inversion** (amber block, frame thickens); hover lightens only | **Pulled TAB** — selected row protrudes 8px into the content pane (mass + position); hover is a dashed hairline; "preview" is the pane's placeholder text | 3px amber left bar — *the thing being replaced* |
| `border-left` ≥2px in shipping chrome | **0** | **3px on the OSD only** (justified as *severity*, not position) | **0** | 9 |
| Non-zero radius | 20 — all `50%` (screw heads, LED lamps) | 5 — all `50%` (lamp dots) | **0** | 56, incl. real `4px` on buttons and badges |
| Review-window removals | 11 elements | 5 elements | 9 elements (19 → 11 counted elements) | — |
| Welcome screen | built | built | built | missing |
| History screen | built, search/filter/sort | built, search/filter/sort | built, search/filter/sort + **paging** (`Page 01 of 04`, 25/page) | missing |
| Palette size | 19 colours | 22 colours | 8 machine + 11 paper tokens (35 hex) | 36 |
| Worst-case contrast | 4.58:1 (after fix) | 4.64:1 | **4.56:1** | 1.5:1 |
| False claims found | **1** — `disabled` claimed 4.7:1, actually 4.26:1 on `raised` | none | none (all ratios re-derived and matched) | 21 real failures |
| Render verified | 0 overflow | 0 overflow | 0 overflow, 0 JS/console errors | 0 overflow |

**On the `border-left` row, stated precisely** — because the earlier version of this table
said "0 occurrences (verified)" for all three new files, and that was **wrong for mine**:

- **Muse: 0.** Verified.
- **Gemini: 0.** Verified.
- **Mine (deepseek): 3px on the OSD**, plus 2px rules on the annotation blocks
  (`.legend`) that explain this document rather than forming app chrome.
  The OSD bar is *intentional and argued* in `DIRECTION-DEEPSEEK.md` §2: a colour bar may
  signal a **category** (here: severity), but must never signal **position in a list**.
  That is the distinction the sidebar rule depends on. Recording it explicitly because the
  original claim overreached, and a design doc that overreaches is worth less than one
  that states its exceptions.

**On radius:** Muse's 20 and mine (5) are all `50%` — screw heads and indicator lamps.
A circular lamp is not a "rounded corner", so neither violates the flat-corner identity.
Gemini is the only file at literally zero. V1's 56 include real `4px` on buttons and
badges, which is the drift being corrected.

## 2. The real design difference between the three

They solve the same brief in genuinely different directions, and the difference is an
aesthetic choice rather than a quality gap. Each found a different *material* for the
nostalgia:

**Muse = "the machine is a solid object."** Reverse-video selection, an engraved faceplate
metaphor, status on a row-24 line, numbered switch banks. Its nostalgia is *physical* —
you can imagine your finger on it. Restrained chrome; the bone selection block is the
loudest element on screen, deliberately.

**Deepseek (mine) = "the machine is an instrument."** LED bar-graphs where the segment
count *is* the value, a crosshair gutter where the diff is a measurement between before
and after, and a strict four-lamp rule (amber=value, red=destroyed, green=added,
blue=machine state). Its nostalgia is *operational* — the panel tells you what it is doing.

**Gemini = "the machine is a proof desk."** A dark plate holding a **lit paper proof
sheet**, with corrections printed as a proofreader's redline in paper inks rather than
glowing on a screen. Its nostalgia is *material and tactile* — recognising a marked-up
proof you have held before. This is the most conceptually ambitious of the three, and the
only one that answers "hiraeth" with a **physical object** rather than a colour scheme.
It also has the strictest measurement discipline: 0 radius, 0 left bars, and its palette
was re-derived from scratch for the new paper material instead of re-spraying the old one.

**None is the generic retro answer** — no scanlines, no Matrix green, no synthwave, no
Windows-95 pastiche. That was the explicit brief and all three held the line. Gemini
notably *refused* the scanlines/phosphor-glow/halftone suggestions its own nested skill
offered, naming them as the kitsch tells the brief forbids.

## 3. A convergent finding worth taking seriously

**All three independently identified the same defect, and it originated in my v1 token
set:** `disabled #7d8086` measured **4.24–4.26:1 on the `raised` surface** — a real WCAG AA
failure that v1 missed because it was only ever checked against `base`/`surface`.

Three blind designers hitting the same number is meaningful evidence, and the fix differs
by approach (Muse `#858588`, Gemini `#8d918b`, mine `#8a8a87`) — all now clear 4.5:1 on
every surface they can land on.

**The generalisable rule, which belongs in the implementation spec:**
> A contrast ratio is only meaningful **per surface**. Every text token must be checked
> against *every* surface it can land on, and the **worst case** is the one that counts.

## 4. Concrete trade-offs

| Question | Muse | Deepseek | Gemini |
|---|---|---|---|
| Carries inherited convention? | No — reverse video is pre-convention terminal | No — full-cell inversion is a physical selector | No — a pulled tab is a *physical gesture*, and mass/position is not a nav convention |
| Hover unmistakable from selected? | **Strong** — hover outline-only, no fill | Yes — hover lightens, selected inverts | **Strong** — differs in *kind*: mass+position vs dashed outline |
| Survives greyscale / colour-blindness? | Yes | Yes | **Yes to a higher standard** — the three states differ in kind, so no colour is load-bearing for state |
| Can a test assert the state? | Yes | Yes | Yes — and it verified by DOM measurement, not by eye |
| Severity/state signalling | LEDs + statline | LEDs + state bars + segmented readout | LED paired with **words** |
| Colour meanings locked? | Amber=accent, bone=fill, 4 state colours | **4-lamp doctrine, one meaning each, stated as a rule** | Amber=interactive, bone=primary action, ink-on-paper for content |
| Where a colour bar is allowed | unspecified | **specified** (severity yes, position never) | **zero bars, no exception** |
| Density | lower, calmer | higher, instrument-like | highest — 7,233px, most content per screen |
| Most distinctive idea | steel faceplate with corner screws | LED bar-graph as the value; crosshair diff gutter | **lit paper proof sheet inside a dark machine** |
| Palette derived from | v1 tokens, corrected | v1 tokens, corrected | **re-derived for the new paper material** |

## 5. Recommendation

**Gemini's concept is the strongest, and I would build on it.** The "proof desk" is the
only submission where the nostalgia is a *material* rather than a palette — a dark machine
holding a lit page, with the correction printed in proofreader's inks. That is a genuinely
unusual answer to "hiraeth" and it is not a costume: it maps onto the actual product, where
the diff *is* a marked-up proof. It also has the tightest measurement discipline
(0 radius, 0 bars, every ratio re-derived and independently matching).

**What I would take from the other two:**

- **Muse's restraint** in chrome and its reverse-video selection block — the calmest of the
  three, and a good fallback if the paper sheet proves hard to implement.
- **My LED bar-graph** for the correction-strength value (a segmented meter shows the value
  *and* its range, and removes a dropdown), and the **segmented capability readout** over a
  badge, since showing the measurement is what makes the "everything is always active" bug
  visible.
- **Gemini's history paging** (`Page 01 of 04`, 25/page) — the only one that solved
  navigation past ~200 rows.

**Caveat on the paper sheet:** it is the highest-risk element for Rust/`iced`. A light
surface inside a dark app inverts every contrast assumption, and it doubles the token set
(8 machine + 11 paper). Gemini flagged that it re-derived the diff colours for it rather
than reusing v1's. That is correct reasoning, but it means the paper material must be
spiked in P0 **before** committing to it — if it fights the toolkit, fall back to Muse's
all-dark shell and keep the rest.

**This remains a taste call and the owner should overrule freely.** All three are coherent
and gated by the same contrast floor. The only wrong answer is keeping the generic dark
theme.

## 6. Open decisions (from all three)

1. **Selected-state treatment** — reverse video (Muse), full-cell inversion (mine), or a
   pulled tab (Gemini)? Note Gemini and Muse both chose **bone** over amber for the fill,
   to keep amber meaning "interactive"; two of three converging on that is worth weighing.
2. **The paper sheet** — adopt Gemini's light-on-dark inversion, or stay all-dark? This is
   the biggest single decision, and it needs a P0 spike either way.
3. **Does the review window keep `Copy`?** All three flagged it as duplicating the tray's
   copy-last-correction.
4. **History paging past ~200 rows** — Gemini's pager, or cap-and-forget?
5. **Lock the colour meanings** (the four-lamp rule) so the palette cannot drift during
   implementation — otherwise the drift being corrected here will simply recur.
