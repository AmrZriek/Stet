#!/usr/bin/env python3
"""Emit a deterministic dependency inventory and third-party notices bundle.

Development tooling only. This script reads cargo metadata and package license
files; it never downloads, resolves, installs or builds anything. It is not a
legal compatibility review and does not claim that the resolved graph is exactly
the set of code linked into a binary.

Exit codes:
  0  inventory complete
  1  invalid input, malformed metadata, cargo failure, or output/write failure
  2  inventory written but explicit license-text blockers remain
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import tomllib
from pathlib import Path, PureWindowsPath
from typing import Any
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit

SCHEMA = "stet-v2-dependency-inventory-1"
SUPPLEMENT_SCHEMA = "stet-v2-license-supplements-1"
SUPPLEMENT_DEFAULT_PATH = Path("tools/packaging/license-supplements/manifest.json")
CANONICAL_MPL_URL = "https://www.mozilla.org/media/MPL/2.0/index.txt"
CANONICAL_MPL_SHA256 = (
    "3f3d9e0024b1921b067d6f7f88deb4a60cbe7a78e76c64e3f1d7fc3b779b9d04"
)
CANONICAL_MPL_BYTES = 16726
MPL_AUTHOR_REFERENCE_URL = "https://mozilla.org/MPL/2.0/"
DEFAULT_TARGET = "x86_64-pc-windows-msvc"
MAX_LICENSE_BYTES = 2 * 1024 * 1024
FIRST_PARTY_REASON = (
    "workspace member (first-party); excluded from the third-party notices bundle; "
    "its declared license is recorded separately"
)
FILE_ATTRIBUTE_REPARSE_POINT = 0x0400
LICENSE_PREFIXES = ("LICENSE", "LICENCE", "COPYING", "NOTICE")


class Fatal(Exception):
    """Input or environment failure: exit 1 without an inventory."""


class Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        self.print_usage(sys.stderr)
        raise Fatal(message)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def is_link_or_reparse(metadata: os.stat_result) -> bool:
    if stat.S_ISLNK(metadata.st_mode):
        return True
    attributes = getattr(metadata, "st_file_attributes", 0)
    return bool(attributes & FILE_ATTRIBUTE_REPARSE_POINT)


def safe_os_detail(error: OSError) -> str:
    # Do not include filenames or absolute paths in public artifacts.
    return error.strerror or error.__class__.__name__


def load_metadata_bytes(args: argparse.Namespace, workspace_root: Path) -> bytes:
    if args.metadata_json:
        try:
            return Path(args.metadata_json).read_bytes()
        except OSError as error:
            raise Fatal(f"cannot read metadata JSON: {safe_os_detail(error)}") from error

    cargo = args.cargo
    command = [
        cargo,
        "metadata",
        "--offline",
        "--locked",
        "--format-version",
        "1",
        "--filter-platform",
        args.target,
    ]
    try:
        completed = subprocess.run(
            command,
            cwd=str(workspace_root),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
        )
    except FileNotFoundError as error:
        raise Fatal(f"cargo executable not found: {cargo}") from error
    except OSError as error:
        raise Fatal(f"cannot run cargo metadata: {safe_os_detail(error)}") from error
    if completed.returncode != 0:
        # Cargo diagnostics can contain credential-bearing registry URLs.
        raise Fatal(f"cargo metadata failed with exit code {completed.returncode}")
    try:
        completed.stdout.decode("utf-8")
    except UnicodeDecodeError as error:
        raise Fatal("cargo metadata output is not valid UTF-8") from error
    return completed.stdout


def require_string(value: Any, field: str) -> str:
    if not isinstance(value, str) or not value:
        raise Fatal(f"metadata field {field} must be a non-empty string")
    return value


def validate_metadata(metadata: Any) -> dict[str, Any]:
    if not isinstance(metadata, dict):
        raise Fatal("metadata root must be a JSON object")
    if metadata.get("version") != 1:
        raise Fatal("unsupported cargo metadata format version (expected 1)")
    packages_raw = metadata.get("packages")
    members_raw = metadata.get("workspace_members")
    resolve_raw = metadata.get("resolve")
    if not isinstance(packages_raw, list):
        raise Fatal("metadata packages must be a list")
    if not isinstance(members_raw, list) or not members_raw:
        raise Fatal("metadata workspace_members must be a non-empty list")
    if not isinstance(resolve_raw, dict):
        raise Fatal("metadata resolve must be an object")
    nodes_raw = resolve_raw.get("nodes")
    if not isinstance(nodes_raw, list):
        raise Fatal("metadata resolve.nodes must be a list")

    packages: dict[str, dict[str, Any]] = {}
    for package in packages_raw:
        if not isinstance(package, dict):
            raise Fatal("each metadata package must be an object")
        package_id = require_string(package.get("id"), "packages[].id")
        require_string(package.get("name"), "packages[].name")
        require_string(package.get("version"), "packages[].version")
        require_string(package.get("manifest_path"), "packages[].manifest_path")
        if package_id in packages:
            raise Fatal(f"duplicate package id in metadata: {package_id}")
        source = package.get("source")
        if source is not None and not isinstance(source, str):
            raise Fatal(f"package {package_id} source must be a string or null")
        license_value = package.get("license")
        if license_value is not None and not isinstance(license_value, str):
            raise Fatal(f"package {package_id} license must be a string or null")
        license_file = package.get("license_file")
        if license_file is not None and not isinstance(license_file, str):
            raise Fatal(f"package {package_id} license_file must be a string or null")
        features = package.get("features")
        if features is not None and not isinstance(features, dict):
            raise Fatal(f"package {package_id} features must be an object or null")
        packages[package_id] = package

    members: list[str] = []
    for member in members_raw:
        member_id = require_string(member, "workspace_members[]")
        if member_id not in packages:
            raise Fatal(f"workspace member is missing from packages: {member_id}")
        if member_id in members:
            raise Fatal(f"duplicate workspace member: {member_id}")
        members.append(member_id)

    nodes: dict[str, dict[str, Any]] = {}
    for node in nodes_raw:
        if not isinstance(node, dict):
            raise Fatal("each resolve node must be an object")
        node_id = require_string(node.get("id"), "resolve.nodes[].id")
        if node_id not in packages:
            raise Fatal(f"resolve node is missing from packages: {node_id}")
        if node_id in nodes:
            raise Fatal(f"duplicate resolve node: {node_id}")
        deps_raw = node.get("deps")
        if not isinstance(deps_raw, list):
            raise Fatal(f"resolve node {node_id} deps must be a list")
        deps: list[dict[str, Any]] = []
        for dependency in deps_raw:
            if not isinstance(dependency, dict):
                raise Fatal(f"resolve node {node_id} dependency must be an object")
            package_id = require_string(
                dependency.get("pkg"), "resolve.nodes[].deps[].pkg"
            )
            if package_id not in packages:
                raise Fatal(
                    f"resolve dependency is missing from packages: {package_id}"
                )
            dep_kinds_raw = dependency.get("dep_kinds")
            if not isinstance(dep_kinds_raw, list) or not dep_kinds_raw:
                raise Fatal(
                    f"resolve node {node_id} dependency kinds must be a non-empty list"
                )
            dep_kinds: list[dict[str, Any]] = []
            for dep_kind in dep_kinds_raw:
                if not isinstance(dep_kind, dict):
                    raise Fatal("dependency kind must be an object")
                kind = dep_kind.get("kind")
                if kind not in (None, "normal", "dev", "build"):
                    raise Fatal(f"unsupported dependency kind: {kind!r}")
                target = dep_kind.get("target")
                if target is not None and not isinstance(target, str):
                    raise Fatal("dependency kind target must be a string or null")
                dep_kinds.append({"kind": kind, "target": target})
            deps.append({"pkg": package_id, "dep_kinds": dep_kinds})
        enabled_features = node.get("features", [])
        if not isinstance(enabled_features, list) or not all(
            isinstance(feature, str) for feature in enabled_features
        ):
            raise Fatal(f"resolve node {node_id} features must be a string list")
        nodes[node_id] = {
            "deps": deps,
            "features": sorted(set(enabled_features)),
        }

    workspace_root = metadata.get("workspace_root")
    if workspace_root is not None and not isinstance(workspace_root, str):
        raise Fatal("metadata workspace_root must be a string or null")

    return {
        "packages": packages,
        "members": members,
        "nodes": nodes,
        "workspace_root": workspace_root,
    }


def reachable_packages(
    members: list[str], nodes: dict[str, dict[str, Any]]
) -> set[str]:
    reachable: set[str] = set()
    pending = list(members)
    while pending:
        package_id = pending.pop()
        if package_id in reachable:
            continue
        reachable.add(package_id)
        node = nodes.get(package_id)
        if node is None:
            raise Fatal(f"resolve node is missing for reachable package: {package_id}")
        for dependency in node["deps"]:
            kinds = {entry["kind"] for entry in dependency["dep_kinds"]}
            if kinds & {None, "normal", "build"}:
                pending.append(dependency["pkg"])
    return reachable


def public_keys(
    packages: dict[str, dict[str, Any]], package_ids: set[str]
) -> dict[str, str]:
    ordered = sorted(
        package_ids,
        key=lambda package_id: (
            packages[package_id]["name"],
            packages[package_id]["version"],
            package_id,
        ),
    )
    counts: dict[tuple[str, str], int] = {}
    keys: dict[str, str] = {}
    for package_id in ordered:
        package = packages[package_id]
        base = f'{package["name"]}@{package["version"]}'
        counts[base] = counts.get(base, 0) + 1
        suffix = "" if counts[base] == 1 else f"#{counts[base]}"
        keys[package_id] = base + suffix
    return keys


def classify_source(source: Any) -> tuple[str, str | None]:
    if not isinstance(source, str) or not source:
        return "path", None
    if source.startswith("registry+"):
        return "registry", public_source_url(source, "registry+")
    if source.startswith("git+file:"):
        # A local git URL can contain a private absolute path.
        return "local-git", None
    if source.startswith("git+"):
        return "git", public_source_url(source, "git+")
    return "other", None


def public_source_url(source: str, prefix: str) -> str | None:
    """Keep public repository identity, excluding authentication/query secrets."""
    try:
        parsed = urlsplit(source[len(prefix):])
        if parsed.scheme not in ("https", "http", "ssh", "git") or not parsed.hostname:
            return None
        authority = parsed.netloc.rsplit("@", 1)[-1]
        revision = re.compile(r"[0-9a-fA-F]{7,64}")
        query = urlencode([(key, value) for key, value in parse_qsl(parsed.query)
                           if key == "rev" and revision.fullmatch(value)])
        fragment = parsed.fragment if revision.fullmatch(parsed.fragment) else ""
        return prefix + urlunsplit((parsed.scheme, authority, parsed.path, query, fragment))
    except ValueError:
        return None


def is_reserved_windows_name(name: str) -> bool:
    stem = name.split(".", 1)[0].rstrip(" ").upper()
    if stem in {
        "CON",
        "PRN",
        "AUX",
        "NUL",
        "CONIN$",
        "CONOUT$",
        "CLOCK$",
    }:
        return True
    return (
        len(stem) == 4
        and stem[:3] in ("COM", "LPT")
        and stem[3] in "123456789"
    )


def declared_relative_path(value: str) -> PureWindowsPath | None:
    path = PureWindowsPath(value)
    if path.is_absolute() or path.drive:
        return None
    parts = path.parts
    if any(part in ("", ".", "..") for part in parts):
        return None
    if any(
        part.endswith((".", " "))
        or ":" in part
        or any(character in part for character in '<>"|?*')
        or any(ord(character) < 32 for character in part)
        or is_reserved_windows_name(part)
        for part in parts
    ):
        return None
    return path


def safe_license_path(
    package_root: Path, relative: PureWindowsPath
) -> tuple[Path | None, str | None]:
    current = package_root
    parts = relative.parts
    for index, part in enumerate(parts):
        current = current / part
        try:
            metadata = os.stat(current, follow_symlinks=False)
        except FileNotFoundError:
            return None, "declared license file is missing"
        except OSError as error:
            return None, f"declared license path is unreadable: {safe_os_detail(error)}"
        if is_link_or_reparse(metadata):
            return None, "declared license path is a link or reparse point"
        if index < len(parts) - 1:
            if not stat.S_ISDIR(metadata.st_mode):
                return None, "declared license path component is not a directory"
        elif not stat.S_ISREG(metadata.st_mode):
            return None, "declared license path is not a regular file"

    try:
        root_real = os.path.normcase(os.path.realpath(package_root))
        target_real = os.path.normcase(os.path.realpath(current))
        if os.path.commonpath([root_real, target_real]) != root_real:
            return None, "declared license path escapes the package root"
    except (OSError, ValueError):
        return None, "declared license path cannot be contained"
    return current, None


def require_hex(value: Any, length: int, field: str) -> str:
    if not isinstance(value, str) or not re.fullmatch(
        f"[0-9a-f]{{{length}}}", value
    ):
        raise Fatal(f"{field} must be {length} lowercase hexadecimal characters")
    return value


def validate_registry_source(value: Any) -> str:
    if not isinstance(value, str) or not value.startswith("registry+"):
        raise Fatal("supplement registry_source must start with registry+")
    try:
        parsed = urlsplit(value[len("registry+"):])
        port = parsed.port
    except ValueError as error:
        raise Fatal("supplement registry_source is malformed") from error
    if (
        parsed.scheme != "https"
        or not parsed.hostname
        or parsed.username is not None
        or parsed.password is not None
        or port is not None
        or parsed.query
        or parsed.fragment
    ):
        raise Fatal(
            "supplement registry_source must be a public HTTPS source without credentials"
        )
    return value


def validate_repository(value: Any) -> tuple[str, str]:
    if not isinstance(value, str):
        raise Fatal("supplement repository must be a string")
    try:
        parsed = urlsplit(value)
        port = parsed.port
    except ValueError as error:
        raise Fatal("supplement repository is malformed") from error
    if (
        parsed.scheme != "https"
        or parsed.hostname != "github.com"
        or parsed.username is not None
        or parsed.password is not None
        or port is not None
        or parsed.query
        or parsed.fragment
    ):
        raise Fatal("supplement repository must be an https://github.com owner/repo URL")
    parts = [part for part in parsed.path.split("/") if part]
    if len(parts) != 2:
        raise Fatal("supplement repository must name exactly one owner and repo")
    return parts[0], parts[1]


def validate_raw_url(
    value: Any, owner: str, repo: str, commit: str, upstream_path: str
) -> str:
    if not isinstance(value, str):
        raise Fatal("supplement upstream URL must be a string")
    try:
        parsed = urlsplit(value)
        port = parsed.port
    except ValueError as error:
        raise Fatal("supplement upstream URL is malformed") from error
    if (
        parsed.scheme != "https"
        or parsed.hostname != "raw.githubusercontent.com"
        or parsed.username is not None
        or parsed.password is not None
        or port is not None
        or parsed.query
        or parsed.fragment
    ):
        raise Fatal(
            "supplement upstream URL must be a public raw.githubusercontent.com URL"
        )
    parts = [part for part in parsed.path.split("/") if part]
    if len(parts) < 4:
        raise Fatal("supplement upstream URL must contain owner/repo/commit/path")
    if parts[0].lower() != owner.lower() or parts[1].lower() != repo.lower():
        raise Fatal("supplement upstream URL does not match its repository")
    if parts[2] != commit:
        raise Fatal("supplement upstream URL is not pinned to its declared commit")
    if "/".join(parts[3:]) != upstream_path:
        raise Fatal("supplement upstream URL path does not match upstream_path")
    return value


def load_supplement_catalog(path: Path) -> dict[str, Any]:
    try:
        metadata = os.stat(path, follow_symlinks=False)
    except OSError as error:
        raise Fatal(
            f"cannot read supplement manifest: {safe_os_detail(error)}"
        ) from error
    if is_link_or_reparse(metadata) or not stat.S_ISREG(metadata.st_mode):
        raise Fatal("supplement manifest must be an ordinary file")
    if metadata.st_size > MAX_LICENSE_BYTES:
        raise Fatal("supplement manifest is too large")
    try:
        raw = path.read_bytes()
    except OSError as error:
        raise Fatal(
            f"cannot read supplement manifest: {safe_os_detail(error)}"
        ) from error
    if len(raw) > MAX_LICENSE_BYTES:
        raise Fatal("supplement manifest is too large")
    try:
        document = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise Fatal("supplement manifest is not valid UTF-8 JSON") from error
    if not isinstance(document, dict) or document.get("schema") != SUPPLEMENT_SCHEMA:
        raise Fatal(f"supplement manifest schema must be {SUPPLEMENT_SCHEMA}")
    packages_raw = document.get("packages")
    if not isinstance(packages_raw, list):
        raise Fatal("supplement manifest packages must be a list")

    root = path.parent
    try:
        root_metadata = os.stat(root, follow_symlinks=False)
    except OSError as error:
        raise Fatal(
            f"cannot inspect supplement catalog root: {safe_os_detail(error)}"
        ) from error
    if is_link_or_reparse(root_metadata) or not stat.S_ISDIR(root_metadata.st_mode):
        raise Fatal("supplement catalog root must be an ordinary directory")

    by_name: dict[str, list[dict[str, Any]]] = {}
    by_key: dict[tuple[str, str, str, str], dict[str, Any]] = {}
    file_specs: dict[str, set[tuple[str, int]]] = {}
    for package in packages_raw:
        if not isinstance(package, dict):
            raise Fatal("each supplement package must be an object")
        name = require_string(package.get("name"), "supplement packages[].name")
        version = require_string(
            package.get("version"), "supplement packages[].version"
        )
        registry_source = validate_registry_source(
            package.get("registry_source")
        )
        checksum = require_hex(
            package.get("checksum"), 64, "supplement packages[].checksum"
        )
        repository = require_string(
            package.get("repository"), "supplement packages[].repository"
        )
        owner, repo = validate_repository(repository)
        commit = require_hex(
            package.get("commit"), 40, "supplement packages[].commit"
        )
        crate_path_value = package.get("crate_path", "")
        if not isinstance(crate_path_value, str):
            raise Fatal("supplement packages[].crate_path must be a string")
        if crate_path_value:
            crate_path_relative = declared_relative_path(crate_path_value)
            if crate_path_relative is None:
                raise Fatal("supplement crate_path must be a safe relative path")
            crate_path = crate_path_relative.as_posix()
        else:
            crate_path = ""
        spdx = require_string(package.get("spdx"), "supplement packages[].spdx")
        license_source_kind = package.get(
            "license_source_kind", "pinned-upstream-file"
        )
        if license_source_kind not in (
            "pinned-upstream-file",
            "author-referenced-canonical-license",
        ):
            raise Fatal("supplement license_source_kind is not supported")

        refs: list[dict[str, Any]] = []
        if license_source_kind == "pinned-upstream-file":
            files_raw = package.get("files")
            if not isinstance(files_raw, list) or not files_raw:
                raise Fatal("supplement packages[].files must be a non-empty list")
            seen_paths: set[str] = set()
            seen_upstream: set[str] = set()
            for reference in files_raw:
                if not isinstance(reference, dict):
                    raise Fatal("each supplement file reference must be an object")
                local_value = require_string(
                    reference.get("path"), "supplement files[].path"
                )
                local_relative = declared_relative_path(local_value)
                if local_relative is None:
                    raise Fatal("supplement file path must be a safe relative path")
                local_path = local_relative.as_posix()
                upstream_value = require_string(
                    reference.get("upstream_path"), "supplement files[].upstream_path"
                )
                upstream_relative = declared_relative_path(upstream_value)
                if upstream_relative is None:
                    raise Fatal(
                        "supplement upstream_path must be a safe relative path"
                    )
                upstream_path = upstream_relative.as_posix()
                digest = require_hex(
                    reference.get("sha256"), 64, "supplement files[].sha256"
                )
                size = reference.get("bytes")
                if not isinstance(size, int) or isinstance(size, bool) or size < 0:
                    raise Fatal(
                        "supplement files[].bytes must be a non-negative integer"
                    )
                if size > MAX_LICENSE_BYTES:
                    raise Fatal("supplement file exceeds the 2 MiB limit")
                url = validate_raw_url(
                    reference.get("url"), owner, repo, commit, upstream_path
                )
                if local_path in seen_paths or upstream_path in seen_upstream:
                    raise Fatal("duplicate supplement file reference in one package")
                seen_paths.add(local_path)
                seen_upstream.add(upstream_path)
                file_specs.setdefault(local_path, set()).add((digest, size))
                refs.append(
                    {
                        "path": local_path,
                        "upstream_path": upstream_path,
                        "sha256": digest,
                        "bytes": size,
                        "url": url,
                        "role": "pinned-upstream-file",
                    }
                )
        else:
            # Explicitly typed, not a generic canonical-license fallback: the
            # pinned author source must reference the MPL 2.0 steward URL and
            # the canonical text identity is fixed.
            if spdx != "MPL-2.0":
                raise Fatal(
                    "author-referenced-canonical-license requires SPDX MPL-2.0"
                )
            author = package.get("author_source")
            if not isinstance(author, dict):
                raise Fatal("supplement author_source must be an object")
            author_repository = require_string(
                author.get("repository"), "supplement author_source.repository"
            )
            if author_repository != repository:
                raise Fatal("supplement author_source repository does not match")
            author_commit = require_hex(
                author.get("commit"), 40, "supplement author_source.commit"
            )
            if author_commit != commit:
                raise Fatal("supplement author_source commit does not match")
            author_path_value = require_string(
                author.get("path"), "supplement author_source.path"
            )
            author_relative = declared_relative_path(author_path_value)
            if author_relative is None:
                raise Fatal("supplement author_source.path must be relative")
            author_path = author_relative.as_posix()
            author_url = validate_raw_url(
                author.get("url"), owner, repo, commit, author_path
            )
            author_sha256 = require_hex(
                author.get("sha256"), 64, "supplement author_source.sha256"
            )
            if package.get("author_reference_url") != MPL_AUTHOR_REFERENCE_URL:
                raise Fatal(
                    "supplement author_reference_url must be "
                    f"{MPL_AUTHOR_REFERENCE_URL}"
                )
            header = package.get("author_license_header")
            if not isinstance(header, dict):
                raise Fatal("supplement author_license_header must be an object")
            header_path_value = require_string(
                header.get("path"), "supplement author_license_header.path"
            )
            header_relative = declared_relative_path(header_path_value)
            if header_relative is None:
                raise Fatal("supplement author_license_header.path must be relative")
            header_path = header_relative.as_posix()
            header_sha256 = require_hex(
                header.get("sha256"), 64, "supplement author_license_header.sha256"
            )
            header_bytes = header.get("bytes")
            if (
                not isinstance(header_bytes, int)
                or isinstance(header_bytes, bool)
                or header_bytes < 0
                or header_bytes > MAX_LICENSE_BYTES
            ):
                raise Fatal("supplement author_license_header.bytes is invalid")
            canonical = package.get("canonical_license")
            if not isinstance(canonical, dict):
                raise Fatal("supplement canonical_license must be an object")
            canonical_path_value = require_string(
                canonical.get("path"), "supplement canonical_license.path"
            )
            canonical_relative = declared_relative_path(canonical_path_value)
            if canonical_relative is None:
                raise Fatal("supplement canonical_license.path must be relative")
            canonical_path = canonical_relative.as_posix()
            if canonical.get("url") != CANONICAL_MPL_URL:
                raise Fatal("supplement canonical_license.url is not the approved MPL URL")
            if canonical.get("sha256") != CANONICAL_MPL_SHA256:
                raise Fatal("supplement canonical_license.sha256 is not approved")
            if canonical.get("bytes") != CANONICAL_MPL_BYTES:
                raise Fatal("supplement canonical_license.bytes is not approved")
            file_specs.setdefault(header_path, set()).add(
                (header_sha256, header_bytes)
            )
            file_specs.setdefault(canonical_path, set()).add(
                (CANONICAL_MPL_SHA256, CANONICAL_MPL_BYTES)
            )
            refs = [
                {
                    "path": header_path,
                    "upstream_path": author_path,
                    "sha256": header_sha256,
                    "bytes": header_bytes,
                    "url": author_url,
                    "role": "author-license-header",
                    "author_source_sha256": author_sha256,
                },
                {
                    "path": canonical_path,
                    "upstream_path": None,
                    "sha256": CANONICAL_MPL_SHA256,
                    "bytes": CANONICAL_MPL_BYTES,
                    "url": CANONICAL_MPL_URL,
                    "role": "canonical-license-text",
                },
            ]

        key = (name, version, registry_source, checksum)
        if key in by_key:
            raise Fatal(f"duplicate supplement binding for {name}@{version}")
        entry = {
            "name": name,
            "version": version,
            "registry_source": registry_source,
            "checksum": checksum,
            "repository": repository,
            "commit": commit,
            "crate_path": crate_path,
            "spdx": spdx,
            "license_source_kind": license_source_kind,
            "files": sorted(refs, key=lambda ref: ref["path"]),
        }
        if license_source_kind == "author-referenced-canonical-license":
            entry["author_source"] = {
                "repository": author_repository,
                "commit": author_commit,
                "path": author_path,
                "url": author_url,
                "sha256": author_sha256,
            }
            entry["author_reference_url"] = MPL_AUTHOR_REFERENCE_URL
            entry["author_license_header"] = {
                "path": header_path,
                "sha256": header_sha256,
                "bytes": header_bytes,
            }
            entry["canonical_license"] = {
                "path": canonical_path,
                "url": CANONICAL_MPL_URL,
                "sha256": CANONICAL_MPL_SHA256,
                "bytes": CANONICAL_MPL_BYTES,
            }
        by_key[key] = entry
        by_name.setdefault(name, []).append(entry)

    for local_path, specs in file_specs.items():
        if len(specs) != 1:
            raise Fatal(
                f"supplement file {local_path} has conflicting hashes or lengths"
            )

    files: dict[str, dict[str, Any]] = {}
    for local_path in sorted(file_specs):
        target, problem = safe_license_path(
            root, PureWindowsPath(local_path)
        )
        if problem:
            raise Fatal(f"supplement file {local_path}: {problem}")
        assert target is not None
        try:
            metadata = os.stat(target, follow_symlinks=False)
        except OSError as error:
            raise Fatal(
                f"supplement file {local_path}: {safe_os_detail(error)}"
            ) from error
        if metadata.st_size > MAX_LICENSE_BYTES:
            raise Fatal(f"supplement file {local_path} exceeds the 2 MiB limit")
        try:
            data = target.read_bytes()
        except OSError as error:
            raise Fatal(
                f"supplement file {local_path}: {safe_os_detail(error)}"
            ) from error
        if len(data) > MAX_LICENSE_BYTES:
            raise Fatal(f"supplement file {local_path} exceeds the 2 MiB limit")
        try:
            data.decode("utf-8")
            utf8 = True
        except UnicodeDecodeError:
            utf8 = False
        files[local_path] = {
            "bytes": data,
            "sha256": sha256_bytes(data),
            "utf8": utf8,
            "empty": not data,
        }

    for entries in by_name.values():
        entries.sort(key=lambda item: (item["version"], item["checksum"]))
    return {
        "manifest_sha256": sha256_bytes(raw),
        "by_name": by_name,
        "by_key": by_key,
        "files": files,
    }


def read_lock_packages(
    workspace_root: Path,
) -> dict[tuple[str, str], list[dict[str, Any]]]:
    lock_path = workspace_root / "Cargo.lock"
    try:
        raw = lock_path.read_bytes()
    except OSError as error:
        raise Fatal(
            f"supplement catalog requires a readable Cargo.lock: {safe_os_detail(error)}"
        ) from error
    try:
        document = tomllib.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise Fatal("supplement catalog requires a valid Cargo.lock") from error
    packages_raw = document.get("package")
    if not isinstance(packages_raw, list):
        raise Fatal("Cargo.lock package entries are missing")
    by_name_version: dict[tuple[str, str], list[dict[str, Any]]] = {}
    seen: set[tuple[str, str, str | None]] = set()
    for package in packages_raw:
        if not isinstance(package, dict):
            raise Fatal("Cargo.lock package entry is malformed")
        name = require_string(package.get("name"), "Cargo.lock package name")
        version = require_string(
            package.get("version"), "Cargo.lock package version"
        )
        source = package.get("source")
        if source is not None and not isinstance(source, str):
            raise Fatal("Cargo.lock package source is malformed")
        checksum = package.get("checksum")
        if checksum is not None and not isinstance(checksum, str):
            raise Fatal("Cargo.lock package checksum is malformed")
        key = (name, version, source)
        if key in seen:
            raise Fatal(f"duplicate Cargo.lock package entry for {name}@{version}")
        seen.add(key)
        by_name_version.setdefault((name, version), []).append(
            {"source": source, "checksum": checksum}
        )
    for entries in by_name_version.values():
        entries.sort(
            key=lambda item: (item["source"] or "", item["checksum"] or "")
        )
    return by_name_version


def apply_supplement(
    package_key: str,
    name: str,
    version: str,
    declared_license: str | None,
    resolved_source: str | None,
    lock_entries: list[dict[str, Any]],
    catalog: dict[str, Any],
    blockers: list[dict[str, Any]],
) -> tuple[list[dict[str, Any]], list[tuple[str, bytes]], dict[str, Any]] | None:
    candidates = catalog["by_name"].get(name, [])
    if not candidates:
        return None
    if not isinstance(resolved_source, str) or not resolved_source:
        blockers.append(
            {
                "kind": "supplement_binding_mismatch",
                "package": package_key,
                "detail": "resolved package has no exact registry source to bind",
            }
        )
        return None
    checksum_for_source = next(
        (
            lock_entry["checksum"]
            for lock_entry in lock_entries
            if lock_entry["source"] == resolved_source
        ),
        None,
    )
    if checksum_for_source is None:
        blockers.append(
            {
                "kind": "supplement_binding_mismatch",
                "package": package_key,
                "detail": "no Cargo.lock entry matches the resolved package source",
            }
        )
        return None
    exact = [
        candidate
        for candidate in candidates
        if candidate["version"] == version
        and candidate["registry_source"] == resolved_source
        and candidate["checksum"] == checksum_for_source
    ]
    if len(exact) != 1:
        blockers.append(
            {
                "kind": "supplement_binding_mismatch",
                "package": package_key,
                "detail": (
                    "catalog does not exactly bind the resolved registry source and "
                    "Cargo.lock checksum; no supplement was used"
                ),
            }
        )
        return None
    entry = exact[0]
    if declared_license is None or entry["spdx"] != declared_license:
        blockers.append(
            {
                "kind": "supplement_spdx_mismatch",
                "package": package_key,
                "detail": (
                    "catalog SPDX does not equal the resolved package declaration; "
                    "no supplement was used"
                ),
            }
        )
        return None
    texts: list[dict[str, Any]] = []
    raw_texts: list[tuple[str, bytes]] = []
    invalid = False
    for reference in entry["files"]:
        actual = catalog["files"].get(reference["path"])
        if (
            actual is None
            or actual["sha256"] != reference["sha256"]
            or len(actual["bytes"]) != reference["bytes"]
            or not actual["utf8"]
            or actual["empty"]
        ):
            actual_digest = actual["sha256"] if actual else "missing"
            actual_bytes = len(actual["bytes"]) if actual else 0
            blockers.append(
                {
                    "kind": "supplement_file_integrity",
                    "package": package_key,
                    "detail": (
                        f"{reference['path']}: expected sha256={reference['sha256']} "
                        f"bytes={reference['bytes']}, actual sha256={actual_digest} "
                        f"bytes={actual_bytes}"
                    ),
                }
            )
            invalid = True
            continue
        role = reference.get("role", "pinned-upstream-file")
        text: dict[str, Any] = {
            "filename": reference["path"] if role != "pinned-upstream-file" else reference["upstream_path"],
            "sha256": reference["sha256"],
            "bytes": reference["bytes"],
            "utf8": True,
            "source": "reviewed-upstream-supplement",
            "provenance_kind": role,
            "supplement_path": reference["path"],
            "repository": entry["repository"],
        }
        if role == "author-license-header":
            text.update(
                {
                    "upstream_path": reference["upstream_path"],
                    "upstream_url": reference["url"],
                    "commit": entry["commit"],
                    "author_source_sha256": reference["author_source_sha256"],
                    "author_reference_url": entry["author_reference_url"],
                }
            )
        elif role == "canonical-license-text":
            text.update(
                {
                    "canonical_url": reference["url"],
                    "upstream_url": reference["url"],
                    "canonical_sha256": reference["sha256"],
                    "author_source_url": entry["author_source"]["url"],
                    "author_source_commit": entry["author_source"]["commit"],
                    "author_source_path": entry["author_source"]["path"],
                    "author_source_sha256": entry["author_source"]["sha256"],
                    "author_reference_url": entry["author_reference_url"],
                }
            )
        else:
            text.update(
                {
                    "upstream_path": reference["upstream_path"],
                    "upstream_url": reference["url"],
                    "commit": entry["commit"],
                }
            )
        texts.append(text)
        raw_texts.append((text["filename"], actual["bytes"]))
    if invalid:
        return None
    provenance = {
        "origin": "reviewed-upstream-supplement",
        "license_source_kind": entry["license_source_kind"],
        "catalog_manifest_sha256": catalog["manifest_sha256"],
        "repository": entry["repository"],
        "commit": entry["commit"],
        "crate_path": entry["crate_path"],
        "spdx": entry["spdx"],
        "files": [
            {
                "path": reference["path"],
                "upstream_path": reference["upstream_path"],
                "url": reference["url"],
                "role": reference.get("role", "pinned-upstream-file"),
                "sha256": reference["sha256"],
                "bytes": reference["bytes"],
            }
            for reference in entry["files"]
        ],
    }
    if entry["license_source_kind"] == "author-referenced-canonical-license":
        provenance["author_source"] = entry["author_source"]
        provenance["author_reference_url"] = entry["author_reference_url"]
        provenance["author_license_header"] = entry["author_license_header"]
        provenance["canonical_license"] = entry["canonical_license"]
    return texts, raw_texts, provenance


def read_license_text(
    path: Path, relative_name: str, blockers: list[dict[str, Any]], package_key: str
) -> tuple[dict[str, Any] | None, tuple[str, bytes] | None]:
    try:
        metadata = os.stat(path, follow_symlinks=False)
    except OSError as error:
        blockers.append(
            {
                "kind": "license_text_unreadable",
                "package": package_key,
                "detail": f"{relative_name}: {safe_os_detail(error)}",
            }
        )
        return None, None
    if not stat.S_ISREG(metadata.st_mode) or is_link_or_reparse(metadata):
        blockers.append(
            {
                "kind": "license_text_not_regular",
                "package": package_key,
                "detail": relative_name,
            }
        )
        return None, None
    if metadata.st_size > MAX_LICENSE_BYTES:
        blockers.append(
            {
                "kind": "license_text_too_large",
                "package": package_key,
                "detail": f"{relative_name}: {metadata.st_size} bytes",
            }
        )
        return None, None
    try:
        with path.open("rb") as handle:
            data = handle.read(MAX_LICENSE_BYTES + 1)
    except OSError as error:
        blockers.append(
            {
                "kind": "license_text_unreadable",
                "package": package_key,
                "detail": f"{relative_name}: {safe_os_detail(error)}",
            }
        )
        return None, None
    if len(data) > MAX_LICENSE_BYTES:
        blockers.append(
            {
                "kind": "license_text_too_large",
                "package": package_key,
                "detail": f"{relative_name}: exceeds {MAX_LICENSE_BYTES} bytes",
            }
        )
        return None, None
    digest = sha256_bytes(data)
    if not data:
        blockers.append(
            {
                "kind": "license_text_empty",
                "package": package_key,
                "detail": relative_name,
            }
        )
    try:
        data.decode("utf-8")
    except UnicodeDecodeError:
        blockers.append(
            {
                "kind": "license_text_not_utf8",
                "package": package_key,
                "detail": relative_name,
            }
        )
        return {
            "filename": relative_name,
            "sha256": digest,
            "bytes": len(data),
            "utf8": False,
            "source": "package-local",
        }, None
    return {
        "filename": relative_name,
        "sha256": digest,
        "bytes": len(data),
        "utf8": True,
        "source": "package-local",
    }, (relative_name, data)


def collect_license_texts(
    package: dict[str, Any],
    package_key: str,
    workspace_root: Path,
    blockers: list[dict[str, Any]],
) -> tuple[list[dict[str, Any]], list[tuple[str, bytes]], bool]:
    manifest = Path(package["manifest_path"])
    if not manifest.is_absolute():
        manifest = workspace_root / manifest
    package_root = manifest.parent
    try:
        root_metadata = os.stat(package_root, follow_symlinks=False)
    except OSError as error:
        blockers.append(
            {
                "kind": "package_root_missing",
                "package": package_key,
                "detail": safe_os_detail(error),
            }
        )
        return [], [], False
    if is_link_or_reparse(root_metadata) or not stat.S_ISDIR(root_metadata.st_mode):
        blockers.append(
            {
                "kind": "package_root_not_regular",
                "package": package_key,
                "detail": "package root is not an ordinary directory",
            }
        )
        return [], [], False

    candidates: dict[str, Path] = {}
    declared = package.get("license_file")
    if declared is not None:
        if not isinstance(declared, str) or not declared:
            blockers.append(
                {
                    "kind": "declared_license_file_invalid",
                    "package": package_key,
                    "detail": "declared license_file is empty or not a string",
                }
            )
        else:
            relative = declared_relative_path(declared)
            if relative is None:
                blockers.append(
                    {
                        "kind": "declared_license_file_escape",
                        "package": package_key,
                        "detail": "declared license_file must be a safe relative path inside the package",
                    }
                )
            else:
                resolved, problem = safe_license_path(package_root, relative)
                if problem:
                    blockers.append(
                        {
                            "kind": "declared_license_file_unresolved",
                            "package": package_key,
                            "detail": f"{relative.as_posix()}: {problem}",
                        }
                    )
                elif resolved is not None:
                    candidates[relative.as_posix()] = resolved

    try:
        with os.scandir(package_root) as entries:
            for entry in entries:
                if not entry.name.upper().startswith(LICENSE_PREFIXES):
                    continue
                if declared_relative_path(entry.name) is None:
                    blockers.append(
                        {
                            "kind": "license_entry_unsafe_name",
                            "package": package_key,
                            "detail": "top-level license entry uses a Windows alias or reserved name",
                        }
                    )
                    continue
                try:
                    metadata = entry.stat(follow_symlinks=False)
                except OSError as error:
                    blockers.append(
                        {
                            "kind": "license_entry_unreadable",
                            "package": package_key,
                            "detail": f"{entry.name}: {safe_os_detail(error)}",
                        }
                    )
                    continue
                if is_link_or_reparse(metadata) or not stat.S_ISREG(metadata.st_mode):
                    blockers.append(
                        {
                            "kind": "license_entry_not_regular",
                            "package": package_key,
                            "detail": entry.name,
                        }
                    )
                    continue
                candidates.setdefault(entry.name, Path(entry.path))
    except OSError as error:
        blockers.append(
            {
                "kind": "package_root_unreadable",
                "package": package_key,
                "detail": safe_os_detail(error),
            }
        )

    texts: list[dict[str, Any]] = []
    raw_texts: list[tuple[str, bytes]] = []
    for name in sorted(candidates):
        entry, raw = read_license_text(candidates[name], name, blockers, package_key)
        if entry is not None:
            texts.append(entry)
        if raw is not None:
            raw_texts.append(raw)
    return texts, raw_texts, bool(candidates)


def read_lock_sha(workspace_root: Path, blockers: list[dict[str, Any]]) -> str | None:
    lock_path = workspace_root / "Cargo.lock"
    try:
        metadata = os.stat(lock_path, follow_symlinks=False)
    except FileNotFoundError:
        blockers.append(
            {
                "kind": "cargo_lock_missing",
                "package": None,
                "detail": "Cargo.lock was not found in the workspace root",
            }
        )
        return None
    except OSError as error:
        blockers.append(
            {
                "kind": "cargo_lock_unreadable",
                "package": None,
                "detail": safe_os_detail(error),
            }
        )
        return None
    if is_link_or_reparse(metadata) or not stat.S_ISREG(metadata.st_mode):
        blockers.append(
            {
                "kind": "cargo_lock_not_regular",
                "package": None,
                "detail": "Cargo.lock is not an ordinary file",
            }
        )
        return None
    try:
        return sha256_bytes(lock_path.read_bytes())
    except OSError as error:
        blockers.append(
            {
                "kind": "cargo_lock_unreadable",
                "package": None,
                "detail": safe_os_detail(error),
            }
        )
        return None


def build_inventory(
    metadata: dict[str, Any],
    metadata_sha: str,
    workspace_root: Path,
    target: str,
    supplements: dict[str, Any] | None = None,
    lock_packages: dict[tuple[str, str], list[dict[str, Any]]] | None = None,
) -> tuple[dict[str, Any], list[bytes]]:
    packages = metadata["packages"]
    members = metadata["members"]
    nodes = metadata["nodes"]
    reachable = reachable_packages(members, nodes)
    keys = public_keys(packages, reachable)

    blockers: list[dict[str, Any]] = []
    lock_sha = read_lock_sha(workspace_root, blockers)
    supplemented_packages = 0
    supplemented_files = 0

    entries: list[dict[str, Any]] = []
    notices_raw: list[tuple[dict[str, Any], list[tuple[str, bytes]]]] = []
    for package_id in sorted(reachable, key=lambda value: keys[value]):
        package = packages[package_id]
        key = keys[package_id]
        first_party = package_id in members
        source_type, source = classify_source(package.get("source"))
        if first_party:
            source_type, source = "workspace", None
        declared_license = package.get("license")
        entry: dict[str, Any] = {
            "name": package["name"],
            "version": package["version"],
            "public_key": key,
            "classification": "first-party" if first_party else "third-party",
            "included_in_third_party_notices": not first_party,
            "exclusion_reason": FIRST_PARTY_REASON if first_party else None,
            "source": source,
            "source_type": source_type,
            "declared_license": declared_license,
            "enabled_features": nodes[package_id]["features"],
        }
        if first_party:
            entry["license_texts"] = []
            entry["license_text_status"] = "excluded-first-party"
            notices_raw.append((entry, []))
        else:
            texts, raw, local_candidates = collect_license_texts(
                package, key, workspace_root, blockers
            )
            applied = None
            if (
                not texts
                and not local_candidates
                and supplements is not None
                and source_type == "registry"
            ):
                applied = apply_supplement(
                    key,
                    package["name"],
                    package["version"],
                    package.get("license"),
                    package.get("source"),
                    (lock_packages or {}).get(
                        (package["name"], package["version"]), []
                    ),
                    supplements,
                    blockers,
                )
            if applied is not None:
                texts, raw, provenance = applied
                entry["license_text_status"] = "present-supplement"
                entry["supplement_provenance"] = provenance
                supplemented_packages += 1
                supplemented_files += len(texts)
            elif texts:
                entry["license_text_status"] = "present"
            else:
                if not local_candidates:
                    blockers.append(
                        {
                            "kind": "missing_license_text",
                            "package": key,
                            "detail": "no declared or top-level license text was found",
                        }
                    )
                entry["license_text_status"] = "missing"
            entry["license_texts"] = texts
            notices_raw.append((entry, raw))
        entries.append(entry)

    blockers.sort(key=lambda item: (item["kind"], item["package"] or "", item["detail"]))
    entries.sort(key=lambda item: item["public_key"])
    root_keys = sorted(keys[member] for member in members)
    inventory = {
        "schema": SCHEMA,
        "target": target,
        "cargo_lock_sha256": lock_sha,
        "metadata_sha256": metadata_sha,
        "resolution_scope": {
            "roots": root_keys,
            "root_source": "workspace_members",
            "included_edge_kinds": ["normal", "build"],
            "excluded_edge_kinds": ["dev"],
            "platform_filter": target,
            "platform_filter_note": (
                "cargo metadata --filter-platform removes target-inactive edges; "
                "this is the resolved graph for the specified target, not every platform"
            ),
            "optional_dependencies": (
                "included only when present in the resolved dependency graph"
            ),
            "binary_linkage": (
                "not asserted; conservative resolved normal/build coverage, "
                "not an exact claim about linked binary contents"
            ),
            "legal_status": (
                "inventory only; not a legal compatibility, approval or notice-sufficiency claim"
            ),
        },
        "summary": {
            "packages": len(entries),
            "first_party": sum(
                1 for entry in entries if entry["classification"] == "first-party"
            ),
            "third_party": sum(
                1 for entry in entries if entry["classification"] == "third-party"
            ),
            "blockers": len(blockers),
            "supplemented_packages": supplemented_packages,
        },
        "supplement_catalog": {
            "enabled": supplements is not None,
            "manifest_sha256": (
                supplements["manifest_sha256"] if supplements is not None else None
            ),
            "applied_packages": supplemented_packages,
            "applied_files": supplemented_files,
            "note": (
                "Reviewed upstream supplement provenance is metadata, not executable "
                "authority and not a legal approval."
            ),
        },
        "packages": entries,
        "blockers": blockers,
    }
    return inventory, notices_raw


def notices_bytes(
    inventory: dict[str, Any],
    entries_with_raw: list[tuple[dict[str, Any], list[tuple[str, bytes]]]],
) -> bytes:
    blockers = inventory["blockers"]
    lines: list[str] = [
        "THIRD-PARTY NOTICES",
        "",
        f"Target: {inventory['target']}",
        f"Cargo.lock SHA-256: {inventory['cargo_lock_sha256'] or 'unavailable'}",
        "Resolution scope: workspace members; normal and build edges; dev edges excluded.",
        "Platform filtering: cargo metadata --filter-platform removes target-inactive edges.",
        "This is a conservative resolved-graph inventory, not a claim that these crates are",
        "exactly the code linked into a binary. It is not a legal compatibility or approval",
        "determination, and an SPDX expression alone is not treated as a sufficient notice.",
        (
            "Reviewed upstream supplements: "
            f"{inventory.get('supplement_catalog', {}).get('applied_packages', 0)} "
            "package(s), "
            f"{inventory.get('supplement_catalog', {}).get('applied_files', 0)} "
            "file(s)."
        ),
        "Supplement source/commit/path fields are provenance metadata, not executable authority.",
        "",
        f"STATUS: {'INCOMPLETE' if blockers else 'COMPLETE'}",
        f"Blockers: {len(blockers)}",
    ]
    if blockers:
        lines.append("")
        lines.append("BLOCKERS (inventory is diagnostic; distribution is not cleared)")
        for blocker in blockers:
            package = blocker["package"] or "workspace"
            lines.append(f"  [{blocker['kind']}] {package}: {blocker['detail']}")

    first_party = [
        entry
        for entry in inventory["packages"]
        if entry["classification"] == "first-party"
    ]
    lines.extend(["", "=" * 78, "FIRST-PARTY WORKSPACE CRATES", "=" * 78, ""])
    if first_party:
        for entry in first_party:
            lines.append(
                f"{entry['name']} {entry['version']} - "
                f"{entry['declared_license'] or '(no declaration)'} - "
                f"{entry['exclusion_reason']}"
            )
    else:
        lines.append("(none)")

    lines.extend(["", "=" * 78, "THIRD-PARTY PACKAGES", "=" * 78])
    third_party = [
        entry
        for entry in inventory["packages"]
        if entry["classification"] == "third-party"
    ]
    if not third_party:
        lines.extend(["", "(none)", ""])
    for entry, raw_texts in entries_with_raw:
        if entry["classification"] != "third-party":
            continue
        lines.extend(
            [
                "",
                "-" * 78,
                f"{entry['name']} {entry['version']}",
                f"Source: {entry['source'] or 'local path (not disclosed)'}",
                f"Declared license: {entry['declared_license'] or '(none)'}",
                "Enabled features: "
                + (", ".join(entry["enabled_features"]) or "(none)"),
            ]
        )
        if entry["license_texts"]:
            lines.append("License files:")
            for text in entry["license_texts"]:
                source = text.get("source", "package-local")
                line = (
                    f"  {text['filename']} sha256={text['sha256']} "
                    f"bytes={text['bytes']} utf8={str(text['utf8']).lower()} "
                    f"source={source}"
                )
                if source == "reviewed-upstream-supplement":
                    kind = text.get("provenance_kind", "pinned-upstream-file")
                    if kind == "canonical-license-text":
                        line += (
                            f" provenance=canonical-license-text "
                            f"canonical_url={text['canonical_url']} "
                            f"author_source_url={text['author_source_url']} "
                            f"author_source_commit={text['author_source_commit']} "
                            f"author_source_path={text['author_source_path']} "
                            f"author_source_sha256={text['author_source_sha256']} "
                            f"author_reference_url={text['author_reference_url']}"
                        )
                    elif kind == "author-license-header":
                        line += (
                            f" provenance=author-license-header "
                            f"commit={text['commit']} "
                            f"upstream_path={text['upstream_path']} "
                            f"url={text['upstream_url']} "
                            f"author_source_sha256={text['author_source_sha256']} "
                            f"author_reference_url={text['author_reference_url']}"
                        )
                    else:
                        line += (
                            f" commit={text['commit']} "
                            f"upstream_path={text['upstream_path']} "
                            f"url={text['upstream_url']}"
                        )
                lines.append(line)
        else:
            lines.append("License files: (none available)")

    data = bytearray(("\n".join(lines) + "\n").encode("utf-8"))
    for entry, raw_texts in entries_with_raw:
        if entry["classification"] != "third-party":
            continue
        text_by_name = {
            text["filename"]: text for text in entry["license_texts"]
        }
        for filename, raw in raw_texts:
            text = text_by_name.get(filename, {})
            source = text.get("source", "package-local")
            label = (
                f"\nPackage: {entry['name']} {entry['version']}\n"
                f"File: {filename}\n"
                f"Source: {source}\n"
            )
            if source == "reviewed-upstream-supplement":
                kind = text.get("provenance_kind", "pinned-upstream-file")
                if kind == "canonical-license-text":
                    label += (
                        f"Canonical license: {text['canonical_url']}\n"
                        f"Author source: {text['author_source_url']}\n"
                        f"Author source commit: {text['author_source_commit']}\n"
                        f"Author source path: {text['author_source_path']}\n"
                        f"Author source sha256: {text['author_source_sha256']}\n"
                        f"Author reference: {text['author_reference_url']}\n"
                    )
                elif kind == "author-license-header":
                    label += (
                        f"Author source: {text['upstream_url']}\n"
                        f"Author source commit: {text['commit']}\n"
                        f"Author source path: {text['upstream_path']}\n"
                        f"Author source sha256: {text['author_source_sha256']}\n"
                        f"Author reference: {text['author_reference_url']}\n"
                    )
                else:
                    label += (
                        f"Commit: {text['commit']}\n"
                        f"Upstream path: {text['upstream_path']}\n"
                        f"URL: {text['upstream_url']}\n"
                    )
            data.extend(label.encode("utf-8") + b"~" * 78 + b"\n")
            data.extend(raw)
            if not raw.endswith(b"\n"):
                data.extend(b"\n")
    return bytes(data)


def write_outputs(
    output: Path, inventory: dict[str, Any], notices: bytes
) -> None:
    if output.exists():
        raise Fatal(f"output directory already exists: {output}")
    try:
        os.mkdir(output)
    except FileExistsError as error:
        raise Fatal(f"output directory already exists: {output}") from error
    except OSError as error:
        raise Fatal(
            f"cannot create output directory: {safe_os_detail(error)}"
        ) from error

    json_data = (
        json.dumps(inventory, indent=2, sort_keys=True, ensure_ascii=False) + "\n"
    ).encode("utf-8")
    for name, data in (
        ("dependency-inventory.json", json_data),
        ("THIRD-PARTY-NOTICES.txt", notices),
    ):
        try:
            with (output / name).open("xb") as handle:
                handle.write(data)
        except OSError as error:
            raise Fatal(f"cannot write {name}: {safe_os_detail(error)}") from error


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = Parser(
        description=(
            "Emit deterministic dependency inventory JSON and third-party notices "
            "from offline cargo metadata. Development tooling only."
        )
    )
    parser.add_argument("--workspace-root", required=True)
    parser.add_argument("--output")
    parser.add_argument(
        "--check",
        action="store_true",
        help="compute inventory and notices in memory; write nothing",
    )
    parser.add_argument("--target", default=DEFAULT_TARGET)
    parser.add_argument("--metadata-json")
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument(
        "--supplement-manifest",
        help=(
            "explicit license supplement catalog; defaults to "
            "<workspace-root>/tools/packaging/license-supplements/manifest.json when present"
        ),
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    try:
        args = parse_args(argv)
        if bool(args.check) == bool(args.output):
            raise Fatal("pass exactly one of --output or --check")
        workspace_root = Path(args.workspace_root).resolve()
        if not workspace_root.is_dir():
            raise Fatal("workspace root is not a directory")
        output = Path(args.output).resolve() if args.output else None
        if output is not None:
            if output.exists():
                raise Fatal(f"output directory already exists: {output}")
            if not output.parent.is_dir():
                raise Fatal("output parent directory does not exist")

        raw_metadata = load_metadata_bytes(args, workspace_root)
        try:
            decoded = raw_metadata.decode("utf-8")
        except UnicodeDecodeError as error:
            raise Fatal("metadata JSON is not valid UTF-8") from error
        try:
            parsed = json.loads(decoded)
        except json.JSONDecodeError as error:
            raise Fatal(f"metadata JSON is malformed: {error.msg}") from error
        validated = validate_metadata(parsed)
        metadata_root = validated["workspace_root"]
        if metadata_root:
            workspace_root = Path(metadata_root).resolve()
        if not workspace_root.is_dir():
            raise Fatal("metadata workspace_root is not a directory")

        supplements = None
        if args.supplement_manifest:
            catalog_path = Path(args.supplement_manifest).resolve()
            if not catalog_path.exists():
                raise Fatal("explicit supplement manifest was not found")
            supplements = load_supplement_catalog(catalog_path)
        else:
            catalog_path = workspace_root / SUPPLEMENT_DEFAULT_PATH
            if catalog_path.exists():
                supplements = load_supplement_catalog(catalog_path)
        lock_packages = (
            read_lock_packages(workspace_root) if supplements is not None else None
        )

        inventory, entries_with_raw = build_inventory(
            validated,
            sha256_bytes(raw_metadata),
            workspace_root,
            args.target,
            supplements,
            lock_packages,
        )
        notices = notices_bytes(inventory, entries_with_raw)
        if args.check:
            inventory_bytes = (
                json.dumps(
                    inventory, indent=2, sort_keys=True, ensure_ascii=False
                )
                + "\n"
            ).encode("utf-8")
            report = {
                "schema": "stet-v2-dependency-notice-check-1",
                "target": args.target,
                "cargo_lock_sha256": inventory["cargo_lock_sha256"],
                "inventory_sha256": sha256_bytes(inventory_bytes),
                "notices_sha256": sha256_bytes(notices),
                "packages": inventory["summary"]["packages"],
                "first_party": inventory["summary"]["first_party"],
                "third_party": inventory["summary"]["third_party"],
                "supplemented_packages": inventory["summary"].get(
                    "supplemented_packages", 0
                ),
                "blockers": inventory["blockers"],
                "supplement_catalog": inventory["supplement_catalog"],
            }
            print(json.dumps(report, sort_keys=True))
            return 2 if inventory["blockers"] else 0
        assert output is not None
        write_outputs(output, inventory, notices)
        blockers = inventory["blockers"]
        if blockers:
            print(
                f"incomplete: {len(blockers)} blocker(s); diagnostic inventory written to {output}"
            )
            return 2
        print(
            f"complete: {inventory['summary']['packages']} package(s); "
            f"inventory written to {output}"
        )
        return 0
    except Fatal as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
