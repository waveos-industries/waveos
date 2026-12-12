# Marketplace Parity Implementation Plan

Status: Drafted for review. Date: 2026-12-11.

## Delivery Order

Work is divided into seven sequential, independently verifiable tasks. Each task ends with green local gates before moving to the next.

| Phase | Task | Primary Scope | Verification Gate |
| --- | --- | --- | --- |
| 1 | [01-official-catalog-and-icons](tasks/01-official-catalog-and-icons.md) | `catalog/packages/*`, `catalog/icons/*`, `catalog/v3/extensions.json`, Rust catalog tests | `cargo test -p wave-core --test marketplace --test extensions` |
| 2 | [02-preset-marketplace-sources](tasks/02-preset-marketplace-sources.md) | `catalog/v3/marketplaces.json`, `crates/wave-core/src/marketplace/{source,service}.rs` | `cargo test -p wave-core --test marketplace` |
| 3 | [03-daemon-icon-and-detail-api](tasks/03-daemon-icon-and-detail-api.md) | `crates/wave-core/src/marketplace/`, `crates/wave-daemon/src/web/{mod,marketplace}.rs` | `make fmt lint test` |
| 4 | [04-marketplace-ui-browse-and-categories](tasks/04-marketplace-ui-browse-and-categories.md) | `web/src/marketplace/` split, logos, category pills, featured & category drill-down | `make web assets-check` |
| 5 | [05-marketplace-ui-detail-and-setup](tasks/05-marketplace-ui-detail-and-setup.md) | Extension detail panel, live MCP probe/tools, OAuth & secret management | `make web assets-check` |
| 6 | [06-marketplace-ui-sources-and-install-flow](tasks/06-marketplace-ui-sources-and-install-flow.md) | Trust dialog, post-install setup summary, inline Sources & Presets manager | `make web assets-check` |
| 7 | [07-bundled-workflow-kits](tasks/07-bundled-workflow-kits.md) | `catalog/packages/spec-cycle` (and `open-design`), `schema_version = 2` tests | `make verify` |

## Dependencies

- Task 2 builds on the catalog directory structure from Task 1.
- Task 3 exposes icons (Task 1) and preset metadata (Task 2) over the daemon HTTP API.
- Tasks 4, 5, and 6 build sequentially on the modular `web/src/marketplace/` architecture and Task 3's API contracts.
- Task 7 is independent of UI tasks (Tasks 4–6) once Task 1 is complete, and is sequenced last to keep core marketplace parity shipping first.

## Final Verification Gate

Before declaring parity complete:

1. `make verify` passes cleanly (`fmt`, `web-fmt`, `web-lint`, `web-typecheck`, `web-test`, `assets-check`, `lint`, `test`, `integration`, `hooks-check`, `build`).
2. `make knip` reports no new unused files or exports introduced under `web/src/marketplace/`.
3. Manual browser walkthrough in Dia verifies browse, category filter, icon rendering, extension detail, OAuth/input install flow, and preset toggling.
