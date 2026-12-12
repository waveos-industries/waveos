# Task 03: Daemon Icon Delivery and Enriched Entry API

## Goal

Expose official catalog icons safely over HTTP and include resolved icon metadata in marketplace API responses.

## Scope & Files

- Update `crates/wave-core/src/marketplace/mod.rs`, `source.rs`, and `service.rs`:
  - Add `icon: String` (or `Option<String>`) to `CatalogEntry` (or resolve cleanly in payload + struct) mapping local `icons/<file>` paths to `/api/marketplace/icons/<file>` and preserving validated `https://` icon URLs.
- Update `crates/wave-daemon/src/web/mod.rs` and `crates/wave-daemon/src/web/marketplace.rs`:
  - Add `GET /api/marketplace/icons/{file}` route serving files from `<root>/catalog/icons/` with strict filename validation (`[a-z0-9._-]+`, no `/`, `\`, or `..`, only `.svg` and `.png` allowed) and proper `Content-Type` + cache headers.
  - Ensure `GET /api/marketplace/entries/{source}/{entry_id}` returns full entry metadata including resolved icon URL and inputs.
- Add Rust tests covering valid SVG/PNG icon serving, 404 on missing files, and 400/404 rejection of traversal attempts.

## Acceptance Criteria

- `GET /api/marketplace/icons/github.svg` returns `200 OK` with `image/svg+xml`.
- `GET /api/marketplace/icons/supabase.png` returns `200 OK` with `image/png`.
- Traversal inputs (e.g., `../Cargo.toml`) are rejected.
- `make fmt lint test` passes.
