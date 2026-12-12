# ADR-002: Preset External Marketplace Sources via `catalog/v3/marketplaces.json`

Status: Proposed

## Context

CompozyOS ships `catalog/v3/marketplaces.json` to pre-register curated external plugin marketplaces (`claude-plugins-official`, `compozy-plugins`, `openai-codex`) with explicit `default: "on" | "off"` toggles. WaveOS already supports `SourceKind::Preset` and `.claude-plugin/marketplace.json` parsing in `crates/wave-core/src/marketplace/source.rs`, but only auto-registers `waveos-catalog`.

## Decision

Adopt `catalog/v3/marketplaces.json` (`manifest_version: 3`) and load it in `Store::ensure_local_catalog`. Register presets idempotently (inserting missing presets with their `default` enabled state while preserving existing user toggle states). Extend `resolve_remote_url` to normalize both `github:<owner>/<repo>` and `https://github.com/<owner>/<repo>` to `.claude-plugin/marketplace.json`.

## Consequences

- Users immediately gain access to official Claude Code and Compozy plugin ecosystems out of the box, with OpenAI Codex one toggle away.
- Offline or rate-limited preset refreshes fail soft into stale cache metadata without blocking daemon startup.
