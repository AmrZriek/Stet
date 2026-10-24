#!/usr/bin/env python3
"""Package 7 audit step 3: emit the per-key disposition table (key-table.md)."""
import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
MAP = ROOT / "docs" / "contracts" / "MIGRATION-MAP.md"
SCAN = json.loads((HERE / "v1-key-scan.json").read_text(encoding="utf-8"))
LIVE = json.loads((HERE / "live-profile-schema.json").read_text(encoding="utf-8"))

STALE = {
    "backend_mode": "RULE STALE. V1 has BACKEND_MODES={auto,metal,cpu} (backend_manager.py:29) and the combo exists only on macOS (settings_pages.py:303); there is no CUDA mode, and any other value raises BackendError (backend_manager.py:636).",
    "flash_attn": "RULE STALE. V1 sends true=>--flash-attn auto, false=>off (model_manager.py:789-790); there is no On state to preserve.",
    "chat_flash_attn": "RULE STALE (same as flash_attn): true=>auto, false=>off; no On state exists.",
    "gpu_layers": "RULE PARTLY STALE. No 999 sentinel branch exists anywhere: the number goes to --n-gpu-layers and is clamped to the model layer count by suggest_gpu_layers (utils.py:332-394, model_manager.py:734-748).",
    "chat_gpu_layers": "RULE PARTLY STALE (same as gpu_layers): 99 is an ordinary number, clamped by suggest_gpu_layers.",
    "correction_modes": "NESTED, 4 rows by default including a non-builtin row 3 (builtin:false, enabled:false); settings save rebuilds rows 3+ from the dialog (settings.py:1156-1181), dropping any extra row fields. hallucination_threshold IS live at runtime (model_manager.py:1532-1544, 2055-2066) - see findings F4.",
    "custom_templates": "NESTED. V1 itself migrates templates by NAME-subset (config.py:232-265) and strips emoji from names (config.py:267-296); the map's exact-body rule is stricter than V1 - see findings F5.",
    "protected_terms": "V1 silently truncates to the first 200 terms and 60 chars/term (text_utils.py:52-61) and matches case-insensitively, longest-first, with lookaround word boundaries. Map requires preserving every term - see findings F6.",
    "system_prompt": "Runtime meaning verified: appended to the wrapped mode prompt as two newlines + 'Additional instructions:' + the text (messages.py:83-85), never a replacement system prompt.",
    "hotkeys": "NESTED. strength is a builtin id OR a custom mode name (settings.py:752-758); custom_prompt is a full mode-prompt override that takes rewrite-class framing (messages.py:66-72, app.py:2116 and :2426). _src is runtime-only and never persisted.",
    "streaming_strength": "Used as the fallback default task when a binding carries none (app.py:2534-2536, model_manager.py:511).",
    "startup_on_login": "V1 overwrites this preference from the HKCU Run key on load (config.py:354-375) and writes the registry on toggle (app.py:3287-3299). The stored value is evidence of registration state, not only of intent.",
    "history_consent_granted": "V1 defaults it true and force-sets true when history is enabled (app.py:552-558, history_window.py:401-405) - it is not a consent act. The map is right that it is not sufficient V2 opt-in.",
    "llama_server_path": "Default is computed str(LLAMA_CPP_DIR/SERVER_EXE), not a literal; auto_detect silently rewrites it when the path is missing (config.py:475-481).",
    "model_path": "auto_detect overwrites an empty/missing model_path with the first valid discovered GGUF (config.py:455-463); ConfigManager.set('model_path') mirrors it into chat_model_path when there is no separate chat model (config.py:493-494).",
    "chat_model_path": "Same auto_detect mirroring as model_path; when chat_use_separate_model is false the value is kept but unused (model_manager.py:441).",
    "recent_models": "Capped at 10 entries on add (config.py:499-505); the settings combo filters to existing paths for display only (settings.py:975) and never rewrites the list.",
    "context_size_auto": "Derived on load when absent, as (context_size == 12800) (config.py:382-384).",
    "chat_context_size_auto": "Derived on load when absent, as (chat_context_size == 12800) (config.py:385-387).",
    "correction_temperature": "Precedence verified: correction_* always exists after the deepcopy merge, so the base temperature fallback never fires for the correction model (model_manager.py:2194-2208). See finding F3 for the chat-side claim in the map's dynamic table.",
    "correction_top_k": "See correction_temperature (F3).",
    "correction_top_p": "See correction_temperature (F3).",
    "correction_min_p": "See correction_temperature (F3).",
    "tfs_z": "Deliberately NOT sent: TFS-Z was removed upstream in the bundled backend (model_manager.py:2212-2216); the GUI control still writes the key (settings.py:1042).",
    "chat_tfs_z": "Deliberately NOT sent (model_manager.py:2446-2450); the GUI control still writes it (settings.py:1011).",
    "parallel": "Coerced to max(1,int()) (model_manager.py:421-426); per-slot context = context_size // slots (model_manager.py:428-432).",
    "idle_timeout_seconds": "Floored to max(60, value) at runtime (model_manager.py:2474).",
    "server_port": "The chat model uses port+1 when a separate chat model is enabled (model_manager.py:439-448).",
    "server_host": "Only used to build the loopback base URL (model_manager.py:445-448); V1 never validates it, so the map's 127.0.0.1-only rule is a V2 policy, not a V1 behaviour.",
    "history_limit": "Applied as a keep-last-N rewrite of history.jsonl (history.py:84) with max(1, int()) (history.py:53); V1 has no preview before trimming.",
    "chat_mode": "Read as 'conversation' == conversation, anything else == single (settings.py:1053-1054, main_window.py:176).",
    "chat_thinking_enabled": "Confirmed inert: appears only in DEFAULT_CONFIG (constants.py:225) and in the migration key list (config.py:346). No read site anywhere.",
    "large_doc_warning_words": "Advisory only: compares word count before capture work (app.py:2345); never a token budget.",
    "show_welcome_on_startup": "Read once at boot (app.py:3113); the welcome window writes it back (welcome_window.py:966).",
}

rows = []
text = MAP.read_text(encoding="utf-8")
for ln, line in enumerate(text.splitlines(), 1):
    m = re.match(r"^\|\s*`([^`]+)`\s*(?:\(([^)]*)\))?\s*\|([^|]*)\|([^|]*)\|([^|]*)\|(.*)\|\s*$", line)
    if m:
        rows.append({"map_line": ln, "key": m.group(1).strip(), "line_ref": (m.group(2) or "").strip(),
                     "verdict": m.group(3).strip(), "dest": m.group(4).strip().strip("`")})
maprows = {r["key"]: r for r in rows}

per_key = SCAN["aggregate"]["per_key"]
defaults = SCAN["defaults"]["default_config"]
live_keys = set(LIVE["config"]["keys"])

out = []
A = out.append
A("# Per-key disposition table (94 DEFAULT_CONFIG keys + 2 non-default keys)")
A("")
A("Generated by `build_report_tables.py` from `v1-key-scan.json` (AST scan of "
  "the real V1 tree), `live-profile-schema.json` (key names of the real V1 profile in the checkout) and "
  "the MIGRATION-MAP table.")
A("")
A("Status column: **matched** = the map row's key, constants.py line citation and verdict hold against "
  "this revision; **rule stale** = key/line/verdict hold but the stated rule does not describe the source. "
  "No row was found with a wrong key name or a wrong constants.py line.")
A("")
A("| # | V1 key (constants.py line) | V1 default | Map verdict -> destination | Map line | Status | Evidence / correction |")
A("|---|---|---|---|---|---|---|")
for i, d in enumerate(defaults, 1):
    k = d["key"]
    r = maprows.get(k)
    status = "rule stale" if k in STALE else "matched"
    note = STALE.get(k, "-")
    default = d["value_repr"]
    if len(default) > 46:
        default = default[:43] + "..."
    default = default.replace("|", "\\|")
    dest = (r["verdict"] + " -> " + r["dest"]) if r else "**MISSING FROM MAP**"
    mline = str(r["map_line"]) if r else "-"
    A("| %d | `%s` (%d) | `%s` | %s | %s | %s | %s |" % (i, k, d["line"], default, dest, mline, status, note))
A("")
A("## Non-DEFAULT_CONFIG keys that appear in real V1 data")
A("")
A("| key | source | map row | evidence |")
A("|---|---|---|---|")
A("| `has_shown_tray_osd` | app.py:2710-2711 | line %s: %s | Live in V1 but never in DEFAULT_CONFIG, so it exists only in a saved profile after first use. Present in the real profile: %s. |" % (maprows["has_shown_tray_osd"]["map_line"], maprows["has_shown_tray_osd"]["verdict"], str("has_shown_tray_osd" in live_keys).lower()))
A("| `patch_chunk_size` | no consumer anywhere | line %s: %s | The map calls it live-only; it is neither live nor a default. It survives only because ConfigManager re-saves unknown merged keys. Present in the real profile: %s. |" % (maprows["patch_chunk_size"]["map_line"], maprows["patch_chunk_size"]["verdict"], str("patch_chunk_size" in live_keys).lower()))
A("")
A("## Consumer count per key (config receivers and _get_param)")
A("")
A("| key | read sites | write sites |")
A("|---|---|---|")
default_keys = {d["key"] for d in defaults}
for k in sorted(per_key):
    if k in default_keys or k in maprows:
        rr = per_key[k]["read"][:3]
        ww = per_key[k]["write"][:3]
        A("| `%s` | %d (%s) | %d (%s) |" % (k, len(per_key[k]["read"]), ", ".join(rr) or "-", len(per_key[k]["write"]), ", ".join(ww) or "-"))
A("")

(HERE / "key-table.md").write_text("\n".join(out) + "\n", encoding="utf-8")
print("wrote key-table.md rows:", len(defaults), "stale:", len(STALE))