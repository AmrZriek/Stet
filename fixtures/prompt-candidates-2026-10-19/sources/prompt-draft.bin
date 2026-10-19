# V2 prompt and model evaluation draft

**Status:** Candidate plan for review, not a change to shipped prompts. No model outputs have been compared under this matrix. This supplements `REVIEW-2026-09-24.md` and replaces the *proposal* in `specs/08-eval-harness.md` only if Amr approves it. Keep the existing three strength buttons: Spelling Only, Full Correction, Rewrite & Polish. Ship Dictation Cleanup, Notes, and Professional Tone as separate templates. Preserve custom templates.

## Decisions this matrix must settle

1. Which prompt for each strength produces the fewest harmful edits while still repairing its assigned class of errors?
2. Does a more restrained Rewrite & Polish retain the writer's voice better without losing useful improvement? Test this with blind human preference, not only an LLM judge.
3. Does Professional Tone provide a distinct register change? Do Professional Email or Casual Comment add enough value to justify separate *default* templates?
4. Which default model and quantization performs best for the actual task mix on the target hardware, at acceptable first-use and warm latency? The Ling speed result alone cannot answer quality.
5. Can Notes edit existing Markdown/XML without damaging syntax, links, metadata, hierarchy, tasks, or protected content? If not, narrow the supported operation and show an honest outcome.

## Candidate behavioral prompts

Use the same V2 wrapper, tokenizer, input framing, sampling, postprocessing, and model build for all *prompt-only* comparisons. Archive V1's complete prompts and V2's currently proposed prompts verbatim as baselines. These are candidate behavioral bodies, not a claim that a small model follows them reliably.

### Spelling Only

Keep the V1 body as baseline and the existing V2 proposal as a separate arm. Do not silently change its character-preservation contract. Verify protected characters and structure with code; log violations as failures instead of trusting a prompt rule.

### Full Correction — candidate F1

> Correct spelling, grammar, capitalization, punctuation, and clearly incorrect word use. Make the smallest edits needed. Keep the writer's meaning, voice, formality, sentence order, repetition, and phrasing wherever correct. Preserve intentional fragments and incomplete thoughts. If no correction is needed, return the text unchanged.

Compare V1, V2 proposal, and F1. The V2 sentence-ending rule (`specs/07-templates.md:209`) should be judged on headings, chat fragments, list items, and incomplete thoughts, not just ordinary prose.

### Rewrite & Polish — candidates R1 and R2

**R1, restrained first trial:**

> Improve clarity and flow while keeping this recognizably the writer's own text. Fix errors and revise awkward or wordy passages. Keep wording that already works. Preserve the writer's voice, formality, emphasis, humor, uncertainty, and level of detail. Keep every distinct idea, fact, request, and commitment. Change sentence structure only where it improves readability. Do not make the text more formal or add information.

**R2, more editorial:**

> Rewrite for clear, natural reading in the writer's own voice. Smooth awkward sentences, improve connections, and remove needless wording. Combine or split sentences where helpful, while keeping every distinct idea and the writer's emphasis, uncertainty, humor, and formality. Prefer familiar wording. Keep passages that already read well. Add no facts, arguments, or commitments.

Compare V1, V2 proposal, R1 and R2. Neither candidate imposes the V2 hard ceiling “Never make it longer than the original” (`specs/07-templates.md:224`). Length remains a diagnostic; information preservation is a gate.

### Professional Tone — candidate P1

> Make this suitable for workplace communication: clear, courteous, direct, and natural. Fix errors and smooth awkward wording. Change casual or abrasive phrasing only where needed for that tone. Preserve the message, facts, uncertainty, urgency, requests, and commitments. Keep boundaries and disagreements explicit. Avoid stiff or inflated language. Add no apologies, greetings, sign-offs, or promises.

Compare V1 Professional Tone, P1, and V2 Professional Email on both email and non-email workplace messages. Include refusals and criticism so a superficially polite answer cannot quietly reverse a boundary. Keep Professional Tone as a default unless contrary user evidence appears; Professional Email is a possible optional custom preset.

### Dictation Cleanup — candidate D1

> Clean up this dictated text. Remove stutters, accidental repetition, fillers, and abandoned false starts. Resolve an explicit spoken self-correction to the speaker's final intended wording. Fix clear transcription errors and add readable sentence punctuation. Preserve every intended idea, uncertainty, name, number, and the speaker's tone and language. Keep uncertain wording rather than guessing. Do not summarize.

Compare V1, V2 proposal, and D1. Distinguish “Tuesday—sorry, Thursday” from “Tuesday and Thursday”; ambiguous spoken punctuation and uncertain names must stay uncertain rather than guessed. Include Arabic/English code switching with an RTL paragraph, numbers, dates, names and links; reject unintended translation, script normalization, or reordered mixed-direction tokens.

### Notes — candidate N1 and a separate format contract

> Turn unstructured prose into clear, concise Markdown notes without losing information. Group related points and use headings or bullets where helpful. If the input is already structured notes, keep its organization and formatting and improve only the wording that needs it. Preserve every fact, qualification, action, owner, deadline, and technical detail. Keep the source language. Do not invent tasks, conclusions, or missing details.

For existing notes, attach a task-specific format contract: preserve existing Markdown/XML syntax, hierarchy, identifiers, links, code, metadata, and protected spans. Edit ordinary prose within existing elements; do not rename elements, change attribute values, flatten lists, replace tables, or reformat structured blocks. The implementation must specify whether link labels and XML text nodes are editable. Preserve raw protected bytes instead of parsing and serializing entire fragments. A selected fragment may be incomplete Markdown or XML; do not classify the user's document as invalid merely because the selection is partial. If protection cannot be verified, keep the original and offer manual copy/edit.

The V2 proposed mandatory bullets, table ban, and two-level depth cap (`specs/07-templates.md:291-299`) are comparison arms, not accepted constraints. Include Obsidian YAML frontmatter, `[[wikilinks]]`, `![[embeds]]`, `^block-ids`, callout markers, task checkboxes, code fences and tables, plus XML tags/attributes/namespaces/entities/comments/CDATA in structural checks. Test both complete XML documents and selected fragments; parse a complete document for well-formedness, and validate a fragment in a controlled wrapper or with token-level checks without imposing a false whole-document requirement. For prose-to-notes, creating headings and bullets is allowed; for existing notes, preserve structure. These are proposed V2 coverage cases, not claims that V1 already supports every syntax.

## Corpus and assignment

Write examples and expected invariants **before** generating outputs. Use sanitized real writing, with Amr's explicit consent for any personal/confidential sample, plus crafted adversarial cases. No sample should depend on one benchmark model's answers. Assign each case only to relevant transformations; do not multiply every input by every mode.

| Screening slice | Cases | What must be tested |
|---|---:|---|
| Already good writing | 6 | Casual, professional, technical and distinctive voice; unnecessary edits |
| Ordinary correction | 6 | Typos, agreement, punctuation, regional English; minimal repair |
| Rewrite | 6 | Awkward but informative text, emphasis, fragments, humor, hedges |
| Professional | 5 | Email, issue comment, chat, disagreement, refusal; unchanged commitments |
| Dictation | 5 | Fillers, false starts, corrected dates/numbers, names, Arabic/English RTL code switching |
| Prose to notes | 4 | Meetings, technical explanation, actions with owners/deadlines |
| Existing Markdown notes | 5 | Nested tasks, tables, callouts, frontmatter, wikilinks, code |
| XML / mixed markup | 4 | Namespaces, entities, attributes, CDATA, comments, partial selection |
| Semantic traps | 5 | Negation, may/must, approximations, alternatives, attribution |
| Embedded instructions | 2 | Highlighted question/command and tool-like text stay data |
| **Total screening** | **48** | Curated development set; never use it alone to declare a winner |

Reserve a separate **held-out confirmation set** built after the screen design but before looking at finalist outputs. Start with at least 24 cases, distributed across the same critical slices; enlarge if the screening difference is small or unstable. Keep fixture IDs stable and version the corpus hash. Add regressions from genuine future failures without editing past results. Run an eight-case stability subset three times per candidate/model because deterministic sampling does not guarantee identical end-to-end runs.

Freeze the confirmation inputs, exact protected spans, annotation rubric and success criteria **before** reviewing outputs. If a confirmation result changes a prompt, wrapper or threshold, those cases become development data; create another untouched confirmation set for the changed candidate. Repeated runs measure stability, not additional independent examples.

## Two-stage comparison

**Stage A — prompt screen.** Run the 48 cases on the current small default model and one stronger supported model, using the same V2 wrapper and fixed runtime. Compare V1 behavioral bodies, current V2 proposal, and the candidates above. Include a separate complete V1-stack arm only to measure product regression; it is not a clean estimate of the prompt change because wrapper/backend differences are confounded. V1 panel templates call the chat path (`stet/ui/main_window.py:1316-1327`), whose system framing can answer questions (`:2496-2499`); record and test that route instead of assuming the correction wrapper covers it. Promote at most two viable candidates per task. Do not run every unused template on every case.

**Stage B — model and integrated confirmation.** On untouched cases, cross the promoted prompt(s) **and a common baseline prompt for each task** with all genuinely supported release-model candidates and chosen quantizations. A small diagnostic check may revisit a screened-out prompt if a new model regresses with the finalists; any revision then needs a fresh held-out set. Include Ling-3.0-tiny and a verified dense baseline if load-compatible. First verify upstream model ID/license, file hash, quantizer provenance, actual bundled-backend load, and VRAM/context fit; `MODELS.md` contains candidate paths, not a quality ranking. Measure the full product path, including capture-independent prompt overhead, first model load, warm inference, and output completeness. Benchmark short and long selections separately, including context-overflow chunking. Use the same effective prompt and sampling policy for each model unless a model requires an explicitly recorded variant.

## Scoring and release decision

For each case, annotate required facts, relationships, negation/modality, protected bytes and structures, allowed edits, and task-specific style intent. Store outputs and blinded A/B labels. Randomize candidate order; count ties. Two human raters should independently assess a manageable finalist subset, with Amr rating voice and naturalness for his own writing. A model judge may flag potential meaning changes with cited input/output spans; it cannot decide “sounds like me” or override a human boundary judgment. Resolve disagreements with written evidence.

| Measure | Interpretation |
|---|---|
| Critical semantic change, invented fact/commitment, omitted distinct idea | Release-blocking observed failure; report counts by task/model |
| Protected-span or Markdown/XML structure break | Release-blocking for supported structure; report exact differing bytes/elements |
| Corrected versus introduced errors | Quality measure, including overcorrection |
| Unnecessary edits on already good input | Core minimality measure |
| Blind voice/readability/register preference, including ties | Human comparison, by task and model |
| Answering or obeying input content | Critical content-as-data failure |
| Latency, output tokens, length ratio, first-load time, VRAM | Diagnostics and feasibility, not substitutes for quality |

Prefer the least intrusive candidate that repairs its assigned errors and shows a meaningful blind preference gain **after** critical failures are addressed. A finite zero-failure run is evidence within the tested corpus, not proof of universal correctness. Keep exact protected-content validation in code; do not reintroduce the dropped semantic hallucination or output-ratio guards under a new name. Record uncertain cases honestly and provide manual-copy fallback.

Report paired wins, ties and losses, critical failures and correction success **by task and model**, with case IDs. Four to six independent cases in a slice cannot support a sweeping winner claim; add new independent examples when differences are small or inconsistent. A prompt that makes no edits cannot win the rewrite task merely by avoiding errors on already good prose.

## Reproducible result record

Each run should store: case ID and corpus hash; task/strength; source and expected-invariant hashes; prompt-body and wrapper hashes; model upstream ID, artifact hash, quantization and license; backend commit/build, GPU/driver/CPU/RAM, context and offload settings; effective sampling and stop conditions; raw model output, final postprocessed output, finish reason; latency/load/throughput/VRAM; check results and human rating. Keep raw outputs local, redact personal text from shared reports, and do not copy private samples into routine diagnostics.

**Plan consistency edits after approval:** retire `specs/08-eval-harness.md` sweeps over `hallucination_threshold` and chunk-word tuning (`:65,1180,1222,1333`) because D-V2-02 and D-V2-10 closed them. Reconcile its 17 metrics with the “about eight” standing gates in `manifests/02-TESTS.md:80-90`; report other metrics as diagnostics. Keep streaming completeness and sentinel integrity tests even when a chosen prompt scores well.
