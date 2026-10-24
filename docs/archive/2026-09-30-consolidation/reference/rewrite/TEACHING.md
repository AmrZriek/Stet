# TEACHING — software engineering, in plain language

> **Who this is for.** Amr, who learned to code through AI assistance and does not
> assume familiarity with standard terminology. Every term below is explained using
> **your own codebase** as the example, because a concept makes sense when you can
> see it biting you somewhere real.
>
> **How to use it.** You do not need to read this front to back. When a term appears
> in a plan or a spec that you do not recognise, look it up here. This file grows as
> we work — new terms get appended with the thing in Stet that demonstrates them.
>
> Last updated: 2026-09-13.

---

## Part 1 — The vocabulary you keep meeting

### Code and system terms

**Runtime.** The thing that has to be installed and running for your code to work.
Python is a runtime: your app cannot run on a machine without Python present. Rust
compiles to a native `.exe` with no runtime. This is a large part of why your
installer is 60+ MB and needs a Python payload.

**Compiled vs interpreted.** Interpreted (Python) means the computer reads your code
line by line *while running it*. Compiled (Rust) means a separate step translates
your code into machine instructions ahead of time. Compiled is usually faster and
fails earlier — at build time instead of while a user is clicking.

**Process.** One running program. Your `Stet.exe`, each `llama-server.exe`, and the
UIA broker are separate processes. Processes cannot share memory directly; they must
talk through a **pipe** or similar.

**IPC (Inter-Process Communication).** The mechanism two processes use to talk. Your
V1 uses a named pipe (`\\.\pipe\stet_ipc_v2`) where Python sends JSON messages to the
Rust core. This is the "bridge" we are deleting.

**FFI (Foreign Function Interface).** Calling a function written in one language from
another. Your Rust code calls Windows functions (`SetForegroundWindow`, `SendInput`)
through FFI. FFI is unavoidable — Windows is written in C. What is *avoidable* is
FFI between **your own** two languages, which is what the bridge does.

**JSON-RPC.** A convention for sending "run this function with these arguments" as a
JSON message over a pipe or network. It is how V1 Python asks Rust to capture text.

**Serialization.** Converting live data into bytes (usually text) so it can cross a
boundary, then back again. Every cross-process message is serialized. It costs
time, and it means the two sides must agree on the shape — which is how you get
version-mismatch bugs.

**Crate.** Rust's word for a package/library. Your `crates/stet-core` folder is one
crate.

**Idempotent.** Doing it twice has the same effect as doing it once. Your
`_register_hotkey()` is described as idempotent in your notes — calling it
repeatedly is safe. This is a good property: it turns "did the registration
succeed?" from a question into something you can just retry.

**Pure function.** A function that (a) always returns the same output for the same
input, and (b) does not touch anything outside itself — no files, no network, no
clipboard. Pure functions are easy to test, because you just call them with inputs
and check the output. Your spec proposes making `stet-core` "pure decisions only" —
meaning the hotkey logic can be tested without Windows, a clipboard, or a running app.

**Side effect.** Anything a function does beyond returning a value: writing a file,
opening the clipboard, changing a setting. Side effects are where bugs hide, and
where tests get hard. Separating pure logic from side effects is one of the oldest
tricks in this field.

**Race condition.** Two things happen at the same time, and the result depends on
which finishes first. **This is your intermittent hotkey bug.** The "capturing
shell" window is being drawn at the same moment the capture code is reading the
clipboard, and sometimes the window wins and steals the selection first.
Races are evil because they are intermittent — they pass tests and fail for users.

**Deadlock / hang.** Two things each waiting for the other, so neither proceeds.
Your notes mention COM calls that can "deadlock if the target app's UI thread is
frozen" — that is why the UIA capture has a timeout.

**Blocking.** A call that freezes your code until it finishes. `sleep(0.15)` blocks
for 150 ms. Blocking on the wrong thread (like the one that handles your hotkeys)
makes the whole app feel dead.

**Thread.** A path of execution inside one process. One process can have many. Your
app has a Qt main thread (draws the UI), a capture worker thread, an IPC reader
thread. **The rule you already have in your docs is correct and important: never
touch UI objects from a non-UI thread.** It causes crashes that look random.

**Enum (enumeration).** A type that can be exactly one of a fixed list of named
options. This is the fix for your hotkey bug. Right now the capture function returns
`""` (empty text) for *at least five different situations* — nothing selected, a
terminal refusal, our own window having focus, and so on. So the code literally
cannot tell them apart, which is why the message is wrong and the log is silent. An
enum would say `NothingSelected` vs `ForegroundWasOurOwnWindow` vs
`ModifierWaitExpired` — five distinct answers instead of one.

**Type system / "make illegal states unrepresentable".** A slogan for using the type
system to prevent bugs rather than detect them. If the capture result *must* be one
of five named things, then "we don't know why it failed" becomes impossible to
express in code. This is the single most valuable technique for your rewrite.

**Guard.** Code that checks whether a result is acceptable and rejects it if not.
Your hallucination guard measured "how different is the output from the input?" and
threw the result away if it was too different. Guards are a patch on a problem,
added after the fact.

**Sentinel / masking / placeholder.** Before sending your text to the model, you
replace fragile things (URLs, file paths, emails) with a fake token like
`__STET_PROTECTED_1__`. The model edits the text; afterwards you put the real URL
back. Why: models mangle URLs. This is cheap and it works, which is why it stays.

**LLM guard (hallucination guard).** Your old code that asked "did the model change
too much?" and reverted if so. You are removing it because (a) models got better and
(b) it is bloat that costs time and rejects good edits.

**Refactor.** Changing how code is organised without changing what it does.

**Regression.** A bug you had already fixed that comes back.

**Technical debt.** Work you skipped that you will pay for later, with interest.
Your `app.py` at 3,661 lines is accumulated debt.

**Dead code.** Code that nothing calls. Your tree has real examples: 11 Rust modules
with zero callers outside their own tests, and `looks_like_prose` /
`contains_meta_commentary` which are defined and never used anywhere.

---

## Part 2 — How software is built (the parts that matter for your rewrite)

### Vertical slice vs horizontal layering

**Horizontal** means building a whole layer first: all the database code, then all
the API, then all the UI. **Vertical slice** means building one thin path all the way
through: hotkey → capture → correct → show → paste, working end to end, then adding
to it.

Your last Rust attempt was horizontal. That is why you have 11 tested modules with no
callers: they were each "a layer" built before anything was wired together. The fix
is not better code — it is **building order**. One working slice first, always.

### Why frameworks matter so much

A **framework** is a large body of someone else's code that decides how your app is
structured. PyQt6 is your current framework. It is "retained mode", meaning you build
a tree of widget objects that persist and change over time.

**Immediate mode** (like egui) means you redraw everything, every frame, from
scratch. Simpler to write, worse for a settings-heavy app that mostly sits still.

**Elm architecture** (used by iced) means your app is: a State (data) → a view
function that draws State → messages that produce new State. The appeal is that
state is explicit and you cannot accidentally have the UI and the data disagree.

Choosing a framework is the highest-risk decision in the rewrite because it touches
every screen. That is why the plan requires a small "spike" (a throwaway prototype)
before committing.

### The three-tier test idea

- **Unit test** — call one pure function, check the result. Fast, cheap, no OS
  needed.
- **Integration test** — check that two real pieces work together (e.g. config file
  saved and reloaded).
- **Live test** — needs the real model and real hardware. Slow, and it measures the
  *model's* behaviour, not your code's correctness.

Your instinct that the eval folder is separate from the test suite is exactly right:
`cargo test` proves your *code* is correct; `eval/` measures whether the *model* is
good. Never mix them, and never put a live test in CI.

### CI (Continuous Integration)

An automated system that runs your tests whenever you save code, so you find out
immediately if you broke something. Your `.github/workflows/` files are CI.

### WCAG and contrast ratios

An accessibility standard. A contrast ratio measures how readable text is against its
background — 4.5:1 is the minimum for normal text, 7:1 is the stricter standard.
Your theme has 21 places below 4.5:1, the worst at 1.5:1 (that is nearly invisible).
This section is in the design doc so you can see *why* the numbers were changed, not
just that they were.

---

## Part 3 — The rewrite, explained as decisions rather than code

### Why your instinct about guards is right

You said: drop the guards because models got better and you want less bloat. In
engineering terms you are **removing a workaround whose original cause is gone**.

Guards were a *detection* strategy: let anything happen, then try to notice when it
went wrong. Detection has two costs — the code itself, and false alarms.

The stronger strategy is **prevention**: make the bad outcome impossible to produce.
Your single most effective prevention tool here is to **stop asking the model to
reproduce text it was not asked to change**. A small unit of work, with a clear
instruction, is something even a 2B model gets right. Your own benchmark run supports
this: on a 741-word document the model fixed 17 of 19 planted errors, made 0 edits to
correct text, and changed nothing in length.

### But keep the protection, and here is the evidence

On a URL/path-heavy document, the same setup lost **1 of 17 protected tokens** — and
nothing was truncated. That failure is caught only by the sentinel check, which is
cheap. So: drop the expensive speculative guards, keep the cheap deterministic checks.
The benchmark is what turns that from an opinion into a decision.

### Why documentation is a build artifact, not paperwork

You asked for everything to be in MD files. In engineering terms you are keeping the
**specification** separate from the **implementation**. The reason it matters: V1's
knowledge is currently *fused* into 30,000 lines of Python. When you delete the
Python, if the knowledge only existed as code, it is gone. Writing it down first is
what makes "carry the logic, not the code" possible at all.

### What "flawless from the first write" really means

Not zero bugs. What you can actually achieve:

1. **Fail loudly, not silently.** A named error enum beats an empty string.
2. **Fail locally, not globally.** A crash in the settings window should not take
   down your global hotkeys.
3. **Fail once, not intermittently.** A race condition is the worst class of bug
   because re-running "sometimes" fixes it. Find them by removing the concurrency,
   not by testing harder.

Every one of Stet's current top bugs is a silent failure: a truncated document scored
as "passed", an empty capture indistinguishable from a real one, dead modules
sitting green in CI. That is the pattern to break.

---

## Part 4 — Terms we will meet next

Will be filled in as they come up, each grounded in something in your code.

| Term | Plain meaning | Where we will see it |
|---|---|---|
| *(pending)* | | |
