"""Package 7 audit: prove the read-only audit did not change V1.

Uses git (V1 checkout is a git repo) plus file hashes and mtimes of the files this
audit read. Opened for reading only; no writes to D:\Projects\Software\Stet.
"""
import hashlib, json, os, subprocess, sys
from pathlib import Path

V1 = Path(r"D:\Projects\Software\Stet")
READ_FILES = [
    "stet/constants.py", "stet/core/config.py", "stet/core/history.py", "stet/core/app.py",
    "stet/core/text_utils.py", "stet/llm/model_manager.py", "stet/llm/messages.py",
    "stet/llm/backend_manager.py", "stet/llm/utils.py", "stet/ui/settings.py",
    "stet/ui/settings_pages.py", "stet/ui/welcome_window.py", "stet/ui/main_window.py",
    "config.json", "history.jsonl",
]

def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for c in iter(lambda: f.read(1 << 20), b""):
            h.update(c)
    return h.hexdigest()

def git(*a):
    return subprocess.run(["git", "-C", str(V1), *a], capture_output=True, text=True, check=False).stdout

out = {"v1_root": str(V1)}
out["git_head"] = git("rev-parse", "HEAD").strip()
out["git_branch"] = git("rev-parse", "--abbrev-ref", "HEAD").strip()
status = git("status", "--porcelain")
out["git_status_lines"] = [l for l in status.splitlines() if l.strip()]
out["git_status_count"] = len(out["git_status_lines"])
out["files"] = []
for rel in READ_FILES:
    p = V1 / rel
    st = p.stat()
    out["files"].append({"path": rel, "sha256": sha(p), "bytes": st.st_size,
                         "mtime_ns": st.st_mtime_ns})
out["pycache_mtime_ns"] = {
    str(p.relative_to(V1)).replace("\\", "/"): p.stat().st_mtime_ns
    for p in sorted((V1 / "stet").rglob("*.pyc"))
}
print(json.dumps(out, indent=2))
(Path(__file__).resolve().parent / "v1-integrity.json").write_text(json.dumps(out, indent=2), encoding="utf-8")