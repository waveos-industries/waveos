# App Connections Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Expose authenticated app tools to selected agents through explicit, inspectable connection bindings.

**Architecture:** Connection is profile-scoped account access, separate from extension installation. Bind a connection to an installed MCP server and expose only selected connections to an agent. Version 1 uses MCP stdio/HTTP and existing OAuth or environment-backed authentication. Pilot GitHub read access through an available MCP server, verifying its current tool/auth contract before implementation. If the selected server is unavailable, choose another real provider during plan review rather than pretending a fixture proves integration.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Agent Definitions and existing profiles/extensions; durable automation is required only for app-triggered work.

## Current behavior and evidence

Extension manifests already describe MCP transport and OAuth metadata. oauth.rs handles OAuth state and token metadata. secrets.rs uses macOS Keychain; non-macOS persistent secret writes are unsupported and environment bindings are the existing alternative.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/extension/manifest.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/extension/manifest.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/connections.rs
- Modify crates/wave-core/src/extensions/oauth.rs, secrets.rs, runtime.rs and mcp_probe.rs as required by traced integration
- Modify crates/wave-core/src/agents.rs and extensions/registry.rs
- Create crates/wave-daemon/src/web/connections.rs and web/src/connections.tsx
- Extend crates/wave-core/tests/extensions.rs and add connections tests

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add connections(profile_id, id, extension_id, server_name, auth_mode, status, scopes, credential_ref, revision). Store metadata and references only. Derive connected status from credential availability and bounded tool discovery, not installation alone. States: disconnected, connecting, connected, expired, degraded and unsupported. Disconnect immediately blocks new calls and removes local credentials where supported.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

ConnectionService::inspect(profile_id: &str, id: &str) -> Result<ConnectionStatus>; ConnectionService::bind(request: ConnectionBinding) -> Result<Connection>; ConnectionService::disconnect(profile_id: &str, id: &str) -> Result<()>; ConnectionService::tools(profile_id: &str, id: &str) -> Result<Vec<ConnectedTool>>. Credential material stays inside the existing secret/OAuth boundary.

All service operations performing I/O are asynchronous. Use the crate's Result/Error model and strongly typed records. IDs are validated at public boundaries; authorization is checked again in the owning mutation. HTTP, CLI and IPC adapters consume these services rather than reproducing business rules.

## Global constraints

- Read the roadmap and this plan before implementation. Proposed interfaces and defaults require plan approval; they describe the intended contract, not existing APIs.
- Implement natively in small reviewable changes. After each change, report files, behavior, verification and the next step, then wait for the user's approval. Do not dispatch subagents or commit automatically.
- User instructions override skill defaults. No source comments/doc comments unless requested. No unsafe code, unwrap or expect in production; preserve workspace lints and toolchain requirements.
- Preserve local-first SQLite ownership, explicit verification argv, workspace confinement, approval boundaries and integer budget accounting.
- Secrets belong in the existing supported credential backend or environment references. Never add plaintext fallback, secrets to fixtures, command text, logs, snapshots or versioned files.
- Register schema changes in migrations.rs. Allocate the next migration number at implementation time; plans are sequential and must not all claim migration 006.
- Existing CLI/HTTP behavior stays compatible through adapters. Add new lifecycle fields without silently changing existing task meanings.
- New Rust modules must be registered in lib.rs. New HTTP routes must retain the existing authentication/admission guards.
- Run tests at the layer that observes the invariant; reuse existing suites and fixtures. Add no tests that merely assert file layout or mirror implementation.

## Implementation workflow

Use [the skill guide](2026-12-04-agent-platform-skills.md) to load relevant skills when the owning task begins. Use `superpowers:executing-plans` for native execution after approval; a skill suggesting delegation does not authorize delegation. Each task below is a review checkpoint, and each code change within it still follows the user's small-step approval rule.

For each task: add or adapt the named behavioral tests, demonstrate the relevant failure when practical, implement the smallest coherent change, run focused verification, and stop for review. Resolve any newly discovered contract conflict by updating the plan before dependent implementation.

## Review focus

- connection_scope_isolated: a second profile cannot discover or use a first profile's connection; malformed binding does not start a subprocess.
- refresh_and_disconnect_race: disconnect wins over in-flight refresh; state mismatch fails; unavailable Keychain never falls back to plaintext.
- unbound_connection_unavailable: agent cannot access an unbound server; scope downgrade blocks newly forbidden calls; diagnostics omit tokens.
- pilot_integration: actual connection discovers expected tools and completes an authorized read; expired access shows reconnect guidance. Fixture tests alone are labeled contract evidence.
- Recovery boundary: Disconnect cannot recall completed remote actions, and provider revocation is best-effort where supported. Do not expose OAuth credentials through ACP payload logs, snapshots or tool errors.

## Skills for this feature

- `security-audit`: load when the related task begins; see the skill guide for scope and cautions.
- `llm-security`: load when the related task begins; see the skill guide for scope and cautions.
- `mcp-builder`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.
- `ui-craft`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Unify connection metadata

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Trace existing OAuth and MCP lifecycle/tests, add profile-scoped connection records and migrate references without copying secret values.

- [x] Add or adapt behavioral coverage: connection_scope_isolated: a second profile cannot discover or use a first profile's connection; malformed binding does not start a subprocess.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Implement authentication lifecycle

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Reuse state, PKCE, refresh and secret handling; serialize refresh per credential reference; surface unavailable storage explicitly on non-macOS.

- [x] Add or adapt behavioral coverage: refresh_and_disconnect_race: disconnect wins over in-flight refresh; state mismatch fails; unavailable Keychain never falls back to plaintext.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Expose selected tools to agents

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Resolve agent connection bindings, enforce availability and tool restrictions, and distinguish adapter-owned MCP calls from WaveOS-hosted tool calls.

- [x] Add or adapt behavioral coverage: unbound_connection_unavailable: agent cannot access an unbound server; scope downgrade blocks newly forbidden calls; diagnostics omit tokens.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Deliver the pilot and UI

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Add connect/status/disconnect UI and CLI/API parity, then exercise read-only provider discovery and one bounded read against the real pilot account with authorization.

- [ ] Add or adapt behavioral coverage: pilot_integration: actual connection discovers expected tools and completes an authorized read; expired access shows reconnect guidance. Fixture tests alone are labeled contract evidence.
- [ ] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [ ] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

## Verification and completion

- [ ] Every acceptance scenario above is covered by an appropriate domain, integration or public-interface check.
- [x] Run `cargo test -p wave-core --locked` for core changes, `cargo test -p wave-acp --locked` for ACP changes, and affected CLI/daemon tests for surface changes.
- [x] Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` and `cargo test --workspace --locked` at the feature delivery gate.
- [x] For frontend changes, use the existing web scripts: `bun run --cwd web typecheck`, `bun run --cwd web test`, and `bun run --cwd web build`.
- [ ] If browser validation is requested, use Dia after `zsh -ic dia-debug`; do not use Playwright or standard Chrome DevTools.
- [x] Rehearse the relevant populated-database migration and interrupted-operation recovery before claiming durability.
- [x] Document material limitations. No tests or runtime behavior are claimed as passing merely because this plan exists.

## Deferred scope

Generic native REST connector SDK, remote access to WaveOS, app webhooks and arbitrary embedded app views.

## Principal failure boundary

Disconnect cannot recall completed remote actions, and provider revocation is best-effort where supported. Do not expose OAuth credentials through ACP payload logs, snapshots or tool errors.

## Implementation notes

Implemented on 2026-12-05, except the real pilot.

- **Not done:** `pilot_integration`. No real provider account was connected, no real tool discovery or read was performed. Everything verified here is contract evidence against local fixtures. The pilot needs an account chosen and authorized by the user.
- Migration 012. `connections` also stores `disabled`, so an environment-backed connection stays disconnected even though the variable still exists. The `connecting` state is not persisted.
- Existing OAuth tokens keep working unchanged. No connection records are created automatically.
- Once a server has a connection in a profile, only agents listing that connection receive it. Servers without a connection behave as before.
- Tool calls are made by the ACP adapter, not by WaveOS. Availability is enforced by not handing the server to the agent; per-tool restrictions remain advisory, and a running session is not interrupted by a disconnect.
- Refresh and disconnect are serialized per credential inside one process. Across processes the `disabled` flag blocks use, and a refresh re-checks that the token still exists before saving, which narrows but does not close the window.
- The unavailable-secret-store path is compiled only outside macOS and was not exercised on this host.
- Provider-side token revocation is not performed.
