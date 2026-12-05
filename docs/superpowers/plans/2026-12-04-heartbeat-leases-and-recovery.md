# Heartbeat, Leases and Recovery Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Detect unhealthy work and prevent stale workers from committing execution state.

**Architecture:** Track worker_heartbeat_at, last_provider_event_at and progress evidence separately. The worker heartbeat renews ownership, not proof of provider progress. Proposed defaults: renewal every 10 seconds, lease duration 60 seconds, provider silence warning after 120 seconds. Silence emits a diagnostic only. Existing execution timeouts still apply. Persist wall-clock expiry; use monotonic timers for in-process waits. A backward clock discontinuity suspends reclaim and requests reconciliation.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Durable Runs and Sessions; effective agent policies for configured limits.

## Current behavior and evidence

Engine uses filesystem locks and transitions interrupted active tasks to NeedsYou. There is no independent durable run lease contract in the inspected task model.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/task/lease.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/task/lease.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/supervision.rs and clock.rs
- Modify crates/wave-core/src/runs.rs, engine.rs, process.rs and store.rs
- Modify crates/wave-acp/src/lib.rs and crates/wave-daemon/src/lib.rs
- Add lease migration and crates/wave-core/tests/supervision.rs
- Modify web/src/sessions.tsx and types.ts

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add run_leases(run_id PRIMARY KEY, owner_id, generation, claim_hash, expires_at, heartbeat_at) and run_health(run_id PRIMARY KEY, provider_event_at, warning). Hash claim credentials; never serialize raw values in public events. Reclaim increments generation in an immediate transaction. Every worker mutation must match run, owner, generation and an unexpired lease.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

LeaseService::claim(run_id: &str, owner_id: &str) -> Result<LeaseGrant>; LeaseService::renew(proof: &LeaseProof) -> Result<LeaseGrant>; LeaseService::authorize(proof: &LeaseProof) -> Result<()>; RecoveryService::reconcile(run_id: &str) -> Result<RecoveryDecision>. LeaseProof is internal-only. Inject Clock::wall_now() and Clock::monotonic_now() for deterministic tests.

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

- claim_race_has_one_owner: simultaneous claims yield one owner; renewal fails after expiry; stale generation cannot settle usage or finish a Run.
- quiet_provider_keeps_lease: a quiet valid operation retains ownership; missing worker heartbeat expires it; activity alone cannot renew another worker's lease.
- expired_worker_cannot_finalize: old owner results are rejected; recovery does not replay effects; backward clock jump holds reclamation.
- health_is_not_completion: heartbeat never marks success, progress or verification passed; repeated recovery is idempotent.
- Recovery boundary: Database fencing cannot prevent a stale external process from writing files. Preserve exclusive workspace access until the process is confirmed stopped; if that cannot be established, keep work blocked for review.

## Skills for this feature

- `rust-async-patterns`: load when the related task begins; see the skill guide for scope and cautions.
- `rust-engineer`: load when the related task begins; see the skill guide for scope and cautions.
- `systematic-debugging`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Implement atomic ownership

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Create claims, generation increments and renewal with a controllable clock and transaction-scoped authorization.

- [x] Add or adapt behavioral coverage: claim_race_has_one_owner: simultaneous claims yield one owner; renewal fails after expiry; stale generation cannot settle usage or finish a Run.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Integrate supervision

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Run heartbeat independently from provider event pumping; stop renewal when the owning worker ends; surface silence as a warning.

- [x] Add or adapt behavioral coverage: quiet_provider_keeps_lease: a quiet valid operation retains ownership; missing worker heartbeat expires it; activity alone cannot renew another worker's lease.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Reconcile uncertain work

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Fence old owners, terminate or quarantine worker processes, preserve worktrees and move uncertain work to human review before replacement.

- [x] Add or adapt behavioral coverage: expired_worker_cannot_finalize: old owner results are rejected; recovery does not replay effects; backward clock jump holds reclamation.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Expose health diagnostics

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Publish health state through current snapshots and CLI status; display timestamps and explicit recovery actions.

- [x] Add or adapt behavioral coverage: health_is_not_completion: heartbeat never marks success, progress or verification passed; repeated recovery is idempotent.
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

Distributed workers, heartbeat-triggered model prompts and automatic retries of uncertain external operations.

## Principal failure boundary

Database fencing cannot prevent a stale external process from writing files. Preserve exclusive workspace access until the process is confirmed stopped; if that cannot be established, keep work blocked for review.

## Implementation notes

Implemented on 2026-12-05.

- Migration 010. Timing defaults: renew 10 s, lease 60 s, silence warning 120 s.
- Fencing lives in one place: a lease-bound `Store` verifies the proof inside the write transaction for task, event, budget, run and session mutations.
- `Clock` exposes wall time only; in-process waits use Tokio's monotonic timers.
- Recovery treats the per-task file lock as proof that the worker process is gone. A held lock with an expired lease revokes the generation and keeps the task blocked.
- WaveOS cannot confirm that grandchild processes of a killed worker stopped. The task goes to `NeedsYou` and the workspace must be inspected before approval.
