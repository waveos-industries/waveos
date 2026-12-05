# Implementation Tasks

Status: All eight tasks implemented locally; external runner/settings evidence remains pending. Follow [plan.md](../plan.md) and [spec.md](../spec.md). Each implementation edit ends at a user review checkpoint; no implementation is authorized by creating these tasks.

| Task | Depends on | Status |
| --- | --- | --- |
| [01-canonical-commands](01-canonical-commands.md) | None | Local verification complete |
| [02-husky-installation](02-husky-installation.md) | 01 | Local verification complete |
| [03-commit-hooks](03-commit-hooks.md) | 02 | Local verification complete |
| [04-pre-push](04-pre-push.md) | 01, 02 | Local verification complete |
| [05-ci](05-ci.md) | 01, 03, 04 | Local verification complete |
| [06-release-notes](06-release-notes.md) | 01, 05 | Local verification complete |
| [07-release-rehearsal](07-release-rehearsal.md) | 05, 06 | Local verification complete |
| [08-publication-and-docs](08-publication-and-docs.md) | 07 | Local verification complete |

Record commands/results in each task when executed. Do not infer success from document creation. These tasks are local Markdown artifacts; no Compozy task CLI or external tracker is configured or claimed.
