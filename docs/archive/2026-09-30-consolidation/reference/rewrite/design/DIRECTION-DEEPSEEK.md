# DIRECTION — "Operator's Console" (independent, deepseek)

> Status: `DRAFT` — an **independent** design iteration, produced blind to the other two
> designers' work. Companion to `design/ui-mockup-deepseek.html`.
> Where this and `specs/09-ui-design.md` disagree, the measurement wins; the spec holds
> the critique that justifies each change and remains the canonical reference for *why*
> V1 was revised.
>
> **Verified before writing:** the mockup renders with no overflow and no collapsed
> panels (checked in a live browser: 0 zero-size elements, 0 elements exceeding the
> viewport, page height 4128px). Every contrast ratio in §3 was computed, not asserted.

---

## 1. The identity

**An industrial telemetry panel from the era when nobody had agreed what a UI was.**

The reference axes, named so the choices are auditable:

| Axis | What it contributes |
|---|---|
| **Instrument panels / bench equipment** | Hard frames, engraved uppercase labels, functional grouping, a readout that *shows a measurement* rather than a status word |
| **LED bar-graph meters** | A value displayed as discrete filled segments — the count is the datum, so the scale is visible at a glance |
| **CRT phosphor, circa early 80s** | Amber as the "value" colour. Used for lamps and state bars **only** — never for body text |
| **Crosshair / centreline instruments** | The diff gutter. The redline *is* the crosshair between before and after |
| **Silk-screen printing** | Letterspaced uppercase micro-type for labels; the discipline that keeps uppercase from becoming hard to read |

**Why this reads as hiraeth rather than "retro".** The longing is not for a *look*, it is
for a **relationship with a machine**: one that did one job, told you plainly what it was
doing, and never asked you to sign in. The design carries that by being *quiet and
legible* — a faceplate you could learn by touch. Nothing imitates a CRT: no scanlines, no
vignette, no glow filters, no chromatic aberration. Those are costume. The era is evoked
by **structure, restraint and precision**, which is also the only version of this that
survives being used for eight hours.

**What this is explicitly not:** Matrix green-on-black, synthwave neon, steampunk,
Windows-95 pastiche, or a dark-mode app with a nostalgic font bolted on.

---

## 2. The selection model (replaces the left bar)

The left bar was correctly identified as tired, and it carries a specific inherited
convention (sidebar navigation, ~every framework since 2012). It is also *poisoned* in
this codebase: V1 applied the same 3px amber left border to **both** `:hover` and
`:selected` (`stet.qss:420-429`), so hovering looked like committing.

**Replacement: whole-cell inversion — the physical selector.**

```
┌────┬──────────────────────────┐
│ 03 │  LANGUAGE MODEL          │   ← selected: cell inverts to amber,
└────┴──────────────────────────┘     label goes dark-on-light,
┌────┬──────────────────────────┐     frame thickens to the value colour
│ 04 │  CHAT                    │   ← idle: bone text on panel
└────┴──────────────────────────┘
┌────┬──────────────────────────┐
│ 05 │  WRITING                 │   ← hover: surface lightens only
└────┴──────────────────────────┘
```

Three signals stack so the state is unmistakable, and three more properties matter:

1. **No side is implied.** A left bar says "this line is active"; a fully inverted cell
   says "this card is pulled out". It borrows from a rack of modules, not a nav list.
2. **Hover cannot be confused with selected.** Hover lightens the surface; selected
   inverts it. This is a *hard* guarantee, not a subtle one.
3. **It is screenshot-assertable.** The inverted block is trivially detectable, so the
   state can be verified in a test rather than eyeballed — worth having, because the V1
   bug was invisible to every test.
4. **Index numbers** double as keyboard targets and as a stable way to refer to a page.

**Where a colour bar *is* allowed:** the OSD's left edge (§5). That is a legitimate use —
it encodes *severity*, not position. The rule is: **a colour bar may signal a category;
it must never signal "where you are in a list".**

---

## 3. Colour doctrine — one meaning per lamp

The whole system is one rule:

| Lamp | Meaning | Never means |
|---|---|---|
| **Amber** `#e0a45c` | the value — the edit, the active choice | success, warning, brand |
| **Red** `#e0624f` | destroyed text | an error state, a required field |
| **Green** `#6fbf73` | added text | confirmation, "go" |
| **Blue** `#6a9fd8` | machine state — ready, loaded, working | a link, a selection |
| **Bone** `#e8e6e1` | chrome and all reading text | a category |

**A restricted palette only stays legible if each colour has exactly one job.** That is
what separates a 4-lamp instrument from a christmas tree. Corollary: **body text is never
phosphor-coloured.** Glow is reserved for lamps and state bars, so a coloured element
always means something.

### Measured contrast (computed, sRGB relative luminance)

On `--panel #16181a`:

| Token | Hex | Ratio | Verdict |
|---|---|---:|---|
| `body` | `#e8e6e1` | **14.3:1** | AAA |
| `secondary` | `#b4b2ad` | **8.4:1** | AAA |
| `muted` | `#8b8a86` | **5.2:1** | AA |
| `disabled` | `#8a8a87` | **5.1:1** | AA |
| `amber` | `#e0a45c` | **8.2:1** | AAA |
| `red` | `#e0624f` | **5.1:1** | AA |
| `green` | `#6fbf73` | **8.0:1** | AAA |
| `blue` | `#6a9fd8` | **6.4:1** | AA |

**Every text colour clears 4.5:1 on every surface it can land on** (`void #0d0e0e`,
`panel #16181a`, `raised #1e2124`, `input #101213`). Worst case: `disabled` at **4.6:1**
on `raised`.

**Two of my own first-draft tokens failed and were corrected** — worth recording because
it shows the check is real and not decorative:

| Token | First draft | Failure | Fixed |
|---|---|---|---|
| `disabled` | `#7a7a77` | 4.13:1 on `raised`, 4.49:1 on `void` | `#8a8a87` → 5.1:1 |
| `red` | `#d9584a` | 4.19:1 on `raised` | `#e0624f` → 5.1:1 |

Structural colours are held to a different bar — they must be **visible but quiet**:
`rule #3a3f44` at 1.7:1 against panel, `hair #24282b` at 1.2:1. A frame you notice is a
frame that is too loud.

---

## 4. Type, spacing, motion

**Type — monospace throughout (locked), five steps only:**

| Step | Size | Use |
|---|---:|---|
| `hero` | 26px | welcome headline only |
| `display` | 19px | window titles |
| `page` | 16px | settings page titles |
| `body` | 13px | all reading text, diff body |
| `micro` | 10–11px | labels, ledgers, caps |

**Uppercase + letterspacing is a *label* treatment, never body.** That single rule is what
separates "stamped instrument" from "unreadable". Where a label must be long, it drops to
sentence case.

**Spacing:** 2 / 4 / 8 / 12 / 16 / 24 / 32. Panels breathe at 24–32; related fields sit at
12; micro-labels hug their value at 4.

**Motion:** 160 ms `OutQuart` for fades, 120 ms for hover/press, 200 ms for window entry.
Nothing animates while the user is reading — an instrument does not decorate its output.

**Radius: zero, everywhere.** Not a limitation — the hard frame *is* the identity. There
is no rounded corner in this mockup, and any future radius needs a stated reason.

---

## 5. Surface notes

**Review window — decluttered.** Removed, with reasoning:

| Removed | Why |
|---|---|
| Strength combo box | Replaced by the LED bar-graph. A dropdown *hides* the current level; a segmented meter shows the value **and** its range, and deletes a widget |
| "Edit text" toggle | Competed with the primary action; moved to the diff line's own affordance |
| "Reset to original" as a peer button | Demoted to a quiet `Reset` — it is a correction path, not a decision |
| Always-visible legend | Collapsed into the `?` overlay. A legend read once should not hold permanent space |
| Dot separators and parentheses in status | Machine state is now one blue lamp plus a name. One signal, not three |

**Diff.** Crosshair gutter: each line carries a tick, and any line with a change is marked
in the gutter (`+2`). **Strike-through for deletions** is the non-colour cue, so the diff
survives greyscale and colour-blindness. Red/green are used for changed words only.

**OSD.** Annunciator: lamp, message, action. Left edge is a **severity** bar (legitimate,
per §2). Action is 40px tall. Position clamps per-monitor at show time — V1 computed it
once at construction and could land on the wrong display, and its label sat at 1.5:1.

**Settings.** One indexed sidebar, five rows, no nested tabs, four real settings visible,
twelve behind `Advanced`. The capability readout shows the *measurement*
(`MoE 7.9B/1.3B`, `ctx 8192`, `MTP off`, `GPU 20/24`) rather than asserting a badge —
which makes the "everything is always active" problem visible instead of hidden. An
unsupported capability reads `off` in muted grey, never a dead control with no explanation.

**Welcome (new).** Three numbered steps, the hotkey shown as a keycap, a live before/after
proof, and an honest privacy readout — `Network: none`, `Telemetry: none`. It tells the
truth about what the tool is, which for a local-only tool is also the pitch.

**History (new).** Fixes two V1 defects: it had **no search, no filter, no sort, no
paging** (just a hardcoded `list(200)`), now a query field, mode filters and a sort
control; and its red/green section headers **carried meaning by colour alone**, now text
labels with diff colours reserved for actual changes. Selected row uses the same
inversion model as everywhere else.

---

## 6. Rust implementability (`iced`)

| Idea | Verdict |
|---|---|
| Whole-cell inversion, ruled frames, indexed rows | **Trivial** — rectangles and text |
| LED bar-graph | **Trivial** — N filled rects; a `Row` of styled containers |
| Segmented readout | **Trivial** |
| Crosshair diff gutter | **Straightforward** — a 2-column grid; already the plan per `specs/09-ui-design.md` |
| Per-monitor OSD clamping | **Requires the window API**, not the toolkit — available via `winit` |
| 24px graph-paper substrate | **Borderline.** Static, so it can be drawn once into a background layer, or baked into a tiled texture. Do **not** implement it in the per-frame view — that would burn CPU on a static app. Flagging it as the one place to accept a simpler flat fill if it complicates the shell |
| Uppercase + letterspacing | **Trivial** — text shaping |
| No motion beyond fades | **Helps** — fewer animation surfaces to build |

**No web-only techniques are load-bearing.** The mockup uses plain CSS as a proxy for
canvas-drawn rectangles and text; nothing depends on filters, blend modes, or gradients.

---

## 7. Open questions for the owner

1. **Selection block colour** — amber (value, loudest) or bone (calmer, matches buttons)?
   I chose amber because selection *is* a value, but bone would make the console quieter.
2. **Does the review window keep `Copy`?** It is redundant with accept-then-copy, but
   cheap and sometimes wanted.
3. **History paging past ~200 rows** — cap-and-forget, or a real pager?
4. **LED vocabulary lock** — confirm the four meanings in §3 so the palette cannot drift.
