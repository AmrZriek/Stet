#!/usr/bin/env python3
"""Workspace PreToolUse hook for Stet: prevents locked target/release builds and low-VRAM model smoke runs."""
import json
import re
import subprocess
import sys


def _allow():
    sys.stdout.write('{"decision":"allow"}\n')


def _live_target_release_running():
    for exe in ("stet-v2-desktop.exe", "stet-v2-uia.exe"):
        try:
            res = subprocess.run(
                ["tasklist", "/FI", f"IMAGENAME eq {exe}", "/NH"],
                capture_output=True, text=True, timeout=2,
            )
            if exe.lower() not in (res.stdout or "").lower():
                continue
            ps = subprocess.run(
                [
                    "powershell", "-NoProfile", "-Command",
                    f"(Get-Process -Name '{exe[:-4]}' -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Path) -join ';'"
                ],
                capture_output=True, text=True, timeout=3,
            )
            paths = (ps.stdout or "").lower().replace("/", "\\")
            if "\\target\\release\\" in paths:
                return exe
        except Exception:
            return None
    return None


def _free_vram_mib():
    try:
        res = subprocess.run(
            ["nvidia-smi", "--query-gpu=memory.free", "--format=csv,noheader,nounits"],
            capture_output=True, text=True, timeout=2,
        )
        if res.returncode != 0:
            return None
        vals = [int(x.strip()) for x in res.stdout.splitlines() if x.strip().isdigit()]
        return max(vals) if vals else None
    except Exception:
        return None


def main():
    try:
        raw = sys.stdin.read().strip()
        payload = json.loads(raw) if raw else {}
    except Exception:
        _allow()
        return

    cmd = (((payload.get("toolCall") or {}).get("args") or {}).get("CommandLine")) or ""
    if not isinstance(cmd, str) or not cmd.strip():
        _allow()
        return

    # Guard 1: cargo build --release without --target-dir / CARGO_TARGET_DIR while live Stet holds target/release.
    has_release_build = bool(re.search(r"\bcargo\b[^\n;]*\bbuild\b[^\n;]*--release\b", cmd))
    has_alt_target = bool(re.search(r"--target-dir\b|CARGO_TARGET_DIR\b", cmd))
    if has_release_build and not has_alt_target:
        locked_exe = _live_target_release_running()
        if locked_exe:
            sys.stdout.write(json.dumps({
                "decision": "deny",
                "reason": (
                    f"Live {locked_exe} currently holds target/release open. "
                    "Pass --target-dir .runtime/candidate-target (warm isolated cache) "
                    "or stop the live Stet instance with owner approval first."
                ),
            }) + "\n")
            return

    # Guard 2: private-desktop-smoke.ps1 -ModelRecovery when free GPU VRAM < 2200 MiB.
    if "private-desktop-smoke.ps1" in cmd and re.search(r"-ModelRecovery\b", cmd, re.IGNORECASE):
        free_mib = _free_vram_mib()
        if free_mib is not None and free_mib < 2200:
            sys.stdout.write(json.dumps({
                "decision": "ask",
                "reason": (
                    f"Only {free_mib} MiB GPU VRAM free (live llama.exe is likely loaded). "
                    "Use -StatusOnly or get approval to stop live Stet before -ModelRecovery."
                ),
            }) + "\n")
            return

    _allow()


if __name__ == "__main__":
    main()
