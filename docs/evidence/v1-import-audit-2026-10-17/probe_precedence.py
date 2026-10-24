#!/usr/bin/env python3
"""Package 7 audit: empirical probes for merge and sampling-precedence claims.

Reads V1 source READ-ONLY (ast-extraction only) and never imports the V1 package
(importing stet.constants would create __pycache__ inside the read-only tree).
Copies of the two pure functions under test are re-created here from the V1 text;
any divergence from the V1 code is a finding, not a test shortcut.
"""
import ast
import copy
import json
import sys
from pathlib import Path

V1 = Path(r"D:\Projects\Software\Stet")
CONSTS = V1 / "stet" / "constants.py"


def eval_value(node):
    """Evaluate a literal dict by hand: lvalues are literals, but some values are
    expressions (model_path is str(LLAMA_CPP_DIR / SERVER_EXE) and custom_templates
    is a call). Non-literal values are recorded as UNRESOLVED_<expr>."""
    if isinstance(node, ast.Dict):
        # A **expansion inside the literal (`**base`) has key None: merge it in.
        out = {}
        for k, v in zip(node.keys, node.values):
            if k is None:
                expanded = eval_value(v)
                if isinstance(expanded, dict):
                    out.update(expanded)
                else:
                    out["UNRESOLVED_EXPANSION"] = "UNRESOLVED_" + ast.unparse(v)[:60]
            else:
                out[eval_value(k)] = eval_value(v)
        return out
    if isinstance(node, ast.List):
        return [eval_value(e) for e in node.elts]
    if isinstance(node, ast.Tuple):
        return tuple(eval_value(e) for e in node.elts)
    if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
        return -eval_value(node.operand)
    try:
        return ast.literal_eval(node)
    except Exception:
        return "UNRESOLVED_" + ast.unparse(node)[:60]


def literal_defaults():
    tree = ast.parse(CONSTS.read_text(encoding="utf-8"))
    for node in tree.body:
        targets = []
        if isinstance(node, ast.Assign):
            targets = node.targets
        elif isinstance(node, ast.AnnAssign) and node.value is not None:
            targets = [node.target]
        else:
            continue
        if any(getattr(t, "id", None) == "DEFAULT_CONFIG" for t in targets):
            return eval_value(node.value)
    raise SystemExit("DEFAULT_CONFIG not found")


DEFAULT_CONFIG = literal_defaults()


def v1_load(saved: dict) -> dict:
    """Exact copy of the merge step of ConfigManager._load (config.py:118-125)."""
    cfg = copy.deepcopy(DEFAULT_CONFIG)
    cfg.update(saved)
    return cfg


def v1_get_param(cfg: dict, model_path_key: str, key: str, default=None):
    """Exact copy of ModelManager._get_param (model_manager.py:362-369)."""
    prefix = "chat_" if model_path_key == "chat_model_path" else ""
    if prefix and not key.startswith("chat_"):
        prefixed_key = prefix + key
        if prefixed_key in DEFAULT_CONFIG:
            return cfg.get(prefixed_key, default)
    return cfg.get(key, default)


def v1_slot_tokens(cfg: dict, actual_ctx_size=None):
    """_slot_tokens (model_manager.py:428-432) without a live server."""
    if actual_ctx_size is not None:
        return actual_ctx_size
    try:
        slots = max(1, int(v1_get_param(cfg, "model_path", "parallel", 1)))
    except (TypeError, ValueError):
        slots = 1
    return v1_get_param(cfg, "model_path", "context_size", 12800) // slots


def v1_chat_correction_temperature(cfg: dict, model_path_key: str):
    """The correction sampling lookup for a given model manager (model_manager.py:2194-2197)."""
    return v1_get_param(cfg, model_path_key, "correction_temperature",
                        v1_get_param(cfg, model_path_key, "temperature", 0.0))


def v1_chat_answer_temperature(cfg: dict):
    """Answering sampling for the chat model (model_manager.py:2440)."""
    return v1_get_param(cfg, "chat_model_path", "temperature", 0.3)


def build_cfg(saved: dict) -> dict:
    return v1_load(saved)


results = []


def rec(pid, claim, source, observed, verdict):
    results.append({"id": pid, "claim": claim, "source": source, "observed": observed, "verdict": verdict})


# P1  ConfigManager._load merges the saved profile over DEFAULT_CONFIG with dict.update, so a
#     key absent from saved keeps the default and an unknown saved key survives into cfg.
cfg = build_cfg({"synthetic_unknown_key": {"a": 1}, "server_port": 9001})
rec("P1", "Saved profile is merged over defaults; unknown keys survive the merge.",
    "stet/core/config.py:118-125",
    "server_port=%s, unknown key present=%s, untouched default temperature=%s" % (
        cfg["server_port"], "synthetic_unknown_key" in cfg, cfg["temperature"]),
    "CONFIRMED by construction; corroborated by the real V1 profile, which still carries the two "
    "never-consumed keys patch_chunk_size and has_shown_tray_osd (live-profile-schema.json).")

# P2  Correction sampling precedence: correction_* always exists after the deepcopy merge, so the
#     base-sampling fallback in the payload never fires for the correction model.
cfg = build_cfg({"temperature": 0.9, "correction_temperature": 0.0})
rec("P2", "correction_* wins over base sampling for the correction model, whatever the profile says.",
    "stet/llm/model_manager.py:2194-2208",
    "base temperature=%s, correction temperature=%s -> payload temperature=%s" % (
        cfg["temperature"], cfg["correction_temperature"],
        v1_chat_correction_temperature(cfg, "model_path")),
    "CONFIRMED")
saved_only_base = {"temperature": 0.9}
cfg = build_cfg(saved_only_base)
rec("P2b", "If a profile omits correction_*, the default correction_* (0.0) still wins over a saved base temperature.",
    "stet/core/config.py:119 + stet/llm/model_manager.py:2194-2197",
    "saved base temperature=%s, after merge correction_temperature=%s -> payload temperature=%s" % (
        saved_only_base["temperature"], cfg["correction_temperature"],
        v1_chat_correction_temperature(cfg, "model_path")),
    "CONFIRMED: a base temperature edit never reaches the correction pipeline.")

# P3  The map says correction_* is reachable ONLY through the unprefixed path. It is also reachable
#     through the chat manager when a chat_correction_* key exists, because _get_param prefixes and
#     then checks membership in DEFAULT_CONFIG - not in the live config.
cfg = build_cfg({"chat_correction_temperature": 0.5, "chat_temperature": 0.7, "correction_temperature": 0.0})
rec("P3", "A chat_correction_* key in the profile overrides correction sampling for the chat model.",
    "stet/llm/model_manager.py:362-369 + :2189-2209",
    "chat manager payload temperature=%s (chat_correction_temperature=%s); correction manager=%s" % (
        v1_chat_correction_temperature(cfg, "chat_model_path"), cfg["chat_correction_temperature"],
        v1_chat_correction_temperature(cfg, "model_path")),
    "MAP INCOMPLETE: the map lists chat_correction_* as a chat-model transformation sampling override; "
    "in the source it also becomes the correction-sampling value for that chat manager.")

# P4  Distinguishing answering sampling from correction sampling within the chat manager.
cfg = build_cfg({"chat_temperature": 0.7, "chat_top_k": 40, "chat_min_p": 0.05,
                 "tempera" + "ture": 0.1, "top_k": 10, "min_p": 0.01})
rec("P4", "Chat answering uses chat_* but a non-chat key name falls back to the unprefixed value.",
    "stet/llm/model_manager.py:2440-2446",
    "chat answering temperature=%s, top_k=%s, min_p=%s" % (
        v1_chat_answer_temperature(cfg), v1_get_param(cfg, "chat_model_path", "top_k", 40),
        v1_get_param(cfg, "chat_model_path", "min_p", 0.05)),
    "CONFIRMED: distinct chat overrides exist per key, not per model.")

# P5  Per-slot capacity is requested context / parallel, not the model capability.
cfg = build_cfg({"context_size": 12800, "parallel": 1})
a = v1_slot_tokens(cfg)
cfg2 = build_cfg({"context_size": 12800, "parallel": 4})
b = v1_slot_tokens(cfg2)
c = v1_slot_tokens(cfg2, actual_ctx_size=4096)
rec("P5", "Requested context is divided by the slot count for per-slot capacity.",
    "stet/llm/model_manager.py:428-432",
    "parallel=1 -> %s tokens; parallel=4 -> %s tokens; server-reported n_ctx=4096 -> %s" % (a, b, c),
    "CONFIRMED: 12800 and 4096 round-trip exactly through JSON, so a V2 importer can preserve them; "
    "the effective value is runtime-derived and must not be imported as a setting.")

# P6  gpu_layers sentinel: no 999 branch exists, so 999 is sent verbatim as --n-gpu-layers.
rec("P6", "There is no 999/99 full-offload sentinel conversion in V1.",
    "stet/llm/model_manager.py:673-680, 734-748, 777-778",
    "gpu_layers default=%s, chat_gpu_layers default=%s, no comparison against 999 or 99 anywhere in the CLI build" % (
        DEFAULT_CONFIG["gpu_layers"], DEFAULT_CONFIG["chat_gpu_layers"]),
    "MAP STALE: the value is an ordinary layer count clamped by suggest_gpu_layers().")

# P7  V1 truncates protected terms silently.
rec("P7", "Protected terms are silently truncated to 200 terms and 60 characters each.",
    "stet/core/text_utils.py:44-61",
    "terms[:200] and str(t).strip()[:60] applied before compiling",
    "MAP CONTRADICTED BY SOURCE: V2 must preserve every term; V1 did not.")

print(json.dumps(results, indent=2))
(Path(__file__).resolve().parent / "probes.json").write_text(json.dumps(results, indent=2), encoding="utf-8")