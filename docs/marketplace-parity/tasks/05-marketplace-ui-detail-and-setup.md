# Task 05: Marketplace UI — Extension Detail Panel and Live Setup

## Goal

Provide a dedicated extension detail panel/view matching CompozyOS's detail experience for both catalog entries and installed extensions.

## Scope & Files

- Create `web/src/marketplace/detail.tsx`:
  - Header with brand logo, name, version, tier badge, source attribution, and primary action (Install / Enable / Disable / Uninstall).
  - Description and trust/permission summary.
  - Declared MCP servers list showing transport (`http` / `stdio`), endpoint or command, live OAuth connection status with Connect/Disconnect buttons, and Probe action displaying discovered MCP tools.
  - Required inputs/secrets status with Reconfigure secrets trigger.
  - Declared skills, agents, and loops inventory.
- Wire clicking any catalog card or installed item to open the detail panel without leaving the Marketplace view.

## Acceptance Criteria

- Clicking any extension opens its detail view with complete metadata and live status.
- OAuth connect/disconnect, MCP tool probe, secret reconfiguration, enable/disable, and uninstall all work directly from the detail view.
- `make web assets-check` passes.
