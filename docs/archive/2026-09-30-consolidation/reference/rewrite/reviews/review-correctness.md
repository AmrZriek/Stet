# Review — Correctness & Ship Risk (Stet V2 rewrite)

Status: **COMPLETE** (section §6-§8 appended after the first pass)
Reviewer: ReviewCorrectness (replacement for the Gemini 3.8 slot that died on a 429)
Role: the engineer who has to make this work. Not a style review.

## Method and evidence base

Read: `rewrite/README.md`, `rewrite/DECISIONS.md`, spec 01 (§1.2, §1.3, §1.5, §1.6, §2.6, §5, §5.1,
§6, §7, §8, §9, §10, UNVERIFIED), spec 02 (§1.3, §2.1-§2.2, §5, §5.2, §7, verdict tables), spec 04
(§1-§6 in full), spec 05 (§1.3, §1.5, §2.5-§2.6, §4, §7, §8), spec 06 (in full), spec 08 (§2.1,
§2.4, §4, §7), spec 03 (§2.1-§2.3), spec 00 (§1-§3), spec 07 (§6), spec 09 (§5, §7),
`bench/chunking/HARNESS.md` + `run_bench.py` + `results.jsonl`.

Re-verified against V1/V1-Rust source (not trusting the specs):

- `stet/core/app.py:1786-1818` — `_restore_capture_focus()` then `_foreground_is_self()` abort, then
  `capture_compound_identity()`. H1's ordering claim is **confirmed**.
- `stet/core/app.py:1825-1854` — the daemon branch logs and `return captured` on an empty `res["text"]`;
  nothing below it can run. H3 is **confirmed verbatim**.
- `crates/stet-core/src/capture_agent.rs:220-303, 486-524` — the modifier waits and `send_chord`'s
  TOCTOU guard. Three findings below are falsifications of spec 06's own counts.
- `rewrite/bench/chunking/results.jsonl` — **0 bytes**. `log_*.txt` (3 files) each end `no results`.

Line counts cited are as of this review.

---

## 0. Verdict

The audit work is genuinely good — better than most rewrites get. `04-rust-inventory.md`'s dead-code
finding (9 of 32 `stet-core` modules with zero call sites carrying 61 tests, §1.1) and spec 06's
`Ok("")` collapse (five causes → one byte-identical result) are correct, specific, and would have been
missed by a shallower pass.

**But the spec set is not yet a build order, and three of the seven target areas are not implementable
as written.** The blockers are not "this could be better"; they are:

1. **The UI has no crate, no toolkit, and no estimate.** §1.1.
2. **Spec 02 and spec 04 mandate opposite owners for global hotkeys**, and spec 04 explicitly delegated
   that decision to spec 02. §6-C1.
3. **Spec 01 drops the only fallback the acceptance ladder has**, four times over, without naming a
   replacement. §7-M1.

Plus: the chunking gate cannot be satisfied (§3), the capture design fixes H1 but leaves H2 live and
misstates its own arithmetic (§4), and the bridge deletion silently deletes the *only* security
boundary while creating a new one with no ACL (§5).

Score by area, using this reviewer's confidence that the area can be built from these docs alone:

| Area | Verdict | Confidence |
|---|---|---|
| LLM layer (prompts / masking / extraction) | AGREE with approach, DISAGREE it is complete | 0.6 |
| Guard drop (D-V2-02) | AGREE with the decision, DISAGREE with the residual-risk argument | 0.5 |
| Chunking deferral (D-V2-03) | DISAGREE — deferral is correct in principle but the gate is unobtainable | 0.2 |
| Capture design (spec 06) | PARTIAL — H1 eliminated, H2 not | 0.7 |
| Bridge deletion (spec 04 §2-§3) | AGREE on the win, DISAGREE on the costs it does not price | 0.8 |
| Rust crate graph (spec 04 §3.2) | DISAGREE — two high-value modules have no home | 0.5 |
| Cross-spec consistency | DISAGREE — 9 material contradictions | 0.9 |

---

## 1. Per-crate feasibility against `04-rust-inventory.md` §3.2

The proposed graph is 10 crates: `stet-error`, `stet-config`, `stet-llm`, `stet-history`, `stet-core`,
`stet-orchestrator`, `stet-server`, `stet-os-win32`, `stet-uia-broker`, `stet-host`.

| Crate | Scope as written | Feasibility | Where the estimate is optimistic |
|---|---|---|---|
| `stet-error` | 21→14 variants + `prompt_summary` | **Realistic** | None. This is the best-specified crate in the set; `frame.rs:16-59` is a real source. |
| `stet-config` | versioned schema + V1 importer | **Underestimated** | §3.4 gives it two methods. Spec 02 §5 is a 94-key table with a 31-pair chat-shadow family, a drift-threshold resetter, a legacy scalar migration, and a shallow-merge contract. That is a 2-3 week module, not a leaf. It is also the **user-compatibility contract** (spec 00 §6.4): getting it wrong corrupts the config of every existing user. No owner is named for the V1 fixture. |
| `stet-llm` | masking, prompts, extraction, context math, **GGUF parse** | **Realistic in kind, wrong in placement** | `stet-llm` is "pure, no I/O" (§3.2) but GGUF parsing is file I/O; spec 05 §7.3 budgets a separate `stet-gguf` crate with ~20 tests and fixture files. Two specs, two answers. See §6-C7. |
| `stet-history` | JSONL store, undo tokens | **Realistic** | Undo is under-specified relative to risk: spec 04 §6-R6 says `undo_text` currently returns fake success, and spec 05 §2 porting `test_history.py` (20 tests) is the real spec. Fine — but nothing states what undo means when the *target application* has changed the text since. `verify.rs`'s line-ending-folded fingerprint (§1.1) is the mechanism and is never wired to history. |
| `stet-core` | "pure decisions only" | **Over-scoped as a grab-bag, and the highest-value module is missing** | §3.4 lists 14 modules. It does **not** list `capture_agent` — 1,121 LOC, called "the highest-value 1,121 lines in the workspace" (§1.1) and marked KEEP-EXTEND — nor `hotkey_host` (612). Both are Win32-threaded. §3.4's rule "`stet-core` never depends on `stet-os-win32`" makes their placement impossible, and §3.4's `stet-os-win32` rule "no deps, no logic" makes the alternative impossible too. **The single most valuable module in the repo has no assigned home in the V2 graph.** See §7-M2. |
| `stet-orchestrator` | THE pipeline, chunking, truncation recovery | **Realistic** | It inherits the unresolved acceptance-ladder fallback (§7-M1) and the open chunking policy. Its `correct(req)` surface is clean. |
| `stet-server` | spawn + argv + `/health` + `/props` + SSE + retry | **Realistic** | Rests on `launcher.rs`'s job-object code, which §1.2 marks DEAD *and* says "`crates/Cargo.toml:3` declares no launcher binary". Code with no caller and no build target is not "KEEP-EXTEND (repurposed)" — it is unvalidated code that has never been run. Nobody has ever executed `CreateProcessW` + `AssignProcessToJobObject` on this path. |
| `stet-os-win32` | raw externs, repr(C), linkprobe | **Realistic but load-bearing beyond its remit** | "no logic" is contradicted by the hook: a `WH_KEYBOARD_LL` callback needs modifier state and self-tagging, and spec 04 §6-R8 wants it to be the *primary* input source. Also R10: this crate must own OLE clipboard formats, which is logic. |
| `stet-uia-broker` | out-of-process COM sidecar | **Realistic in scope, unrealistic in premise** | The sidecar must go from "one stdin line, one stdout line, exit" (§1.3, `main.rs` 17 LOC, 0 tests) to a persistent STA-threaded request loop with a caller-enforced 250 ms deadline. R1 admits the deadline is currently enforced nowhere. Estimable, but it is new code, not KEEP-EXTEND of 415 LOC. |
| `stet-host` | "the only binary": pump + hotkey + capture/paste + **tray + UI shell** + updater + orchestrator call | **Wildly underestimated — this is the schedule** | Count what is inside one crate here: spec 03 enumerates 10 windows; spec 09 §7 mandates frameless chrome with custom `WM_NCHITTEST`, native tray, a mandatory redline diff with per-change context menus, and a monospace type system. V1 shipped that in ~9,000 LOC of PyQt (`main_window.py` 2,931 + `settings_pages.py` 1,682 + `settings.py` 1,198 + `welcome_window.py` 1,506 + `history_window` + `osd` + `downloader` + `tray`). Spec 04 gives it one line of box-drawing. |

**Top 3 things most likely to blow the schedule, ranked:**

1. **The UI.** Not because it is hard in principle, but because no spec chose a toolkit — `grep` over
   all of `rewrite/` for `egui|eframe|iced|winit|tauri|wry|Slint|Direct2D|DirectWrite` returns zero
   hits. Spec 05 §7.1 line 723-725 explicitly refuses to specify tests for it ("If V2 hand-rolls window
   hit-testing or DPI handling it earns new tests"), and spec 04 §3.2 hangs it off `stet-host` with no
   sub-crate. This is the largest single body of work in the rewrite and it is currently *unowned,
   unestimated, and undesigned at the implementation level*. Every other crate's schedule depends on
   whether `stet-host` means "egui" (fast, but frameless+per-pixel chrome and a diff view is real work)
   or "hand-rolled Win32" (correct, and a multi-month renderer project). Pick one before Wave 3.
2. **The guard layer's undefined rejection path.** §1.5's acceptance ladder names `_dict_prepass(chunk)[0]`
   as the replacement text in four of its ten rungs, and §1.2 step 13/§9 line 1082 drop `_dict_prepass`
   and the 4,391-LOC typo map. The LLM layer cannot be implemented from spec 01 as written. See §7-M1.
3. **Capture.** Spec 04 §6-R4 says the wiring pass is P0 and it is right; but the docs also reveal that
   the fix requires (a) holding "no window on the capture path" while a new, largely unspecified UI shell
   wants to paint on the hotkey tick, and (b) moving UIA out of process with a caller-enforced deadline
   and a circuit breaker, when today there is no out-of-process path at all. Three specs disagree about
   (a). See §4 and §6-C2.

---

## 2. The guard drop — is the residual-risk argument honest?

D-V2-02 is user-locked. I am not arguing it is wrong. I am grading the safety net the specs claim to
leave behind.

**What the specs get right.** §5.1's ranked residual list is unusually honest for a spec set: item 6
states outright "Nothing in these docs proves the drops are safe; they are user-locked." Item 5 correctly
identifies the real motivation (the ratio gate silently reverted whole units with no user warning) and
proposes the right remedy (surface `CorrectionOutcome` in the result). That is a better residual-risk
section than most shipped designs carry.

**Where it is hand-wavy.** Three places.

**(a) The residual-risk bands are not gone, they are relabelled.** The question was whether the drop
removes the ratio windows or renames them. **Relabelled.** Guard #6 (`_hallucination_ratio`,
character-level `SequenceMatcher`) is dropped; guard #8 (`_post_splice_sanity`, word-count ratio
`[min_word_ratio, max_word_ratio]`) is **KEEP**, and §1.5 step 8 rejects the unit on failure. §5's own
row for #8 says it "over-fires on legit long rewrites" — the *same false-positive pathology* cited as
one of the reasons #6 was droppable. And the two guards were not equivalent: R6(§5) records that for
`rewrite` task types the raw ratio gate was *already* disabled, so #8 was the only ratio gate rewrite
modes ever had. So the post-drop state is: **a string-divergence detector with the same FP class is
retained and is now the sole divergence backstop, described in one row as a "real safety net" and in
another as known to over-fire.** Pick a story.

What that means numerically, from §2.6's own table: `full_correction` `[0.70, 1.35]` admits replacing
**30 % of the words** with invented content; `rewrite_polish` `[0.45, 1.75]` admits **55 %**;
`template_transform` `[0.30, 2.50]` admits the output being **2.5× the length** of the input. §5.1 item 1
states the first two correctly. It does not state the third, and the third is the one a "summarise this"
template will hit.

**(b) The concrete failure that reaches the user is named in spec 05, not spec 01.** Spec 01 §5.1 lists
five abstractions ("a fluent fabrication inside the word-ratio band"). Spec 05 §1.3 line 154 is concrete:
6 of 8 tests in `test_chunking_sentence_order.py` are DROPped because they test the dropped hunk guard,
and spec 05 quotes the invariant they defend — *"A 1-word typo expanding into a long invented clause is
reverted."* Under the drop, that clause is **not** reverted, and it passes every surviving guard:
it is not empty, not a refusal, not a no-change declaration, not a tool call, not corrupt, and a
one-clause insertion stays inside `[0.70, 1.35]`. **That is the failure that reaches the user**, it is
already documented in this repo as observed, and it is the single strongest argument that the drops need
the §5.1-item-5 user-facing signal *and* an eval gate before shipping, not after. Likelihood on
`full_correction` over a long document: moderate for tiny models, and **not measured anywhere in this
spec set** — `bench/chunking/` measures chunking, and spec 08's C-criteria (`score.py`) are not yet built.

**(c) `_post_splice_sanity`'s per-mode constants disagree between the two paths, and the plan keeps both.**
Spec 01 §6.3 defect #9: the stream path calls `_post_splice_sanity` with hardcoded `0.5 / 2.0` while the
patch path uses the per-profile values. §5.1 lists this under "known defects" and §9 does not schedule a
fix. If the surviving divergence guard is now load-bearing, shipping it with two different thresholds for
the same strength is a defect the drop promotes from cosmetic to material.

**Verdict on §5.1:** the honesty is above average, the *quantification* is not done (no measured
fabrication rate, no eval criterion ID, no gate), and the claim to leave "masking + sentinel survival"
is accurate only if you accept the word-ratio guard as part of masking's family — which the spec's own
rows argue against. **I would not ship the drops** until spec 08's C-criteria include a
"fabrication-undetectable" case and it has a number.

---

## 3. Chunking — is deferring correct?

**Is deferring correct? Yes in principle — and the repo evidence already settles two of the four arms,
so it is not purely open.** But the gate as specified is currently **unobtainable**, which is the more
urgent finding.

### 3.1 The gate cannot be satisfied

- `rewrite/bench/chunking/results.jsonl` is **empty (0 bytes)**. All three lane logs
  (`log_Qwen3.8-2B-Q8_0-first.txt`, `log_gemma-4-E2B-…`, `log_granite-4.2-3b-…`) end with `no results`.
- `run_bench.py:33-48` imports the V1 implementation it is benchmarking — `stet.core.text_utils`,
  `stet.llm.messages`, `stet.llm.model_manager`, `stet.constants`. Under D-V2-01/gR2 the entire `stet/`
  package is deleted. **After cutover the benchmark that gates the chunking decision cannot be run at
  all**, and its measurements are not reproducible in the way `HARNESS.md` claims ("Uses the REAL V1
  prompt/masking/chunking code").
- Independent confirmation that this is a live conflict: spec 08 §2.1 hard rule 1 says `eval/` **MUST NOT
  import `stet/`**, "a scorer that imports `stet.core.text_utils` is undeletable." `bench/chunking/run_bench.py`
  imports exactly that. Two specs, opposite constraints, same activity.

**Consequence for the plan:** D-V2-03 says "OPEN — gated on `bench/chunking/RESULTS.md`" and README's
status board has Wave 1 "dispatched". `RESULTS.md` exists nowhere in the tree. So the plan's own single
biggest performance decision is gated on an artifact that does not exist, produced by a harness that will
be undeletable-or-unrunnable. **This must be fixed before `PLAN-V2.md` is written**, by porting the
chunker into Rust first and benchmarking *that* (`stet-llm` owns the splitter; §4 calls chunking "Rust has
no splitter at all today"). The recommended sequencing is: build `stet-llm`'s chunker + masking + prompt
assembly as pure functions with the §5.3-§5.5 invariants, point the bench at a thin Rust binary, then
decide. Deferring the *decision* is right; deferring the *tooling* is what breaks.

### 3.2 What the repo already settles

Two of the four candidate arms in §6.3 are not open questions:

- **Arm (c) "whole-document-as-one-request" is dead for anything long.** D-V2-03's own context records the
  2026-09-13 observation: single-pass streaming truncated at `finish=stop` after ~600 output tokens with
  no error. `HARNESS.md` repeats it as "silent data loss". §1.2 step 2's `est_tokens = len(T.split())*4//3 + 64`
  then forces `ensure_context_for_tokens` to unload/reload — a 3,000-word selection reloads the model. Arm (c)
  can only survive as "≤ N words where N is the measured slot budget", which is not what the arm says.
- **Arm (d) "3-sentence sliding windows with overlap" must clear a bar no one has measured:** `_post_splice_sanity`
  is applied per-span and per-unit but there is **no dedup across overlapping chunk boundaries** anywhere in
  §1 or in §5's guard inventory. Spec 05 §4.3 line 564 already records the observed class
  (`scripts/debug_chunk_loss.py`: "H1 dedup fires on verbatim text, H2 false-positive dedup"). Overlap +
  `_remove_introduced_duplicate_sentences` (§5 #16, "KEEP (SIMPLIFY)") is a duplication-generator unless the
  overlap is resolved before post-fixes run. Arm (d) should be dropped from the candidate set, or the plan
  must add an explicit overlap-reconciliation stage with its own invariant.

### 3.3 What each candidate must demonstrate to be safe

| Policy | Must demonstrate | Failure signature of the WRONG choice, in production |
|---|---|---|
| **Single-pass** | `max_tokens` covers the whole document at the measured slot budget with `finish_reason == stop`; output word ratio inside the profile band; latency constant in document length | **Silent truncation.** User sees a correctly-corrected first ~600 words and the untouched remainder, with no error and no OSD. Indistinguishable from success. This is D-V2-03's observed failure. Worst choosable policy. |
| **Sequential chunked** | No cross-boundary grammar defect above threshold; per-chunk sentinel survival holds; latency linear in chunks but bounded by the per-unit timeout; the progress signal is honest (not just `(completed,total)` — §6.3 defect #10) | **Boundary seams.** Agreement/pronoun/tense errors exactly at chunk edges; a sentence split mid-clause by `_split_oversized_fragment` (§6.3 #2) rewritten in isolation into ungrammatical text; latency grows linearly and a 3,000-word doc takes ~50 × per-unit time with a UI that looks hung. |
| **Parallel chunked** | Order-preserving reassembly under cancellation; `parallel` slots sized so per-slot `ctx/parallel` doesn't force the 120-word adaptive cap (§6.3 #8); clipboard/model server not oversubscribed; cancellation mid-fan-out returns the *original* text (§1.6 patch poll loop) not a half-spliced doc | **Splice corruption + cache thrash.** Out-of-order or duplicated units around a cancel; per-slot context collapse triggering the 120-word cap for some arms and not others, so quality silently depends on the `parallel` setting; `cache_prompt: true` (§8.1) invalidated by interleaved slots so TTFT regresses. |

**Additional required evidence the spec does not ask for:** the bench must run the **streaming path's
sampling cell** (§8.2: `min_p 0.05`, not the patch path's `0.0`) for any arm labelled "single-pass
streaming", because that is the path the arm is defending. `HARNESS.md`'s payload uses
`"top_k":1, "min_p":0.0` — the patch cell — for all arms including `single`. As configured, the bench
cannot answer the question it was built for. It also can only answer it on 5 of 8 models (`MODELS` has
three `"SKIP"` placeholders) and on **CPU-only lanes** with `--n-gpu-layers 0`, which `HARNESS.md` itself
flags as non-comparable for latency. Fix the payload cell and the GPU lane before re-running.

---

## 4. Capture defect — does the V2 design eliminate both hypotheses?

**H1: eliminated. H2: NOT eliminated. H3: eliminated by construction.** And spec 06's own arithmetic for
H2 is wrong in a way that matters.

### 4.1 H1 — eliminated, correctly

Spec 06 §7's ordering invariant (target identity recorded before any Stet window exists; no Stet window
shown/mapped/activated/raised on the capture path; a hard `foreground_self` precondition before injection)
is the right fix, and §7's "what must NOT be re-introduced" list is unusually sharp — demoting
`SetForegroundWindow` from repair step to precondition check is exactly right, and the §7 note against
synthetic modifier key-ups is correct V1 discipline already present in Rust
(`capture_agent.rs:509-524`, verified). H3 likewise dies: with one process, `app.py:1854`'s
`return captured` anti-pattern (§7 "Capture completeness") cannot be re-created without deliberately
returning early, and §6's typed-reason taxonomy forbids the collapse. Good.

### 4.2 H2 — the proposed fix removes the duplicate, not the defect

Spec 06 §7 requires "one witness, one wait, one cap" and §9 marks the two chained waits SIMPLIFY. **That
is not sufficient, and it is not even the right diagnosis.** Verified in source:

- `capture_with_env` calls `wait_mods_clear` **twice** (`capture_agent.rs:240` pre-first-attempt, `:279`
  pre-retry), and each `attempt_capture` → `send_chord` → `wait_mods_released` (`:517`) waits again.
  So one press can chain **up to four** 500 ms waits, not two as spec 06 §5-H2 states, and the worst-case
  pre-injection cost is ~2,000 ms, not the "~650 ms" spec 06 line 144 asserts (line truncated in my read;
  the count of waits is the falsifiable part and it is 3 abort points, not 1).
- The surviving predicate is `mods_conflicting_held(terminal)`, which for **non-terminal** includes
  `VK_SHIFT` (`capture_agent.rs:266`). `Shift+F9` fires on **key-down** (spec 06 §2 timeline row 1), so
  Shift is *physically held* at fire time by definition. `MOD_WAIT_TIMEOUT_MS = 500`
  (`capture_agent.rs:62`). **Any user who holds Shift longer than 500 ms gets `modifier_timeout` and an
  empty first press — deterministically, not intermittently.** "One witness, one wait, one cap" keeps this
  exactly as it is: a single 500 ms wait that aborts is still a guaranteed miss for slow Shift releases.

Spec 06's own regression gate shows the authors know this: §8 item 3 sweeps hold durations
50/150/400/600/900 ms and asserts "Any hold that yields an empty result fails the gate." With the §7
design as written, **600 ms and 900 ms cannot pass.** So §7's mechanism and §8's gate are in direct
conflict; the gate is right and the mechanism is incomplete.

The missing requirement, which appears nowhere in spec 06: **the wait must distinguish the hotkey's own
trigger modifier from foreign modifiers.** Shift is Stet's own trigger for `Shift+F9`; it must not be in
the blocking set for that chord, and the chord should be chosen so the held key cannot ride it (plain
`Ctrl+C` while Shift is held is `Ctrl+Shift+C`, which in Chromium opens DevTools — a real, user-visible
hazard if the wait is simply deleted). The correct pair of decisions is: (i) release-wait only on
modifiers that are *not* part of the firing chord, with a cap; (ii) when the trigger modifier is still
held at injection time, prefer the alternate chord (`Ctrl+Insert`, already implemented,
`capture_agent.rs:275-281`) rather than aborting. Spec 06 must state (i) and (ii) or the gate at §8.3 is
unachievable.

Secondary: the two other `Ok("")` collapses spec 06 §6 item 1 lists — `timeout_ms == 0` (`:221-223`) and
the `Missed`/`Aborted` merge in the retry arm — are correctly identified, and the closed taxonomy at §6 is
the right shape. No notes.

### 4.3 The instrumentation that settles H1 vs H2 definitively

Spec 06 §6's `capture_attempt` record is the right instrument and its ordering is right. Three additions
are needed to make it actually decisive:

1. **Emit the full wait chain, not a total.** §6 asks for `t_mod_wait_total` "with the two wait phases
   reported separately". There are up to four phases (pre-attempt-1, in-`send_chord`-1, pre-attempt-2,
   in-`send_chord`-2). Emit a **vector** `mod_waits: [{phase, started_ms, ended_ms, held_modifiers[], outcome}]`
   with `phase ∈ {pre_attempt1, chord1, pre_attempt2, chord2}`. A single total cannot distinguish "one
   500 ms abort" from "four 500 ms aborts" and both H1 and H2 produce a total.
2. **Record the held-modifier set with its own identity** (`is_async_key_down` per VK) at each phase, and
   whether the triggering chord's own modifier is in it. Emit `trigger_mod_held_at_inject: bool`. This is
   what separates H2 from everything else without a human reading timing prose: H2 ⇒
   `reason == modifier_timeout` **and** `trigger_mod_held_at_inject == true` **and** `t_hotkey_wm → t_result`
   ≈ the cap. H1 ⇒ `reason == foreground_self`, or `uia_captured`/`captured` if the race was won.
3. **A/B the *ordering* on the same press, not only across presses.** Spec 06 §8 item 2's fault injector
   (delay the window map 0-250 ms on the first press) is the right experiment for H1 and it is the reason
   §8 exists. Keep it. But it must be paired with the §8 item 3 hold sweep *in the same run*, because H1
   and H2 have different triggers: if delaying the map but holding Shift only 50 ms still reproduces, it
   is H1; if holding Shift 900 ms with the map delayed 0 ms still reproduces, it is H2. Spec 06 §8 lists
   both axes but does not require their cross-product, and the cross-product is the whole experiment.

Finally: the gate in §8 is right to demand a distinct reason per miss, but §6's taxonomy has no variant
for "the trigger modifier was still held" as distinct from "a foreign modifier was held". Split
`modifier_timeout` into `modifier_timeout_foreign` and `modifier_timeout_trigger` — otherwise the fixed
H2 and the unfixed H2 emit the same reason and the gate cannot tell them apart either.

---

## 5. Bridge deletion — what single-process actually loses

The 2,443-LOC deletion itself is right (spec 04 §2's table is accurate; `pipe_policy`, `handshake`,
`session`, `frame`, `pipe.rs` earn DROP, and the `IpcError` taxonomy → `stet-error` is a genuinely good
carry). **AGREE with the deletion. DISAGREE that it is cost-free.** Five things are lost, and only one is
priced.

**(a) Crash isolation — lost, and the mitigation contradicts the build profile.** Spec 04 §3.3's own
fallback ("if crash isolation of COM/`SendInput` ever proves necessary, the split returns") concedes the
loss but does not mitigate it. R2 says "The V2 host must keep a panic boundary *and* remove these" while
citing `crates/Cargo.toml:10` `panic = "abort"` — but **`catch_unwind` cannot catch an abort**. A panic
boundary and `panic="abort"` are mutually exclusive; R2 asks for both. With one process, an abort in the
UI kills global hotkeys, the llama-server job (`JOB_OBJECT_LIMIT_KILL_ON_CLOSE`), and the UIA sidecar
simultaneously, and the user's only recovery is a manual relaunch. In V1 the daemon survived a Python UI
crash and the `RegisterHotKey` ownership stayed alive. **Nothing in the specs adds a host-level supervisor
or a restart path.** The minimal fix is one line — `panic = "unwind"` in the release profile plus a
`catch_unwind` at the pump-thread boundary — but it must be *stated*, because R2 currently states an
impossibility.

**(b) Privilege separation — the specs make the security posture strictly worse, and spec 00 pointed at
the hole spec 04 did not fill.** Spec 00 §3.1's trust note is explicit: "Deleting the pipe deletes an
attack surface, but it also deletes the HMAC handshake that currently guards cross-process commands. In
V2 that boundary is the process boundary itself plus **the UIA broker pipe** — the broker's security
posture must be reviewed in its own right (`04-rust-inventory.md`)." Spec 04 §2 then **deletes the entire
DACL machinery** (`open_current_token`, `build_acl_allow_only`, `init_security_descriptor`,
`apply_restrictive_dacl`, `PIPE_ALL_ACCESS`) as "solved by not having a second process", and
`peer_image_plausible` / `single_client_allowed` with it — while §2 and R1 simultaneously **create a new
persistent pipe to the UIA sidecar** ("Spawn the sidecar with a persistent pipe"). Net: a named pipe that
carries **every captured selection, i.e. whatever the user had highlighted in any application**, with no
DACL, no peer-image check, and no single-client check. A same-session process (or a lower-integrity
process in the same user context) can connect and read it. Spec 04's own row says `security.rs` is
"KEEP (narrow) — `token_user_sid` is still needed", which acknowledges the primitives are still there and
does not wire them to the new pipe. **This is the sharpest unacknowledged regression in the spec set.**
Fix: state the sidecar pipe's ACL (current-user-only, `PIPE_REJECT_REMOTE_CLIENTS`, first-instance-only,
peer-image check) as a requirement in `stet-uia-broker`'s contract, and re-home `pipe_policy`'s predicates
there rather than deleting them.

**(c) Restartability / hotkey survival — lost, unpriced.** The daemon was partly load-bearing for
"hotkeys survive a UI restart" (spec 02 §1.3's dual-owner reconciliation exists precisely because either
host could own `RegisterHotKey`; spec 06 §7 says the host "silently swallows when `!SESSION_LIVE`"). With
one process, every UI relaunch drops the hotkeys for the duration of boot. Spec 06 §7's `hotkeys_armed`
requirement makes the *state* observable, which is good, but the *capability loss* during an
update-restart (spec 02 §8, updater `Popen`s and exits) is not mentioned. Cheap mitigation: `hotkeys_armed`
must be a first-class startup gate before the tray reports the shortcut as live — which §7 already
requires. Acceptable, but it should be stated as an accepted cost rather than left implicit.

**(d) The daemon's real reason was ordering, not trust — and one-process genuinely fixes that.**
`busy.rs:3-4` (quoted in §3.3) is the honest explanation: "The core captures BEFORE the UI sees the event,
so Python `_hotkey_busy` cannot guard interleaving." Moving the orchestrator into the host **deletes that
race class** rather than guarding it, and it also deletes the observable defect in spec 06 §5-H1 (two
process halves racing a window map against a capture). **AGREE, and this is the strongest single argument
for the merge.** One caution: the invariant R-2 ("the pump thread must never block on network I/O") is
the correct guard for the *new* hazard this creates, and serde-based JSON over a pipe was at least a
natural thread boundary. Make R-2 a test, not a comment.

**(e) The UIA 'out-of-process' broker was never out of process — the spec's finding is right and it cuts
both ways.** Spec 04 R1: `README.md:57` claims `stet-uia-broker.exe` gives crash isolation, but
`capture_agent.rs:666-672` calls `handle_broker_request` **in the daemon thread**, `main.rs` (17 LOC) is a
one-shot stdio loop nothing spawns, and grep finds no `Command::new` anywhere in `crates/`. Verified
by inspection of the verdict table. Two consequences the spec draws only one of: (i) the *reason* the
daemon existed as a safety net for a hung target app is defeated today, which is a further argument that
the split's costs were being paid without its benefit — supporting the merge; (ii) **but the fix spec 04
now requires (a real sidecar with a caller-enforced 250 ms deadline and `circuit.rs` feeding it) is new
work in the most timing-critical path in the product**, and it is the one place where the deleted
`line_source`/`codec` shape is being immediately re-created. That is consistent, not contradictory —
just note that the "2,443 LOC removed" headline is partly offset by a new IPC client.

---

## 6. Cross-spec contradictions

Ranked by cost-if-found-late. All are confirmed by reading both sides.

### C1 — Global hotkey ownership: spec 04 says hook-only, spec 02 says `RegisterHotKey` in `stet-core`. **CRITICAL**

- Spec 04 §6-R8: "Pick one owner in V2: **hook** for the trigger + modifier tracking (it carries
  `dwExtraInfo`), `RegisterHotKey` deleted. **State it in `specs/02-core-pipeline.md`'s contract**; the
  two must not coexist."
- Spec 02 §1.3 line 145: "Diff-based registration, the 1409 retry ladder, and the 0.5 s debounce — KEEP in
  `stet-core`." And line 780: the ctypes `RegisterHotKey` ladder "lives in `stet-core`."
- Spec 02 §1.3 line 107-107 also keeps the ownership concept at all ("`hotkeys` is owned by exactly one of
  two hosts") when V2 has one host.
- Spec 05 §2.5 I1 schedules a `stet-win32::hotkey` test for "registration retry on
  `ERROR_HOTKEY_ALREADY_REGISTERED` (1409)" — i.e. it assumes `RegisterHotKey` survives; I2 schedules
  `stet-core::hotkeys` debounce. Both.

R8 explicitly requested a decision in spec 02 and spec 02 decided the opposite. The implementer gets two
mutually exclusive designs for the most safety-critical subsystem, from two specs that reference each
other. **Resolve before any `stet-host` code is written.** Note the interaction with §4.2 above: the
`dwExtraInfo` self-tag argument for the hook is also the only way to satisfy spec 06's requirement that
the *trigger* modifier be distinguishable from a foreign one — another reason R8's answer (hook) is the
right one and spec 02 is wrong.

### C2 — Is the capturing shell allowed to exist before capture returns? **CRITICAL**

- Spec 06 §7 item 2: "**No Stet window may be shown, mapped, activated, or raised on the capture path.**
  The shell is painted only after capture completes or fails. V1's 'instant shell' ... is **DROPPED** in
  its current form: it is the very thing that can steal the foreground mid-capture."
- Spec 02 §2.1 lines 164-166: "_pending_panel_strength = strength … `_show_capturing_shell()` # paints
  empty popup, activate=False, SW_SHOWNOACTIVATE … spawn thread `_hotkey_worker`."
- Spec 02 line 791 (verdict table): "`_show_window`, `_activate_window_to_foreground`, `_prewarm_ui`,
  `_on_capture_ready`, `_show_capturing_shell` | TRANSLATE | **instant-shell UX is the product win**; the
  Qt mechanisms are new code."

Spec 06 bans *showing*, not merely activating; `SW_SHOWNOACTIVATE` still shows. Spec 02 preserves the
pre-capture paint as a product win. The defect being fixed is exactly this, so this contradiction
threatens the fix for the only defect users report. One of the two must yield, and spec 06's elimination
mechanism is the load-bearing one.

### C3 — `_dict_prepass` is dropped and simultaneously cited as the acceptance ladder's rejection text. **HIGH**

- Spec 01 §9 line 1082: "`_dict_prepass` + `stet/core/typos.py` (4 391 LOC) | **DROP**."
- Spec 01 §1.5 steps 2, 3, 4, 5, 6, 8 (lines 224-230 and 233): the replacement on reject is
  `_dict_prepass(chunk)[0]` — six times.
- Spec 01 §1.2 step 13 makes it reachable only for `spelling_only` with no custom prompt, so even in V1 it
  was absent for `full_correction`/`rewrite`.

Remove the guard at step 3 (DROP) and the prepass at step 2/3/4/5/6/8 has no producer, so the ladder is
unimplementable. Also note that dropping the dict prepass *raises* the stakes of the guard drop: the
prepass was the fallback that made a rejected unit still-improved instead of untouched.

### C4 — Hallucination thresholds: dropped as config, kept as a migration test. **HIGH**

- Spec 01 §9 lines 1065-1066: `correction_modes[i].hallucination_threshold` **DROP**; 
  `PROFILES["hallucination_threshold"]` **DROP** (D-V2-02).
- Spec 05 §2.6 G3 line 352: "Threshold hygiene | drifted builtin thresholds (`[0.7, 1.0, 1.0]`) reset to
  `[0.45, 0.75, 0.97]`; a deliberate custom-mode threshold is **not** reset; non-finite/out-of-range reset;
  valid thresholds idempotent across reloads."

Spec 05 schedules a config-migration test for a key that has been deleted. A Rust implementer following
spec 05 builds threshold migration, drift detection and a `[0.45, 0.75, 0.97]` constant table for a knob
V2 does not have. Spec 02 §5.2 line 511 documents the same V1 behaviour without deciding its V2 fate.

### C5 — UI toolkit and the UI crate. **HIGH (blocking, not contradictory)**

Stated together for the top-10: `grep` across `rewrite/` returns **zero** hits for any Rust UI toolkit.
Spec 04 §3.2 hangs "tray + UI shell" off `stet-host` with no sub-crate, no dependency, and no estimate;
spec 03 enumerates 10 windows; spec 09 §7 mandates native tray + frameless custom hit-testing; spec 05 §7.1
declines to test it. Not a contradiction between documents — a hole all of them share. Included here
because it is the same class of late-discovered cost.

### C6 — Where does the chunker live, and can the benchmark run after cutover? **MEDIUM**

- Spec 04 §4 line 283: "**Chunking** | **DECIDE** … `bench/chunking/` owns the verdict. Rust has no
  splitter at all today."
- `bench/chunking/run_bench.py:33-48` imports `stet.core.text_utils._chunk_text_by_sentences`.
- Spec 08 §2.1: "`eval/` MUST NOT import `stet/`."
- `results.jsonl` is empty and `RESULTS.md` does not exist, though README/DECISIONS make the decision
  gated on it.

### C7 — `stet-gguf`: separate crate or part of `stet-llm`? **MEDIUM**

- Spec 04 §3.4: `stet-llm` owns "GGUF parse (pure, no I/O)"; the graph lists 10 crates, no `stet-gguf`.
- Spec 05 §7.1 line 716 and §7.3 line 745: "`stet-gguf` — §2.3 (F1-F8), fixture files checked into
  `crates/*/tests/data/`" and a budget row "`stet-gguf` unit | ~20".
Also spec 04 says GGUF parse is "pure, no I/O" — parsing a file is I/O by definition. Either the crate
exists (then the graph is wrong and the "pure" claim is wrong) or it does not (then spec 05's budget and
fixture plan are wrong).

### C8 — Surviving test suite size: ~300 or ~400? **LOW**

Spec 04 §5 line 310: "**V2 target count: ≈300 Rust tests**". Spec 05 §7.3 line 748: "**~400** vs 1,293
Python test functions". Not load-bearing for correctness, but the two numbers are quoted as the
acceptance bar for the porting work.

### C9 — `stet-win32` vs `stet-os-win32`, and stale module paths in spec 05. **LOW**

Spec 04 §3.1 renames the crate to `stet-os-win32` and restructures `stet-core` to "pure decisions". Spec 05
§2.5/§3 still reference `stet-win32::hotkey`, `stet-win32::capture`, `stet-win32::clipboard`,
`stet-core::dispatch`, and `stet-core::singleton`. `dispatch` and `singleton` are not in §3.4's owned list
for `stet-core` or anywhere else. Spec 05's crate/module names are pre-graph and will not compile.

### C10 — The `_post_splice_sanity` thresholds differ between patch and stream, and both survive. **MEDIUM**

Spec 01 §5 row 8 and §6.3 defect #9: the patch path uses per-profile `min/max_word_ratio`; the stream path
calls the same function with hardcoded `0.5 / 2.0`. §9 does not schedule a fix, and §5.1 promotes this
guard to the primary divergence backstop after the drops. Shipping the promoted guard with two thresholds
for one strength is an unreviewed behavioural difference between two paths the specs otherwise insist must
share one builder (spec 05 §2.6 S6).

---

## 7. Missing and wrong

### M1 — The rejection replacement text has no defined producer. **BLOCKING** (see C3.)

`stet-orchestrator` cannot be implemented from §1.5. Options, in order of preference: (a) define a
`fallback(unit) -> String` as an explicit orchestrator responsibility that returns the unit unchanged, and
make "kept original" surface through `CorrectionOutcome` (§5.1 item 5) — this is the honest option if the
typo map is genuinely dropped; (b) keep a *reduced* deterministic prepass scoped to `spelling_only`, matching
V1's reachability, and cite it as data. Either is fine. Silence is not.

### M2 — `capture_agent` (1,121 LOC) and `hotkey_host` (612 LOC) have no home in the crate graph. **BLOCKING**

Spec 04 §3.4's ownership table omits both, while §1.1 calls `capture_agent` "the highest-value 1,121 lines
in the workspace" and marks it KEEP-EXTEND. §3.4's two hard rules ("`stet-core` never depends on
`stet-os-win32`"; "`stet-os-win32` … no deps, no logic") make every placement invalid. The implicit answer
is a three-way split (`stet-core` = orchestration over a `CaptureEnv` trait, which already exists;
`stet-os-win32` = `WinEnv`/`CaptureEnv` impls; `stet-host` = the pump thread), but it must be *stated*,
because it determines what the 1,121 keep-verbatim lines can keep. Add the split to §3.4 and to §1.1's
verdict for both files.

### M3 — `panic = "abort"` cannot coexist with R2's panic boundary. **HIGH** (see §5a.)

Falsifiable against `crates/Cargo.toml:10`. State the profile change.

### M4 — The sidecar pipe has no security requirements. **HIGH** (see §5b.)

Spec 00 §3.1 raises it, spec 04 §2 deletes the means, spec 04 §2/R1 creates the target. Only spec 00 did
its job.

### M5 — The eval harness's app entry point does not exist yet, and its own hard rule forbids the
alternative. **HIGH**

Spec 08 §2.4/§4: `app_client.py` is "The only module importing the app; resolves the correction entry
point, normalises its return into `(text, outcome, units)`, surfaces `CorrectionOutcome` codes." A pure
Rust application exposes no Python entry point. §9.1's answer ("Writing that assertion in Rust would
require a model; writing it in `eval/` would require V1/V2 internals") leaves the boundary undefined in
exactly the place it matters. **What is missing is a CLI surface contract**: a documented, versioned,
headless entry point (`stet-host --correct --strength <s> --stdin`) that returns `(text, outcome)` in a
machine-readable form. No spec defines one, and `app_client.py`, the whole eval harness, and spec 08's
corpus scores all depend on it. This is a one-paragraph addition to spec 02 and it unblocks an entire spec.

### M6 — Spec 05's ported invariants that pin deleted behaviour. **MEDIUM**

Beyond C4: spec 05 §2.6 S4 asserts "`_STRUCTURAL_RULES` present in correction prompts; rewrite modes get
the rewrite variant" — fine. But `test_correction_modes`-derived threshold acceptance and
`test_hallucination_guard`'s threshold tests are marked PORT/DROP correctly (line 140), while spec 05 §1.3
line 154 DROPs six hunk-guard tests whose *safety property* (M1-adjacent: "a 1-word typo expanding into a
long invented clause is reverted") is now unfenced. Spec 05 should say what replaces that fence; per §2 it
belongs in spec 08's rubric as an explicit criterion.

### M7 — Falsified claims against V1 source

| Claim | Spec | Reality (verified) |
|---|---|---|
| "Two chained 500 ms waits exist on one capture" | 06 §5-H2 line 143 | Up to **four** phases: `capture_agent.rs:240`, `:517` (in `send_chord`), `:279`, `:517` again. Three abort points, not one. |
| "The ~650 ms …" pre-injection worst case | 06 §5-H2 line 144 | Cap chain is 4 × 500 ms = **2,000 ms**, plus `CLIPBOARD_INITIAL_GRACE_MS` 50 + up to 40 × 15 ms. The 650 ms figure describes a *single* attempt's poll budget (`:39`), not the wait chain. |
| `looks_like_prose` / `contains_meta_commentary` "UNVERIFIED: no caller found" | 01 §5 rows 1 and 19, §9 lines 1092-1093, §10 | Spec 05 §1.3 line 151 marks 19 tests from `test_text_utils.py` as "Chunking/meta-commentary/no-change detection ports; the conversational-question and `looks_like_prose` heuristics … die" — i.e. spec 05 believes they *are* wired enough to have tests. Two specs, one UNVERIFIED. Resolve before either deletes the functions; note `#19`'s "high false-positive profile" makes deleting it the right answer *if* unreferenced, but the two specs must agree on the premise. |
| `verify.rs` "DEAD — no call site" | 04 §1.1, R4 | Consistent with source, and R4 is right that this makes the wiring pass P0. No dispute; noting it because spec 06 §7 makes the fingerprint a hard precondition (step 2) and nothing in spec 04 assigns the wiring. |
| "`stet-win32` gains the hook" (KEEP-EXTEND) | 04 §3.1 | The hook module is 103 LOC of `install/remove` with two documented **no-op** callbacks (§1.2). "KEEP-EXTEND" understates this as new code. |

### M8 — Two contradictory sampling stories survive into the bench. **MEDIUM** (see §3.3.)

The bench payload uses the patch cell for all arms including `single` streaming, so it cannot answer the
truncation question for the path that truncates.

---

## 8. Ranked top-10 correctness risks

| # | Risk | Why it is the rank it is | Evidence | Minimal fix |
|---|---|---|---|---|
| 1 | **Hotkey ownership contradiction (C1)** | Two mutually exclusive designs for the subsystem that makes the product work; spec 04 asked spec 02 to decide and spec 02 decided the opposite. Every line of `stet-host` depends on it. | 04 §6-R8 vs 02 §1.3 lines 145/780; 05 §2.5 I1/I2 | Hook is the owner (`dwExtraInfo` is also required by §4.2's H2 fix); `RegisterHotKey` deleted; delete the ownership concept from 02; rewrite I1's test target. |
| 2 | **UI unowned/unestimated (C5)** | Largest body of work in the rewrite; zero toolkit decision; one line in the crate graph; explicitly excluded from testing. Blocks schedule estimation for everything. | spec 04 §3.2; spec 03 §1; spec 09 §7; spec 05 §7.1 | Choose the toolkit, add a `stet-ui` (or explicit `stet-host::ui`) with a dependency and an estimate, and give the review panel (redline diff) its own design slice. |
| 3 | **Capturing-shell contradiction (C2)** | Threatens the fix for the only user-reported defect; spec 06's elimination mechanism is voided by spec 02's product preference. | 06 §7.2 vs 02 §2.1 lines 164-166 + line 791 | Spec 06 wins: no window on the capture path; if the latency is unacceptable, pre-warm an off-screen surface and paint it *without* mapping (`WS_EX_NOACTIVATE` + no `ShowWindow`) — but §7.2 as written forbids showing it at all. |
| 4 | **Acceptance ladder's fallback is dropped (C3/M1)** | `stet-orchestrator` cannot be written from spec 01 §1.5. | 01 §1.5 vs §1.2 step 13 + §9 line 1082 | Define the fallback explicitly (recommended: return the unit unchanged + `CorrectionOutcome::UNCHANGED_*`). |
| 5 | **H2 unfixed by the proposed design (C4→§4.2)** | `Shift+F9` + shift held >500 ms is a *deterministic* miss on the first press; the spec's own regression gate at §8.3 requires 600/900 ms holds to pass, and they cannot. | 06 §7 "one witness, one wait" vs §8.3; `capture_agent.rs:62, 266, 240, 279, 517` | Exclude the chord's own trigger modifier from the blocking set; when it is still held, prefer the alternate chord instead of aborting; split the `modifier_timeout` reason. |
| 6 | **Sidecar pipe has no ACL (M4/§5b)** | New named pipe carrying every captured selection, with the DACL/peer checks deleted rather than re-homed. Strictly worse than V1's boundary. | 00 §3.1 trust note; 04 §2 rows for `pipe_policy`/`security`; 04 R1 "persistent pipe" | Re-home the ACL + peer-image + first-instance predicates to the sidecar contract. |
| 7 | **The chunking gate cannot be met (C6/§3.1)** | `results.jsonl` empty; harness imports `stet/`; after cutover the benchmark is unrunnable; the decision blocks chunk size everywhere (01 §6, 07 T5). | `results.jsonl` 0 bytes; 3 logs `no results`; `run_bench.py:33-48`; 08 §2.1 rule 1 | Port the chunker to `stet-llm` first, point the bench at a Rust binary, then run — plus fix the sampling cell and the GPU lane. |
| 8 | **`panic="abort"` vs the panic boundary (M3/§5a)** | One process means an abort kills hotkeys + llama-server + sidecar; R2's stated mitigation is impossible as written. | `crates/Cargo.toml:10`; 04 R2 | `panic = "unwind"` in release + `catch_unwind` at the pump boundary + remove the poison `unwrap`s. |
| 9 | **UIA out-of-process conversion is new code on the timing-critical path (04 R1)** | The 250 ms deadline is enforced nowhere today; `circuit.rs` (dead) must feed it; the target app can hang the caller. The sidecar is 17 LOC + 0 tests. | 04 §1.3, R1; `capture_agent.rs:666-672` | Treat as new work with its own milestone; enforce the deadline in the caller from day one; wire `circuit.rs`. |
| 10 | **Divergence-guard relabelling + dual thresholds (C10/§2)** | The guard promoted to primary backstop after the drops is the same FP class as the one dropped, and has two different thresholds per strength. Unquantified. | 01 §5 rows 6/8, §5.1, §6.3 #9 | One threshold source; add a spec 08 criterion that measures fabrication-undetectable rate before declaring the drops safe. |

---

## 9. Agree / disagree

**AGREE (with evidence):**

- **A1.** The bridge deletion is correct and the instruction-level payoff is real. §2's table is accurate
  to the source, and the `IpcError` → `stet-error` carry is the right call — those variants are the product
  vocabulary.
- **A2.** One process genuinely deletes the capture/UI race rather than guarding it. `busy.rs:3-4` is the
  proof, and it is the best single sentence in the spec set.
- **A3.** Spec 04 §1's dead-code finding is correct and important: 9 of 32 modules with zero call sites
  carrying 61 tests. Wiring them is P0 (R4), and the specs say so.
- **A4.** Spec 06 H1's diagnosis is right, verified at `app.py:1786-1806`, and §7's "what must NOT be
  re-introduced" list is disciplined — demoting `SetForegroundWindow` from repair to precondition is the
  correct instinct.
- **A5.** Spec 06 H3 is confirmed verbatim at `app.py:1844-1854`: an empty daemon reply returns before the
  in-process fallbacks, so V1's documented safety net is unreachable.
- **A6.** The `capture_attempt` reason taxonomy and the "a miss and a legitimate nothing-selected never
  share a reason" invariant are the right instrument, and the "fault injector that must be able to fail on
  V1" rule (§8.2) is the mark of a real regression gate.
- **A7.** `01 §5.1` item 6 is honest about its own limits. Credit where due — most rewrites do not say
  "nothing proves this is safe."
- **A8.** Server-side-only thinking suppression (`--reasoning off --reasoning-budget 0`) is the correct
  implementation of the locked decision, and §2.7's note that `thinking_supported` is scraped and unused is
  a real dead-code find.

**DISAGREE (with the spec's position, and why):**

- **D1.** Spec 01 §5.1's residual-risk argument is not sufficient to declare the drops safe. It is honest
  but unquantified, and the concrete failure class is already documented in this repo (spec 05 §1.3 line 154,
  "a 1-word typo expanding into a long invented clause is reverted" — now not reverted). I would gate the
  drops on a spec 08 criterion, not on the assertion that the user locked them. *Locking a decision does not
  measure its consequence.*
- **D2.** Spec 04 §3.2's graph is not implementable as drawn: two of the highest-value modules have no home
  (M2), `stet-llm` is asked to be pure while owning file parsing (C7), and the single largest body of work
  is a phrase in a box (C5).
- **D3.** Spec 02 §1.3 is wrong on hotkeys. The hook is the correct owner, for the reason spec 04 R8 gives
  and for a second reason R8 did not know: it is the only mechanism that can satisfy spec 06's
  trigger-vs-foreign modifier distinction (C1 + §4.2).
- **D4.** Spec 02 §2.1/§791 is wrong to preserve the instant capturing shell while spec 06 drops it as the
  race's other half (C2). If the product wants instant feedback, that is a UI decision to make *after*
  capture returns, not a window to map before it.
- **D5.** Spec 05 §2.6 G3 schedules a migration test for a key spec 01 deletes (C4). Spec 05's crate and
  module paths are pre-graph (C9).
- **D6.** D-V2-03's deferral is right, but the *tooling* deferral is wrong and the bench as configured
  cannot answer its own question (cell + models + CPU-only) — see §3.1/§3.3.
- **D7.** Spec 07 T5 ("Template `chunk_words=250` stays pending") inherits C6 and therefore inherits the
  unrunnable gate; it should be re-pointed at the Rust chunker.

**UNVERIFIED by this reviewer (do not treat as confirmed):**

- Whether `looks_like_prose` / `contains_meta_commentary` have call sites, since spec 01 and spec 05
  disagree on the premise (M7). Settled by grepping `stet/core/app.py` and `stet/ui/main_window.py` for the
  two symbols.
- Whether `hotkey_host.rs` `mod live` calls `RegisterHotKey` via `ffi_skel::window` or its own `extern`
  (spec 04's own UNVERIFIED register). Changes C1's effort, not its existence.
- The exact wall-clock cost of the four-phase wait chain under a real Shift+F9 press. The *code path* is
  verified; the *timing* is not, and it needs the §4.3 instrumentation to measure rather than argue.
- The GPU-path latency and quality findings of the chunking bench: every lane ran `--n-gpu-layers 0` with
  concurrent lanes, which `HARNESS.md` itself flags as non-representative. Nothing in this review depends
  on those numbers, because there are no numbers.

---

## 10. Second pass — findings added after §6-§9

These came from a targeted sweep of spec 02's clipboard/capture sections and the two UIA caps. Two of
them change the top-10 ranking; the rest are additive.

### C11 — "Masking is always on" is false on the streaming path. **CRITICAL — this is a violation of D-V2-02**

D-V2-02 and README ground rule 3 lock: "Masking / link protection / sentinels: **KEPT** (forced on the
model, **always**)." Spec 01 §1.3's ordered stages, step 2, contradict this:

```
 2  MASK: _INLINE_HAZARD_RE.sub → __STET_PROTECTED_{n}__.   ⚠ user protected_terms NOT applied here
```

The streaming path applies hazard atoms only; `build_user_protection_re` (§3.2, from
`text_utils.py:44-69`) is never applied. And §1.1 states the streaming path is **not** a fallback for
affected users — "(a) **custom system prompt set** — this is *not* a recovery path, it is the only path
for those users." So every user with a custom system prompt gets zero user-term protection, permanently,
by design, and §9 schedules no fix (`build_user_protection_re` is marked **KEEP** at §9 line 1075,
without a path assignment).

Consequence: a user who adds "Stet" or "C++" or a client name to Protected Terms, and also has a custom
system prompt, will see it rewritten. The masking guarantee the whole guard-drop argument rests on
(§5.1's premise: "masking is the one protection that is both cheap and load-bearing") is absent exactly
where the risk is highest — the path with the least guard coverage and the least measurement (Q1 is open,
and §1.6's stream early-outs show it has no per-unit acceptance ladder at all).

**Minimal fix:** state that `build_user_protection_re` is applied on **both** paths, or delete the
streaming path as reachable (Q1's answer). Do not leave a locked "always" that the spec itself marks
"NOT applied here."

### C12 — The UIA text cap disagrees by 2×, and truncation is silent on both sides. **HIGH**

| Side | Cap | Source |
|---|---|---|
| V1 Python | `MAX_TEXT_LENGTH = 50000` | spec 02 §2.3 line 213/215 (`clipboard.py:22`) |
| V1 Rust broker | `MAX_UIA_TEXT_LENGTH = 100_000` | spec 04 §1.3 (`stet-uia-broker/src/lib.rs`) |
| Spec 05 pinned tests | 50,000 | §2.4 W1, §3 I9 ("UIA read requests at most 50,000 chars") |

Spec 04 §3.4 makes the Rust broker the V2 UIA implementation ("KEEP-EXTEND"), and spec 02 §2.3 says
`document_range_match` is hardcoded and must not be ported — but neither spec resolves which cap V2 uses.
Meanwhile spec 02 §2.2 line 215 and §10 confirm the failure mode: truncation is **silent**, "the
`truncated` flag is never surfaced to the user" (`app.py:1886-1887` logs a WARNING only). So a >50k
selection is copied, partially corrected, and pasted back over the *whole* selection — data loss with no
user-visible signal. Spec 02 §9's UNVERIFIED row lists `MAX_TEXT_LENGTH` as **DECIDE**. DECIDE is not an
answer for a silent-data-loss path; pick one cap, surface `truncated` through `CorrectionOutcome`, and
pin it in one place (spec 05 §2.4 W1 currently pins it in two).

### C13 — The clipboard sequence gate is required by spec 02, implemented by orphaned Rust, and has no legal owner under spec 04 §3.4. **HIGH**

Spec 02 §4.2's failure-mode table names two **wrong-text-corrected** bugs, neither of which is an output
guard and neither of which appears anywhere in spec 01's guard inventory:

- line 395: "User copies something during capture (non-terminal) | The capture's `EmptyClipboard` already
  destroyed it. If the user copies *after* the clear, the poll reads **the user's text** as the
  'selection' and corrects it. Nothing detects this: there is no clipboard sequence-number check in the
  Windows capture path (`_clipboard_sequence_number` exists at `clipboard.py:120-127` and is **never
  called**)."
- line 396: "Clipboard locked by a manager/AV | `_safe_copy(\"\")` silently no-ops; the poll then reads the
  **stale previous clipboard** as the selection."

Both are strictly worse than a bad correction: Stet pastes over the user's real selection with the
correction of *someone else's text*. Spec 02's verdict table line 801 correctly orders the fix
("`_clipboard_sequence_number` | KEEP (currently **unused**) | ADD: the missing 'did the clipboard
change' gate"), and `capture_agent.rs`'s Rust already implements exactly this
(`crates/stet-core/src/clipboard.rs`, 84 LOC, LIVE, "ClipboardRestoreGate: restore only when the sequence
still equals our post-write value").

**The defect is placement, not intent.** §3.4 puts the "`clipboard` gate" in `stet-core` and OLE + the
sequence number in `stet-os-win32`, then forbids `stet-core` from depending on `stet-os-win32`. The gate's
*input* is a value only `stet-os-win32` can produce. As written, the gate cannot be built — the one module
the specs agree V2 must add is unbuildable under their own dependency rule. Fix: make the gate a pure
function over `(expected_seq, observed_seq)` in `stet-core` (with the trait method on `CaptureEnv`, which
already exists in `capture_agent`), or move it to `stet-os-win32`. Also note spec 02's related fix —
line 784, "SIMPLIFY away the clipboard clear" — removes the clear that makes the copy observable, so the
sequence gate is not optional alongside it; the two changes must land together or the poll reads the stale
clipboard more often, not less.

### C14 — Model readiness is a third invisible-miss class absent from spec 06's taxonomy. **MEDIUM**

Spec 02 §3.2 line 336: "model readiness is checked **after** capture, so a not-ready model still costs a
full capture cycle and clipboard write," and §2.2/§3.2's silent path can then `_wait_for_model_ready()`
for up to 180 s (`app.py:2087-2092`, spec 02 line 330). So the sequence on a cold start is: hotkey →
capture → **clipboard destroyed and restored** → up to 180 s of nothing → OSD. Spec 06 §6's closed reason
set has no variant for this (it has `not_ready` = "daemon not ready", which is a different condition), and
spec 06 §8's regression gate would treat the empty capture as a pass because the *capture* succeeded.

This is not a capture bug, but it is the same class of defect spec 06 exists to kill: a press that
produces no result and no distinguishable reason. Add `model_not_ready` to the reason taxonomy (or a
pre-flight gate before capture), and check readiness *before* touching the clipboard.

### C15 — The "copy last correction" privacy leak is structurally fixed by the rewrite, but spec 02 still
describes it as a Qt problem. **LOW** (bookkeeping, listed because it will confuse the implementer)

Spec 02 §4.2 line 389: "copy-last-correction | `app.py:1183` | `QApplication.clipboard().setText(text)` —
**Qt path, bypasses the privacy formats entirely** | privacy leak: Win+V history is NOT suppressed." And
line 800: the privacy formats "must also be applied on the Qt copy path." V2 has no Qt and spec 04 §3.4
gives clipboard ownership to exactly one crate, so the leak cannot recur. The instruction should be
restated as "one clipboard write path; the privacy formats are applied inside it," or the implementer will
look for a Qt path that does not exist.

### M9 — `stet-core::clipboard` appears in both §3.4 and §1.1 with different scopes.

§1.1 lists `clipboard.rs` (84 LOC, `ClipboardRestoreGate`) as **KEEP** in `stet-core`. §3.4 lists
"`clipboard` gate" under `stet-core`. The *other* `clipboard.rs` (224 LOC, in `stet-win32`) is separately
KEEP-EXTEND. Two modules named `clipboard.rs` with different owners and different verdicts, plus
spec 04 R10 explicitly flagging that they "disagree on who owns clipboard formats" without resolving it —
the module name must be unique in V2 (§3.4 already renames `stet-win32` → `stet-os-win32`; do the same
here, e.g. `restore_gate` vs `ole_clipboard`).

### M10 — The tool-call asymmetry at §1.4 is a live correctness hole the specs do not schedule.

Spec 01 §4 (line 616, ⚠ note) documents it precisely: the extractor `_extract_text_from_tool_call`
unwraps a tool call **before** ladder step 6's hard reject on `"<|tool_call_start|>" in corrected` runs —
"so an unwrapped tool call never reaches #6 and is accepted, while a *residual* marker does." Marked
"intended." It is also, under the guard drop, a path by which a model's tool-call text becomes the user's
corrected output and is pasted over their selection. With the hunk guard gone (it used to catch
whole-text divergence ≥ threshold in modes ≥2), nothing downstream re-examines it. §9 keeps the extractor
("KEEP (SIMPLIFY) — Needed for agentic finetunes"), so this is a shipping path. Either drop the unwrap or
apply the reject before unwrapping.

### M11 — Spec 04 §2's "Net: 2,443 LOC removed" is not net, and the spec says so one page later.

§2's summary is accurate as a gross figure but §3.3/R1 immediately add back: a real UIA sidecar
(`main.rs` 17 → a persistent protocol loop), a new pipe client, the ACL work (§5b), and the new
`stet-host` pump/supervisor. A `LineSource` trait is re-created in `stet-server` (§2 row for
`codec.rs`). The bridge deletion is still right; the headline number should not be used for schedule
math, and nothing in the spec set gives a replacement LOC estimate for the UI at all.

---

## 11. Revised top-10 (incorporating §10)

Ranking replaces §8's. Changes: **C11** enters at #2 (it voids a locked invariant), **C13** enters at #6,
**C12** enters at #9, **C2** and **C3** each drop one place, **M3** and **M4** merge into one
single-process-safety slot at #7 (both are consequences of the same decision and both are one-line fixes).

| # | Risk | Spec | One-line fix |
|---|---|---|---|
| 1 | Hotkey ownership contradiction | 04 R8 vs 02 §1.3 | Hook owns; delete `RegisterHotKey`; rewrite I1 |
| 2 | **Streaming path skips user protected terms — voids "always on"** | **01 §1.3 step 2 vs D-V2-02** | **Apply `build_user_protection_re` on both paths, or close Q1 by deleting the path** |
| 3 | UI unowned, unestimated, no toolkit | 04 §3.2; 03; 09 §7; 05 §7.1 | Choose toolkit; add `stet-ui`; estimate the diff panel |
| 4 | Capturing shell: spec 06 drops it, spec 02 keeps it | 06 §7.2 vs 02 §2.1/§791 | Spec 06 wins; pre-warm but never map |
| 5 | Acceptance ladder's fallback is dropped | 01 §1.5 vs §9 | Define `fallback(unit)`; surface via `CorrectionOutcome` |
| 6 | **Clipboard sequence gate has no legal owner; two wrong-text-corrected bugs unfenced** | **02 §4.2/§801 + §784 vs 04 §3.4** | **Pure gate in `stet-core` over `CaptureEnv`; land with the clear removal** |
| 7 | Single-process safety: `panic="abort"` vs panic boundary; sidecar pipe with no ACL | 04 R2, §2, R1; 00 §3.1 | `panic="unwind"` + boundary; re-home pipe ACL predicates |
| 8 | H2 unfixed: `Shift+F9` held >500 ms = deterministic miss | 06 §7 vs §8.3; `capture_agent.rs:62,266,240,279,517` | Exclude the chord's own trigger mod; prefer alternate chord |
| 9 | **UIA cap 50k vs 100k; truncation silent** | **02 §2.3/§9 vs 04 §1.3; 05 W1/I9** | **One cap; surface `truncated`** |
| 10 | Chunking gate unrunnable; harness imports `stet/` | `results.jsonl` empty; `run_bench.py:33-48`; 08 §2.1 | Port the chunker to `stet-llm` first |

Dropped from the prior list (still valid, now lower than the above): the divergence-guard relabelling
(§2/C10) — it is a *measurement* gap, and §5.1 item 6 already flags it as unproven; and the
`stet-gguf`/`stet-llm` split (C7), which is a naming decision.

---

## 12. Closing note to the planner

The three findings I would act on before writing `PLAN-V2.md`, in this order:

1. **Fix C11 and C3/M1** — both are *spec-internal contradictions on load-bearing behaviour*. They cost
   a paragraph each to resolve and they block implementation of entire crates.
2. **Force the C1 hotkey decision and the C5 toolkit decision.** Both are "someone must choose", both
   have been deferred by every spec that touched them, and both gate the majority of the remaining work.
3. **Re-scope the chunking gate (C6/§3.1)** from "wait for `RESULTS.md`" to "build the Rust chunker, then
   measure", and fix the bench's sampling cell. Right now the plan's biggest performance decision is
   waiting on a file that does not exist, produced by a harness that the rewrite deletes.

The audit work itself is not the problem. `04 §1`'s dead-code census and `06 §6`'s `Ok("")` collapse are
genuinely good archaeology, and a shallow review would have missed both. The problem is that the specs
are still *analytical documents* in three places where the plan needs *decisions*: the UI, the hotkey
owner, and the guard layer's rejection path. Those three are where a schedule dies.

---

*End of review. §1-§5 are the first-pass findings; §6-§12 were appended afterwards. Cross-references
between the two halves use the C-numbers, which are unique across the whole document.*
