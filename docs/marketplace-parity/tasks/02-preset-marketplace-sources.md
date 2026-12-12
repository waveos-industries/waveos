# Task 02: Preset External Marketplace Sources

## Goal

Ship and auto-register CompozyOS's curated external plugin marketplace presets (`claude-plugins-official`, `compozy-plugins`, `openai-codex`) with full GitHub URL support.

## Scope & Files

- Create `catalog/v3/marketplaces.json` (`manifest_version: 3`) declaring:
  - `claude-plugins-official` (`github:anthropics/claude-plugins-official`, `default: "on"`)
  - `compozy-plugins` (`https://github.com/compozy/plugins`, `default: "on"`)
  - `openai-codex` (`github:openai/codex`, `default: "off"`)
- Update `crates/wave-core/src/marketplace/source.rs`:
  - Normalize `https://github.com/<owner>/<repo>` (with optional trailing slash or `.git`) to `.claude-plugin/marketplace.json`, matching `github:<owner>/<repo>`.
  - Add strict decoder for `catalog/v3/marketplaces.json` (`PresetEntry`, `PresetDocument`).
- Update `crates/wave-core/src/marketplace/service.rs`:
  - In `Store::ensure_local_catalog`, read `catalog/v3/marketplaces.json` if present and idempotently register missing presets with `SourceKind::Preset` and their configured `default` enabled state without overriding existing user toggles.
  - Refresh enabled presets on best-effort basis so offline startup never fails.
- Add unit and integration tests in `crates/wave-core/tests/marketplace.rs`.

## Acceptance Criteria

- Starting a fresh store with `catalog/` registers `waveos-catalog` plus all 3 presets with expected enabled states.
- Re-running `ensure_local_catalog` preserves user-disabled/enabled presets.
- `resolve_remote_url` accepts both `github:owner/repo` and `https://github.com/owner/repo`.
- `cargo test -p wave-core --test marketplace` passes.
