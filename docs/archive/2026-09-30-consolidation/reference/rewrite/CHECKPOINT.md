# CHECKPOINT — plain-language status

> **Historical snapshot.** Planning was reconciled on 2026-09-26 in [the V2 package](../std%20v2/README.md). No app implementation has started. The audit below includes claims corrected in [EVIDENCE.md](../std%20v2/EVIDENCE.md); use the new handoff for next work.

> **Type:** `CHECKPOINT` — a snapshot you can read in a few minutes.
> Written in simple terms, no jargon without an explanation. Companion to
> `TEACHING.md` (term definitions) and `INDEX.md` (technical orientation).

---

## 1. Where we are

The audit is **done**. The rewrite is **planned**. Nothing has been built yet, and no V1
code has been touched.

**What has been produced:** ~600 KB of specification in `rewrite/` — 10 spec documents,
3 independent reviews, a verified defect register, a live benchmark with real measured
numbers, and the master plan. If you (or a new agent) had to start today, everything
needed is on disk.

---

## 2. What was wrong with V1 — the short version

Seven of nine findings share one shape: **it failed silently**. Nothing errored, nothing
logged, and the screen showed something that wasn't true.

| # | Problem | In plain terms |
|---|---|---|
| 1 | **Protected terms ignored on 3 of 4 paths** | Your "never change these words" list (brand names, proper nouns, `C++`) is only honoured when correcting in short chunks. On Shift+F9, on long selections, and with a custom prompt, the model sees the real words and may rewrite them. The Settings page gives no hint. **This is live in your app right now.** |
| 2 | **Shift+F9 can miss for a silly reason** | The app waits for the Shift key to be physically released, up to half a second. Hold Shift slightly longer and the press is thrown away — and reported as "no text selected", which is untrue. |
| 3 | **The "please select text" message lies** | At least five different failures all produce the *same* empty result, so the app cannot tell you which one happened. Two of them show the same message. This is why the bug is intermittent and invisible. |
| 4 | **The UIA helper isn't actually separate** | It's documented as running in its own process for crash isolation; the code calls it inside the main process. A hung app can therefore hang your hotkeys. |
| 5 | **A guard rejects good work** | Anything shorter than 60 characters that grows when corrected gets thrown away. Terse sentences are the case it breaks. |
| 6 | **The old eval harness scored deletion as success** | A test where the input was 1,280 words and the output was 12 words — 99% of the user's text destroyed — was recorded as `passed`. Nothing compared lengths. |
| 7 | **11 Rust modules are dead but "tested"** | They have passing tests and no code that uses them. The whole capture-safety layer was never actually running. |

Plus the UI debt: 36 colours that should be ~20, three layers of navigation in Settings,
21 contrast failures (worst is nearly invisible), and a settings page with 60 backend
knobs — 32 of which are duplicates of the other page.

---

## 3. Chunking and parallel — the answer you asked for

I ran a real benchmark: 12 measured runs, a 2B model, on your machine, CPU-only (your
Hermes runtime had the GPU).

**The old belief was wrong.** The previous plan claimed that sending a whole document in
one request silently truncates it. **It doesn't.** A 741-word document came back at
741 words, all 37 sentences in order, and a clean stop. A 30-sentence markdown document
came back 30/30, all intact. Repeated twice, same result.

### Is chunking better than one pass?

**For normal text: no.** Chunking was *not* more accurate — same error-fixing rate, and
it was slower because the instructions get re-sent for every chunk.

| Approach | Error-fixing | Time | Output length |
|---|---:|---:|---:|
| One pass (whole document) | 0.895 | **56 s** | 1.00× — unchanged |
| Chunks of 250 words | 0.895 | 55 s | 1.00× |
| Chunks of 120 words | 0.895 | 58 s | 1.00× |
| Chunks of 60 words | **0.842 — worse** | 63 s | 1.00× |
| Chunks of 40 words | 0.895 | 69 s | 1.00× |

Two things worth noticing:

- **60-word chunks — which is exactly what your app is locked to — scored worse than
  both 40 and 120.** That locked constant looks wrong.
- On formatted text, chunking made the output **32% longer**, and on text full of URLs
  and paths it made it **47% longer** while actually missing more of the original. The
  document changes shape, not just wording.

### Where one pass leaked — and it is NOT a chunking result

One measurement stood out: on text full of URLs and paths, one pass kept **10 of 17**
protected items, chunked kept **16 of 17**.

**I framed this wrong the first time, and the correction matters.** Chunking and masking
are **completely independent features** — one decides how text is *split*, the other
decides what the model is allowed to *see*. A masking number cannot be evidence for a
chunking policy. What the data shows is a **correlation with an unproven cause**.

**The likely cause (a hypothesis, not a finding):** in one pass the model has to emit all
17 placeholder markers in the right order across one long answer; chunked, each piece
only carries one or two. If that is the real variable, the thing that matters is **how
many protected items a single answer must track** — and chunking is just one way to
reduce that number, not the reason.

**Two reasons to be cautious:** it is **one run each** (10/17 vs 16/17 on a single
repetition is a hint, not proof), and the chunked run came back **47% longer**, so it may
have partly *regenerated* those sentences rather than faithfully preserving them.

**The honest conclusion:** this is a **masking** issue, and masking is an input-side
problem that gets fixed input-side (fewer protected items per answer, restore by
position). It is not a reason to chunk.

### So what actually drives the chunking decision

Chunking is only worth doing for **one** reason in this app: **the text does not fit the
model's context window.** Nothing else.

| Input | Action |
|---|---|
| Fits in the context window | **One pass.** Chunking here costs time, inflates the output, and fixes nothing |
| Does not fit | **Split into sequential chunks**, in order |

Everything else I measured simply says "don't chunk text that already fits": same
accuracy, slower, and on formatted text the output grew by 32–47% and missed *more* of
the original.

---

## 4. What's killed, what's kept

### KILLED

| Thing | Size | Why |
|---|---|---|
| **Every output-inspection guard** | — | Hallucination ratio, hunk guard, post-splice word-ratio, repetition/echo/refusal/no-change detectors, corruption detector. All you asked for: models improved, and these cause silent problems of their own |
| **The dictionary typo pre-pass** | `typos.py`, **4,391 lines** | 4,300 hardcoded misspellings; context-blind, English-only. The LLM does the job now |
| **The Python↔Rust bridge** | **2,632 lines** (Rust + Python) | Named pipe, JSON messages, HMAC handshake, frame codec, dual hotkey ownership. Exists only because there are two runtimes |
| **The whole Python app** | **30,085 lines** | Replaced by Rust |
| **The test suite** | **25,074 lines** | It tests the old structure. New tests are written from the specs |
| **The "instant shell" window** | — | It's half of the hotkey race; the window now appears *after* capture |
| **32 duplicate settings keys** | — | The chat page repeats almost every engine knob |

### KEPT

| Thing | Why |
|---|---|
| **Masking / link protection** | It's an *input* swap, not a judgement about the model's output. Free, and it saves 7-of-17 links |
| **Thinking-token stripping + preamble stripping** | Mechanical text cleanup. Removes a known prefix; never throws the model's work away |
| **Most of the Rust core** | 8,541 lines already written and working — hotkeys, capture, paste, Win32 |
| **llama.cpp server** | Stays as a subprocess (research into alternatives is running now) |
| **Notes, dictation, email, + a new casual/social template** | Your template set, being rewritten for small models |

**The one-line rule for the new code:** *if code can throw the model's output away, it's
a guard, and it doesn't belong.*

---

## 5. The plan, in order

| Phase | What | Why this order |
|---|---|---|
| **P0** | Small throwaway prototype of tray + window + hotkey | The UI framework is the riskiest choice; prove it before committing |
| **P1** | One working path end to end: hotkey → capture → correct → diff → paste | A running app before anything else exists |
| **P2** | Fix the real defects: honest error reasons, the 3-of-4 masking gap, the focus race | Close what users actually hit, while the app is small |
| **P3** | The LLM layer: prompts, masking, server supervision, streaming | As *data and behaviour*, gated by the new eval |
| **P4** | The UI: colours, all screens, restructured settings | Biggest job; done against a working engine |
| **P5-P7** | Import old settings/history, packaging + updater, then delete Python | Migration matters to existing users |

**The one lesson baked into the order:** your last Rust attempt built layers separately
and ended up with 11 tested modules nothing calls. So: **one thin working path first,
then grow it.** Never build a piece no user action can reach.

---

## 6. Backends — should we leave llama.cpp?

**Verdict: keep llama.cpp. Don't switch.** Full report in `rewrite/research/backends.md`
(377 lines, 76 sources, every performance number labelled self-published vs independent).

**I was wrong and you were right about "FreeToken".** I guessed it was a misremembered
name. It is real: UC Berkeley / UT Austin, released 17 Aug 2026, Apache-2.0, ~12.7k stars,
[arXiv:2608.16157](https://arxiv.org/abs/2608.16157), independently covered by InfoQ.

**One correction to the mechanism.** It does not move whole *layers* to CPU. It keeps the
non-expert weights on the GPU and moves only the **routed expert weights** to a CPU pool,
exposing spare VRAM as a cache. Its clever part: on a cache miss it splits the work
between *copying over PCIe* and *running on CPU in place*, in a ratio it **measures on
your specific machine**.

### Why it doesn't help you

**FreeToken's own numbers show parity, not a speedup, when the model fits in VRAM** —
74.98 vs 74.98 tok/s, cache dormant. Your 1–8B models fit in 6 GB entirely. The 1.3–2.3×
gains are only for models whose experts *don't* fit.

The physics that decides it: your CPU's memory bandwidth is roughly **1/5 to 1/6** of the
GPU's. So MoE-offload buys you the ability to run a **bigger** model, not a **faster**
one. Different question.

And it fails every switching check for your app: **Linux-only documented install**, needs
**CUDA 13 / driver r580+** (special on a laptop 3060), loads **safetensors not GGUF**,
open Windows crash bugs (#452, #453), and 320 open issues.

### The useful part — something you can use today

Your **current** binary already has MoE offload. I checked:

```
-cmoe, --cpu-moe         keep all MoE weights in the CPU
-ncmoe, --n-cpu-moe N    keep the MoE weights of the first N layers in the CPU
```

So you can run a model **bigger than your 6 GB today**, by keeping the expert weights on
CPU — no backend change, no rewrite. Worth trying, because "a bigger model that runs
slowly" may beat "a 2B that runs fast" for correction *quality*. That is a quality
question, and it's testable with your existing setup.

---

## 7. Your three answers, recorded

| Your answer | What I've done |
|---|---|
| **Telemetry** — full local logs, nothing sent automatically, user sends manually | Recorded as `D-V2-06`. This *deletes* work (no telemetry layer at all) and means logs can be verbose, which is what makes the silent-failure bugs diagnosable. One-click "copy diagnostics" stays |
| **Diff view** — keep the before/after redline | Recorded as `D-V2-07`. It was already locked; I've noted explicitly that it is **not** what the accessibility question was about |
| **Chunking** — chunk only when the text exceeds the context window; erase the rest; build a robust fit check | Recorded as `D-V2-03`, now **CLOSED**. Full spec written, including the hard part (see below) |

### My accessibility question — what it actually meant

It was **not** about the diff view. It was: *should the app work for people who are blind
or low-vision and use a **screen reader** (Windows Narrator, NVDA)?* That means the UI
exposes the diff and the buttons to non-visual users.

**It only matters for one reason:** the two UI frameworks differ sharply. `Slint` has a
good screen-reader story; `iced` (currently preferred) is weak. So the answer picks
between them. **Deferring it is fine** — but then we accept that a11y comes later, which
is harder to retrofit.

My suggestion: **defer it**. This is a fast, keyboard-first tool for writing correction;
screen-reader support matters most for content-heavy apps, and you can revisit it once
the framework choice is proven. But it's your call, and it's the last open decision.

### The hard part of the chunking decision (being upfront)

"Does it fit?" sounds simple and isn't, because it's a **tokens** question and the app has
never actually counted tokens — it *estimates* from word count, which is wrong in both
directions (a 741-word document is far more than the ~1,100 tokens the current formula
guesses; URLs and code are far denser).

So the real work is: **count tokens properly**, reserve space for the output *plus* the
instructions, read the true budget from the server, and **check `finish_reason` on every
response** — because when a model runs out of room it does not error, it just stops
mid-sentence and looks finished. That silent stop is the same failure class as your other
bugs. Full spec in `rewrite/bench/chunking/RESULTS.md` §4.1.

---

## 8. Still open

- **Accessibility** — defer or require? (My suggestion: defer.)
- **"Write Like You"** — keep the paste-3-samples feature, or drop it as redundant with
  the new casual/social template?
- **Next:** the keep/kill/translate manifests, then the P0 prototype.
