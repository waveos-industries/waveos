# Task 04: Marketplace UI — Modular Browse, Brand Logos, and Categories

## Goal

Refactor `web/src/marketplace.tsx` into modular components under `web/src/marketplace/` and upgrade browsing with brand logos, category filtering, Featured shelf, and category drill-down.

## Scope & Files

- Split `web/src/marketplace.tsx` into `web/src/marketplace/`:
  - `index.tsx` (top-level page & tab orchestration)
  - `logo.tsx` (`MarketplaceLogo` rendering SVG/PNG icons with clean fallback monogram)
  - `browse.tsx` (search bar, category pills, source filter, Featured shelf, category sections, category drill-down with pagination)
  - `card.tsx` (entry card with logo, tier badge, category, source badge, description, status/install CTA)
- Update `web/src/types.ts` for `icon` and preset metadata on `CatalogEntry` / `MarketplaceSource`.
- Update `web/src/styles.css` with polished CompozyOS-inspired card, logo, category chip, and shelf styles.

## Acceptance Criteria

- All 18 official extensions render with their brand logos and categories.
- Users can filter by category (`All`, `Featured`, `Development`, `Productivity`, `Data`, `Research`, `Finance`), filter by source, and drill down into a full category list.
- `make web assets-check` passes with 0 `oxlint` warnings and 0 `oxfmt` diffs.
