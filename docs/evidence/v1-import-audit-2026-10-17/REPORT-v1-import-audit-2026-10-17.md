# Package 7 — read-only V1 key-mapping audit and fixture corpus

Status: audit complete, 2026-10-17. Card `5139f0b1-1dc2-4942-98cf-7ea8bfc61068` (Package 7, card 9 of 12).
This is the mandatory pre-implementation check required by `docs/IMPLEMENTATION-PLAN.md` §7:
*"Before implementing, compare relevant defaults/consumer keys against a read-only V1 source
revision; historical counts are not a substitute for that check."*

Authority chain: `docs/DECISIONS.md` → `docs/IMPLEMENTATION-PLAN.md` → `docs/contracts/MIGRATION-MAP.md`.

## 1. Verdict

| Question | Answer |
|---|---|
| Does the map cover every V1 default key? | **Yes.** All 94 `DEFAULT_CONFIG` keys have exactly one map row; no row has a wrong key name or a wrong `constants.py` line, so the map header ("94 defaults plus 2 live-only keys") is accurate for this revision. |
| Are the map's *rules* accurate? | **No, not for 6 keys.** `backend_mode`, `flash_attn`, `chat_flash_attn`, `gpu_layers`, `chat_gpu_layers` and the `chat_correction_*` dynamic row state V1 behaviour that the source does not have (F1, F2, F3). |
| Are there keys in real V1 data the map does not list? | **No key is unlisted**, but five legacy shapes the map covers only in prose are real code paths here (F7), and `has_shown_tray_osd` / `patch_chunk_size` are mislabelled (F11). |
| Are custom prompts / strengths / templates / grammar / schema / My Style / protected terms preservable as the map requires? | **Yes**, but the importer needs rules the map does not give for four of them (F5, F6, F9, F10). |
| Is the fixture corpus sufficient to drive the importer? | **Yes for the five card-promised cases** (§6). It is not sufficient for every field-shape variant; §6.3 lists the additions I recommend before the UI/exporter cards depend on it. |

**Stop-and-report condition.** The card says to stop if "the V1 source layout contradicts the map
materially". No *structural* contradiction was found: layout, key set and precedence directions all match.
Six *rule-level* contradictions were found and are recorded per key in `key-table.md` with the exact
source lines. They change importer behaviour (most importantly the `backend_mode` and `flash_attn` value
domains and the `chat_correction_*` precedence), so card 10 must implement §5 rather than the map's literal
wording. They do not block the import architecture. This is reported, not resolved by silently picking one.

## 2. Method and reproducibility

Every claim below comes from a command in this directory, run against the read-only V1 tree.

| Step | Script | Output |
|---|---|---|
| Enumerate the real key surface (AST, literal + dynamic) | `audit_v1_keys.py` | `v1-key-scan.json` |
| Cross-check every map row against that surface | `crosscheck_map.py` | `map-crosscheck.md` |
| Inspect the real V1 profile in the checkout (schema only, no values) | `inspect_live_profile_schema.py` | `live-profile-schema.json` |
| Empirical probes of merge and sampling precedence | `probe_precedence.py` | `probes.json` |
| Build the fixture corpus from V1 by AST (no V1 import, so no `__pycache__` write) | `fixtures/generate.py` | `fixtures/v1-profiles/**` |
| Independently verify fixtures (parse behaviour, body equality, leak scan) | `verify_fixtures.py` | stdout |
| Prove V1 unchanged | `check_v1_integrity.py` | `v1-integrity.json` |
| Emit the per-key table | `build_report_tables.py` | `key-table.md` |

V1 revision audited:

```
git -C "D:\Projects\Software\Stet" rev-parse HEAD
c220ed6d86051ba0a1908dea7120a7e895f9696a
git -C "D:\Projects\Software\Stet" log -1 --format="%H %ad %s"
c220ed6d86051ba0a1908dea7120a7e895f9696a 2026-10-11 01:12:34 +0400 fix: rename ffi-skel crate, correct download sizes
```

**The working tree is not the commit.** `git status --porcelain` in V1 reports six entries, unchanged
before and after this audit: ` M .gitignore`, ` M build.py`, ` M stet/constants.py`, ` M stet/llm/utils.py`,
`?? rewrite/`, `?? "std v2/"`. The audit reads the files *as they are on disk*, which is what an importer
will also see, so the on-disk revision is the one audited. The only uncommitted change in a file that
matters for the schema is `stet/constants.py` (`LLAMA_BACKEND_VERSION` b10639→b10944 and its hash), which
touches no key, default or prompt body; that file's SHA-256 is `2ee7f72ecc118913…` (19,961 bytes, mtime
2026-09-13 17:30:05Z) and it is identical before and after the audit (`v1-integrity.json`).

Python used: `C:\Users\Amrzr\.dsh\dsh-runtimes\dsh-primary-runtime\dependencies\python\python.exe`
No V1 module is imported anywhere (importing `stet.constants` would create `__pycache__` inside the
read-only tree). The two pure functions under test in `probe_precedence.py` are re-created from the V1
text; any divergence from V1 would be a finding, not a shortcut.

## 3. Where V1 configuration actually lives

| Artifact | Location | Format |
|---|---|---|
| Settings, strengths (correction modes), task templates, custom prompts, My Style, protected terms, grammar / json_schema, chat overrides, hotkeys, model references | one `config.json` in the V1 data directory | flat JSON object, **no schema-version field**, written with `json.dump(indent=2)` and atomic replace (`stet/core/config.py:391-429`) |
| History | `history.jsonl` beside it | one JSON object per line; fields `id, ts, mode, strength, original, corrected, target_app, undone` (`stet/core/history.py:71-80`) |
| Logs | `server_log.txt`, `app_debug.log` | not configuration; never imported |

Windows (this machine, and the only shipped OS): `APP_DATA_DIR = SCRIPT_DIR` — the directory that
holds the executable or checkout — so `config.json` sits at the **V1 installation/runtime root**
(`stet/constants.py:112-122`). Packaged macOS builds use `~/Library/Application Support/Stet/`
(`constants.py:86-99`); a macOS source run uses the checkout root (`constants.py:68-85`). This confirms
the map: the checkout root is one candidate, not a machine-wide path, and the user must select the profile.

**There is no V1 schema version.** V1 has no `schema_version`, no config-format marker and no migration
counter. A "future schema" can only be inferred from keys V1 does not know (§6, case `04-future-schema`).
An importer must treat unknown keys as the version signal and must never assume a version field exists.

### 3.1 Load and merge pipeline (verified)

`ConfigManager._load()` (`config.py:118-389`) runs this order on every start; the importer must
treat the *result*, not the raw file, as "the settings a V1 user sees":

1. `cfg = deepcopy(DEFAULT_CONFIG)`, then `cfg.update(saved)` — a **shallow top-level update**: a
   key absent from the file keeps its default, and any unknown key in the file survives into `cfg` and
   is written back on the next save (probe P1).
2. Drifted built-in `hallucination_threshold` values are reset (`config.py:41-107`): for built-in
   rows 0–2, a value in `_KNOWN_DRIFTED_THRESHOLDS` (row 0: 0.35/0.4/0.55/0.7; row 1: 0.65/1.0; row 2:
   0.90/1.0) or any non-finite or out-of-[0,1] value is replaced by the default.
3. Legacy model keys applied only when `chat_model_path` is absent from the file (`config.py:149-162`).
4. Legacy `correction_mode` → `correction_method` + `streaming_strength` only when
   `correction_method` is absent (`config.py:164-173`).
5. Legacy `hotkey` / `silent_hotkey` / `silent_strength` → `hotkeys` only when `hotkeys` is
   absent (`config.py:175-205`).
6. Templates: if empty, or if *every* name is in the legacy name set, the four `DEFAULT_TEMPLATES` replace
   the list (`config.py:232-296`); otherwise emoji are stripped from names and one specific old body
   (`_OLD_REWRITE_POLISH_TEMPLATE_PROMPT`) is rewritten to "Professional Tone".
7. `correction_modes` is padded to four rows; old Rewrite & Polish bodies and old Spelling Only
   prefixes are replaced; every mode gets the old RULES/EXAMPLES block stripped (`config.py:298-341`).
8. `context_size_auto` / `chat_context_size_auto` are **derived** when absent, as
   `(value == 12800)` (`config.py:381-387`).
9. `auto_detect()` then overwrites a missing `model_path`, `chat_model_path` and
   `llama_server_path` with whatever it finds in the app directory (`config.py:431-486`), so a real V1
   file can contain a path the user never chose, and a stale one.
10. `save()` writes the whole merged `cfg`, which is why unknown and legacy keys survive in the
    file (`config.py:391-429`).

### 3.2 Runtime consumer keys (what actually reaches a model)

`ModelManager._get_param` (`model_manager.py:362-369`): when the manager owns `chat_model_path`, a
requested key is first tried as `chat_<key>`, but **only if `chat_<key>` is a member of `DEFAULT_CONFIG`**;
otherwise the unprefixed key is used. `keep_loaded` and `idle_timeout` arrive as constructor key names.

| Model role | Sampling source | Evidence |
|---|---|---|
| Correction / dictation (`model_path`) | `correction_*` unconditionally (`temperature, top_k, top_p, min_p`), then base `seed, typical_p, mirostat*, *_penalty, cache_prompt`; `tfs_z` never sent | model_manager.py:2194-2226 |
| Chat answering (`chat_model_path`) | `chat_temperature, chat_top_k, chat_top_p, chat_min_p, chat_seed, chat_typical_p, chat_mirostat*, chat_*_penalty, cache_prompt` | model_manager.py:2440-2457 |
| Shared hardware (server flags) | base `context_size*, gpu_layers, threads*, batch_size, ubatch_size, flash_attn, mtp_*, rope_*, parallel, kv_cache_type_*, server_host/port`; a separate chat model is a second server on `port+1` | model_manager.py:673-838, 439-448 |

## 4. The complete key surface (counts)

| Surface | Count | Source |
|---|---|---|
| `DEFAULT_CONFIG` literal keys | **94** | `v1-key-scan.json` |
| Map table rows | 96 (94 defaults + `has_shown_tray_osd` + `patch_chunk_size`) | `MIGRATION-MAP.md` |
| Map rows citing a wrong `constants.py` line | **0** | `map-crosscheck.md` §A |
| Default keys with no map row | **0** | `map-crosscheck.md` §B |
| Config-surface keys read or written that are *not* defaults | 7: `ac_model_path, ac_same_as_chat, correction_mode, hotkey, silent_hotkey, silent_strength, has_shown_tray_osd` | `map-crosscheck.md` §E |
| Default keys with no direct config receiver | 2: `chat_thinking_enabled` (inert) and `chat_mtp_p_min` (reachable only through `_get_param`) | `map-crosscheck.md` §D |
| Dynamic (non-literal) config reads | 8 sites, 4 of them the `chat_` prefix machinery | `map-crosscheck.md` §F |
| Real profile in the checkout | 96 top-level keys, 67 history records, 0 corrupt lines | `live-profile-schema.json` |

The real profile is the strongest single confirmation of the map: its 96 keys are exactly the 94
defaults **plus** `has_shown_tray_osd` and `patch_chunk_size`. It contains no legacy key, which means
the legacy paths (F7) are exercised only by older profiles; the fixtures cover them explicitly.

## 5. Findings — what the importer must do that MIGRATION-MAP does not say

Each finding is *source evidence → map text → required importer behaviour*. Per-key detail is in
`key-table.md`; §D–§F of `map-crosscheck.md` carry the machine evidence.

### F1 — `backend_mode` has no CUDA value, and is macOS-only
`BACKEND_MODES = frozenset({"auto", "metal", "cpu"})` (`backend_manager.py:29`); anything else raises
`BackendError("Unsupported backend_mode …", "invalid_mode")` (`:636`). The combo is created only
under `if MACOS` (`settings_pages.py:303-318`). On non-macOS, `select_backend` returns
"native" and passes `gpu_layers` through unchanged (`backend_manager.py:643-650`).
*Map says:* "Auto/CUDA/CPU on Windows; Auto/Metal/CPU on Mac."
**Importer:** accept only `auto|metal|cpu`. On Windows the stored value is inert: import it as an
inactive preference with the reason "not applicable on Windows", never as an effective control. Any other
string is an invalid value: preserve privately, report, never execute (it would crash V1 as well).

### F2 — `flash_attn` has two states in V1, not three
`"--flash-attn", "auto" if flash_attn else "off"` (`model_manager.py:787-790`); V2 additionally passes
`disable_flash_attn=True` on CPU fallback (`:1285-1307`).
*Map says:* "V1 Boolean true=>On, false=>Off; new default Auto."
**Importer:** map `true` → `auto` ("request flash attention where the backend supports it") and `false` →
`off`. There is no V1 "On" state to preserve, so V2 must not report an imported forced setting. Keep
the provenance ("imported from V1 true, which meant auto") in the migration report.

### F3 — the `chat_correction_*` precedence in the map is wrong
`_get_param` prefixes, then checks membership in **`DEFAULT_CONFIG`**, not in the live config
(`model_manager.py:362-369`). `chat_correction_*` is not a default key, so
`_get_param("correction_temperature")` on the chat manager resolves `chat_correction_temperature` if the
profile defines it, else falls back to `correction_temperature`, else to `temperature`
(`:2194-2208`). Probe **P3** measured this: with `chat_correction_temperature = 0.5` in the profile the
chat manager's correction payload temperature is 0.5; without it, 0.0 (the correction default), never the
chat answering value.
*Map says:* "preserve in explicit chat-model transformation sampling override; never confuse with ordinary
answering sampling". That is directionally right, but it is *also* the correction-sampling value used by
the chat manager, and because the key exists the "fall back to the base key" chain can never reach
`temperature`.
**Importer:** import the four `chat_correction_*` keys (when present) into the V2 chat transformation
sampling group and `correction_*` separately as the correction sampling group; never fold either into chat
answering sampling. Record that a V1 profile carrying `chat_correction_*` used them for corrections run
through the chat model.

### F4 — `correction_*` always wins for the correction model; base sampling never reaches it
Because `correction_*` is in `DEFAULT_CONFIG`, the deepcopy merge guarantees the key exists, so the
`self._get_param("temperature", …)` fallback at `model_manager.py:2196` is unreachable for the correction
model. Probe **P2/P2b**: a profile with `temperature = 0.9` and no `correction_temperature` still
produces a correction payload temperature of 0.0.
*Map says:* "LIVE override wins over unprefixed value; retain, then use baseline if absent."
**Importer:** import all four `correction_*` values as the correction sampling; import base
`temperature/top_k/top_p/min_p` as the default for new or manual sampling only, and say so. Do **not**
derive "the user wanted 0.9 for corrections" from a base `temperature`.

### F5 — built-in identification by exact body must match V1's own history of mutations
V1 already mutates stored bodies at load: drifted thresholds reset (`config.py:41-107`); old Rewrite &
Polish bodies replaced (`:308-313`, `_OLD_REWRITE_POLISH_MODE_PROMPT` and `..._V2`); old
Spelling Only prefixes replaced (`:315-324`); any body containing `RULES (non-negotiable):` or
`EXAMPLES:` stripped (`:333-341`). Templates are migrated **by name subset**, and emoji are stripped
from names (`:232-296`).
*Map says:* "built-ins matched by exact known content/version"; "My Style / customized built-in-name
template: keep as ordinary template".
**Importer:** build the built-in registry as a *set* of known versions, not one body. Templates:
`DEFAULT_TEMPLATES[0..3]` plus `_OLD_REWRITE_POLISH_TEMPLATE_PROMPT`. Modes: current bodies plus
`_OLD_REWRITE_POLISH_MODE_PROMPT`, `..._V2`, their `_strip_structural_rules()` variants, and the
`_KNOWN_DRIFTED_THRESHOLDS` values. A row matching none of them is **user content** and must be
preserved verbatim even if its *name* equals a built-in name: V1 lets a user keep the name while editing
the body, and a body-comparison importer would otherwise silently reset it.

### F6 — protected terms: V1 silently truncated; V2 must not
`build_user_protection_re` (`text_utils.py:44-61`) keeps `terms[:200]` and
`str(t).strip()[:60]`, sorts longest-first, matches case-insensitively with a
`(?<!\w)(?:…)(?!\w)` guard (a lookaround, **not** a whole-word boundary for multi-word or punctuated
terms), and drops empty strings.
*Map says:* "Preserve every term; escaped literal longest-match and original matched bytes; no silent
truncation to 200."
**Importer:** preserve every term exactly (including terms over 60 characters and lists over 200),
preserve order and duplicates, and record that V1 *used* only the first 200 × 60 characters. Never
silently trim, never reorder, never normalise case.

### F7 — legacy key shapes that exist as real code paths
Present only in older profiles, but each is a live branch in this revision:

| Key(s) | Applied when | Effect | Evidence |
|---|---|---|---|
| `ac_same_as_chat`, `ac_model_path` | `chat_model_path` absent | `ac_same_as_chat == false` ⇒ separate chat model: `chat_model_path = model_path`, `model_path = ac_model_path`; otherwise both = `model_path` | config.py:149-162 |
| `correction_mode` (0/1) | `correction_method` absent | 0 ⇒ `spelling_only`, else `full_correction` | config.py:164-173 |
| `hotkey`, `silent_hotkey`, `silent_strength` | `hotkeys` absent | materialised into panel and silent bindings, and still read as display fallbacks | config.py:175-205; app.py:2009-2011; welcome_window.py:348-349 |

**Importer:** resolve the *effective* V1 configuration the way V1 would (§3.1) and import that, while
preserving the original file in the migration archive so a user can see what was on disk. When a legacy
and a modern key conflict, **the modern key wins** (that is what V1 does) and the report must say so.
Never import `hotkey`/`silent_hotkey` as active V2 bindings when `hotkeys` exists.

### F8 — `startup_on_login` is evidence of registry state, not only of intent
On load, when the key is absent, V1 queries the `HKCU\…\Run` registry and stores the answer
(`config.py:354-375`); on toggle it writes or deletes the registry value (`app.py:3287-3299`).
*Map says:* "Preserve preference, do not register startup during side-by-side trial."
**Importer:** import as a *requested* preference only; record separately that V1 had it active in the Run
key at import time; never create the V2 run entry during trial; leave the existing V1 entry untouched.

### F9 — templates and modes carry `grammar` / `json_schema`, and V1 keeps them exclusive
The generator dialog (`settings.py:827-847`) writes `json_schema` (a parsed object) **or**
`grammar` (a string) and **pops the other one**; they reach the model as `payload["grammar"]` /
`payload["json_schema"]` (`model_manager.py:2460-2463`). A hand-edited file can still hold both.
*Map says:* "If both present, mark conflict and require editing rather than guessing precedence."
**Importer:** preserve either or both verbatim; when both are present mark the row conflicted and keep it
inactive and visible, never resolve by dropping one. Preserve unknown template and mode row fields:
V1's own settings save drops them (`settings.py:1166-1181`), so an importer that round-trips through a
V1 save would lose user data.

### F10 — transient runtime envelopes that are not user configuration
`recent_models` is capped at 10 (`config.py:499-505`) and the settings combo filters it to
existing files for display only (`settings.py:975`); 
`hotkeys[]._src` ("daemon" | "ctypes" | "tray" | "unknown") is added at runtime
(`app.py:510, 1127, 1508`) and never persisted; `hotkeys[].strength` may be a **custom mode
name** rather than one of the three ids; `hotkeys[].custom_prompt` is a full prompt override that is
wrapped with rewrite-class framing (`messages.py:66-72`; `app.py:2116, 2426`).
**Importer:** import `recent_models` ordered and unchanged (missing files preserved and labelled
unavailable, never filtered and never deleted); map `strength` by resolving custom mode names to
stable V2 task IDs rather than by string-matching the three built-ins; keep `custom_prompt` as the
binding's task override; drop `_src` to inactive metadata.

### F11 — `has_shown_tray_osd` and `patch_chunk_size` are not both "live only"
`has_shown_tray_osd` is live (`app.py:2710-2711`, read then written); `patch_chunk_size` has **no
consumer at all** in this revision. Both are in the real profile. Neither is in `DEFAULT_CONFIG`, so they
appear only after first use.
**Importer:** treat both as unknown-but-known-legacy: archive them, report them, never execute. The map
should stop calling `patch_chunk_size` "live only".

### F12 — sampling values are plain JSON numbers; no float or rounding hazard
Probe **P5**: every default and every fixture value round-trips exactly through the JSON writer V1 uses,
and per-slot context is `context_size // parallel` derived at runtime
(`model_manager.py:428-432`), not stored. Import the *requested* values only and let V2 derive effective
capacity; never import an effective value as a setting. `idle_timeout_seconds` is floored to 60 only at
runtime (`:2474`), so the stored value is the user's. V1 writes with `allow_nan=True`, so a
hand-edited file *can* contain `NaN` or `Infinity` and `json.load` accepts both: the importer
must reject non-finite numbers explicitly rather than trust the parser.

## 6. Fixture corpus (`fixtures/`)

`fixtures/generate.py` re-derives the four `DEFAULT_TEMPLATES` rows and the four `correction_modes`
rows **from V1 by AST** and writes five crafted profiles plus a manifest and README. `--check` re-verifies
determinism without writing. No real personal data: a leak scan over every fixture file for
`D:\Projects`, `D:/Projects`, `C:\Users`, `C:/Users` returns no hits.

| Case | What it exercises | Config | History |
|---|---|---|---|
| `01-normal` | All 94 V1 defaults (39 at default, 54 changed), 7 template rows (4 exact built-ins + My Style + one `json_schema` row + one `grammar` row), 5 mode rows (4 exact built-ins with row 0 at the drifted 0.55, plus a custom row), 4 hotkeys including a custom-mode-strength silent binding, distinct chat sampling and hardware overrides, one deliberately unknown top-level key | 8,825 B, 95 keys, parses | 2 valid records |
| `02-corrupt` | A crash mid-write: the normal file truncated at 60 % plus a garbage tail | 5,306 B, `json.load` fails ("Expecting property name … line 137 col 487") | 1 valid + 1 corrupt line |
| `03-truncated` | Power loss: a strict prefix of valid JSON (only the closing braces missing) | 8,818 B, `json.load` fails ("Expecting delimiter … line 200 col 48") | 1 record cut mid-string, no trailing newline |
| `04-future-schema` | V1 keys plus `schema_version: 99`, `config_schema_version: 99` and future-only keys | 8,979 B, 100 keys, parses | 2 valid records |
| `05-model-paths` | Missing custom model path, missing separate chat model, mixed absolute and relative recents, missing backend executable, `backend_mode: "metal"` (inactive on Windows) | 8,888 B, 95 keys, parses | empty |

Verified independently (§2): parse or raise behaviour per case; template names and prompt bodies
byte-identical to V1 (True x4); built-in mode prompts byte-identical (True x3 plus row 3); distinct chat
sampling preserved (0.7 vs base 0.2); `defaults omitted by 01-normal: []`; leak scan none.
**Exact built-in bodies used.** The four `DEFAULT_TEMPLATES` bodies and the four built-in `correction_modes` bodies
are recorded verbatim (byte-identical to V1) in every fixture's `config.json`, with the SHA-256 of each `prompt` string
tabulated in `fixtures/v1-profiles/README.md` under "Built-in body hashes" and whole-file hashes in
`fixtures/v1-profiles/manifest.json`. Those hashes are the registry seeds card 10 should use for built-in
identification (F5); they must be treated as one entry per *known version*, not as the only acceptable version.

### 6.1 Expected importer behaviour per case

| Case | Must |
|---|---|
| `01-normal` | Import; every key accounted for as imported, archived or preserved-unknown; `synthetic_unknown_key` archived privately and shown in the report; row-0 threshold handled explicitly (imported as stored, or reported as a value V1 itself would have reset — the importer must state which, and must not silently reset). |
| `02-corrupt` | Refuse the config, report corrupt with the reason, apply nothing; the history's valid record may still be quarantined or imported per the history choice. |
| `03-truncated` | As `02-corrupt`, reported as truncated rather than corrupt when the error indicates EOF; destination unchanged. |
| `04-future-schema` | Report future-schema, import nothing, keep the profile recoverable. |
| `05-model-paths` | Import paths verbatim, mark each missing path unavailable; do **not** substitute, do not scan for replacements, do not copy weights. |

### 6.2 What the corpus deliberately cannot show
V1 has no schema version, so `04-future-schema` is synthesised: real V1 data cannot express it.
Likewise the fixtures cannot contain real owner data, so every value is synthetic by construction.

### 6.3 Recommended additions before the importer UI and exporter cards depend on it
Not required by this card and deliberately **not** added, to keep the corpus exactly the five promised
cases:

1. a legacy-profile case (`ac_same_as_chat`, `ac_model_path`, `correction_mode`, `hotkey`, `silent_hotkey`, `silent_strength`, and a profile with `hotkeys` omitted) — F7;
2. a template with **both** `grammar` and `json_schema` — F9;
3. a mode row whose body equals an *old* built-in version and a template row whose body equals `_OLD_REWRITE_POLISH_TEMPLATE_PROMPT` — F5;
4. protected terms beyond 200 entries and beyond 60 characters — F6;
5. an empty config (`{}`) and a config containing `NaN`, both accepted by `json.load` — F12.

## 7. V1 unchanged — proof

`check_v1_integrity.py` (run before and after all fixture work) records:

```
git_head         : c220ed6d86051ba0a1908dea7120a7e895f9696a   (unchanged)
git_status_count : 6                                          (unchanged: the 4 modified files and 2 untracked dirs predate this audit)
```

plus SHA-256 and nanosecond mtimes for all 15 files this audit read (`stet/constants.py`, `config.py`,
`history.py`, `app.py`, `text_utils.py`, `model_manager.py`, `messages.py`, `backend_manager.py`,
`utils.py`, `settings.py`, `settings_pages.py`, `welcome_window.py`, `main_window.py`, `config.json`,
`history.jsonl`) and the mtimes of the 36 existing `__pycache__/*.pyc` files, which proves no V1 module
was imported. Full values in `v1-integrity.json`.

Nothing was written, renamed, moved or deleted under `D:\Projects\Software\Stet`.

## 8. Open questions for the Lead (not decided here)

1. **`docs/contracts/MIGRATION-MAP.md` is stale in six rules** (F1–F3, F5, F6, F11). The map is an
   adopted contract and is outside this card's write scope, so I did not edit it. Someone with that scope
   should correct `backend_mode`, `flash_attn`/`chat_flash_attn`, the `chat_correction_*` row, the
   `gpu_layers` sentinel claim and `patch_chunk_size`, and link this report.
2. **`gpu_layers`/`chat_gpu_layers`:** the map asks the importer to convert 999/99 into "Auto". The
   source has no such sentinel; the value is an ordinary layer count. If V2 wants Auto semantics it must
   decide that from V2 policy, not from an import transform. Nothing was converted here.
3. **Row-0 `hallucination_threshold` drift:** should the importer apply V1's reset (a behaviour the user
   never chose) or preserve the stored number? That is a product decision, not an audit result.

## 9. Deliverables in this directory

| File | Purpose |
|---|---|
| `REPORT-v1-import-audit-2026-10-17.md` | this report |
| `key-table.md` | per-key table: 94 defaults plus 2 non-default keys, verdict, cited line, status, evidence |
| `map-crosscheck.md` | machine cross-check of every map row against the AST scan and file lengths |
| `v1-key-scan.json` | full AST scan: 43 production files, 572 literal key hits, 32 dynamic sites, per-file SHA-256 |
| `live-profile-schema.json` | key names, types and list shapes of the real V1 profile (no values) |
| `probes.json` | P1–P7 measured merge and precedence results |
| `v1-integrity.json` | V1 git HEAD and status, file SHA-256 and mtimes, `__pycache__` mtimes |
| `audit_v1_keys.py, crosscheck_map.py, inspect_live_profile_schema.py, probe_precedence.py, verify_fixtures.py, check_v1_integrity.py, build_report_tables.py` | the reproducible scripts behind every number above |
| `../../fixtures/generate.py, ../../fixtures/v1-profiles/**` | the crafted corpus and its generator |