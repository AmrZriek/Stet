# MANIFEST — migration (config + history)

> Status: `DRAFT`. Purpose: the **compatibility contract** for existing users. V2 must
> import a real V1 profile without data loss. This file specifies exactly what happens to
> every key and to the history file.
>
> Source of truth: live `config.json` (96 keys) and `DEFAULT_CONFIG` in
> `stet/constants.py` (**94 keys**), measured 2026-09-13.
> The rule: **migrate, do not regenerate.** A user's settings and history survive the
> rewrite, or the rewrite loses them.

---

## 1. The import job

**Once, on first V2 launch.** Read V1 `config.json` + `history.jsonl`, write the V2
schema, and **keep the V1 file** (renamed, not deleted) so a downgrade still works.

**Three non-negotiable properties:**

1. **Idempotent.** Running it twice must not duplicate hotkeys, templates, or modes.
   Detect an already-imported profile and skip.
2. **Lossless where the key survives, silent where it does not.** A dropped key is
   dropped quietly (it has no V2 equivalent by decision); a *surviving* key must never
   lose its value.
3. **One source of defaults per key.** V1 has two — `DEFAULT_CONFIG` **and** per-page
   `cfg.get(...)` fallbacks in `settings.py`. That duplication is the documented cause of
   "works but shows the wrong default". V2 keeps exactly one.

---

## 2. Key disposition

### 2.1 KEEP — imported with the value preserved (26)

| Key | Type | Notes |
|---|---|---|
| `model_path` | str | **Absolute path**; may point at a moved/deleted file → validate, keep the value, warn |
| `llama_server_path` | str | Points at the **bundled** backend; V2 rewrites it to its own path |
| `server_host`, `server_port` | str/int | |
| `recent_models` | list | Filter to existing paths on load (V1 already does this) |
| `keep_model_loaded`, `idle_timeout_seconds` | bool/int | |
| `context_size`, `context_size_auto` | int/bool | |
| `gpu_layers` | int | **`99` (blind full) → the auto-tune sentinel.** V2 never ships blind 999/99 (`D44`) |
| `parallel` | int | **V1 live value is 4 → V2 default 1.** Sequential chunks; slots only time-slice one device (`D-V2-03`) |
| `temperature`, `top_k`, `top_p`, `min_p`, `seed`, `repeat_penalty` | num | **Chat only.** Correction sampling is locked, not user-set |
| `system_prompt` | str | |
| `hotkeys` | list | Record shape `{shortcut, mode, strength[, custom_prompt]}` |
| `custom_templates`, `correction_modes` | list | Prompt data. **`hallucination_threshold` stripped from each row** |
| `protected_terms` | list | **Live value `["Myelino"]`** — see §4 |
| `history_enabled`, `history_limit` | bool/int | |
| `large_doc_warning_words` | int | |
| `startup_on_login`, `show_welcome_on_startup` | bool | Registry/Run key behaviour |
| `chat_use_separate_model`, `chat_model_path`, `chat_keep_loaded`, `chat_idle_timeout_seconds` | mixed | The four `chat_*` keys that are **not** duplicates |
| `chat_mode` | str | `conversation` \| single message |
| `streaming_strength` | str | |
| `mtp_enabled` | bool | Draft tuning (`mtp_max_draft` etc.) becomes **internal**, not a knob |

### 2.2 DROP — deleted by decision, do not import (68)

| Group | Keys | Why |
|---|---|---|
| **Guard thresholds** | `correction_modes[i].hallucination_threshold`, `PROFILES[*].min_word_ratio`/`max_word_ratio`, `correction_temperature`/`correction_top_k`/`correction_top_p`/`correction_min_p` | `D-V2-02`. The `correction_*` four were shadowing the base keys with identical values |
| **Chat duplicates (32)** | every `chat_*` key that duplicates an unprefixed knob (`chat_temperature`, `chat_top_k`, `chat_top_p`, `chat_min_p`, `chat_seed`, `chat_typical_p`, `chat_tfs_z`, `chat_mirostat*`×3, `chat_repeat_penalty`, `chat_frequency_penalty`, `chat_presence_penalty`, `chat_rope_freq_*`×2, `chat_parallel`, `chat_threads`, `chat_threads_batch`, `chat_batch_size`, `chat_ubatch_size`, `chat_flash_attn`, `chat_gpu_layers`, `chat_context_size`, `chat_context_size_auto`, `chat_kv_cache_type_k/v`, `chat_mtp_*`×4, `chat_keep_loaded`* ) | Merge into one shared block **with opt-in override** (`03-ui-inventory.md` §2.3). *`chat_keep_loaded` is genuinely distinct — see §3 |
| **Sampler knobs the backend lacks** | `tfs_z`, `chat_tfs_z` | Sampler removed upstream; value never sent (`FINDINGS.md` F8) |
| **Dead / bridge-only** | `use_native_daemon`, `hotkey_host`, `correction_method`, `patch_chunk_size`, `history_consent_granted`, `backend_mode` | Verified dead or bridge-only. `patch_chunk_size` had **0 references** yet was still being written |
| **Write-Like-You samples** | 3 sample fields | Re-add only if kept as a real feature (`specs/07-templates.md` T2) |
| **macOS-only** | `backend_mode` and the macOS hotkey variants | Out of V2 scope |

### 2.3 Keys present in `config.json` but not in `DEFAULT_CONFIG` (2)

- **`patch_chunk_size`** (= `60`) — **dead**, 0 references tree-wide, still persisted by a
  stale writer. Drop.
- **`has_shown_tray_osd`** (bool) — UI state, not a setting. Drop (or keep as internal
  app state, not user config).

---

## 3. The two merges that need care

These are where a careless import silently removes a capability.

**3.1 `chat_*` hardware duplicates.** A user with `chat_use_separate_model = true`
genuinely has **two independently tuned hardware configurations** today. Collapsing them
to one regresses them. Import rule: **shared by default; if any `chat_*` value differs
from its unprefixed counterpart, materialise an explicit override** for that key rather
than discarding it. The UI then shows "Chat: using shared settings" until they change one.

**3.2 `chat_keep_loaded` vs `keep_model_loaded`.** These are **not** duplicates — they
control two different models. Keep both. (It appears in the duplicate list above only
because of the prefix; the value pair is `false` vs `true` in the live profile, which
proves they are independent.)

---

## 4. The `protected_terms` finding — and what migration must do about it

The live profile contains `protected_terms: ["Myelino"]`. That makes `FINDINGS.md` **F1**
a live bug for this user, not a theoretical one:

- V1 masks protected terms on the **patch path only**.
- Streaming, rewrite-class, and custom-system-prompt paths mask URLs/paths but **not**
  user terms — so `Myelino` is exposed to the model there, and an alteration is a
  *legitimate* edit by the pipeline's own rules, so nothing catches it.

**Migration consequence:** the import must carry `protected_terms` **unchanged**, and V2's
single-masker requirement (`PLAN-V2.md` §4.2) is what fixes it. The migration test must
assert that **every** V2 entry point masks this list — that is the regression gate.

**Related:** masking covers URLs/emails/paths/user-terms but **not numbers or dates**
(`specs/01-llm-layer.md` §5.1). If numbers matter, they are an input-side pattern
addition, not a guard.

---

## 5. History file

**Shape (V1, `history.jsonl`) — one JSON object per line:**

```text
{ id: uuid4hex, ts: ISO8601-seconds, mode: "panel"|"silent", strength: str,
  original: str, corrected: str, target_app: str, undone: bool }
```

**Import rules:**

| Rule | Detail |
|---|---|
| Append-only JSONL | Keep the same shape so V1 and V2 read the same file during transition |
| Cap at `history_limit` (default 200) | Prune oldest on write |
| **Undo tokens are RAM-only** | Never persisted. Undo does not survive a restart — in V1 or V2 |
| Skip records when | history disabled, empty text, or `original == corrected` |
| Corrupt lines | Skip the line, do not fail the file |
| `undone` | Preserved as a flag; it does not remove the record |

---

## 6. Acceptance test for the importer

Write one test per property. These are the ones that would catch a real regression:

1. **Round-trip:** import a fixture V1 config → export → every KEEP key has an identical
   value. (Not "the file parses" — value equality per key.)
2. **Idempotence:** import the same fixture twice → no duplicated hotkey, template, or
   mode row.
3. **Override preservation:** a fixture with `chat_use_separate_model=true` and
   `chat_temperature ≠ temperature` → the override survives, not silently merged.
4. **Dead keys absent:** `tfs_z`, `patch_chunk_size`, `correction_method`, and every
   `hallucination_threshold` are **absent** from the output — assert absence, not just
   non-presence of the key name in a diff.
5. **Missing model path:** a fixture pointing at a deleted `.gguf` → import succeeds,
   value retained, app surfaces "model not found" rather than silently substituting one.
6. **Corrupt history line:** a `history.jsonl` with a malformed middle line → other
   records survive.
7. **Masking regression gate:** for the fixture's `protected_terms`, **every** correction
   entry point masks them (`FINDINGS.md` F1). This one is the whole point of the phase.
