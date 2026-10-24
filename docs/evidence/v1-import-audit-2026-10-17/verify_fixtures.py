import json, hashlib, pathlib
root = pathlib.Path(r"D:\Projects\Software\Stet v2\fixtures\v1-profiles")
for case in sorted(p for p in root.iterdir() if p.is_dir()):
    cp = case / "config.json"
    raw = cp.read_bytes()
    try:
        obj = json.loads(raw)
        print(case.name, "PARSES keys=", len(obj), "sha256=", hashlib.sha256(raw).hexdigest()[:16])
    except Exception as e:
        print(case.name, "INVALID:", type(e).__name__, str(e)[:90], "sha256=", hashlib.sha256(raw).hexdigest()[:16])
    hp = case / "history.jsonl"
    if hp.exists():
        b = hp.read_bytes()
        hl = b.decode("utf-8", "replace").splitlines()
        good = bad = 0
        for l in hl:
            try:
                json.loads(l); good += 1
            except Exception:
                bad += 1
        nl = b.endswith(b"\n")
        print("   history lines:", len(hl), "parsable:", good, "bad:", bad, "ends_newline:", nl)
# leak check: no real user/home or V1 project paths anywhere
import re
leaks = []
for p in root.rglob("*"):
    if p.is_file():
        t = p.read_text(encoding="utf-8", errors="replace")
        for pat in ["D:\\Projects", "C:\\Users", "Amr", "Amrzr"]:
            if pat in t:
                leaks.append((str(p), pat))
print("LEAKS:", leaks or "none")
# builtin body equality against V1 constants
import ast
src = pathlib.Path(r"D:\Projects\Software\Stet\stet\constants.py").read_text(encoding="utf-8")
tree = ast.parse(src)
def find(name):
    for n in tree.body:
        tg = n.targets if isinstance(n, ast.Assign) else ([n.target] if isinstance(n, ast.AnnAssign) and n.value else [])
        if any(getattr(t, "id", None) == name for t in tg):
            return n.value
dt = ast.literal_eval(find("DEFAULT_TEMPLATES"))
def eval_value(node):
    if isinstance(node, ast.Dict):
        out = {}
        for k, v in zip(node.keys, node.values):
            if k is None:
                out.update(eval_value(v))
            else:
                out[eval_value(k)] = eval_value(v)
        return out
    if isinstance(node, ast.List):
        return [eval_value(e) for e in node.elts]
    if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
        return -eval_value(node.operand)
    try:
        return ast.literal_eval(node)
    except Exception:
        return "UNRESOLVED_" + ast.unparse(node)[:60]
DEFAULTS = eval_value(find("DEFAULT_CONFIG"))
dc = DEFAULTS["correction_modes"]
cfg = json.loads((root / "01-normal" / "config.json").read_text(encoding="utf-8"))
tnames = [t.get("name") for t in cfg["custom_templates"]]
print("V1 template names:", [t["name"] for t in dt])
print("fixture template names:", tnames)
for t in dt:
    match = [f for f in cfg["custom_templates"] if f.get("name") == t["name"]]
    print("  body exact:", t["name"], bool(match) and match[0].get("prompt") == t["prompt"])
print("V1 mode names:", [m["name"] for m in dc])
print("fixture mode names:", [m.get("name") for m in cfg["correction_modes"]])
print("fixture mode thresholds:", [m.get("hallucination_threshold") for m in cfg["correction_modes"]])
for i in range(3):
    print("  builtin prompt exact:", dc[i]["name"], cfg["correction_modes"][i].get("prompt") == dc[i]["prompt"])
print("row3 prompt exact:", cfg["correction_modes"][3].get("prompt") == dc[3]["prompt"])
print("distinct chat sampling:", cfg.get("chat_temperature"), "vs base", cfg.get("temperature"))
# every V1 DEFAULT_CONFIG key representable? report which defaults the normal fixture omits
print("defaults omitted by 01-normal:", sorted(set(DEFAULTS) - set(cfg)))
print("fixture-only top-level keys in 01-normal:", sorted(set(cfg) - set(DEFAULTS)))