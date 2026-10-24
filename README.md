# Stet V2

Start here: [docs/README.md](docs/README.md) is the single implementation entry point.
Every Markdown file in this workspace — active, evidence, code-level, archived and
local-only — is catalogued in the [document map](docs/DOCUMENT-MAP.md).

Looking for a specific fact rather than a file? The [semantic index](docs/SEMANTIC-INDEX.md)
searches this workspace's code and documents locally, so a session can retrieve the two
documents that answer a question instead of reading the tree:

```bat
.semantic-index\search.cmd "what does package 5 deliver and what is its exit evidence" --task search
```

Current work and next step: [STATUS](docs/STATUS.md). Short task list: [TODO](docs/TODO.md).

Phases 0–2 are closed at probe scope with the existing paste path and library reuse; recorded limitations carry into the product work. Production phases follow in [the implementation plan](docs/IMPLEMENTATION-PLAN.md). Use [the reuse strategy](docs/REUSE-STRATEGY.md) for component choices and retain the approved [Proof Workbench](docs/design/ui-draft-proof-workbench.html).

Phase 3 has an [application host under qualification](crates/stet-desktop/README.md) connecting local model setup, fresh native capture, completed review, real clipboard Copy and one Replace attempt. [Current journey work](docs/evidence/p3-journey-2026-10-03.md) tracks verification; the earlier [foundation evidence](docs/evidence/p3-foundation-2026-10-03.md) remains historical.

From this root, build with `cargo build --release --workspace --locked`, then publish that build with `tools/release/publish-build.ps1` and run the build `dist/current.json` names: `dist/<build-id>/stet-v2-desktop.exe` with `stet-v2-uia.exe`, `stet-v2-clipboard.exe` and `stet-v2-update.exe` beside it. `target/release` is build output, not a release, and a published build directory is never rebuilt in place. Run `cargo test --workspace --locked` and `cargo clippy --workspace --all-targets --locked -- -D warnings` for the root gates. Tauri remains a candidate until its interaction gates pass. Debug development data stays under `.runtime`; release data uses `%LOCALAPPDATA%/Stet/V2`. Verification overrides require `STET_VERIFY=1`. V1 import is explicitly selected and consented; startup never discovers a personal V1 profile. The [2026-10-18 review](docs/evidence/rewrite-review-2026-10-18.md) separates repaired defects from the unfinished package exits.

## Documentation layout

| Path | Contents |
|---|---|
| [docs/](docs/README.md) | Active procedure, state, plan, amendments, reuse policy, contracts, dated evidence and the archive |
| [.semantic-index/](.semantic-index/README.md) | Local semantic index of code and documents (gitignored build products; query with `search.cmd`, refresh with `rebuild.cmd`) |
| [crates/](crates/stet-desktop/README.md) | Production composition: `stet-core`, `stet-engine`, `stet-native`, `stet-uia`, `stet-wire`, `stet-store`, `stet-update`, `stet-import`, `stet-desktop` |
| [crates/stet-native-tests/](crates/stet-native-tests/README.md) | Native orchestration and clipboard regression tests driving the real `stet-native` path (`cargo test -p stet-native-tests`) |
| [spikes/](spikes/p0-native/README.md) | Packages 1 and 2 probes, the Package 3 shell candidate and their evidence |
| [docs/evidence/](docs/evidence/) | Verification reports, review records, audits and consolidation evidence |
| [archive/](archive/README.md) | Local reference archive: V1 source/profile preservation, migration records, historical reviews |
| [docs/archive/](docs/archive/README.md) | Superseded documents. Provenance only, never instructions |

Nothing in `docs/archive/` is a task list, a gate or a current instruction. The 2026-09-30
consolidation moved and re-pointed documents; it deleted none. The original rewrite plan
and its forty audits survive intact under
`docs/archive/2026-09-30-consolidation/reference/rewrite/` — superseded in authority,
retained as evidence.
