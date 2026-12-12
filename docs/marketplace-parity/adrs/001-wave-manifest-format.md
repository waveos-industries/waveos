# ADR-001: WaveOS Extension Manifest Format for Official Catalog

Status: Proposed

## Context

CompozyOS official packages use `[resources.mcp_servers.<name>]` in `extension.toml` (`format: "compozy"`). WaveOS `crates/wave-core/src/extensions/wave_format.rs` already implements a strict, typed TOML manifest (`schema_version = 1 | 2`, `[[mcp_servers]]`, `[[inputs]]`, `[[skills]]`, `[[agents]]`, `[[loops]]`) used by `github`, `linear`, and `notion`.

## Decision

Convert all ported official packages under `catalog/packages/` to WaveOS's native `extension.toml` format (`format: "wave"`). Exclude `herdr-bridge` from the default WaveOS catalog because it relies on Compozy/herdr-specific lifecycle hooks not present in WaveOS.

## Alternatives Considered

- **Add a secondary Compozy TOML parser in `wave-core`**: increases parser surface area and maintenance burden for two overlapping TOML dialects.

## Consequences

- Every official package benefits from WaveOS's strict schema validation, compatibility checks (`requires_waveos`), and existing test suite without duplicating manifest parsing.
- Porting each package requires a small, one-time manifest translation from Compozy TOML to WaveOS TOML.
