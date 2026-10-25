#!/usr/bin/env python3
"""Exercise a llama.cpp server build against Stet's production launch surface.

This is the evidence engine behind tools/backend/verify-backend-release.ps1. It
starts only servers it owns, on ephemeral loopback ports, with the model and logs
under the caller's work directory. It never attaches to another process, never
edits a profile, and never deletes a file.

Checks are grouped into named scenarios so a single control failure is visible
without hiding the rest. Exit codes:

  0  every required check passed
  2  a required check failed (CODE_CHANGE_REQUIRED)
  3  the harness could not run (BLOCKED)
"""

from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import http.client
import json
import os
import re
import socket
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Callable

ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
VERSION = re.compile(
    r"version:\s*(?P<version>\S+)\s+\(build\s+(?P<build>\d+),\s*commit\s+(?P<commit>[0-9a-f]+)\)"
)

# Must match crates/stet-engine/src/hardware.rs REQUIRED_FLAGS.
REQUIRED_FLAGS = [
    "--device",
    "--gpu-layers",
    "--flash-attn",
    "--log-verbosity",
    "--no-log-prefix",
    "--no-log-timestamps",
    "--log-colors",
]

# Every flag launch_args emits, plus the shared-hardware flags Stet stores but
# does not currently emit. The latter are tested and reported separately.
PRODUCTION_FLAGS = [
    "--model",
    "--host",
    "--port",
    "--ctx-size",
    "--parallel",
    "--fit",
    "--device",
    "--gpu-layers",
    "--flash-attn",
    "--jinja",
    "--reasoning",
    "--reasoning-budget",
    "--no-webui",
    "--log-verbosity",
    "--no-log-prefix",
    "--no-log-timestamps",
    "--log-colors",
]

STORED_NOT_EMITTED_FLAGS = [
    "--threads",
    "--threads-batch",
    "--batch-size",
    "--ubatch-size",
]


def utcnow() -> str:
    return _dt.datetime.now(_dt.timezone.utc).isoformat(timespec="seconds")


def clean(text: str) -> str:
    return ANSI.sub("", text or "").replace("\r", "")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def unique_path(directory: Path, stem: str, suffix: str) -> Path:
    candidate = directory / f"{stem}{suffix}"
    if not candidate.exists():
        return candidate
    index = 2
    while True:
        candidate = directory / f"{stem}-{index}{suffix}"
        if not candidate.exists():
            return candidate
        index += 1


class HttpResponse:
    def __init__(self, status: int, headers: dict[str, str], body: bytes):
        self.status = status
        self.headers = headers
        self.body = body

    @property
    def text(self) -> str:
        return self.body.decode("utf-8", "replace")

    def json(self) -> Any:
        try:
            return json.loads(self.body)
        except Exception:
            return None


def http_request(
    port: int,
    method: str,
    path: str,
    body: dict[str, Any] | None = None,
    timeout: float = 30.0,
) -> HttpResponse:
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    headers: dict[str, str] = {}
    payload = None
    if body is not None:
        payload = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    try:
        connection.request(method, path, body=payload, headers=headers)
        response = connection.getresponse()
        data = response.read()
        return HttpResponse(response.status, dict(response.getheaders()), data)
    finally:
        connection.close()


def health(port: int, timeout: float = 2.0) -> tuple[bool, int | None, str]:
    try:
        response = http_request(port, "GET", "/health", timeout=timeout)
        return response.status == 200, response.status, response.text[:300]
    except Exception as error:  # connection refused while the child is still starting
        return False, None, f"{type(error).__name__}: {error}"


def option_lines(help_text: str) -> list[str]:
    """Definition lines only; a description that mentions a flag is not a definition."""
    lines = []
    for line in clean(help_text).splitlines():
        stripped = line.strip()
        if stripped.startswith("-") and len(stripped) > 2:
            lines.append(stripped)
    return lines


def option_tokens(line: str) -> list[str]:
    # Alias columns are left-aligned; descriptions begin after a wide gap. 80
    # columns covers every definition line in the pinned and target help pages.
    return re.findall(r"(?<![\w-])(--[A-Za-z0-9][A-Za-z0-9-]*)", line[:80])


def all_options(help_text: str) -> set[str]:
    found: set[str] = set()
    for line in option_lines(help_text):
        found.update(option_tokens(line))
    return found


def flag_line(help_text: str, flag: str) -> str | None:
    found = None
    for line in option_lines(help_text):
        if flag in option_tokens(line):
            found = line
    return found


def flag_domain(line: str | None) -> str:
    if not line:
        return "absent"
    for pattern in (r"\[[^\]]+\]", r"\{[^}]+\}", r"<[^>]+>"):
        match = re.search(pattern, line)
        if match:
            return match.group(0)
    if re.search(r"\bN\b", line):
        return "N"
    if re.search(r"\bFNAME\b", line):
        return "FNAME"
    return "value"


def flag_table(target_help: str, baseline_help: str | None) -> dict[str, Any]:
    rows = []
    for flag in PRODUCTION_FLAGS + [f for f in REQUIRED_FLAGS if f not in PRODUCTION_FLAGS]:
        line = flag_line(target_help, flag)
        base = flag_line(baseline_help, flag) if baseline_help else None
        rows.append(
            {
                "flag": flag,
                "required": flag in REQUIRED_FLAGS,
                "present": line is not None,
                "domain": flag_domain(line),
                "line": line,
                "baseline_present": (base is not None) if baseline_help else None,
                "baseline_domain": flag_domain(base) if baseline_help else None,
                "changed_vs_pin": (line != base) if (baseline_help and line and base) else None,
            }
        )

    baseline_options = all_options(baseline_help) if baseline_help else set()
    target_options = all_options(target_help)
    serve_present = any("serve" in line for line in option_lines(target_help))
    return {
        "rows": rows,
        "serve_subcommand_advertised": serve_present,
        "option_count": len(target_options),
        "baseline_option_count": len(baseline_options) if baseline_help else None,
        "added_options": sorted(target_options - baseline_options) if baseline_help else [],
        "removed_options": sorted(baseline_options - target_options) if baseline_help else [],
        "stored_not_emitted": [
            {
                "flag": flag,
                "present": flag_line(target_help, flag) is not None,
                "line": flag_line(target_help, flag),
            }
            for flag in STORED_NOT_EMITTED_FLAGS
        ],
    }


def parse_version(text: str) -> dict[str, Any]:
    match = VERSION.search(clean(text))
    if not match:
        return {"raw": clean(text).strip()[:1000], "parsed": False}
    return {
        "parsed": True,
        "version": match.group("version"),
        "build": int(match.group("build")),
        "commit": match.group("commit"),
        "raw": clean(text).strip()[:1000],
    }


def run_capture(exe: Path, args: list[str], cwd: Path, env: dict[str, str], timeout: float = 20.0) -> dict[str, Any]:
    started = time.time()
    try:
        completed = subprocess.run(
            [str(exe), *args],
            cwd=str(cwd),
            env=env,
            capture_output=True,
            timeout=timeout,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        return {
            "exit_code": completed.returncode,
            "stdout": clean(completed.stdout.decode("utf-8", "replace")),
            "stderr": clean(completed.stderr.decode("utf-8", "replace")),
            "timed_out": False,
            "duration_s": round(time.time() - started, 3),
        }
    except subprocess.TimeoutExpired as error:
        return {
            "exit_code": None,
            "stdout": clean((error.stdout or b"").decode("utf-8", "replace")),
            "stderr": clean((error.stderr or b"").decode("utf-8", "replace")),
            "timed_out": True,
            "duration_s": round(time.time() - started, 3),
        }


def production_args(
    model: Path,
    port: int | str,
    *,
    context: int = 2048,
    device: str | None = None,
    gpu_layers: str = "auto",
    flash: str = "auto",
    extra: list[str] | None = None,
) -> list[str]:
    """The exact order and values from crates/stet-engine/src/lib.rs launch_args."""
    args = [
        "--model",
        str(model),
        "--host",
        "127.0.0.1",
        "--port",
        str(port),
        "--ctx-size",
        str(context),
        "--parallel",
        "1",
        "--fit",
        "on",
    ]
    if device is not None:
        args += ["--device", device]
    args += [
        "--gpu-layers",
        gpu_layers,
        "--flash-attn",
        flash,
    ]
    if extra:
        args += extra
    args += [
        "--jinja",
        "--reasoning",
        "off",
        "--reasoning-budget",
        "0",
        "--no-webui",
        "--log-verbosity",
        "4",
        "--no-log-prefix",
        "--no-log-timestamps",
        "--log-colors",
        "off",
    ]
    return args


class ServerRun:
    def __init__(
        self,
        name: str,
        exe: Path,
        args: list[str],
        *,
        work: Path,
        env: dict[str, str],
        port: int | None = None,
        startup_timeout: float = 30.0,
    ):
        self.name = name
        self.exe = exe
        self.work = work
        self.env = env
        self.port = port or free_port()
        # A placeholder keeps the production argument list readable while still
        # binding the health probe to the exact port the child was told to use.
        self.args = [str(self.port) if item == "{PORT}" else item for item in args]
        self.startup_timeout = startup_timeout
        self.process: subprocess.Popen[bytes] | None = None
        self.stdout_path: Path | None = None
        self.stderr_path: Path | None = None
        self.started_at = time.time()
        self.notes: list[str] = []

    def start(self) -> bool:
        logs = self.work / "logs"
        logs.mkdir(parents=True, exist_ok=True)
        self.stdout_path = unique_path(logs, self.name, ".stdout.log")
        self.stderr_path = unique_path(logs, self.name, ".stderr.log")
        stdout = self.stdout_path.open("xb")
        stderr = self.stderr_path.open("xb")
        try:
            self.process = subprocess.Popen(
                [str(self.exe), *self.args],
                cwd=str(self.exe.parent),
                env=self.env,
                stdout=stdout,
                stderr=stderr,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        finally:
            stdout.close()
            stderr.close()

        deadline = time.time() + self.startup_timeout
        while time.time() < deadline:
            if self.process.poll() is not None:
                return False
            ok, status, _ = health(self.port, timeout=1.0)
            if ok:
                return True
            time.sleep(0.2)
        return False

    def stderr_tail(self, lines: int = 40) -> str:
        if not self.stderr_path or not self.stderr_path.exists():
            return ""
        text = clean(self.stderr_path.read_text("utf-8", "replace"))
        return "\n".join(text.splitlines()[-lines:])

    def stdout_tail(self, lines: int = 10) -> str:
        if not self.stdout_path or not self.stdout_path.exists():
            return ""
        text = clean(self.stdout_path.read_text("utf-8", "replace"))
        return "\n".join(text.splitlines()[-lines:])

    def error_text(self) -> str:
        return (self.stderr_tail(20) + "\n" + self.stdout_tail(5)).strip()

    def stop(self) -> None:
        if self.process is None:
            return
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                try:
                    self.process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    pass
        self.process = None


def check(name: str, ok: bool, detail: str = "", **evidence: Any) -> dict[str, Any]:
    return {"name": name, "ok": bool(ok), "detail": detail, "evidence": evidence}


def wait_exit(process: subprocess.Popen[bytes], seconds: float) -> int | None:
    deadline = time.time() + seconds
    while time.time() < deadline:
        code = process.poll()
        if code is not None:
            return code
        time.sleep(0.1)
    return None


def chat_body(*, stream: bool = False, max_tokens: int = 6, **sampling: Any) -> dict[str, Any]:
    body: dict[str, Any] = {
        "model": "local",
        "messages": [{"role": "user", "content": "Reply with one short sentence."}],
        "max_tokens": max_tokens,
        "stream": stream,
    }
    # Stet always sends temperature/top_k; top_p/min_p only when supplied.
    body.setdefault("temperature", 0.0)
    body.setdefault("top_k", 1)
    body.update(sampling)
    return body


def endpoint_probe(port: int) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for path in ("/health", "/props", "/v1/models", "/"):
        try:
            response = http_request(port, "GET", path, timeout=10)
            parsed = response.json()
            entry: dict[str, Any] = {
                "status": response.status,
                "content_type": response.headers.get("Content-Type", ""),
            }
            if path == "/props" and isinstance(parsed, dict):
                entry["top_level_keys"] = sorted(parsed.keys())
                params = (
                    parsed.get("default_generation_settings", {}).get("params", {})
                    if isinstance(parsed.get("default_generation_settings"), dict)
                    else {}
                )
                entry["params_subset"] = {
                    key: params.get(key)
                    for key in (
                        "temperature",
                        "top_k",
                        "top_p",
                        "min_p",
                        "reasoning_format",
                        "n_ctx",
                    )
                    if key in params
                }
                for key in ("n_ctx", "total_slots", "model_path", "build_info", "chat_template"):
                    if key in parsed:
                        value = parsed[key]
                        entry[key] = (
                            f"<{len(value)} chars>" if key == "chat_template" and isinstance(value, str) else value
                        )
                if isinstance(parsed.get("default_generation_settings"), dict):
                    settings = parsed["default_generation_settings"]
                    for key in ("n_ctx", "n_ctx_per_seq", "total_slots"):
                        if key in settings:
                            entry[f"default_generation_settings.{key}"] = settings[key]
            elif path == "/v1/models" and isinstance(parsed, dict):
                data = parsed.get("data") or []
                entry["models"] = [
                    {
                        "id": item.get("id"),
                        "capabilities": item.get("capabilities"),
                        "architecture": item.get("architecture"),
                    }
                    for item in data[:2]
                    if isinstance(item, dict)
                ]
            elif path == "/health":
                entry["body"] = parsed if parsed is not None else response.text[:200]
            result[path] = entry
        except Exception as error:
            result[path] = {"error": f"{type(error).__name__}: {error}"}
    return result


def streaming_probe(port: int) -> dict[str, Any]:
    body = chat_body(stream=True, max_tokens=12)
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    chunks: list[dict[str, Any]] = []
    saw_done = False
    started = time.time()
    try:
        connection.request(
            "POST",
            "/v1/chat/completions",
            body=json.dumps(body).encode("utf-8"),
            headers={"Content-Type": "application/json"},
        )
        response = connection.getresponse()
        status = response.status
        if status != 200:
            return {"status": status, "ok": False, "body": response.read()[:300].decode("utf-8", "replace")}
        while len(chunks) < 200:
            line = response.readline()
            if not line:
                break
            text = line.decode("utf-8", "replace").strip()
            if not text.startswith("data:"):
                continue
            payload = text[5:].strip()
            if payload == "[DONE]":
                saw_done = True
                break
            try:
                event = json.loads(payload)
            except Exception:
                continue
            delta = (
                event.get("choices", [{}])[0].get("delta", {})
                if isinstance(event.get("choices"), list) and event["choices"]
                else {}
            )
            chunks.append(
                {
                    "content": delta.get("content"),
                    "role": delta.get("role"),
                    "finish_reason": event.get("choices", [{}])[0].get("finish_reason")
                    if isinstance(event.get("choices"), list) and event["choices"]
                    else None,
                }
            )
        return {
            "status": status,
            "ok": status == 200 and len(chunks) > 0,
            "chunks": len(chunks),
            "saw_done": saw_done,
            "first_content": next((c["content"] for c in chunks if c.get("content")), None),
            "duration_s": round(time.time() - started, 3),
        }
    finally:
        connection.close()


def cancel_probe(port: int) -> dict[str, Any]:
    body = chat_body(stream=True, max_tokens=64)
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    first = None
    started = time.time()
    try:
        connection.request(
            "POST",
            "/v1/chat/completions",
            body=json.dumps(body).encode("utf-8"),
            headers={"Content-Type": "application/json"},
        )
        response = connection.getresponse()
        status = response.status
        if status != 200:
            return {"status": status, "ok": False, "body": response.read()[:300].decode("utf-8", "replace")}
        while time.time() - started < 10:
            line = response.readline()
            if not line:
                break
            text = line.decode("utf-8", "replace").strip()
            if text.startswith("data:"):
                first = text[5:].strip()[:200]
                break
        response.close()
    finally:
        connection.close()
    time.sleep(0.5)
    ok_health, health_status, health_body = health(port)
    followup = http_request(port, "POST", "/v1/chat/completions", chat_body(max_tokens=4), timeout=30)
    return {
        "status": status,
        "first_event": first,
        "cancelled_during_stream": first is not None,
        "health_after_cancel": {"ok": ok_health, "status": health_status, "body": health_body},
        "followup_status": followup.status,
        "followup_has_choices": isinstance(followup.json(), dict) and bool(followup.json().get("choices")),
        "ok": bool(first) and ok_health and followup.status == 200,
        "duration_s": round(time.time() - started, 3),
    }


def sampled_completion(port: int, **sampling: Any) -> dict[str, Any]:
    body = chat_body(max_tokens=4, **sampling)
    try:
        response = http_request(port, "POST", "/v1/chat/completions", body, timeout=30)
        parsed = response.json()
        choices = parsed.get("choices") if isinstance(parsed, dict) else None
        message = choices[0].get("message", {}) if choices else {}
        return {
            "status": response.status,
            "ok": response.status == 200 and bool(choices),
            "sampling": sampling,
            "finish_reason": choices[0].get("finish_reason") if choices else None,
            "content": message.get("content"),
            "reasoning_content": message.get("reasoning_content"),
            "usage": parsed.get("usage") if isinstance(parsed, dict) else None,
        }
    except Exception as error:
        return {"status": None, "ok": False, "sampling": sampling, "error": f"{type(error).__name__}: {error}"}


def run_negative(
    name: str,
    exe: Path,
    args: list[str],
    *,
    work: Path,
    env: dict[str, str],
    port: int | None = None,
    hold_port: bool = False,
    timeout: float = 20.0,
) -> dict[str, Any]:
    logs = work / "logs"
    logs.mkdir(parents=True, exist_ok=True)
    stdout_path = unique_path(logs, name, ".stdout.log")
    stderr_path = unique_path(logs, name, ".stderr.log")
    listener = None
    if hold_port:
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
            listener.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        listener.bind(("127.0.0.1", port or 0))
        listener.listen(1)
        port = listener.getsockname()[1]
        # The production list is rendered before the port is known only for this
        # negative test; replace the placeholder token explicitly.
        args = [str(port) if item == "{PORT}" else item for item in args]
    started = time.time()
    with stdout_path.open("xb") as stdout, stderr_path.open("xb") as stderr:
        process = subprocess.Popen(
            [str(exe), *args],
            cwd=str(exe.parent),
            env=env,
            stdout=stdout,
            stderr=stderr,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    try:
        exit_code = wait_exit(process, timeout)
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
        if listener is not None:
            listener.close()
    error_text = "\n".join(
        [
            clean(stderr_path.read_text("utf-8", "replace"))[-2000:],
            clean(stdout_path.read_text("utf-8", "replace"))[-1000:],
        ]
    ).strip()
    return {
        "name": name,
        "exit_code": exit_code,
        "ended_within_timeout": exit_code is not None,
        "port": port,
        "error_tail": "\n".join(error_text.splitlines()[-25:]),
        "duration_s": round(time.time() - started, 3),
    }


def scenario_result(run: ServerRun, started: float) -> dict[str, Any]:
    return {
        "name": run.name,
        "port": run.port,
        "exe": str(run.exe),
        "args": run.args,
        "launched": run.process is not None,
        "notes": run.notes,
        "stdout_log": str(run.stdout_path) if run.stdout_path else None,
        "stderr_log": str(run.stderr_path) if run.stderr_path else None,
        "duration_s": round(time.time() - started, 3),
    }


def run_server_scenario(
    name: str,
    exe: Path,
    args: list[str],
    *,
    work: Path,
    env: dict[str, str],
    exercise: Callable[[int, ServerRun], list[dict[str, Any]]] | None = None,
    startup_timeout: float = 30.0,
) -> dict[str, Any]:
    run = ServerRun(name, exe, args, work=work, env=env, startup_timeout=startup_timeout)
    started = time.time()
    checks: list[dict[str, Any]] = []
    try:
        launched = run.start()
        result = scenario_result(run, started)
        result["launched"] = launched
        if not launched:
            result["failed_to_start"] = True
            result["exit_code"] = run.process.poll() if run.process else None
            result["error_tail"] = run.error_text()
            checks.append(
                check(
                    f"{name}.launch",
                    False,
                    "server did not reach /health",
                    exit_code=result["exit_code"],
                    error_tail=result["error_tail"],
                )
            )
        elif exercise is not None:
            checks.extend(exercise(run.port, run))
    except Exception as error:
        result = scenario_result(run, started)
        result["exception"] = f"{type(error).__name__}: {error}"
        checks.append(check(f"{name}.exception", False, result["exception"]))
    finally:
        run.stop()
    result["checks"] = checks
    result["ok"] = bool(checks) and all(item["ok"] for item in checks)
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--server", required=True, type=Path, help="CPU llama-server.exe")
    parser.add_argument("--model", required=True, type=Path, help="small GGUF with a chat template")
    parser.add_argument("--out", required=True, type=Path, help="matrix JSON output path")
    parser.add_argument("--work", required=True, type=Path, help="logs/help directory (must be empty/new)")
    parser.add_argument("--cuda-server", type=Path, help="CUDA llama-server.exe (optional)")
    parser.add_argument("--cudart", type=Path, help="CUDA runtime directory (optional)")
    parser.add_argument("--serve-exe", type=Path, help="unified llama.exe (optional)")
    parser.add_argument("--baseline-help", type=Path, help="help.txt from the pinned build (optional)")
    parser.add_argument("--cuda-expected", action="store_true", help="fail if CUDA is present but untested")
    args = parser.parse_args()

    if not args.server.is_file():
        print(f"matrix: BLOCKED - server not found: {args.server}", file=sys.stderr)
        return 3
    if not args.model.is_file():
        print(f"matrix: BLOCKED - model not found: {args.model}", file=sys.stderr)
        return 3
    args.work.mkdir(parents=True, exist_ok=True)
    args.out.parent.mkdir(parents=True, exist_ok=True)

    env = os.environ.copy()
    env.pop("LLAMA_ARG_MODEL", None)
    env.pop("LLAMA_ARG_HOST", None)
    env.pop("LLAMA_ARG_PORT", None)
    if args.cudart:
        env["PATH"] = str(args.cudart) + os.pathsep + env.get("PATH", "")

    version_run = run_capture(args.server, ["--version"], args.server.parent, env)
    version = parse_version(version_run["stdout"] + "\n" + version_run["stderr"])
    version["exit_code"] = version_run["exit_code"]
    help_run = run_capture(args.server, ["--help"], args.server.parent, env)
    help_text = help_run["stdout"] + "\n" + help_run["stderr"]
    serve_help_text = None
    serve_run = None
    serve_root_text = None
    if args.serve_exe and args.serve_exe.is_file():
        serve_run = run_capture(args.serve_exe, ["serve", "--help"], args.serve_exe.parent, env)
        serve_help_text = serve_run["stdout"] + "\n" + serve_run["stderr"]
        serve_root = run_capture(args.serve_exe, ["--help"], args.serve_exe.parent, env)
        serve_root_text = serve_root["stdout"] + "\n" + serve_root["stderr"]

    baseline_text = args.baseline_help.read_text("utf-8", "replace") if args.baseline_help and args.baseline_help.is_file() else None
    table = flag_table(help_text, baseline_text)
    serve_line = None
    if serve_root_text:
        for line in clean(serve_root_text).splitlines():
            if re.match(r"^\s*serve\b", line):
                serve_line = line.strip()
                break
    table["serve"] = {
        "present": serve_line is not None,
        "line": serve_line,
        "domain": "subcommand",
    }
    serve_table = None
    if serve_help_text:
        serve_table = flag_table(serve_help_text, None)
        serve_table["serve"] = table["serve"]

    scenarios: list[dict[str, Any]] = []

    def production_exercise(port: int, run: ServerRun) -> list[dict[str, Any]]:
        checks: list[dict[str, Any]] = []
        endpoints = endpoint_probe(port)
        checks.append(
            check(
                "production.health",
                endpoints.get("/health", {}).get("status") == 200,
                "GET /health",
                response=endpoints.get("/health"),
            )
        )
        checks.append(
            check(
                "production.props",
                endpoints.get("/props", {}).get("status") == 200,
                "GET /props",
                response=endpoints.get("/props"),
            )
        )
        checks.append(
            check(
                "production.models",
                endpoints.get("/v1/models", {}).get("status") == 200
                and bool(endpoints.get("/v1/models", {}).get("models")),
                "GET /v1/models",
                response=endpoints.get("/v1/models"),
            )
        )
        checks.append(
            check(
                "production.no_webui",
                endpoints.get("/", {}).get("status", 200) != 200,
                "GET / with --no-webui is not served",
                response=endpoints.get("/"),
            )
        )
        params = endpoints.get("/props", {}).get("params_subset", {})
        checks.append(
            check(
                "production.reasoning_off",
                params.get("reasoning_format") == "none",
                "GET /props reports reasoning_format=none",
                params=params,
            )
        )
        log = run.stderr_tail(400)
        checks.append(
            check(
                "production.log_build",
                f"build {version.get('build')}" in log if version.get("parsed") else False,
                "startup log carries the reported build number",
                version=version,
            )
        )
        checks.append(
            check(
                "production.log_thinking_disabled",
                "thinking = 0" in log,
                "startup log reports thinking = 0",
            )
        )
        checks.append(
            check(
                "production.log_flash_auto",
                "flash_attn" in log,
                "startup log carries a flash_attn value",
                flash_line=next((line.strip() for line in log.splitlines() if "flash_attn" in line), None),
            )
        )

        baseline = {"temperature": 0.0, "top_k": 1, "top_p": 1.0, "min_p": 0.0}
        controls: list[dict[str, Any]] = []
        for key, values in (
            ("temperature", [0.0, 1.0, 2.0]),
            ("top_k", [1, 500, 65536]),
            ("top_p", [0.0, 0.5, 1.0]),
            ("min_p", [0.0, 0.5, 1.0]),
        ):
            for value in values:
                sampling = dict(baseline)
                sampling[key] = value
                result = sampled_completion(port, **sampling)
                result["control"] = key
                result["value"] = value
                controls.append(result)
                checks.append(
                    check(
                        f"production.sampling.{key}.{value}",
                        bool(result.get("ok")),
                        "POST /v1/chat/completions",
                        status=result.get("status"),
                        finish_reason=result.get("finish_reason"),
                        usage=result.get("usage"),
                    )
                )

        invalid = []
        for key, value in (("min_p", 1.5), ("top_k", -1), ("top_p", -0.1), ("temperature", 3.0)):
            result = sampled_completion(port, **{key: value})
            result["control"] = key
            result["value"] = value
            result["server_rejected"] = isinstance(result.get("status"), int) and result["status"] >= 400
            invalid.append(result)
            checks.append(
                check(
                    f"production.invalid.{key}",
                    not result.get("error"),
                    "invalid sampling did not crash or hang the server",
                    status=result.get("status"),
                    server_rejected=result["server_rejected"],
                    body=result.get("content") or result.get("error"),
                )
            )

        stream = streaming_probe(port)
        checks.append(
            check(
                "production.streaming",
                bool(stream.get("ok")) and bool(stream.get("saw_done")),
                "SSE stream emits delta chunks and [DONE]",
                response=stream,
            )
        )
        cancel = cancel_probe(port)
        checks.append(
            check(
                "production.cancel_and_followup",
                bool(cancel.get("ok")),
                "close a stream mid-response, then serve another request",
                response=cancel,
            )
        )

        run.notes.append(f"endpoints={json.dumps(endpoints)[:1000]}")
        scenario_extra = {
            "endpoints": endpoints,
            "controls": controls,
            "invalid_sampling": invalid,
            "streaming": stream,
            "cancel": cancel,
        }
        # Attach the detailed evidence to the scenario by returning it through a
        # private key the caller lifts out below.
        checks.append({"name": "__details__", "ok": True, "detail": "", "evidence": scenario_extra})
        return checks

    cpu_env = dict(env)
    scenarios.append(
        run_server_scenario(
            "production",
            args.server,
            production_args(args.model, "{PORT}"),
            work=args.work,
            env=cpu_env,
            exercise=production_exercise,
        )
    )

    def simple_exercise(expected_ctx: int | None = None) -> Callable[[int, ServerRun], list[dict[str, Any]]]:
        def exercise(port: int, run: ServerRun) -> list[dict[str, Any]]:
            checks: list[dict[str, Any]] = []
            ok, status, body = health(port)
            checks.append(check(f"{run.name}.health", ok, "GET /health", status=status, body=body))
            result = sampled_completion(port, temperature=0.0, top_k=1, top_p=1.0, min_p=0.0)
            checks.append(
                check(
                    f"{run.name}.chat",
                    bool(result.get("ok")),
                    "POST /v1/chat/completions",
                    status=result.get("status"),
                    usage=result.get("usage"),
                )
            )
            if expected_ctx is not None:
                props = http_request(port, "GET", "/props", timeout=10).json() or {}
                settings = props.get("default_generation_settings", {}) if isinstance(props, dict) else {}
                actual = settings.get("n_ctx") or props.get("n_ctx")
                log = run.stderr_tail(400)
                capped = "exceeds the training context" in log and "capping" in log
                ok = actual == expected_ctx or (isinstance(actual, int) and 0 < actual < expected_ctx and capped)
                checks.append(
                    check(
                        f"{run.name}.ctx_size",
                        ok,
                        f"/props reports n_ctx={actual}; requested {expected_ctx}"
                        + (" (backend capped to the model training context)" if capped else ""),
                        actual=actual,
                        requested=expected_ctx,
                        capped=capped,
                    )
                )
            return checks

        return exercise

    scenarios.append(
        run_server_scenario(
            "cpu-device-none",
            args.server,
            production_args(args.model, "{PORT}", device="none", gpu_layers="0", flash="off"),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(),
        )
    )
    scenarios.append(
        run_server_scenario(
            "ctx-small-512",
            args.server,
            production_args(args.model, "{PORT}", context=512),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(512),
        )
    )
    scenarios.append(
        run_server_scenario(
            "ctx-large-8192",
            args.server,
            production_args(args.model, "{PORT}", context=8192),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(8192),
        )
    )
    scenarios.append(
        run_server_scenario(
            "gpu-layers-0",
            args.server,
            production_args(args.model, "{PORT}", gpu_layers="0"),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(),
        )
    )
    scenarios.append(
        run_server_scenario(
            "gpu-layers-99",
            args.server,
            production_args(args.model, "{PORT}", gpu_layers="99"),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(),
        )
    )
    scenarios.append(
        run_server_scenario(
            "flash-on",
            args.server,
            production_args(args.model, "{PORT}", flash="on"),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(),
        )
    )
    scenarios.append(
        run_server_scenario(
            "flash-off",
            args.server,
            production_args(args.model, "{PORT}", flash="off"),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(),
        )
    )
    scenarios.append(
        run_server_scenario(
            "threads-batch",
            args.server,
            production_args(
                args.model,
                "{PORT}",
                extra=["--threads", "2", "--threads-batch", "2", "--batch-size", "256", "--ubatch-size", "128"],
            ),
            work=args.work,
            env=cpu_env,
            exercise=simple_exercise(),
        )
    )

    if args.serve_exe and args.serve_exe.is_file():
        scenarios.append(
            run_server_scenario(
                "unified-serve",
                args.serve_exe,
                ["serve", *production_args(args.model, "{PORT}")],
                work=args.work,
                env=cpu_env,
                exercise=simple_exercise(),
            )
        )

    cuda_result: dict[str, Any] = {"status": "not-configured"}
    if args.cuda_server and args.cuda_server.is_file():
        cuda_env = dict(env)
        cuda_list = run_capture(
            args.cuda_server,
            ["--list-devices"],
            args.cuda_server.parent,
            cuda_env,
            timeout=30,
        )
        cuda_text = cuda_list["stdout"] + "\n" + cuda_list["stderr"]
        device_match = re.search(r"^\s*(CUDA\d+)\s*:", clean(cuda_text), re.MULTILINE)
        cuda_device = device_match.group(1) if device_match else None
        cuda_result = {
            "status": "probe-failed",
            "device": cuda_device,
            "exit_code": cuda_list["exit_code"],
            "output": clean(cuda_text)[:2000],
        }
        if cuda_device:
            cuda_result["status"] = "testing"

            def cuda_exercise(port: int, run: ServerRun) -> list[dict[str, Any]]:
                checks: list[dict[str, Any]] = []
                ok, status, body = health(port)
                checks.append(check("cuda.health", ok, "GET /health", status=status, body=body))
                result = sampled_completion(port, temperature=0.0, top_k=1, top_p=1.0, min_p=0.0)
                checks.append(
                    check(
                        "cuda.chat",
                        bool(result.get("ok")),
                        "POST /v1/chat/completions on the CUDA backend",
                        status=result.get("status"),
                        usage=result.get("usage"),
                    )
                )
                log = run.stderr_tail(500)
                cuda_result["assigned_device"] = next(
                    (line.strip() for line in log.splitlines() if "assigned to device" in line), None
                )
                cuda_result["offload_line"] = next(
                    (line.strip() for line in log.splitlines() if "offloaded" in line), None
                )
                return checks

            cuda_scenario = run_server_scenario(
                "cuda-production",
                args.cuda_server,
                production_args(
                    args.model,
                    "{PORT}",
                    device=cuda_device,
                    gpu_layers="99",
                    flash="auto",
                ),
                work=args.work,
                env=cuda_env,
                exercise=cuda_exercise,
                startup_timeout=60,
            )
            scenarios.append(cuda_scenario)
            cuda_scenarios = [cuda_scenario]
            for flash in ("on", "off"):
                flash_scenario = run_server_scenario(
                    f"cuda-flash-{flash}",
                    args.cuda_server,
                    production_args(
                        args.model,
                        "{PORT}",
                        device=cuda_device,
                        gpu_layers="99",
                        flash=flash,
                    ),
                    work=args.work,
                    env=cuda_env,
                    exercise=simple_exercise(),
                    startup_timeout=60,
                )
                scenarios.append(flash_scenario)
                cuda_scenarios.append(flash_scenario)
            cuda_result["status"] = "passed" if all(item.get("ok") for item in cuda_scenarios) else "failed"
            cuda_result["scenario"] = cuda_scenario.get("name")
            cuda_result["flash_scenarios"] = {
                item["name"]: bool(item.get("ok")) for item in cuda_scenarios
            }
        else:
            cuda_result["status"] = "no-device"

    negatives: list[dict[str, Any]] = []
    missing_model = run_negative(
        "negative-missing-model",
        args.server,
        [
            "--model",
            str(args.work / "does-not-exist.gguf"),
            "--host",
            "127.0.0.1",
            "--port",
            str(free_port()),
            "--ctx-size",
            "512",
            "--parallel",
            "1",
            "--fit",
            "on",
            "--gpu-layers",
            "auto",
            "--flash-attn",
            "off",
            "--jinja",
            "--no-webui",
            "--log-verbosity",
            "4",
            "--log-colors",
            "off",
        ],
        work=args.work,
        env=cpu_env,
        timeout=20,
    )
    missing_ok = (
        missing_model["ended_within_timeout"]
        and missing_model["exit_code"] not in (0, None)
        and bool(missing_model["error_tail"])
    )
    missing_model["ok"] = missing_ok
    negatives.append(missing_model)

    taken = run_negative(
        "negative-taken-port",
        args.server,
        [
            "--model",
            str(args.model),
            "--host",
            "127.0.0.1",
            "--port",
            "{PORT}",
            "--ctx-size",
            "512",
            "--parallel",
            "1",
            "--fit",
            "on",
            "--gpu-layers",
            "auto",
            "--flash-attn",
            "off",
            "--jinja",
            "--reasoning",
            "off",
            "--reasoning-budget",
            "0",
            "--no-webui",
            "--log-verbosity",
            "4",
            "--no-log-prefix",
            "--no-log-timestamps",
            "--log-colors",
            "off",
        ],
        work=args.work,
        env=cpu_env,
        hold_port=True,
        timeout=25,
    )
    taken_ok = taken["ended_within_timeout"] and taken["exit_code"] not in (0, None) and bool(taken["error_tail"])
    taken["ok"] = taken_ok
    negatives.append(taken)

    cuda_on_cpu = run_negative(
        "negative-cuda-device-on-cpu",
        args.server,
        production_args(args.model, "{PORT}", device="CUDA0", gpu_layers="99"),
        work=args.work,
        env=cpu_env,
        timeout=25,
    )
    cuda_on_cpu_ok = cuda_on_cpu["ended_within_timeout"] and cuda_on_cpu["exit_code"] not in (0, None)
    cuda_on_cpu["ok"] = cuda_on_cpu_ok
    negatives.append(cuda_on_cpu)

    for item in negatives:
        scenarios.append(
            {
                "name": item["name"],
                "negative": True,
                "launched": False,
                "exit_code": item["exit_code"],
                "ok": item["ok"],
                "checks": [
                    check(
                        item["name"],
                        item["ok"],
                        "expected a non-zero exit with a usable error",
                        exit_code=item["exit_code"],
                        ended_within_timeout=item["ended_within_timeout"],
                        error_tail=item["error_tail"],
                    )
                ],
                "stdout_log": None,
                "stderr_log": None,
                "duration_s": item["duration_s"],
            }
        )

    required_rows = [row for row in table["rows"] if row["required"]]
    missing_required = [row["flag"] for row in required_rows if not row["present"]]
    code_change: list[dict[str, str]] = []
    if missing_required:
        code_change.append(
            {
                "component": "flag",
                "value": ", ".join(missing_required),
                "file": "crates/stet-engine/src/hardware.rs",
                "reason": "REQUIRED_FLAGS would refuse this backend",
            }
        )

    # Lift the detailed production evidence out of the check list.
    production = scenarios[0]
    details = next((c for c in production.get("checks", []) if c["name"] == "__details__"), None)
    production_details = details["evidence"] if details else {}
    if details:
        production["checks"] = [c for c in production["checks"] if c["name"] != "__details__"]
    production["details"] = production_details

    for scenario in scenarios:
        for item in scenario.get("checks", []):
            if not item["ok"] and item["name"] not in ("__details__",):
                code_change.append(
                    {
                        "component": "control",
                        "value": item["name"],
                        "file": "crates/stet-engine/src/lib.rs"
                        if item["name"].startswith("production.sampling")
                        or item["name"].startswith("production.")
                        else "crates/stet-desktop/src/downloads.rs",
                        "reason": item["detail"] or "check failed",
                    }
                )

    failed_checks = [
        {"scenario": scenario["name"], "check": item["name"], "detail": item["detail"], "evidence": item["evidence"]}
        for scenario in scenarios
        for item in scenario.get("checks", [])
        if not item["ok"]
    ]
    passed_checks = sum(
        1 for scenario in scenarios for item in scenario.get("checks", []) if item["ok"]
    )

    summary = {
        "scenarios": len(scenarios),
        "passed_checks": passed_checks,
        "failed_checks": len(failed_checks),
        "missing_required_flags": missing_required,
        "cuda": cuda_result,
        "verdict_hint": "PASS" if not failed_checks and not missing_required else "FAIL",
    }

    report = {
        "schema": "stet.backend.matrix.v1",
        "generated_at": utcnow(),
        "host": {
            "platform": sys.platform,
            "python": sys.version.split()[0],
            "machine": os.environ.get("PROCESSOR_IDENTIFIER"),
        },
        "server": str(args.server),
        "model": str(args.model),
        "version": version,
        "help": {
            "exit_code": help_run["exit_code"],
            "timed_out": help_run["timed_out"],
            "bytes": len(help_text),
        },
        "serve_help": {
            "exit_code": serve_run["exit_code"] if serve_run else None,
            "timed_out": serve_run["timed_out"] if serve_run else None,
            "bytes": len(serve_help_text) if serve_help_text else None,
            "flags": serve_table,
        }
        if serve_run
        else None,
        "flags": table,
        "scenarios": scenarios,
        "negatives": negatives,
        "summary": summary,
        "code_change_required": code_change,
        "failed_checks": failed_checks,
    }

    args.out.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    (args.work / "help.txt").write_text(clean(help_text), encoding="utf-8")
    (args.work / "version.txt").write_text(clean(version.get("raw", "")), encoding="utf-8")
    if serve_help_text:
        (args.work / "serve-help.txt").write_text(clean(serve_help_text), encoding="utf-8")

    print(f"server: {version.get('raw', '').splitlines()[0] if version.get('raw') else 'unknown'}")
    print(f"flags: {len(table['rows'])} checked, missing required: {missing_required or 'none'}")
    for scenario in scenarios:
        state = "PASS" if scenario.get("ok") else "FAIL"
        print(f"  {state:4} {scenario['name']}")
    print(f"checks: {passed_checks} passed, {len(failed_checks)} failed")
    print(f"cuda: {cuda_result.get('status')}")
    print(f"verdict: {summary['verdict_hint']}")
    if failed_checks:
        for item in failed_checks[:10]:
            print(f"  FAILED {item['check']}: {item['detail']}")
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
