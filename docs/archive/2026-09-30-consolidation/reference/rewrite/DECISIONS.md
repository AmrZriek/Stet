# Stet V2 — Decision Log

> **Authority update, 2026-09-26:** historical decisions below are preserved. The owner's later delegated review produced [DECISION-BRIEF.md](../std%20v2/DECISION-BRIEF.md); [the reconciliation table](../std%20v2/README.md#historical-decision-reconciliation) states which decisions remain and which clauses are superseded. Follow that brief for implementation.

> Append-only. One entry per decision: context, decision, why, status.
> Mirrors the role `docs/decisions.md` plays for V1. V1 decisions D1–D45 remain
> relevant as history; this file is the V2 authority.

---

## D-V2-01 — Rewrite target is pure Rust, logic-only port

**Context.** V1 is 30k LOC of Python across 148 files with accumulated workarounds,
dead phases, duplicated settings, and a Rust↔Python bridge that exists only to join
two runtimes the app does not need. User assessment: unmaintainable, slow, buggy.

**Decision.** V2 is a pure-Rust application. Python does not ship in any form. The
`crates/` workspace is the foundation and is extended, not rewritten. What transfers
from V1 is **logic and data only** — no code, no line-by-line translation.

**Why.** Two runtimes and a JSON-RPC boundary cost latency, complexity, and failure
modes; the native work already lives in Rust, so the boundary is pure overhead.

**Status.** LOCKED (user, 2026-09-13).

---

## D-V2-02 — Every output-inspection guard is dropped; only input protection and output hygiene remain

**Context.** V1 layers a stack of *post-generation inspection* on top of the model's
output: hallucination ratio, hunk guard, post-splice sanity, repetition/echo/refusal/
no-change detectors, corruption detector, and a ~4,300-entry typo dictionary pre-pass.
V1 also does two things that are **not** inspection, which are easy to confuse with it:
it protects parts of the *input* (masking) and it performs mechanical *text cleanup*
(stripping `<think>` tags, stripping a "Here is the corrected text:" preamble).

**Decision.** Drop **all** output-inspection guards. Nothing in V2 inspects the model's
output and decides it is suspicious, too different, too long, too short, repetitive, a
refusal, or a no-op. The full removed list:

| Removed | What it did |
|---|---|
| `_hallucination_ratio` + `PROFILES[...].hallucination_threshold` | rejected output that diverged too far from the input |
| `apply_hunk_guard` | rejected individual edit hunks that expanded or disappeared |
| `_post_splice_sanity` | rejected output by word-count ratio bands |
| `_loses_meaningful_repetition` | rejected output that lost intentional repetition |
| `_remove_introduced_duplicate_sentences` | post-hoc de-duplication of model output |
| `_max_adjacent_word_runs` / `_max_adjacent_sentence_runs` | repetition detectors |
| `_is_corrupt_output`, `_is_fewshot_echo`, `_is_no_change_declaration`, `_is_refusal_or_empty` | content classifiers |
| `_normalize_typo_divergence`, `_edit_dist`, `looks_like_prose` | divergence/prose heuristics |
| `_dict_prepass` + `stet/core/typos.py` (4,391 LOC) | deterministic spell-fix pre-pass |
| `hallucination_threshold` per mode / per profile (0.45 / 0.75 / 0.97 / 1.0) | the config surface for the above — **the keys are deleted by the importer, and no test asserts them** |

**What remains, and why it is not a guard.** Only two things, both mechanical:

1. **Input protection (masking)** — URL/path/email/code and user protected terms are
   replaced with `__STET_PROTECTED_n__` placeholders *before* the model sees them, and
   restored byte-identically after. This is not a judgement about the model's output; it
   is a placeholder swap. It is O(n) string work with no failure mode of its own.
2. **Output hygiene** — strip thinking tokens (`<think>…</think>` and equivalents) and
   strip a leading meta-commentary preamble. These are *mechanical text transforms*, not
   accept/reject decisions. A preamble strip either removes a known prefix or does
   nothing; it never discards the model's work.

The distinction that matters: **nothing in V2 can reject or override the model's output.**
A guard can throw work away; the remaining two cannot.

**Why (user's stated rationale, 2026-09-13).** Two reasons, in the user's words:
**(1) the models got better** — the failure these guards were built to catch is no
longer the common case, so they are a workaround whose original cause has gone; and
**(2) minimum bloat** — the guards are speculative detection code that costs latency,
tokens, and false rejections, and the rewrite's goal is the smallest correct system.
Stated as a principle: **let the model handle itself rather than wrapping it in layers
that cause silent problems of their own.**

In engineering terms: these are *detection* mechanisms (let anything happen, then try
to notice it went wrong). V2 replaces them with *prevention* — small units of work, and
never asking the model to reproduce text it was not asked to change.

**Evidence that the guards were themselves harmful (verified in V1 source,
`FINDINGS.md` F5).** Two of them reject *correct* output today: a 60-character refusal
gate discards any correction that legitimately expands a short sentence
(`model_manager.py:1739-1770`), and the streaming path calls the ratio guard without the
mode's strength, silently applying the wrong threshold (`FINDINGS.md` F5). Removing the
stack removes these defects rather than porting them.

**Evidence that the remaining two are worth keeping (measured 2026-09-13).** On a
URL/path-dense document, single-pass lost **7 of 17** protected atoms and chunked lost
**1 of 17** — with no truncation and no error. Masking is the only mechanism that
catches that, and it is free. Separately, 1 of 12 runs leaked a meta-commentary preamble
on the same input type, which the strip handles mechanically.

**Explicitly NOT carried:** any hallucination threshold value, any word-ratio band, any
repetition/echo/refusal detector, any post-splice check, the dictionary pre-pass, and
the four threshold config keys. If an implementer finds any of these in a V2 spec, that
spec is wrong.

**Status.** LOCKED (user, 2026-09-13; scope tightened by user clarification).

---

## D-V2-03 — Chunking is `sequential-chunked`, triggered ONLY by context overflow

**Context.** V1 uses 60-word correction / 250-word rewrite chunks with a parallel
`ThreadPoolExecutor` fan-out. The prior plan claimed single-pass streaming truncated
long documents; the live benchmark (`bench/chunking/RESULTS.md`) **did not reproduce
that** on a 741-word document (741 → 741 words, `finish=stop`, 37/37 sentences, twice),
and found that chunking gave **no quality benefit on ordinary text** while inflating
output on formatted text (+32% markdown, +47% URL-dense).

**Decision (user, 2026-09-13).** Strategy: **`sequential-chunked`**. The trigger is
**exactly one condition** — the text does not fit the model's context window:

> In the user's words: *"if the text size exceeds the context window size, that's when it
> should chunk. We're gonna have to build a really robust detection mechanism to make
> sure that the input and output plus all the instructions never exceed the context
> window size."*

Fits → **single pass**. Does not fit → **sequential chunks, processed in order**.
Chunks never run in parallel (slots only time-slice the same device; the parallel arm is
unmeasured and correctness must not depend on it). The V1 `PROFILES` word caps (60/250)
are **not carried** — chunk size derives from the token budget, not from a hardcoded
word count, and the measured data shows 60 words performed *worse* than 40 and 120.

**Why this trigger and not others.** Chunking is a safety mechanism for oversized input,
not a quality strategy: on text that fits, it costs time, inflates the output, and does
not improve the correction. The measured atom-loss correlation on URL-dense input (§3.4
of the results) is a **masking** concern with an unverified mechanism, and must not
drive the chunking policy.

**Implementation burden (the real work).** "Does it fit?" is a token question, and the
app currently answers it with a word-count estimate that is wrong in both directions.
V2 must: tokenize rather than estimate, reserve the output budget up front, read the
per-slot budget from `/props`, re-derive it on change, and **check `finish_reason` on
every response** — because context/stream truncation is silent and is exactly the
failure class `FINDINGS.md` is about. Full spec in `bench/chunking/RESULTS.md` §4.1.

**Status.** CLOSED (user, 2026-09-13). Supersedes the "OPEN / deferred to measurement"
wording above.

---

## D-V2-04 — V1 audit is citation-backed; synthesis is not delegated

**Context.** A rewrite of this size fails silently when the audit is shallow or when
the plan is written by an agent with no conversation context.

**Decision.** Wave 1 runs six independent audits (LLM layer, core pipeline, UI
inventory, Rust inventory, test map, capture defect) plus benchmark/template/eval/design
specs, each owning exactly one output document with `file:line` citations. The master
plan (`PLAN-V2.md`) is written by the orchestrating agent, not by a subagent. Wave 2
gets independent second opinions from three differently-backed general agents, and
disagreements are reconciled explicitly in `reviews/`.

**Status.** LOCKED (user directive, 2026-09-13).

---

## D-V2-05 — Capture completes before any Stet window takes foreground

**Context.** `specs/02-core-pipeline.md:791` marked V1's "instant capturing shell"
(`_show_capturing_shell`, `app.py:2298-2311`) as TRANSLATE — "instant-shell UX is
the product win". `specs/06-capture-defect.md:200` requires it **DROPPED** because
it is the other half of the first-press race: the shell is mapped on the Qt main
thread while the capture worker is restoring the foreground to the target, and the
map can re-overtake the restore.

**Decision.** The pre-capture shell is DROPPED. "Capture before any Stet window
takes foreground" is a **hard precondition**, not best-effort. Spec 02 §9 is
superseded on this point.

**Why.** The reproduction is decisive: press 1 with the shell still mapping took
955 ms and returned 0 chars; press 2, with no shell in flight, took 267 ms and
returned 1292 chars. Correctness beats perceived latency when the latency
optimisation *is* the race.

**How the latency is recovered.** Not by showing something during capture, but by
showing the panel fast *after* it. If a progress affordance is ever shown
mid-capture it must use the flag set already proven safe in this codebase —
`Qt.Tool | FramelessWindowHint | WindowStaysOnTopHint` **plus
`WA_ShowWithoutActivating`** (`osd.py:36-45`) — never the panel's
`activate=False` path, which lacks that attribute and still steals focus.

**Status.** LOCKED (resolves a P0 cross-spec contradiction; verified by Main).

---

## D-V2-06 — Diagnostics are local-only; the user sends them manually

**Context.** The error taxonomy and logging depth depend on whether crash/error data ever
leaves the machine. The product's whole proposition is local processing.

**Decision (user, 2026-09-13).** **Full logging, entirely local.** The app keeps detailed
logs on the user's own machine, and the user sends them **manually** if they choose to.
**No automatic transmission of anything, ever.** In the user's words: *"it should be
keeping full logs, but everything should be local and the user would have to send it
manually as that's an issue with privacy if it was sending automatically."*

**Consequences for the design.**

- **Log verbosity is not a privacy trade-off** — since nothing is transmitted, the app can
  log generously (which is what makes the silent-failure class in `FINDINGS.md`
  diagnosable). The cost is disk, so logs rotate and cap.
- **There is no telemetry surface**, no opt-in/opt-out, no anonymisation step, and no
  network client for it. This deletes work rather than adding it.
- **Every failure must be diagnosable from the user's own log**, because that log is the
  only channel. This reinforces the typed-capture-outcome requirement (`FINDINGS.md` F2/F3):
  a named reason in the log is what lets the user report a real problem.
- **A "copy diagnostics" action** (one click to produce a redacted report the user can
  paste) is the supported path — the V1 tray already has "Copy Debug Info" (`app.py:966`),
  and V2 keeps the concept.
- **Redaction still matters** for that manual bundle: captured text may be sensitive, so
  the report must summarise rather than dump, using the existing `redact` precedent.

**Status.** LOCKED (user, 2026-09-13).

---

## D-V2-07 — The redline before/after diff is the product and stays

**Context.** The user was asked whether "accessibility" meant something other than the
diff view. It did not — **that question was about screen-reader/assistive-technology
support for blind and low-vision users, which is a separate concern from the diff.**

**Decision (user, 2026-09-13).** The **before/after redline diff stays exactly as the
product's core surface** — *"I do want the same UI with the diff view of the before and
after."* This was already locked; it is restated here because the accessibility question
created confusion.

**Clarification of the two separate issues:**

| Concern | What it means | Status |
|---|---|---|
| **The diff view** | The redline before/after comparison the user sees after correcting. | **LOCKED — stays.** Mandatory surface, not optional, no clean-view toggle |
| **Accessibility (a11y)** | Whether the app is usable by people relying on **screen readers** (Narrator, NVDA) or other assistive tech — i.e. does the UI expose the diff and controls to a non-visual user? | **STILL OPEN.** Not a visual-redesign question, and the answer does not change the diff view |

**Why it matters technically, not morally.** The framework candidates differ sharply here:
`Slint` has the strongest native assistive-technology story; `iced` (currently preferred on
other grounds) is weaker. If a11y is required, the framework ranking changes — that is the
*only* reason the question was asked. It can also be deferred with a known cost.

**Status.** Diff view LOCKED. Accessibility was later decided in D-V2-08; screen-reader support is deferred for V2.

---

## D-V2-08 — Accessibility is deferred; no screen-reader commitment for V2

**Decision (user, 2026-09-13).** Accessibility is **not a release requirement** for V2 and
is not designed for. Skipped on the reviewer's recommendation.

**What this means concretely:** the V2 UI is not required to expose the diff, controls, or
state to Windows Narrator / NVDA, and no assistive-technology (AT) affordances are
blocking. The **diff view itself is unaffected** — it stays mandatory (`D-V2-07`); this
decision is only about non-visual access to it.

**Consequence for the framework:** the ranking collapses to fit, and **`iced` becomes the
choice** on its own merits (tokens-as-data, native async/streaming, custom canvas for the
diff). `Slint`'s AT advantage no longer decides anything, so `Slint` stays the documented
runner-up rather than the pick (`PLAN-V2.md` §1).

**Explicitly accepted cost:** retrofitting AT support later is materially harder than
building it in. This is a deliberate trade, recorded so it is a decision rather than an
oversight. Revisiting is legitimate if AT users become a real audience, and the trigger is
stated: **assistive-tech support becoming a release requirement reopens the framework
question.**

**Status.** LOCKED (user, 2026-09-13).

---

## D-V2-09 — "Write Like You" is dropped as unnecessary overhead

**Decision (user, 2026-09-13).** The **Write-Like-You / "My Style"** feature is **dropped
entirely**. The user's reason: *"too much overhead."*

**What is removed:** the Templates page's three free-text sample boxes plus the
"Create Style Template" button, and the one prompt string they fold into
(`settings_pages.py:963-1003` → `:1007-1054`). No V2 equivalent.

**Why dropping it is sound, not just convenient:**

- The **new casual/social template covers the intent** — improving a user's own register
  without formalising or adding emojis (`specs/07-templates.md` §3). Two mechanisms for one
  job is exactly the duplication this rewrite exists to remove.
- Its interface was **4 widgets producing 1 prompt string**, persisted as a template row.
  Users already have a full template editor with an equal-or-better tool for the same job.
- It carried a **persisted-config surface** (the `templates["My Style"]` row) that the
  migration would otherwise have to preserve for a feature nobody asked to keep.

**Migration consequence:** any `My Style` template row a V1 user created is **not**
imported. A user-authored *custom* template with a different name **is** preserved — the
drop targets the built-in generator, not user templates (`manifests/01-MIGRATION.md`).

**Supersedes:** `specs/07-templates.md`'s `DECIDE (eval-gated, T2)` verdict for this row.
The eval gate is no longer needed because the decision is not evidence-dependent — it is a
scope call.

**Status.** LOCKED (user, 2026-09-13).

---

## D-V2-10 — Chunking signed off as spec'd; no further benchmarking

**Decision (user, 2026-09-13).** The chunking policy in **`D-V2-03` is accepted as final.**
No additional model spread, no GPU repetition, no re-benchmarking. The user's framing:
*"the chunking, I guess we won't do it again?"*

**The decisive reading — all three possible meanings land in the same place:**

| Reading | Result |
|---|---|
| "No further chunking *benchmarking*" | Accept `D-V2-03` as measured on one model, CPU-only. Follow-up measurements are cancelled |
| "Chunking *doesn't happen* unless the text overflows" | Exactly what `D-V2-03` already specifies. Confirms it |
| "Delete the whole chunking *feature*" | Also converges — see below |

**Why even the third reading is safe.** `D-V2-03` already says chunking is *not a feature*;
it is a guard for oversized input. If a selection **fits** the context window — the normal
case for highlight-and-correct — the code path is a single request and no chunking executes
at all. And if a selection genuinely **exceeds** the context window, the only alternatives
are to chunk or to **refuse**, so a refusal branch is needed regardless. That branch is a
few lines either way.

**Net effect on the implementation contract:** unchanged. The fit check, sequential split,
and `finish_reason` verification stay as specified (`bench/chunking/RESULTS.md` §4.1) — but
they are treated as **error handling for oversized input**, not as a tuned pipeline. The V1
`PROFILES` word caps (60/250) are **not** carried, and the measured finding that 60-word
chunks underperformed stands as a reason not to reintroduce them.

**Confidence accepted:** the policy rests on one model (Qwen3.8-2B), CPU-only, with a
full-offload GPU check. The measured single-pass completeness result (741 → 741 words,
`finish=stop`, 37/37 sentences, twice) is the load-bearing evidence, and it is High
confidence. The user accepts the remaining uncertainty rather than spending more time on it.

**Status.** LOCKED (user, 2026-09-13). Supersedes the "follow-up measurements" note in
`bench/chunking/RESULTS.md` §4.

---

## D-V2-11 — UI identity: three independent directions, "Proof Desk" recommended

**Context.** The owner rejected the first design direction as too generic: the selected-state
left bar was "very typical", the main UI was cluttered, and the welcome and history screens
were missing. He asked for a specific identity — *old nostalgic computer / video-game
brutalist — unusual nostalgia or hiraeth, like the era when UI was new and people were still
exploring* — and, not trusting a single agent's taste, asked for independent takes.

**Decision.** Three independent iterations were produced blind to each other
(`ui-mockup-muse.html`, `ui-mockup-deepseek.html`, `ui-mockup-gemini.html`, each with a
`DIRECTION-*.md`). Comparison and audit: `design/COMPARE.md`.

**Recommended concept: "The Proof Desk" (Gemini)** — a dark instrument plate holding a lit
**paper** proof sheet, with corrections printed as a proofreader's redline in paper inks
rather than glowing on screen. It is the only submission where the nostalgia is a *material*
rather than a palette, and it maps onto the product, where the diff genuinely *is* a
marked-up proof. It also had the strictest measurement discipline: 0 radius, 0 colour bars,
and every contrast ratio independently re-derived and matching.

**Carry-over from the other two:** Muse's chrome restraint and reverse-video selection
(also the fallback if the paper material fights the toolkit); deepseek's LED bar-graph for
correction strength and its segmented capability readout; Gemini's history paging.

**Flagged risk.** The light paper sheet inside a dark app is the highest-risk element for
Rust/`iced` — it inverts every contrast assumption and doubles the token set (8 machine +
11 paper). **It must be spiked in P0 before commitment.** Fallback: Muse's all-dark shell.

**Outcome of the exercise — a convergent defect.** All three designers independently found
the same failure: v1's `disabled #7d8086` is **4.24:1 on `raised`**, a real WCAG AA failure,
because the v1 token set was only ever checked against `base`/`surface`. Three blind
findings of the same number is meaningful evidence. The rule is now recorded:

> **A contrast ratio is only meaningful per surface.** Every text token must be checked
> against *every* surface it can land on; the worst case is the one that counts.

**Status.** Concept RECOMMENDED, **not yet chosen** — the owner selects. Open items are
listed in `design/COMPARE.md` §6 (selection fill colour, whether the paper sheet is adopted,
whether `Copy` survives, history paging, and locking the colour-meaning rule).
