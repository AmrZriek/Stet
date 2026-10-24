# FINDINGS — verified defects in V1

> Status: `DRAFT`. Purpose: one place listing every **verified** defect found during
> the rewrite audit, with severity, the evidence, and the V2 fix. Specs describe
> intended behaviour; this file describes what is *actually broken*.
>
> Only defects confirmed against the V1 source are listed. Claims from agents that
> failed verification are excluded (see `REVIEWS.md` §5).
> V1 = `v1.5.0` @ `25c02a7`.
>
> **Severity:** `S1` = user-visible wrong behaviour or data loss · `S2` = user-visible
> in some conditions · `S3` = maintenance/architecture cost with no current symptom.

---

## F1 [S1] `protected_terms` is silently ignored on three of four code paths

**The defect.** The user's configured protected terms (proper nouns, brand names,
`C++`-style tokens) are masked on the **patch path only**. The other paths mask URLs
and file paths but **never the user's terms**, so the model sees them unprotected.

| Path | Hazards (URL/path/email) | User terms | Evidence |
|---|---|---|---|
| `correct_text_patch` (chunked) | yes | **yes** | `model_manager.py:1472` calls `_get_user_protection_re()` |
| Streaming path | yes | **no** | `_rewrite_sentence_chunk` masks `_INLINE_HAZARD_RE` only |
| Rewrite-class path / `_correct_spans_around_atoms` | yes | **no** | same |
| Custom system prompt | yes | **no** | routes to streaming |

**Why it is invisible.** No error, no log, no UI signal. The Settings → Protected
Terms page presents uniform protection. Because the term is never masked, the model's
change to it is a *legitimate* edit by the pipeline's own rules — so no post-check
could catch it either.

**Where users hit it.** `Shift+F9` (Rewrite & Polish) uses the rewrite-class path for
long text, so brand names and proper nouns are editable. Any selection long enough to
route to streaming has the same exposure.

**V2 fix.** One masking function, called by every path, with a test asserting that
each entry point masks the same set. Structural, not a patch.

**Present it as:** found, not yet fixed. Users should prefer `F9` + full correction
and short selections until V2 ships.

---

## F2 [S1] Slow modifier release = silent deterministic capture miss (Shift+F9)

**The defect.** `MOD_WAIT_TIMEOUT_MS = 500` (`capture_agent.rs:62`) bounds the wait for
a conflicting modifier to be released. The source comment states it plainly: *"Shift+F9
always has Shift down at fire time — the orchestrator waits for the release and aborts
only if it is still held after the cap."* On abort, `capture_with_env` returns
`Ok(String::new())` — **an empty string, indistinguishable from a genuine empty
selection** (verified: `capture_agent.rs:235-237`, `:265-268`, `:282-292`).

So: hold Shift slightly longer than 500 ms and the press is a guaranteed, silent miss.
This is a **complete explanation for the user's reported bug** and requires no race
condition at all.

**Contributing defect.** `mods_conflicting_held` counts `VK_SHIFT` as conflicting for
non-terminal targets (`capture_agent.rs:624-627`). For `Shift+F9` that means the
handler *always* waits, and any hold past the cap always aborts.

**V2 fix.** A named failure reason (`ModifierWaitExpired`) instead of `""`, surfaced in
the OSD. The user then sees *why* it failed and can retry deliberately, instead of
seeing a generic "no text selected" that contradicts the screen.

---

## F3 [S1] The first-press capture race, and the empty-string type error underneath it

**The defect.** `_capture_selection()` (`app.py:1786`) collapses **at least five**
distinct conditions into `""`:

| Mechanism | Real meaning | Evidence |
|---|---|---|
| Genuine empty selection | nothing selected | — |
| Terminal refusal | capture disabled here on purpose | `_terminal_capture_refused` |
| Foreground still ours | focus restore failed; target lost | `app.py:1802-1806`, `:1903-1908` |
| Daemon returned empty | opaque; could be any of the above | `app.py:1854` |
| Everything else | — | — |

Two of these emit the **same** user message (`_empty_selection_hint`,
`app.py:2013-2026`), which is exactly why the symptom is intermittent and why the logs
show nothing: *"Highlight some text in any app first, then press F9"* is emitted for
every mechanism.

**The amplifying bug.** `app.py:1854` returns `captured` **unconditionally** on a
daemon response. When the daemon replies with an empty string, Python's own UIA +
Ctrl+C + 40-poll fallback (`app.py:1861-2001`) is **dead code** — it cannot be reached.
So one opaque empty result kills the entire recovery path.

**The race.** The "instant capturing shell" is mapped on the Qt main thread
(`_show_capturing_shell`, `app.py:2298`) while the capture worker restores the
foreground (`_restore_capture_focus`, `app.py:1065-1093`, a flat `sleep(0.15)`). The
map can re-overtake the restore. Evidence from the user's own log: press 1 logged
`capturing shell in 10ms` with **no** `first_paint` and returned 0 chars in 955 ms;
press 2, no shell in flight, returned 1292 chars in 267 ms.

**V2 fix.** (a) The capture result is an **enum with a named reason**, so these are
distinguishable. (b) `D-V2-05`: no Stet window may be shown on the capture path —
capture completes first. (c) No unconditional early return; the fallback chain is
always reachable.

---

## F4 [S2] The UIA broker is not actually out-of-process

**The defect.** `stet-uia-broker` is documented as giving COM crash isolation, but the
shipped path calls `stet_uia_broker::handle_broker_request(&req)` **in-process**
(`capture_agent.rs:666-672`). Nothing ever spawns the sidecar — there is no
`Command::new` anywhere in `crates/`.

**Consequence.** A hung target application hangs the thread that also owns the global
hotkeys, and the 250 ms deadline in the request struct is not enforced by anyone,
because a hung callee cannot enforce its own timeout.

**V2 fix.** Make the sidecar real, and enforce the deadline **in the caller** via a
timed receive. Feed broker timeouts into the (currently dead) `circuit.rs` per-PID
breaker automatically.

---

## F5 [S2] A missing post-drop guard, and a mis-assigned one

**The defect, part 1.** The 60-char refusal gate drops a correction when
`len(corrected) < 60` and `corrected != original` (`model_manager.py:1739-1770`,
`_is_refusal_or_empty`). So correcting a short sentence that legitimately grows past
60 characters is discarded. A corrector that expands a terse phrase is rejected.

**The defect, part 2.** `_rewrite_sentence_chunk` calls `_hallucination_ratio` **without
passing `strength`**, so it falls back to the default profile (`spelling_only`), and
`_post_splice_sanity` with hardcoded bounds rather than the profile's. The two paths
therefore do not share a guard set.

**Both remain live in V1 and are dropped in V2**, which resolves them. They are
recorded because they are the argument for the drop: these guards reject *correct*
output, and a user cannot tell that from a model failure.

---

## F6 [S2] The old eval harness passes catastrophic data loss

**The defect.** In the committed baseline, case `long_2` — a 1,280-word input —
returned **12 words** (similarity 0.024, ~99% of the user's text deleted) and was
recorded `"passed": true`, because similarity was never thresholded and the pass
condition was `not contains and not leaked and judge_ok` (`test_live_matrix.py:431-448`).
The judge is the model under test by default (`:286-288`).

**Also.** The harness skips when a health check misses a 0.1 s timeout, so it reports
green when nothing ran.

**V2 fix.** `specs/08-eval-harness.md`. Completeness is a **gate** (C11), and a
self-judging model is prohibited rather than warned about.

---

## F7 [S3] Dead but tested: 11 Rust modules with no callers

**The defect.** `busy`, `circuit`, `commit`, `context_guard`, `engine_impl`, `hotkey`,
`mod_release`, `recovery`, `redact`, `snapshot`, `sticky_keys`, `target_chord`, `verify`
have **zero references outside their own tests**, carrying 61 passing tests (~26% of
the Rust suite). The entire capture-safety stack is unexecuted.

`pipe_policy.rs` even documents rules "the FFI bindings must call and must obey" —
nothing calls them. `engine_impl.rs` is a test double committed to production source.
`command.undo_text` returns `{"code":"ok"}` unconditionally (`dispatcher.rs:88`) — a
lying stub.

**Why it matters.** Green tests created the *impression* of a working safety layer. This
is the single clearest argument for the vertical-slice build order in `INDEX.md` §4.

**V2 fix.** Wire in defect order, foreground gate first (`REVIEWS.md` §4 item 5);
delete the rest.

---

## F8 [S3] Dead code and dead module paths (verified by reference search)

| Item | Evidence |
|---|---|
| `looks_like_prose`, `contains_meta_commentary` | Defined (`text_utils.py:318`, `:351`), **called from nowhere** in `stet/` |
| `stet/ui/vocabulary.py` (whole module) | Referenced only by `tests/test_vocabulary.py` |
| `patch_chunk_size` config key | 0 references tree-wide; still written to the user's `config.json` |
| `tfs_z` / `chat_tfs_z` | Sampler removed upstream; value never sent (`model_manager.py:2212-2216`); UI knob constructed then permanently disabled |
| `CorrectionWindow._accept_if_ready`, `TemplatesPage._insert_style_template`, `dialog._mode_reset_btns`, `CorrectionModesPage._custom_previews` | Written/never read, or test-only callers |
| `WelcomeWindow._chat_combo` | Second, non-persisted duplicate of `cfg["chat_mode"]` |

**Note on method.** "Dead" here means *verified by direct reference search*. A
module-level metric that counts only cross-file references is **unsound** in this
codebase — it flags symbols used within their own file (e.g. `make_scrollable_page`
is called at `settings_pages.py:204`; `ChatParametersPage` is instantiated at `:742`).
Both are alive. Do not use that metric.

---

## F9 [S3] Settings and UI debt with no current symptom

- **60 llama.cpp widgets / 61 config keys / 32 duplicated pairs**; the entire Chat
  hardware page is disabled for the default configuration.
- **21 measured WCAG AA contrast failures**, worst `1.5:1` (OSD label `#3a3b3f`).
- **36 hex colours collapse to 19 perceptual clusters** — 47% invisible duplication.
- **Three stacked navigation systems** in settings; the sidebar is
  `setFocusPolicy(NoFocus)` (`settings.py:409`), so it is unreachable by keyboard.
- **Two competing accents** with no token layer; **five** places rebuild the stylesheet
  at runtime (`THEME.replace(...)` string surgery).
- **Hover and selected are visually identical** on `#optionList` (`stet.qss:420-429`).

Full detail: `specs/03-ui-inventory.md`, `specs/09-ui-design.md`.

---

## Cross-cutting pattern

Seven of nine findings are **silent failures**: an empty string standing in for five
meanings (F3), a truncated document scored as passed (F6), protection that reports
itself as active while doing nothing (F1), tests that are green over unexecuted code
(F7). None of these produce an error, a log line, or a visible symptom at the moment
they occur — which is why they survived to v1.5.0.

The V2 techniques that address the class, not just the instances:

1. **Named failure reasons instead of sentinel values** — an enum, never `""`.
2. **Fail loudly and locally** — a bad unit is rejected where it happens, not
   silently included in the output.
3. **Assert observable outcomes in tests, never implementation details** — so a test
   cannot be green over dead code.
4. **One owner per capability** — one masker, one capture path, one hotkey owner.
