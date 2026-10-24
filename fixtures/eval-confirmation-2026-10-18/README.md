# Confirmation corpus — STET-EVAL-CONFIRM-2026-10-18

**Frozen 2026-10-18 at workspace HEAD `8357b260b2c76f4e9c8ae557a5bcafa1fdd1150f`.**
Authority: [`docs/contracts/EVALUATION-PLAN.md`](../../docs/contracts/EVALUATION-PLAN.md),
including the review addendum of the same date. This directory holds the first 60
independent confirmation cases for Package 8. Case text is frozen: **never edit a
case in place.** A changed case needs a new `corpus_id`/`version`, a new digest, and
every earlier run becomes development data.

## Sequencing decision

Confirmation authoring **is allowed before finalists**. The 2026-10-18 addendum
makes preparing comparative arms, authoring/running independent cases, generating
blinded material and analysis tooling engineering work. Authoring is safe here
because:

1. every body was authored from the evaluation contract, with no development-case
   text, model output or arm comparison consulted while writing it;
2. the corpus is sealed and must not be shown to prompt authors or used to select
   finalists;
3. **execution is still gated**: no confirmation inference may run until the
   development screen and at most two finalists per task plus the common baseline
   are frozen and recorded.

Authoring is not execution evidence. This directory contains no model result, no
prompt comparison, no human rating and no winner.

## Contents

| Path | What it is |
|---|---|
| `manifest.json` | Preregistration: case ids, source ids, routes, categories, length profiles, expected outcomes, good/repair class, invariants, required facts, critical features, structural atoms, hashes, sequencing and route-execution status. |
| `cases/CF-001.txt` … `cases/CF-060.txt` | The 60 crafted inputs, exact bytes, UTF-8, LF endings. |
| `README.md` | This file. |

The authoring table is `tools/evaluation/author_confirmation.py`; `--check` proves
the frozen files still match it byte for byte.

## Balance

| Route | Core | Adversarial | Total |
|---|---:|---:|---:|
| Spelling | 8 | 0 | 8 |
| Full Correction | 8 | 2 | 10 |
| Rewrite & Polish | 8 | 1 | 9 |
| Dictation Cleanup | 8 | 0 | 8 |
| Notes from prose | 8 | 0 | 8 |
| Edit existing notes | 8 | 1 | 9 |
| Professional Tone | 8 | 0 | 8 |
| **total** | **56** | **4** | **60** |

Length profiles: `ordinary` 43, `short` 10, `near-budget` 4, `overflow` 3.
Good/repair mix: `already-good` 10, `repair-needed` 40, `mixed` 8,
`not-applicable` 2 (the two unsupported selections).

Critical coverage includes meaning/negation/modality, facts and commitments,
voice/register, content-as-data, punctuation and fragments, Arabic/English RTL
code switching, names/numbers/dates, protected YAML frontmatter, whole wikilinks
and embeds, callouts, block ids, task markers, tables, URLs, code fences, XML
namespaces/attributes/entities/comments/CDATA, unsupported selections and
context overflow. Exact counts are in `manifest.json`.

## Route execution status

`SPELLING`, `FULL`, `REWRITE`, `DICTATION`, `EXISTING_NOTES` and `PROFESSIONAL`
are eligible once the execution gate opens. **`NOTES_PROSE` remains
`blocked_pending_owner_policy`**: the cases are authored and frozen, but the
exact-reconstruction contract currently refuses structural prose-to-notes output.
No substitute task, prompt or engine API is used to hide that product gap; the
owner's decision comes before execution.

The three `overflow` cases are structurally admitted by protection but are
expected to produce a typed context-overflow refusal with no replacement at the
frozen 8192-token slot. The two `unsupported` cases are expected to be refused by
protection with the original retained.

## Provenance and independence

* Every body is synthetic. Names, organisations, dates and URLs are invented.
* No owner writing, personal data, V1 content, development case or model
  completion appears in a case.
* `source_id` is `SRC-CF-NNN`, unique and distinct from every development id.
* The verifier re-reads the frozen development corpus, rebuilds its digest,
  rejects exact duplicates of a development body and rejects five-gram
  containment above `0.30`. It applies the same `0.30` limit within this corpus
  so one confirmation case cannot be a near-repeat of another. The current
  maxima are reported by the verifier.
* Repeats, near-budget rewrites and overflow blocks do not count as independent
  cases; repeats are stability checks only.

## Exact hashes

| Artifact | SHA-256 |
|---|---|
| Corpus digest | `5a725fa70aa27d59bb9c258defc362614317986af9fb19a5a7b468b492474acf` |
| Case-index digest | `7a3e0ec11f4b6c2be6a8b6ea03514d2203b24c4ea5875b87cb004a9fe99c8ae4` |
| Manifest file | `c50d12350e7a755cb858d92e822f72bec4ee3c91e1f51abc9179be88ee0cc337` |
| Development corpus | `3be6b65f7dd083a068b55ec92c212b78d0be3d2e2bbe7d7050bad08274569997` |
| Development manifest | `f11c8b42d0b4ebf418c15a4ce5b2032295e9745c67e3a9524941f8a5c38bfe0b` |

The corpus digest rule is the development-corpus rule: SHA-256 over the UTF-8
lines `{id}\t{route}\t{expected_outcome}\t{input_sha256}\n` in manifest array
order. The case-index digest is SHA-256 over
`{id}\t{source_id}\t{input_sha256}\n` in the same order.

## Verify

No model, network or native surface:

```bash
python tools/evaluation/verify_confirmation.py --json
cargo run -q -p stet-v2-engine --example eval-corpus-v2 --locked -- verify fixtures/eval-confirmation-2026-10-18
python -m unittest discover -s tools/evaluation/tests -v
```

Structural admission at freeze: 60 cases, 0 integrity problems, 0 unmet
expectations, 58 admitted and 2 typed protection refusals (`CF-016`, `CF-044`,
`UnsupportedSyntax`). This is a mechanical property of the fixtures, not a
semantic result.

## Later execution and blinding

After the execution gate opens, run the frozen corpus through the product engine,
then build blinded A/B packages with `tools/evaluation/blind_pairs.py`. Raters
receive only the public directory; the sealed mapping stays with the custodian.
`tools/evaluation/analyze_pairs.py` reports paired counts and a case-resampled
95% bootstrap interval, keeps critical failures separate and **never declares a
winner**. Human preference, ties and disputed critical adjudication remain owner
work. If the confirmation set is used to change a candidate, it becomes
development data and a new held-out set is required.
