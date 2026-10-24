# Workspace Archive — Stet

Updated 2026-10-24. Local reference and provenance only.

This directory preserves historical workspace materials created prior to the
2026-10-24 workspace consolidation that established `D:/Projects/Software/Stet`
as the unified repository root for Stet V2.

**Nothing in this directory is active implementation code, task state, or a
planning gate.** All contents are excluded from Git tracking by `.gitignore`
except this index file. Never stage, modify, or execute production workflows
from these directories.

---

## Directory Layout

```
archive/
├── README.md                 # This index (the only committed archive file)
├── stet-v1/                  # Preserved V1 source, legacy configs, dirty state, rewrite docs
└── workspace-2026-10-24/     # Migration evidence, bundles, and historical reviews
    ├── migration/            # Complete migration inventory, bundles, scripts, and logs
    ├── repositories/         # Original V2 repository metadata and ACL recovery files
    ├── v2-history/           # Untracked Gemini reviews, root handoffs, and task bases
    └── retired-artifacts/    # Obsolete dependencies and caches staged for recycling
```

---

## Archive Components

### 1. `stet-v1/`
Preserved copy of the original Stet V1 repository contents immediately prior
to consolidation (excluding `.git` and obsolete virtual environments/caches):
- Original V1 Python application code (`stet/`) and test suites (`tests/`).
- Legacy configuration, dirty working files, and uncommitted experiment state.
- Historical rewrite and std v2 planning documents.
- Nested historical V1 archive snapshots.

### 2. `workspace-2026-10-24/migration/`
Complete audit trail and recovery material for the 2026-10-24 consolidation:
- **Baseline inventories**: `before.jsonl.gz` (272,240 records across V1 and V2) and `before-summary.json`.
- **Repository bundles**: Verified full bundles `v1.bundle` (28 MB) and `v2.bundle` (7.7 MB) created with `--all`.
- **Git state captures**: `v1-head.txt`, `v2-head.txt`, `v1-refs.txt`, `v2-refs.txt`, `v1-status.txt`, `v2-status.txt`, and binary working patches.
- **Relocation execution**: `prepare.py`, `plan.py`, `move.ps1`, `verify.py`, generated movement manifests, and execution logs.
- **Profile backups**: Original unmodified `settings.json` and `settings.previous.json` from `.runtime/p3-desktop/` before llama.cpp server path re-basing.
- **Verification receipts**: Test logs (`frontend-tests.log`, `evaluation-tests.log`, `packaging-tests.log`, `prompt-authoring.log`, `prompt-roundtrip.log`) and `preservation-verification.json`.
- **Recycle safety proof**: `recycle-proof/retained-target/sentinel.txt` verifying Windows Recycle Bin operations do not follow or damage junction targets.

### 3. `workspace-2026-10-24/repositories/`
Preserved standalone repository artifacts:
- `v2.git/`: Git object store and metadata from the original `D:/Projects/Software/Stet v2/.git`.
- `v2-acl-recovery/`: Relocated from `D:/Projects/Software/Stet v2-acl-recovery`, containing the 2026-10-17 ACL backup manifests and PowerShell recovery scripts.

### 4. `workspace-2026-10-24/v2-history/`
Untracked historical V2 documents preserved outside the committed working tree:
- Gemini review dossiers: 28 review markdown files across `census/`, `reproducers/`, `review-1/`, `review-2/`, `review-3/`, and `verification/`.
- Superseded root handoff notes: `DEEPSEEK-HANDOFF-2026-10-20.md` and `DEEPSEEK-REVIEW-HANDOFF-2026-10-20.md`.
- Historical work tracking: `.todo_base.md`.

### 5. `workspace-2026-10-24/retired-artifacts/`
Staging area for obsolete build outputs, dependencies, and temporary data
authorized for deletion by the workspace owner to reclaim disk space.
Recycled via the Windows Recycle Bin PowerShell protocol:
- Obsolete V1 virtual environments, `Crashpad` metric dumps, and logs.
- Obsolete V2 build cache (`target/`), test scratch directories, and spike run dumps.

---

## Authority & Usage Rules

1. **Read-only reference**: Material here serves only to trace provenance or inspect historical V1 behavior.
2. **Never commit**: Files outside `archive/README.md` must remain gitignored.
3. **No active development**: All current work proceeds exclusively from the active workspace root (`D:/Projects/Software/Stet`) using documents catalogued in `docs/DOCUMENT-MAP.md`.
