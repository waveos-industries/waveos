# Versioned Agent Definitions Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Provide reusable agents whose effective instructions, resources, model and permissions are reproducible for every run.

**Architecture:** AgentDefinition is a versioned, profile-scoped configuration; AgentInstance is a runtime concept deferred to recurring agents. Definitions include instructions, model selection, skill references, connection bindings, allowed tool patterns, and limits. Configuration profiles and agent definitions remain distinct. Resolve effective grants as the intersection of workspace policy, agent restrictions, available extension grants and applicable explicit approvals. Adapters must report unsupported restrictions rather than claim enforcement they cannot provide.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Durable Runs and Sessions for resolved configuration snapshots.

## Current behavior and evidence

web/catalog.rs stores custom Agent documents containing id, name, description, tier and model. Engine reads the selected document's model. Existing profiles and extension resources already provide configuration scopes.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/extension/manifest.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/extension/manifest.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Create crates/wave-core/src/agents.rs
- Modify crates/wave-core/src/engine.rs, context.rs, profile.rs, lib.rs and store.rs
- Modify crates/wave-daemon/src/web/catalog.rs and crates/wave-cli/src/args.rs and commands.rs
- Modify web/src/agents.tsx and types.ts
- Add crates/wave-core/tests/agents.rs; extend existing CLI and web suites

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Add agent_definitions(profile_id, id, revision, schema_version, payload, digest, archived_at), keyed by scope/id/revision. Definitions are immutable revisions; a separate active revision pointer selects future runs. Migrate custom documents to revision 1; preserve fast/deep routing presets as existing configuration. Runs store the resolved snapshot and resource digests.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

AgentService::resolve(profile_id: &str, agent_id: &str) -> Result<ResolvedAgent>; AgentService::publish(profile_id: &str, definition: AgentDefinition, expected_revision: Option<u64>) -> Result<AgentRevision>. Publish uses optimistic concurrency. ResolvedAgent contains instructions, model, resource digests and EffectivePolicy.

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

- agent_migration_preserves_model: custom agent migration keeps model settings; invalid resource references fail before execution; conflicting revision updates return conflict.
- agent_snapshot_is_stable: changing an agent or resource does not change an active Run; missing skills fail before a provider call.
- agent_cannot_expand_grants: a broader agent grant cannot override workspace denial; advisory transport is identified explicitly.
- agent_surface_parity: equivalent CLI and HTTP inputs resolve the same snapshot; deleting an agent preserves historical Run snapshots.
- Recovery boundary: Prompt instructions are not a security boundary. Distinguish policy enforcement from behavioral guidance in both records and UI.

## Skills for this feature

- `rust-best-practices`: load when the related task begins; see the skill guide for scope and cautions.
- `llm-security`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.
- `ui-craft`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Move definition ownership into core

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Introduce validation and revision storage; preserve existing custom agents and built-in tier behavior through adapters.

- [x] Add or adapt behavioral coverage: agent_migration_preserves_model: custom agent migration keeps model settings; invalid resource references fail before execution; conflicting revision updates return conflict.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Resolve instructions and resources

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Integrate explicit skills and connection references with context slicing and MCP runtime; record digests and resolution diagnostics.

- [x] Add or adapt behavioral coverage: agent_snapshot_is_stable: changing an agent or resource does not change an active Run; missing skills fail before a provider call.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Enforce effective policy

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Apply restrictions before dispatch and tool authorization; reject execution modes that cannot enforce a requested hard restriction.

- [x] Add or adapt behavioral coverage: agent_cannot_expand_grants: a broader agent grant cannot override workspace denial; advisory transport is identified explicitly.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Expose agent management

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Use shared core validation from CLI and HTTP; show revision, resources and capabilities in the existing agents UI.

- [x] Add or adapt behavioral coverage: agent_surface_parity: equivalent CLI and HTTP inputs resolve the same snapshot; deleting an agent preserves historical Run snapshots.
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

Personality marketplaces, autonomous agent instances, implicit memory extraction and agent teams.

## Principal failure boundary

Prompt instructions are not a security boundary. Distinguish policy enforcement from behavioral guidance in both records and UI.

## Implementation notes

Implemented on 2026-12-04.

- Migration 009. Custom `agents` documents are imported once as revision 1 with a global scope (`profile_id = ''`), so every profile still sees them. New agents belong to the active profile.
- Limits implemented: `max_attempts` and `timeout_secs`, never above workspace policy. Per-agent money limits are not part of the definition.
- MCP bindings are server names (`extension-server`). `None` keeps every enabled resource, matching the previous behavior.
- Tool restrictions are advisory over ACP and rejected when marked required. The OpenAI transport exposes no tools, so they hold trivially there.
- Skill selection and its digest are pinned per run. The skill file itself is read by path by the agent, so editing it on disk mid-run is visible to the agent even though the run records the original digest.
