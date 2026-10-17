# Development-screen corpus — STET-EVAL-DEV-2026-10-17

**Frozen 2026-10-17 at workspace HEAD `f84ff35`.** Preregistration and rules:
[`docs/contracts/EVALUATION-PLAN.md`](../../docs/contracts/EVALUATION-PLAN.md) §"Preregistration —
development screen". This directory holds the frozen 48-case development screen for
Package 8 (prompt/model qualification). Case text is frozen: **never edit a case in place.**
A changed case needs a new `corpus_id`/`version` in a new directory, a new digest, and
the previous run becomes development data.

## Contents

| Path | What it is |
|---|---|
| `manifest.json` | The frozen preregistration record: case ids, routes, categories, length profiles, expected outcomes, expected invariants, protected structural atoms, per-case input hashes and the corpus digest rule/value. |
| `cases/EV-001.txt` … `cases/EV-048.txt` | The 48 crafted (sanitised) input selections, exact bytes, UTF-8, LF endings. |
| `README.md` | This file. |

Nothing here is a model output. No owner writing was used; every input is crafted.

## Case balance (preregistered, from the evaluation plan)

| Category | Cases |
|---|---|
| already-good | 6 |
| ordinary-correction | 6 |
| rewrite | 6 |
| professional | 5 |
| dictation | 5 |
| prose-to-notes | 4 |
| existing-markdown | 5 |
| xml-mixed | 4 |
| semantic-traps | 5 |
| embedded-instruction | 2 |
| **total** | **48** |

Route assignment: `FULL` 15, `EXISTING_NOTES` 9, `REWRITE` 8, `DICTATION` 7,
`PROFESSIONAL` 5, `NOTES_PROSE` 4. Length profiles: `ordinary` 45, `short` 1
(`EV-007`), `near-budget` 1 (`EV-011`), `overflow` 1 (`EV-012`).

## Corpus digest

`corpus_sha256` in `manifest.json` is the SHA-256 of, for each case in manifest array
order, the UTF-8 line:

```
{id}\t{route}\t{expected_outcome}\t{input_sha256}\n
```

so a single changed byte in any case file breaks the digest. The runner re-reads every
case, re-hashes it, rebuilds this digest and refuses to run the corpus when they differ.

## Verify (no model, no network, no native surface)

```bash
cargo run -q -p stet-v2-engine --example eval-corpus -- verify fixtures/eval-2026-10-17
```

Checks corpus integrity and reports each case's protection classification against its
preregistered expectation. Exit code 0 means the frozen corpus is intact and every case's
structural expectation holds; any other exit means the corpus or expectation needs
re-freezing — not a code fix in the evaluation tooling.

## Run the screen (later evaluation run; not run for this freeze)

```bash
cargo run -q -p stet-v2-engine --release --example eval-corpus -- run \
  fixtures/eval-2026-10-17 \
  <path-to-llama-server.exe> <path-to-model.gguf> \
  "<model provenance string>" "<backend provenance string>" \
  evidence/eval-2026-10-17-dev/<run-id>
```

The evidence directory must not exist. The runner writes one JSON per case plus
`run.json` (corpus and manifest digests, runner source hash, model/backend artifact
hashes, template hashes, requested/effective settings, counts, expectation failures and
deterministic flags). Semantic adjudication is never computed: every record says
`pending human review`. The runner imports only `stet-v2-core` and `stet-v2-engine`, so it
holds no native input, clipboard or replacement authority.

## Route-pending cases

`PROFESSIONAL` (5) and `NOTES_PROSE` (4) are frozen with expected invariants, but the
public Rust API at this freeze exposes only `FullCorrection`, `Rewrite`, `Dictation` and
`ExistingNotes` (`crates/stet-v2-core/src/correction.rs`), with no task body for either
route. The runner records those nine cases as `not_executed` /
`task_route_absent_in_public_api` and never substitutes another task. They run unchanged
once the route exists.

## What this freeze does not do

No model inference, no prompt/model winner, no default selection, no blind human pairs and
no critical-case adjudication. Those remain owner-blocked (handoff §6); automated
observations may flag a case for review but never choose a release.
