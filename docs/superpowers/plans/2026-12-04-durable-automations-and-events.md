# Durable Automations and Events Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Run scheduled or event-triggered work with durable firing identity and bounded retries.

**Architecture:** Move scheduler ownership into core with daemon startup/shutdown integration. Preserve interval schedules first; missed-fire policy defaults to skip and compute one future due time. Add one-shot and timezone-aware cron only in a later reviewable slice with explicit DST semantics. Persist each firing before dispatch, use stable request IDs to start targets, and bound retries to three total attempts with 5/30-second backoff. Incoming signed webhooks enter an authenticated delivery inbox before dispatch.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Runs and budget ledger; Loops for Loop targets; App Connections for authenticated provider event sources.

## Current behavior and evidence

Interval scheduler and Schedule DTO live in web/catalog.rs and persist schedule documents. Domain ownership must move to core so CLI, daemon and HTTP share scheduling semantics.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/automation/schedule_claim.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/automation/schedule_claim.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/automations/mod.rs, schedule.rs, delivery.rs and service.rs
- Modify crates/wave-daemon/src/web/catalog.rs, web/mod.rs and src/lib.rs
- Modify crates/wave-cli/src/args.rs and commands.rs and web/src/automations.tsx
- Add migration for definitions, firings and deliveries
- Add crates/wave-core/tests/automations.rs and extend daemon tests

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add automation_definitions(id, profile_id, revision, target, schedule, limits), automation_firings(id, definition_id, scheduled_at, status, request_id, child_run_id), event_deliveries(source_id, provider_delivery_id, digest, received_at, status). Unique definition/scheduled_at and source/delivery_id keys deduplicate dispatch. Migrated intervals keep run counters and remaining budgets.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

AutomationService::tick(now: Timestamp) -> Result<Vec<Firing>>; AutomationService::accept(event: VerifiedEvent) -> Result<DeliveryReceipt>; AutomationService::dispatch(firing_id: &str) -> Result<DispatchResult>. VerifiedEvent is constructed only after provider-specific authentication, size limits and replay checks.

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

- schedule_migration_preserves_limits: populated documents retain remaining budget/runs; CLI-created schedules run without starting the web server.
- crash_after_claim_dispatches_once: restart reuses request ID; duplicate ticks create one firing; skip policy does not replay a backlog.
- retry_cap_is_three: fourth attempt is impossible; disabling automation stops new firings without silently canceling existing work.
- webhook_replay_is_deduplicated: bad signature fails before persistence; duplicate delivery returns same receipt; delivery ID reused with different digest is rejected.
- schedule_history_survives_restart: every accepted firing has a visible disposition; failed delivery never disappears silently.
- Recovery boundary: Exactly-once local dispatch does not guarantee exactly-once remote effects. Keep event authentication separate from endpoint session authentication and reconcile uncertain actions.

## Skills for this feature

- `rust-async-patterns`: load when the related task begins; see the skill guide for scope and cautions.
- `security-audit`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Extract scheduler and migrate intervals

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Move validation and ticking into core; preserve existing interval range 60..=86400, max_runs 1..=1000 and counters.

- [x] Add or adapt behavioral coverage: schedule_migration_preserves_limits: populated documents retain remaining budget/runs; CLI-created schedules run without starting the web server.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Persist firing before dispatch

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Claim due times transactionally and dispatch using idempotent start requests. Reconcile reserved-but-not-started work after crash.

- [x] Add or adapt behavioral coverage: crash_after_claim_dispatches_once: restart reuses request ID; duplicate ticks create one firing; skip policy does not replay a backlog.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Add bounded retries and cancellation

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Retry transient pre-dispatch failures within policy and parent budget; uncertain child execution goes to reconciliation, not a new firing.

- [x] Add or adapt behavioral coverage: retry_cap_is_three: fourth attempt is impossible; disabling automation stops new firings without silently canceling existing work.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Accept authenticated events

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Implement a provider-specific verifier and durable inbox; persist no raw secrets and limit payload size to 1 MiB. Require a stable provider delivery ID.

- [x] Add or adapt behavioral coverage: webhook_replay_is_deduplicated: bad signature fails before persistence; duplicate delivery returns same receipt; delivery ID reused with different digest is rejected.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 5: Expose history and diagnostics

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Show scheduled time, actual start, retries, missed-fire disposition and target run in CLI/API/UI.

- [x] Add or adapt behavioral coverage: schedule_history_survives_restart: every accepted firing has a visible disposition; failed delivery never disappears silently.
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

Unbounded catch-up, arbitrary user expressions, remote webhook gateway, broad cron rollout and distributed scheduling.

## Principal failure boundary

Exactly-once local dispatch does not guarantee exactly-once remote effects. Keep event authentication separate from endpoint session authentication and reconcile uncertain actions.

## Implementation notes

Implemented on 2026-12-05.

- Migration 014 (`automation_firings`, `event_deliveries`). Definitions stay in the existing `schedules` documents, so there is no `automation_definitions` table and no revision history for them; intervals, counters and remaining budgets carry over unchanged.
- The scheduler lives in `wave_core::automations`. The web server and `wave daemon` both drive it under one file lock.
- One firing reserves the full target ceiling. It counts one run. After three failed pre-dispatch attempts (waits of 5 s and 30 s) the reservation and the run are returned and the firing stays visible as failed.
- Behavior change: a launch refused for capacity now keeps the firing pending and its reservation held until the third failure, instead of refunding at once.
- A firing is marked dispatched when the host accepts the job. Failures after that are recorded on the task or Loop run and are not retried by the automation.
- Missed times are skipped and counted on the next firing.
- Events: `POST /api/hooks/github/<id>` skips the browser session check and authenticates by HMAC. The server still binds locally and checks `Host`. The secret comes from the environment variable named by `secret_env`. Exposing this endpoint to GitHub needs a tunnel or gateway, which is deferred. No real GitHub delivery was exercised.
- Event and Loop automations are created through `wave automation set` or the API; the web form preserves them but does not create them.
