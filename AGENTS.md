# Working in Stet

- Start with the [engineering guide](docs/README.md) and [current status](docs/STATUS.md). Consult the [implementation plan](docs/IMPLEMENTATION-PLAN.md), [desktop UI contract](crates/stet-desktop/UI-CONTRACT.md), and [open work](docs/TODO.md) for the surface you are changing.
- For desktop incidents, identify the running executable and the staged build separately. Record the desktop and helper identities and tie test results to the copy that ran. The [build layout](dist/README.md) and [private desktop smoke](tools/verify/README.md) cover local verification. The [owner checklist](docs/OWNER-VERIFICATION.md) covers physical acceptance.
- Use Codebase Memory project `D-Projects-Software-Stet` for symbol relationships and egindex corpus `stet` for conceptual searches over code and Markdown. Open the matching checkout file and check its date and authority before using a result. [Retrieval and refresh commands](docs/SEMANTIC-INDEX.md).
- Keep working plans in `.planning/` and raw local evidence in `.runtime/`. Save evidence that needs to survive a fresh checkout under `docs/evidence/` and link it from the [document map](docs/DOCUMENT-MAP.md).
