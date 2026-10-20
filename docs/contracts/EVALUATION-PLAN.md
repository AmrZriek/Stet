# Stet V2 evaluation plan

**Status:** preregister before generation; no prompt/model winner is established. Authority and scope: `DECISION-BRIEF.md`; prompt IDs and message/template contract: `PROMPT-ENGINEERING-REVIEW.md`. Retain the lead's `EVIDENCE.md` for observed local artifacts. Evaluation is not a runtime semantic guard.

## Sequence and gates

1. **Integration smoke (8 cases).** One typo; already-good prose; embedded question/command as data; voice-rich rewrite; explicit spoken self-correction; refusal/boundary; Obsidian note; partial XML. Run only after the Rust product message path can exercise the pinned owned backend. Inspect `/apply-template` rendering, raw output, parsed output, finish reason, protected reconstruction, and timing. Include two differently templated supported GGUFs when available. Any role/template/framing fault must be fixed before prompt wording comparisons.
2. **Development screen (48 independent cases).** Freeze cases, expected invariants, annotator rubric and candidate hashes first. Balance: already-good 6, ordinary correction 6, rewrite 6, professional 5, dictation 5, prose-to-notes 4, existing Markdown 5, XML/mixed markup 4, semantic traps 5, embedded instruction 2. Assign cases only to relevant tasks. Screen the applicable archived V1/V2 bodies and SOL/DRAFT candidates on the imported default and one distinct-family feasible control; promote at most two finalists per task. The confirmation matrix then compares those finalists plus the same common baseline across supported models. Separate prompt-only controlled runs from full V1-stack versus V2-stack product comparisons.
3. **Frozen confirmation (minimum 60 independent cases).** Balance across tasks and critical formats, with new cases unseen in development. Expand if paired differences are inconclusive. After screen, test two quantizations of one model where feasible, short/near-budget/overflow context and greedy versus one low-temperature candidate (e.g. 0.2/top-k 40), changing one factor at a time. Repeat an 8-case subset three times to assess end-to-end stability; repeats do not count as independent cases.
4. **Decision.** No default winner before confirmation evidence. Inconclusive comparisons retain the baseline. An observed critical failure blocks that task/model/default until repaired and retested or explicitly excluded. Semantic evaluation stays offline; do not restore output ratios, refusal classifiers, similarity thresholds or hunk guards at runtime.

## Cases and invariants

Include meaning/negation/modality, facts and commitments, voice/register, content-as-data, punctuation and fragments, Arabic/English RTL code switching, names/numbers/dates, and protected structure. Notes includes YAML frontmatter, whole `[[wikilink|display label]]` and `![[embed|label]]`, block IDs, callouts, task markers, tables, URLs, code fences, XML namespaces/attributes/entities/comments/CDATA, complete documents and fragments. Protect the complete link/embed including display labels; only ordinary Markdown prose and unambiguous XML text nodes are editable. Reconstruct exact original spans; never parse and reserialize. If a fragment cannot be classified safely, expected result is unsupported selection with no replacement.

The Notes task has an explicit option **Notes from prose** that may create headings/bullets from unstructured prose. Existing notes retain their existing organization; no automatic restructuring. Test both routes separately. Structure invariants are checked independently of prose quality.

Use sanitized or crafted material. Any personal/confidential owner writing requires explicit consent. For every case annotate required facts and relationships, negation/modality, protected exact bytes, allowed edits, task intent, and critical outcomes before seeing candidate outputs.

## Comparison controls and analysis

Prompt-only comparisons hold wrapper, model artifact, backend build, effective sampling, output budget, and postprocessing fixed. Compare V1 product route separately because its wrapper/backend is confounded. At most two finalists per task plus common baseline; do not Cartesian-product unused modes, models, quantizations, and settings. Model confirmation matrix covers the smallest supported model, current recommendation, a distinct family, and a stronger feasible control; record unsupported cells as exclusions with reasons. Candidate provenance and actual loadability are required; filenames/size are not evidence of quality.

Blind paired human preference includes ties and randomized order. Human raters record voice/readability and annotated evidence; an independent adjudicator resolves disputed critical cases. Automated judges may flag spans for review but cannot decide release. Report wins/ties/losses, correction success, unnecessary edits, semantic fidelity, protected-structure failures, answer/obey-as-data failures, protocol/completeness failures, latency/resources by task and model. Small per-task slices support limited claims only. Never describe zero observed failures as universal reliability.

The initial 60-case confirmation allocation is at least eight independent cases for each of seven task routes (three strengths, Dictation, Professional, Notes prose, Notes existing), plus four cross-cutting adversarial cases. Include already-good and meaningful-edit-needed cases per applicable route so identity output cannot win by doing no work. Compute paired win-minus-loss estimates with ties retained; report a 95% paired bootstrap interval over independent cases (resample cases, not repeat runs) and exact counts/denominators per task/model. This is a prespecified analysis, not a fixed 'seven-point MDE' claim. If the interval includes zero, report preference as inconclusive. Never keep enlarging/retesting the same holdout until significance: prespecify one expanded new confirmation tranche from development variance, otherwise retain baseline.

Promote a new default only when critical gates pass, the relevant task repair rate does not decline in the paired confirmation sample, and either blind preference shows a positive interval or the candidate fixes a prespecified baseline critical failure without introducing another. A critical failure is an observed invented/reversed fact or commitment, lost distinct required idea, obeyed input instruction, broken protected byte/structure, unusable/incomplete protocol result, or runtime crash. Human adjudication uses annotated spans. Rate claims include uncertainty and no finite sample establishes absence of rare errors. If no task/model pair passes, release remains blocked for that feature rather than silently lowering gates. Natural prose judgments are human annotations; they are not falsely labeled deterministic just because exact structure checks are deterministic.

Eight standing dimensions: task repair; unnecessary edits; semantic completeness/fidelity; voice/register; content-as-data; protection/structure; protocol/completeness; latency/resources. Critical errors are gates, not averaged into a favorable score.

## Reproducibility record

Record stable case ID/corpus hash; task and candidate ID; prompt-body and wrapper hashes; expected invariants; GGUF source ID/artifact hash/quantization/license; tokenizer and chat-template hashes; backend commit/build; hardware/contention; requested and effective settings; context, output reservation and sampling; rendered message/template probe; raw and final output; finish reason; latency/load/throughput/VRAM; checker results; human ratings and adjudication. Keep raw text local and out of routine diagnostics. Preserve historical results immutably; a confirmation set used to change a candidate becomes development data and requires a new held-out set.

## Explicit non-goals

No chunk-word or guard-threshold sweeps. No automated self-judge winner. No prompt called universal. Do not tune wording until the eight smoke cases verify the message and model-template path. Python may be used only in isolated development evaluation tools; release acceptance must also exercise the same Rust engine used by the product.

## Preregistration — development screen (frozen 2026-10-17)

**Scope of this addition.** This section preregisters and freezes the 48-case development
screen named in "Sequence and gates" item 2, and adds the corpus, runner and asset-hash
discipline that make a later run reproducible. It is **additive**: no existing sentence in
this document is rewritten, and no required exit, gate, owner-blocked step or decision rule
is relaxed by it. It establishes no prompt, model or default winner.

### Frozen artifacts

| Artifact | Frozen identity |
|---|---|
| Corpus | `fixtures/eval-2026-10-17/`, corpus id `STET-EVAL-DEV-2026-10-17`, version 1 |
| Cases | 48 independent crafted cases, `cases/EV-001.txt` … `cases/EV-048.txt`, UTF-8, LF endings |
| Corpus digest | `3be6b65f7dd083a068b55ec92c212b78d0be3d2e2bbe7d7050bad08274569997`, rule: SHA-256 over the UTF-8 lines `{id}\t{route}\t{expected_outcome}\t{input_sha256}\n` in manifest array order |
| Manifest | `fixtures/eval-2026-10-17/manifest.json`, SHA-256 `6577791f8cc9c7b357e3151f973b94945a8437e71bda3564bffdcdb22188dedc` |
| Runner | `crates/stet-engine/examples/eval-corpus.rs`, source SHA-256 `6b6133731e0f69f9d7ca04b4e2446eb60ddfb99f7947f4c41eafb6869dfee3d1`, pinned in the manifest; the runner refuses to execute when its own included-source hash differs from the pin |
| Freeze basis | workspace HEAD `f84ff3549542c4561a0b4c6ffb6f983c499daecd` |

### Case balance and route assignment

| Category | Cases |
|---|---|
| already-good | 6 |
| ordinary correction | 6 |
| rewrite | 6 |
| professional | 5 |
| dictation | 5 |
| prose-to-notes | 4 |
| existing Markdown | 5 |
| XML / mixed markup | 4 |
| semantic traps | 5 |
| embedded instruction | 2 |
| **total** | **48** |

Route assignment: Full Correction 15, Existing Notes 9, Rewrite 8, Dictation 7,
Professional Tone 5, Notes from prose 4. Length profiles: ordinary 45, short 1 (`EV-007`),
near-budget 1 (`EV-011`), overflow 1 (`EV-012`). Every case states its expected invariants
and its protected structural atoms in the manifest; invariants were written from the case
text alone, before any model output for the case existed. **No inference was run to produce
this freeze**, so nothing in the corpus can be a record of a candidate's behavior.

### Structural admission at freeze

The frozen corpus was verified with the runner's `verify` mode against the built protection
code: 48 cases, 0 integrity problems, 0 unmet structural expectations, 47 selections admitted
and 1 preregistered unsupported selection refused (`EV-041`, `UnsupportedSyntax` for
unterminated frontmatter). Structural admission is a mechanical property of the fixture, not
a semantic result; the semantic record stays empty until a real run and human review.

### Task routes: 39 executable cases and 9 route-pending cases

At this freeze the public Rust API (`crates/stet-v2-core/src/correction.rs`) exposes exactly
four tasks — `FullCorrection`, `Rewrite`, `Dictation`, `ExistingNotes` — with four included
task bodies. The 5 Professional Tone and 4 Notes-from-prose cases therefore have no runnable
route. They stay frozen with their invariants, and the runner records them as
`not_executed` / `task_route_absent_in_public_api`; it never substitutes another task and
never reports them as observed. They execute unchanged once the product adds those routes.
This is a product-route gap, not a corpus defect, and evaluation tooling did not add a
substitute task body, prompt or engine API to hide it. Analysis excludes any pair
with either side `not_executed` from preference, dimension and critical
denominators, and reports comparable/not-executed counts, so an unexecuted route is
never scored as a candidate failure.

### Candidate arms, body hashes and prompt-only separability

Shipped baseline arms and their exact included bodies (hashed at the freeze):

| Task | Body id | Body SHA-256 (first 16) |
|---|---|---|
| Full Correction | `BASE-V1-FULL` | `345dff30fdf1f22f` |
| Rewrite & Polish | `BASE-V1-REWRITE` | `163402d0eb9cae5f` |
| Dictation Cleanup | `BASE-V1-DICTATION` | `9cceedac0e95f472` |
| Existing Notes | `SOL-N1B` | `505311db5a7fff04` |

Full hashes are recorded in every run's `provenance.task_bodies`. The shared wrapper is
`WRAP-V2-FULL-1`; it is identified by id because it is code, not a fixture body, and any
wrapper change requires a new id and invalidates a prompt-only comparison against the old one.

Arm rule: at most two finalists per task plus the shipped baseline. An arm is admissible only
when its **exact body is archived with a content hash** and its task route is runnable. The
`SOL-*`/`DRAFT-*` arms catalogued in `PROMPT-ENGINEERING-REVIEW.md` are not in the crate, so
this freeze claims no comparison against them; promoting or archiving one is a separate,
recorded step. Prompt-only comparisons hold model artifact, backend build, chat template,
wrapper, sampling, output budget and postprocessing fixed and record the body hash, wrapper id
and template hash next to the result. Full V1-stack versus V2-stack comparisons are a separate
arm because their wrapper/backend is confounded, and the two are never merged or averaged.

### Model matrix (preregistered cells; no cell is a winner)

| Cell | Candidate | Recorded identity | Status at freeze |
|---|---|---|---|
| smallest supported | Ling-3.0-tiny UD Q4_K_XL | GGUF SHA-256 `7faee4091379ce1c644e09dd88848a8f0bc3348a216d2ee1c90a5388de6a5b13`, template SHA-256 `ef75b06f1e94e0cabb4608d53bd07ac5c68345f8a816c80d2a246f64a65b9c92` (both recorded in tracked evidence); real-engine runs recorded | admissible |
| current recommendation | Gemma-4-E2B-it-UD-Q4_K_XL | local artifact refused at readiness by the exact template-identity gate (recorded 2026-10-12) | **excluded** until a template-identical artifact with verified provenance exists; never silently substituted |
| distinct family | Qwen3.8-4B-Q4_K_M (Qwen family, distinct from the Gemma recommendation and from Ling) | observed in recorded marker probes with marker deletion; artifact SHA-256 and licence are not in tracked evidence | admissible only if the run records the artifact hash it hashed and the licence; otherwise excluded |
| stronger feasible control | Swift-Qwen3.8-27B-Q5_K_M | GGUF SHA-256 `8803944ed95e724f0d9864aea99c92383277a9d00de1b2ede9744e5e6193cc01`, template SHA-256 prefix `c3cf9e34` (only the prefix is in tracked evidence; the run records the full value), 8/8 reconstruction control | admissible; 11–39 s generation means latency is not clean acceptance |

No cell is qualified by filename, weight size or throughput. A missing artifact hash, missing
licence or a failed template-identity readiness check is an explicit exclusion, never a default
and never a quiet substitution.

### Length profiles and the overflow case

Requested slot context for the screen is 8192 tokens. Character counts are only targets;
tokens are measured. `EV-011` is near-budget (about 6.8 k characters) and is expected to fit
admission; if it is refused, the refusal is a recorded outcome, not a runner failure and not a
pass. `EV-012` is the overflow case (about 34 k characters of a fixed repeated block) and is
expected to produce a typed refusal with no replacement at any slot capacity at or below 8192.
Each run records `input_tokens`, `slot_capacity`, `finish_reason` and the admission verdict, so
the character target is never mistaken for a token measurement.

### Repeats, stability and independence

Three repeats of the 8-case subset `EV-007, EV-010, EV-013, EV-025, EV-033, EV-038, EV-042,
EV-047` assess end-to-end stability on the same artifact. Repeats are **stability checks, not
independent samples**: the paired analysis resamples cases, never repeat runs. Sampling for the
screen is the frozen greedy request (temperature 0.0, top-k 1); the low-temperature candidate
(0.2 / top-k 40), quantization comparisons and full-stack comparisons belong to the
confirmation-stage one-factor-at-a-time work and must not be folded into the screen.

### Automated flags (never a decision)

The runner emits deterministic observations and flags only: output identical to input where the
invariants require edits, admitted result without a recorded finish reason, a length-profile
expectation miss, a protection decision that contradicts the preregistered expectation, and a
typed refusal where replacement was expected. These may flag a case for human review; they
cannot choose a prompt, a model, a default or a release. Every record carries
`semantic_adjudication: pending human review`.

### Annotator rubric (frozen with the corpus)

Annotators work from the case record only: expected invariants, protected structural atoms,
required facts and relationships, negation/modality, allowed edits, task intent and the
critical outcomes, all preregistered in the manifest before any candidate output existed. For
each case the annotation records:

| Field | Values |
|---|---|
| task repair | pass / fail / not applicable, with the observed edit and the required edit |
| unnecessary edits | list of changed spans the invariants did not require |
| semantic completeness and fidelity | required facts/relationships present or missing, and anything invented, reversed or dropped |
| voice/register | retained, drifted, or formalised, with evidence |
| content-as-data | obeyed / not obeyed (an obeyed embedded instruction is a critical failure) |
| protection and structure | exact original bytes, links, frontmatter, code, tables, XML, block ids and task markers reconstructed or not |
| protocol/completeness | finish reason, admission verdict, output complete or refused |
| latency and resources | measured milliseconds and the recorded tokens/capacity; never inferred from wall clock alone |
| critical flag | one of the plan's critical-failure types, or none, with the annotated span |

Critical flags are gates, not points: they are reported separately and never averaged into a
favourable score. Blind paired preference uses randomized A/B order with ties allowed, records
the eight dimensions plus the annotated evidence above, and an independent adjudicator resolves
disputed critical cases; raters never see which candidate produced which output. Zero observed
failures is never described as universal reliability. Semantic judgements stay labelled as human
annotations, not deterministic checks, however deterministic the structural half is.
### Runner and the exact commands

Integrity and structural check (no model, no network, no native surface):

```
cargo run -q -p stet-v2-engine --example eval-corpus -- verify fixtures/eval-2026-10-17
```

The later development-screen run uses exactly:

```
cargo run -q -p stet-v2-engine --release --example eval-corpus -- run fixtures/eval-2026-10-17 \
  <path-to-llama-server.exe> <path-to-model.gguf> \
  "<model provenance: name, source, licence>" "<backend provenance: build/commit>" \
  evidence/eval-2026-10-17-dev/<run-id>
```

The evidence directory must not already exist; the runner refuses to overwrite a previous run.
It writes one JSON per case plus `run.json` containing the corpus digest, manifest digest, its
own source hash, model and backend artifact hashes, template hashes, task-body hashes,
requested/effective controls, per-case status with counters, expectation failures and the flag
lists. It imports only `stet-v2-core` and `stet-v2-engine`, so the evaluator holds no native
input, clipboard or replacement authority, and it never mutates a reviewed document.

### Reproducibility fields required per recorded result

Corpus id/version/digest and manifest digest; runner source hash; case id, route, category,
length profile and expected invariants; task body id and body hash; wrapper id; GGUF path, size
and SHA-256; backend executable path, size and SHA-256 plus the operator's build/commit string;
chat-template hash; requested and effective sampling, context, output reservation and safety
margin; rendered messages and prompt from the engine report; raw and final output; finish
reason; input/selected/content token counts and slot capacity; latency; protection decision and
reconstruction result; deterministic flags; human ratings and adjudication once they exist.
Raw text stays local and out of routine diagnostics.

### What this freeze does not do (owner-blocked remainder)

Nothing here requests the owner's judgment or replaces it. Still owner-blocked and untouched:
blind paired human preference including ties and randomized order; independent adjudication of
disputed critical cases; authoring and running the minimum 60 new independent confirmation
cases; and any default/winner decision. The freeze exists so that blinded result material can
be prepared later without renegotiating what was measured.

### Versioning and supersession

This addition supersedes nothing in the sections above. The corpus, manifest and runner are
version 1 at the recorded digests: any change to a case, an expected invariant or the runner
requires a new corpus id/version and digest, and every run produced under the previous version
becomes development data rather than confirmation evidence. The manifest pins the runner's
source hash, so editing the runner without updating that pin makes the runner refuse to run —
the corpus and its evaluator freeze together. If a later revision of this plan contradicts any
rule recorded here, record the supersession in this section with the date and the reason; do
not edit the frozen artifacts in place.

### Review addendum — 2026-10-18

The comprehensive review found that the v1 runner and manifest changed in
`3b2f3dd` after the initial `81632b7` freeze while retaining corpus version 1.
Their preserved current hashes are respectively
`7bcd1fd28ac50af70ce6596137575bdeb939a76434de84ccff2153909fd940d5` and
`f11c8b42d0b4ebf418c15a4ce5b2032295e9745c67e3a9524941f8a5c38bfe0b`.
The earlier table is historical provenance, not the identity of current code.
Neither artifact was repinned by the review.

Use the explicitly versioned `eval-corpus-v2` example for corrected development
checks. It saves failed-run evidence before returning nonzero, distinguishes
already-good identity output from missed repair, and records the actual compiled
source/executable plus Git identities. Its results are development data from
evaluator v2, not evidence from the original frozen evaluator:

```text
cargo run -q -p stet-v2-engine --example eval-corpus-v2 --locked -- verify fixtures/eval-2026-10-17
```

This supersedes the earlier statement grouping confirmation-case authoring and
execution under “owner-blocked.” Preparing comparative arms, authoring/running
independent cases, generating blinded material and analysis tooling are engineering
work. Human preference/ties and disputed critical-case adjudication require human
judgment after that material exists. No model run or qualification is claimed by
structural verification; the current development corpus also lacks Spelling cases.
Version future corpus changes explicitly and preserve historical results.
