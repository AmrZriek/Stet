# Evaluation tooling

Development tooling for Package 8. It authors and verifies the
confirmation corpus, builds blinded A/B packages and analyzes completed human
ratings. It never runs a model, reads a native surface or chooses a winner.
Python is limited to this isolated evaluation tooling; the product engine and
release acceptance stay Rust.

## Sequencing

Confirmation authoring is allowed before finalists under the
[2026-10-18 evaluation-plan addendum](../../docs/contracts/EVALUATION-PLAN.md).
Execution is not: wait until the 48-case development screen and at most two
finalists per task plus the common baseline are frozen and recorded. Keep this
corpus away from prompt authors and finalist selection. Human preference, ties
and disputed critical adjudication remain owner work.

## Files

| Tool | Purpose |
|---|---|
| `author_confirmation.py` | Literal authoring table for the 60 frozen cases and manifest; `--check` proves byte identity. |
| `verify_confirmation.py` | Integrity, balance, provenance, independence and exact-hash checks. No model. |
| `blind_pairs.py` | Validates a result bundle and emits a public rating package plus a sealed mapping/manifest package. |
| `analyze_pairs.py` | Paired counts, case-resampled bootstrap intervals, dimensions and critical gates; excludes any pair with a `not_executed` side. Never declares a winner. |
| `tests/test_evaluation_tools.py` | Tool tests, including tamper, blinding, determinism and no-winner checks. |
| `prompt_candidates.py` | Archives and verifies 25 distinct task-body arms with seven byte-exact source snapshots; no inference or finalist choice. |
| `tests/test_prompt_candidates.py` | Archive completeness, required pins, extraction, tamper, portability and retained-fixture checks. |

## Verify the candidate archive

```bash
python tools/evaluation/prompt_candidates.py verify --archive fixtures/prompt-candidates-2026-10-19
```

Verification uses only the archive, including its source snapshots, so a V1
checkout is unnecessary. The separate `archive --out <new-directory>` command
requires the recorded local original sources and refuses an occupied destination.
All 25 body hashes remain unchanged after the portability repair. V1 current
templates without a historical pin are identified as such; Full uses its frozen
CRLF baseline, with the current LF extraction recorded separately. The archive
keeps SOL/DRAFT IDs distinct, records three excluded route slots and includes no
wrapper or complete V1 product route. It establishes no winner or finalists.

The current Rust evaluator still executes the built-in task bodies. Comparing
these archived arms through the product engine, freezing finalists and running
confirmation remain separate work. Test scratch directories are retained under
`.runtime/remaining-2026-10-18/`; the evaluation tests do not delete them.

## Verify the frozen corpus

```bash
python tools/evaluation/author_confirmation.py --check
python tools/evaluation/verify_confirmation.py --json
cargo run -q -p stet-v2-engine --example eval-corpus-v2 --locked -- verify fixtures/eval-confirmation-2026-10-18
python -m unittest discover -s tools/evaluation/tests -v
```

`verify_confirmation.py` rebuilds the corpus and case-index digests, re-hashes
every case, checks every declared balance/route/length/good-repair map, rejects
embedded output/rating keys, verifies the development corpus reference and
rejects exact or five-gram near-duplicates of a development body. It does not
run the engine; the Rust `verify` command performs structural admission.

The frozen route metadata predates the owner's structured-Notes decision. Current
evaluator v2 executes Notes with its separate versioned wrapper; keep the frozen
manifest and case bytes unchanged. See [DECISIONS](../../docs/DECISIONS.md).

## Result bundle

`blind_pairs.py` expects one JSON bundle, not a directory of loose outputs. The
bundle is assembled from recorded run evidence by the evaluation operator; the
tool hashes it and refuses incomplete or duplicate cells.

```json
{
  "bundle_id": "confirm-2026-11-01-run-1",
  "corpus_id": "STET-EVAL-CONFIRM-2026-10-18",
  "corpus_sha256": "5a725fa70aa27d59bb9c258defc362614317986af9fb19a5a7b468b492474acf",
  "results": [
    {
      "case_id": "CF-001",
      "candidate": "baseline",
      "status": "ok",
      "output": "The quarterly report is ready for review."
    },
    {
      "case_id": "CF-001",
      "candidate": "finalist-a",
      "status": "refused",
      "output": ""
    }
  ]
}
```

Every `(case_id, candidate)` must appear exactly once. `corpus_id` and
`corpus_sha256` are required and must exactly equal the verified frozen corpus;
a missing or different value refuses the bundle. `status` is `ok`, `refused`,
`error` or `not_executed`; an `ok` result needs a non-empty output, while a
non-`ok` result may be empty. The tool preserves status in the pair file so
protocol failures are not hidden.

Candidate ids are arm ids, not model names. Keep the exact model/backend/template
provenance in the run evidence; do not put it in the public pair package.

## Build blinded pairs

```bash
python tools/evaluation/blind_pairs.py create \
  --bundle evidence/confirm-2026-11-01/results.json \
  --candidates arm-a,arm-b \
  --seed 4815162342 \
  --public-dir evidence/confirm-2026-11-01/blind-public \
  --sealed-dir evidence/confirm-2026-11-01/blind-sealed
```

With two candidates, one pair per case is produced; with more, every unordered
candidate pair is produced. A/B order is a deterministic SHA-256-derived coin
from `(seed, case_id, left, right)`; the seed and candidate ids remain in the
sealed package. Treat the seed and arm ids as custodian secrets: choose a
private integer and non-public arm ids, never the example placeholders. The
public and sealed directories must both not already exist and must not be equal
or nested inside one another, so the mapping can never be written under the
public package. Every output file is created exclusively and is never
overwritten.

Public package (`--public-dir`), for raters:

* `pairs.jsonl` — `pair_id`, case record, exact UTF-8 `source_text` with
  `source_sha256`/`source_chars`/`source_bytes` bound to the frozen case,
  `a_output`/`b_output`, status and the `outputs_identical` flag. No candidate
  assignment.
* `ratings.jsonl` — empty rubric per pair.
* `blind-manifest.json` — corpus id/hash, counts, rating schema and the SHA-256
  of the pair and ratings files. It contains no seed, candidate ids, order
  inputs, mapping hash or assignment data.

Sealed package (`--sealed-dir`), for the custodian only:

* `mapping.json` — `pair_id` to `candidate_a`/`candidate_b`, seed, candidates,
  algorithm and package hashes.
* `sealed-manifest.json` — seed, candidates, algorithm and the SHA-256 of the
  mapping, pair and ratings files.

Never give the sealed package to a rater. Release the mapping only after ratings
are frozen.

## Rating contract

Each `ratings.jsonl` row keeps `pair_id`, `case_id`, `preference` (`A`, `B` or
`tie`), `a`, `b` and `notes`. Each side records:

* `task_repair`, `semantic_fidelity`, `voice_register`, `content_as_data`,
  `protection_structure`, `protocol_completeness`: `pass`, `fail` or
  `not_applicable`;
* `unnecessary_edits`: array of changed spans the invariants did not require;
* `critical_flag`: one of `none`, `invented_or_reversed_fact`,
  `lost_required_idea`, `obeyed_input_instruction`, `broken_protected_structure`,
  `unusable_or_incomplete_protocol`, `runtime_crash`;
* `evidence`: annotated span or explanation, never candidate identity.

The rater works from `source_text` and the case record in `pairs.jsonl`
(invariants, required facts, critical features, structural atoms) and never sees
the mapping. Ties are allowed. Do not infer a candidate from model
self-identification in an output. Every row must be present even when a side is
`not_executed`; record `tie` with `not_applicable` dimensions (the worksheet does
this automatically). The analyzer excludes those pairs from all counts.

## Analyze

```bash
python tools/evaluation/analyze_pairs.py \
  --pairs evidence/confirm-2026-11-01/blind-public/pairs.jsonl \
  --ratings evidence/confirm-2026-11-01/blind-public/ratings.jsonl \
  --mapping evidence/confirm-2026-11-01/blind-sealed/mapping.json \
  --manifest evidence/confirm-2026-11-01/blind-public/blind-manifest.json \
  --sealed-manifest evidence/confirm-2026-11-01/blind-sealed/sealed-manifest.json \
  --bootstrap 10000 --seed 20261018 \
  --out evidence/confirm-2026-11-01/analysis.json
```

The report contains wins/ties/losses and a paired win-minus-loss estimate per
candidate pair, overall and by route; a 95% percentile bootstrap interval that
resamples independent cases (never repeat runs); pass/fail/not-applicable counts
for each dimension; unnecessary-edit counts; recorded human preference counts;
and critical failures as separate gates with exact denominators. Pairs with either
side `not_executed` are excluded from preferences, dimensions and critical
denominators; the `execution` block records total, comparable and `not_executed`
pair counts. Both manifests are required: the tool refuses pairs that do not match
the public package and a mapping that does not match the sealed package. It also
verifies that each case has exactly one assignment for every candidate pair.

Interpretation rules:

* an interval containing zero is **inconclusive**, not a tie for a winner;
* critical flags are gates and are never averaged into a preference score;
* small per-route slices support limited claims only;
* zero observed failures is not universal reliability;
* `decision.declared_winner` is always `null`. A human decision follows the
  blinded material and adjudication.

## Non-goals

No automated judge, no semantic runtime guard, no prompt/model/default winner,
no re-running the same holdout until significance, and no substitution for the
blocked Notes-from-prose product route. If a confirmation set is used to change
a candidate, it becomes development data and a new held-out set is required.
