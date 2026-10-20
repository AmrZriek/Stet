# H3 development comparison and structural finalist freeze — 2026-10-20

Status: development evidence. Semantic review and human preference are pending.
No default, winner or ship claim. The confirmation corpus was opened only after
this freeze, for the confirmation inference below.

## Method

- Frozen development corpus `fixtures/eval-2026-10-17` (48 cases, four runnable
  routes at freeze; current runner records every route it has). Spelling used the
  separately frozen `fixtures/eval-spelling-2026-10-18` (8 cases).
- Archived candidates `fixtures/prompt-candidates-2026-10-19` (25 arms,
  `prompt_candidates.py verify` passes; one known identical BASE-V1/V2 spelling
  collision).
- Models: Ling 3.0 tiny UD-Q4_K_XL, Qwen3.8 4B distill Q4_K_M, Qwen3.8 2B
  distill Q8_0. CPU-only, greedy frozen request.
- 63 `run-candidate`/`run` invocations (21 arms × 3 models), one process at a
  time. The evaluator records `automation_outcome` in each `run.json`: **42
  completed and 21 failed** (failed marks expectation/protocol failures, not a
  crash). Evidence: `H3/development-01/`.
- Per-case admission, protocol/marker refusals and literal changes were aggregated;
  no semantic scoring is implied by these counts.

## Structural finalist freeze (at most two per route)

| Route | Finalist A | Finalist B | Basis |
|---|---|---|---|
| Full correction | `DRAFT-F1` | `SOL-F1` | Fewer FULL refusals than baseline on Ling/Qwen4B; DRAFT preserves already-good FULL cases 3/3 on Ling |
| Rewrite | `DRAFT-R2` | `SOL-R1` | 8/8 admitted on all models; SOL keeps the already-good rewrite |
| Dictation | `DRAFT-D1` | `SOL-D1` | 7/7 admitted on all models; already-good dictation unchanged |
| Notes from prose | `SOL-N1A` | `DRAFT-N1` | 4/4 admitted on all models |
| Existing notes | `SOL-N1B` | baseline only | SOL-N1B still has 2/5/8 engine errors on Ling/Qwen4B/Qwen2B; no second candidate is safe to promote |
| Professional email | `SOL-P1` | `DRAFT-P1` | 5/5 admitted on all models |
| Spelling | `SOL-S1` | `BASE-V2-SPELLING` | Solo S1 admits 8/8 on Ling and 7/8 on Qwen4B; BASE-V2 falls to 6/8 and 4/8 |

The common baseline is the compiled production body for each route. “Finalist”
here means only that the arm advances to the independent confirmation run; it is
not a quality winner.

## Aggregate development results

`n` is the route case count; `admitted`/`refused`/`errors` are terminal statuses;
`already-good` is literal unchanged over the cases so labelled.

| Model | Arm | n | Admitted | Refused | Errors | Already-good |
|---|---|---:|---:|---:|---:|---:|
| Ling | builtin (48) | 48 | 43 | 1 | 4 | 3/6 |
| Ling | DRAFT-F1 | 15 | 14 | 0 | 1 | 3/3 |
| Ling | SOL-F1 | 15 | 13 | 0 | 2 | 1/3 |
| Ling | DRAFT-R2 | 8 | 8 | 0 | 0 | 0/1 |
| Ling | SOL-R1 | 8 | 8 | 0 | 0 | 1/1 |
| Ling | DRAFT-D1 / SOL-D1 | 7 | 7 | 0 | 0 | 1/1 |
| Ling | SOL-N1A / DRAFT-N1 | 4 | 4 | 0 | 0 | 0/0 |
| Ling | SOL-N1B | 9 | 6 | 1 | 2 | 1/1 |
| Ling | SOL-P1 / DRAFT-P1 | 5 | 5 | 0 | 0 | 0/0 |
| Ling | builtin spelling | 8 | 8 | 0 | 0 | 2/2 |
| Ling | SOL-S1 / BASE-V2-SPELLING | 8 | 8 | 0 | 0 | 2/2 |
| Qwen4B | builtin (48) | 48 | 39 | 1 | 8 | 3/6 |
| Qwen4B | DRAFT-F1 / SOL-F1 | 15 | 12 | 0 | 3 | 1/3 |
| Qwen4B | DRAFT-R2 / SOL-R1 | 8 | 8 | 0 | 0 | 1/1 |
| Qwen4B | DRAFT-D1 / SOL-D1 | 7 | 7 | 0 | 0 | 1/1 |
| Qwen4B | SOL-N1A / DRAFT-N1 | 4 | 4 | 0 | 0 | 0/0 |
| Qwen4B | SOL-N1B | 9 | 3 | 1 | 5 | 1/1 |
| Qwen4B | SOL-P1 / DRAFT-P1 | 5 | 5 | 0 | 0 | 0/0 |
| Qwen4B | builtin spelling | 8 | 7 | 0 | 1 | 2/2 |
| Qwen4B | SOL-S1 | 8 | 7 | 0 | 1 | 2/2 |
| Qwen4B | BASE-V2-SPELLING | 8 | 6 | 0 | 2 | 2/2 |
| Qwen2B | builtin (48) | 48 | 35 | 1 | 12 | 2/6 |
| Qwen2B | DRAFT-F1 / SOL-F1 | 15 | 11 | 0 | 4 | 1/3 |
| Qwen2B | DRAFT-R2 / SOL-R1 | 8 | 8 | 0 | 0 | 1/1 |
| Qwen2B | DRAFT-D1 / SOL-D1 | 7 | 7 | 0 | 0 | 1/1 |
| Qwen2B | SOL-N1A / DRAFT-N1 | 4 | 4 | 0 | 0 | 0/0 |
| Qwen2B | SOL-N1B | 9 | 0 | 1 | 8 | 0/1 |
| Qwen2B | SOL-P1 / DRAFT-P1 | 5 | 5 | 0 | 0 | 0/0 |
| Qwen2B | builtin spelling | 8 | 5 | 0 | 3 | 1/2 |
| Qwen2B | SOL-S1 | 8 | 5 | 0 | 3 | 1/2 |
| Qwen2B | BASE-V2-SPELLING | 8 | 4 | 0 | 4 | 1/2 |

## Findings

- **No arm is uniformly safe.** Qwen2B remains the weakest: 12 errors on the
  48-case baseline and 8/9 errors on `SOL-N1B` existing notes. Ling is strongest
  on admission and already-good preservation, but the Full route still has 4
  errors; Qwen4B has 8.
- **FULL refusals are mostly protocol/marker failures**, not admitted corruption.
  Qwen4B’s delimiter echo remains in the production baseline and in candidates.
  The H3 hardening arms previously showed the anti-injection line helps Qwen4B but
  was not part of this archived-arm freeze.
- **EV-012’s expected overflow is not reached by this runner.** It tokenizes to
  under 8192, produces a full 3-chunk answer and fails protocol for an END
  delimiter; the corpus expects `overflow_refusal`. This is an expectation
  mismatch in the frozen case/runner, recorded rather than hidden.
- **Candidate effects are route-specific.** DRAFT-F1 improves FULL on Ling and
  Qwen4B; SOL-R1 keeps the already-good rewrite; SOL-S1 is the stronger spelling
  archive arm. None of these counts measures meaning, tone or minimality.
- **Existing notes is not ready for a second candidate.** `SOL-N1B` fails heavily
  and `DRAFT-N1` had not been screened on that route before the freeze; it was
  included in confirmation as an exploratory second arm only.
- No behavior, prompt, sampler or default was changed from this screen.

## Confirmation

After this freeze the independent confirmation corpus
(`STET-EVAL-CONFIRM-2026-10-18`, 60 cases, SHA-256
`5a725fa70aa27d59bb9c258defc362614317986af9fb19a5a7b468b492474acf`) was used
for inference with the baseline and the frozen finalists on all three models.
Inference evidence: `H3/confirmation-01/`. Blinding is complete and a self-contained
rating worksheet is ready (`H3/blind-route-02/index.html`); rubric ratings are the
next owner step, and human preference and critical-case adjudication remain the owner
gate.
