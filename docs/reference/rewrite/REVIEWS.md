# Reviews — second opinions and their verification

> Status: `DRAFT` — in progress (2 of 4 reviewers returned at time of writing).
> Purpose: record the independent reviews, and — more importantly — **which of
> their claims were independently verified, corrected, or rejected**. A review is
> an input, not authority; this file is where that distinction is made explicit.
>
> **Advisory, not authority.** Nothing in `reviews/` overrides `DECISIONS.md`.

---

## 1. Reviewers

| Reviewer | File | Lens | Status |
|---|---|---|---|
| Muse Spark 1.3 | `review-muse.md` | Architecture, alternatives, framework choice | **complete** |
| Gemini 3.8 Flash | — | Correctness / ship-risk | **FAILED** — 429 quota exhausted before writing; replaced by `ReviewCorrectness` |
| GLM 5.3 Flash | `review-glm.md` | Product, prompts, settings, evidence quality | running |
| (replacement) | `review-correctness.md` | Correctness / ship-risk | running |

## 2. Verified claims (checked against V1 source, not accepted on assertion)

| Claim | Origin | How checked | Verdict |
|---|---|---|---|
| Specs 02 and 06 contradict each other on the pre-capture "instant shell" | Muse §6.1 | `02-core-pipeline.md:791` marks `_show_capturing_shell` **TRANSLATE** ("instant-shell UX is the product win"); `06-capture-defect.md:200` requires it **DROPPED** ("it is the very thing that can steal the foreground mid-capture") | **CONFIRMED** — resolved in §3 |
| The low-level keyboard hook is a no-op skeleton, not the live hotkey trigger | Muse §6.2 | `install_keyboard_hook`/`install_winevent_hook` are referenced **only** in `linkprobe.rs:54-60` (taking the function address, not calling it) and `tests/lab.rs:101-120`. Zero production call sites. `RegisterHotKey` via `hotkey_host.rs` is the live path | **CONFIRMED** |
| `panic = "abort"` will kill the process (and global hotkeys) on any live-path panic | Muse §3.3, spec 04 R-2 | `crates/Cargo.toml:9-10` sets `panic = "abort"` under **`[profile.dev]` only**. There is **no `[profile.release]`**, so shipped builds use Rust's default (`unwind`) | **PARTIALLY CORRECTED** — the risk is real for dev builds and does not apply to release. Still worth removing `unwrap`s on the live path, but it is not a ship-blocker |
| `looks_like_prose` and `contains_meta_commentary` have no callers | Muse §6.9 | `grep` across `stet/` returns only their definitions (`text_utils.py:318`, `:351`) — no call site anywhere | **CONFIRMED dead** — do not port (supports spec 01 §5's `UNVERIFIED` flag) |
| The UIA broker is called in-process despite being described as out-of-process | spec 04 R-1 | `capture_agent.rs:666` calls `stet_uia_broker::handle_broker_request(&req)` directly; no `Command::new` anywhere in `crates/` | **CONFIRMED** (independently verified by Main) |
| `tfs_z` is never sent to llama.cpp | spec 03 §2.2 | `model_manager.py:2212-2216` comment states it is deliberately omitted; the UI knob is constructed then hard-disabled (`settings_pages.py:1496-1505`) | **CONFIRMED** |
| 11 Rust modules are dead but tested | spec 04 | Consistent with the crate inventory; not independently re-run by Main | accepted as reported |

### Rejected / do not trust

- **A wave-1 agent's proposed 12-item citation "correction" pass is wrong.**
  It proposed changing `constants.py` prompt line numbers (e.g. Professional Tone
  179→178, Full Correction 369→368). Direct check: `constants.py:354` = `"Correct
  every clear spelling or typing error."`, `:370` = `"Correct the text completely
  without stylistically rewriting it."`, `:385` = `"Rewrite and polish…"`,
  `:166` = `"Turn the dictated content…"`, `:180` = `"Rewrite the content as clear,
  concise workplace communication."`, `:193` = `"Rewrite the content in precise,
  formal academic prose."`, `:207` = `"Convert the content into clear Markdown
  notes."`. **The original numbers were correct and the "corrections" were
  off-by-one.** Any line numbers from that agent's draft correction list should be
  treated as suspect.

## 3. Resolved: the pre-capture shell (P0 contradiction)

Both specs are right about different things, and the conflict is real:

- **06 is right on mechanism.** The captured evidence (`specs/06` §"repro") shows
  press 1 with the shell still mapping (`capturing shell in 10ms`, no `first_paint`)
  returning `chars=0` in 955 ms, then press 2 — with no shell in flight — returning
  1292 chars in 267 ms. The shell's map is what can re-take the foreground while the
  capture worker is restoring it.
- **02 is right on product feel.** A panel that appears only after capture completes
  feels slower.

**Resolution (recorded as D-V2-05):** the pre-capture shell is **DROPPED**. The
ordering invariant "capture before any Stet window takes foreground" is a hard
precondition, not best-effort. The perceived-latency loss is recovered *after*
capture, not during it.

**The safe pattern already exists in the codebase.** `SilentCorrectionOSD` uses
`Qt.Tool | FramelessWindowHint | WindowStaysOnTopHint` **plus
`WA_ShowWithoutActivating`** (`osd.py:36-45`), and it has never been implicated in a
capture failure. Any progress affordance shown during capture must use that proven
non-activating flag set — never `_show_window(..., activate=False)` on the panel,
which is `WA_ShowWithoutActivating`-less and therefore still steals focus.

## 4. Where the reviews disagree with the specs (pending reconciliation)

Carried forward to `PLAN-V2.md`; each needs an explicit accept/reject there.

| # | Reviewer position | Spec position | Main's disposition |
|---|---|---|---|
| 1 | Single host process; no daemon (Muse §3) | agrees (spec 04 §3.3) | **Accept** — and adopt Muse's sharper argument: V1 *had* a daemon and still hung, because the hang is at the COM boundary. Isolate the fault, not the layer |
| 2 | `iced` as UI framework, `Slint` runner-up (Muse §4) | spec 09 deferred the choice | **Accept as candidate** — requires the §4.5 spike before commitment; 09's §7 requirements are the acceptance test |
| 3 | `stet-server` must not depend on `stet-config`; invert to `ServerParams` (Muse §6.4) | spec 04 §3.4 has the dependency | **Accept** — config is the highest-churn schema; the supervisor should not recompile its interface per knob |
| 4 | `stet-error` types-only; move `prompt_summary` to `stet-core` (Muse §6.6) | spec 04 folds redaction into `stet-error` | **Accept** — a leaf crate that accumulates behaviour stops being a leaf |
| 5 | Wire the 12 dead modules in defect order, **foreground gate first** (Muse §6.5) | spec 04 lists them as "KEEP + WIRE UP" | **Accept** — the H1 fix is wiring step one, not twelve |
| 6 | Keep `RegisterHotKey` as sole trigger; hook observes modifier state only (Muse §6.2) | spec 04 R-8 says hook becomes the trigger | **Accept Muse** — verified above: the hook is unproven, `RegisterHotKey` is the working path |
| 7 | The `truncated` flag reported by the bench harness is a false positive | not previously stated | **Accept — verified by Main**; see `bench/chunking/RESULTS.md` §5.1 |

## 5. Citation audit — resolved (this is the important part)

Three different agents made **contradictory** claims about the same line numbers, so
I checked all of them against `stet/constants.py` directly. Ground truth:

| Symbol | Correct line | Claimed by | Verdict |
|---|---:|---|---|
| `"correction_temperature": 0.0` | **257** | TemplateSpec's "correction" said 305→257; spec 07 shipped 305 | **Both wrong.** Real value is 257. Fixed in spec 07 |
| `"Correct every clear spelling or typing error."` | **354** | spec 07: 351-367; TemplateSpec proposed 354 | spec 07 was approximately right; 354 is exact |
| `"Correct the text completely…"` | **370** | spec 07: 368-382 | off by 2 |
| `"Rewrite and polish…"` | **385** | spec 07: 383-402 | off by 2 |
| `"Turn the dictated content…"` | **166** | spec 07: 163-178 | off by 3 |
| `"name": "Professional Tone"` | **178** | spec 07: 179; TemplateSpec proposed 178 | **TemplateSpec was right** |
| `"name": "Academic & Scholarly"` | **191** | spec 07: 193; TemplateSpec proposed 191 | **TemplateSpec was right** |
| `"name": "Notes Assistant"` | **205** | spec 07: 207; TemplateSpec proposed 205 | **TemplateSpec was right** |
| `"hallucination_threshold": 0.45/0.75/0.97/1.0` | **364 / 379 / 398 / 404** | spec 07 wrote 354-366 | **Wrong**; corrected in spec 07 |
| `stet/core/constants.py` (a path cited by spec 03) | does not exist | spec 03 Sources block | **Wrong** — it is `stet/constants.py`. Fixed |

**The lesson worth carrying:** of three independent agents, all three got some line
numbers wrong, and two of them "corrected" numbers that were already right. Line
numbers in a 400-line constants file drift under edit and are unreliable evidence.
**Quote the distinguishing string; treat the number as a hint.** Every spec already
carries both — which is why these were all resolvable. This is why the project's own
convention (§9 of `INDEX.md`) requires the quote, not just the citation.

## 6. GLM review — findings accepted

`review-glm.md` (543 lines). Substantive findings, and what was done:

| Finding | Disposition |
|---|---|
| `typical_p` is **live** (sent at `model_manager.py:2211`, `:2445`), yet spec 03 listed it DROP | **ACCEPTED — my error.** Verified and corrected in `03-ui-inventory.md` §2.3 with a visible correction note |
| Chat-hardware MERGE **regresses** `chat_use_separate_model = True` users | **ACCEPTED.** MERGE redefined to *shared by default with opt-in override* — see `03-ui-inventory.md` §2.3 |
| Chat-key duplicate counts disagree across specs (30 vs 31 vs 34) | **ACCEPTED.** Set difference of `DEFAULT_CONFIG` gives the truth: **32 of 36** `chat_*` keys duplicate a base knob. Fixed in spec 00 and spec 03. The 4 genuine non-duplicates are `chat_keep_loaded`, `chat_mode`, `chat_thinking_enabled`, `chat_use_separate_model` |
| 8 citation errors in spec 07 (line numbers) | **PARTIALLY ACCEPTED** — see §5. Some were right, some wrong |
| `03-ui-inventory.md` cites a nonexistent `stet/core/constants.py` | **ACCEPTED** — fixed |
| "ChatParametersPage / make_scrollable_page are dead" is not claimed by any spec, and both are alive in V1 | **ACCEPTED.** That claim was made by an *earlier* agent's metric and correctly rejected. Confirmed: `make_scrollable_page` is called at `settings_pages.py:204`, `ChatParametersPage` is instantiated at `:742`. No spec asserts otherwise |
| C13 (stability across repeats) is tautological at `temperature 0.0` | **ACCEPTED** — the eval rubric should drop or reinterpret it |
| Held-out `n=150` imposes a ~7-point minimum detectable effect, which breaks its own gate for small improvements | **ACCEPTED** — an eval-design fix, recorded for `eval/` |
| Proposal to cut the 17-criterion rubric to ~8 standing criteria | **ACCEPTED in principle** — 17 criteria with unjustified round-number thresholds will not get used. Recorded as an open item for `08-eval-harness.md` |

## 7. Open review questions Main could not settle

- **Accessibility.** Muse notes the framework ranking flips to Slint *first* if
  assistive-technology support is a release criterion rather than a nice-to-have.
  This is a **product decision for the user**, not a technical one, and it should be
  answered before the framework is committed.
- **Hybrid fallback tripwire.** Muse recommends the full rewrite 60/40, conditional
  on the framework spike passing. The user's mandate is unambiguous, so this is
  recorded as a tripwire, not a reconsideration.
