# Delegation and Handoff Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Delegate bounded child work and explicitly transfer context between supported agents.

**Architecture:** Version 1 allows one level of delegation and at most three concurrent children per parent, all under shared parent budget. Child implementation uses independent worktrees; the parent must review and explicitly integrate changes using existing dependency checks. Handoff is an explicit operation with native continuation when negotiated or bounded context transfer into a new session. Describe the latter as a new conversation.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Durable Runs/Sessions, Agent Definitions, leases, and shared budget ledger; Loop integration is optional.

## Current behavior and evidence

Tasks have dependencies and worktree support, but the inspected model does not provide parent/child session contracts. Existing dependency integration checks must remain authoritative.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/session/derive_handoff.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/session/derive_handoff.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/delegation.rs and handoff.rs
- Modify runs.rs, sessions.rs, agents.rs, workspace.rs and engine.rs
- Modify crates/wave-acp/src/lib.rs and daemon task/session adapters
- Modify web/src/sessions.tsx and CLI commands
- Add crates/wave-core/tests/delegation.rs

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add run_relations(parent_run_id, child_run_id UNIQUE, kind, ordinal), handoffs(id, source_session_id, target_agent_revision, context_digest, status, target_session_id), and durable child-completion notifications. Reject ancestry cycles and depth above one in version 1.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

DelegationService::spawn(parent_run_id: &str, request: ChildRequest) -> Result<Run>; DelegationService::join(parent_run_id: &str) -> Result<ChildSummary>; HandoffService::prepare(session_id: &str, target_agent_id: &str) -> Result<HandoffPreview>; HandoffService::confirm(preview_digest: &str) -> Result<Session>.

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

- child_limits_hold_under_race: fourth concurrent child fails; nested delegation and cycles fail; duplicate child request does not start duplicate work.
- children_cannot_share_writer_checkout: conflicting branch writes are denied; unintegrated child evidence cannot satisfy parent verification.
- parent_restart_preserves_children: join rebuilds from SQLite; repeated completion is deduplicated; cancel fences further spawn.
- handoff_preserves_limits: transfer cannot reset budgets or permissions; unsupported native resume is reported; pending tool approval is not silently transferred.
- Recovery boundary: A child completing successfully does not prove its changes are integrated or the parent objective is satisfied. Parent verification must run against the final integrated workspace.

## Skills for this feature

- `rust-async-patterns`: load when the related task begins; see the skill guide for scope and cautions.
- `rust-engineer`: load when the related task begins; see the skill guide for scope and cautions.
- `llm-security`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Persist parent/child authority

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Add relation and capacity checks in the same transaction as child creation and budget reservation.

- [x] Add or adapt behavioral coverage: child_limits_hold_under_race: fourth concurrent child fails; nested delegation and cycles fail; duplicate child request does not start duplicate work.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Isolate child workspaces

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Require worktrees for concurrent writers and preserve explicit integration checks before parent verification.

- [x] Add or adapt behavioral coverage: children_cannot_share_writer_checkout: conflicting branch writes are denied; unintegrated child evidence cannot satisfy parent verification.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Persist join and cancellation

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Wait without holding a worker lease; publish one durable completion notification per child and propagate cancellation before new children start.

- [x] Add or adapt behavioral coverage: parent_restart_preserves_children: join rebuilds from SQLite; repeated completion is deduplicated; cancel fences further spawn.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Deliver explicit handoff

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Prepare a bounded redacted context package with source references and unresolved approvals; require target capability checks and explicit confirmation.

- [x] Add or adapt behavioral coverage: handoff_preserves_limits: transfer cannot reset budgets or permissions; unsupported native resume is reported; pending tool approval is not silently transferred.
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

Recursive swarms, automatic merges, transparent provider transcript portability and unrestricted cross-project delegation.

## Principal failure boundary

A child completing successfully does not prove its changes are integrated or the parent objective is satisfied. Parent verification must run against the final integrated workspace.

## Implementation notes

Implemented on 2026-12-05.

- Migration 015 (`run_relations`, `child_notifications`, `delegation_fences`, `handoffs`).
- Delegation is started by a person through CLI or HTTP; agents have no tool to spawn children.
- `spawn` creates the child task and holds its ceiling in one transaction; the child Run is created when the child is executed, so it returns the relation rather than a Run. Children are started individually with the normal task commands.
- A child keeps its slot and budget hold until it is `Done` or `Canceled`; `NeedsYou` still counts. `join` is a snapshot and never blocks.
- Children always use their own worktree. The parent cannot become `Done` while a child is unfinished, and the engine requires every `Done` child commit to be an ancestor of the parent HEAD with a clean child worktree. Committing and merging child work stays manual.
- Canceling a parent task cancels unfinished children and permanently fences further delegation for that task.
- Handoff reassigns the same task to the target agent, so budgets carry over. Approved and pending tool hashes are cleared. The replay context is added to the next run's prompt; native resume is reported as unavailable. A handoff that would widen tools, MCP servers or connections is refused.
- `confirm` returns the handoff record; the target session exists only after the next run starts.
- The engine gates were verified at the service and store layers; no end-to-end run with a real provider and real children was executed.
