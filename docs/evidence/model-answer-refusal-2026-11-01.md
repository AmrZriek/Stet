# "Here is the corrected version", then notes, then a refusal — 2026-11-01

## What the owner reported

While the app was running, a capture answered with "here is the corrected version", went on
in notes form, and stopped after two tries.

## What the app's own log shows

`%LOCALAPPDATA%/Stet/V2/logs/` (owner profile, content redacted by the owner's setting):

- One capture, job 7: 664-character original, 153 selected tokens, ended
  `correction_failed · admission_layout_mismatch` after 21.3 s.
- Two completions in that one capture:
  1. `max_tokens` 306 — `finish_reason: "length"`, 1159 characters: cut off by the output
     budget (`max(2 × selected tokens, 256)`), which is the automatic regeneration case.
  2. `max_tokens` 612 — `finish_reason: "stop"`, 2268 characters, 609 completion tokens.
- The second answer was 3.4× the length of the selection and was refused by the layout gate:
  `admission_error: Protection(LayoutMismatch)`.
- No crash. The only `process_panic` in the log belongs to an earlier process (pid 14136,
  2026-10-30, `source_line: 371`), not to this run. "It died" was the refusal, which offers
  the recovery actions rather than closing.

The capture took the whole-document route: it recorded `completion_attempts` and no
`chunk_reports`, and one 153-token measurement covers all 664 characters. Multi-line captures
go through the per-line route by default (`correct()`, "Multi-line text is corrected line by
line by default"), so this selection was a single line.

## Cause: the model answered the text instead of correcting it

The selected text was a request addressed to an assistant ("write a handoff for this
session… keep the notes short and put them under a heading…"), and `Ling-3.0-tiny`
(8B, Q4_K_XL) — the model loaded on `llama.exe` build 11554 — carried it out. A preamble
ending in a line break plus note-style headings changes the line structure, so the layout gate
refused the result. The gate behaved exactly as designed: nothing was replaced, the original
was retained, and the refused text stayed on screen as labelled evidence.

## Reproduction

Through the real engine, with the same server binary and model
(`stet-v2-engine --example admission-repro`), on a 679-byte two-line instruction-shaped
input: `Admission(Protection(LayoutMismatch))`, `breaks_equal=false` — the same refusal.

Directly against the model on the same server and the production wrapper:

| Selection | Result |
|---|---|
| 709-char single-line prose | 712 characters, one line — would be admitted |
| 679-char two-line prose/instruction mix | two paragraphs separated by an inserted blank line (`[405, 0, 275]` where the original was `[400, 277, 0]`) |
| 678-char single-line request | one line, no preamble — would be admitted |

## What was tried and rejected

Three prompt-level mitigations were measured against the same server and model, each on the
input that fails:

| Mitigation | Answer's line lengths | Outcome |
|---|---|---|
| line count in the layout slot ("exactly 3 lines…") | `[405, 0, 274]` | refused |
| final-position clause ("do not insert an empty line…") | `[405, 0, 275]` | refused |
| specific feedback retry ("your answer inserted an empty line…") | `[680]` | refused (merged instead) |

None changed the model's answer, so no prompt change was shipped. Rewriting the reviewed
`WRAP-V2-FULL-1` wrapper for a hypothesis the model cannot follow would have spent the
reviewed prompt bytes for nothing.

## What changed

`crates/stet-desktop/src/main.rs`: an admission refusal now names the one cause the gate cannot
see. When the model wrote at least twice as much as the selection (ignoring whitespace, and
only for selections of 200 characters or more), the reason is prefixed with
"The model wrote about N times as much text as you selected, which usually means it answered
the text instead of correcting it." The cause leads so the reason's own closing advice
("choose a different model or strength…") stays the single next action. It is display text
only: no gate, no threshold and no admission rule changed.

Tests: `a_refusal_names_an_answer_written_instead_of_a_correction` and
`a_short_selection_never_gains_the_answer_sentence` (unit, `stet-v2-desktop`); the desktop
unit suite is 85/85.

## Remaining

- The failure itself is model capability: this 8B Q4_K_XL model (5.34 GB
  `Ling-3.0-tiny-UD-Q4_K_XL.gguf`) does not keep the instruction contract on request-shaped
  text, and the owner has confirmed it is already the larger model on this machine. The app's
  answers are the per-line route for multi-line selections, and the refusal sentence above.
- The stored server is b11554, whose supported architecture set is the reason the `lfm3` model
  cannot load (`model-load-message-2026-11-01.md`). Both open items are the same decision:
  which server and model this install should run.
