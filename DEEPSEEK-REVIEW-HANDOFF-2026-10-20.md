# Independent review handoff — DeepSeek takeover, 2026-10-20

> Historical review assignment. Its completion and build claims belong to the
> 2026-10-20 snapshot. Start current work at [docs/README.md](docs/README.md),
> [STATUS](docs/STATUS.md) and [TODO](docs/TODO.md); keep this as provenance.

## Status

| Item | Value |
|---|---|
| Repository | `D:/Projects/Software/Stet v2` |
| Branch | `codex/stet-deepseek-handoff-2026-10-20` |
| HEAD | includes code fix `d1c51f3`; this document is the latest docs commit |
| Baseline | `687bead` (inherited handoff commit) |
| Review range | `687bead..HEAD` — 12 commits including this handoff; use `git diff --stat` for the current total |
| Worktree | clean (`git status --porcelain` empty) |
| Current gate | 57 Rust suites / 935 passed / 0 failed / 19 ignored; 180 frontend tests; strict Clippy, fmt, release clean |
| Tooling gate | 52 Python evaluation-tool tests pass |
| Ship status | **No release, model winner, default, signature, or clean-machine acceptance claim** |

This document is a **review charter**, not a completion claim. The authoritative
requirement matrix is `docs/evidence/deepseek-completion-2026-10-20.md`; the
authoritative open-work list is `docs/TODO.md`.

## Reviewer role and guardrails

Review independently and read-only by default.

- **Do not** delete or move files. Do not use `rm`, `del`, or direct unlink.
- **Do not** open the candidate installer, install, sign, publish, or contact a
  backend. No network inference is needed.
- **Do not** re-run the H3 inference campaigns; they are expensive CPU runs and
  the raw results are already preserved.
- **Do not** use any `sealed/mapping.json` to rate pairs. The sealed mapping is
  for the custodian and for audit checks only. Reviewers may verify its hashes and
  coverage, but must not treat it as rater input.
- Use a new scratch directory for any probe. Do not edit `.runtime` evidence in
  place; preserve original logs.
- If a claim fails, report it with the exact command and output. Do not silently
  fix it unless the handoff owner asks for a repair.

## Read first

1. `docs/evidence/deepseek-completion-2026-10-20.md` — requirement ledger,
   H0–H8 receipts, owner gates.
2. `docs/STATUS.md` — current takeover paragraph; older sections are historical.
3. `docs/TODO.md` — open tasks by phase.
4. `docs/evidence/h3-confirmation-2026-10-20.md`,
   `h3-development-2026-10-20.md`, `h4-capture-2026-10-20.md`,
   `h6-update-2026-10-20.md`, `h7-release-2026-10-20.md`.
5. `docs/contracts/EVALUATION-PLAN.md` and `tools/evaluation/README.md` for the
   evaluation contract, including the `not_executed` exclusion rule.

## Commit map

| Commit | Subject | Main scope |
|---|---|---|
| `12ac8c0` | feat: verify downloads, sampling and model screen | H1/H2 downloads, sampling preset, small-model probe |
| `bca6dff` | feat: complete capture, update and evaluation handoff | H4 fallback, H6 update, H3 evaluation, docs |
| `923327e` | fix: address final audit receipts and relaunch guard | H8 audit fixes, relaunch guard |
| `c3de320` | fix: refresh H7 candidate and audit receipts | H7 candidate, notices |
| `37fb037` | fix: finalize audit counts and relaunch guard test | gate counts, guard test |
| `ec331d6` | docs: close final audit residual findings | docs/H8 residuals |
| `1bed4a6` | docs: close H8 audit and owner gate list | final ledger/TODO |
| `4139709` | fix: exclude not-executed pairs from H3 analysis | `analyze_pairs.py` + test |
| `8d21b60` | docs: record H3 worksheet and exclusion rule | STATUS/TODO/ledger/contract/README |
| `37bdbc7` | docs: add independent review handoff | this document |
| `d1c51f3` | fix: repair review, tray and backend regressions | close-to-tray, `llama.exe serve`, clipboard skip, live apply controls |

The inherited work began with 29 dirty paths. A snapshot of those 36 files
(including supporting files) was verified 36/36 against
`.runtime/deepseek-handoff-2026-10-20/inherited-wip-01/manifest.json` at the start
of this takeover. That receipt is evidence of preservation, not of correctness.

## Evidence map

| Phase | Runtime evidence | Documentation |
|---|---|---|
| H0/H1 | `.runtime/deepseek-takeover-2026-10-20/H1/` | ledger H0/H1 receipts |
| H2 | `H2/` (`ling-smoke-01`, `qwen2b-*`, `qwen4b-*`, `qwen2b-full-01`) | `development-screen-2026-10-20.md` |
| H3 | `H3/development-01`, `H3/confirmation-01`, `H3/confirmation-02`, `H3/blind-route-02` | `h3-*.md` |
| H4 | `H4/` (`gate9-*`, `native-tests-*`, `clippy-*`, `finish-check-*`) | `h4-capture-2026-10-20.md` |
| H5 | `H5/dev-preview-01.json` (browser mock only) | `UI-CONTRACT.md`, `OWNER-VERIFICATION.md`, p6 report |
| H6 | `H6/` (frontend, host tests, CLI tests, check logs) | `h6-update-2026-10-20.md` |
| H7 | `H7/`, `H8/package-02.log`, `target/packaging-2026-10-20b/stage-0.1.0/` | `h7-release-2026-10-20.md` |
| H8 | `H8/final-gate-04/`, `H8/audit-02`, diffcheck/guards/verify logs | ledger H8 section |

The final Rust gate is `H8/final-gate-04/` (`fmt.log`, `tests.log`,
`clippy.log`, `diffcheck.log`). Counts: 57 suites, 934 passed, 0 failed,
19 ignored; the added relaunch-guard test is present.

## Review claims and how to falsify them

### 1. Repository and gate integrity

Run from the repo root:

```bash
git status --porcelain
git log --oneline 687bead..HEAD
git diff --name-only 687bead..HEAD
cargo fmt --all -- --check
cargo test --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --release --workspace --locked
python -m unittest discover -s tools/evaluation/tests -v
node crates/stet-desktop/web/tests/run.mjs
git diff --check
```

Expected: clean tree; 11 commits; 57 suites / 935 passed / 19 ignored; 52 Python
tests; 180 frontend tests; all gates exit 0. Counts can differ only if the
environment skips or adds ignored/live tests; record the actual numbers rather
than forcing a match.

**Specific risk:** the 934-test Rust gate predates commits `4139709` and
`8d21b60`, which touch Python tooling and docs only. Confirm with
`git diff --name-only 1bed4a6..HEAD` that no Rust/frontend source changed after
the gate. If Rust source differs, the gate is stale.

### 2. H3 `not_executed` exclusion

The claim: pairs where either side is `not_executed` are excluded from
preferences, dimensions, and critical denominators; they are still required in
`ratings.jsonl`; the report records `execution`.

Check:

- `tools/evaluation/analyze_pairs.py`: the skip occurs after schema validation
  and before preference/dimension/critical accumulation.
- `tools/evaluation/tests/test_evaluation_tools.py`:
  `test_analysis_excludes_pairs_with_a_not_executed_side`.
- Real-package smoke receipt:
  `.runtime/deepseek-takeover-2026-10-20/H3/smoke-analysis-ling-full.json`
  should show `execution.comparable_pairs = 30`,
  `execution.not_executed_pairs = 150`, each candidate-pair comparison at 10
  cases, and no winner.

Try to falsify:

```bash
python tools/evaluation/analyze_pairs.py \
  --pairs .runtime/deepseek-takeover-2026-10-20/H3/blind-route-02/ling/full/public/pairs.jsonl \
  --ratings .runtime/deepseek-takeover-2026-10-20/H3/smoke-ratings-ling-full.jsonl \
  --mapping .runtime/deepseek-takeover-2026-10-20/H3/blind-route-02/ling/full/sealed/mapping.json \
  --manifest .runtime/deepseek-takeover-2026-10-20/H3/blind-route-02/ling/full/public/blind-manifest.json \
  --sealed-manifest .runtime/deepseek-takeover-2026-10-20/H3/blind-route-02/ling/full/sealed/sealed-manifest.json \
  --bootstrap 200 --seed 20261018 --out review-ling-full.json
```

Use a new output path; `analyze_pairs.py` refuses to overwrite an existing file.
The smoke ratings are synthetic tie/N/A, not human judgments. Do not present
them as a result; they only exercise the exclusion.

### 3. H3 worksheet and blind packages

- `H3/blind-route-02/index.html` links 21 packages and `RATING-GUIDE.md`.
- Each `public/worksheet.html` is self-contained and embeds only the public
  package (`pairs`, manifest), never the mapping.
- 515 comparable pairs; 3,265 auto-filled pairs; each package exports 180 rows
  with `pair_id`, `case_id`, `preference`, `a`, `b`, `notes` and the template
  field order.
- Pairs with any `not_executed` side are fixed to tie with all six dimensions
  `not_applicable`; the rater cannot edit them.
- No human ratings exist yet.

Falsify:

```bash
python - <<'PY'
import json, glob
for p in sorted(glob.glob('.runtime/deepseek-takeover-2026-10-20/H3/blind-route-02/*/*/public/pairs.jsonl')):
    rows=[json.loads(l) for l in open(p, encoding='utf-8')]
    cmp=sum(1 for r in rows if r['a_status']!='not_executed' and r['b_status']!='not_executed')
    print(p, len(rows), cmp)
PY
```

Total comparable must be 515. Check a worksheet in a browser and confirm the
export has 180 rows, the excluded rows are tie/N/A, and no `candidate_a` /
`candidate_b` / mapping content appears in the public HTML. The worksheet uses
browser local storage; treat that as convenience, not a security boundary.

**Specific risk:** `analyze_pairs.py` requires a rating row for every pair, so the
worksheet's auto-fill is necessary. If a rater edits `ratings.jsonl` by hand and
omits excluded rows, analysis refuses coverage. That is intended.

### 4. H3 inference counts

Claims: 63 development runs (42 completed / 21 expectation-failed), 21 blind
packages, 3,780 pairs, seed `20261020`; Qwen4B baseline stopped at CF-048, with
12 cases `not_run_due_to_early_stop`; no human ratings.

Check the confirmation doc tables against `H3/development-01/*/run.json` and
`H3/confirmation-01/*/run.json`. Spot-check the early-stop logs, not every run.
The CF-048 HTTP failure is a backend/transport issue, not a model verdict; do not
count it as a loss. The 12-case exclusion must remain explicit until diagnosed.

### 5. H4 production fallback

Claim: production `NativeSession::capture` reaches
`decide_clipboard_fallback`; one Ctrl+C chord; snapshot/readiness, foreground and
process-lifetime revalidation; post-copy snapshot; exactly one Unicode text; one
witness; agreement on hwnd/pid/range/document/runtime id/control signature/copied
slice; guarded restore; `observe_fallback` revalidates; 153 native unit tests,
23 integration tests, 4 gate9 cases.

Check `crates/stet-native/src/transaction.rs`, `sidecar.rs`, `inject.rs`,
`clip.rs` and `crates/stet-uia/src/uia.rs`. Confirm there is no retry or alternate
chord and no unconditional restore. Run the native tests if the environment
supports them; live clipboard tests remain intentionally ignored.

**Do not** treat scripted sidecar tests as live provider/input acceptance.

### 6. H6 installed update

Claim: install root derives only from `<root>\versions\<version>\...`; installed
version comes from the pointer; a non-installed build has no update authority;
verification uses `VerificationPolicy::release()` and fails closed without a key;
all four companion executables are required; install consumes only the in-session
verified `StagedUpdate`; rollback/recover/restart are explicit; relaunch waits for
the old host and releases the profile lease.

Check `crates/stet-desktop/src/update_ui.rs`, `state.rs`, `main.rs`,
`crates/stet-update/src/bin/update-tool.rs`, and the update tests (167 update
tests, 5 update-state tests per the ledger). Confirm no production key or feed is
compiled. Temporary-root rehearsals are not clean-machine acceptance.

### 7. H7 candidate

Claim: one unsigned candidate at
`target/packaging-2026-10-20b/stage-0.1.0/`:

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `stet-v2-0.1.0-x64-unsigned.exe` | 5,719,336 | `bb9e40c21a9a99ae7a9839eeb34a85bab8bcaf535ddb1fd285745472098575c8` |
| `stet-v2-0.1.0.zip` | 6,354,970 | `71cd202132d1c19b41f174375cd10d204209816edf412276e2ae568088c7709c` |

The payload manifest lists 7 files; four executable digests match the fresh
release binaries; notices cover 324 packages; guards 9/9; `-VerifyOnly` writes
nothing. The candidate is unsigned, not installed, not launched, and not a
release.

Falsify with `sha256sum`/`Get-FileHash` and compare the payload manifest. Do not
run the installer. Confirm the notices inventory hash is the packaged one
(`H8/package-02.log`), not the earlier `H7/notices-02` inventory.

### 8. H5 and owner gates

Only browser-mock evidence exists for the update controls (`H5/dev-preview-01.json`).
There is no real native journey, startup registration, OSD paint/focus, hardware
input, live provider, key/feed, signing, or clean-machine observation. Do not
grade those as passes because automated tests pass.

### 9. Documentation consistency

Check that `STATUS.md`, `TODO.md`, the ledger, `EVALUATION-PLAN.md`,
`tools/evaluation/README.md`, and the H3/H4/H6/H7 evidence docs agree on:

- 515 comparable / 3,265 auto-filled;
- no human ratings;
- `not_executed` exclusion and `execution` counts;
- 935 Rust / 52 Python / 180 frontend tests;
- H7 candidate hashes and unsigned status;
- owner gates remaining.

Older `STATUS.md` sections are explicitly historical; do not treat their older
build hashes or test counts as current. If a current sentence contradicts a
receipt, report it.

### 10. Post-handoff UI fix pass (`d1c51f3`)

Owner testing after the first handoff reported tray/F9 failures, a misaligned
warning, `llama.exe` rejection, clipboard-refusal on `DataObject`, and template
chips changing defaults instead of the proof. The fix pass is documented in
`docs/evidence/handoff-ui-fixes-2026-10-20.md`; review it separately from the
earlier H0–H8 claims.

Falsify the fixes:

- **Close-to-tray:** close the window, confirm the process survives and the
  `main` HWND still exists but is hidden; reopen via tray and via F9.
- **Shortcuts:** confirm F9 produces a review from a real editor selection, not
  just that the footer lists the binding.
- **Alignment:** inspect `.action-reason` padding and the rendered review.
- **Unified backend:** run the ignored pinned-probe/full-smoke against
  `llama.exe`; confirm `serve --help`, `serve --list-devices` and a real load.
- **Clipboard:** seed a registered `DataObject` format (49161) plus text, then
  confirm Copy corrected / Replace are no longer refused. The helper
  `stet-v2-clipboard.exe` must be rebuilt; a desktop-only build leaves the old
  strict helper.
- **Live apply:** click a template chip and change the Correction control on a
  live proof; both must send `rerun` and must not send
  `template_select`/`strength_select`. Settings · Writing remains the defaults
  owner.
- **Change menu:** click a changed span on an eligible proof; the menu must open
  (same for right-click / `Shift+F10`).

**Risk:** the H7 packaged candidate predates `d1c51f3`. Its hashes are still
valid for the old bytes, but it must not be presented as the current build.
Rebuild and repackage before any release or clean-machine test.

## Known gaps and residual risks

1. **No H3 human ratings.** The worksheet is ready; no preference or critical
   adjudication exists. No winner/default can be inferred.
2. **CF-048 unresolved.** Qwen4B stopped at CF-048; 12 cases remain
   `not_executed`. The exclusion is principled but leaves a coverage gap.
3. **H4 live provider untested.** Scripted sidecar/clipboard coverage only.
4. **H5 native journeys untested.** Browser/mock evidence only.
5. **H6 no production key/feed.** Installed-layout updates and acquisition are
   not qualified; release policy fails closed.
6. **H7 unsigned and uninstalled.** Authenticode and clean Win10/11
   install→update→rollback→uninstall remain owner gates.
7. **Relaunch guard coverage.** The symlink/reparse and out-of-version canonical
   branches are coded/reviewed; only the non-regular-file branch has a test.
8. **Final gate scope.** The 935-test Rust gate and 180 frontend tests are on
   the current tree; the H7 packaged candidate is older and must be rebuilt.
9. **Worksheet local storage.** Progress is browser-local; exporting is the
   only durable output. Do not treat saved progress as evidence.
10. **Sealed mapping.** Do not open it while acting as a rater; use it only for
    hash/coverage audit.
11. **Physical tray/copy/menu checks.** The shared `show` path, native clipboard
    policy and live-apply rerun are tested, but a physical tray click, a real
    `Copy corrected` click and a click on a diff span remain owner checks.
12. **H7 candidate superseded.** The unsigned package at
    `target/packaging-2026-10-20b/` predates `d1c51f3`; do not release it.

## Owner gates (do not mark complete)

- H3: rubric ratings, sealed mapping release, pair analysis, critical
  adjudication, CF-048 diagnosis or explicit exclusion.
- H4: live provider / physical Ctrl+C / hardware-observed fallback.
- H5: real native journeys, startup and OSD registration.
- H6: production trust key/feed, acquisition, async cancel, installed-layout
  rehearsal.
- H7: Authenticode, clean Win10/11 install/update/rollback/uninstall, publication.
- P7: consented owner-profile import and unchanged-V1 rollback rehearsal.

## Expected review output

Return a compact report:

1. **Verdict per area** — pass / fail / unverified, with the exact command or
   file read that supports it.
2. **Findings** — severity (blocker, high, medium, low), file:line, observed
   behavior, expected behavior, and the smallest evidence command.
3. **Documentation corrections** — stale, overstated, or contradictory claims.
4. **Gate table** — actual counts and exit codes, not asserted ones.
5. **Blockers to owner acceptance** — only real blockers, separated from
   coverage gaps.

Do not make code changes during the review unless explicitly asked. The goal is
an independent, evidence-backed verdict on the handoff, not a second
implementation pass.
