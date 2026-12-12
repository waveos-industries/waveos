# Task 01: Official Catalog Packages and Brand Icons

## Goal

Bring WaveOS's official catalog (`catalog/`) to parity with CompozyOS by porting all 15 platform-compatible official packages and all 16 brand icons.

## Scope & Files

- Add WaveOS-format `extension.toml` packages under `catalog/packages/`:
  - Hosted MCP + OAuth: `airtable`, `atlassian`, `calcom`, `cloudflare`, `gitlab`, `posthog`, `sentry`, `stripe`, `supabase`
  - Stdio MCP: `brave-search`, `context7`, `grafana`, `playwright`, `postgres`
  - Skills: `repository-orientation` (including `skills/` markdown assets)
- Copy official brand icons (SVG/PNG) and `sources.json` into `catalog/icons/`.
- Update `catalog/v3/extensions.json` to include all 18 entries (existing 3 + 15 new), with `icon`, `inputs`, `tier: "official"`, `format: "wave"`, and `x-compozy: { category, featured }`.
- Add/update tests in `crates/wave-core/tests/marketplace.rs` and `crates/wave-core/tests/extensions.rs` to validate every package manifest in `catalog/packages/` and verify catalog browsing across all 5 categories (`development`, `productivity`, `data`, `research`, `finance`).

## Acceptance Criteria

- Every entry in `catalog/v3/extensions.json` points to an existing package directory and icon file.
- Every `extension.toml` under `catalog/packages/` parses cleanly via `wave_format::load`.
- `cargo test -p wave-core --test marketplace --test extensions` passes.
