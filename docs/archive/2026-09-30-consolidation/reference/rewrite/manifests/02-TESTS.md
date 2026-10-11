# MANIFEST — tests and evaluation

> Status: `DRAFT`. Purpose: what happens to the 25,074-line V1 test suite, and what V2
> tests instead. Spec: `specs/05-test-map.md` (per-file detail); this is the summary
> contract.
>
> **The rule: do NOT port the test suite.** It encodes V1's structure. Tests are written
> from the specs, at the seams, asserting what a consumer observes.

---

## 1. V1 suite disposition (85 files, 25,074 LOC)

| Verdict | Files | LOC | What it means |
|---|---:|---:|---|
| **PORT** | 24 | 5,887 | The invariant is re-created as a Rust unit test |
| **PORT-DROP** | 10 | 3,888 | Part carries, part pins deleted behaviour |
| **MIGRATE** | 6 | 1,969 | Becomes a Rust integration test |
| **REPLACE** | 15 | 6,675 | Its *intent* moves to the new `eval/` harness |
| **DROP** | 45 | 12,638 | Qt construction, mock echo, source-text greps, dead-feature tests |

**The real asset is ~250 pure-logic invariants buried in three files:**
`test_url_masking.py` (870 L — masking round-trips, mangled-sentinel recovery, span
recovery), `test_chunking_edge_cases.py` (156 L — reassembly identity, word budget,
abbreviation merge), `test_protected_terms.py` (57 L). Everything else is scaffolding.

**Measured implementation-pinning that must not be reproduced:** 14 `inspect.getsource`
calls, 60 `read_text()` source greps, 220 `mock.assert_called*` assertions, 41
private-attribute equality asserts, 21 widget-index asserts. `test_crash_prevention.py` is
9 `getsource` calls asserting that a function "should use X". `test_update.py` greps source
for `"must NOT raise NameError"`.

---

## 2. Why the suite gave false confidence

**This is the lesson, not the cleanup detail.** 45 files were dropped, but more
importantly: **11 Rust modules sat fully green with zero callers** (`FINDINGS.md` F7), and
the live-matrix harness **passed a run where 1,280 words in produced 12 words out**
(`FINDINGS.md` F6).

A test suite that asserts *implementation* rather than *observable outcome* cannot detect
either failure. The rule that follows:

> **A test must fail if the behaviour a user depends on breaks.** If the assertion would
> still pass after the feature is deleted, it is testing nothing.

Applied concretely, V2 forbids asserting: source text, mock call counts, private
attributes, widget indices, or that a function "uses" another function.

---

## 3. V2 test targets

**≈300 gated Rust tests.** Split by crate, each defending a named invariant:

| Target | Focus |
|---|---|
| `stet-core` (pure) | Hotkey parse/diff, busy gate, modifier-cap and sticky-key reconciliation, circuit breaker, focus classification (`classify_foreground` is **live** — verified), fingerprint verification, commit idempotency |
| `stet-llm` | **Masking round-trips and sentinel survival** (the F1 gate), prompt framing incl. "a template applied to a question is transformed, not answered", extraction/cleanup, newline fitting, terminal punctuation |
| `stet-llm` (context) | Token counting + the fit check (`D-V2-03` §4.1): tokenize-not-estimate, reserve output, `finish_reason == "stop"` asserted on every response |
| `stet-gguf` | KV parser on fixture files, context derivation `max(min(train,12800),2048)` |
| `stet-server` | argv builder, health/readiness, retry-once, timeout formulas — with a stubbed transport, no live model |
| `stet-config` | The importer tests in `manifests/01-MIGRATION.md` §6 |
| `stet-history` | JSONL shape, cap/prune, undo-token semantics, corrupt-line survival |
| `stet-os-win32` | Win32 wrappers; layout/link/smoke tests already exist (`tests/lab.rs` etc.) |
| Updater | **Adversarial** tests ported with the behaviour: HTTPS-only, redirect downgrade, `SHA256SUMS` mismatch, zip-traversal escape |

**Never in CI:** anything needing a live model or real hardware. That is `eval/`.

---

## 4. `eval/` vs `cargo test` — two different jobs

| | `cargo test` | `eval/` |
|---|---|---|
| Question | Is the **code** correct? | Is the **model** good? |
| Deterministic | Yes | No (model-dependent) |
| In CI | **Yes, always** | **Never** |
| Runs on | Any machine | Needs the model + hardware |
| Governed by | This file | `specs/08-eval-harness.md` |

Keeping them separate is what stops "the model had a bad day" from being recorded as a
code regression, and vice versa.

**Two corrections review required for `eval/`** (`PLAN-V2.md` §8): cut the 17 criteria to
~8 standing ones (most thresholds are round numbers with no derivation), and fix the
held-out-set arithmetic — `n=150` imposes a ~7-point minimum detectable effect, which
breaks the harness's own gate for small improvements. Also drop "stability across repeats"
at `temperature 0.0`: it is tautological.

---

## 5. The five regression gates that must pass before Python is deleted

From `PLAN-V2.md` §9, restated as tests because they are the ones that matter:

| # | Gate | Catches |
|---|---|---|
| 1 | **Masking parity** — every entry point masks the same set, including `protected_terms` | `FINDINGS.md` F1, the live bug in the user's own profile |
| 2 | **Typed capture outcomes** — each failure mode yields its own named variant, never `""` | F2/F3, the reported first-press bug |
| 3 | **No guard rejects output** — property test: output is never substituted with the input | `D-V2-02`; two V1 guards rejected *correct* output (F5) |
| 4 | **Context fit** — under-budget input = one request; over-budget = split; `finish_reason == "stop"` everywhere | Silent truncation, the failure class behind F6 |
| 5 | **Migration round-trip** — KEEP keys value-identical, dead keys absent, overrides preserved | `manifests/01-MIGRATION.md` §6 |

Each must **fail against V1** and pass against V2. That is what makes them gates rather
than assertions.
