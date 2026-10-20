# H3 confirmation inference and blind packages — 2026-10-20

Status: inference and blinding complete; **no human ratings exist**. No winner,
default or ship claim. The confirmation corpus is frozen and was used only after
the H3 development freeze.

## Corpus and identity

| Item | Value |
|---|---|
| Corpus | `STET-EVAL-CONFIRM-2026-10-18`, 60 cases |
| Corpus SHA-256 | `5a725fa70aa27d59bb9c258defc362614317986af9fb19a5a7b468b492474acf` |
| Manifest SHA-256 | `c50d12350e7a755cb858d92e822f72bec4ee3c91e1f51abc9179be88ee0cc337` |
| Runner | corrected `eval-corpus-v2` source `bc76aa1d…f112`; result scope is v2 development, not frozen-v1 |
| Models | Ling 3.0 tiny UD-Q4_K_XL; Qwen3.8 4B distill Q4_K_M; Qwen3.8 2B distill Q8_0 |
| Sampling | frozen greedy request; CPU-only |
| Evidence | `H3/confirmation-01/`; Qwen4B baseline retry `H3/confirmation-02/` |

## Inference counts (60 cases; route candidates execute 8–10, the rest out of scope)

| Model | Baseline admitted | Baseline refused | Baseline protocol/marker errors | Early stop |
|---|---:|---:|---:|---|
| Ling | 54 | 2 | 4 | none |
| Qwen2B | 46 | 2 | 12 | none |
| Qwen4B | 38 | 2 | 8 | **12 cases not run** |

One route run left a case unrun: Qwen4B `SOL-N1B` existing notes stopped at
CF-048 after 7 of 9 cases (`not_run_due_to_early_stop: 1`). Two other Qwen4B Full
runs ended with a CF-060 HTTP stop after all their route cases were accounted for
(no case unrun). All remaining candidate route runs completed without a stop.
Examples: Ling Full
DRAFT-F1 8 admitted/1 refused/1 error; Qwen4B Full DRAFT-F1 7/1/2; Qwen2B Full
DRAFT-F1 8/1/1; Rewrite and Dictation finalists 8–9 admitted on Ling/Qwen4B, 8 on
Qwen2B; Notes-from-prose SOL-N1A 8/0/0 on all three; Existing-notes
SOL-N1B 7/1/1 Ling, 2/1/5 Qwen4B, 0/1/8 Qwen2B; DRAFT-N1-existing 3/1/5 Ling,
0/1/8 Qwen4B and Qwen2B; Spelling finalists 8/0/0 Ling, 7/0/1 Qwen4B, 8/0/0
Qwen2B (SOL-S1).

### Critical harness limitation

Qwen4B’s baseline stopped twice at `CF-048` with `CF-048: Http` after 48 cases;
the same 12 later cases were marked `not_run_due_to_early_stop` on the retry. This
is a backend/transport failure, not a model verdict. Those pairs are preserved as
`not_executed` in the bundle and must not be counted as wins, losses or failures.
Completing them requires a runner that can resume/isolate a case or a backend
diagnosis, neither of which was invented here.

## Blind packages

21 packages: 7 routes × 3 models, seed `20261020`, under
`H3/blind-route-02/<model>/<route>/`.

- `public/`: `pairs.jsonl`, an unrated `ratings.jsonl` template (180 blank rows), `blind-manifest.json`, and a self-contained `worksheet.html`; no candidate identities or seed.
- `sealed/`: `mapping.json` and `sealed-manifest.json`; retained separately and
  never shown to raters.
- 180 pairs per package (3 candidates × 60 cases; out-of-route pairs carry
  `not_executed`). Total 3,780 pairs across 21 packages.
- Pair hashes are recorded in each public manifest; e.g. Ling Full
  `8d56fad6…c802`.

Candidate identities in the sealed mapping: baseline plus the frozen finalists
(DRAFT-F1/SOL-F1, DRAFT-R2/SOL-R1, DRAFT-D1/SOL-D1, SOL-N1A/DRAFT-N1,
SOL-N1B/DRAFT-N1, SOL-P1/DRAFT-P1, SOL-S1/BASE-V2-SPELLING per route). The public
package contains no mapping.

## Rating worksheet

`H3/blind-route-02/index.html` links one self-contained worksheet per public
package (`public/worksheet.html`) and a `RATING-GUIDE.md`. The worksheet shows the
source, invariants, required facts, critical features, structural atoms and A/B
outputs, records the six dimensions, unnecessary edits, critical flags, evidence,
preference and notes, saves progress in local storage, and exports the canonical
`ratings.jsonl` shape. Pairs with either side `not_executed` are fixed to
tie/N/A and need no rating.

Coverage: 515 comparable pairs and 3,265 auto-filled pairs across 21 packages.
No human ratings exist yet. `analyze_pairs.py` now excludes any pair with a
`not_executed` side from preferences, dimensions and critical denominators and
reports the counts in an `execution` block; a unit test covers the exclusion and a
smoke run on `ling/full` reported 30 comparable / 150 excluded.

## What remains

- Owner rubric ratings in each `ratings.jsonl` (correctness, minimality, meaning,
  tone, scope, structure, protected text, no-invention; plus critical flags) using
  the worksheet. Freeze ratings, release the sealed mapping, and run
  `analyze_pairs.py`; do not average critical failures into preference.
- Human adjudication of critical cases (injection, marker loss, delimiter echo,
  no-op/placeholder admissions, unnecessary edits) and any default choice.
- The Qwen4B CF-048 early stop must be diagnosed or those 12 cases explicitly
  excluded with the limitation stated.
