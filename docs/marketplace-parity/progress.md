# Marketplace Parity Progress

Baseline commit: `7b89277` (`main`).

## Task Status

| Task | Status | Notes |
| --- | --- | --- |
| SDD Documentation (`docs/marketplace-parity/`) | Done | Approved by user |
| [01 — Official catalog and icons](tasks/01-official-catalog-and-icons.md) | Done | 18 official extensions + 17 icons + manifest validation tests |
| [02 — Preset marketplace sources](tasks/02-preset-marketplace-sources.md) | Done | `catalog/v3/marketplaces.json`, GitHub URL normalization, idempotent preset loader |
| [03 — Daemon icon and detail API](tasks/03-daemon-icon-and-detail-api.md) | Done | `GET /api/marketplace/icons/{file}` with strict filename allowlisting + icon resolution |
| [04 — Marketplace UI browse and categories](tasks/04-marketplace-ui-browse-and-categories.md) | Done | Modular `web/src/marketplace/`, logos, category chips, source filter, drill-down |
| [05 — Marketplace UI detail and setup](tasks/05-marketplace-ui-detail-and-setup.md) | Done | `detail.tsx` with live OAuth status, MCP tool probe, inputs/resources |
| [06 — Marketplace UI sources and install flow](tasks/06-marketplace-ui-sources-and-install-flow.md) | Done | Trust ack, post-install OAuth summary, inline `sources.tsx` preset & custom manager |
| [07 — Bundled workflow kits](tasks/07-bundled-workflow-kits.md) | Done | `catalog/packages/spec-cycle` (`schema_version = 2`), total 19 official catalog entries |
