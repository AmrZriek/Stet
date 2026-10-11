# MANIFEST — what is deleted, what is kept, what is rebuilt

> Status: `DRAFT`. Purpose: **one authoritative list** of the disposition of every part
> of V1, for the cutover (`PLAN-V2.md` §9). Where this file and a spec disagree, the
> spec's §9 table wins; this is the index.
>
> V1 = `v1.5.0` @ `25c02a7`. Measured 2026-09-13.
> **Deletions are verified by reference search, not by inspection.**

---

## 1. Deleted outright — no replacement, no bridge

### 1.1 The Python application (`stet/`, 30,085 LOC)

| Path | LOC | Why it goes |
|---|---:|---|
| `stet/core/app.py` | 3,661 | Orchestration; replaced by Rust host. Dual-owner hotkey dispatch exists only for the bridge |
| `stet/core/typos.py` | 4,391 | Dict pre-pass dropped (`D-V2-02`). **Largest single deletion** |
| `stet/ui/main_window.py` | 2,931 | PyQt. Redline diff *behaviour* carries (`09-ui-design.md`); the code does not |
| `stet/llm/model_manager.py` | 2,477 | Rebuilt as `stet-server` + orchestrator. All guards inside it are dropped |
| `stet/core/text_utils.py` | 1,800 | Split: masking/prompts **translate as data**; guard stack dropped |
| `stet/ui/settings_pages.py` | 1,682 | Rebuilt against the culled schema (`03-ui-inventory.md` §2) |
| `stet/windows_installer_payload.py` | 1,587 | PyInstaller/Inno artefact. Real installer replaces it |
| `stet/ui/welcome_window.py` | 1,506 | PyQt onboarding. Behaviour carries; code does not |
| `stet/ui/settings.py` | 1,198 | As above |
| `stet/ui/stet.qss` | 1,120 | Replaced by the token layer (`09-ui-design.md` §3.2) |
| everything else in `stet/` | — | Remaining ~10,700 LOC: `constants.py`, `config.py`, `history.py`, `update.py`, `uninstall.py`, `macos_*`, `backend_*`, `gguf_info.py`, `messages.py`, `worker.py`, `ui/*` |

**Carried from these files as DATA (never as code):** prompt texts, masking regexes,
sentinel format, strip lists, timing constants, formulas, JSON shapes, protocol names.
Full list: `specs/01-llm-layer.md` §9, `specs/02-core-pipeline.md` §10,
`specs/07-templates.md`.

### 1.2 The Rust↔Python bridge (2,632 LOC total)

| Path | LOC | Status |
|---|---:|---|
| `crates/stet-core/src/session.rs` | 340 | DELETE |
| `crates/stet-core/src/handshake.rs` | 368 | DELETE — the **21-variant `IpcError` taxonomy is re-homed** into `stet-error` first; it is the user-visible outcome vocabulary |
| `crates/stet-core/src/dispatcher.rs` | 323 | REFACTOR → in-process `HostApi` trait. The `id`/JSON envelope dies; semantics survive (empty string = no selection, `verify_target=true` default) |
| `crates/stet-win32/src/pipe.rs` | 213 | DELETE |
| `crates/stet-core/src/frame.rs` | 191 | DELETE |
| `crates/stet-core/src/codec.rs` | 166 | DELETE |
| `crates/stet-core/src/verify.rs` | 104 | DELETE |
| `crates/stet-core/src/pipe_policy.rs` | 90 | DELETE |
| `stet/core/ipc_client.py` | 611 | DELETE — spans back into `stet/` §1.1 |
| `stet/core/native_daemon.py` | 226 | DELETE — supervision re-implemented in Rust (`launcher.rs`) |

### 1.3 Duplicated Win32 work (Python side)

| Path | LOC | Why |
|---|---:|---|
| `stet/core/clipboard.py` | 533 | Already implemented in `crates/stet-win32` |
| `stet/core/input.py` | 422 | Already implemented in `crates/stet-win32` |

### 1.4 macOS standby batch (out of scope, blocked on hardware)

`input_macos.py` 514 · `macos_update.py` 231 · `macos_startup.py` 208 ·
`clipboard_macos.py` 133 · `macos_permissions.py` 129 · `macos_paths.py` 83 →
**1,298 LOC.** Dropped from V2 entirely; the partial macOS branching inside `app.py`
and `main.py` is removed with them.

### 1.5 Tests, harnesses, packaging

| Path | LOC | Replacement |
|---|---:|---|
| `tests/` (85 files) | 25,074 | `cargo test`, written from the specs (`specs/05-test-map.md`) |
| `scripts/` (24 files) | 6,478 | The new `eval/` harness (`specs/08-eval-harness.md`) |
| `build.py`, `release.ps1`, `startup.vbs`, `run.bat`, `build_mac.command`, `run_mac.command` | ~2,900 | Rust build + real installer |
| `requirements*.txt`, `venv/`, `pytest.ini`, `conftest.py`, `ruff.toml` | — | n/a |

---

## 2. Kept — the Rust workspace (8,541 LOC)

This is the V2 **foundation**, not a rewrite target.

| Crate | LOC | Disposition |
|---|---:|---|
| `stet-core` | 5,808 | **KEEP** the pure-decision modules; ~1,795 LOC of IPC dies (§1.2); 12 modules currently dead get **wired in defect order** (`PLAN-V2.md` §4.4) |
| `stet-win32` | 1,892 | **KEEP** (`pipe.rs` dies). Rename → `stet-os-win32` |
| `stet-uia-broker` | 415 | **KEEP** — the one legitimate sidecar. Must be made **actually out-of-process** (`FINDINGS.md` F4) |

**Notable corrections found by review** (`REVIEWS.md` §2): `focus_target::classify_foreground`
is **live**, not dead (its caller is `verify_foreground_target`); `engine_impl.rs` is a
test double in production source and is **deleted**; `hook.rs` is a lab-only skeleton and
must **not** become the hotkey trigger (`RegisterHotKey` stays).

---

## 3. Kept — external, not port targets

| Thing | Why it stays |
|---|---|
| **llama.cpp `llama-server.exe`** | A C++ subprocess. Updated b10909 → b10944 (`MODELS.md` §2). Backend research says stay (`research/backends.md`) |
| **GGUF models** | The format the app depends on |
| **UIA broker sidecar** | Privilege isolation — COM out of process |
| **Windows OS APIs** | Syscalls, not a handoff. Every native app makes them |

---

## 4. Translated as data only (the core rule)

Nothing below is copied as code. Each is **re-expressed in Rust from a behaviour spec**.

| Source of truth (V1) | What carries | Where the spec is |
|---|---|---|
| `stet/constants.py` | 3 mode prompts, 4 template prompts, hotkey defaults | `specs/07-templates.md` |
| `stet/core/text_utils.py` | Hazard regex, protected-term builder rules, sentinel format, structural-rule texts, strip lists, newline/post-fix behaviour | `specs/01-llm-layer.md` §3-§4 |
| `stet/llm/messages.py` | Prompt assembly order, `CONTENT_BEGIN/END` wrapper, strength→index map | `specs/01-llm-layer.md` §2 |
| `stet/llm/model_manager.py` | argv rules, context formula, slot math, timeouts, retry-once, error taxonomy | `specs/01-llm-layer.md` §7-§8 |
| `stet/llm/gguf_info.py` | Streaming KV parser algorithm, `max(min(train,12800),2048)` | `specs/01-llm-layer.md` §7 |
| `stet/core/app.py` | Hotkey parse tables, timing constants, terminal/IDE class lists, foreground-identity logic | `specs/02-core-pipeline.md` §9 |
| `stet/core/config.py` | Migration rules, validation; **the 94-key schema** | `manifests/01-MIGRATION.md` |
| `stet/core/history.py` | JSONL record shape, undo-token semantics | `manifests/01-MIGRATION.md` |
| `stet/update.py` | **Security**: HTTPS chokepoint, redirect-downgrade check, `SHA256SUMS` verification, zip-traversal rejection | `specs/02-core-pipeline.md` §8 — **behaviour-ported WITH its adversarial tests** |
| `main_window.py` diff | Word-diff opcode behaviour | `specs/09-ui-design.md` — implement with a diff crate, do not hand-roll |

---

## 5. The eight things that die with a reason worth remembering

Because these are the decisions someone will otherwise try to undo:

| Killed | The reason |
|---|---|
| All output-inspection guards | Models improved; they cause silent problems of their own, and two of them rejected *correct* output (`FINDINGS.md` F5). `D-V2-02` |
| The dictionary pre-pass (4,391 LOC) | Context-blind, English-only; the LLM does the job |
| The Python↔Rust bridge | Exists only because there were two runtimes. It is *implicated in the flagship defect* (`FINDINGS.md` F3) |
| Dual hotkey ownership | One owner per capability. The `_src`/`daemon`/`ctypes` branching is pure bridge tax |
| The pre-capture "instant shell" | It is half of the first-press race. `D-V2-05` |
| 32 duplicated `chat_*` keys | The chat page re-exposes the whole engine. Merge with an opt-in override (`03-ui-inventory.md` §2.3) |
| `PROFILES` word caps (60/250) | Measured: 60 words performed **worse** than 40 and 120. Chunk size derives from the token budget (`D-V2-03`) |
| `use_native_daemon`, `hotkey_host`, `correction_method`, `patch_chunk_size`, `tfs_z`×2 | Dead or bridge-only keys |

---

## 6. Accounting honesty

Review flagged that `specs/04` §2's "2,443 LOC removed" is **gross, not net** (`PLAN-V2.md`
§7 M11). The add-back is real:

| Removed | Added back |
|---|---|
| ~1,795 Rust IPC + 837 Python bridge | A **real** UIA sidecar (the current one is called in-process), its pipe client, and ACL/peer work |
| The daemon process | Server supervision, Job Object handling in the host |
| `stet/` orchestration | A new orchestrator, config store, history store, prompt/mask engine, updater, installer, UI shell |

**Net position:** 8,541 LOC of Rust is kept; roughly 27,000 LOC of Python application
behaviour is re-expressed; ~2,600 LOC of bridge is deleted outright and **partially
recreated** by making the sidecar genuine. A net-deletion claim would be dishonest.
