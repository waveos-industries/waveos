# ADR-004: Modular Marketplace UI Architecture

Status: Proposed

## Context

`web/src/marketplace.tsx` is currently a single 800-line component (`react-doctor` already flags it for high control-flow complexity and giant component size). Adding category browsing, brand logos, an extension detail panel, trust confirmation, post-install setup guidance, and inline source management into one file would severely degrade maintainability.

## Decision

Refactor `web/src/marketplace.tsx` into a cohesive directory `web/src/marketplace/` with dedicated modules (`index.tsx`, `types.ts`, `logo.tsx`, `browse.tsx`, `detail.tsx`, `install-dialog.tsx`, `sources.tsx`), keeping each component small, React Compiler–friendly, and passing `oxlint --deny-warnings`, `oxfmt --check`, and `knip`.

## Consequences

- Clean separation of concerns matching CompozyOS's modular marketplace structure without introducing unnecessary framework dependencies.
- Easier incremental implementation and testing across Tasks 4, 5, and 6.
