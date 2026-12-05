# Durable Runs and Sessions Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Preserve execution history and conversation identity independently of task state.

**Architecture:** Task remains the desired work and its legacy public projection. Run identifies one explicitly started execution, with numbered attempts inside that run. Session identifies a conversation; Turn identifies a prompt lifecycle. A Run owns zero or one Session in the first release, and a Session belongs to one Run. HTTP-only runs may have no provider session. A retry within the engine keeps its Run; an explicitly approved new execution creates a new Run. Native resume and transcript replay are distinct capabilities.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Roadmap only; this is the foundation for the other plans.

## Current behavior and evidence

Task holds attempts, accounting, and state in domain.rs. Engine executes a task directly. ACP execution calls session/new. The sessions UI renders tasks rather than persistent conversations.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/session/interfaces.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/session/interfaces.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/runs.rs and sessions.rs for domain records and services
- Modify crates/wave-core/src/domain.rs, engine.rs, store.rs, lib.rs and migrations.rs
- Add the next migration under crates/wave-core/src/migrations/; current highest is 005
- Modify crates/wave-acp/src/lib.rs, crates/wave-daemon/src/web/tasks.rs and web/src/sessions.tsx
- Extend crates/wave-core/tests/storage.rs and engine.rs; add sessions integration coverage

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add runs(id, task_id, profile_id, status, config_snapshot, workspace, started_at, finished_at, outcome), sessions(id, run_id UNIQUE, provider_session_id, resume_mode), and turns(id, session_id, ordinal, status). Add run_id and attempt identity to new evidence/events through normalized associations; preserve legacy records without fabricating conversation history. A partial unique index permits at most one active Run per Task. Terminal run records are immutable except an explicitly separate annotation record.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

RunService::start(task_id: &str, request_id: &str) -> Result<Run>; RunService::finish(run_id: &str, outcome: RunOutcome) -> Result<()>; SessionService::prompt(session_id: &str, input: TurnInput) -> Result<Turn>. Request IDs deduplicate starts per task. Services are async; records and request types are defined in their owning module.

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

- duplicate_start_returns_same_run: identical request IDs return one Run; concurrent distinct starts permit one active Run; terminal history cannot be overwritten.
- legacy_migration_preserves_totals: populated pre-migration tasks retain evidence, events, spend and approval state; old rows stay readable without invented sessions.
- resume_requires_capability: unsupported native resume fails clearly; an interrupted turn becomes uncertain and is not automatically replayed; canceled prompts remain canceled.
- task_contract_survives: existing CLI/API tests pass; history shows separate executions; turn pagination preserves order.
- Recovery boundary: A crash between an external effect and its persisted acknowledgment is uncertain. Mark the run for reconciliation and preserve workspace evidence; never silently replay the prompt.

## Skills for this feature

- `rust-engineer`: load when the related task begins; see the skill guide for scope and cautions.
- `rust-async-patterns`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Persist execution identity

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Create runs with atomic active-run uniqueness and idempotent request IDs; associate existing task execution with a run without changing its verification policy.

- [x] Add or adapt behavioral coverage: duplicate_start_returns_same_run: identical request IDs return one Run; concurrent distinct starts permit one active Run; terminal history cannot be overwritten.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Associate evidence and accounting

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Write new evidence and usage against Run and attempt identity, preserving existing task totals as projections. Keep the current reservation mechanism until parent budgets are introduced.

- [x] Add or adapt behavioral coverage: legacy_migration_preserves_totals: populated pre-migration tasks retain evidence, events, spend and approval state; old rows stay readable without invented sessions.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Persist conversations and turns

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Split ACP transport lifecycle from prompt execution, record provider IDs and negotiated resume support, and distinguish explicit replay from native continuation.

- [x] Add or adapt behavioral coverage: resume_requires_capability: unsupported native resume fails clearly; an interrupted turn becomes uncertain and is not automatically replayed; canceled prompts remain canceled.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Expose compatible surfaces

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Keep existing task routes and CLI output, add run history and session/turn reads, and update the UI to distinguish a task from its conversation.

- [x] Add or adapt behavioral coverage: task_contract_survives: existing CLI/API tests pass; history shows separate executions; turn pagination preserves order.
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

Cross-run session sharing, conversation forks, rewind, provider handoff, and general multi-workspace sessions.

## Principal failure boundary

A crash between an external effect and its persisted acknowledgment is uncertain. Mark the run for reconciliation and preserve workspace evidence; never silently replay the prompt.

## Implementation notes

Implemented on 2026-12-04. Review checkpoints were waived by the user for this effort.

- Migrations 006 to 008. `runs` also stores `request_id`; `turns` also stores the redacted input and timestamps; `events` gained `run_id`, `attempt` and `turn_id`.
- Run outcomes are `done`, `failed`, `canceled` and `uncertain`.
- `SessionService::prompt` persists a turn; it does not call a provider by itself. User-initiated follow-up prompts are not exposed.
- The engine opens a new provider session per attempt. Native resume exists in `wave-acp` (`resume`) and is gated on `loadSession`, but the engine does not use it. Replay is a bounded transcript, labeled as a new conversation.
- Rows written before the upgrade have no run or session. An older binary rejects the upgraded database; back up `.waveos/state.db` first.
