# Package 2 Evidence Artifacts

This directory hierarchy holds runtime evidence collected during execution of the Package 2 disposable native feasibility probe (`stet-p0-native`).

Evidence directories are created dynamically during probe execution under the naming convention:

```text
evidence/p2-<utc-stamp>-<scenario>/
```

Example: `evidence/p2-20260929T120000Z-success-verified/`

> **Storage Policy:** Evidence folders are generated at runtime and capture execution logs, raw JSONL events, clipboard payloads, and summaries. Large evidence directories must **never be committed** to source control. Only clean reference baselines or summary reports should be preserved if explicitly approved by the lead.

---

## 1. Runtime Artifacts

Every scenario run emits up to five structured artifacts in its run directory:

### 1. `events.jsonl`
Fine-grained chronological event stream tracking the transaction state machine and orchestrator stages.

* **Line format:** One JSON object per line.
* **Fields:**
  * `ts_ms`: `u64` — Millisecond timestamp (relative to probe startup or Unix epoch).
  * `stage`: `string` — Transaction pipeline stage:
    * `hotkey`
    * `snapshot`
    * `capture`
    * `decision`
    * `publish`
    * `inject`
    * `verify`
    * `restore`
    * `outcome`
  * `detail`: `string` — Human-readable description or machine-readable sub-phase tag.
  * `budget_ms`: `u64` — Time budget allocated or measured for this stage.
  * `notes`: `string | null` — Optional diagnostic notes, error reasons, or contextual details.

### 2. `clipboard.jsonl`
Tracks all clipboard interactions, snapshots, publications, and restorations for audits against data corruption or user clipboard race conditions.

* **Line format:** One JSON object per line.
* **Fields:**
  * `ts_ms`: `u64` — Millisecond timestamp.
  * `phase`: `string` — Operation phase: `capture`, `publish`, `restore`, or `readback`.
  * `seq`: `u32` — Windows clipboard sequence number (`GetClipboardSequenceNumber`) observed at this phase.
  * `formats`: `array of objects` — Metadata for each format present on the clipboard:
    * `name`: `string` — Registered format name or standard Windows format name (e.g., `CF_UNICODETEXT`, `HTML Format`).
    * `id`: `u32` — Win32 format identifier.
    * `size`: `usize` — Size in bytes of the clipboard payload.
    * `sha256`: `string` — SHA-256 hexadecimal hash of the raw clipboard payload.
    * `head_hex`: `string` — Leading hexadecimal bytes preview of the content.
  * `outcome`: `string` — Result classification for this phase (e.g., `ok`, `restore_skipped(newer_copy)`, `restore_deferred`).

### 3. `document.jsonl`
Records the document selection state immediately before and after injection.

* **Line format:** One JSON object per line.
* **Fields:**
  * `ts_ms`: `u64` — Millisecond timestamp.
  * `phase`: `string` — `before` or `after`.
  * `source`: `string` — Origin of the document read: `uia` (UI Automation text range read-back) or `clipboard_readback`.
  * `utf8_len`: `usize` — Length in UTF-8 bytes of the observed text.
  * `sha256`: `string` — Hexadecimal SHA-256 hash of the observed text.
  * `expected_sha256`: `string | null` — Hexadecimal SHA-256 hash of the expected transformed text (for `after`).
  * `match`: `bool` — Whether the observed hash matched the expected hash.

### 4. `pump.jsonl`
Measures hotkey pump health and message loop responsiveness.

* **Line format:** One JSON object per line.
* **Fields:**
  * `ts_ms`: `u64` — Millisecond timestamp.
  * `pump_roundtrip_ms`: `u64` — Round-trip latency measured via thread self-ping (`PostThreadMessage`).
  * `queue_depth`: `u32` — Number of pending messages or queued triggers at sample time.
  * `ui_thread_ms`: `u64` — Measured time spent in the host message pump handler.

### 5. `summary.json`
Final machine-readable verdict and summary metrics for the scenario run.

* **Format:** Single JSON document.
* **Fields:**
  * `scenario`: `string` — Scenario name (e.g., `success-verified`, `hung-broker`).
  * `expected`: `string` — Expected outcome token from `docs/P2-SCOPE.md` §11 (e.g., `verified`, `refused(protected)`).
  * `observed`: `string` — Actual observed terminal outcome or refusal reason.
  * `verdict`: `string` — Outcome assessment:
    * `pass` — Observed behavior strictly matched expectation.
    * `fail` — Observed behavior contradicted expectation or resulted in unexpected mutation/crash.
    * `unverified` — The required verification check did not happen or read-back was indeterminate.
  * `budget_ms`: `object` — Key-value dictionary of stage budgets and measured execution durations.
  * `artifacts`: `array of strings` — Relative paths to artifact files written for this scenario run.

---

## 2. Verdict Rule

The `verdict` field follows a strict invariant:

> **`unverified` is never upgraded by hand.**

An `unverified` verdict signifies that an expected observation (such as post-injection UIA read-back verification) could not be definitively confirmed by the probe's runtime checks. It indicates a safety gap or missing feedback channel, not a pass. Upgrading an `unverified` result to `pass` without automated proof violates probe integrity.
