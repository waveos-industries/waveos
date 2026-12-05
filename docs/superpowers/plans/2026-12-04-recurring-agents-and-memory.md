# Recurring Agents and Explicit Memory Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Let named agent instances check approved sources, propose bounded work and maintain explicit project notes.

**Architecture:** A profile/project-scoped AgentInstance pins an agent definition and has a main reporting session. Check-ins poll only approved sources and deduplicate source cursors. No new items means no model call. New items may start one bounded read-only analysis Run and produce a report or proposal. Version 1 requires approval for any proposed write; automatic write mode is deferred. Memory is explicit user/agent-authored notes with provenance and revisions.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Agent Definitions, durable automations, connections where required, Runs/Sessions and proposal approval contracts.

## Current behavior and evidence

Agent definitions and interval automations exist in simpler form. There is no inspected persistent agent-instance/check-in/proposal domain. Existing Markdown memory projections must not become a second source of truth.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [sdk/typescript/src/index.ts](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/sdk/typescript/src/index.ts). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/agent_instances.rs, checkins.rs and memory.rs
- Modify automations/service.rs, agents.rs, context.rs and store.rs
- Create daemon agent-instance adapters; extend web/src/agents.tsx and automations.tsx
- Extend CLI commands and add domain migration
- Add crates/wave-core/tests/checkins.rs and memory.rs

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add agent_instances(id, profile_id, workspace_id, definition_revision, enabled, daily_budget), checkin_runs(id, instance_id, firing_id, source_cursor, outcome, run_id), proposals(id, instance_id, source_digest, action_snapshot, status, revision), memory_notes(id, scope, revision, author, source_run_id, content, digest). Keep source acknowledgment and proposal creation transactionally consistent; advance cursors only after a durable disposition.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

CheckinService::evaluate(instance_id: &str, firing_id: &str) -> Result<CheckinResult>; ProposalService::approve(id: &str, expected_revision: u64) -> Result<Run>; MemoryService::put(scope: &MemoryScope, note: NoteInput, expected_revision: Option<u64>) -> Result<NoteRevision>. Scope includes profile and workspace.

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

- instance_budget_is_enforced: concurrent check-ins cannot exceed the UTC daily limit; disabled instance creates no new work.
- quiet_check_costs_no_model_call: unchanged cursor consumes no provider call; crash before report completion does not lose a source item.
- proposal_requires_approval: source content cannot authorize writes; duplicate approval starts one Run; stale proposal revision fails.
- memory_is_explicit_and_scoped: no transcript extraction occurs automatically; cross-profile reads fail; deletion removes future context inclusion while history retention follows an explicit policy.
- paused_instance_preserves_history: pausing stops new checks; rejection does not execute the action; notes show their author/source.
- Recovery boundary: External source text and stored notes are untrusted context. They cannot modify tool permissions, budgets, approval policy or connection grants.

## Skills for this feature

- `llm-security`: load when the related task begins; see the skill guide for scope and cautions.
- `rust-async-patterns`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.
- `ui-craft`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Persist agent instances and check-in policy

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Bind schedules to pinned agent definitions with per-check and daily ceilings. Use UTC calendar days for initial budget reset semantics.

- [x] Add or adapt behavioral coverage: instance_budget_is_enforced: concurrent check-ins cannot exceed the UTC daily limit; disabled instance creates no new work.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Poll and deduplicate sources

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Use approved connection/source contracts, persist cursors and produce no paid call for unchanged sources.

- [x] Add or adapt behavioral coverage: quiet_check_costs_no_model_call: unchanged cursor consumes no provider call; crash before report completion does not lose a source item.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Create proposals and reporting

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Persist read-only analysis output in the reporting session and create version-fenced proposals; approval dispatches once under remaining budget.

- [x] Add or adapt behavioral coverage: proposal_requires_approval: source content cannot authorize writes; duplicate approval starts one Run; stale proposal revision fails.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Add explicit memory

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Store revisioned notes with scope/provenance and bounded context inclusion. Proposed limits: 8 KiB per note and 16 KiB selected memory context, failing explicitly when selection exceeds the limit.

- [x] Add or adapt behavioral coverage: memory_is_explicit_and_scoped: no transcript extraction occurs automatically; cross-profile reads fail; deletion removes future context inclusion while history retention follows an explicit policy.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 5: Expose instance controls

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Show last check, source state, cost, reports, proposals and editable notes; allow pause, manual check and proposal rejection.

- [x] Add or adapt behavioral coverage: paused_instance_preserves_history: pausing stops new checks; rejection does not execute the action; notes show their author/source.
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

Autonomous writes, hidden memory extraction, vector retrieval, multi-project agent instances and unrestricted script polling.

## Principal failure boundary

External source text and stored notes are untrusted context. They cannot modify tool permissions, budgets, approval policy or connection grants.

## Implementation notes

Implemented on 2026-12-05.

- Migration 016 (`agent_instances`, `checkin_runs`, `proposals`, `memory_notes`).
- Sources are approved project files or directories (non-recursive, 8 KiB per item, 16 items per check). Polling app connections is NOT implemented: WaveOS has no MCP tool-call client for it.
- Check-ins require an HTTP model. ACP agents are refused because WaveOS cannot hold them read-only.
- The analysis task is archived and ends `Canceled` with an explicit reason so it never looks like verified work. Each check-in has its own Run and session; the list of check-ins is the reporting thread, there is no single long-lived session.
- The verification argv of a proposal comes from the instance configuration, never from the model or source text.
- `approve` returns the created task rather than a Run; the host starts it. Approved tasks count against the same UTC daily limit.
- A check interrupted by a crash keeps its reservation for that day; the source cursor does not advance, so the next check reads the items again.
- Scheduled checks run for instances of the active profile only. There is no separate automation record for them; each instance has its own interval, evaluated by the web and daemon schedulers.
- Notes are written only through CLI or web. Selected notes are added to task prompts as untrusted reference. Deletion keeps revision history; there is no purge.
- No check-in against a real model provider was run; analysis was exercised with an injected analyzer.
