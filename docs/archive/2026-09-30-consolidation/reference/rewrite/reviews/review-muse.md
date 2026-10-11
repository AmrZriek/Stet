# Review — Architecture and Alternatives (Muse)

> Role: sign off on the shape, or propose a materially better one.
> Status: written 2026-09-13 from targeted reads (budget discipline: ~8 evidence
> reads, then write). Items I could not verify are marked `UNVERIFIED`.
> Sources: `rewrite/README.md`, `rewrite/DECISIONS.md`, `rewrite/specs/00-boundary.md`,
> `rewrite/specs/04-rust-inventory.md` (full), `rewrite/specs/09-ui-design.md` (full),
> `rewrite/specs/04` §6 + `specs/06-capture-defect.md` (grep-targeted),
> `rewrite/specs/02-core-pipeline.md` (grep-targeted), `rewrite/specs/01-llm-layer.md`
> (grep-targeted: §§1, 5, 6, 9).

---

## 0. Verdict up front

1. **The pure-Rust mandate survives my challenge** — but not for the reasons most
   often cited. Pipe latency is a non-argument (see §1.3). The mandate wins on
   two narrower grounds: the bridge is implicated in the worst defect class, and
   the UI must be redesigned file-by-file anyway.
2. **The 10-crate graph is broadly right; `stet-error` is justified.** Three
   dependency-direction fixes needed (§2.3). Do not add an 11th types crate.
3. **Process topology: single host process. Agree with spec 04 §3.3** — with one
   sharper argument than the spec gives: V1 *had* a daemon and still hung,
   because the hang was at the COM boundary, not the UI boundary. Isolate the
   fault (COM sidecar), not the layer (daemon). Details in §3.
4. **UI framework: iced. Runner-up: Slint.** Tauri, egui, Xilem, and wgpu-custom
   all lose for specific, checkable reasons (§4).
5. **The interaction seam (HostApi + three-thread discipline) is sound, and R-2
   is respected but under-specified** — it needs one extension (§5.2).
6. **Specs 02 and 06 contradict each other on the instant shell.** 06 wins. This
   is my #1 ranked disagreement (§6.1).

---

## 1. Challenging the pure-Rust mandate (D-V2-01)

### 1.1 The strongest case AGAINST the full rewrite

The honest alternative is not "keep Python." It is the **hybrid**:

> Rewrite `core/`-runtime + `llm/` in Rust, keep the PyQt6 UI, keep the existing
> named-pipe JSON-RPC bridge (which *works* — 235 collected Rust tests defend it
> per `04 §1` sources line), and apply the 09 redesign incrementally in Qt.

Concretely the hybrid deletes `stet/core/app.py` (3,661 L), `typos.py`
(4,391 L), `text_utils.py` (1,800 L), `model_manager.py` (2,477 L) — the
unmaintainable orchestration — while keeping `stet/ui/` (9,186 L) alive behind
an already-tested transport. Scored fairly:

| Factor | Hybrid | Full rewrite |
|---|---|---|
| Lines reimplemented | ~15k (core+LLM) | ~27k (00 §4: everything minus bridge/macOS) |
| UI framework risk | zero (Qt ships today) | highest-risk item in the plan (§4) |
| LLM behaviour risk | same either way (must re-express prompts/regex either way) | same |
| Bridge kept? | yes — 1,795 Rust + 837 Python LOC stay (00 §3) | deleted |
| Python packaging tax (PyInstaller, Zone.Identifier walk per 02 §7.6/§9, venv) | stays forever | deleted |
| Dual-owner hotkey arbitration (`_reconcile_hotkey_owner`, `_src` branching, 00 §3.3) | stays (it lives *in* the kept UI layer, `app.py`) | deleted |
| Design-debt fix (three navs, 60 knobs, 21 contrast failures, 09 §2) | file-by-file Qt surgery against a theme with 5 runtime override sites (09 §2.7) | clean rebuild on tokens |
| Defect elimination for 06-class races | partial — the daemon seam that amplified H1/H3 stays | full — seam gone |

The hybrid's real price is this: **it preserves exactly the two components the
audit implicates most** — the bridge (2,632 lines of pure overhead, 00 §3) and
the dual-ownership dispatch (called out in 00 §3.3 as "the single clearest
example of the architecture tax"). The 06 defect analysis makes this concrete:
H3 (the amplifier) is `app.py:1854` `return captured` — a *bridge-seam* bug,
where the Python side returns the daemon's empty unconditionally and never
reaches its own fallback (`06-capture-defect.md:110`). Keeping the bridge keeps
the seam class.

### 1.2 The honest cost/benefit of the full rewrite

Costs, stated without varnish:

- **~27k LOC of app logic re-expressed in a language this product's UI has never
  used**, including the highest-risk knowledge in the repo: sentinel alias
  round-trips (01 §3.3: 13 variants), the Markdown link-atom merge (01 §3.5),
  the 65-entry abbreviation table and sentence splitter (01 §6.1), preamble
  strips (01 §4.2). Every one of these is a fixed-bug fossil; reimplementation
  will reintroduce a fraction of them. The mitigation is real but expensive:
  the 08 eval harness must gate the cutover, and 01's data tables must be
  treated as a port checklist, not guidance.
- **UI framework risk is now the critical path.** Nothing in `crates/` today
  renders a pixel (the closest ancestor is a message-only HWND in
  `hotkey_host.rs`). A wrong framework call costs months, not weeks.
- **Tested code is being deleted.** 235 headless tests, including the 57 tests
  defending currently-dead modules (04 §5), are the cheapest insurance in the
  repo — the rewrite keeps the tests' *subjects* but rewrites their *world*.

Benefits, with one popular claim struck:

- **Defect elimination, not performance.** Kill the "in-process is faster" slide
  if anyone makes it: named-pipe round-trips cost single-digit milliseconds
  against LLM corrections costing seconds. The bridge's cost was never latency;
  it was the dual-ownership branching, the two-failure-domain debugging (06's
  unattributable empties), and the 1.5 s daemon budget burned *before* any
  fallback (02 §2.6/§9: `app.py:1826` + 0.25 s UIA = 1.75 s before the first
  Ctrl+C). State the win correctly or lose credibility.
- **The UI redesign is unavoidable work regardless of language.** 09 §§2–4 show
  a settings surface whose fixes (one sidebar, merged chat duplicates,
  capability gating, token layer, keyboard traversal) touch every UI file and
  fight five runtime stylesheet-override sites (09 §2.7). Incremental Qt repair
  is not meaningfully cheaper than a clean rebuild — it just spreads the same
  cost over a longer period while preserving the theming mechanism that caused
  the drift.
- **Packaging and process tax compounds.** PyInstaller payload modules (1,587 L
  of Inno artefact, 00 §4), the stale-daemon killer, the 45-byte bootstrap, the
  HMAC handshake — all recurring maintenance, all deleted (04 §2).

### 1.3 Verdict on the mandate

**The full rewrite still wins, 60/40 — but conditionally.** The deciding logic:

1. The hybrid saves UI work that 09 proves must be *redone* anyway (not
   preserved), while keeping the bridge seam that 06 proves is *load-bearing
   for the worst defect*. That is the worst of both worlds, not the best.
2. The full rewrite's dominant risk (framework choice) is controllable by a
   conservative pick (§4) plus a vertical-slice order: tray + frameless panel +
   hotkey skeleton *before* any pipeline port. If that slice fails, the plan
   fails early and cheaply.

Condition: if the framework spike (§4.5) fails on two consecutive candidates,
revisit the hybrid — the mandate's margin is real but not large enough to
survive a framework disaster. Record this tripwire in PLAN-V2.md.
`UNVERIFIED`: I did not re-read `app.py` to confirm the hybrid's UI salvage
value independently; the LOC split comes from 00 §4.

---

## 2. The crate graph (spec 04 §3.2)

Proposed: `stet-error` (leaf) ← `stet-config`, `stet-llm`, `stet-history`,
`stet-core` (pure decisions) ← `stet-orchestrator` (+ `stet-server`,
`stet-os-win32` leaf, `stet-uia-broker` sidecar) ← `stet-host` (only bin).

### 2.1 Granularity: right, with one merge confirmed and no new crates

- The `stet-core`-as-pure-decisions split (04 §3.1 table, §6-R9) is the most
  important call in the spec and it is correct: it preserves the property that
  193 tests run desktop-free, and it ends the 6,000-LOC module soup where
  `capture_agent` (Win32, `cfg(windows)`-heavy) sat beside `verify` (pure).
- The MERGE verdicts (`snapshot.rs` → win32 clipboard, `target_chord.rs` →
  `capture_agent`, 04 §1.1) are correct — one chord table, one clipboard owner
  (04 §6-R10's "one owner" rule). Do not let either resurface as a shared
  helper.
- **Do not add an 11th `stet-types` crate** for the `index_types.rs` DTOs. The
  DTOs have natural owners already: `UndoToken` → `stet-history` (with
  `commit.rs`'s idempotency shape, 04 §4), `Fingerprint`/`SelectionVerdict` →
  `stet-core` (with `verify.rs`), `TargetIdentity`/`TargetEligibility` →
  `stet-core` (with `focus_target.rs`), `CorrectionRequest/Result` →
  `stet-orchestrator` (with `engine.rs`'s surviving seam, 04 §1.1). Colocate
  with the owner; a types crate becomes the dependency magnet the graph is
  trying to avoid.

### 2.2 Is `stet-error` justified? Yes — but shrink its contents

The case for it is structural, not aesthetic: the 21-variant `IpcError`
taxonomy (04 §2, `frame.rs:16-59`) is user-visible outcome vocabulary needed
simultaneously by orchestrator, server, broker client, and host. Without a leaf
crate, either `stet-core` depends on everything (violating its purity rule,
which is the load-bearing invariant of the whole graph) or errors degrade to
strings and the typed outcomes (`AbortedWrongTarget`, `BusyDropped`,
`GenerationTruncated`…) that 06's typed-reason scheme depends on are lost.
Alternatives considered: `thiserror` per crate with conversion traits — strictly
worse, it recreates the taxonomy N times and breaks telemetry uniformity.
**Keep `stet-error`.**

One correction: **keep it types-only.** 04 §3.4 folds
`redact::{prompt_summary, RedactionMode}` into `stet-error`. Redaction is
behaviour with tests (5 tests, 04 §1.1); a leaf error crate that accumulates
helpers becomes a second core by stealth. Home `prompt_summary` in `stet-core`
(beside `redact.rs`'s surviving logic) and leave `stet-error` as the enum plus
at most `impl` blocks. Ranked §6.6.

### 2.3 Where the graph creates friction — three fixes

1. **`stet-server` → `stet-config` points the wrong way** (04 §3.4: server
   depends on config for the argv builder). Config schema churn (94 keys, 31
   duplicated pairs per 00 §5 — the highest-churn area in V2) would then ripple
   into the supervisor on every knob change. Invert it: `stet-server` defines a
   plain `ServerParams` struct (argv fields, timeouts, retry policy); `stet-host`
   maps `Config` → `ServerParams` at the seam. Server depends only on
   `stet-error` (+ `stet-os-win32` for spawn). Ranked §6.4.
2. **`stet-history` will want `stet-core` types.** The undo path needs
   `TargetIdentity` (paste-target re-verification, 02 §3.1) and fingerprints
   ("did the text change since?", 04 §4). That is a legal downward edge
   (history → core), but declare it now — if history instead duplicates the
   types, V2 regrows the mirror-dataclasses disease (`index_types.rs` verdict
   rationale, 04 §1.1). Ranked §6.6.
3. **`stet-llm` "pure, no I/O" needs one seam note.** GGUF probing (01 §7.6,
   capability badges in 09 §4) reads model files. Rule: `stet-llm` functions
   take `&[u8]` / parsed structs, never paths; `stet-host` (or server) does the
   reading. Same discipline as `verify.rs` (pure + `sha2`) cited as the pattern
   in 04 §4. Minor; state it once in the plan and move on.

### 2.4 The 12-module wiring backlog is a sequencing risk, not a graph risk

04 §1.1's "KEEP + WIRE UP × 12" is correct per module, but wiring twelve dead
modules in one pass is a big bang with no intermediate shippable state. Wire in
defect order (each step independently testable): `busy` → `verify` (+ capture
gate, 06 requirement) → `mod_release` + `sticky_keys` (one witness/one cap,
killing the H2 double-wait) → `circuit` (+ caller-side UIA deadline) →
`commit` (real undo, 04 §6-R6) → `hotkey` diff → `redact`/`recovery`/
`context_guard`-simplified. The capture-time `foreground_eligible` gate (04 §6,
06 §"ordering invariant" item 3) goes in the *first* step, not the last — it is
the H1 fix. Ranked §6.5.

---

## 3. Process topology: one host process (+ two sidecars)

### 3.1 Recommendation: agree with spec 04 §3.3 — orchestrator in `stet-host`, no daemon

One process owns hotkeys, capture, orchestration, and UI. The only other
processes are the ones that already must be: `llama-server` (C++ subprocess,
kill-on-close Job Object per 02 §7.6) and the UIA broker (COM sidecar, made
real per 04 §6-R1).

### 3.2 The argument the spec should have led with

V1 already *had* the daemon topology, and it did not prevent the flagship
failure: a hung target app hangs `handle_broker_request`, which the shipped
path calls **in the daemon thread** (`capture_agent.rs:666-672`; 04 §6-R1).
The daemon isolated the wrong boundary. The fault was COM (STA, blocking,
no caller-side timeout), and COM lived inside the "isolated" process. **Isolate
the fault, not the layer.** A daemon that calls UIA in-process is a second
failure domain that still hangs; a sidecar with a caller-enforced 250 ms
deadline plus the `circuit.rs` per-PID breaker (04 §1.1, currently dead) fixes
the actual hang regardless of how many other processes exist. Topology lesson,
stated once: process boundaries must coincide with fault boundaries (COM STA,
C++ server) or they are pure overhead.

Supporting points:

- **Hung target app:** handled by sidecar + deadline + breaker. Daemon adds
  nothing (see above).
- **llama.cpp supervision:** a Job Object with `KILL_ON_JOB_CLOSE` works
  identically from a host process (02 §7.6: `_attach_job_object` KEEP,
  repurposed). No daemon needed; the `launcher.rs` repurpose (04 §1.2) is the
  right call.
- **Restart/update semantics:** single process updates atomically (replace +
  restart). A daemon introduces two-version skew across the IPC seam during
  update — the exact class of bug `SUPPORTED_PROTOCOL_VERSION`/`parse_semver`
  machinery existed to manage (04 §2). Deleting the seam deletes the skew.
- **Single-instance + hotkey ownership become trivial.** No
  `_reconcile_hotkey_owner`, no `_path_stats`, no ctypes-vs-daemon ladder
  (02 §10.1 lists nine bridge-only mechanisms that die). This is the largest
  single complexity deletion in the plan.

### 3.3 The steelman for a daemon, and why it still loses

The one genuine daemon win is **fault isolation of the hotkey path from UI
crashes**: in a single process, a panel-render panic that escapes its boundary
takes global hotkeys down with it, and hotkeys *are* the product. Three-part
answer:

1. The mitigation is cheap and named: fix 04 §6-R2 first (remove
   `panic = "abort"` in the shipped profile, erase the `unwrap`s on the live
   path — `main.rs:196`'s mutex-poisoning unwrap in particular), keep a panic
   boundary around UI code, and keep panel rendering dumb (it renders a diff
   struct, never computes one).
2. Recovery is fast: hotkey re-registration on restart is milliseconds; the
   1409-retry ladder policy is KEEP (02 §2.4 verdicts).
3. The escape hatch is preserved: 04 §3.3 already names the
   `stet-host` + `stet-engine-worker` split with the `capture_complete`-first
   frame rule. Keeping `HostApi` as a trait (04 §2.1) rather than concrete
   methods is what keeps that hatch open — **do not let the trait dissolve
   into direct calls during implementation** (ranked §6.7).

Net: accept the small blast-radius increase; buy back the entire bridge. The
trade is clearly positive.

### 3.4 The in-process UIA call is the P0 topology bug — restated as an order

04 §6-R1 is the highest-priority finding in the whole spec set and I endorse it
without qualification: until `capture_uia` becomes an out-of-process round trip
with the deadline enforced *by the caller* (never the broker — a hung callee
cannot enforce its own timeout), every other reliability claim in the plan is
aspirational. Add two details the spec implies but does not state: the sidecar
pipe must use blocking reads on a dedicated thread (never the 5 ms busy-poll
from `main.rs:170`, per 04 §6-R5 — that pattern must be named as banned in the
sidecar protocol spec), and broker timeouts must feed `circuit.rs`
automatically, not via logs.

---

## 4. UI framework recommendation

### 4.1 What 09 §7 demands (the scorecard)

1. Token layer as data, no runtime stylesheet surgery. 2. Retained-mode (or
   equivalent) declarative per-widget states — ~10 components × ~5 states (09
   §6). 3. Per-monitor geometry at show time (OSD bug, 09 §5.2). 4. Frameless
   windows with custom hit-testing. 5. Native tray + menu. Plus locked
   constraints: monospace stack, mandatory redline word-diff with non-colour
   cues (09 §8: `−`/`+` prefixes), no clean-view toggle; and implied needs:
   keyboard traversal + `Ctrl+1..5` (09 §4), IME-correct text inputs (a text
   tool takes real input), fast cold panel show (06 ordering invariant forbids
   pre-capture windows, so post-capture show latency is the perceived latency).

### 4.2 Recommendation: **iced** (pure Rust, Elm architecture, winit backend)

- **§7.1 (tokens as data):** iced's `Theme`/stylesheet-struct model is
  literally tokens-as-data compiled in — the `THEME.replace()` string-surgery
  class of bug (09 §2.7) is unrepresentable. 20 tokens (09 §3.2) map to one
  struct; drift becomes a compile-time shape, not a runtime surprise.
- **§7.2 (declarative states):** Elm `Model → view` with style functions over
  widget status (active/hovered/pressed/disabled/focused) covers the 09 §6
  matrix directly, including the hover≠selected distinction (09 §2.3) as
  different match arms that a reviewer can see side by side.
- **Async fit (underrated, decisive):** the orchestrator streams SSE with
  progress + cancellation (01 §§1.2/8.4: 0.2 s polls, `cancel_event`). iced's
  `Subscription`/async-executor story is the only candidate where streaming
  progress, cancellation, and the idle-unload timer are first-class framework
  concepts rather than threads posting to a queue. This is the seam in §5 made
  easy.
- **§7.3–7.5:** winit gives per-monitor work-area queries at show time,
  undecorated windows with `WM_NCHITTEST` custom handling, and the `tray-icon`
  crate covers the tray (external but mature; same story for every native
  candidate — only Tauri bundles it).
- **Diff surface:** the redline panel is one custom canvas widget with full
  text-layout control (monospace, strikethrough spans, `−`/`+` gutters). More
  work than web, entirely bounded.
- Costs admitted: keyboard focus traversal is hand-rolled (09 §4 demands it —
  budget it explicitly, ~1–2 days); accessibility is weaker than Slint/web
  (no mature screen-reader story on Windows); text-input IME via winit is
  adequate, not great. None is disqualifying for a panel-plus-dialogs app whose
  primary surface is read-only diff plus buttons.

### 4.3 Runner-up: **Slint** — loses on control, not on polish

Slint wins on paper for §7.2 (state machines in the DSL), built-in frameless
support, keyboard nav nearly free, and the best accessibility story of any
native candidate. It loses for three structural reasons:

1. **The diff widget is the product, and Slint owns the render loop's
   vocabulary.** A custom word-diff with strikethrough spans, prefix gutters,
   and copy-exact-text semantics inside a `.slint` component is possible but
   fights the DSL; in iced it is one canvas impl with no ceiling. Bet on the
   framework where the hardest widget is easiest.
2. **Async-streaming impedance.** The correction pipeline is an async stream
   with cancellation and per-chunk progress; Slint's callback/timer model
   funnels all of that through `invoke_from_event_loop` plumbing, while iced
   speaks futures natively.
3. **Build-time DSL + event-loop ownership.** A second language (however small)
   in the build plus a framework-owned main loop that must coexist with the
   HWND pump thread (§5.1) is more interop surface than iced's plain-Rust
   program. Not fatal — just strictly more than the winner asks for.

If iced's accessibility gap later becomes a release blocker (enterprise/AT
users), Slint is the designated fallback — record that trigger now rather than
re-litigating the choice mid-build.

### 4.4 Why the rest lose

- **Tauri + WebView2 — rejected on mandate grounds, not technical ones.** It
  has the best rendering/accessibility story and trivial CSS tokens. But D-V2-01
  exists because two runtimes plus a bridge cost more than they give; Tauri
  reintroduces a *heavier* second runtime (system WebView2 with version skew
  across user machines) plus a JS↔Rust IPC boundary for every hotkey event on
  the latency-critical path. Adopting it would contradict the rewrite's own
  rationale. Kill it early and explicitly so it stops resurfacing.
- **egui — rejected by 09 §7.2 itself.** Immediate-mode means the 10×5 state
  matrix is re-derived match soup every frame, and an idle tray app must then
  carefully manage repaint-on-demand to avoid burning CPU for a static panel.
  Superb for tooling overlays; wrong shape for a state-rich settings surface.
  Its one real advantage (trivial custom diff painting) does not outweigh this.
- **Xilem — rejected on risk.** Pre-1.0, churning APIs, Windows the
  least-exercised backend, no tray story. Revisit in 18 months; not for the
  load-bearing shell of a rewrite whose premise is *reducing* maintenance risk.
- **Thin wgpu + custom shell — rejected on cost.** Maximum control over the
  diff, at the price of hand-rolling text layout, IME composition (note
  `DeferIme` in `context_guard.rs`, 04 §1.1 — the spec knows IME is real),
  accessibility, and every dialog widget. Man-years to reach what iced ships.
  Never for a team of this size.

### 4.5 De-risk: the framework spike (before any pipeline port)

Build, in order: (a) tray icon + menu on a message-only-friendly setup, (b)
frameless panel with custom hit-test + per-monitor OSD placement (09 §5.2),
(c) hotkey registration + the §5.1 thread split with the pump thread never
touching the framework loop, (d) the 20-token theme + `NavRow` hover≠selected.
If (c) fights the framework's event-loop ownership, that is the kill signal
for the candidate. Timebox: days, not weeks. `UNVERIFIED`: I did not spike any
candidate in this review (no builds per budget rules); the ranking is from API
and architecture fit against 09 §7, not from a bake-off.

---

## 5. Interaction seams (UI ↔ core)

### 5.1 The three-thread discipline (make 04 §3.3 explicit)

| Thread | Owns | May block on | Must never touch |
|---|---|---|---|
| Pump/OS thread (owns message-only HWND, `hotkey_host.rs` lineage) | `WM_HOTKEY`, BusyGate, target snapshot, capture+paste injection, UIA-sidecar call with caller-side deadline | Bounded local waits only: modifier-release cap, clipboard polls, ≤250 ms UIA deadline | Network I/O, SSE, LLM, framework event loop, any panel HWND |
| UI thread (framework main loop) | Panel/settings/OSD/tray HWNDs, theme, keyboard nav | Nothing long; all data arrives via channel | Hotkey HWND, `SendInput`, clipboard during capture |
| Worker pool (tokio, fenced) | Orchestrator, SSE client, retry, truncation recovery, history/config I/O via `spawn_blocking` | Network, server health, file I/O | Any HWND, any Win32 input/clipboard call |

Capture-then-show ordering (04 §3.3 invariant + 06 ordering invariant): steps
0–3 run on the pump thread with **no Stet window mapped**; only after capture
returns does the pump thread post `(text, target identity, fingerprint)` over
an mpsc channel to the UI thread, which paints the panel. The channel — not a
shared "is-capturing" flag — is the handoff. Cancellation (01 §1.2 step 21's
`cancel_event`) is a token the UI thread can set and the worker pool polls;
the pump thread needs no cancellation because its work is bounded by
construction.

### 5.2 R-2 is respected — extend it once

04 §3.3 R-2 ("pump thread must never block on network I/O") is respected by the
invariant as drawn: the LLM path leaves the pump thread at step 5. But "network
I/O" understates the rule. The pump thread also blocks on: the UIA sidecar
pipe (a hung target hangs the *caller* — 04 §6-R1's exact warning), clipboard
open contention, and chained modifier waits (06 H2: two independent 500 ms
caps). Extend R-2 to: **the pump thread blocks only on bounded local waits,
each with an explicit cap, totalling under ~1.2 s worst case; every wait that
can exceed its cap aborts with a typed reason** (feeding 06's `modifier_timeout`
/ `uia_timeout` / `foreground_self` vocabulary). The sidecar deadline is
enforced by the caller via a timed receive, never by trusting the broker.

### 5.3 The in-process API boundary, and async-vs-blocking per method

04 §2.1's `HostApi` trait is the right seam. Per-method threading:

- `capture_selection(deadline) -> Result<…, StetError>` — **blocking, pump
  thread only.** It is inherently synchronous Win32 (`SendInput`, clipboard
  polls, sidecar round trip). Do not `async`-ify it; async would only move the
  block onto an executor thread while lying about it.
- `verify_selection` — **blocking, pure** (`stet-core`, no I/O at all).
- `correct(req) -> …` — **async, worker pool only**, cancellable, streaming
  progress over a channel (not a callback — callbacks across the UI boundary
  recreate the re-entrancy the design is removing).
- `paste_text` — **blocking, pump thread only** (same HWND/input affinity as
  capture; needs the foreground re-verification gate, 02 §3.1).
- `register/unregister_hotkeys` — **blocking, pump thread** (diff-based,
  transactional with rollback per `hotkey.rs`, 04 §1.1).
- `undo_last` — **blocking, any thread but the pump thread preferred**
  (history JSONL + optional re-paste; keep off the hotkey path).
- Config/history/server-health — async callers use `spawn_blocking`; never
  expose a blocking read on the UI thread's critical show path (panel show
  latency is the perceived product latency once 06 bans pre-capture windows).

---

## 6. Ranked architectural disagreements

Ordered by blast radius (size of the mistake if the spec is wrong as written).

### 6.1 [P0] Specs 02 and 06 contradict on the instant shell — 06 must win

02 §9 (`_show_capturing_shell` TRANSLATE: "instant-shell UX is the product win")
directly contradicts 06's ordering invariant item 2 ("the shell is painted only
after capture completes… V1's instant shell is DROPPED in its current form:
it is the very thing that can steal the foreground mid-capture"). 06's
evidence (missing `first_paint` on press 1, the Qt-map vs
`SetForegroundWindow` race, H1 at `06:131-139`) is the stronger claim — it is
the only hypothesis that explains both F9 and Shift+F9 with a mechanism.
**Resolution:** DROP the pre-capture shell unconditionally; compensate for the
perceived-latency loss the 02 author feared by (a) showing the panel fast
*post*-capture (framework spike item (d), §4.5), and (b) an OSD-only path for
silent mode that never takes foreground at all (09 §5.2). Correctness over
perceived latency where the latency optimisation *is* the race. PLAN-V2.md must
record 02 §9 as superseded on this point — do not leave two specs disagreeing
into implementation.

### 6.2 [P0] R8's "hook primary, RegisterHotKey deleted" inverts proven vs unproven (04 §6-R8)

04 §6-R8 directs: hook becomes the trigger, `RegisterHotKey` deleted. The
evidence points the other way: `hotkey_host.rs` (612 L, LIVE, working) *is* the
proven trigger, while `hook.rs` is a self-described no-op skeleton
(`hook.rs:44-51`; zero live call sites, 04 §1.2) with system-wide
`WH_KEYBOARD_LL` latency exposure and antivirus scrutiny on every target
machine. A low-level hook that merely *observes* does not conflict with
`RegisterHotKey` — the "double registration" hazard exists only if both
*trigger*. **Resolution:** keep `RegisterHotKey` as the sole trigger owner;
scope the hook to modifier-state observation only (feeding `mod_release` +
`sticky_keys`, which need physical state `RegisterHotKey` cannot see), behind
the `lab.rs` acceptance runs 04 §1.2 already demands. Revisit hook-as-trigger
only with measured evidence that `RegisterHotKey` misses activations — which
no spec currently presents.

### 6.3 [P1] The pump thread's capture block needs an explicit budget (extends 04 §3.3)

04 parks steps 0–3 (worst case ≈ 0.88 s polls + 0.25 s UIA + modifier caps,
per 02 §2.6 and 06's timeline) on the pump thread with no stated ceiling. A
pump that is legitimately busy capturing is *correct* to queue a second
`WM_HOTKEY`, but an unbounded composition of caps (H2's chained 500 ms waits +
600 ms polls + 250 ms UIA + alternate-chord retry ≈ 2 s) makes the app feel
dead to a fast double-press and delays the tray. **Resolution:** collapse to
one witness / one modifier cap (06 requirement, kills H2 structurally), keep
the alternate-chord retry *inside* the deadline budget rather than additive,
and assert total pump-block < ~1.2 s in the harness (06's timing record,
`06:188-189`, already instruments every phase — add the assertion).

### 6.4 [P1] Invert `stet-server` → `stet-config` (04 §3.4)

As §2.3.1: server defines `ServerParams`; host maps. Rationale: config is the
highest-churn schema in V2 (00 §5's 31 duplicated pairs are being unpicked);
the supervisor must not recompile its interface every time a knob moves. Small
change now, large friction later.

### 6.5 [P1] Sequence the 12-module wiring; gate on the foreground check first (04 §1.1)

As §2.4. The substantive addition: the capture-time `foreground_eligible` gate
(mirror of `capture_agent.rs:385-387`'s paste gate) is not one item among
twelve — it is the H1 fix and goes in the first wiring step, with the 06 fault
injector (delayed window map 0–250 ms, `06:236`) as its acceptance test. A
wiring order that leaves the H1 gate for last ships months of "progress" with
the flagship defect still open.

### 6.6 [P2] `stet-error` types-only; declare history → core now

As §2.2/§2.3.2. Move `prompt_summary` to `stet-core`; add the `stet-history` →
`stet-core` edge for `TargetIdentity`/fingerprints to the graph before someone
duplicates the DTOs. Both are five-line plan changes that prevent named
anti-patterns.

### 6.7 [P2] Keep `HostApi` a trait — the engine-worker hatch depends on it (04 §§2.1/3.3)

§3.3's fallback split (`stet-host` + `stet-engine-worker`) is only cheap if the
in-process seam was programmed against, not around. Name the trait's mock
(`FakeHostApi` alongside `FakeEnv`'s precedent, `capture_agent.rs`) as a
deliverable: if the seam cannot be faked for tests, it cannot be remoted later
either. Test-fakability is the cheap detector for seam rot.

### 6.8 [P2] Reconcile `_MAX_REWRITTEN_CANDIDATE_CHARS = 3000` with the chunk DECIDE (01 §9)

01 §9 parks a hard 3,000-char ceiling on any edited unit as DECIDE while the
chunk policy (60 vs 250 vs whole-document, 01 §6.3) is open. These interact: a
whole-document win from `bench/chunking/` with a 3,000-char unit ceiling is
incoherent for long selections. **Resolution:** the benchmark must report the
unit-size distribution its winning policy produces, and the ceiling must be set
from that distribution — not as an independent constant. Do not let the two
DECIDEs close separately.

### 6.9 [P3] `looks_like_prose` / `contains_meta_commentary` need a caller audit before porting (01 §5)

01 §5 rows 1 and 19 already flag both as `UNVERIFIED` (no caller found in the
correction paths). If they are genuinely unreachable, porting them reintroduces
medium/high-false-positive classifiers (symbol-density prose rejection,
conversational-opener detection) that the pipeline survived *without*.
**Resolution:** grep-to-prove-callers before carrying either; default DROP. Do
not port classifiers on speculation — especially ones whose false-positive
profile (heavily punctuated prose, ALLCAPS-ish CJK per 01 §5 row 1) overlaps
real user text.

---

## 7. What I did not check (`UNVERIFIED` register)

- No framework bake-off was built (§4.5 specifies the spike instead); the iced
  > Slint > others ranking is from API/architecture fit vs 09 §7.
- `hotkey_host.rs:210-485` internals (whether `mod live` routes through
  `ffi_skel::window` or its own externs) — affects 06.2's effort, not its
  conclusion (04 §6-UNVERIFIED notes the same gap).
- Whether `focus_target::classify_foreground` has hidden callers via glob
  re-export (same 04 §6-UNVERIFIED item; settled by a `never used` build check).
- `bench/chunking/` results — all chunking positions in §§6.8/2.4 are
  conditional on `RESULTS.md`.
- The `app.py`-level hybrid salvage estimate (§1.1) rests on 00 §4's LOC census,
  not an independent UI-code read.
- Accessibility requirements beyond 09's text: if AT support is a release
  criterion (not just nice-to-have), the §4.2/§4.3 ranking flips to Slint first
  — get that criterion stated explicitly in PLAN-V2.md.
