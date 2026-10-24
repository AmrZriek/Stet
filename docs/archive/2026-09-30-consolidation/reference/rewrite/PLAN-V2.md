# PLAN-V2 — master implementation plan

> **Historical plan, superseded 2026-09-26. Do not execute verbatim.** The current [implementation plan](../std%20v2/IMPLEMENTATION-PLAN.md) and [handoff](../std%20v2/HANDOFF.md) resolve the audit and use the separate V2 workspace. No V1 deletion or in-place rewrite is authorized by this file.

> Status: `DRAFT — ready to execute`. Written by the orchestrator after the full audit,
> the live benchmark, and two rounds of independent review.
> **Read `INDEX.md` first, then `DECISIONS.md`, then `FINDINGS.md`.** This file assumes
> all three.
> V1 baseline: `v1.5.0` @ `25c02a7`. Target: Windows-first pure-Rust application.

---

## 0. The plan in one screen

**Goal:** the smallest correct system that does what Stet does today, in Rust, with no
Python runtime, and with the known defect classes structurally impossible.

**Shape:** build **one working vertical slice first**, then deepen. Never build a layer
in isolation — that is what produced 11 tested Rust modules with zero callers.

**Order:**

| Phase | Deliverable | Why this order |
|---|---|---|
| **P0** | Framework + hotkey spike (throwaway) | Highest-risk decision; must be de-risked before anything is committed to it |
| **P1** | Vertical slice: hotkey → capture → correct → diff → paste, one mode, end-to-end | A runnable app before anything else exists. Every later phase adds to a working spine |
| **P2** | Correctness core: typed capture outcomes, foreground gate, dead modules wired in defect order (**F1-F5 closed**) | Closes the defects users actually report, while the app is small enough to reason about |
| **P3** | Pipeline port: masking, prompts, server supervision, streaming | The LLM layer, ported as *data + behaviour*, gated by `eval/` |
| **P4** | UI build-out: tokens, all surfaces, settings IA | Largest body of work; done against a working engine |
| **P5** | Config + history migration | Only meaningful once the V2 schema is stable |
| **P6** | Packaging, updater, installer | Reproduce the security-critical parts exactly |
| **P7** | Cutover: delete `stet/`, delete the bridge, ship | The deletion is the point |

**Explicitly out of scope:** macOS (blocked on hardware), any new model feature, cloud
anything, multi-model routing.

---

## 1. P0 — De-risk spike (throwaway, days not weeks)

**Why first.** The UI framework is the single highest-risk item: it touches every
screen, and nothing in `crates/` renders a pixel today. A wrong choice costs months.
Second risk: the hotkey pump thread and the UI event loop are two things that both want
to own the message loop.

**Build, in this order, nothing more:**

1. Tray icon + menu.
2. A frameless panel with custom hit-testing, plus per-monitor OSD placement
   (the V1 OSD computes position once at construction — `osd.py:121-129` — and can land
   on the wrong monitor).
3. Hotkey registration on a dedicated thread, with the three-thread split of §3.
4. The ~20 design tokens from `specs/09-ui-design.md` §3, and one `NavRow` whose hover
   state is visibly **different** from its selected state.

**Candidate: `iced` — now the decided pick, not a preference.** Accessibility was deferred
(`D-V2-08`), which removes the only ground on which `Slint` would have won, so `iced` is
chosen on its own merits: tokens-as-data is native, the streaming/cancellation model
matches the pipeline, and the redline diff is one custom canvas. `Slint` stays the
documented runner-up.

**Rationale detail:** `reviews/review-muse.md` §4. **Reopen condition:** if assistive
technology becomes a release requirement, the framework question reopens — that is the one
thing `Slint` does better and it is the accepted cost of deferring a11y.

**Kill signal:** if (3) fights the framework's event-loop ownership, that framework is
wrong for this app — try the runner-up, and if two candidates both fail, revisit the
framework decision entirely. Do not "work around" the loop ownership; that is the
decision the spike exists to make.

**Do not** port any pipeline code in P0. Do not build a crate skeleton. Do not write a
config system. Throw the spike away at the end.

---

## 2. P1 — The vertical slice

**One path, end to end, actually working:**

```
global hotkey → capture selection → mask → prompt → llama-server → unmask
  → redline diff → user presses Enter → paste back
```

**Rules for this phase:**

- **One mode** (full correction). One hotkey (F9). Panel only — silent mode comes later.
- **No config UI.** A hardcoded config struct is fine.
- **No chunking in the slice — and not as a "start simple" crutch.** Chunking is *not* a
  feature V2 implements; it is a **guard against oversized input** and nothing else
  (`D-V2-03`). The slice sends one request and requires the text to fit the context
  window. If the selection does not fit, the slice shows a clear "text too long for this
  model" state rather than silently truncating.
  The **context-budget fit check** — tokenize, reserve output, verify `finish_reason` —
  lands as its own task right after the slice (P2), because it is what makes single-pass
  safe. `bench/chunking/RESULTS.md` §4.1.
- **Capture returns a typed result, not a string** (§4.1). Build this correctly now;
  retrofitting it later is the expensive version.
- **No window before capture completes** (`D-V2-05`).

**Acceptance:** select text in Notepad and in a Chromium editor, press F9, get a correct
redline diff, press Enter, the text is replaced in the original app. Cold start, first
press.

**Why this matters more than any other phase:** it produces the thing every later phase
adds to, and it forces the three genuine integration risks (hotkey pump, llama-server
client, framework) to collide early, when they are cheap.

---

## 3. Process and thread topology (decided)

**Single host process.** No daemon. The only other processes are the two that must be:
`llama-server` (C++, Job Object with `KILL_ON_JOB_CLOSE`) and the UIA broker sidecar.

**Why the daemon goes.** V1 *had* a daemon and still hung — because the hang is at the
COM boundary, and the COM call was made from inside the "isolated" process
(`capture_agent.rs:666`, `FINDINGS.md` F4). **A process boundary only helps if it
coincides with a fault boundary.** Here it did not; it just added an IPC seam, a
handshake, a version-compatibility problem, and dual-owner hotkey arbitration.

### Three threads, with a hard rule each

| Thread | Owns | May block on | Must NEVER touch |
|---|---|---|---|
| **Pump** (owns the message-only HWND) | `WM_HOTKEY`, busy gate, target snapshot, capture + paste injection, UIA sidecar call | Bounded local waits only (modifier cap, clipboard polls, ≤250 ms UIA), **total < ~1.2 s** | Network, SSE, LLM, the framework event loop, any panel window |
| **UI** (framework main loop) | Panels, settings, OSD, tray, theme, keyboard nav | Nothing long; data arrives by channel | The hotkey HWND, `SendInput`, the clipboard during capture |
| **Worker pool** | Orchestrator, SSE client, retries, history/config I/O | Network, health checks, file I/O | Any window handle, any Win32 input call |

**Handoff is a channel, not a shared flag.** The pump thread posts
`(text, target identity, fingerprint)` to the UI thread; the UI thread paints. Never
"set a flag and let the UI poll it" — that is how the V1 race was built.

**Correction:** `crates/Cargo.toml` sets `panic = "abort"` under `[profile.dev]` only
(there is no `[profile.release]`), so shipped builds unwind. **Remove `panic = "abort"`
from dev too**, and erase the `unwrap()`s on the live path (`main.rs:196`,
`handshake.rs:130`, `launcher.rs:47`). A panic on the pump thread kills global hotkeys,
and hotkeys *are* the product.

---

## 4. P2 — The correctness core

This phase exists to make `FINDINGS.md` F1-F5 **impossible**, not merely fixed.

### 4.1 Typed capture outcomes (closes F2, F3)

The single highest-value change in the entire rewrite.

```text
enum CaptureOutcome {
    Text { text, target, fingerprint },
    NothingSelected,
    ForegroundWasOurs,        // focus restore failed; never happened = target lost
    ModifierWaitExpired,      // Shift still held past the cap
    TerminalRefused,          // on purpose, not an error
    UiaTimeout,
    SidecarUnavailable,
    ClipboardUnreadable,
}
```

Two consequences, both load-bearing:

- **The OSD renders from the variant.** "please select the text" can no longer appear
  when the real reason was a modifier timeout — the user's reported bug becomes
  self-explaining.
- **Every variant is loggable and countable**, so a miss is never again
  indistinguishable from a legitimate abort.

Additional rules:

- **No unconditional early return.** V1's `app.py:1854` returns the daemon's empty and
  makes the entire fallback chain dead code. The chain must always be reachable.
- **One modifier wait, one witness** — collapse the multiple 500 ms wait phases to a
  single capped wait, and count the cap inside the total budget rather than adding to it.
- **The foreground gate goes in first.** `capture_agent.rs:385-387` (paste) has the gate
  the capture path lacks. Port it to capture **as wiring step one**, not last.

### 4.2 One masker, every path (closes F1)

V1 masks the user's `protected_terms` on the patch path only; streaming and rewrite
paths mask URLs but silently ignore user terms (`FINDINGS.md` F1).

**Fix:** a single `mask(text, terms) -> (MaskedText, RestoreTable)` used by every entry
point. The test is not "does masking work" but **"does every path mask the same set"** —
one table-driven test over all entry points. This is what makes F1 structurally
impossible rather than fixed once.

### 4.3 Make the UIA broker real (closes F4)

Enforce the 250 ms deadline **in the caller** (a timed receive), never by trusting the
callee — a hung process cannot time itself out. Feed timeouts into the per-PID circuit
breaker automatically. Blocking reads on a dedicated thread; the 5 ms busy-poll in
`main.rs:170` is **banned** in the sidecar protocol.

### 4.4 Wire the dead modules in defect order (closes F7)

Do **not** wire all 12 at once. Each step independently testable, in this order:

1. `verify` + the capture-time `foreground_eligible` gate — **this is the F3 fix**
2. `busy` gate
3. `mod_release` + `sticky_keys` (one witness, one cap — kills the F2 double-wait)
4. `circuit` + caller-side deadlines (the F4 fix)
5. `commit` (real undo)
6. `hotkey` diff-based registration

Then **delete** the rest: `engine_impl.rs` is a test double in production source;
`snapshot.rs` merges into the Win32 clipboard owner; `target_chord.rs` merges into the
capture agent. `undo_text` returning `{"code":"ok"}` unconditionally is a lying stub and
must not survive.

---

## 5. P3 — Pipeline port

Ported as **data + behaviour**, never as code:

- **Prompts** — verbatim as Rust constants (`specs/07-templates.md`).
- **Masking regexes, sentinel format, strip lists** — verbatim as data.
- **Chunking** — not a feature; a guard for oversized input only (`D-V2-03`). Spec in
  `bench/chunking/RESULTS.md` §4.1: tokenize, reserve output, split sequentially, verify
  `finish_reason`. The V1 word caps (60/250) are **not** carried.
- **No output-inspection guards at all** (`D-V2-02`). Nothing inspects the model's
  output and decides it is too different, too long, too short, repetitive, a refusal,
  or a no-op. Specifically **not carried**: hallucination ratio and its
  `0.45/0.75/0.97/1.0` thresholds, the hunk guard, post-splice sanity, repetition /
  echo / refusal / no-change detectors, the corruption detector, and the dictionary
  pre-pass with `typos.py` (4,391 LOC).
  - **What does survive is not a guard**, and the two must not be confused:
    1. **Masking** — a placeholder swap on the *input*, before the model sees it.
    2. **Output hygiene** — mechanical text transforms (strip `<think>` tags, strip a
       leading "Here is the corrected text:" preamble). These remove a known prefix;
       they never reject the model's work.
  - The test every implementer should apply: **if code can throw the model's output
    away, it is a guard and does not belong in V2.**
- **Server supervision** — argv builder, health/readiness, SSE client, retry-once,
  error taxonomy. `stet-server` defines its own `ServerParams`; it must **not** depend on
  the config crate (config is the highest-churn schema and the supervisor should not
  recompile per knob).
- **`stet-llm` stays pure**: functions take bytes/structs, never paths.

**Never reintroduce:** per-request reasoning fields, Jinja rewriting, model-name
special-casing, a second prompt builder, or `looks_like_prose` /
`contains_meta_commentary` (both verified dead — `FINDINGS.md` F8).

---

## 6. P4 — UI build-out

Against `specs/09-ui-design.md`: 20 tokens replacing 36 ad-hoc hexes; a 5-step type
scale; 4 surface levels; fixed contrast floors (measured, not asserted); one accent
with one meaning; hover visibly distinct from selected.

**Settings IA:** one sidebar, five rows, no nested tabs, no collapsed-by-default tree.
Engine knobs beyond the four a user tunes go behind **Advanced**. Capability badges come
from the GGUF/`/props` probe so a knob the model cannot honour is disabled **with a
reason**.

**The chat-hardware MERGE carries a constraint** (`REVIEWS.md` §6): shared by default
with an opt-in override, because users running `chat_use_separate_model = True` genuinely
have two hardware configurations today and a naive merge silently removes a capability.

**Keyboard:** the sidebar is focusable (V1 sets `setFocusPolicy(NoFocus)` at
`settings.py:409`), with `Ctrl+1..5` navigation.

---

## 7. Contradiction resolutions (all 15 — implementers must follow these)

These are cross-spec conflicts found in review. **The resolution column is binding.**
Whichever spec disagrees is superseded on that point.

| # | Conflict | **Binding resolution** |
|---|---|---|
| C1 | Spec 04 says hook-only for hotkeys; spec 02 keeps `RegisterHotKey` | **Keep `RegisterHotKey` as the sole trigger.** The hook is a lab-tested skeleton with zero production callers (`FINDINGS.md` F7); `RegisterHotKey` is the working path. Scope the hook to *modifier observation only* — the two conflict only if both trigger |
| C2 | Capturing shell before capture | **DROPPED — see `D-V2-05`.** Capture completes first. No Stet window on the capture path |
| C3 | `_dict_prepass` dropped in §9 but cited as the ladder's rejection text in §1.5 | **Dropped.** A rejected unit returns **the original unit unchanged**, as an explicit orchestrator responsibility. There is no dict fallback |
| C4 | Hallucination thresholds dropped as config but kept as a migration test | **Dropped as behaviour and as a test.** The importer deletes the keys |
| C5 | No UI toolkit named anywhere; UI work unowned | **P0 spike decides; `iced` preferred.** §1 above |
| C6 | Where the chunker lives; benchmark imports `stet/` which V2 deletes | **`stet-llm` owns the splitter.** The benchmark is a dev tool and may import the V1 tree while the tree still exists; its **findings** are the artifact, not the code |
| C7 | `stet-gguf` separate crate or part of `stet-llm`? | **Part of `stet-llm`.** Pure parse, no I/O. A crate boundary here buys nothing |
| C8 | Test count ~300 or ~400 | **Not load-bearing.** Target ≈300 gated tests; the exact number is a by-product |
| C9 | `stet-win32` vs `stet-os-win32`; stale module paths in spec 05 | **Rename to `stet-os-win32`** and fix spec 05's paths at implementation time |
| C10 | `_post_splice_sanity` thresholds differ between paths and both survive | **Remove the function entirely.** It is a detection guard; `D-V2-02` drops it. This also resolves the mis-passed `strength` bug (F5) |
| C11 | "Masking always on" is false on the streaming path in V1 | **F1 is a real V1 defect, not a spec choice.** V2: one masker, all paths, table-driven test (§4.2) |
| C12 | UIA text cap 50,000 (Python) vs 100,000 (Rust), silent truncation both sides | **One cap, in `stet-core`, and truncation is a typed outcome** (`TextTruncated`), surfaced in the UI — never silent |
| C13 | Clipboard sequence gate required by spec 02 but has no legal owner under spec 04's dependency rule | **Owner is `stet-os-win32`** (it is a Win32 query). `stet-core` consumes it via the env trait, exactly as `CaptureEnv` already works |
| C14 | Model-not-ready is a third invisible-miss class absent from the taxonomy | **Add a variant** (`ModelNotReady`) and check readiness **before** capture, so a cold model does not cost a full capture cycle + clipboard write |
| C15 | "Copy last correction" privacy leak described as a Qt problem | **Structural in V2** — route it through the same privacy-suppressing clipboard writer as everything else. Bookkeeping only |
| M1 | Rejection replacement text has no producer | **Explicit orchestrator responsibility: return the unit unchanged.** Never invent text |
| M2 | `capture_agent` (1,121 L) and `hotkey_host` (612 L) have no home in the crate graph | **`capture_agent` → `stet-core` (pure decisions) + `stet-os-win32` (the Win32 `CaptureEnv` impl). `hotkey_host` → `stet-host`.** Spec 04 §3.4 must state this |
| M3 | `panic = "abort"` cannot coexist with a panic boundary | **Remove it from the dev profile.** §3 |
| M4 | The new sidecar pipe has no security requirements | **Specify an ACL and a peer-image check** before the sidecar ships. Deleting the old pipe removed a hardening layer; do not recreate the surface unprotected |
| M5 | The eval harness's app entry point does not exist yet | **`eval/` targets the app's public entry point once P1 lands.** Until then it runs against the V1 tree. Sequence it after P1 |
| M6 | Spec 05 ports invariants that pin deleted behaviour | **Port invariants, never thresholds.** If a test's assertion would change when a guard is deleted, that test is asserting the wrong thing |
| M7 | Falsified V1 claims in specs | **See `REVIEWS.md` §5.** Line numbers are hints; the quoted string is the evidence |
| M8 | Two contradictory sampling stories in the bench | **The bench must use the streaming sampling cell for the `single` arm.** Recorded in `bench/chunking/RESULTS.md` §6 as required work |
| M9 | `stet-core::clipboard` scoped two ways | **`ClipboardRestoreGate` (pure logic) → `stet-core`; the Win32 clipboard I/O → `stet-os-win32`.** Same split as M2 |
| M10 | Tool-call unwrap runs before the hard reject on `<\|tool_call_start\|>` | **Reject first, then unwrap.** Order matters; schedule it in P3 |
| M11 | "2,443 LOC removed" is not net | **State the gross and the add-back honestly** in the plan's accounting; do not claim a net deletion that recreates part of the surface |

---

## 8. Evals and tests — two different jobs

**`cargo test` proves the code is correct.** Pure-logic unit tests plus a small number of
integration tests. Target ≈300, all gated in CI. Never a live model.

**`eval/` measures whether the *model* is good.** Never in CI. `specs/08-eval-harness.md`,
with two corrections from review that must be applied:

- **Cut 17 criteria to ~8 standing criteria.** Most thresholds are round numbers with no
  derivation; 17 unfalsifiable criteria will not get used.
- **Fix the held-out-set arithmetic.** `n = 150` imposes a ~7-point minimum detectable
  effect, which breaks the harness's own gate for small improvements. Either enlarge the
  held-out set or state the MDE explicitly and stop claiming small wins.
- **Drop the "stability across repeats" criterion at `temperature 0.0`** — it is
  tautological, since the sampling is deterministic.

**Do not port the test suite.** It encodes V1's structure. Write tests from the specs, at
the seams, asserting what a consumer observes. When porting an invariant, port the
*invariant*, never the implementation detail (§7 M6).

---

## 9. Cutover

The cutover is a **deletion**, and it is the point of the rewrite:

1. `stet/` — the entire Python package.
2. The bridge: `ipc_client`, `native_daemon`, the named pipe, the HMAC handshake, the
   frame codec, the session/dispatch layer, the ctypes hotkey filter, dual-owner
   arbitration.
3. `tests/` — the pytest suite (replaced per §8).
4. PyInstaller / Inno payload / `build.py` Python paths / `venv` / `requirements*.txt`.
5. `stet/core/typos.py` (4,391 lines) and the dict pre-pass.

**Migration, not regeneration:** existing users' `config.json` (94 keys, 32 duplicated
pairs) and `history.jsonl` must import. One-shot importer, versioned schema after that.
One source of defaults per key — V1's dual defaults (`DEFAULT_CONFIG` plus per-page
`cfg.get()` fallbacks) is the documented cause of "works but shows the wrong default".

**Gates before the Python tree is deleted:**

- [ ] P1 acceptance passes on a clean machine (cold start, first press, both editor types)
- [ ] F1-F5 each have a passing regression test that fails against V1
- [ ] `cargo test` green; no test asserts source text or mock calls
- [ ] `eval/` scores V2 at or above the V1 baseline on the frozen corpus
- [ ] Config and history import verified against a real V1 profile
- [ ] Updater security tests pass (HTTPS-only, redirect downgrade, `SHA256SUMS`,
      zip-traversal rejection) — these are **behaviour-ported with their adversarial
      tests**, not re-derived
- [ ] Installer produces a working artifact that launches, hotkeys, and corrects

---

## 10. Open decisions and their owners

| Item | Blocked on | Owner |
|---|---|---|
| ~~Chunking policy~~ | **CLOSED — D-V2-03 + D-V2-10: `sequential-chunked`, context-overflow trigger only, signed off, no further benchmarking** | — |
| ~~Telemetry~~ | **CLOSED — D-V2-06: local-only, manual send, nothing transmitted** | — |
| ~~Accessibility~~ | **CLOSED — D-V2-08: DEFERRED. Not a release requirement. `iced` is therefore the pick; `Slint` is the runner-up** | — |
| ~~"Write Like You"~~ | **CLOSED — D-V2-09: DROPPED as unnecessary overhead** | — |
| UI framework | P0 spike, under the `iced`-preferred decision above | Main |

**All product decisions are closed.** The next action is P0 (§1) — the throwaway
UI/hotkey spike, which is the first running code of the rewrite.

---

## 11. Risk register

| Risk | Mitigation |
|---|---|
| Framework choice is wrong | P0 spike before commitment; explicit kill signal; runner-up named |
| Rebuilding V1's horizontal mistake (tested modules with no callers) | Vertical slice first; every module wired on the day it is written |
| Prompt/regex re-derivation loses tuned behaviour | Carry verbatim as data; the eval corpus is the detector |
| Updater security regresses | Behaviour-port **with** the adversarial tests; it is on the cutover gate |
| Chunking evidence and implementation | D-V2-10 later signed off the context-overflow policy using `bench/chunking/RESULTS.md`; retain a streaming completeness regression because the measured arms used non-streaming request framing |
| Scope creep into macOS | Stays blocked on hardware; out of scope |
| A silent-failure class survives the rewrite | `FINDINGS.md` §"Cross-cutting pattern" — the four techniques address the class, not just the instances |
