# Marketplace Parity with CompozyOS

Status: Drafted for review on 2026-12-11. Implementation pending user approval.

Baseline: `main` at `7b89277`.

## Review order

1. [Technical specification](spec.md): scope, gap analysis, contracts, and acceptance criteria.
2. [Architecture decisions](adrs/README.md): rationale, alternatives, and trade-offs.
3. [Implementation plan](plan.md): delivery phases, dependencies, and verification gates.
4. [Task index](tasks/README.md): atomic implementation units with concrete file targets and tests.
5. [Progress log](progress.md): live status and verification evidence per task.

## Intended outcome

WaveOS users get the same rich Marketplace experience and tool ecosystem available in CompozyOS:

- All official catalog extensions (Hosted MCP + OAuth, Stdio MCP via `npx`/`uvx`/`docker`, and curated skills) with official brand icons across categories (`development`, `productivity`, `data`, `research`, `finance`).
- Pre-configured external plugin marketplace presets (`claude-plugins-official`, `compozy-plugins`, `openai-codex`) loaded from `catalog/v3/marketplaces.json` and manageable directly from the UI and CLI.
- A modular, CompozyOS-grade Marketplace UI featuring brand logos, Featured & Category shelves, category drill-down, a full extension detail drawer/panel (live MCP status, probed tools, OAuth & secret controls, declared resources), guided trust & install dialogs, and inline marketplace source management.
- Optional bundled workflow kits (`spec-cycle`, `open-design`) delivered as `schema_version = 2` WaveOS extension packages.

## Reference baseline

Inspected local CompozyOS checkout at `/Users/felipsbreno/www/compozy`:

- Official catalog: `catalog/v3/extensions.json`, `catalog/v3/marketplaces.json`, `catalog/packages/*`, `catalog/icons/*`.
- Backend marketplace & plugin sources: `internal/marketplace/*`, `internal/marketplace/pluginsource/*`.
- Frontend Marketplace & Extensions systems: `web/src/systems/marketplace/*`, `web/src/systems/extensions/*`.
- Bundled workflow kits: `extensions/spec-cycle`, `extensions/open-design`.

## Completion boundary

This specification targets full functional parity for local-first WaveOS (Rust daemon + CLI + embedded React 19 web UI). Compozy Cloud billing, remote hosted computer routing, and Go-specific tooling are explicitly out of scope.
