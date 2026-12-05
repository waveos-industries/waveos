# Bounded Loops Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Run a persisted implement, verify and review cycle with explicit stopping rules and aggregate budgets.

**Architecture:** Version 1 is a fixed sequential cycle: implement, verify, review, then finish or revise. Review is human by default; an explicitly configured reviewer agent may produce structured findings, while policy can still require human approval. Loop definitions specify verification argv, agents, max_iterations, failure cap, cost/token ceilings and context references. Proposed default max_iterations is 3 and hard maximum 20; two consecutive infrastructure failures stop as failed. A persisted approval wait releases its worker and resumes without rerunning completed steps.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Durable Runs and Sessions, Agent Definitions, and Heartbeat/Leases.

## Current behavior and evidence

Engine already runs bounded attempts and verification evidence. Loop orchestration should reuse that path rather than duplicate execution and approvals.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/loop/settlement.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/loop/settlement.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/loops/mod.rs, definition.rs, service.rs and coordinator.rs
- Modify crates/wave-core/src/engine.rs, store.rs, lib.rs and config.rs
- Create crates/wave-daemon/src/web/loops.rs; modify web/mod.rs
- Extend CLI args and commands; create web/src/loops.tsx
- Add Loop migration and crates/wave-core/tests/loops.rs

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add loop_definitions(id, revision, payload, digest), loop_runs(id, definition_snapshot, status, outcome, iteration, budget_account_id), loop_steps(id, loop_run_id, iteration, kind, child_run_id, status), and loop_decisions(step_id, revision, action, actor). Reuse a shared budget account ledger: child reservations debit parent available capacity atomically, settlement records actual consumption once, and unused reservation is released. Task totals and Loop totals are projections of ledger entries.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

LoopService::start(definition_id: &str, request_id: &str) -> Result<LoopRun>; LoopService::decide(run_id: &str, expected_revision: u64, decision: ReviewDecision) -> Result<LoopRun>; LoopService::cancel(run_id: &str) -> Result<()>; BudgetService::reserve(account_id: &str, run_id: &str, estimate: UsageLimit) -> Result<Reservation>.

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

- invalid_loop_never_dispatches: iteration bounds outside 1..=20, zero budgets and invalid references fail before a model call.
- children_share_one_ceiling: concurrent reservations cannot oversubscribe; duplicate settlement cannot double charge; exhausted budget stops new calls.
- loop_requires_evidence: model claims cannot finish; iteration 3 cannot start iteration 4 under default limits; interrupted uncertain step pauses for reconciliation.
- review_gate_is_resumable: restart retains pending review; duplicate approval runs one next step; same findings with changed workspace do not falsely trigger stall.
- cancel_stops_next_step: canceled runs never dispatch another child; UI shows iteration, remaining budget and last evidence.
- Recovery boundary: The engine's existing retry cap and Loop iteration cap are separate limits. Document both and account every retry to the same parent budget; do not multiply unbounded retries.

## Skills for this feature

- `rust-engineer`: load when the related task begins; see the skill guide for scope and cautions.
- `rust-async-patterns`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.
- `ui-craft`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Validate and persist definitions

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Implement a strict version-1 schema and immutable snapshots; reject unknown step kinds, invalid argv, limits and missing resources.

- [x] Add or adapt behavioral coverage: invalid_loop_never_dispatches: iteration bounds outside 1..=20, zero budgets and invalid references fail before a model call.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Introduce parent budget ownership

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Extract shared reservation accounting from task execution; preserve standalone task behavior and cap retries within parent remaining budget.

- [x] Add or adapt behavioral coverage: children_share_one_ceiling: concurrent reservations cannot oversubscribe; duplicate settlement cannot double charge; exhausted budget stops new calls.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Execute persisted steps

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Add a coordinator that advances one committed step at a time and invokes existing engine verification; verification pass is necessary for done.

- [x] Add or adapt behavioral coverage: loop_requires_evidence: model claims cannot finish; iteration 3 cannot start iteration 4 under default limits; interrupted uncertain step pauses for reconciliation.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Add review and stopping rules

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Persist human or structured reviewer decisions, revision fencing and outcomes done/no_op/blocked/failed/exhausted/stalled/canceled. Stall means two consecutive completed cycles with identical workspace fingerprint and normalized findings digest.

- [x] Add or adapt behavioral coverage: review_gate_is_resumable: restart retains pending review; duplicate approval runs one next step; same findings with changed workspace do not falsely trigger stall.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 5: Expose Loop surfaces

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Add CLI, HTTP and a basic form/run timeline; no graph editor. Cancellation fences coordinator advancement and propagates to the active child.

- [x] Add or adapt behavioral coverage: cancel_stops_next_step: canceled runs never dispatch another child; UI shows iteration, remaining budget and last evidence.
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

General DAGs, fan-out, nested Loops, arbitrary expressions, visual graph editing and automatic merge/push.

## Principal failure boundary

The engine's existing retry cap and Loop iteration cap are separate limits. Document both and account every retry to the same parent budget; do not multiply unbounded retries.

## Implementation notes

Implemented on 2026-12-05.

- Migration 011. `loop_runs` also stores request, phase, attempt, revision, child task and findings; steps record workspace fingerprint and findings digest.
- Two limits apply and do not multiply without bound: `policy.max_attempts` (or the agent's lower limit) inside one child task, and `max_iterations` across the Loop. Every reservation of every child debits the same parent account.
- Each child receives only the parent's remaining budget. An interrupted reservation is settled at its full reserved amount.
- Iterations share one workspace keyed by the Loop run, so later iterations see earlier changes. Nothing is merged or pushed.
- An ACP reviewer reports no usage, so it is refused under `strict_budget` and its cost is not recorded otherwise. An OpenAI reviewer debits the parent account through the child task.
- A reviewer reply that is not the JSON object counts as an infrastructure failure.
- A daemon restart leaves a `running` Loop idle until it is resumed explicitly (UI "Retomar", `wave loop resume`).
- `wave loop start` drives the Loop in the foreground until it finishes or waits.
- The web view was type-checked and built, not exercised in a browser.
