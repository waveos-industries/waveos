# Observability and Client Contracts Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Give operators and external clients a consistent, recoverable view of agent work.

**Architecture:** Use one canonical versioned event envelope with event_id, sequence, timestamp, schema_version, profile_id, entity kind/id and redacted payload. Persist domain changes and their events in one SQLite transaction. Live notification is an optimization; snapshots and paginated history remain authoritative. Initially retain snapshot SSE compatibility while adding resumable domain events. Build an internal typed TS client first; a public SDK and remote authentication remain separate releases.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Each feature must expose basic diagnostics when introduced; this plan consolidates schemas and external consumption after the domain contracts stabilize.

## Current behavior and evidence

api.ts consumes HTTP and SSE snapshots. Task detail polls separately. CLI, IPC and HTTP expose existing state but there is no inspected standalone versioned WaveOS client SDK.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/events/registry.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/events/registry.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/events.rs and contracts.rs
- Modify store.rs, domain projections and crates/wave-daemon/src/web/mod.rs
- Modify crates/wave-daemon/src/lib.rs and CLI status/board output
- Modify web/src/api.ts and types.ts; create feature-local adapters as needed
- Create docs/api/agent-platform.md; add daemon stream/contract tests

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add domain_events(sequence INTEGER PRIMARY KEY AUTOINCREMENT, event_id UNIQUE, scope, entity_kind, entity_id, kind, version, payload, created_at). Keep existing task events readable through a compatibility adapter and migrate only with explicit provenance. Retention must preserve terminal run evidence; an expired stream cursor yields an explicit resync response rather than silently skipping events.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

EventStore::read(scope: &EventScope, after: Option<u64>, limit: u32) -> Result<EventPage>; SnapshotService::read(scope: &EventScope) -> Result<VersionedSnapshot>. Define SnapshotCursor from the same read transaction as the snapshot, and EventEnvelope<T> for supported payloads. Hard maximum event page size is 500.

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

- projection_preserves_meaning: quiet active worker is not stalled; approval wait is not failed; canceled execution cannot appear done.
- event_commit_is_atomic: rollback exposes neither mutation nor event; lost notification is recovered by reading SQLite; payload redaction covers nested diagnostics.
- reconnect_has_no_gap: mutation between snapshot and stream is delivered; duplicate event IDs are safely ignored; expired cursor triggers snapshot reload.
- client_contract_matches_server: representative success/error payloads validate across Rust and TS; scope change cancels obsolete reads; unknown event versions request resync.
- operator_can_trace_run: CLI/API/UI expose the same outcome and IDs; all diagnostics remain usable after daemon restart.
- Recovery boundary: Observability must not become another source of truth or leak credentials. Sequence cursors describe committed ordering; they do not establish causal ordering across remote providers.

## Skills for this feature

- `rust-best-practices`: load when the related task begins; see the skill guide for scope and cautions.
- `typescript-advanced`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.
- `ui-craft`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Define canonical projections and envelopes

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Map run, Loop, agent, connection and automation status to shared contracts. Keep health, progress, waiting and terminal outcome separate.

- [x] Add or adapt behavioral coverage: projection_preserves_meaning: quiet active worker is not stalled; approval wait is not failed; canceled execution cannot appear done.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Persist events with state

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Write state/event together and publish after commit; reconnect reads durable rows rather than relying on an in-memory channel.

- [x] Add or adapt behavioral coverage: event_commit_is_atomic: rollback exposes neither mutation nor event; lost notification is recovered by reading SQLite; payload redaction covers nested diagnostics.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Add resumable streaming

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Support Last-Event-ID, profile filters and snapshot cursor reconciliation; surface retention gaps as resync_required.

- [x] Add or adapt behavioral coverage: reconnect_has_no_gap: mutation between snapshot and stream is delivered; duplicate event IDs are safely ignored; expired cursor triggers snapshot reload.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Consolidate client adapters

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Generate or derive types from one reviewed contract source, preserve cancellation signals and explicit errors, and migrate relevant UI calls incrementally.

- [x] Add or adapt behavioral coverage: client_contract_matches_server: representative success/error payloads validate across Rust and TS; scope change cancels obsolete reads; unknown event versions request resync.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 5: Document operator journeys

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Describe diagnosis of expired lease, uncertain execution, exhausted Loop, disconnected app and failed firing; add status links to underlying evidence.

- [x] Add or adapt behavioral coverage: operator_can_trace_run: CLI/API/UI expose the same outcome and IDs; all diagnostics remain usable after daemon restart.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

## Verification and completion

- [x] Every acceptance scenario above is covered by an appropriate domain, integration or public-interface check.
- [x] Run `cargo test -p wave-core --locked` for core changes, `cargo test -p wave-acp --locked` for ACP changes, and affected CLI/daemon tests for surface changes.
- [x] Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` and `cargo test --workspace --locked` at the feature delivery gate.
- [x] For frontend changes, use the existing web scripts: `bun run --cwd web typecheck`, `bun run --cwd web test`, and `bun run --cwd web build`.
- [ ] If browser validation is requested, use Dia after `zsh -ic dia-debug`; do not use Playwright or standard Chrome DevTools.
- [x] Rehearse the relevant populated-database migration and interrupted-operation recovery before claiming durability.
- [x] Document material limitations. No tests or runtime behavior are claimed as passing merely because this plan exists.

## Deferred scope

Public SDK publishing, remote gateway authentication, telemetry export services, broad frontend framework migration and monitoring infrastructure.

## Principal failure boundary

Observability must not become another source of truth or leak credentials. Sequence cursors describe committed ordering; they do not establish causal ordering across remote providers.

## Implementation notes

Implemented on 2026-12-05.

- Migration 017 (`domain_events`). Events are written by SQLite triggers, so each commits or rolls back with its state change. No events are synthesized for history that predates the upgrade.
- The last 10,000 events are kept. A cursor older than that, or ahead of the database, gets `resync_required`.
- `schema_version` of each envelope is 1. Existing task events and the snapshot stream `/api/events` are unchanged.
- Events cover tasks, runs, Loop runs, agents, connections, firings and proposals. Notes, handoffs, child relations and check-ins are visible through their own commands, not as events.
- The overview is capped at 100 rows per group. Loop runs, firings and tasks are project-wide; runs, agents and connections are filtered by profile.
- TypeScript types are hand written and checked against the shared fixture; they are not generated.
- The new Operations view uses the typed client. Other views keep their existing calls.
