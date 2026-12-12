# Task 06: Marketplace UI — Guided Install Flow and Inline Source Manager

## Goal

Complete UI parity by adding explicit trust confirmation, post-install setup summary, and inline marketplace source/preset management inside the Marketplace page.

## Scope & Files

- Create `web/src/marketplace/install-dialog.tsx`:
  - Trust confirmation step for `community` and `unverified` extensions before installation.
  - Typed input/secret form with `default_env` hints.
  - Post-install setup summary highlighting immediate next actions (e.g., OAuth connect button when the installed extension declares OAuth MCP servers).
- Create `web/src/marketplace/sources.tsx`:
  - Dedicated "Sources" tab/drawer inside Marketplace displaying built-in presets (`claude-plugins-official`, `compozy-plugins`, `openai-codex`) with one-click enable/disable toggles, entry counts, last refresh/error status, and individual Refresh buttons.
  - "+ Add source" dialog supporting `github:owner/repo`, `https://github.com/owner/repo`, HTTPS feed URLs, and local paths, plus Remove for custom sources.

## Acceptance Criteria

- Installing a non-official extension requires explicit trust confirmation.
- Installing an OAuth extension surfaces an immediate "Connect OAuth" CTA upon completion.
- Users can toggle presets, add custom sources, refresh individual sources, and remove custom sources directly from the Marketplace.
- `make web assets-check` passes.
