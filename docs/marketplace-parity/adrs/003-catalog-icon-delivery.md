# ADR-003: Serving Official Catalog Icons from the Local Daemon

Status: Proposed

## Context

CompozyOS catalog entries reference icons via `https://raw.githubusercontent.com/compozy/compozy/main/catalog/icons/<file>`. Relying solely on external GitHub raw URLs breaks offline environments, leaks browsing requests, and prevents local catalog customizations from rendering icons.

## Decision

Store official SVG/PNG icons in `catalog/icons/` alongside `catalog/icons/sources.json`, reference them in `catalog/v3/extensions.json` using relative paths (`icons/<file>`), and serve them from the local daemon at `GET /api/marketplace/icons/{file}` with strict filename allowlisting (no path separators or `..`) and proper `image/svg+xml` / `image/png` content types. Remote entries with validated `https://` icon URLs remain supported.

## Consequences

- Official catalog icons render instantaneously and offline.
- Zero risk of path traversal due to strict single-segment filename validation and canonical directory confinement.
