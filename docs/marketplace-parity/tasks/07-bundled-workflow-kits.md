# Task 07: Bundled Workflow Kits (`schema_version = 2`)

## Goal

Port CompozyOS's high-value workflow kits (`spec-cycle` and, where compatible, `open-design`) as official `schema_version = 2` WaveOS extension packages.

## Scope & Files

- Inspect `/Users/felipsbreno/www/compozy/extensions/spec-cycle` and `/Users/felipsbreno/www/compozy/extensions/open-design` to map their skills, agents, and loops into WaveOS `schema_version = 2` `extension.toml` declarations.
- Add `catalog/packages/spec-cycle/` (and `open-design` if self-contained without Go runtime hooks) and register them in `catalog/v3/extensions.json`.
- Add integration tests in `crates/wave-core/tests/extensions.rs` verifying installation and exposure of declared agents, skills, and loops.

## Acceptance Criteria

- Ported workflow kit(s) validate under `wave_format::load` with `schema_version = 2`.
- Installing the kit exposes its skills, agents, and loops in the active profile.
- `make verify` passes cleanly.
