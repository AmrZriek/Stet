# Independent Quality & Adversarial Review Report

**Agent**: `reviewer_1`  
**Archetype**: `teamwork_reviewer`  
**Roles**: Reviewer, Adversarial Critic  
**Review Target**: Work product of `worker_remediation_1` across `crates/stet-core`, `crates/stet-native`, and `crates/stet-native-tests`  
**Date**: 2026-11-13  

---

## 1. What This Change Does

This change resolves operational issues discovered in log forensics and architectural audits for the Stet application. It relaxes over-strict layout and syntax admission rules in `stet-core` so that paragraph blank-line normalization and adjacent punctuation adjustments by the language model are admitted without compromising document structure. In `stet-native`, it expands double-read retry budgets with progressive backoff to prevent false `target_mismatch` refusals on sluggish Electron/VS Code editors, and decouples clipboard capture from UI Automation (UIA) `document_complete` requirements to enable reliable fallback on non-UIA controls.

---

## 2. Review Summary

**Verdict**: **APPROVE**  
**Integrity Assessment**: **CLEAN (Zero Integrity Violations)**  
- No hardcoded test results or expected outputs embedded in logic.
- No dummy, mock, or facade implementations.
- No task bypasses or delegation to unauthorized external tooling.
- All verification outputs independently reproduced from actual compiler and test suite executions.

---

## 3. Detailed Verification of Required Dimensions

### 3.1 Dimension 1: Paragraph Blank Line Clamping (`run.min(2)`)
- **Location**: `crates/stet-core/src/protection.rs:377-392`
- **What it does**: `break_runs` iterates through `logical_chars(text)`, counting consecutive line breaks (`\n`) separated only by whitespace. It records `count.min(2)` for each run.
- **Correctness & Invariant Preservation**:
  - A single newline (soft line break, list item, poem verse) yields `count = 1`. `1.min(2) == 1`. Single line breaks are never collapsed or conflated with paragraph breaks.
  - A standard paragraph break (2 newlines, i.e., 1 blank line) yields `count = 2`. `2.min(2) == 2`.
  - Normalization by an LLM between 2, 3, or more blank lines (e.g., `\n\n\n` -> `\n\n`) both map to run length `2`. `[2] == [2]`, admitting harmless paragraph spacing normalization.
  - Deleting a paragraph break (`\n\n` -> `\n` or space) yields `[1]` or `[]` vs `[2]`, which strictly triggers `ProtectionError::LayoutMismatch` and refuses the replacement.
  - Adding an unauthorized paragraph break (`\n` -> `\n\n`) yields `[2]` vs `[1]`, strictly triggering `LayoutMismatch`.
- **Verdict**: **Verified Correct and Safe**.

### 3.2 Dimension 2: Prose Punctuation Trimming in `signature_token`
- **Location**: `crates/stet-core/src/protection.rs:565-590`
- **What it does**: Trims leading and trailing prose punctuation (`,' | '.' | '!' | '?' | ';' | ':' | '\'' | '"' | '’' | '‘' | '”' | '“'`) from non-XML tokens before signature hashing.
- **Safety & Boundary Evaluation**:
  - XML tags (starting with `<`) and XML entities (starting with `&` and ending with `;`) are explicitly excluded from trimming (`if !token.starts_with('<') && !(token.starts_with('&') && token.ends_with(';'))`). XML markup syntax is 100% untouched.
  - CommonMark delimiter characters (`*`, `_`, `~`, `#`, `>`, `[`, `]`, `(`, `)`, `` ` ``, `-`, `+`) are strictly absent from `is_prose_punct`.
  - If punctuation is adjusted adjacent to emphasis (e.g., `*word* , test` -> `*word*, test`), prose punctuation does not pollute the delimiter token signature.
  - Attempting to invent new Markdown formatting delimiters in prose (e.g., adding `~strike~` in plain text) introduces new non-prose tokens that cannot be trimmed away, strictly triggering `ProtectionError::SyntaxMismatch`.
- **Verdict**: **Verified Correct and Safe**.

### 3.3 Dimension 3: Double-Read Verification Retry Budget (`MAX_VERIFY_CHECKS = 4` with Backoff)
- **Location**: `crates/stet-native/src/token.rs:387, 565`, `crates/stet-native/src/transaction.rs:569, 829`
- **What it does**: Increases `MAX_VERIFY_CHECKS` from 2 to 4 (allowing up to 3 retry checks). In `transaction.rs`, each retry check executes linear progressive backoff: `backoff_ms = checks * 15 + 10` ms (check 1: 25ms, check 2: 40ms, check 3: 55ms, total maximum sleep budget: 120ms).
- **Responsiveness vs. Liveness**:
  - Responsive windows (Notepad, native Win32 controls) that pass on check 1 experience **0 ms sleep**.
  - Slow editors (Electron, VS Code, Slack) that require 30–80 ms for cross-process UIA tree synchronization succeed on check 2 (25 ms) or check 3 (65 ms total delay), preventing false `target_mismatch` errors.
  - Truly lost targets (foreground window change, target process exit, or user input events) immediately fail the retry precondition (`self.platform.foreground() == hwnd && self.platform.process_start(pid) == Some(start) && self.epochs.focus() == focus_epoch && self.epochs.input() == input_epoch`) and exit without sleeping.
- **Verdict**: **Verified Correct and Safe**.

### 3.4 Dimension 4: Non-UIA Clipboard Fallback Decoupling
- **Location**: `crates/stet-native/src/transaction.rs:703-784, 886-954`
- **What it does**:
  - `capture_via_clipboard` accepts `witness.outcome == CaptureOutcome::Unsupported` alongside `CaptureOutcome::Selected`.
  - When UIA witness does not provide a complete document (`d.document_complete` is false or `witness.data` is missing/unsupported), the fallback token is safely constructed using the copied text, window HWND as element runtime id fallback, and `ControlSignature::new("NonUia", "Window", "")`.
  - In `observe_fallback`, non-UIA targets execute window stability checks (`foreground == hwnd` and `process_start == pid_start_time`) rather than failing on absent UIA document text.
  - Target identity, process liveness, and physical key state are strictly checked before injection.
- **Verdict**: **Verified Correct and Safe**.

---

## 4. Adversarial Challenge & Stress-Test Results

| Scenario / Hypothesis | Expected Behavior | Actual Behavior | Result |
|---|---|---|---|
| **Adversarial Scenario 1**: Attacker attempts to change document layout by collapsing paragraph breaks (`\n\n\n`) into a single soft newline (`\n`). | Refused with `LayoutMismatch`. | `break_runs` maps `\n\n\n` to `[2]` and `\n` to `[1]`. `[2] != [1]`. Rejected with `ProtectionError::LayoutMismatch`. | **PASS** |
| **Adversarial Scenario 2**: Attacker injects markdown delimiters (`~strikethrough~`) into editable prose. | Refused with `SyntaxMismatch`. | Delimiter `~` is not in `is_prose_punct`. New delimiter token appears in syntax signature. Rejected with `ProtectionError::SyntaxMismatch`. | **PASS** |
| **Adversarial Scenario 3**: User switches active window or presses modifier keys while verification retry loop is sleeping. | Abort immediately without injecting. | Pre-injection guard in `verify_before_injection` checks `keys_down` and `foreground_hwnd == token.hwnd`. Exits immediately with `refused(keys_held)` or `refused(focus_lost)`. | **PASS** |
| **Adversarial Scenario 4**: Non-UIA window dies or PID is recycled between capture and replacement injection. | Abort immediately without pasting. | `process_start(t.pid) != Some(t.pid_start_time)` detects PID reuse; `observe_fallback` returns `refused(target_mismatch)`. | **PASS** |
| **Adversarial Scenario 5**: Password box or protected field returns UIA data during fallback capture. | Abort immediately with `refused(protected)`. | `if data.is_password { return Err("refused(protected)"); }` executes in both UIA and fallback branches. | **PASS** |

---

## 5. Independent Verification Evidence

All test suites were independently executed from the command line:

1. **Pure Logic Core Tests**:
   - Command: `cargo test -p stet-v2-core`
   - Outcome: **64 passed, 0 failed** in 3.30s.
2. **Native & Platform Integration Tests**:
   - Command: `cargo test -p stet-v2-native -p stet-native-tests`
   - Outcome: **187 passed, 0 failed, 2 ignored (clipboard mutating)** in 19.3s.
3. **Desktop App & Startup Tests**:
   - Command: `cargo test -p stet-v2-desktop`
   - Outcome: **169 passed, 0 failed, 1 ignored (child process fixture)** in 20.0s.
4. **Evidence Guard Tests**:
   - Command: `pwsh -NoProfile -File tools\verify\test-evidence-guards.ps1`
   - Outcome: **6 offline provenance/containment guards passed**.
5. **Web Frontend Contract Tests**:
   - Command: `pwsh -Command "node --test (Get-ChildItem crates\stet-desktop\web\tests\*.test.mjs).FullName"`
   - Outcome: **252 passed, 0 failed** in 796ms.
6. **Technical Debt Scan (`ponytail-debt`)**:
   - Command: `git grep --no-index --exclude-standard -nE "(#|//|/[*]) ?(shortcut|ponytail):" crates/`
   - Outcome: **0 matches found** (clean code, zero shortcuts).

---

## 6. Findings

### Must Fix
*None.*

### Should Fix
*None.*

### Nice to Have
*None.*

---

## 7. Compliance with `ponytail-core`

The remediations strictly adhere to `ponytail-core`:
- **Minimal Complete Changes**: No speculative refactoring, no unused parameters, no unnecessary abstractions.
- **Error Preservation**: Refusal codes (`refused(target_mismatch)`, `refused(target_lost)`, `refused(protected)`) and typed errors (`ProtectionError::LayoutMismatch`, `ProtectionError::SyntaxMismatch`) are fully preserved.
- **Security Boundaries**: Password protection, modifier key safety, PID start time verification, and single-instance locks remain completely intact.

---

## 8. Final Verdict

**Verdict**: **APPROVE (Ship)**
