# Marketplace Parity Specification

Status: Drafted for review. Date: 2026-12-11.

## 1. Current-State Gap Analysis

WaveOS already implements core extension primitives (`oauth.rs`, `hosted_mcp.rs`, `runtime_mcp.rs`, `mcp_probe.rs`, `secrets.rs`, `wave_format.rs`, `marketplace/source.rs`, `marketplace/service.rs`). The gaps relative to CompozyOS are:

| Area | WaveOS (`7b89277`) | CompozyOS Reference | Gap |
| --- | --- | --- | --- |
| Official catalog | 3 packages (`github`, `linear`, `notion`) in `catalog/v3/extensions.json` | 18 packages in `catalog/v3/extensions.json` across 5 categories | Missing 15 packages (`airtable`, `atlassian`, `brave-search`, `calcom`, `cloudflare`, `context7`, `gitlab`, `grafana`, `playwright`, `postgres`, `posthog`, `repository-orientation`, `sentry`, `stripe`, `supabase`; `herdr-bridge` excluded by default as Compozy/herdr-specific) |
| Brand icons | None | 16 SVG/PNG icons in `catalog/icons/` + entry `icon` field | No icon files, no HTTP icon endpoint, no icon rendering in UI |
| Marketplace presets | Only `waveos-catalog` auto-registered in `ensure_local_catalog` | `catalog/v3/marketplaces.json` with `claude-plugins-official` (on), `compozy-plugins` (on), `openai-codex` (off) | No preset catalog loader; `source.rs` only parses `github:owner/repo` and does not normalize `https://github.com/owner/repo` |
| Browse & categories | Single search input + flat sections in `web/src/marketplace.tsx` | Featured shelf, category pills/drill-down, source badges, brand logos | No category filter/view, no brand logos, no source attribution badges |
| Extension detail | Inline cards under Installed tab only | Dedicated detail view: description, trust facts, live MCP server status, probed tools, OAuth/secret setup, declared skills/agents/loops | No detail view for catalog or installed extensions; no live MCP probe/setup checklist in detail |
| Install & setup flow | Simple modal for inputs | Trust warning dialog (community/unverified) -> input form -> post-install setup summary (OAuth / missing secrets) | Missing trust confirmation step and post-install setup guidance |
| Source management | Hidden in Settings page | Inline "+ Add marketplace" dialog, preset toggles, per-source refresh & error state inside Marketplace | Users must leave Marketplace to manage sources or enable presets |
| Bundled workflow kits | `schema_version = 2` supports `agents` and `loops`, no kits packaged | `extensions/spec-cycle` and `extensions/open-design` | No official v2 kits packaged in `catalog/packages/` |

## 2. Functional Requirements

### FR-1: Official Extension Catalog & Brand Icons
1. `catalog/packages/` shall contain WaveOS-format (`extension.toml`) packages for all 17 platform-compatible official extensions:
   - **Hosted MCP + OAuth (11)**: `airtable`, `atlassian`, `calcom`, `cloudflare`, `gitlab`, `linear`, `notion`, `posthog`, `sentry`, `stripe`, `supabase` (with `project_ref` input).
   - **Stdio MCP (5)**: `brave-search` (`npx`), `context7` (`npx`), `github` (`docker`), `grafana` (`uvx`), `playwright` (`npx`), `postgres` (`npx`).
   - **Skills (1)**: `repository-orientation` (bundled skill markdown files).
2. `catalog/icons/` shall contain the 16 official brand icons (SVG/PNG) with attribution metadata in `catalog/icons/sources.json`.
3. `catalog/v3/extensions.json` shall declare all entries with `entry_id`, `name`, `description`, `version`, `artifact_url`, `tier: "official"`, `format: "wave"`, `icon`, `inputs` (when required), and `x-compozy: { category, featured }`.
4. Every package in `catalog/packages/` shall pass `wave-core` manifest parsing and validation tests.

### FR-2: Preset External Marketplaces
1. `catalog/v3/marketplaces.json` (`manifest_version: 3`) shall define built-in presets:
   - `claude-plugins-official` (`github:anthropics/claude-plugins-official`, `default: "on"`)
   - `compozy-plugins` (`https://github.com/compozy/plugins`, `default: "on"`)
   - `openai-codex` (`github:openai/codex`, `default: "off"`)
2. `Store::ensure_local_catalog` shall read `catalog/v3/marketplaces.json` when present and register missing presets with `SourceKind::Preset` and their configured `default` enabled state, without overwriting user-modified toggle states on subsequent startups.
3. `marketplace::source::resolve_remote_url` shall normalize `https://github.com/<owner>/<repo>` (in addition to `github:<owner>/<repo>`) to `.claude-plugin/marketplace.json` and preserve safe endpoint validation (`validate_endpoint`).
4. Preset refresh failures (e.g., offline startup) must be recorded in `marketplace_catalog_state` as stale/error without failing daemon boot.

### FR-3: Daemon HTTP API & Icon Serving
1. `GET /api/marketplace/icons/{file}` shall safely serve icons from `catalog/icons/` (strict filename validation, no path traversal, correct `Content-Type` for `.svg` and `.png`, immutable/short cache headers).
2. `CatalogEntry` (Rust & TypeScript) shall expose an optional `icon` field resolved cleanly for both local catalog icons (`/api/marketplace/icons/<file>`) and validated remote HTTPS icon URLs.
3. `GET /api/marketplace/entries/{source}/{entry_id}` shall return full entry details including resolved `icon`, `inputs`, `tier`, `category`, `featured`, and installation status for the active profile.
4. `GET /api/marketplace` shall continue supporting `q`, `category`, `source`, `tier`, `limit`, and `offset` so category drill-down and source filtering work server-side.

### FR-4: Marketplace Web UI Parity
The frontend under `web/src/marketplace/` (split from the monolithic `web/src/marketplace.tsx` into focused, React Compiler–compliant modules) shall provide:
1. **Browse view**:
   - Search bar + category filter chips (`All`, `Featured`, `Development`, `Productivity`, `Data`, `Research`, `Finance`) + source filter.
   - Brand logo component (`MarketplaceLogo`) rendering official SVG/PNG icons with clean fallback monograms.
   - Cards displaying logo, name, tier badge, category, short description, source label, and Installed / Needs Setup / Install action button.
   - Category drill-down ("View all") with pagination.
2. **Extension detail panel/view**:
   - Opens for any catalog or installed extension without leaving the Marketplace context.
   - Displays full metadata, trust tier & warnings, declared MCP servers (transport, endpoint/command, live probe status & discovered tools), OAuth connect/disconnect controls, required inputs/secrets status, and declared skills/agents/loops.
   - Provides Enable/Disable, Reconfigure secrets, Probe tools, and Uninstall actions.
3. **Guided Install & Trust Flow**:
   - Non-official tiers (`community`, `unverified`) require explicit confirmation in a trust dialog before installation.
   - Extensions declaring `inputs` open a typed input form (secret inputs masked, `default_env` hints shown).
   - Post-install summary highlights immediate next steps (e.g., "Connect OAuth" button for hosted MCP servers).
4. **Inline Source & Preset Management**:
   - "Sources" tab or drawer inside Marketplace listing built-in presets (with one-click enable/disable toggles), the local official catalog, and custom sources.
   - "+ Add source" dialog accepting `github:owner/repo`, `https://github.com/owner/repo`, HTTPS feed URLs, or local paths, plus per-source Refresh and Remove actions with error diagnostics.

### FR-5: Bundled Workflow Kits (Phase 5)
1. Port `spec-cycle` (and optionally `open-design`) as `schema_version = 2` WaveOS extension packages under `catalog/packages/` with their agents, skills, and loops declarations.
2. Validate end-to-end installation and resource exposure through `wave-core` tests.

## 3. Non-Functional Requirements

- **Security**: No `unsafe` Rust code; no path traversal in icon serving or archive extraction; remote URLs validated through `validate_endpoint`; secrets never logged or persisted in plaintext outside `secrets.rs`.
- **Lint & Compiler compliance**: All Rust code passes `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`. All TypeScript/React code passes `oxfmt --check`, `oxlint --deny-warnings`, `tsc --noEmit`, and `bun test`.
- **Embedded assets**: Every `web/` change rebuilds `crates/wave-daemon/assets/` via `make web` so `make assets-check` passes.
- **Offline resilience**: Local catalog and icons work with zero network access; unreachable external presets degrade gracefully to cached/stale state.
