# Review — GLM 5.3 (product, prompts, settings, evaluation)

> Reviewer: `ReviewGlm`. Lens: *will the user actually get a better product, and are
> the specs honest about the numbers?* I am a reviewer, not an author — nothing here
> edits the specs. Every criticism cites spec section and, where possible, V1
> `file:line`. Checks I could not complete are marked UNVERIFIED.
> Verified against the V1 tree on 2026-09-13.

---

## 0. Verdict in three lines

- **Prompts (07)**: strongest spec in the set. The voice-preservation mechanism is the
  right design for temperature-0.0 1–4B models. One real internal contradiction
  (Professional Email's "Write only the email body" vs its own keep-greeting rule),
  and P4's "one negation" budget is violated by three of the seven shipped prompts.
- **Settings cull (03)**: right direction, sloppy bookkeeping. The DROP list
  mislabels live keys as "provably inert", MERGE and DROP contradict each other on
  five keys, the header count (15) doesn't match its own list (~18), and merging the
  chat hardware block is a real regression for `chat_use_separate_model=True` users.
- **Eval harness (08)**: honest about V1's defects and the best power-analysis in the
  set, but 17 criteria with mostly round-number thresholds, three criteria that are
  noisy or tautological under deterministic sampling, and per-stratum gates that n=20
  cannot support. It will not get used at this size. Cut to ~7 gating criteria.

---

## 1. Prompt set (specs/07-templates.md) — per-prompt verdicts

User bar for this review: email advisable; notes and dictation stay; add a
casual/social-comment template that improves the user's own register WITHOUT emojis,
without forcing informality, without corporate polish — on 1–4B models that follow
instructions poorly.

### 3.1 Spelling Only — KEEP verbatim — AGREE
I byte-compared the spec's quoted block against `stet/constants.py:353-362`: identical,
including the `"teh"/"blockkers"/"postphone"` examples. Keeping it and its live baseline
(`docs/SESSION_LOG.md:520`'s 263/2/38 line) is correct; rewriting it would invalidate the
only pinned behaviour in the project. No criticism.

### 3.2 Full Correction — REVISE — AGREE, one nit
The V2 text is a strict improvement over V1's opener ("Correct the text completely
without stylistically rewriting it.", `stet/constants.py:370`): "Give every sentence the
ending punctuation it needs" directly targets the documented terminal-punctuation drop
(`docs/SESSION_LOG.md:369-371`). The added positive punctuation rule is exactly the kind
P4 permits (strong attractor). One nit: the keep-list now names seven things ("meaning,
tone, formality, sentence order, repetition, and phrasing") while §1/P4 argues every
added restriction dilutes the others — the spec never reconciles its own budget with
this list. The matrix (full_01, full_02) covers the two failure modes that matter, so
this is a wording risk, not a design flaw.

### 3.3 Rewrite & Polish — SIMPLIFY — AGREE, with the T1 fallback made mandatory
Moving the formatting paragraph to the wrapper is correct per P2 (the measured failure
was two layers disagreeing, `docs/decisions.md:719-740`), but note that the spec's own
history says this formatting paragraph exists *because* Decision 33's regression
(`rewrite_01_markdown`'s own note says so). Making the restore conditional on one eval
case is fine, but T1 should be phrased as "restore if it fails on **any** target model,
ever" — one flaky GPU-contention run should not silently re-inline the paragraph. The
spec says "if `rewrite_01_markdown` fails on any target model" — accept, with the
proviso that the run must be the frozen corpus at the standard repeats, not a smoke run.

### 3.4 Clean Up Dictation — REVISE — AGREE
"Reword only where the meaning is unclear" is a good edit-budget analogue for dictation.
The kept "Do not summarize." is one of the three negations in this prompt ("Do not
summarize", plus "Reword only…" bounded, plus implicit). Acceptable; the fillers/false-
starts matrix (dict_01, dict_02) is the strongest set of cases in §6. No criticism that
would change the verdict.

### 3.5 Professional Email — ADD — AGREE the template, but the prompt has a real defect
**The "Write only the email body" line contradicts the keep-list.** The prompt says
"Keep the writer's own greeting, sign-off, voice…" and then "Write only the email body."
For a model that follows instructions poorly, "the email body" plausibly excludes the
greeting and sign-off — which the very next eval case (email_04) requires preserved
(`must_contain: ["Hi Sarah,", "Thanks,", "Amr"]`). This is exactly the A2-class
self-contradiction §5 bans ("a rule that contradicts the wrapper" — here, a rule that
contradicts the prompt's own first sentence), and it lands in the model's most literal
reading. The spec anticipates dilution ("if the eval shows it dilutes attention, cut it
first") but frames the line as "the wrapper's request restated in domain terms" — the
wrapper says return only the processed text; it never says "body only". Either delete
the line or reword to "Return the email exactly as structured: greeting, body, sign-off,
with nothing added."
The no-invention clause itself ("Add no subject line, greeting, or sign-off that is not
already there") is right and is the correct single negation for this register.

### 3.6 Casual Comment — ADD — the mechanism is sound; the instruction load is at the limit
This is the review's central question: will a 1–4B model at temperature 0.0 obey it?
Assessment of the five-part mechanism (§4):

1. **Register anchoring by input** — correct and the most important choice. "The way
   the writer would, only cleaner" has no register adjective to resolve against its
   prior, which is exactly the failure mode of "casual" on tiny models. Sound.
2. **Explicit keep-list** — sound, but it enumerates 8 surface features ("voice,
   language, slang, capitalization, and punctuation style … emojis, exclamation marks,
   and line breaks"). The spec's own P4/A9 warns that rule lists are budgets. Combined
   with the 2 permitted negations and "Write only the rewritten text" (a third
   imperative that restates the wrapper), this is ~11 constraints — at the top of what
   a 1–2B model holds at temp 0.0. The honest position, which the spec mostly takes
   (the matrix is "the instrument"), is that this is measured, not assumed. I agree
   with shipping it, but T2 (Write-Like-You escalation) should be pre-scheduled into
   the first eval run rather than left as a contingency, because a 1B model will
   likely no-op this prompt (see below).
3. **Edit budget** — "Cut words only where the sentence is confusing without them" is
   the anti-corporate-polish mechanism and is better than any "don't be formal"
   sentence. Sound.
4. **Character-inventory lock** — "keep the emojis … and add none" stated as inventory
   conservation is the right phrasing for this model class. Note it *contradicts*
   casual_04's intent: input "…the sync finally just works" has no exclamation mark and
   must_not_contain includes "!" — but the keep-list says keep the exclamation marks
   "that are already there", which is consistent. Fine.
5. **Language lock** — matches the documented cross-language mangling class
   (`stet/ui/settings_pages.py:1101-1114` si→is). Sound.

Will a 1–4B at temp 0.0 ignore it? The realistic failure is not register drift — it is
**the no-op attractor**: a keep-list this strong plus temperature 0 makes "return the
input unchanged" the highest-probability completion, i.e. the template under-corrects
(casual_09's 'gonna/kinda' survive is required, but so is "Fix spelling, typos" on
inputs with actual typos — casual_02 expects 'u'→'you' to be *acceptable*, meaning the
template is allowed to edit; a strict reading of the keep-list argues the other way).
The spec's scoring rule 2 (register fault vs task fault counted separately) is exactly
the right instrument for this, and `expect_edited:false` prevents under-editing from
being scored as failure. My verdict: mechanism sound, ship it, but expect the first
frozen run to show under-correction on casual_02/casual_08 and pre-plan the T2
escalation. Do not "fix" it by adding more negations — that is the A9 trap.

One wording inconsistency to flag: P4 says negations are "spent only on the model's
strongest wrong attractor" (singular) and the casual prompt's design note says "Two
negations survive here and both are load-bearing". Both new prompts (email: no
subject/greeting/sign-off; casual: add-none + no-formalise/no-greeting) ship two
negative clauses. P4 as written is violated by 2 of 2 new prompts and by Notes
("Do not add information", "Write only the notes") and Dictation ("Do not summarize").
Either P4 is a budget of two, or the prompts are over budget. Since the matrix, not the
principle, is the instrument, reword P4 to "at most two, each tied to a named attractor".

### 3.7 Notes — REVISE — AGREE
Making the bullet shape mechanical ("`- ` on every main idea") is the correct
tiny-model rule; the conditional "## heading only when clear sections" is the riskiest
clause in the set (a 1B will either always or never add headings) but notes_02/06
measure exactly that. Keep.

### The MERGE/DROP calls — Professional Tone MERGE: AGREE. Academic DROP: AGREE, evidence weak
- **Professional Tone → MERGE**: the reasoning holds. V1 shipped it as workplace
  register; V2's `Rewrite & Polish` keep-clause ("tone, and formality") plus
  Professional Email cover the axis. Verified the V1 text is a near-duplicate of
  Rewrite & Polish's job (`stet/constants.py:179-189` vs `:383-400`). The one real
  loss: "make this sound professional" applied to a *non-email* text (chat message,
  doc paragraph) now has no one-click home — the user must open Rewrite & Polish and
  accept its restructuring licence ("Combine, split, reorder…"). Mitigation exists
  (templates are editable), but the plan should say that raising register on non-email
  text is now an editable-clause exercise, not a button.
- **Academic & Scholarly → DROP**: agree with the verdict — the instruction "Replace
  conversational phrasing … with objective wording" is an open register-escalation
  invitation on a model with only the wrapper as factual guard — but the stated reason
  "No user demand" is asserted with no citation. If there is no telemetry, say
  "no recorded demand"; the register-escalation argument alone is sufficient.
- **Custom Patch DROP**: agree; verified dead-by-default (`"enabled": False`,
  `stet/constants.py:405`) and its persona opener is the §5/A3 anti-pattern verbatim.
- **Write-Like-You → DECIDE**: agree it is the only legitimate few-shot use, and I
  would go further than the spec: given P9 (determinism) plus a 1–4B target, the
  sample-builder is the *only* mechanism in the entire product that can actually move
  register on a weak model. "Keep as a persisted feature only if the casual template
  fails" under-weights it — I'd keep it unconditionally; it is 3 text boxes and a
  string fold (`settings_pages.py:1007-1047`, generated prompt 62 words per the spec).

### §6 Validation matrix — mostly strong, two brittleness flags
- The 45-case matrix with literal `must_contain`/`must_not_contain` is falsifiable and
  CI-gateable (`judge:false` cases), which is the right split. Coverage claim (every
  prompt: question/command/URL/already-good/markdown/non-English) checks out by
  inspection of the JSONL.
- **Brittle literal:** `dict_04` `must_contain:["Monday"]` while the input has
  "monday" — this silently requires capitalization normalisation *and* digit
  normalisation ("9" for "nine") in one template whose register is transcription.
  Intentional per the note, but it will read as a false failure the first time it
  fires on an otherwise-correct run; say "capitalisation/digit normalisation expected"
  in `notes`, not only in the harness operator's head.
- ** Brittle negative:** `casual_01` `must_not_contain:["Sure,"]` — a corrected
  sentence can legitimately begin "Sure," only if the model answered the question
  (the actual failure), so this one is fine. `full_03`'s `must_not_contain:
  ["update..", "update !"]` is a whitespace-fragile pair; fine as data, but note the
  scorer must not trim before matching or this test can never fail.

---

## 2. Settings cull (specs/03-ui-inventory.md §2.3) — audited DROP list

The direction (61 engine keys → shared hardware block + ~14 user-facing controls) is
right. The list itself has five defects:

1. **`typical_p`/`chat_typical_p` are NOT "provably inert" — they are live.** 03's own
   §2.2 table lists `typical_p` as **Honored — sent in both the CLI argv and the
   request payload**, and I verified the request payload sends it:
   `"typical_p": self._get_param("typical_p", 1.0)` (`stet/llm/model_manager.py:2211`).
   `specs/01-llm-layer.md:835` agrees ("Sent per request but not on the CLI"). The DROP
   rationale "provably inert or superseded" is false for these two keys; the honest
   rationale is "default 1.0 disables it and top_p covers the need". Dropping it is
   *probably* safe — but a user who set `typical_p < 1.0` loses a working sampler
   silently. The config importer must either migrate `typical_p ≠ 1.0` to a visible
   note or refuse silently-dropping tuned values. As written, the spec's evidence
   contradicts its own verdict label.
2. **Five keys appear in both MERGE and DROP.** §2.3 MERGE says `chat_gpu_layers`,
   `chat_parallel`, `chat_threads`, `chat_threads_batch`, `chat_batch_size`,
   `chat_ubatch_size` → "one hardware block shared by both models", while the DROP
   list kills `chat_batch_size`, `chat_ubatch_size`, `chat_threads`,
   `chat_threads_batch`, `chat_parallel`. A key cannot be merged and dropped. Since
   §6.2 admits the tallies were not machine-checked, this is exactly the kind of
   unresolved list the cull will inherit.
3. **Merging the chat hardware block is wrong for the one user it exists for.** The
   whole point of `chat_use_separate_model` (`chat_model_path`, `chat_keep_loaded`,
   `chat_idle_timeout_seconds` — all KEEP) is that the chat model is a *different
   GGUF*. Different GGUF → different `gpu_layers` (a 3B chat model wants full
   offload while a 14B corrector cannot), plausibly different `context_size`. V2 keeps
   the chat model's file and lifecycle but forces its hardware settings to the main
   model's — the spec keeps "your chat model is different enough to need its own file
   and lifecycle" while asserting "identical silicon settings". Minimal fix: when
   `chat_use_separate_model=True`, keep exactly two chat overrides (`chat_gpu_layers`,
   `chat_context_size`) and merge everything else. When False, the merged block is
   strictly better (V1's chat page is dead UI in that case, `settings.py:499-507`).
4. **The count does not close.** Header "DROP (15)" vs the list: `tfs_z`,
   `chat_tfs_z`, `typical_p`, `chat_typical_p`, `chat_batch_size`,
   `chat_ubatch_size`, `chat_threads`, `chat_threads_batch`, `chat_parallel`,
   `chat_flash_attn`, `chat_rope_freq_base`, `chat_rope_freq_scale`, `backend_mode`,
   `correction_temperature`, `correction_top_k`, `correction_top_p`,
   `correction_min_p`, `patch_chunk_size` = **18 items** (15 only if the four
   `correction_*` keys count as one and `patch_chunk_size` is excluded). §6.2 admits
   the tallies were never machine-checked; this list is the proof.
5. **Count drift across specs for the same population.** 03 §2.1: 30 chat duplicates /
   61 distinct keys. `00-boundary.md` §5: "34 of 36 `chat_*` keys are live through
   this indirection" and separately a 31-pair list (= 62 keys). These three counts
   describe the same chat family and cannot all be right. The 31-pair list also
   includes `keep_loaded`/`idle_timeout_seconds`, whose chat twins are KEPT as separate
   user-facing controls in §2.3's KEEP list (`chat_keep_loaded`,
   `chat_idle_timeout_seconds`) — so the "shared hardware block" story and the KEEP
   list disagree about lifecycle keys too.

**Is `typical_p` safe to drop?** Yes on merits (default 1.0 = disabled; `top_p` covers
the niche), but fix the label and add an importer rule. Everything else on the DROP
list I checked or could not fault: `tfs_z`/`chat_tfs_z` verified dead (see §5 below),
`backend_mode` macOS-only (out of scope per locked decision), `patch_chunk_size`
0-references (UNVERIFIED — did not re-grep), and the `correction_*` hidden keys are
read only via the correction override path (`model_manager.py:2194-2208` — verified) so
hardcoding the correction profile preserves behaviour for anyone who never edited them;
the config importer should still log a warning if a migrated config carries
`correction_temperature ≠ 0.0` instead of silently discarding it.

---

## 3. Capability gating (specs/03-ui-inventory.md §3) — which signals are real

| Signal proposed | Obtainable? | Verdict |
|---|---|---|
| MTP (sibling draft file, `nextn` GGUF keys, filename heuristics) | Yes | Real; already wired in V1 (`stet/llm/utils.py:78-100`, `settings.py:510-529` per spec). The one gating signal that exists today. |
| KV-cache type (`--cache-type-k/v` acceptance) | Partially | Read-back from `/props` or an argv-accept probe is a **runtime probe**, not GGUF metadata — it costs a server restart cycle per probe and cannot be known before first load. Obtainable, but the spec should say when the probe runs (first load) and what the UI shows meanwhile. |
| Flash-attention "supported for this model's head dim" | **No** | This is not derivable from GGUF metadata, `/props`, or argv. llama.cpp degrades silently; the only observable is a post-hoc server-log warning. As specified ("whether the GPU backend supports flash attention for this model's head dim"), this signal is **aspirational** — the ADD "capability badge … driven by the GGUF probe" over-promises for the flash-attn cell. Gate it on backend version + log sniffing, or show "auto" honestly. |
| Real context (`n_ctx_train` → ceiling, `/props` read-back) | Yes | V1 already does both halves (`model_manager.py:694-704`, `:1143-1147` per spec). The missing piece is UX (the requested value is a ceiling), not the signal. |
| RoPE per-architecture support | No | Not machine-readable from GGUF. The spec's own conclusion (should not be a UI knob at all) makes the signal moot — correct outcome, wrong framing as a "signal needed". |
| Sampler existence (tfs_z etc.) | Yes, but not at runtime | This is a property of the **bundled build**, provable at build/packaging time (the DLL string-search the spec cites is exactly that). It belongs in a build-time manifest flag, not a GGUF probe. |
| GBNF availability (`/props`) | Yes | `/props` exposes default generation settings; the "Pull Model Default" button already reads it (`settings.py:1116-1140` per spec). The per-profile consumer question stays UNVERIFIED (03 §6.1) — if the per-profile path has no consumer, that row is a dead-control finding, not a gating gap. |
| `thinking` (`reasoning_capable`) | Yes but moot | The signal exists and is surfaced (`settings_pages.py:183-190` per spec), but the key is deleted with server-side suppression (`--reasoning off --reasoning-budget 0`) — there is nothing left to gate. Keep the row only as documentation. |
| GPU-fit for `gpu_layers` | Partially | Post-hoc VRAM estimate is obtainable; a true pre-load gate is not, and the spec honestly routes this to V2 auto-tune (D44) — which is **unspecified anywhere I could find** (see §6). |

Net: the only genuinely unobtainable signal in §3 is flash-attention head-dim support,
and the ADD badge over-claims it. Everything else is obtainable via probes that already
exist in V1 or build-time facts.

---

## 4. Eval harness (specs/08-eval-harness.md) — rubric audit

### Bookkeeping defect
§4's preamble says "Thirteen measured criteria in five families", then defines
**C1–C17**. Either the preamble is stale or two criteria are phantom. Given the
assignment's "17 criteria", the preamble is wrong.

### Arbitrary thresholds (no derivation given)
Round numbers with no stated basis, per §4.1: **C1** strong ≥0.75 / fail ≤0.05;
**C2** ≥0.90; **C3** churn ≤0.05, R2 ≥0.80; **C4** ≤0.02 (p1) / ≤0.05; **C5** ≥0.90;
**C7** ≥0.99; **C11** ≥0.90/≥0.97; **C15** ≥0.95; **C16** ≥0.90; **C17** κ ≥0.60.
None carries a derivation, a V1 baseline, or a power statement — with one class of
exceptions: C8 = **1.000**, C9 = **0 too_short**, C10 = **0 leaks**, C14 = **0
exceptions** are hard invariants and need no derivation (correct as specified), and
C12's `p14` p95 is honestly flagged `[DECIDE — set from first full run]`.
The mechanism to fix this already exists in the doc (`baselines/calibration.json`
holds `[DECIDE]` thresholds) — but then §4.1 should not ship hard numbers for the
other thirteen; mark them `initial` and calibrate them the same way, or the first
failing run will be argued about instead of measured.
**C12's short-strata absolute seconds (p50 ≤ 2.0 s, p95 ≤ 5.0 s)** are the worst
offenders: no hardware is pinned (the example report shows an RTX 3060 Laptop 6 GB —
the doc's own throughput anchor is 136 w/s on "the project's own hardware",
`docs/decisions.md:168`), no load-vs-generate decomposition is given, and p50 ≤ 2 s
conflates server round-trip, model load state, and chunk size. Same [DECIDE] treatment
as p14, or measure-relative (× the model's own measured ceiling, which the p14 row
already defines — extend that mechanism to short strata).

### Noisy or unfalsifiable criteria
- **C6 (semantic fidelity, judge, ≥0.97 same-or-better).** A 12B pairwise judge does
  not agree with itself at 0.97; the doc's own §5.4 position-bias machinery exists
  precisely because the judge is noisy. A threshold this tight on a noisy instrument
  converts C6 into a constant FAIL and then a recalibration fight. Also: the judge is
  a Gemma-family model grading Gemma-family candidates (same-family bias is
  unaddressed — at minimum record judge family in `run_id` metadata and re-run C6
  once with a second family before trusting it). Report-only for v1, or lower to a
  calibrated value.
- **C13 (stability, 5 repeats, 0.95/1.00/0.97) is tautological or noise under the
  locked deterministic set.** With `temperature 0.0 / top_k 1` (P9, verified
  `stet/constants.py:257-260` defaults) repeats differ only via server-side
  nondeterminism (batching, cache, `seed: -1`). The doc even lists "should `seed`
  leave -1" as an open item — C13 cannot be a gate until that question is settled,
  and if seed is pinned it measures llama.cpp, not the model. Fold into C12 or keep
  as diagnostics.
- **C17 (human κ ≥ 0.60 on 30 samples).** A κ estimate on 30 items has a confidence
  interval wider than the threshold band; nobody will sustain a human rating sheet,
  and 0.60 is itself arbitrary. Make it a one-time calibration of the judge
  (measure judge-vs-human once, report, drop from the standing gate).
- **Per-stratum gates at n=20 are noise.** §7.5's own example shows
  `p12_homophone 0.83 vs ≥0.90 FAIL` with n=20 — the binomial 95% CI on 20 trials
  spans roughly 0.66–0.94, so that "FAIL" is a coin flip. §6.5's power analysis is
  computed for discordance counts in A/B (correctly) but never applied to the
  per-stratum thresholds it licenses. Gate on macro-averages (the doc already
  macro-averages `overall`); report strata with CIs; fail a stratum only on S0-class
  events or when its CI excludes the threshold entirely.
- **C1 "auto ×2 raters"** — two automatic raters for a strong/weak/fail scale whose
  raters are unspecified (regex? heuristics? the same judge?). As written it is
  unfalsifiable. Name the two raters or drop the "×2".

### Corpus design
15 strata × 20 frozen + held-out, `--verify` enforcing ±10% stratum balance, near-
duplicate detection, 8-gram contamination checks, and mining from the user's own
history with redaction + operator confirmation. This is genuinely good.

*Correction (post-write check):* the held-out split **is** specified — 150 samples,
~7-point MDE (08 §3.5). My first pass marked it UNVERIFIED before reaching §3.5;
withdrawn. The residual critique is sharper than the one it replaces: §7.5 gate 4
("direction repeats on held-out") can only confirm effects ≥ ~7 points, so a true
5-point frozen win will "fail to repeat" on held-out **by construction**. Gate 4 must
say "repeats within the held-out MDE" or every small real improvement reads as
overfitting.

One gap:
- **Mining is operator-serialised.** "Have the operator confirm each span" (§3.3) makes
  `p8/p11/p14` refill a manual chore; give a batch-confirm UI or cap mined strata at
  10 samples so a stuck operator cannot stall the corpus.

### What I would cut so it actually gets used
Keep the spine (corpus hygiene, runner/app-client separation, frozen-vs-held-out,
S0 severity classes, the A/B decision rule). Cut or collapse:
1. **C13** → fold into C12/C3 (tautological under determinism).
2. **C17** → one-time judge calibration, not a standing criterion.
3. **C3-churn** → report-only (it duplicates C13's job).
4. **C15** → merge into C7 (both are "structure survived"; one scorer).
5. **All S1 per-stratum thresholds** → macro gate + stratum CIs (above).
6. **C6** → report-only until the judge's self-consistency is measured; the pairwise
   machinery is good, the 0.97 is not.
7. The **tiers** are already right (smoke/core/full) — protect them: nothing longer
   than `smoke` (< 10 min per §8.2's own budget) may be a *requirement* to merge a
   prompt tweak; that is what keeps the harness used.
That lands at ~8 standing criteria (C1, C2, C4, C8, C9, C11, C14, C12) — each with a
derivation or a `[DECIDE]` marker, and every one falsifiable.

One framing note: `eval/` is Python 3.13 in a "Python dies" rewrite (§2.1 states the
trade-off honestly, and the runner drives the app's real entry point rather than
importing internals — correct call). But the plan should say explicitly that the dev
machine keeps a Python 3.13 toolchain after V2 ships; otherwise "pure Rust" reads as a
promise it isn't.

---

## 5. Falsified-claims audit (checked against the V1 tree)

Method: targeted reads/greps of the cited V1 files, prioritising the four claims the
assignment named plus every 07-templates citation I could reach cheaply. This is
**not** exhaustive; unchecked citations are not endorsements.

### 5.1 FALSIFIED — `specs/07-templates.md` line-number citations (4 files)
Verified against the V1 tree (`stet/constants.py` is 427 lines):
| 07 cites | Says | Actual | Error |
|---|---|---|---|
| `stet/constants.py:305` | `"correction_temperature": 0.0,` | line **257**; line 305 is `"chat_mirostat_eta": 0.1,` | off by 48 (cited twice: Sources table and P9) |
| `stet/constants.py:354` | `"hallucination_threshold": 0.45` (Spelling Only, §3.8) | line **364** | off by 10 |
| `stet/constants.py:179` | `"name": "Professional Tone"` | line **178** | off by 1 (lands on the `"prompt": (` line) |
| `stet/constants.py:193` | `"name": "Academic & Scholarly"` | line **191** | off by 2 |
| `stet/constants.py:207` | `"name": "Notes Assistant"` | line **205** | off by 2 |
| `stet/ui/main_window.py:2486` | `"You are a helpful writing assistant. …"` chat system prompt (Sources, P8, A12) | line **2497** (text 2497-2500) | off by 11 |
| `stet/llm/messages.py:99` | `wrapped = f"{CONTENT_BEGIN}\n{content}\n{CONTENT_END}"` | line **106** | off by 7 |
| `tests/test_prompts.py:47` | `def test_prompt_word_count_budget():` … `assert words < 350` | line **43** (assert at 45) | off by 4 |

The quoted anchor texts make these re-findable (README's convention works), so this is
a citation-accuracy defect, not a logic defect. But the pattern is now **eight verified
line-number errors across four files in one spec** (`constants.py` ×5, `main_window.py`,
`messages.py`, `test_prompts.py`), drifting in *both* directions (−48 on
`correction_temperature`, +4 on the test def) — consistent with citations written from
memory or against an earlier revision of the V1 tree. Since the quoted anchors are the
only recovery path once Python is deleted (`rewrite/README.md` §Doc conventions), 07's
Sources block should be re-cited against the tree before anything else depends on it.
This matches the wave-1 pattern the brief describes: off-by-small citations clustered
on adjacent blocks.

Correct (verified): `stet/constants.py` `:161` DEFAULT_TEMPLATES, `:164` Clean Up
Dictation, `:350-352` correction_modes / Spelling Only, `:369` Full Correction,
`:384` Rewrite & Polish, `:403` Custom Patch prompt, `:225` chat_thinking_enabled, and
the block ranges 163-178 / 179-192 / 193-206 / 207-216 / 351-367 / 368-382 / 383-402 /
403-407; `stet/llm/messages.py:29` `_STRENGTH_TO_MODE_INDEX`;
`stet/core/text_utils.py:447` `_is_fewshot_echo`; `stet/llm/model_manager.py:1457`
(`profile_name = "template_transform" …`) and `:2350` (`_is_fewshot_echo(raw,
chunk_text)`); `stet/core/config.py:25` `_OLD_REWRITE_POLISH_TEMPLATE_PROMPT`.

### 5.2 CONFIRMED — `tfs_z` is never sent
`stet/llm/model_manager.py:2186-2226` builds the correction request payload with no
`tfs_z` key; the comment at `:2212-2216` matches the text quoted in 03 §2.2 and
02 §5.1 verbatim ("TFS-Z sampler removed upstream — bundled llama-server parses no
tfs_z key (0 hits in llama-server-impl.dll / llama-common.dll)"). I did not re-run the
DLL string search (out of scope); the payload absence is the load-bearing fact and it
holds. The DROP of `tfs_z`/`chat_tfs_z` is sound.

### 5.3 CONFIRMED — `_get_param` prefix resolution (00-boundary §5)
`stet/llm/model_manager.py:362-369` implements exactly what §5 describes: prefix
`chat_` applied iff `self.model_path_key == "chat_model_path"` **and** the prefixed
key exists in `DEFAULT_CONFIG`, else the base key resolves. Two sharpenings the spec
should absorb:
- The fallback is not "fall back to the unprefixed value when a chat_* key is missing"
  in general — the prefixed key must exist in `DEFAULT_CONFIG` (not merely in the
  user's config) for the prefix path to engage at all. `specs/01:972` states this
  correctly (the `chat_correction_*` case); §5's prose blurs it.
- Consequence the cull relies on and 03 §2.3 gets half-right: because prefix
  engagement depends on `DEFAULT_CONFIG` membership, **removing a base key silently
  changes what the chat manager reads**. The V2 importer must not "drop" keys that
  remain in a Rust `DEFAULT_CONFIG` equivalent without re-checking every `_get_param`
  call site — the 00 §5 warning is correct and load-bearing.

### 5.4 NOT FOUND — the `ChatParametersPage`/`make_scrollable_page` "dead" claim
I searched the entire `rewrite/` tree (specs, hidden included) for
`ChatParametersPage` and `make_scrollable_page`: **no spec contains either name.** In
V1 both are emphatically alive: `make_scrollable_page` is called seven times
(`stet/ui/settings_pages.py:204, 454, 769, 812, 1070, 1369, 1654`), and
`ChatParametersPage` is constructed and added as the Chat Parameters tab
(`stet/ui/settings_pages.py:742, 745`). The closest real claim in the specs is 03 §6
item 3: *"for the default configuration the entire Chat page is dead UI"* — which is
true **only** under the default `chat_use_separate_model=False` (`settings.py:499-507`
disables the tab) and is about the tab, not the classes. Verdict: the claim as phrased
in my brief does not exist in the spec set, and any wave-1 note asserting the classes
themselves are dead is false per the call sites above. If that claim reached the
master plan, kill it.

### 5.5 FALSIFIED (internal) — 03's own tables disagree with each other
- §2.2 lists `typical_p` as Honored; §2.3 DROPs it as "provably inert". Both cannot be
  true (see §2 of this review; payload send verified at `model_manager.py:2211`).
- DROP header count "(15)" vs 18 listed items (§2 of this review).
- 00 §5 "34 of 36 chat_* live" vs 03 §2.1 "30 chat duplicates" vs 00 §5's own 31-pair
  list — three counts, one population (§2 of this review).
- 03 Sources block cites `stet/core/constants.py`; that path does not exist — the file
  is `stet/constants.py` (00 §4 has it right). Cosmetic, but in a doc whose whole
  value is citation fidelity.

### 5.6 Checked and held (no fault found)
- 07 §3.1 Spelling Only quoted data == `stet/constants.py:353-362` byte-for-byte.
- 07's V1-mode-prompt quotes (Full Correction opener `:370`, Custom Patch persona
  `:403`) match V1 text.
- 03's "no three-knob writing-style group" correction: **verified** — grep of `stet/`
  returns zero hits for `writing_style`/`style_preset`; the nearest thing is the
  Write-Like-You builder (07 cites `:1007-1047`, 03 cites `:963-1003 → :1007-1054`;
  both bracket the real class — drift, not falsification).
- 03 §5 dead-UI table spot-check: `_insert_style_template` alias and
  `TemplatesPage._create_style_template` region exist around the cited lines
  (`:1007`), consistent. Other rows UNVERIFIED (not in my budget).

### 5.7 Explicitly UNVERIFIED (could not check within budget)
- 03 §5's remaining dead-UI rows (`vocabulary.py`, `_accept_if_ready`,
  `_mode_reset_btns`, `_custom_previews`, OSD info state, `_chat_combo`).
- 07 citations into `stet/llm/messages.py:68/:71`, `stet/core/text_utils.py`
  (:1471/:1585/:1605/:1619/:1641), `stet/ui/main_window.py:1299/:1831/:1912`,
  `stet/core/config.py:232/:257-266/:267-288`, and the `docs/*` anchors. (The
  previously-unverified `messages.py:29`, `text_utils.py:447`,
  `model_manager.py:1457/:2350`, `config.py:25`, `test_prompts.py` def are now checked
  — see §5.1.)
- 08 §3.4 golden/anchor schema details and §5.1 judge configuration specifics beyond
  the summary (held-out size now verified: 150 — see §4).
- The bundled-llama.cpp DLL claim behind tfs_z (I verified the payload omission, not
  the DLL string search).

---

## 6. Ranked product gaps — what the user notices in week one

1. **The first-hotkey capture bug is the product.** Spec 06 owns the intermittent
   "no text selected" on first press. Until its root cause is fixed in the Rust capture
   path, V2 is the same daily failure in a faster shell. The master plan must sequence
   06's fix before any prompt/template work is user-visible, and name its regression
   test in the eval smoke tier.
2. **No user-visible failure path after the guards are dropped.** D-V2-02 shrinks the
   detector layer to "non-empty, thinking-strip, meta-strip, sentinel survival" — but
   no spec says what the user *sees* when a 1–4B output fails one of those (retry?
   show raw? paste nothing? OSD error?). V1's `CorrectionOutcome` codes survive
   somewhere (`specs/08` §2.4 `app_client` normalises them), but the product surface
   for each outcome is unspecified. Week one, a 1–4B model will produce garbage
   sometimes; a silent no-op with no explanation reads as "the app is broken".
3. **First-run model acquisition has no owner.** V1's downloader (`stet/ui/downloader.py`,
   639 LOC) and welcome flow die with Python; 09 owns the design but no spec owns the
   Rust implementation of download/resume/verify + VRAM auto-tune (D44 is referenced by
   03 §3 but has no spec section I could find). The user's first five minutes are this
   flow.
4. **Updater/packaging gap.** `windows_installer_payload.py` (1,587) and `update.py`
   (549) are marked die-with-Python; I found no V2 spec owning update delivery. A V2
   without a working updater strands every V1 user at migration time.
5. **Config migration semantics under the hardware MERGE.** For `chat_use_separate_
   model=True` users (the only users the Chat page ever served), the merged hardware
   block silently discards their per-model `gpu_layers`/`context_size`. The importer
   must define precedence and surface what it dropped (see §2.3 above).
6. **Chunking has no deadline and no fallback.** D-V2-03 is OPEN pending the benchmark;
   README says "no decision until measured" — correct — but the plan needs a named
   fallback default (V1's 60/250) and a ship-date trigger, or week-one long documents
   inherit whatever the last bench lane happened to favour.
7. **`chat_mode`/panel-template unification (T4) is a correctness item, not polish.**
   `_apply_template → _send_chat` routes templates through a chat system prompt with no
   content framing (`stet/ui/main_window.py:2497-2500`; 07 cites `:2486`, off by 11 —
   see §5.1) — that is the documented "answered my highlighted question" failure
   (`docs/decisions.md:993`).
   It is listed as T4 but should be a P0 in the build order, since it is the one
   prompt-set defect a user can trigger from the main panel on day one.

---

## Addendum — post-write verification round

Verified after the initial write; inline corrections applied above where needed:
1. `patch_chunk_size` **0 references confirmed** (grep of `stet/` returns nothing) —
   the 03 §2.3 / 00 §5 "provably dead, still persisted" claim holds.
2. `writing_style` / `style_preset` **0 hits confirmed** — 03's correction-of-assumption
   stands (folded into §5.6).
3. 08 §3.5 **held-out n=150, ~7-point MDE** — was UNVERIFIED in §4, now corrected there;
   the sharper gate-4 critique (7-point floor) added.
4. Three more 07 citation errors verified (`main_window.py:2486`→2497,
   `messages.py:99`→106, `test_prompts.py:47`→43): 07's verified-error tally is now
   **8 across 4 files** (§5.1 table extended).
5. Base sampling defaults `stet/constants.py:250-253` are `temperature 0.0, top_k 1,
   top_p 0.95, min_p 0.0` — identical to the `correction_*` defaults at `:257-260`,
   and the correction payload reads those keys (`model_manager.py:2194-2208`). 03's
   "hidden keys … pure shadowing" DROP rationale is **confirmed**, as is 07 P9's
   determinism anchor.
6. The chat-path payload also omits `tfs_z` (`model_manager.py:2445-2449`, same b10639
   note) — §5.2 now covers both request paths.
7. TFS tooltip ranges: model page actual 581-588 (03's `:577-588` fine); chat page
   actual 1500-1505 vs 03's `:1490-1503` (start off ~10) and 00's `:1496-1505`
   (nearly exact).
8. Self-audit: my own §6 item 7 first cited `main_window.py:2486-2490` from 07 without
   checking; corrected to 2497-2500 above. Check the reviewers too.