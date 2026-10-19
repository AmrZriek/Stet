"""Offline contract tests for tools/packaging/write-dependency-notices.py.

Fixtures are retained under .runtime/remaining-2026-10-18; nothing is deleted.
No test invokes the network or a real cargo build.
"""

from __future__ import annotations

import copy
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any, Callable

REPO = Path(__file__).resolve().parents[3]
SCRIPT = REPO / "tools" / "packaging" / "write-dependency-notices.py"
RUNTIME = REPO / ".runtime" / "remaining-2026-10-18"
REGISTRY_SOURCE = "registry+https://github.com/rust-lang/crates.io-index"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def scratch(label: str) -> Path:
    return Path(
        tempfile.mkdtemp(prefix=f"dependency-notices-{label}-", dir=str(RUNTIME))
    )


def catalog_ref(
    local_path: str,
    upstream_path: str,
    data: bytes,
    commit: str = "a" * 40,
    repository: str = "https://github.com/example/repo",
) -> dict[str, Any]:
    owner_repo = repository.removeprefix("https://github.com/").strip("/")
    return {
        "path": local_path,
        "upstream_path": upstream_path,
        "sha256": sha256(data),
        "bytes": len(data),
        "url": (
            f"https://raw.githubusercontent.com/{owner_repo}/{commit}/"
            f"{upstream_path}"
        ),
    }


def catalog_package(
    name: str,
    version: str = "1.0.0",
    checksum: str = "a" * 64,
    files: list[dict[str, Any]] | None = None,
    source: str = REGISTRY_SOURCE,
    repository: str = "https://github.com/example/repo",
    commit: str = "a" * 40,
    crate_path: str = "crates/example",
    spdx: str = "MIT",
) -> dict[str, Any]:
    return {
        "name": name,
        "version": version,
        "registry_source": source,
        "checksum": checksum,
        "repository": repository,
        "commit": commit,
        "crate_path": crate_path,
        "spdx": spdx,
        "files": files or [],
    }


def write_catalog(
    root: Path, packages: list[dict[str, Any]], files: dict[str, bytes]
) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    for relative, data in files.items():
        target = root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    manifest = {
        "schema": "stet-v2-license-supplements-1",
        "packages": packages,
    }
    path = root / "manifest.json"
    path.write_text(
        json.dumps(manifest, indent=2, sort_keys=True),
        encoding="utf-8",
    )
    return path


class Fixture:
    def __init__(self, label: str) -> None:
        self.root = scratch(label)
        self.workspace = self.root / "workspace"
        self.workspace.mkdir()
        self.lock_bytes = b"# fixture Cargo.lock\nversion = 4\n"
        (self.workspace / "Cargo.lock").write_bytes(self.lock_bytes)
        self.packages: list[dict[str, Any]] = []
        self.nodes: dict[str, dict[str, Any]] = {}
        self.members: list[str] = []
        self.metadata_path = self.root / "metadata.json"

    def package(
        self,
        name: str,
        version: str = "1.0.0",
        source: str | None = "registry",
        licenses: dict[str, bytes] | None = None,
        license_file: str | None = None,
        license_expression: str | None = "MIT",
        workspace: bool = False,
    ) -> str:
        slug = f"{name}-{version}"
        package_root = self.root / "packages" / slug
        package_root.mkdir(parents=True)
        (package_root / "Cargo.toml").write_text(
            f'[package]\nname = "{name}"\nversion = "{version}"\n',
            encoding="utf-8",
        )
        if licenses is None:
            licenses = {"LICENSE": b"MIT License\n"}
        for relative, data in licenses.items():
            target = package_root / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)

        if workspace:
            package_id = (
                f"path+file:///C:/private/workspace/{slug}"
                f"#{name}@{version}"
            )
        elif source is None:
            package_id = f"path+file:///C:/private/{slug}#{name}@{version}"
        elif source == "git":
            package_id = (
                f"git+https://example.invalid/{slug}?rev=deadbeef"
                f"#{name}@{version}"
            )
        else:
            package_id = (
                "registry+https://github.com/rust-lang/crates.io-index"
                f"#{name}@{version}"
            )
        self.packages.append(
            {
                "id": package_id,
                "name": name,
                "version": version,
                "source": (
                    "registry+https://github.com/rust-lang/crates.io-index"
                    if source == "registry"
                    else (
                        f"git+https://example.invalid/{slug}?rev=deadbeef"
                        if source == "git"
                        else None
                    )
                ),
                "license": license_expression,
                "license_file": license_file,
                "manifest_path": str(package_root / "Cargo.toml"),
                "features": {},
            }
        )
        if workspace:
            self.members.append(package_id)
        return package_id

    def node(
        self,
        package_id: str,
        dependencies: list[tuple[str, str | list[str]]] | None = None,
        features: list[str] | None = None,
    ) -> None:
        deps = []
        for dependency_id, kinds in dependencies or []:
            if isinstance(kinds, str):
                kinds = [kinds]
            deps.append(
                {
                    "name": dependency_id.split("#")[-1].split("@")[0],
                    "pkg": dependency_id,
                    "dep_kinds": [
                        {"kind": kind, "target": None} for kind in kinds
                    ],
                }
            )
        self.nodes[package_id] = {
            "id": package_id,
            "dependencies": [dep["pkg"] for dep in deps],
            "deps": deps,
            "features": features or [],
        }

    def metadata(self) -> dict[str, Any]:
        return {
            "packages": self.packages,
            "workspace_members": self.members,
            "workspace_default_members": self.members,
            "resolve": {
                "nodes": list(self.nodes.values()),
                "root": self.members[0] if self.members else None,
            },
            "target_directory": str(self.root / "target"),
            "version": 1,
            "workspace_root": str(self.workspace),
            "metadata": None,
        }

    def write_lock(self, entries: list[dict[str, Any]]) -> None:
        lines = ["# fixture Cargo.lock", "version = 4", ""]
        for entry in entries:
            lines.extend(
                [
                    "[[package]]",
                    f'name = "{entry["name"]}"',
                    f'version = "{entry["version"]}"',
                ]
            )
            if entry.get("source"):
                lines.append(f'source = "{entry["source"]}"')
            if entry.get("checksum"):
                lines.append(f'checksum = "{entry["checksum"]}"')
            lines.append("")
        self.lock_bytes = ("\n".join(lines) + "\n").encode("utf-8")
        (self.workspace / "Cargo.lock").write_bytes(self.lock_bytes)

    def write_metadata(self, name: str = "metadata.json") -> Path:
        path = self.root / name
        path.write_text(
            json.dumps(self.metadata(), indent=2, sort_keys=True),
            encoding="utf-8",
        )
        return path

    def run_check(
        self,
        supplement_manifest: Path | None = None,
    ) -> subprocess.CompletedProcess[str]:
        command = [
            sys.executable,
            str(SCRIPT),
            "--workspace-root",
            str(self.workspace),
            "--metadata-json",
            str(self.metadata_path),
            "--check",
        ]
        if supplement_manifest is not None:
            command.extend(
                ["--supplement-manifest", str(supplement_manifest)]
            )
        return subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )

    def run(
        self,
        output_name: str = "out",
        metadata_path: Path | None = None,
        extra: list[str] | None = None,
    ) -> tuple[subprocess.CompletedProcess[str], Path]:
        output = self.root / output_name
        command = [
            sys.executable,
            str(SCRIPT),
            "--workspace-root",
            str(self.workspace),
            "--metadata-json",
            str(metadata_path or self.metadata_path),
            "--output",
            str(output),
        ]
        command.extend(extra or [])
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        return completed, output


def read_inventory(output: Path) -> dict[str, Any]:
    return json.loads(
        (output / "dependency-inventory.json").read_text(encoding="utf-8")
    )


def read_notices(output: Path) -> bytes:
    return (output / "THIRD-PARTY-NOTICES.txt").read_bytes()


def package_entry(inventory: dict[str, Any], key: str) -> dict[str, Any]:
    for entry in inventory["packages"]:
        if entry["public_key"] == key:
            return entry
    raise AssertionError(f"missing package entry {key}")


class DependencyNoticeTests(unittest.TestCase):
    def test_british_licence_filename_is_included(self) -> None:
        fixture = Fixture("british-licence")
        app = fixture.package("app", workspace=True)
        original = b"MIT License\nCopyright 2026 Example\nExact original text.\n"
        dependency = fixture.package("british", licenses={"LICENCE": original})
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertIn(original, read_notices(output))
        self.assertEqual(package_entry(read_inventory(output), "british@1.0.0")["license_texts"][0]["sha256"],
                         sha256(original))

    def test_credentials_are_omitted_and_missing_first_party_license_is_not_invented(self) -> None:
        fixture = Fixture("public-source")
        app = fixture.package("app", workspace=True, license_expression=None)
        dependency = fixture.package("private-registry-dep")
        fixture.packages[-1]["source"] = (
            "registry+https://user:secret-password@example.invalid/index"
            "?token=secret-query&rev=deadbeef#secret-fragment"
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        inventory = read_inventory(output)
        self.assertIsNone(package_entry(inventory, "app@1.0.0")["declared_license"])
        self.assertEqual(package_entry(inventory, "private-registry-dep@1.0.0")["source"],
                         "registry+https://example.invalid/index?rev=deadbeef")
        public = (output / "dependency-inventory.json").read_bytes() + read_notices(output)
        for secret in [b"secret-password", b"secret-query", b"secret-fragment", b"user:"]:
            self.assertNotIn(secret, public)

    def test_graph_excludes_dev_and_includes_build_transitive_and_mixed(self) -> None:
        fixture = Fixture("graph-scope")
        app = fixture.package("app", license_expression="GPL-3.0-only", workspace=True)
        normal = fixture.package("normal-dep")
        build = fixture.package("build-dep")
        transitive = fixture.package("transitive-dep")
        dev = fixture.package("dev-only-dep")
        mixed = fixture.package("mixed-dep")
        fixture.node(
            app,
            [
                (normal, "normal"),
                (build, "build"),
                (dev, "dev"),
                (mixed, ["dev", "normal"]),
            ],
        )
        fixture.node(normal, [(transitive, "normal")])
        fixture.node(build)
        fixture.node(transitive)
        fixture.node(dev)
        fixture.node(mixed)
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        inventory = read_inventory(output)
        keys = {entry["public_key"] for entry in inventory["packages"]}
        self.assertIn("normal-dep@1.0.0", keys)
        self.assertIn("build-dep@1.0.0", keys)
        self.assertIn("transitive-dep@1.0.0", keys)
        self.assertIn("mixed-dep@1.0.0", keys)
        self.assertNotIn("dev-only-dep@1.0.0", keys)
        self.assertEqual(
            inventory["cargo_lock_sha256"], sha256(fixture.lock_bytes)
        )
        self.assertEqual(inventory["target"], "x86_64-pc-windows-msvc")
        self.assertEqual(
            inventory["resolution_scope"]["roots"], ["app@1.0.0"]
        )
        app_entry = package_entry(inventory, "app@1.0.0")
        self.assertEqual(app_entry["classification"], "first-party")
        self.assertFalse(app_entry["included_in_third_party_notices"])
        notices = read_notices(output).decode("utf-8")
        self.assertIn("FIRST-PARTY WORKSPACE CRATES", notices)
        self.assertNotIn("dev-only-dep 1.0.0", notices)

    def test_cycle_terminates(self) -> None:
        fixture = Fixture("cycle")
        app = fixture.package("app", workspace=True)
        first = fixture.package("cycle-a")
        second = fixture.package("cycle-b")
        fixture.node(app, [(first, "normal")])
        fixture.node(first, [(second, "normal")])
        fixture.node(second, [(first, "normal")])
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        inventory = read_inventory(output)
        keys = [entry["public_key"] for entry in inventory["packages"]]
        self.assertEqual(keys.count("cycle-a@1.0.0"), 1)
        self.assertEqual(keys.count("cycle-b@1.0.0"), 1)

    def test_multiple_versions_are_distinct(self) -> None:
        fixture = Fixture("versions")
        app = fixture.package("app", workspace=True)
        old = fixture.package("duplicate", version="1.0.0")
        new = fixture.package("duplicate", version="2.0.0")
        fixture.node(app, [(old, "normal"), (new, "normal")])
        fixture.node(old)
        fixture.node(new)
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        inventory = read_inventory(output)
        keys = {entry["public_key"] for entry in inventory["packages"]}
        self.assertIn("duplicate@1.0.0", keys)
        self.assertIn("duplicate@2.0.0", keys)
        self.assertEqual(
            sum(1 for entry in inventory["packages"] if entry["name"] == "duplicate"),
            2,
        )

    def test_exact_license_text_and_hashes_are_preserved(self) -> None:
        fixture = Fixture("exact-license")
        app = fixture.package("app", workspace=True)
        custom = (
            b"Custom License\r\n"
            b"Copyright \xc2\xa9 2026 Example\r\n"
            b"Caf\xc3\xa9 line\n"
        )
        notice = b"NOTICE\nAttribution text\n"
        exact = fixture.package(
            "exact-dep",
            licenses={"legal/LICENSE.custom": custom, "NOTICE": notice},
            license_file="legal/LICENSE.custom",
            license_expression="MIT OR Apache-2.0",
        )
        fixture.node(app, [(exact, "normal")])
        fixture.node(exact)
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "exact-dep@1.0.0")
        self.assertEqual(entry["declared_license"], "MIT OR Apache-2.0")
        self.assertEqual(
            entry["source"],
            "registry+https://github.com/rust-lang/crates.io-index",
        )
        by_name = {text["filename"]: text for text in entry["license_texts"]}
        self.assertEqual(set(by_name), {"legal/LICENSE.custom", "NOTICE"})
        self.assertEqual(by_name["legal/LICENSE.custom"]["sha256"], sha256(custom))
        self.assertEqual(by_name["legal/LICENSE.custom"]["bytes"], len(custom))
        self.assertTrue(by_name["legal/LICENSE.custom"]["utf8"])
        self.assertEqual(by_name["NOTICE"]["sha256"], sha256(notice))
        notices = read_notices(output)
        self.assertIn(custom, notices)
        self.assertIn(notice, notices)
        self.assertIn(b"sha256=" + sha256(custom).encode("ascii"), notices)
        self.assertNotIn(b"authors", notices)

    def test_missing_license_text_is_a_blocker_and_writes_diagnostics(self) -> None:
        fixture = Fixture("missing-license")
        app = fixture.package("app", workspace=True)
        missing = fixture.package(
            "no-license-dep", licenses={}, license_expression="MIT"
        )
        fixture.node(app, [(missing, "normal")])
        fixture.node(missing)
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        blockers = inventory["blockers"]
        self.assertTrue(
            any(
                blocker["kind"] == "missing_license_text"
                and blocker["package"] == "no-license-dep@1.0.0"
                for blocker in blockers
            )
        )
        notices = read_notices(output).decode("utf-8")
        self.assertIn("STATUS: INCOMPLETE", notices)
        self.assertIn("[missing_license_text] no-license-dep@1.0.0", notices)
        self.assertIn("License files: (none available)", notices)

    def test_private_path_dep_without_license_is_reported_not_omitted(self) -> None:
        fixture = Fixture("private-path-missing")
        app = fixture.package("app", workspace=True)
        local = fixture.package(
            "local-dep", source=None, licenses={}, license_expression=None
        )
        fixture.node(app, [(local, "normal")])
        fixture.node(local)
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "local-dep@1.0.0")
        self.assertEqual(entry["classification"], "third-party")
        self.assertEqual(entry["source"], None)
        self.assertEqual(entry["source_type"], "path")
        self.assertTrue(
            any(
                blocker["kind"] == "missing_license_text"
                and blocker["package"] == "local-dep@1.0.0"
                for blocker in inventory["blockers"]
            )
        )
        combined = (output / "dependency-inventory.json").read_text(
            encoding="utf-8"
        ) + read_notices(output).decode("utf-8")
        self.assertNotIn(str(fixture.root), combined)
        self.assertNotIn("C:/private", combined)

    def test_declared_license_path_escape_and_absolute_are_refused(self) -> None:
        fixture = Fixture("license-escape")
        app = fixture.package("app", workspace=True)
        outside = fixture.root / "outside.txt"
        outside.write_bytes(b"OUTSIDE-LICENSE-MARKER\n")
        relative = fixture.package(
            "relative-escape",
            licenses={},
            license_file="../outside.txt",
        )
        absolute = fixture.package(
            "absolute-escape",
            licenses={},
            license_file=str(outside),
        )
        reserved = fixture.package(
            "reserved-name",
            licenses={},
            license_file="NUL",
        )
        fixture.node(
            app,
            [
                (relative, "normal"),
                (absolute, "normal"),
                (reserved, "normal"),
            ],
        )
        fixture.node(relative)
        fixture.node(absolute)
        fixture.node(reserved)
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        kinds = {
            (blocker["kind"], blocker["package"])
            for blocker in inventory["blockers"]
        }
        self.assertIn(
            ("declared_license_file_escape", "relative-escape@1.0.0"), kinds
        )
        self.assertIn(
            ("declared_license_file_escape", "absolute-escape@1.0.0"), kinds
        )
        self.assertIn(
            ("declared_license_file_escape", "reserved-name@1.0.0"), kinds
        )
        combined = (output / "dependency-inventory.json").read_text(
            encoding="utf-8"
        ) + read_notices(output).decode("utf-8")
        self.assertNotIn("OUTSIDE-LICENSE-MARKER", combined)
        self.assertNotIn(str(outside), combined)

    def test_declared_license_symlink_is_refused(self) -> None:
        fixture = Fixture("license-symlink")
        app = fixture.package("app", workspace=True)
        outside = fixture.root / "outside-link-target.txt"
        outside.write_bytes(b"LINK-TARGET-MARKER\n")
        linked = fixture.package("linked-dep", licenses={}, license_file="LICENSE")
        license_path = Path(fixture.packages[1]["manifest_path"]).parent / "LICENSE"
        try:
            os.symlink(outside, license_path)
        except OSError as error:
            self.skipTest(f"cannot create symlink on this host: {error}")
        fixture.node(app, [(linked, "normal")])
        fixture.node(linked)
        fixture.write_metadata()

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        self.assertTrue(
            any(
                blocker["package"] == "linked-dep@1.0.0"
                and "link or reparse" in blocker["detail"]
                for blocker in inventory["blockers"]
            )
        )
        combined = (output / "dependency-inventory.json").read_text(
            encoding="utf-8"
        ) + read_notices(output).decode("utf-8")
        self.assertNotIn("LINK-TARGET-MARKER", combined)

    def test_malformed_metadata_is_fatal_and_writes_nothing(self) -> None:
        fixture = Fixture("malformed")
        app = fixture.package("app", workspace=True)
        dep = fixture.package("dep")
        fixture.node(app, [(dep, "normal")])
        fixture.node(dep)
        fixture.write_metadata()
        base = fixture.metadata()

        def missing_member(data: dict[str, Any]) -> None:
            data["workspace_members"].append("path+file:///missing#missing@1.0.0")

        def missing_resolve(data: dict[str, Any]) -> None:
            del data["resolve"]

        def missing_dep_package(data: dict[str, Any]) -> None:
            data["resolve"]["nodes"][0]["deps"][0]["pkg"] = "missing-package"

        def unknown_kind(data: dict[str, Any]) -> None:
            data["resolve"]["nodes"][0]["deps"][0]["dep_kinds"][0][
                "kind"
            ] = "peer"

        def empty_package_id(data: dict[str, Any]) -> None:
            data["packages"][0]["id"] = ""

        cases: list[tuple[str, Callable[[dict[str, Any]], None]]] = [
            ("missing-member", missing_member),
            ("missing-resolve", missing_resolve),
            ("missing-dep-package", missing_dep_package),
            ("unknown-kind", unknown_kind),
            ("empty-package-id", empty_package_id),
        ]
        for label, mutate in cases:
            data = copy.deepcopy(base)
            mutate(data)
            metadata_path = fixture.root / f"{label}.json"
            metadata_path.write_text(
                json.dumps(data, indent=2), encoding="utf-8"
            )
            completed, output = fixture.run(
                output_name=f"out-{label}", metadata_path=metadata_path
            )
            self.assertEqual(completed.returncode, 1, (label, completed.stderr))
            self.assertFalse(output.exists(), label)

    def test_existing_output_is_untouched(self) -> None:
        fixture = Fixture("existing-output")
        app = fixture.package("app", workspace=True)
        dep = fixture.package("dep")
        fixture.node(app, [(dep, "normal")])
        fixture.node(dep)
        fixture.write_metadata()
        output = fixture.root / "out"
        output.mkdir()
        sentinel = output / "sentinel.txt"
        sentinel.write_bytes(b"do not touch\n")

        completed, _ = fixture.run(output_name="out")
        self.assertEqual(completed.returncode, 1)
        self.assertEqual(sentinel.read_bytes(), b"do not touch\n")
        self.assertEqual(
            sorted(path.name for path in output.iterdir()), ["sentinel.txt"]
        )

    def test_cargo_failure_is_preserved(self) -> None:
        fixture = Fixture("cargo-failure")
        fixture.package("app", workspace=True)
        fixture.node(fixture.packages[0]["id"])
        fixture.write_metadata()
        output = fixture.root / "out"
        completed = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--workspace-root",
                str(fixture.workspace),
                "--cargo",
                sys.executable,
                "--output",
                str(output),
            ],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        self.assertEqual(completed.returncode, 1)
        self.assertIn("cargo metadata failed with exit code", completed.stderr)
        self.assertFalse(output.exists())

    def test_repeated_fresh_output_is_deterministic(self) -> None:
        fixture = Fixture("deterministic")
        app = fixture.package("app", workspace=True)
        first = fixture.package(
            "first", licenses={"LICENSE": b"First license\r\n"}
        )
        second = fixture.package(
            "second", licenses={"COPYING": b"Second license\n"}
        )
        fixture.node(app, [(first, "normal"), (second, "build")])
        fixture.node(first)
        fixture.node(second)
        fixture.write_metadata()
        license_before = (
            Path(fixture.packages[1]["manifest_path"]).parent / "LICENSE"
        ).read_bytes()

        completed_a, output_a = fixture.run(output_name="out-a")
        completed_b, output_b = fixture.run(output_name="out-b")
        self.assertEqual(completed_a.returncode, 0, completed_a.stderr)
        self.assertEqual(completed_b.returncode, 0, completed_b.stderr)
        self.assertEqual(
            (output_a / "dependency-inventory.json").read_bytes(),
            (output_b / "dependency-inventory.json").read_bytes(),
        )
        self.assertEqual(
            read_notices(output_a),
            read_notices(output_b),
        )
        self.assertEqual(
            (
                Path(fixture.packages[1]["manifest_path"]).parent / "LICENSE"
            ).read_bytes(),
            license_before,
        )
        combined = (output_a / "dependency-inventory.json").read_text(
            encoding="utf-8"
        ) + read_notices(output_a).decode("utf-8")
        self.assertNotIn(str(fixture.root), combined)
        self.assertNotIn("manifest_path", combined)

    def test_default_supplement_catalog_closes_missing_text(self) -> None:
        fixture = Fixture("supplement-default")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "supplemented", licenses={}, license_expression="MIT"
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "supplemented",
                    "version": "1.0.0",
                    "source": REGISTRY_SOURCE,
                    "checksum": "a" * 64,
                }
            ]
        )
        reviewed = b"Reviewed upstream MIT text\nCopyright 2026 Example\n"
        commit = "b" * 40
        reference = catalog_ref(
            "supplemented/LICENSE", "LICENSE", reviewed, commit=commit
        )
        catalog = catalog_package(
            "supplemented", files=[reference], commit=commit
        )
        write_catalog(
            fixture.workspace / "tools" / "packaging" / "license-supplements",
            [catalog],
            {"supplemented/LICENSE": reviewed},
        )

        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "supplemented@1.0.0")
        self.assertEqual(entry["license_text_status"], "present-supplement")
        text = entry["license_texts"][0]
        self.assertEqual(text["source"], "reviewed-upstream-supplement")
        self.assertEqual(text["sha256"], sha256(reviewed))
        self.assertEqual(text["bytes"], len(reviewed))
        self.assertEqual(text["commit"], commit)
        self.assertEqual(text["upstream_url"], reference["url"])
        self.assertEqual(text["repository"], "https://github.com/example/repo")
        notices = read_notices(output)
        self.assertIn(reviewed, notices)
        self.assertIn(b"source=reviewed-upstream-supplement", notices)
        self.assertIn(b"Commit: " + commit.encode("ascii"), notices)
        self.assertNotIn(
            "missing_license_text",
            [blocker["kind"] for blocker in inventory["blockers"]],
        )
        self.assertEqual(inventory["supplement_catalog"]["applied_packages"], 1)
        self.assertEqual(inventory["supplement_catalog"]["applied_files"], 1)

    def test_package_local_text_wins_over_supplement(self) -> None:
        fixture = Fixture("supplement-priority")
        app = fixture.package("app", workspace=True)
        local = b"Local license text\n"
        dependency = fixture.package(
            "priority", licenses={"LICENSE": local}
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "priority",
                    "version": "1.0.0",
                    "source": REGISTRY_SOURCE,
                    "checksum": "a" * 64,
                }
            ]
        )
        supplement = b"Supplement text must not win\n"
        reference = catalog_ref("priority/SUPPLEMENT", "SUPPLEMENT", supplement)
        catalog = catalog_package("priority", files=[reference])
        manifest = write_catalog(
            fixture.root / "catalog",
            [catalog],
            {"priority/SUPPLEMENT": supplement},
        )

        completed, output = fixture.run(
            extra=["--supplement-manifest", str(manifest)]
        )
        self.assertEqual(completed.returncode, 0, completed.stderr)
        entry = package_entry(read_inventory(output), "priority@1.0.0")
        self.assertEqual(entry["license_text_status"], "present")
        self.assertEqual(entry["license_texts"][0]["source"], "package-local")
        notices = read_notices(output)
        self.assertIn(local, notices)
        self.assertNotIn(supplement, notices)

    def test_wrong_supplement_version_checksum_and_source_do_not_apply(self) -> None:
        reviewed = b"Do not accept\n"

        def run_case(label: str, catalog: dict[str, Any]) -> None:
            fixture = Fixture(f"supplement-binding-{label}")
            app = fixture.package("app", workspace=True)
            dependency = fixture.package(
                "bound-dep", licenses={}, license_expression="MIT"
            )
            fixture.node(app, [(dependency, "normal")])
            fixture.node(dependency)
            fixture.write_metadata()
            fixture.write_lock(
                [
                    {
                        "name": "bound-dep",
                        "version": "1.0.0",
                        "source": REGISTRY_SOURCE,
                        "checksum": "a" * 64,
                    }
                ]
            )
            reference = catalog_ref("bound/SUPPLEMENT", "SUPPLEMENT", reviewed)
            catalog = dict(catalog)
            catalog["files"] = [reference]
            manifest = write_catalog(
                fixture.root / "catalog",
                [catalog],
                {"bound/SUPPLEMENT": reviewed},
            )
            completed, output = fixture.run(
                extra=["--supplement-manifest", str(manifest)]
            )
            self.assertEqual(completed.returncode, 2, (label, completed.stderr))
            inventory = read_inventory(output)
            entry = package_entry(inventory, "bound-dep@1.0.0")
            self.assertEqual(entry["license_text_status"], "missing")
            self.assertNotIn(reviewed, read_notices(output))
            kinds = [blocker["kind"] for blocker in inventory["blockers"]]
            self.assertIn("supplement_binding_mismatch", kinds)
            self.assertIn("missing_license_text", kinds)

        base = catalog_package("bound-dep")
        run_case("version", {**base, "version": "2.0.0"})
        run_case("checksum", {**base, "checksum": "b" * 64})
        run_case(
            "source",
            {
                **base,
                "registry_source": "registry+https://example.invalid/index",
            },
        )

    def test_supplement_hash_length_and_utf8_mismatch_refuse(self) -> None:
        expected = b"Expected reviewed text\n"
        tampered = b"Tampered reviewed text\n"

        def run_case(label: str, reference: dict[str, Any], actual: bytes) -> None:
            fixture = Fixture(f"supplement-integrity-{label}")
            app = fixture.package("app", workspace=True)
            dependency = fixture.package(
                "integrity", licenses={}, license_expression="MIT"
            )
            fixture.node(app, [(dependency, "normal")])
            fixture.node(dependency)
            fixture.write_metadata()
            fixture.write_lock(
                [
                    {
                        "name": "integrity",
                        "version": "1.0.0",
                        "source": REGISTRY_SOURCE,
                        "checksum": "a" * 64,
                    }
                ]
            )
            catalog = catalog_package("integrity", files=[reference])
            manifest = write_catalog(
                fixture.root / "catalog",
                [catalog],
                {"integrity/LICENSE": actual},
            )
            completed, output = fixture.run(
                extra=["--supplement-manifest", str(manifest)]
            )
            self.assertEqual(completed.returncode, 2, (label, completed.stderr))
            inventory = read_inventory(output)
            entry = package_entry(inventory, "integrity@1.0.0")
            self.assertEqual(entry["license_text_status"], "missing")
            self.assertNotIn(actual, read_notices(output))
            kinds = [blocker["kind"] for blocker in inventory["blockers"]]
            self.assertIn("supplement_file_integrity", kinds)
            self.assertIn("missing_license_text", kinds)

        good = catalog_ref("integrity/LICENSE", "LICENSE", expected)
        run_case("hash", good, tampered)
        wrong_length = dict(good)
        wrong_length["bytes"] = len(expected) + 1
        run_case("bytes", wrong_length, expected)
        invalid_utf8 = b"\xff\xfe reviewed\n"
        run_case(
            "utf8",
            catalog_ref("integrity/LICENSE", "LICENSE", invalid_utf8),
            invalid_utf8,
        )

    def test_supplement_catalog_path_escape_and_symlink_refuse(self) -> None:
        fixture = Fixture("supplement-paths")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "path-dep", licenses={}, license_expression="MIT"
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "path-dep",
                    "version": "1.0.0",
                    "source": REGISTRY_SOURCE,
                    "checksum": "a" * 64,
                }
            ]
        )
        outside = fixture.root / "outside-license.txt"
        outside.write_bytes(b"OUTSIDE\n")
        reviewed = b"Reviewed\n"

        def package_with_path(local_path: str) -> dict[str, Any]:
            reference = catalog_ref(local_path, "LICENSE", reviewed)
            return catalog_package("path-dep", files=[reference])

        for label, local_path in [
            ("traversal", "../outside-license.txt"),
            ("absolute", str(outside)),
        ]:
            manifest = write_catalog(
                fixture.root / f"catalog-{label}",
                [package_with_path(local_path)],
                {},
            )
            completed, output = fixture.run(
                output_name=f"out-{label}",
                extra=["--supplement-manifest", str(manifest)],
            )
            self.assertEqual(completed.returncode, 1, (label, completed.stderr))
            self.assertFalse(output.exists())

        symlink_root = fixture.root / "catalog-symlink"
        manifest = write_catalog(
            symlink_root,
            [package_with_path("LICENSE")],
            {},
        )
        try:
            os.symlink(outside, symlink_root / "LICENSE")
        except OSError as error:
            self.skipTest(f"cannot create symlink on this host: {error}")
        completed, output = fixture.run(
            output_name="out-symlink",
            extra=["--supplement-manifest", str(manifest)],
        )
        self.assertEqual(completed.returncode, 1, completed.stderr)
        self.assertFalse(output.exists())

    def test_duplicate_supplement_binding_refuses(self) -> None:
        fixture = Fixture("supplement-duplicate")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "duplicate", licenses={}, license_expression="MIT"
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "duplicate",
                    "version": "1.0.0",
                    "source": REGISTRY_SOURCE,
                    "checksum": "a" * 64,
                }
            ]
        )
        reviewed = b"Reviewed duplicate\n"
        reference = catalog_ref("duplicate/LICENSE", "LICENSE", reviewed)
        catalog = catalog_package("duplicate", files=[reference])
        manifest = write_catalog(
            fixture.root / "catalog",
            [catalog, catalog],
            {"duplicate/LICENSE": reviewed},
        )
        completed, output = fixture.run(
            extra=["--supplement-manifest", str(manifest)]
        )
        self.assertEqual(completed.returncode, 1, completed.stderr)
        self.assertIn("duplicate supplement binding", completed.stderr)
        self.assertFalse(output.exists())

    def test_unpinned_or_wrong_upstream_url_refuses(self) -> None:
        fixture = Fixture("supplement-url")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "url-dep", licenses={}, license_expression="MIT"
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        reviewed = b"URL check\n"
        commit = "b" * 40

        def run_case(label: str, url: str) -> None:
            reference = catalog_ref("url/LICENSE", "LICENSE", reviewed, commit=commit)
            reference["url"] = url
            catalog = catalog_package(
                "url-dep", files=[reference], commit=commit
            )
            manifest = write_catalog(
                fixture.root / f"catalog-{label}",
                [catalog],
                {"url/LICENSE": reviewed},
            )
            completed, output = fixture.run(
                output_name=f"out-{label}",
                extra=["--supplement-manifest", str(manifest)],
            )
            self.assertEqual(completed.returncode, 1, (label, completed.stderr))
            self.assertFalse(output.exists())

        good = catalog_ref("url/LICENSE", "LICENSE", reviewed, commit=commit)["url"]
        run_case("wrong-commit", good.replace(commit, "c" * 40))
        run_case(
            "wrong-repo",
            good.replace("example/repo", "someone/else"),
        )
        run_case(
            "wrong-host",
            good.replace("raw.githubusercontent.com", "example.invalid"),
        )

    def test_missing_explicit_supplement_manifest_is_fatal(self) -> None:
        fixture = Fixture("supplement-missing")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "missing-catalog", licenses={}, license_expression="MIT"
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        completed, output = fixture.run(
            extra=[
                "--supplement-manifest",
                str(fixture.root / "does-not-exist.json"),
            ]
        )
        self.assertEqual(completed.returncode, 1)
        self.assertFalse(output.exists())

    def test_supplement_spdx_mismatch_refuses(self) -> None:
        fixture = Fixture("supplement-spdx")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "spdx-dep", licenses={}, license_expression="MIT"
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "spdx-dep",
                    "version": "1.0.0",
                    "source": REGISTRY_SOURCE,
                    "checksum": "a" * 64,
                }
            ]
        )
        reviewed = b"SPDX mismatch text\n"
        reference = catalog_ref("spdx/LICENSE", "LICENSE", reviewed)
        catalog = catalog_package(
            "spdx-dep", files=[reference], spdx="Apache-2.0"
        )
        manifest = write_catalog(
            fixture.root / "catalog",
            [catalog],
            {"spdx/LICENSE": reviewed},
        )
        completed, output = fixture.run(
            extra=["--supplement-manifest", str(manifest)]
        )
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "spdx-dep@1.0.0")
        self.assertEqual(entry["license_text_status"], "missing")
        kinds = [blocker["kind"] for blocker in inventory["blockers"]]
        self.assertIn("supplement_spdx_mismatch", kinds)
        self.assertIn("missing_license_text", kinds)

    def test_check_mode_writes_nothing_and_reports_status(self) -> None:
        blocking = Fixture("check-blocking")
        app = blocking.package("app", workspace=True)
        dependency = blocking.package(
            "blocked", licenses={}, license_expression="MIT"
        )
        blocking.node(app, [(dependency, "normal")])
        blocking.node(dependency)
        blocking.write_metadata()
        before = sorted(
            path.name for path in blocking.root.iterdir()
        )
        completed = blocking.run_check()
        after = sorted(path.name for path in blocking.root.iterdir())
        self.assertEqual(completed.returncode, 2, completed.stderr)
        self.assertEqual(before, after)
        report = json.loads(completed.stdout)
        self.assertEqual(report["schema"], "stet-v2-dependency-notice-check-1")
        self.assertGreaterEqual(len(report["blockers"]), 1)
        self.assertEqual(len(report["inventory_sha256"]), 64)
        self.assertEqual(len(report["notices_sha256"]), 64)
        self.assertFalse((blocking.root / "out").exists())

        complete = Fixture("check-complete")
        app = complete.package("app", workspace=True)
        dependency = complete.package("complete")
        complete.node(app, [(dependency, "normal")])
        complete.node(dependency)
        complete.write_metadata()
        completed = complete.run_check()
        self.assertEqual(completed.returncode, 0, completed.stderr)
        report = json.loads(completed.stdout)
        self.assertEqual(report["blockers"], [])
        self.assertFalse((complete.root / "out").exists())

    def test_repo_catalog_is_not_used_for_unrelated_fixture_workspace(self) -> None:
        fixture = Fixture("supplement-no-script-default")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "alloc-stdlib", version="0.2.4", licenses={},
            license_expression="BSD-3-Clause",
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "alloc-stdlib",
                    "version": "0.2.4",
                    "source": REGISTRY_SOURCE,
                    "checksum": (
                        "0e76a019e91224d279006ff972f1e984179a6e9feb050adba"
                        "6ce8274aef23195"
                    ),
                }
            ]
        )
        completed, output = fixture.run()
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "alloc-stdlib@0.2.4")
        self.assertEqual(entry["license_text_status"], "missing")
        self.assertFalse(inventory["supplement_catalog"]["enabled"])
        kinds = [blocker["kind"] for blocker in inventory["blockers"]]
        self.assertIn("missing_license_text", kinds)

    def test_supplement_requires_exact_resolved_source(self) -> None:
        fixture = Fixture("supplement-two-sources")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "dual-source", licenses={}, license_expression="MIT"
        )
        resolved_source = "registry+https://registry-a.invalid/index"
        fixture.packages[-1]["source"] = resolved_source
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "dual-source",
                    "version": "1.0.0",
                    "source": resolved_source,
                    "checksum": "a" * 64,
                },
                {
                    "name": "dual-source",
                    "version": "1.0.0",
                    "source": "registry+https://registry-b.invalid/index",
                    "checksum": "b" * 64,
                },
            ]
        )
        reviewed = b"Wrong-source supplement must not apply\n"
        reference = catalog_ref("dual/LICENSE", "LICENSE", reviewed)
        catalog = catalog_package(
            "dual-source",
            checksum="b" * 64,
            source="registry+https://registry-b.invalid/index",
            files=[reference],
        )
        manifest = write_catalog(
            fixture.root / "catalog",
            [catalog],
            {"dual/LICENSE": reviewed},
        )
        completed, output = fixture.run(
            extra=["--supplement-manifest", str(manifest)]
        )
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "dual-source@1.0.0")
        self.assertEqual(entry["license_text_status"], "missing")
        self.assertNotIn(reviewed, read_notices(output))
        kinds = [blocker["kind"] for blocker in inventory["blockers"]]
        self.assertIn("supplement_binding_mismatch", kinds)
        self.assertIn("missing_license_text", kinds)

    def test_selectors_author_referenced_canonical_license(self) -> None:
        evidence = json.loads(
            (
                RUNTIME
                / "license-upstream-01"
                / "selectors-author-license-evidence.json"
            ).read_text(encoding="utf-8")
        )
        header = (
            RUNTIME
            / "license-upstream-01"
            / "selectors-author-license-header.txt"
        ).read_bytes()
        canonical = (
            RUNTIME
            / "license-upstream-01"
            / "mozilla__MPL-2.0-canonical"
            / "MPL-2.0.txt"
        ).read_bytes()
        fixture = Fixture("selectors-canonical")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "selectors",
            version="0.36.1",
            licenses={},
            license_expression="MPL-2.0",
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "selectors",
                    "version": "0.36.1",
                    "source": REGISTRY_SOURCE,
                    "checksum": (
                        "c5d9c0c92a92d33f08817311cf3f2c29a3538a8240e94a6a"
                        "3c622ce652d7e00c"
                    ),
                }
            ]
        )
        selector_package = {
            "name": "selectors",
            "version": "0.36.1",
            "registry_source": REGISTRY_SOURCE,
            "checksum": (
                "c5d9c0c92a92d33f08817311cf3f2c29a3538a8240e94a6a"
                "3c622ce652d7e00c"
            ),
            "repository": "https://github.com/servo/stylo",
            "commit": evidence["upstream_commit"],
            "crate_path": "selectors",
            "spdx": "MPL-2.0",
            "license_source_kind": "author-referenced-canonical-license",
            "author_source": {
                "repository": "https://github.com/servo/stylo",
                "commit": evidence["upstream_commit"],
                "path": "selectors/lib.rs",
                "url": evidence["source_url"],
                "sha256": evidence["source_sha256"],
            },
            "author_reference_url": evidence["author_license_reference"],
            "author_license_header": {
                "path": "selectors/lib.rs.license-header.txt",
                "sha256": sha256(header),
                "bytes": len(header),
            },
            "canonical_license": {
                "path": "selectors/MPL-2.0.txt",
                "url": evidence["canonical_text_url"],
                "sha256": evidence["canonical_text_sha256"],
                "bytes": len(canonical),
            },
        }
        files = {
            "selectors/lib.rs.license-header.txt": header,
            "selectors/MPL-2.0.txt": canonical,
        }
        manifest = write_catalog(
            fixture.root / "catalog", [selector_package], files
        )
        completed, output = fixture.run(
            extra=["--supplement-manifest", str(manifest)]
        )
        self.assertEqual(completed.returncode, 0, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "selectors@0.36.1")
        self.assertEqual(entry["license_text_status"], "present-supplement")
        self.assertNotIn(
            "missing_license_text",
            [blocker["kind"] for blocker in inventory["blockers"]],
        )
        texts = {text["provenance_kind"]: text for text in entry["license_texts"]}
        self.assertIn("author-license-header", texts)
        self.assertIn("canonical-license-text", texts)
        canonical_text = texts["canonical-license-text"]
        self.assertEqual(canonical_text["canonical_url"], evidence["canonical_text_url"])
        self.assertEqual(canonical_text["author_source_url"], evidence["source_url"])
        self.assertEqual(
            canonical_text["author_source_commit"], evidence["upstream_commit"]
        )
        self.assertEqual(canonical_text["author_reference_url"], "https://mozilla.org/MPL/2.0/")
        self.assertEqual(
            entry["supplement_provenance"]["license_source_kind"],
            "author-referenced-canonical-license",
        )
        notices = read_notices(output)
        self.assertIn(header, notices)
        self.assertIn(canonical, notices)
        self.assertIn(b"Canonical license: ", notices)
        self.assertIn(b"Author source: ", notices)

    def test_selectors_malformed_reference_refuses(self) -> None:
        evidence = json.loads(
            (
                RUNTIME
                / "license-upstream-01"
                / "selectors-author-license-evidence.json"
            ).read_text(encoding="utf-8")
        )
        header = (
            RUNTIME
            / "license-upstream-01"
            / "selectors-author-license-header.txt"
        ).read_bytes()
        canonical = (
            RUNTIME
            / "license-upstream-01"
            / "mozilla__MPL-2.0-canonical"
            / "MPL-2.0.txt"
        ).read_bytes()
        fixture = Fixture("selectors-malformed")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "selectors",
            version="0.36.1",
            licenses={},
            license_expression="MPL-2.0",
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()

        def base_package() -> dict[str, Any]:
            return {
                "name": "selectors",
                "version": "0.36.1",
                "registry_source": REGISTRY_SOURCE,
                "checksum": (
                    "c5d9c0c92a92d33f08817311cf3f2c29a3538a8240e94a6a"
                    "3c622ce652d7e00c"
                ),
                "repository": "https://github.com/servo/stylo",
                "commit": evidence["upstream_commit"],
                "crate_path": "selectors",
                "spdx": "MPL-2.0",
                "license_source_kind": "author-referenced-canonical-license",
                "author_source": {
                    "repository": "https://github.com/servo/stylo",
                    "commit": evidence["upstream_commit"],
                    "path": "selectors/lib.rs",
                    "url": evidence["source_url"],
                    "sha256": evidence["source_sha256"],
                },
                "author_reference_url": evidence["author_license_reference"],
                "author_license_header": {
                    "path": "selectors/lib.rs.license-header.txt",
                    "sha256": sha256(header),
                    "bytes": len(header),
                },
                "canonical_license": {
                    "path": "selectors/MPL-2.0.txt",
                    "url": evidence["canonical_text_url"],
                    "sha256": evidence["canonical_text_sha256"],
                    "bytes": len(canonical),
                },
            }

        files = {
            "selectors/lib.rs.license-header.txt": header,
            "selectors/MPL-2.0.txt": canonical,
        }

        def run_case(label: str, mutate: Callable[[dict[str, Any]], None]) -> None:
            package = base_package()
            mutate(package)
            manifest = write_catalog(
                fixture.root / f"catalog-{label}", [package], files
            )
            completed, output = fixture.run(
                output_name=f"out-{label}",
                extra=["--supplement-manifest", str(manifest)],
            )
            self.assertEqual(completed.returncode, 1, (label, completed.stderr))
            self.assertFalse(output.exists())

        def wrong_reference(package: dict[str, Any]) -> None:
            package["author_reference_url"] = "https://example.invalid/MPL/2.0/"

        def wrong_canonical_url(package: dict[str, Any]) -> None:
            package["canonical_license"]["url"] = "https://example.invalid/MPL"

        def wrong_canonical_hash(package: dict[str, Any]) -> None:
            package["canonical_license"]["sha256"] = "0" * 64

        def wrong_canonical_bytes(package: dict[str, Any]) -> None:
            package["canonical_license"]["bytes"] = 1

        def wrong_author_commit(package: dict[str, Any]) -> None:
            package["author_source"]["url"] = evidence["source_url"].replace(
                evidence["upstream_commit"], "0" * 40
            )

        def wrong_spdx(package: dict[str, Any]) -> None:
            package["spdx"] = "MIT"

        for label, mutate in [
            ("author-reference", wrong_reference),
            ("canonical-url", wrong_canonical_url),
            ("canonical-hash", wrong_canonical_hash),
            ("canonical-bytes", wrong_canonical_bytes),
            ("author-commit", wrong_author_commit),
            ("spdx", wrong_spdx),
        ]:
            run_case(label, mutate)

    def test_selectors_canonical_bytes_integrity_refuses(self) -> None:
        evidence = json.loads(
            (
                RUNTIME
                / "license-upstream-01"
                / "selectors-author-license-evidence.json"
            ).read_text(encoding="utf-8")
        )
        header = (
            RUNTIME
            / "license-upstream-01"
            / "selectors-author-license-header.txt"
        ).read_bytes()
        canonical = (
            RUNTIME
            / "license-upstream-01"
            / "mozilla__MPL-2.0-canonical"
            / "MPL-2.0.txt"
        ).read_bytes()
        fixture = Fixture("selectors-canonical-integrity")
        app = fixture.package("app", workspace=True)
        dependency = fixture.package(
            "selectors",
            version="0.36.1",
            licenses={},
            license_expression="MPL-2.0",
        )
        fixture.node(app, [(dependency, "normal")])
        fixture.node(dependency)
        fixture.write_metadata()
        fixture.write_lock(
            [
                {
                    "name": "selectors",
                    "version": "0.36.1",
                    "source": REGISTRY_SOURCE,
                    "checksum": (
                        "c5d9c0c92a92d33f08817311cf3f2c29a3538a8240e94a6a"
                        "3c622ce652d7e00c"
                    ),
                }
            ]
        )
        package = {
            "name": "selectors",
            "version": "0.36.1",
            "registry_source": REGISTRY_SOURCE,
            "checksum": (
                "c5d9c0c92a92d33f08817311cf3f2c29a3538a8240e94a6a"
                "3c622ce652d7e00c"
            ),
            "repository": "https://github.com/servo/stylo",
            "commit": evidence["upstream_commit"],
            "crate_path": "selectors",
            "spdx": "MPL-2.0",
            "license_source_kind": "author-referenced-canonical-license",
            "author_source": {
                "repository": "https://github.com/servo/stylo",
                "commit": evidence["upstream_commit"],
                "path": "selectors/lib.rs",
                "url": evidence["source_url"],
                "sha256": evidence["source_sha256"],
            },
            "author_reference_url": evidence["author_license_reference"],
            "author_license_header": {
                "path": "selectors/lib.rs.license-header.txt",
                "sha256": sha256(header),
                "bytes": len(header),
            },
            "canonical_license": {
                "path": "selectors/MPL-2.0.txt",
                "url": evidence["canonical_text_url"],
                "sha256": evidence["canonical_text_sha256"],
                "bytes": len(canonical),
            },
        }
        tampered = b"tampered canonical bytes\n"
        manifest = write_catalog(
            fixture.root / "catalog",
            [package],
            {
                "selectors/lib.rs.license-header.txt": header,
                "selectors/MPL-2.0.txt": tampered,
            },
        )
        completed, output = fixture.run(
            extra=["--supplement-manifest", str(manifest)]
        )
        self.assertEqual(completed.returncode, 2, completed.stderr)
        inventory = read_inventory(output)
        entry = package_entry(inventory, "selectors@0.36.1")
        self.assertEqual(entry["license_text_status"], "missing")
        self.assertNotIn(tampered, read_notices(output))
        kinds = [blocker["kind"] for blocker in inventory["blockers"]]
        self.assertIn("supplement_file_integrity", kinds)
        self.assertIn("missing_license_text", kinds)


if __name__ == "__main__":
    unittest.main()
