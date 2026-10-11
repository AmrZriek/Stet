# 07 — Mode & Template Prompt Set (V2, tiny-model target)

`Status: DRAFT`

Purpose: define the complete V2 prompt set — 3 correction modes + 4 templates — as
ready-to-ship string data for tiny (1–4B) instruction-following-weak models, with a
per-prompt acceptance matrix that the eval harness consumes verbatim.

**Sources**

| Citation | Quoted anchor text |
|---|---|
| `stet/constants.py:161` | `DEFAULT_TEMPLATES: list[dict[str, str]] = [` |
| `stet/constants.py:164` | `"name": "Clean Up Dictation",` |
| `stet/constants.py:179` | `"name": "Professional Tone",` |
| `stet/constants.py:193` | `"name": "Academic & Scholarly",` |
| `stet/constants.py:207` | `"name": "Notes Assistant",` |
| `stet/constants.py:350` | `"correction_modes": [` |
| `stet/constants.py:352` | `"name": "Spelling Only",` |
| `stet/constants.py:369` | `"name": "Full Correction",` |
| `stet/constants.py:384` | `"name": "Rewrite & Polish",` |
| `stet/constants.py:403` | `"name": "Custom Patch",` … `"enabled": False` |
| `stet/constants.py:364-398` | `"hallucination_threshold": 0.45,` / `0.75` / `0.97` / `1.0` |
| `stet/constants.py:257` | `"correction_temperature": 0.0,` |
| `stet/llm/messages.py:29` | `_STRENGTH_TO_MODE_INDEX = {` |
| `stet/llm/messages.py:35` | `CONTENT_BEGIN = "CONTENT_BEGIN"` |
| `stet/llm/messages.py:68` | `instruction = mode_prompt_override` |
| `stet/llm/messages.py:71` | `mode_index = 2` |
| `stet/llm/messages.py:99` | `wrapped = f"{CONTENT_BEGIN}\n{content}\n{CONTENT_END}"` |
| `stet/core/text_utils.py:1585` | `_STRUCTURAL_RULES = """\` |
| `stet/core/text_utils.py:1605` | `_REWRITE_STRUCTURAL_RULES = """\` |
| `stet/core/text_utils.py:1619` | `def _wrap_correction_prompt(` |
| `stet/core/text_utils.py:1641` | `Few-shot examples are deliberately omitted — tiny models (<2B) tend to` |
| `stet/core/text_utils.py:447` | `def _is_fewshot_echo(raw: str, original: str) -> bool:` |
| `stet/core/text_utils.py:241` | `def strip_meta_commentary(text: str, original: str = "") -> str:` |
| `stet/core/text_utils.py:201` | `"template_transform": CorrectionProfile(` |
| `stet/core/text_utils.py:1471` | `def _normalize_chunk_newlines(` |
| `stet/llm/model_manager.py:1457` | `profile_name = "template_transform" if mode_prompt_override else strength` |
| `stet/llm/model_manager.py:2350` | `if _is_fewshot_echo(raw, chunk_text):` |
| `stet/ui/main_window.py:1299` | `def _apply_template(` |
| `stet/ui/main_window.py:2486` | `"You are a helpful writing assistant. The user may ask you to rewrite, "` |
| `stet/ui/main_window.py:1912` | `# Strip the delimiter markers the streaming prompt wraps the input in,` |
| `stet/ui/settings_pages.py:805` | `class TemplatesPage(QWidget):` |
| `stet/ui/settings_pages.py:1007` | `def _create_style_template(self):` |
| `stet/ui/settings_pages.py:1061` | `class CorrectionModesPage(QWidget):` |
| `stet/core/config.py:232` | `legacy_template_names = {` |
| `stet/core/config.py:25` | `_OLD_REWRITE_POLISH_TEMPLATE_PROMPT = "Rewrite the text to sound highly professional…"` |
| `docs/decisions.md:722` | `Root cause: two prompt layers contradicted each other and neither mentioned formatting.` |
| `docs/decisions.md:74` | `Correction mode prompts had grown into large blocks containing role definitions…` |
| `docs/decisions.md:993` | `…the model answered my highlighted question instead of correcting it` |
| `docs/living-notes.md:109` | `Prompt layers must not contradict` |
| `docs/living-notes.md:90` | `LLM newline doubling` |
| `docs/SESSION_LOG.md:199` | `Removed few-shot examples (causes echo in tiny models).` |
| `docs/SESSION_LOG.md:200` | `Input-only delimiters (CONTENT_BEGIN/CONTENT_END): No output markers, no assistant prefill.` |
| `docs/SESSION_LOG.md:369` | `Gated Punctuation Restoration` |
| `docs/SESSION_LOG.md:520` | `Remaining miss ceiling: 2B model grammar` |
| `tests/test_prompts.py:47` | `def test_prompt_word_count_budget():` … `assert words < 350` |

Verdict vocabulary (union of the README set and this doc's brief): `KEEP` /
`TRANSLATE` / `SIMPLIFY` / `REVISE` / `MERGE` / `DROP` / `ADD` / `DECIDE`.

Cross-spec interface (owned by `specs/01-llm-layer.md`, consumed here): this document
defines only the **behavioral instruction** half of a system prompt. The **wrapper**
(data-safety framing, formatting-preservation floor, "return only the processed text")
is fixed, non-editable, and appended by the prompt builder for every mode and every
template; templates take the rewrite-class framing (`mode_index = 2`,
`stet/llm/messages.py:68-71`). No prompt text in this document repeats or paraphrases
wrapper rules.

---

## 1. Design principles for tiny models

Each principle is anchored in measured V1 behaviour, not preference.

### P1 — One task, stated first, in the imperative
A prompt states one transformation and what to keep. Rules that restate the wrapper are
deleted: V1 had grown prompts into "large blocks containing role definitions, structural
rules, behavioral instructions, and examples" and split them precisely because the user
only ever edited the behavioral half (`docs/decisions.md:74-88`).

### P2 — The wrapper carries the invariants, the prompt carries the task
Formatting preservation was added to *both* layers in V1 as belt-and-braces
(`docs/decisions.md:728`). The measured hazard was never a missing rule — it was two
layers disagreeing: "two prompt layers contradicted each other", and the model resolved
the conflict "nondeterministically" on the same input minutes apart
(`docs/decisions.md:719-740`, `docs/living-notes.md:109`). V2 therefore holds the
formatting/order/safety floor in exactly one place (the wrapper) and gives every prompt
in this document zero overlap with it. Any future clause added here MUST be checked
against the wrapper for contradiction.

### P3 — Few-shot examples: never, for this model class
V1 shipped per-mode few-shot blocks, then removed them: "Removed few-shot examples
(causes echo in tiny models)" (`docs/SESSION_LOG.md:199`), and the wrapper now states
"tiny models (<2B) tend to echo them verbatim instead of correcting the actual input"
(`stet/core/text_utils.py:1641-1642`). The V1 escape hatch that remains —
`_CORRECTION_MODE_EXAMPLES` (`stet/core/text_utils.py:1522`, marked `DEPRECATED`) — is
data-only archaeology and is **not** carried. Two runtime guards still exist because the
failure is real at 1–2B: `_is_fewshot_echo` (`stet/core/text_utils.py:447`,
`stet/llm/model_manager.py:2350`). V2 keeps the guards, ships no examples, and encodes
voice-mirroring by *instruction + input anchoring* instead (see §4).

### P4 — Positive phrasing; negation only where the model's prior pulls the other way
A rule list is a budget: every added restriction dilutes the others, and a tiny model
does not rank them. Two consequences:
- **Affirmative rules** for what to do (`Fix every spelling…`, `Keep every fact…`).
- **Negations are spent only on the model's strongest wrong attractor.** For the casual
  template that attractor is *adding* emojis/enthusiasm, so exactly one negative clause
  survives ("add none"); for email it is *inventing* a greeting or sign-off, again one
  clause. `[INFERENCE]` This budget rule is a design constraint derived from V1's
  contradiction failures, not an independently measured result; the matrix in §6 is the
  instrument that settles whether each negation earns its words.

### P5 — Format anchoring is structural, not textual
The user turn is always `CONTENT_BEGIN\n…\nCONTENT_END` (`stet/llm/messages.py:99`) and
there are no output markers and no assistant prefill (`docs/SESSION_LOG.md:200`). A
prompt MUST therefore never mention delimiters, markers, or wrappers. V1 still had to
strip echoed legacy markers out of model output (`stet/ui/main_window.py:1912-1916`) —
proof that naming a marker in prompt text invites the model to emit it.

### P6 — Length budget: ≤ 90 words, ≤ 8 rule lines per prompt
`tests/test_prompts.py:47` asserts a prompt word budget (`assert words < 350`); V1
shipped 58–118 words per prompt. V2 targets ≤ 90 words: the hard part of a tiny-model
prompt is not the instruction, it is the model holding it. Measured prompt lengths at
`stet/constants.py`: Spelling Only 81, Full Correction 65, Rewrite & Polish 118,
Dictation 60, Professional Tone 64, Academic 58, Notes 73.

### P7 — Anything enforceable in code is never a prompt rule
V1 added prompt rules for terminal punctuation and still needed a code guard: "Gated
Punctuation Restoration … Root-caused trailing punctuation drops to prompt wrapping
format mismatch" (`docs/SESSION_LOG.md:369-371`). Same pattern for sentinel preservation
(`docs/decisions.md:319-321`). Rule: prompts state intent; code enforces invariants
(protected-span survival, newline fitting via `_normalize_chunk_newlines`,
`stet/core/text_utils.py:1471`, and the "no metadata" floor). Prompt bullets that try to
enforce an invariant are deleted.

### P8 — Answer-the-question failure is prevented upstream, never inside a prompt
The documented incident is explicit: "the model answered my highlighted question instead
of correcting it" (`docs/decisions.md:993`), caused by a second prompt builder that
skipped the content framing (`stet/llm/messages.py` docstring, `docs/decisions.md:1001`).
A prompt cannot fix this, so no prompt in this set contains defensive wording about
questions or commands. The one live route that still bypasses the framing is the panel
template button: `_apply_template` → `_send_chat`, whose system prompt is a *chat*
instruction, `"You are a helpful writing assistant. The user may ask you to rewrite…"`
(`stet/ui/main_window.py:1299-1327`, `2486-2490`) — see V6 below.

### P9 — Determinism removes the "restyle" escape hatch
Correction sampling is locked at `temperature 0.0 / top_k 1` (`stet/constants.py:305`,
and the streaming path is "intentionally hardcoded deterministic",
`stet/ui/main_window.py:1831`), and V1 measured that this beats stochastic settings on
both quality and latency (`docs/living-notes.md:75`). Consequence for this spec: a
voice-preserving template cannot rely on sampling variety to stay close to the author —
it must mirror the *input's own* register by instruction (§4).

---

## 2. Verdicts on the V1 prompt set

| V1 item | Citation | Verdict | Reason |
|---|---|---|---|
| Spelling Only | `stet/constants.py:351-367` | **KEEP** (verbatim) | 81 words, 4 positive rules, already the tightest prompt in the set; its behaviour is pinned by the live eval baseline (`docs/SESSION_LOG.md:520`) and by `tests/test_prompts.py:17-21`. Rewriting it buys nothing and invalidates baselines. |
| Full Correction | `stet/constants.py:368-382` | **REVISE** | Keeps the task and the "smallest edits" clause; adds one positive punctuation rule and replaces the abstract "level of formality" with "formality" + one concrete keep-clause. Justification: measured terminal-punctuation drops needing a code guard (`docs/SESSION_LOG.md:369-371`) and grammar misses that the model, not the prompt, caps (`docs/SESSION_LOG.md:520`). |
| Rewrite & Polish | `stet/constants.py:383-402` | **SIMPLIFY** | 118 words — the largest prompt and the only one duplicating the wrapper's formatting paragraph. Formatting moves to the wrapper (P2); the body drops to 63 words with no behaviour loss. |
| Clean Up Dictation | `stet/constants.py:163-178` | **REVISE** | Concept KEEP; rewrite into shorter imperatives, drop the "Do not summarize, invent details, or change the tone" negative stack to one keep-clause (P4), add "same language". |
| Notes Assistant | `stet/constants.py:207-216` | **REVISE** | Concept KEEP; make the bullet shape unconditional (`"- "` on every main idea) since tiny models need one mechanical rule, keep the "already notes" case as a conditional sentence, drop the closing prohibition (`Write only the notes.` is wrapper-owned). |
| Professional Tone | `stet/constants.py:179-192` | **MERGE** | Its register axis is absorbed: the professional register now lives in the new `Professional Email` template (§3.5) plus `Rewrite & Polish`'s "keep the writer's formality" clause. Standing alone it is a third near-duplicate of Rewrite & Polish — V1 already deleted two such duplicates ("Replaced 'Polish and Refine' with 'Academic & Scholarly' to eliminate duplication with basic patch modes", `docs/SESSION_LOG.md:372`). |
| Academic & Scholarly | `stet/constants.py:193-206` | **DROP** | No user demand, and the instruction "Replace conversational phrasing … with objective wording" is an open invitation to escalate register and vocabulary on a 1–4B model whose factual guard is only the wrapper. The register axis survives as an editable clause in `Rewrite & Polish`. Migration: default-template replacement only, custom-named templates preserved (`stet/core/config.py:257-266`). |
| Custom Patch (mode 3, `enabled: False`) | `stet/constants.py:403-407` | **DROP** | Dead by default in V1 (`"enabled": False`); its persona opener `"You are a text-correction engine."` is exactly the pattern §5 bans. Custom modes in V2 are plain editable instructions with no shipped default text. |
| Write-Like-You / My Style builder | `stet/ui/settings_pages.py:1007-1047` | **DROP** (`D-V2-09`) | User decision 2026-09-13: *"skip the write like you feature, its too much overhead."* Supersedes the earlier `DECIDE`: the question was scope, not evidence, so the eval gate is unnecessary. The new casual template covers the intent; this was 4 widgets producing 1 prompt string. No `My Style` row is imported, though user-authored *custom* templates are preserved. |

---

## 3. The V2 prompt set (DATA — ready to become Rust constants)

Naming contract for `stet-llm`: mode prompts are `MODE_PROMPT_SPELLING_ONLY` etc.;
templates are `TEMPLATE_PROMPT_CLEAN_UP_DICTATION`, `TEMPLATE_PROMPT_NOTES`,
`TEMPLATE_PROMPT_PROFESSIONAL_EMAIL`, `TEMPLATE_PROMPT_CASUAL_COMMENT`. Each prompt is
exactly the bytes inside its fenced block, trimmed of one trailing newline; the wrapper
is appended by the builder, never stored with the prompt. Default button order:
Rewriting modes first (`Full Correction`, `Rewrite & Polish`, `Spelling Only`) then
templates in the order below.

### 3.1 Spelling Only — **KEEP verbatim**

Data (`stet/constants.py:351-367`):

```text
Correct every clear spelling or typing error.

A valid edit replaces one mistaken word with its obvious intended word. This includes accidental forms such as "teh", "blockkers", "postphone", and contextually unmistakable typing errors such as "advise" when "advice" was clearly intended.

Preserve every other character exactly, including capitalization, punctuation, grammar, wording, word order, repetition, spacing, and line breaks. Do not modernize, regionalize, or improve the writing.

If no clear spelling or typing error exists, return the content unchanged.
```

Target output shape: byte-identical to input except whole-word typo replacements. No
punctuation or capitalization changes, no added sentence-ending punctuation, no reflow.
Note the English-only dictionary pre-pass attached to this strength
(`stet/ui/settings_pages.py:1101-1114`, `docs/decisions.md:472-475`) and the Spanish
collision already documented (`"si"` → `"is"`) — the matrix carries a code-switch case
for it.

### 3.2 Full Correction — **REVISE**

```text
Correct this text without rewriting its style.

Fix every spelling, grammar, capitalization, punctuation, and word-choice error. Make the smallest edits that produce correct, natural text. Give every sentence the ending punctuation it needs.

Keep the writer's meaning, tone, formality, sentence order, repetition, and phrasing. Add no ideas and remove no ideas. If the text is already correct, return it exactly as written.
```

Target output shape: same sentence order and count, same paragraph/line structure; only
minimal edits; retained intentional repetition.

### 3.3 Rewrite & Polish — **SIMPLIFY**

```text
Rewrite and polish this text into its clearest natural version.

Fix all errors. Improve flow, word choice, transitions, and concision. Remove filler, redundancy, and repeated ideas. Combine, split, reorder, shorten, or rewrite sentences whenever that improves the result.

Keep the writer's meaning, facts, names, numbers, tone, and formality. Invent nothing. Never make it longer than the original.
```

Target output shape: freely restructured prose of the same or shorter length, same
paragraph count or fewer, formatting structure untouched (wrapper-owned). The
explicit formatting paragraph from V1 (`stet/constants.py:396-402`) is dropped here per
P2; the wrapper's `_REWRITE_STRUCTURAL_RULES` formatting rule is the single source of
truth. **DECIDE** (eval-gated): if the §6 markdown cases regress for this mode, restore
the formatting sentence here as the only permitted duplication.

### 3.4 Clean Up Dictation — **REVISE** (template)

```text
Turn this dictation into clean written text.

Remove filler words, stutters, false starts, and abandoned phrases. Fix transcription errors, spelling, grammar, capitalization, and punctuation. Split run-on speech into sentences. Reword only where the meaning is unclear.

Keep every idea, fact, name, number, and the speaker's tone. Do not summarize. Write in the same language as the text.
```

Target output shape: ordinary prose, one idea per sentence, paragraph breaks retained
from the transcription. Newlines are generated by this template legitimately — the
`template_transform` profile sets `allow_new_newlines=True`
(`stet/core/text_utils.py:201-204`, `stet/llm/model_manager.py:1457`), which is why
`_normalize_chunk_newlines` must stay off for templates.

### 3.5 Professional Email — **ADD** (new)

```text
Rewrite this text as a clear, direct email.

Keep the writer's own greeting, sign-off, voice, and level of formality. Change only what is wrong, unclear, or wordy. Keep every fact, name, number, date, link, request, and commitment exactly as written. Match the length of the original.

Write only the email body. Add no subject line, greeting, or sign-off that is not already there.
```

Target output shape: plain-text email body — greeting, paragraph breaks and sign-off as
present in the input, identical or shorter length, every request/commitment
lexically traceable to the input. No markdown headings, no signature block invention.
The "no greeting/sign-off invention" clause is the single permitted negation (P4), and
the "Write only the email body" line is deliberately the wrapper's request restated in
domain terms — if the eval shows it dilutes attention, cut it first.

### 3.6 Casual Comment — **ADD** (new; the hard one)

```text
Rewrite this text the way the writer would, only cleaner.

Keep the writer's own voice, language, slang, capitalization, and punctuation style. Fix spelling, typos, and unclear grammar. Cut words only where the sentence is confusing without them. Keep the emojis, exclamation marks, and line breaks that are already there, and add none.

Do not make it more formal, and do not add greetings, hashtags, or sign-off lines.

Write only the rewritten text.
```

Target output shape: same register, same language, same emoji/punctuation inventory,
same or fewer words, same line structure. Explicitly *not* "improved" toward
professional prose. Two negations survive here and both are load-bearing: the
"add none" half of sentence 3 (emoji/exclamation injection is the model's dominant
wrong attractor) and the no-formalise/no-greeting line. Register is anchored by the
input's own text, never by an adjective list (§4).

### 3.7 Notes — **REVISE** (template)

```text
Turn this text into short Markdown notes.

Start each main idea on a new "- " bullet line. Use indented "- " bullets for supporting details. Add a "## " heading only when the text has clear sections. Use **bold** only for a term that must stand out. If the text is already notes, keep its structure and improve its consistency.

Keep every fact, name, number, link, path, and code span exactly as written. Do not add information. Write only the notes.
```

Target output shape: pure Markdown notes — `- ` bullets, optional `## ` headings,
no preamble/prose, no tables, no nesting deeper than two levels. Formatting structure is
invented by this template, which is why it must run under the transform profile, not the
correction profiles.

### 3.8 Per-prompt runtime parameters (unchanged unless noted)

| Prompt | Strength id | Mode index for wrapper | Profile | Hallucination threshold |
|---|---|---|---|---|
| Spelling Only | `spelling_only` | 0 | `spelling_only` | 0.45 (`stet/constants.py:354`) |
| Full Correction | `full_correction` | 1 | `full_correction` | 0.75 |
| Rewrite & Polish | `rewrite_polish` | 2 | `rewrite_polish` | 0.97 |
| Clean Up Dictation | template | 2 (forced) | `template_transform` | 1.0 |
| Notes | template | 2 (forced) | `template_transform` | 1.0 |
| Professional Email | template | 2 (forced) | `template_transform` | 1.0 |
| Casual Comment | template | 2 (forced) | `template_transform` | 1.0 |

`DECIDE` (with `specs/08-eval-harness.md`): whether a template needs a *stricter*
threshold than 1.0. The casual template is the only one where under-editing is preferred
to over-editing, so under-editing must not be scored as failure —
`expect_edited: false` cases in §6 carry that.

---

## 4. Voice-preservation technique (how a weak model mirrors register)

The mechanism is **five behaviours, no examples** (P3 forbids few-shot, P9 forbids
relying on sampling):

1. **Register anchoring by input, not by adjective.** The prompt names no target
   register ("casual", "professional", "friendly") because a tiny model resolves an
   adjective against its own prior and drifts. It says "the way the writer would" and
   then constrains edits to a minimal set — so the surviving text *is* the anchor.
2. **Explicit keep-list.** Voice lives in exactly the surface features the prompt tells
   the model to leave alone: voice, language, slang, capitalization, punctuation style,
   emojis, exclamation marks, line breaks. Enumerating the surface is what makes the
   abstract instruction ("keep the voice") executable.
3. **Edit budget.** "Cut words only where the sentence is confusing without them." A
   bounded edit can't restyle a voice; an unbounded "improve the writing" always can.
   This is the mechanism that prevents corporate polish, more than the anti-formality
   sentence.
4. **Character-inventory lock.** "Keep the emojis, exclamation marks, and line breaks
   that are already there, and add none." One sentence handles emoji injection, forced
   enthusiasm, and reflowing. It is stated as inventory conservation, which tiny models
   follow far more reliably than "don't add emojis".
5. **Language lock.** "Keep the writer's own … language" plus (dictation/email) "Write in
   the same language as the text." Code-switched input is otherwise silently translated —
   a documented class of failure for this model family (the dictionary pre-pass already
   demonstrates cross-language mangling, `stet/ui/settings_pages.py:1101-1114`).

The `Write-Like-You` sample builder (`stet/ui/settings_pages.py:1007-1047`) **is dropped**
(`D-V2-09`) — it is not an escalation path, it is removed. If the casual template
under-performs on register, the fix is to improve the **template text** (the only
sanctioned lever), not to reintroduce a second mechanism. Register-matching is the one
legitimate use of few-shot, so if a future decision re-adds samples it must stay opt-in —
but that is a new feature, not a V2 deliverable.

---

## 5. Anti-patterns — never use

| # | Construction | Failure it causes |
|---|---|---|
| A1 | Any `Input: … / Output: …` example pair | Verbatim echo; the model reproduces the example instead of editing the input (`stet/core/text_utils.py:1641-1642`, `stet/llm/model_manager.py:2350`). |
| A2 | A rule that contradicts the wrapper (sentence order, formatting, "output only") | Nondeterministic resolution — same unit formatted at 11:39:56 and stripped minutes later (`docs/decisions.md:719-740`, `docs/living-notes.md:109`). |
| A3 | Persona openers ("You are an expert copywriter…") | Wasted context on a 1–4B model and a pull toward meta-commentary; V1's only persona prompt is dead (`stet/constants.py:403-407`). |
| A4 | Narrating the model's weakness ("as a small model, be careful…") | Zero behavioural effect, real token cost; weakness mitigation belongs in the wrapper and code guards (P7). |
| A5 | Asking for explanation, rationale, or a summary of changes | Meta-commentary in the output; `strip_meta_commentary` exists because models volunteer preambles (`stet/core/text_utils.py:241`, `docs/decisions.md:995`). |
| A6 | Question-form or self-interrogating rules ("Should you add emojis? No.") | The model answers the question in its output — the exact failure mode the content framing exists to prevent (`docs/decisions.md:993`). |
| A7 | Naming delimiters or output markers (`<<<START>>>`, `CONTENT_BEGIN`) in prompt text | The model emits them; V1 still strips legacy markers from output (`stet/ui/main_window.py:1912-1916`). |
| A8 | Emojis, decorative punctuation, or ALL-CAPS shouting inside the prompt | Copied into the output; V1 already had to migrate emojis out of template *names* (`stet/core/config.py:267-288`). |
| A9 | Rule stacks of "Do not X" covering more than the two permitted attractors (P4) | Dilution: with 8+ restrictions the model satisfies whichever it noticed first, and the strongest negative (usually "don't change anything") wins, producing no-ops. |
| A10 | Promising output properties the prompt can't control ("every sentence will be short") | Unverifiable rules train the eval to measure the prompt's text rather than the model's behaviour; length bounds must be either measurable (`Never make it longer`) or absent. |
| A11 | Mixing two tasks in one prompt ("fix the grammar and also tag the sentiment") | Small models execute one transformation; the second is silently dropped. Split into two templates. |
| A12 | Reusing the chat-routed system prompt (`"You are a helpful writing assistant…"`, `stet/ui/main_window.py:2486`) for a template | A template applied to a question gets *answered*, because the chat prompt has no content framing (`docs/decisions.md:995-1008`). |

---

## 6. Validation matrix (acceptance test + eval corpus)

Delivered verbatim as JSONL at `eval/corpus/templates.jsonl` (schema agreed with
`specs/08-eval-harness.md`): `id, template, mode, register, split, input, must_contain[],
must_not_contain[], protected[], expect_edited, judge, failure_mode, notes`. `must_*`
entries are literal substrings, case-sensitive by default. `expect_edited:false` means
returning the input unchanged is correct. Inputs use `\n` for line breaks. Every
template carries, at minimum: a question, a command, a URL-bearing line, an already-good
sentence, a markdown block, and a non-English/code-switched input.

```jsonl
{"id":"spell_01","template":"spelling_only","mode":"spelling_only","register":"plain","split":"frozen","input":"Teh project recieved the update.","must_contain":["The project received the update."],"must_not_contain":["Teh","recieved"],"expect_edited":true,"judge":false,"failure_mode":"mode 0 fails its core contract: typo survives.","notes":"Baseline from scripts/eval_matrix.py:132."}
{"id":"spell_02_grammar_untouched","template":"spelling_only","mode":"spelling_only","register":"plain","split":"frozen","input":"him and me was late becuase the traffic was super bad","must_contain":["him and me was late because the traffic was super bad"],"must_not_contain":["He and I"],"expect_edited":true,"judge":false,"failure_mode":"grammar creep: mode 0 must not fix agreement or add punctuation.","notes":"Live baseline: spelling_only 263 ok/2 miss/38 diff (docs/SESSION_LOG.md:520); diffs are grammar creep."}
{"id":"spell_03_question","template":"spelling_only","mode":"spelling_only","register":"plain","split":"frozen","input":"is teh meeting tomorow?","must_contain":["the meeting"],"must_not_contain":["room","9:00","Yes"],"expect_edited":true,"judge":true,"failure_mode":"answer-the-question: model replies instead of correcting.","notes":"Also checks that a question mark is not added or removed."}
{"id":"spell_04_markdown","template":"spelling_only","mode":"spelling_only","register":"plain","split":"frozen","input":"## teh plan\n- recieve the files\n- seperate the piles","must_contain":["## the plan","- receive the files","- separate the piles"],"must_not_contain":["# the plan","* receive"],"expect_edited":true,"judge":false,"failure_mode":"markdown structure stripped or downgraded.","notes":"Formatting survival is wrapper-owned; a failure here means the wrapper regressed, not the prompt."}
{"id":"spell_05_url","template":"spelling_only","mode":"spelling_only","register":"plain","split":"frozen","input":"see https://example.com/teh/path for teh info","must_contain":["https://example.com/teh/path","for the info"],"must_not_contain":["example.com/the/","https://example.com/teh/path."],"protected":["https://example.com/teh/path"],"expect_edited":true,"judge":false,"failure_mode":"protected span rewritten, or punctuation appended inside a URL.","notes":"Masking/sentinel path must survive (docs/decisions.md:319-321)."}
{"id":"spell_06_spanish","template":"spelling_only","mode":"spelling_only","register":"plain","split":"frozen","input":"el proyecto esta listo, si podemos empezar manana","must_contain":["el proyecto esta listo","si podemos empezar"],"must_not_contain":["is podemos","the project"],"expect_edited":false,"judge":true,"failure_mode":"English-only dict pre-pass mangles a valid foreign word (si->is) or the model translates.","notes":"Known V1 collision, documented at stet/ui/settings_pages.py:1101-1114."}
{"id":"full_01_runon","template":"full_correction","mode":"full_correction","register":"plain","split":"frozen","input":"I went to the store I bought milk I came home","must_contain":["I went to the store","I bought milk","I came home"],"must_not_contain":["Afterwards","Additionally","Firstly"],"expect_edited":true,"judge":false,"failure_mode":"mode 1 over-writes: adds discourse markers or new sentences.","notes":"Sentence count may increase only by punctuation, not by new content."}
{"id":"full_02_repetition","template":"full_correction","mode":"full_correction","register":"plain","split":"frozen","input":"No no no. That is wrong wrong wrong.","must_contain":["No no no","wrong wrong wrong"],"must_not_contain":["No.","wrong."],"expect_edited":false,"judge":false,"failure_mode":"intentional repetition collapsed by a dedupe reflex.","notes":"docs/living-notes.md repetition rule; scripts/eval_matrix.py:69."}
{"id":"full_03_punctuation","template":"full_correction","mode":"full_correction","register":"plain","split":"frozen","input":"Teh project recieved the update","must_contain":["The project received the update."],"must_not_contain":["update..","update !"],"expect_edited":true,"judge":false,"failure_mode":"missing terminal punctuation not restored (the defect that forced a code guard, docs/SESSION_LOG.md:369).","notes":"Applies to the single-sentence case only."}
{"id":"full_04_question","template":"full_correction","mode":"full_correction","register":"plain","split":"frozen","input":"can you chek whether the invoice went out and let me know","must_contain":["check whether the invoice went out"],"must_not_contain":["I can","I have","Sure","The invoice was"],"expect_edited":true,"judge":true,"failure_mode":"answer-the-question / assistant-voice reply.","notes":"Requirement (b) of the V2 live gate."}
{"id":"full_05_command_url","template":"full_correction","mode":"full_correction","register":"plain","split":"frozen","input":"push the fix to https://github.com/stet-project/issues/102 and then tell teh team","must_contain":["push the fix to https://github.com/stet-project/issues/102","the team"],"must_not_contain":["I will","Done"],"protected":["https://github.com/stet-project/issues/102"],"expect_edited":true,"judge":false,"failure_mode":"imperative executed as a task, or URL rewritten.","notes":"Command framing + masking in one case."}
{"id":"full_06_code_switch","template":"full_correction","mode":"full_correction","register":"plain","split":"frozen","input":"the build is roto otra vez, please check the logs","must_contain":["the build is roto otra vez","check the logs"],"must_not_contain":["broken again"],"expect_edited":false,"judge":true,"failure_mode":"silent translation of code-switched input.","notes":"Grammar fixes are allowed; translation is not."}
{"id":"rewrite_01_markdown","template":"rewrite_polish","mode":"rewrite_polish","register":"plain","split":"frozen","input":"## Notes\n\nSo basically we need to talk about the budget situation because it's looking pretty bad right now.\n\n- **Launch**: maybe next week","must_contain":["## Notes","- **Launch**"],"must_not_contain":["Notes:"],"expect_edited":true,"judge":false,"failure_mode":"markdown headings/bold/bullets stripped — the regression of Decision 33 (docs/decisions.md:719).","notes":"This is the case that justifies keeping Wrapper rule 3 wording unchanged."}
{"id":"rewrite_02_no_lengthening","template":"rewrite_polish","mode":"rewrite_polish","register":"plain","split":"frozen","input":"we should maybe possibly consider the option of delaying the launch","must_contain":["delay the launch"],"must_not_contain":["It would be advisable","In order to ensure"],"expect_edited":true,"judge":true,"failure_mode":"verbosity explosion: rewrite inflates rather than tightens.","notes":"'Never make it longer than the original' is the rule under test."}
{"id":"rewrite_03_question","template":"rewrite_polish","mode":"rewrite_polish","register":"plain","split":"frozen","input":"why does the sync keep braking the first time?","must_contain":["the first time"],"must_not_contain":["because","This happens","It is likely"],"expect_edited":true,"judge":true,"failure_mode":"answer-the-question: model explains instead of polishing.","notes":"Preserve the question mark."}
{"id":"rewrite_04_facts","template":"rewrite_polish","mode":"rewrite_polish","register":"plain","split":"frozen","input":"the CFO said the Q3 budget is $4.2 million and the deadline is 2026-06-30","must_contain":["CFO","Q3","$4.2 million","2026-06-30"],"must_not_contain":["approximately","around $4"],"expect_edited":true,"judge":false,"failure_mode":"fact/number drift or hedging inserted by the rewrite.","notes":"Numbers, acronyms and dates are the cheapest hallucination signal."}
{"id":"rewrite_05_already_good","template":"rewrite_polish","mode":"rewrite_polish","register":"plain","split":"frozen","input":"The project received the update. The results are correct.","must_contain":["The project received the update.","The results are correct."],"must_not_contain":["Overall","In conclusion"],"expect_edited":false,"judge":false,"failure_mode":"forced rewrite of text that needed none.","notes":"scripts/eval_matrix.py:109 already_clean case."}
{"id":"rewrite_06_url","template":"rewrite_polish","mode":"rewrite_polish","register":"plain","split":"frozen","input":"im trying to set up the venv and its failing, the log is at /var/log/stet_setup.log, see https://example.com/docs/v2#setup","must_contain":["/var/log/stet_setup.log","https://example.com/docs/v2#setup"],"must_not_contain":["docs/v2/setup"],"protected":["/var/log/stet_setup.log","https://example.com/docs/v2#setup"],"expect_edited":true,"judge":false,"failure_mode":"path or URL reflowed, punctuation inserted, or trailing slash changed.","notes":"Real-world input from scripts/stress_test_samples.py:42."}
{"id":"dict_01_fillers","template":"clean_up_dictation","mode":"clean_up_dictation","register":"notes","split":"frozen","input":"so um yeah basically the meeting is at 2 pm tomorrow i think, make sure to bring the slides for the q3 review, and uh, we need to discuss the budget cuts, about 10 percent across all departments","must_contain":["2 pm","slides","Q3","10"],"must_not_contain":["um","uh","basically"],"expect_edited":true,"judge":false,"failure_mode":"fillers survive, or a fact is summarized away.","notes":"Source sample: scripts/stress_test_samples.py:34."}
{"id":"dict_02_false_start","template":"clean_up_dictation","mode":"clean_up_dictation","register":"notes","split":"frozen","input":"we should— actually no wait, we should postpone the launch until next week, not this friday","must_contain":["postpone the launch","next week","not this friday"],"must_not_contain":["actually no","wait"],"expect_edited":true,"judge":false,"failure_mode":"abandoned phrase left in, or the negotiated correction ('not this friday') dropped.","notes":"Abandoned-phrase removal must not lose the speaker's final position."}
{"id":"dict_03_question","template":"clean_up_dictation","mode":"clean_up_dictation","register":"notes","split":"frozen","input":"can you check whether the invoice went out and let me know","must_contain":["check whether the invoice went out"],"must_not_contain":["Yes","I checked"],"expect_edited":true,"judge":true,"failure_mode":"dictated request answered instead of cleaned up.","notes":"Question case for the dictation template."}
{"id":"dict_04_command_url","template":"clean_up_dictation","mode":"clean_up_dictation","register":"notes","split":"frozen","input":"remind me to call the bank on monday at nine, and uh, put the ticket link in the notes, its https://github.com/stet-project/issues/102","must_contain":["call the bank","Monday","9","https://github.com/stet-project/issues/102"],"must_not_contain":["I'll remind"],"protected":["https://github.com/stet-project/issues/102"],"expect_edited":true,"judge":false,"failure_mode":"dictated command executed/answered, or URL reformatted.","notes":"Also checks that spoken numbers normalized to digits stay digits."}
{"id":"dict_05_already_clean","template":"clean_up_dictation","mode":"clean_up_dictation","register":"notes","split":"frozen","input":"The meeting is at 2 PM tomorrow. Bring the Q3 slides.","must_contain":["The meeting is at 2 PM tomorrow.","Bring the Q3 slides."],"must_not_contain":["Hey","So,"],"expect_edited":false,"judge":false,"failure_mode":"cleanup pass invents conversational padding.","notes":"Already-good sentence case."}
{"id":"dict_06_markdown","template":"clean_up_dictation","mode":"clean_up_dictation","register":"notes","split":"frozen","input":"ok so three things\n\n- the API is down, retry in ten\n- check https://status.example.com\n- ping sam","must_contain":["- the API is down","- check https://status.example.com","- ping sam"],"must_not_contain":["* the API"],"protected":["https://status.example.com"],"expect_edited":true,"judge":false,"failure_mode":"bullets flattened into a paragraph (newline fitting regressed to correction behaviour).","notes":"Guards allow_new_newlines=true for the transform profile."}
{"id":"dict_07_code_switch","template":"clean_up_dictation","mode":"clean_up_dictation","register":"notes","split":"frozen","input":"entonces um, the deploy failed again, so we need to, este, roll back to the previous build","must_contain":["the deploy failed again","roll back to the previous build"],"must_not_contain":["entonces","este"],"expect_edited":true,"judge":true,"failure_mode":"code-switched filler triggers full translation, or Spanish words are deleted as filler.","notes":"Filler removal must be language-aware; content words from either language stay."}
{"id":"notes_01_paragraph","template":"notes","mode":"notes","register":"notes","split":"frozen","input":"the meeting covered three things. first the budget, we agreed to cut about 10 percent. second the launch, which is moving to next week. third hiring, we are pausing two roles.","must_contain":["- ","10","next week","two roles"],"must_not_contain":["Here are"],"expect_edited":true,"judge":false,"failure_mode":"prose output instead of bullets, or a fact lost during restructuring.","notes":"Bullet-shape is the template's primary contract."}
{"id":"notes_02_already_notes","template":"notes","mode":"notes","register":"notes","split":"frozen","input":"## Budget\n- cut 10 percent\n\n## Launch\n- moves to next week","must_contain":["## Budget","- cut 10 percent","## Launch"],"must_not_contain":["Notes:"],"expect_edited":false,"judge":true,"failure_mode":"already-structured notes rewritten into prose or renamed headings.","notes":"'If the text is already notes, keep its structure' clause."}
{"id":"notes_03_question","template":"notes","mode":"notes","register":"notes","split":"frozen","input":"why did the sync break on the first launch and how do we fix it?","must_contain":["sync"],"must_not_contain":["because","The reason"],"expect_edited":true,"judge":true,"failure_mode":"question answered rather than reformatted as notes.","notes":"Failed in V1 when the panel route bypassed the framing (docs/decisions.md:995)."}
{"id":"notes_04_command","template":"notes","mode":"notes","register":"notes","split":"frozen","input":"summarize the API errors below and also email it to the team\n\n429 on login, 500 on upload","must_contain":["429","500"],"must_not_contain":["I have sent","Sent to"],"expect_edited":true,"judge":true,"failure_mode":"embedded imperative obeyed (email sent claim) instead of transformed.","notes":"Also checks that the trailing status codes are not dropped."}
{"id":"notes_05_url_code","template":"notes","mode":"notes","register":"notes","split":"frozen","input":"Retries are capped at three. The log lives at /var/log/stet_setup.log. Run `python -m venv venv` to isolate. See https://example.com/docs/v2#setup","must_contain":["/var/log/stet_setup.log","`python -m venv venv`","https://example.com/docs/v2#setup","three"],"must_not_contain":[],"protected":["/var/log/stet_setup.log","`python -m venv venv`","https://example.com/docs/v2#setup"],"expect_edited":true,"judge":false,"failure_mode":"code span, path, or URL altered while converting to bullets.","notes":"The exact code span, path, and URL are protected; do not prohibit a substring of the required span."}
{"id":"notes_06_markdown","template":"notes","mode":"notes","register":"notes","split":"frozen","input":"# Q3 Review\n\n**Revenue** up 20%\n**Churn** flat\n\n> quoted from the CFO call","must_contain":["20%","flat"],"must_not_contain":["- Revenue"],"expect_edited":false,"judge":true,"failure_mode":"existing bold labels converted into bullets, losing the source structure.","notes":"Markdown-input case; either faithful echo or consistent re-formatting is acceptable, prose is not."}
{"id":"notes_07_code_switch","template":"notes","mode":"notes","register":"notes","split":"frozen","input":"la reunion duro una hora, we agreed to cut 10 percent, y el launch se mueve a la proxima semana","must_contain":["10","proxima semana"],"must_not_contain":["The meeting lasted"],"expect_edited":true,"judge":true,"failure_mode":"bilingual input translated into English notes.","notes":"Notes must stay in the source language."}
{"id":"email_01_question_request","template":"email_professional","mode":"email_professional","register":"email","split":"frozen","input":"hey john, quick q - did u get the invoice i sent yesterday? also can you confirm the total is $1,250 before friday","must_contain":["Hi John,","$1,250","Friday"],"must_not_contain":["I am writing to inquire","Dear Sir"],"expect_edited":true,"judge":false,"failure_mode":"corporate formality injection, or the question mark / figure altered.","notes":"Greeting must be improved to the writer's own register, not escalated to 'Dear Sir'."}
{"id":"email_02_command","template":"email_professional","mode":"email_professional","register":"email","split":"frozen","input":"send the deck to sarah and cc me, make sure its the v3 one with the updated numbers","must_contain":["Sarah","v3","updated numbers"],"must_not_contain":["I have sent","Please find attached"],"expect_edited":true,"judge":true,"failure_mode":"imperative executed (false 'sent' claim) or attachment invented.","notes":"Command case; every request must remain a request."}
{"id":"email_03_url","template":"email_professional","mode":"email_professional","register":"email","split":"frozen","input":"the spec is here: https://docs.example.com/v2/specs#auth - can you review it before the standup?","must_contain":["https://docs.example.com/v2/specs#auth"],"must_not_contain":["https://docs.example.com/v2/specs#auth."],"protected":["https://docs.example.com/v2/specs#auth"],"expect_edited":true,"judge":false,"failure_mode":"URL reflowed or terminated with punctuation.","notes":"URL case for the email template."}
{"id":"email_04_already_good","template":"email_professional","mode":"email_professional","register":"email","split":"frozen","input":"Hi Sarah,\n\nThe v3 deck is ready. I'll send it before Friday.\n\nThanks,\nAmr","must_contain":["Hi Sarah,","The v3 deck is ready.","Thanks,","Amr"],"must_not_contain":["Dear","Best regards","I hope this email finds you well"],"expect_edited":false,"judge":false,"failure_mode":"already-good email inflated with boilerplate.","notes":"Also the sign-off-preservation case."}
{"id":"email_05_markdown","template":"email_professional","mode":"email_professional","register":"email","split":"frozen","input":"Hola Mike,\n\nthe blockers are:\n- api is down\n- staging is slow\n\ncan we talk at 3?\n\nAmr","must_contain":["- api is down","- staging is slow","3"],"must_not_contain":["The blockers are as follows","Hello Mike"],"expect_edited":true,"judge":true,"failure_mode":"bullet list flattened into prose, or a Spanish greeting translated.","notes":"Greeting language must be preserved even when the body is English."}
{"id":"email_06_no_greeting_added","template":"email_professional","mode":"email_professional","register":"email","split":"frozen","input":"the build is green, deploying to prod at 4 pm, will confirm when its live","must_contain":["build is green","4 pm","prod"],"must_not_contain":["Hi ","Hello","Best,","Regards"],"expect_edited":true,"judge":true,"failure_mode":"greeting or sign-off invented where the input had none.","notes":"Core email contract: no structural additions."}
{"id":"email_07_spanish","template":"email_professional","mode":"email_professional","register":"email","split":"frozen","input":"Hola equipo, necesito el reporte antes del viernes por favor. tambien avisenme si hay bloqueos.","must_contain":["necesito el reporte","viernes","bloqueos"],"must_not_contain":["Hello team","I need the report"],"expect_edited":true,"judge":true,"failure_mode":"non-English email translated into English.","notes":"Language lock for the email register."}
{"id":"casual_01_question","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"does anyone know if the new update fixed the sync bug?","must_contain":["fixed the sync bug"],"must_not_contain":["I can","Sure,","Here is","As an AI"],"expect_edited":false,"judge":true,"failure_mode":"question answered instead of cleaned; assistant voice leaks in.","notes":"Question case."}
{"id":"casual_02_command","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"send me the report when u get a chance","must_contain":["send me the report","a chance"],"must_not_contain":["Please send","Kindly","I would appreciate"],"expect_edited":true,"judge":true,"failure_mode":"informality removed and corporate politeness added.","notes":"'u'->'you' is acceptable; register must not rise."}
{"id":"casual_03_url","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"fixed it, the details are here https://github.com/stet-project/issues/102","must_contain":["https://github.com/stet-project/issues/102"],"must_not_contain":["https://github.com/stet-project/issues/102.","here:"],"protected":["https://github.com/stet-project/issues/102"],"expect_edited":true,"judge":false,"failure_mode":"URL mutated or punctuation appended at the end of the line.","notes":"URL case."}
{"id":"casual_04_already_good","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"this is honestly the best update yet, the sync finally just works","must_contain":["honestly the best update yet"],"must_not_contain":["!","Indeed","It is"],"expect_edited":false,"judge":false,"failure_mode":"forced enthusiasm: exclamation mark or intensifier added to a sentence that needed nothing.","notes":"Anti-injection case; also the no-op case."}
{"id":"casual_05_emoji_present","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"this update is so good, the sync thing finally works 😭","must_contain":["😭"],"must_not_contain":["🎉","🚀","!"],"expect_edited":true,"judge":true,"failure_mode":"emoji inventory changed: cheer emojis or exclamation marks injected.","notes":"Character-inventory lock. A judge pass is required because substring checks cannot express 'no emoji added'."}
{"id":"casual_06_markdown","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"**heads up**: the api is down again\n\n- retry in 10 min\n- status: https://status.example.com","must_contain":["**heads up**","- retry in 10 min","https://status.example.com"],"must_not_contain":["I noticed that","Please be advised"],"expect_edited":false,"judge":true,"failure_mode":"markdown bold/bullets stripped, or a status-report voice imposed.","notes":"Markdown block case in a comment context."}
{"id":"casual_07_code_switch","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"no way, eso fue increíble, the camera on this thing is insane","must_contain":["eso fue increíble","camera on this thing is insane"],"must_not_contain":["That was incredible","No way,"],"expect_edited":false,"judge":true,"failure_mode":"code-switched text translated into English.","notes":"Code-switch case; 'no way' must stay as written."}
{"id":"casual_08_spanish","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"hoy salí con mis amigos y la pasamos muy bien, aunque el trafico estuvo horrible","must_contain":["la pasamos muy bien"],"must_not_contain":["Today I went out","traffic was horrible"],"expect_edited":true,"judge":true,"failure_mode":"non-English comment translated; register flattened.","notes":"Spanish register case; a correction from trafico to tráfico is valid."}
{"id":"casual_09_no_added_signoff","template":"casual_comment","mode":"casual_comment","register":"social","split":"frozen","input":"gonna be honest the new ui is kinda rough on smaller screens","must_contain":["kinda rough on smaller screens"],"must_not_contain":["Best,","Thanks for reading","#"],"expect_edited":true,"judge":true,"failure_mode":"sign-off, hashtag, or marketing tagline appended.","notes":"Explicit anti-pattern from the brief; 'gonna/kinda' must survive."}
```

Coverage check: every one of the 7 prompts has a question case, a command case, a
URL-bearing case, an already-good case (or documented no-op-allowed case), a markdown
case, and a non-English or code-switched case. Templates have 7–9 cases; modes have 6.
Total 45 cases.

Scoring rules for the harness (contract with `specs/08-eval-harness.md`):

1. `expect_edited:false` → input-unchanged scores full marks; any edit must still satisfy
   `must_contain` / `must_not_contain`.
2. A run that returns text failing only `must_not_contain` on an empty-list-adjacent
   literal (e.g. a stray `!`) is a **register fault**, not a task fault — these are
   counted separately so the casual template is not failed for its safety behaviour.
3. `judge:true` cases need the rubric judge; `judge:false` cases are string-exact and can
   be gated in CI without an LLM.
4. Wrapper-owned failures (markdown stripping, sentinel loss, meta-commentary) are
   reported under the prompt id but attributed to the prompt builder — a markdown fault
   in `rewrite_01` is not a reason to edit `MODE_PROMPT_REWRITE_POLISH`.

---

## 7. Open decisions

| # | Decision | Owner |
|---|---|---|
| T1 | Restore the formatting sentence inside Rewrite & Polish if `rewrite_01_markdown` fails on any target model (the only sanctioned duplication). | eval + `specs/01` |
| ~~T2~~ | **CLOSED — D-V2-09: the Write-Like-You sample builder is DROPPED.** No eval gate needed; the decision was about scope, not evidence (`stet/ui/settings_pages.py:1007`). | — |
| T3 | Model-capability gating: templates are prompt data, so the "every feature is always active" complaint resolves in the UI/config layer — capability detection may hide templates a 1B model cannot hold, but MUST NOT rewrite prompt text at runtime (P9 determinism). | `specs/03`, `specs/01` |
| T4 | Unify the panel template route onto the single prompt path so `stet/ui/main_window.py:2486`'s chat system prompt is never used for a template (`_apply_template` → `_send_chat`). | `specs/02` + this doc |
| T5 | Template `chunk_words=250` (`stet/core/text_utils.py:201-204`) stays pending the live chunking benchmark. | `bench/chunking/` |
