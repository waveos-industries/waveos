## What & why

Describe the change, why it is needed, and link the related issue (or write `No issue: <reason>`).

## How you verified it

List the concrete commands (`make verify`, `make web`, `cargo test`, etc.) and their results. For UI changes, attach screenshots or describe the manual checks performed.

## Impact

Note any impact on CLI flags, daemon HTTP/IPC APIs, SQLite schema, embedded web assets, or release notes (`.release-notes/`). Write `N/A` where not applicable.

---

- [ ] Relevant local checks pass (`make verify` or focused subset)
- [ ] New or changed behavior is covered by tests, or I explained above why not
- [ ] Embedded assets were rebuilt (`make web`) if `web/` changed
- [ ] Release-note fragment added under `.release-notes/` (or docs-only change)
