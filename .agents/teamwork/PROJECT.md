# Project: Stet App Review & Verified Remediation

## Architecture
Stet is a high-performance Windows desktop application for low-latency, privacy-first local text correction and refinement.
- **`crates/stet-core`**: Pure logic for text protection, syntax signature verification, chunking, and layout invariance (`break_runs`).
- **`crates/stet-native` & `crates/stet-native-tests`**: Native Windows integration, double-read verification tokens, selection transaction lifecycle, clipboard fallback.
- **`crates/stet-uia`**: Windows UI Automation (UIA) COM wrapper for robust out-of-process text pattern extraction and replacement.
- **`crates/stet-desktop`**: Desktop GUI (webview/tray), Win32 message pump, `RegisterHotKey` global shortcuts, `ProfileLease` single-instance management, and diagnostics/panic hooks.
- **`crates/stet-engine`**: Local inference inference supervisor managing `llama.exe` backend processes.

## Feature Inventory
| # | Feature / Finding | Description | Milestone | Source |
|---|-------------------|-------------|-----------|--------|
| 1 | Detailed Logging Verification | Verified active diagnostic content logging and inspected operational logs (`events.jsonl`, `corrections.jsonl`) | M0 (Done) | Survey / Logs |
| 2 | Exclude Power-Saving GPU Errors | Excluded Nov 13 05:18:27 loopback disconnect caused by 18.5h sleep/wake D3 transition | M0 (Done) | Survey / Logs |
| 3 | Correction Admission Relaxations | Resolve `admission_layout_mismatch` and `admission_syntax_mismatch` in `stet-core` protection logic | M1 | Survey / Logs |
| 4 | Selection Double-Read Verification | Fix `target_mismatch` false refusals in `stet-native` by increasing verify retries/timeout for slow UI editors | M2 | Survey / Logs |
| 5 | Clipboard Fallback Non-UIA Decoupling | Decouple clipboard fallback witness in `stet-native` from UIA `document_complete` on non-UIA controls | M2 | Survey / Logs |
| 6 | Startup Single-Instance & Panic Telemetry | Implement single-instance window activation on `ProfileLease::Busy`, add file context to `record_panic`, fix shutdown panic | M3 | Survey / Audit |
| 7 | Global Shortcut Collision Backoff | Implement bounded 5-attempt retry with exponential backoff for Win32 error 1409 hotkey collisions in `stet-desktop` | M4 | Survey / Audit |
| 8 | Quality Gates & Forensic Audit | Run 2 Reviewers (`ponytail-review`), 2 Challengers, and 1 Forensic Auditor (`teamwork_auditor`) | M5 | Prompt |
| 9 | Documentation & RAG Maintenance | Update documentation, verify `ponytail-debt` ledger, and rebuild `stet` corpus with `build_corpora.py` | M6 | Prompt R2/R3 |

## Milestones
| # | Name | Scope | Dependencies | Status |
|---|------|-------|-------------|--------|
| M0 | Survey & Planning Verification | 5 Explorers survey and independently verify all log, panic, and subsystem findings | none | DONE |
| M1 | Correction Admission Remediation | Fix `break_runs` paragraph clamping and punctuation `syntax_signature` in `stet-core` | M0 | PLANNED |
| M2 | Selection & Native Verification | Increase double-read budget to 4 checks (120ms) and decouple non-UIA clipboard fallback | M0 | PLANNED |
| M3 | Desktop Startup, Telemetry & Shutdown | Single-instance activation, shutdown clean close, panic location recording, command unit ceiling | M0 | PLANNED |
| M4 | Shortcut Collision Backoff | Bounded 5-attempt retry with backoff for contested hotkeys in `stet-desktop` | M0 | PLANNED |
| M5 | Quality Gates & Forensic Audit | 2 Reviewers (`ponytail-review`), 2 Challengers, 1 Forensic Auditor | M1, M2, M3, M4 | PLANNED |
| M6 | Documentation & RAG Rebuild | Update docs, scan `ponytail-debt`, rebuild `stet` corpus with `build_corpora.py` | M5 | PLANNED |

## Code Layout
- `crates/stet-core/src/protection.rs`: Document protection, layout invariance, syntax token signatures.
- `crates/stet-native/src/token.rs`: Double-read verification checks and thresholds.
- `crates/stet-native/src/transaction.rs`: Selection transaction lifecycle and clipboard fallback.
- `crates/stet-desktop/src/main.rs`: Desktop lifecycle, single-instance lease, panic hook, close request handler.
- `crates/stet-desktop/src/startup.rs`: Startup command length limits and Windows Run registry entries.
- `crates/stet-desktop/src/hotkeys.rs`: Win32 RegisterHotKey pump, retry timer, modifier handling.
