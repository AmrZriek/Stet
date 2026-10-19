"""Cleanup-free tests for the self-contained prompt archive.

Scratch archives are retained under
`.runtime/remaining-2026-10-18/prompt-candidates-1017-tests/`. Tests never
delete, clean up, or create a temporary directory context.

Run from the repository root:

    python -m unittest tools.evaluation.tests.test_prompt_candidates -v
"""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Callable

TOOLS = Path(__file__).resolve().parents[1]
ROOT = TOOLS.parents[1]
sys.path.insert(0, str(TOOLS))

import prompt_candidates  # noqa: E402

ARCHIVE = ROOT / "fixtures" / "prompt-candidates-2026-10-19"
SCRATCH = ROOT / ".runtime" / "remaining-2026-10-18" / "prompt-candidates-1017-tests"
BODY_DIGEST = "90c1c6e0f165c58d503e87334eb08d74bbb015803926e28fda23326ec657507f"


def scratch(label: str) -> Path:
    SCRATCH.mkdir(parents=True, exist_ok=True)
    return Path(tempfile.mkdtemp(prefix=f"{label}-", dir=SCRATCH))


def copy_archive(label: str, ignored: str | None = None) -> Path:
    import shutil

    target = scratch(label)

    def ignore(directory: str, names: list[str]) -> set[str]:
        if ignored is None:
            return set()
        return {name for name in names if name == ignored}

    shutil.copytree(ARCHIVE, target, dirs_exist_ok=True, ignore=ignore)
    return target


def load(path: Path) -> dict:
    return json.loads((path / "manifest.json").read_text(encoding="utf-8"))


def save(path: Path, manifest: dict) -> None:
    (path / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )


def reject(case: unittest.TestCase, path: Path) -> None:
    with case.assertRaises(prompt_candidates.ArchiveError):
        prompt_candidates.verify(path)


class PromptArchiveTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.manifest = prompt_candidates.verify(ARCHIVE)

    def test_archive_verifies_without_live_sources(self) -> None:
        copied = copy_archive("portable")
        manifest = load(copied)
        for source in manifest["sources"]:
            source["original_path"] = f"Z:/never-present/{source['source_id']}"
        save(copied, manifest)
        prompt_candidates.verify(copied)

    def test_source_snapshots_are_exact_and_enough_to_reextract(self) -> None:
        sources = {}
        for source in self.manifest["sources"]:
            path = ARCHIVE / source["snapshot_path"]
            data = path.read_bytes()
            self.assertEqual(prompt_candidates.sha(data), source["sha256"])
            sources[source["source_id"]] = prompt_candidates.text_of(data, source["source_id"])
        for arm in self.manifest["arms"]:
            spec = (arm["extraction"]["kind"], *arm["extraction"]["args"])
            text, span = prompt_candidates.extract(sources[arm["source_id"]], spec)
            self.assertEqual(span, arm["extraction"]["source_span"], arm["arm_id"])
            self.assertEqual(
                text,
                (ARCHIVE / arm["body"]["path"]).read_bytes().decode("utf-8"),
                arm["arm_id"],
            )

    def test_body_tree_digest_is_unchanged(self) -> None:
        self.assertEqual(prompt_candidates.body_digest(ARCHIVE), BODY_DIGEST)

    def test_scope_coverage_and_exclusions(self) -> None:
        self.assertEqual(set(self.manifest["coverage"]),
                         {"spelling", "full", "rewrite", "dictation", "professional", "notes"})
        self.assertTrue(self.manifest["scope"]["task_bodies_only"])
        self.assertFalse(self.manifest["scope"]["wrapper_included"])
        self.assertFalse(self.manifest["scope"]["full_v1_product_route_included"])
        arms = {arm["arm_id"]: arm for arm in self.manifest["arms"]}
        self.assertNotIn("BASE-V2-PRO-TONE", arms)
        excluded = {item["arm_id"]: item for item in self.manifest["excluded_arms"]}
        self.assertIn("BASE-V2-PRO-TONE", excluded)
        self.assertEqual(excluded["BASE-V1-NOTES"]["routes"], ["notes_existing"])
        self.assertEqual(excluded["BASE-V2-NOTES"]["routes"], ["notes_existing"])
        self.assertEqual(arms["BASE-V2-PRO-EMAIL"]["comparison_role"], "optional_comparator")
        self.assertIn("Tone baseline", arms["BASE-V2-PRO-EMAIL"]["note"])

    def test_collision_keeps_distinct_ids_and_provenance(self) -> None:
        arms = {arm["arm_id"]: arm for arm in self.manifest["arms"]}
        self.assertEqual(arms["BASE-V1-SPELLING"]["body"]["sha256"],
                         arms["BASE-V2-SPELLING"]["body"]["sha256"])
        self.assertNotEqual(arms["BASE-V1-SPELLING"]["body"]["path"],
                            arms["BASE-V2-SPELLING"]["body"]["path"])
        self.assertNotEqual(arms["BASE-V1-SPELLING"]["source_id"],
                            arms["BASE-V2-SPELLING"]["source_id"])
        self.assertEqual(self.manifest["content_collisions"][0]["arm_ids"],
                         ["BASE-V1-SPELLING", "BASE-V2-SPELLING"])

    def test_full_pin_and_v1_line_ending_divergence(self) -> None:
        arms = {arm["arm_id"]: arm for arm in self.manifest["arms"]}
        full = arms["BASE-V1-FULL"]
        self.assertEqual(full["pin"]["status"], "match")
        self.assertEqual(full["body"]["sha256"], full["pin"]["expected_sha256"])
        self.assertEqual(full["body"]["line_endings"], "CRLF")
        comparison = next(item for item in self.manifest["comparisons"]
                          if item["arm_id"] == "BASE-V1-FULL")
        self.assertEqual(comparison["relation"], "same_text_different_line_endings")
        self.assertTrue(comparison["text_equal"])
        self.assertEqual(comparison["line_endings"], "LF")
        spelling = arms["BASE-V1-SPELLING"]
        self.assertEqual(spelling["pin"]["status"], "not_pinned")

    def test_existing_notes_contract_is_not_claimed(self) -> None:
        self.assertIn("not archived", self.manifest["route_contracts"]["notes_existing"])
        draft = next(arm for arm in self.manifest["arms"] if arm["arm_id"] == "DRAFT-N1")
        self.assertEqual(draft["routes"], ["notes_existing", "notes_prose"])
        self.assertIn("structural contract", draft["note"])

    def test_verification_is_read_only(self) -> None:
        manifest_path = ARCHIVE / "manifest.json"
        before = (manifest_path.stat().st_mtime_ns, len(list(ARCHIVE.rglob("*"))))
        prompt_candidates.verify(ARCHIVE)
        after = (manifest_path.stat().st_mtime_ns, len(list(ARCHIVE.rglob("*"))))
        self.assertEqual(after, before)

    def test_archive_refuses_existing_output(self) -> None:
        existing = scratch("existing")
        with self.assertRaises(prompt_candidates.ArchiveExists):
            prompt_candidates.archive(existing)
        self.assertFalse((existing / "manifest.json").exists())

    def _mutate(self, label: str, callback: Callable[[Path, dict], None]) -> Path:
        target = copy_archive(label)
        manifest = load(target)
        callback(target, manifest)
        save(target, manifest)
        return target

    def test_rejects_missing_source_snapshot(self) -> None:
        reject(self, copy_archive("missing-source", "v1-constants.bin"))

    def test_rejects_changed_source_snapshot(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            path = target / "sources" / "v1-constants.bin"
            path.write_bytes(path.read_bytes() + b"tampered")

        reject(self, self._mutate("changed-source", mutate))

    def test_rejects_changed_source_hash(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            manifest["sources"][0]["sha256"] = "0" * 64

        reject(self, self._mutate("changed-source-hash", mutate))

    def test_rejects_unsafe_source_snapshot_path(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            manifest["sources"][0]["snapshot_path"] = "../sources/v1-constants.bin"

        reject(self, self._mutate("unsafe-source", mutate))

    def test_rejects_changed_body_without_hash_update(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            arm = manifest["arms"][0]
            path = target / arm["body"]["path"]
            path.write_bytes(path.read_bytes() + b"tampered")

        reject(self, self._mutate("changed-body", mutate))

    def test_rejects_changed_body_with_updated_hash(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            arm = manifest["arms"][0]
            path = target / arm["body"]["path"]
            data = path.read_bytes() + b"tampered"
            path.write_bytes(data)
            arm["body"]["sha256"] = prompt_candidates.sha(data)
            arm["body"]["bytes"] = len(data)
            arm["body"]["chars"] = len(data.decode("utf-8"))
            arm["body"]["line_endings"] = prompt_candidates.endings(data.decode("utf-8"))

        reject(self, self._mutate("changed-body-hash", mutate))

    def test_rejects_missing_body(self) -> None:
        reject(self, copy_archive("missing-body", "BASE-V1-SPELLING.txt"))

    def test_rejects_unsafe_body_path(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            manifest["arms"][0]["body"]["path"] = "../outside.txt"

        reject(self, self._mutate("unsafe-body", mutate))

    def test_rejects_duplicate_arm_id(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            manifest["arms"][1]["arm_id"] = manifest["arms"][0]["arm_id"]

        reject(self, self._mutate("duplicate-arm", mutate))

    def test_rejects_duplicate_and_missing_routes(self) -> None:
        def duplicate(target: Path, manifest: dict) -> None:
            route = manifest["arms"][0]["routes"][0]
            manifest["arms"][0]["routes"] = [route, route]

        reject(self, self._mutate("duplicate-route", duplicate))

        def missing(target: Path, manifest: dict) -> None:
            manifest["arms"][0]["routes"] = []

        reject(self, self._mutate("missing-route", missing))

    def test_rejects_unknown_source(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            manifest["arms"][0]["source_id"] = "not-a-source"

        reject(self, self._mutate("unknown-source", mutate))

    def test_rejects_changed_selector_and_span(self) -> None:
        def markdown(manifest: dict) -> dict:
            return next(arm for arm in manifest["arms"]
                        if arm["extraction"]["kind"] == "md_quote")

        def selector(target: Path, manifest: dict) -> None:
            markdown(manifest)["extraction"]["args"][0] = "not a heading"

        reject(self, self._mutate("changed-selector", selector))

        def span(target: Path, manifest: dict) -> None:
            markdown(manifest)["extraction"]["source_span"]["start_line"] = 999999

        reject(self, self._mutate("changed-span", span))

    def test_rejects_blank_and_nul_body(self) -> None:
        def blank(target: Path, manifest: dict) -> None:
            arm = manifest["arms"][0]
            path = target / arm["body"]["path"]
            data = b"\n"
            path.write_bytes(data)
            arm["body"].update(sha256=prompt_candidates.sha(data), bytes=1,
                               chars=1, line_endings="LF")

        reject(self, self._mutate("blank-body", blank))

        def nul(target: Path, manifest: dict) -> None:
            arm = manifest["arms"][0]
            path = target / arm["body"]["path"]
            data = b"text\x00more"
            path.write_bytes(data)
            arm["body"].update(sha256=prompt_candidates.sha(data), bytes=len(data),
                               chars=len(data.decode("utf-8")), line_endings="none")

        reject(self, self._mutate("nul-body", nul))

    def test_rejects_changed_comparison(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            manifest["comparisons"][0]["text_equal"] = False

        reject(self, self._mutate("changed-comparison", mutate))

    def test_rejects_a_removed_arm_even_when_summary_and_coverage_agree(self) -> None:
        def mutate(target: Path, manifest: dict) -> None:
            manifest["arms"] = [a for a in manifest["arms"] if a["arm_id"] != "SOL-F1"]
            manifest["coverage"]["full"]["arm_ids"].remove("SOL-F1")
            manifest["summary"]["included_arms"] -= 1

        reject(self, self._mutate("missing-arm-consistent-summary", mutate))

    def test_required_baseline_pins_cannot_be_removed_or_relabelled(self) -> None:
        for replacement in ({"status": "not_pinned"}, {"status": "match", "expected_sha256": "0" * 64}):
            def mutate(target: Path, manifest: dict) -> None:
                arm = next(a for a in manifest["arms"] if a["arm_id"] == "BASE-V1-FULL")
                arm["pin"] = replacement

            reject(self, self._mutate("required-pin", mutate))


if __name__ == "__main__":
    unittest.main()
