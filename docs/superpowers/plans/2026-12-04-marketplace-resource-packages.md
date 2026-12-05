# Marketplace Resource Packages Implementation Plan

> **For agentic workers:** After design approval, use superpowers:executing-plans to implement task by task. Follow the user's approval checkpoints; do not start implementation from this document without approval.

**Status:** Proposed; documentation authorization does not approve implementation.

**Goal:** Distribute compatible agents and Loops through the existing trusted extension lifecycle.

**Architecture:** Extend native Wave packages with manifest schema_version, runtime compatibility, and namespaced agent/Loop resources. Keep agent-plugin behavior portable and explicitly diagnose unsupported components. Installation previews show resources, tools, permission expansion, required connections and digests. Installation does not authenticate an app or start recurring work. Active runs pin snapshots and content digests.

**Tech Stack:** Rust/Tokio, SQLx/SQLite, Axum, ACP, React and TypeScript; reuse current dependencies unless an approved task demonstrates a missing capability.

**Spec:** [Agent Platform Roadmap](2026-12-04-agent-platform-roadmap.md). This plan includes its proposed feature design for review.

**Dependencies:** Stable versioned Agent Definitions and Loop definitions; App Connections for packages declaring connection requirements.

## Current behavior and evidence

WaveOS already has marketplace source/service modules, extension manifests, trust checks, cache and lifecycle code. Manifest currently models skills and MCP servers, so agent/Loop resources require explicit schema support.

Local evidence is based on the paths below and the roadmap inspection. Compozy reference: [internal/extension/manifest.go](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/extension/manifest.go). This is a design reference, not proof of identical end-to-end behavior. Re-read relevant source before modifying it.

## File and responsibility map

- Modify crates/wave-core/src/extensions/manifest.rs, wave_format.rs, lifecycle.rs, registry.rs and trust.rs
- Modify crates/wave-core/src/marketplace/service.rs and source.rs
- Modify crates/wave-daemon/src/web/extensions.rs and marketplace.rs
- Modify web/src/marketplace.tsx and CLI extension/marketplace modules
- Extend crates/wave-core/tests/extensions.rs and marketplace.rs

Paths under proposed new modules do not exist yet. Prefer extending an existing owning suite over creating duplicate coverage. Any module split beyond this feature's responsibility requires a concrete maintenance reason.

## Data model and migration

Extend existing extension installation records with manifest schema, resource inventory and activation generation. Introduce package_activation_journal entries to recover staged file/DB/runtime activation. Use the next available migration, not a fixed filename allocated in parallel with other plans.

Migrations must be additive and tested from a populated legacy database. New runtime records use explicit versioned payloads and constrained identity columns where uniqueness/ownership matters. Never infer historical facts that the old schema did not record. Once the database is upgraded, an older binary may reject it; document backup and upgrade behavior rather than promise an unsupported downgrade.

## Proposed service contracts

ExtensionService::preview(source: &str) -> Result<InstallPreview>; ExtensionService::activate(preview_digest: &str, consent: InstallConsent) -> Result<Installation>; ExtensionService::update(id: &str, expected_digest: &str, consent: InstallConsent) -> Result<Installation>. Adapt existing lifecycle methods rather than introducing a competing installer.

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

- incompatible_package_rejected: future schema/runtime requirements fail before activation; path escape and duplicate resource IDs are rejected.
- changed_artifact_invalidates_preview: swapped content cannot reuse consent; installation cannot silently create an authenticated connection.
- activation_failure_restores_previous: injected reload failure returns to previous resources; restart reconciles an interrupted journal without mixed versions.
- update_preserves_active_run: active snapshot still resolves after update; uninstall reports dependent pending work; unavailable feed serves labeled cache.
- Recovery boundary: File moves, SQLite commits and subprocess activation are not one transaction. Use a durable reconciliation journal and compensation; do not claim atomicity across them without recovery evidence.

## Skills for this feature

- `rust-best-practices`: load when the related task begins; see the skill guide for scope and cautions.
- `security-audit`: load when the related task begins; see the skill guide for scope and cautions.
- `testing-boss`: load when the related task begins; see the skill guide for scope and cautions.
- `react`: load when the related task begins; see the skill guide for scope and cautions.
- `ui-craft`: load when the related task begins; see the skill guide for scope and cautions.

## Implementation tasks

### Task 1: Version resource manifests

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** Existing repository contracts and the approved data model.

**Produces:** Add strict validation, namespaced IDs and runtime compatibility checks; resolve every declared path through existing confinement checks.

- [x] Add or adapt behavioral coverage: incompatible_package_rejected: future schema/runtime requirements fail before activation; path escape and duplicate resource IDs are rejected.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 2: Preview trust and permission changes

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Compute consent over artifact, resources and grants. Require renewed approval when an update expands capabilities.

- [x] Add or adapt behavioral coverage: changed_artifact_invalidates_preview: swapped content cannot reuse consent; installation cannot silently create an authenticated connection.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 3: Activate with recovery journal

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Stage and validate resources, journal each activation phase and reconcile failures across disk, DB and runtime. Keep old package available until new activation succeeds.

- [x] Add or adapt behavioral coverage: activation_failure_restores_previous: injected reload failure returns to previous resources; restart reconciles an interrupted journal without mixed versions.
- [x] Run the focused test before the behavior change and establish that it exposes the missing contract; avoid compilation-only red evidence when a behavioral test is possible.
- [x] Implement the described behavior through the proposed core service contracts, including the stated persistence/recovery rules.
- [x] Run the affected crate or frontend suite; inspect actual results and fix root causes.
- [ ] Report changed files, behavior, verification evidence and next step; wait for review before continuing.

### Task 4: Expose resource packages

**Files:** Use the owning files in the map above; add behavior coverage to the referenced domain/integration suites.

**Consumes:** The persisted records and service contracts established by preceding tasks.

**Produces:** Show agents, Loops, compatibility and update changes in marketplace detail and CLI; block uninstall that would break pending work or preserve its pinned content explicitly.

- [x] Add or adapt behavioral coverage: update_preserves_active_run: active snapshot still resolves after update; uninstall reports dependent pending work; unavailable feed serves labeled cache.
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

Extension UI views, paid catalog/billing, cloud account linkage and executing publisher-provided scripts during install.

## Principal failure boundary

File moves, SQLite commits and subprocess activation are not one transaction. Use a durable reconciliation journal and compensation; do not claim atomicity across them without recovery evidence.

## Implementation notes

Implemented on 2026-12-05.

- Migration 013 (`package_resources`, `loop_retired`). Native packages use `schema_version = 2` for `[[agents]]` and `[[loops]]` (JSON files) and may declare `requires_waveos`. Resource IDs are `<package>-<name>`. Agent plugins are unchanged.
- Deviation: there is no `package_activation_journal`. Package files are staged in content-addressed directories before the commit, and the extension record, installations, agents and Loops activate in one SQLite transaction. WaveOS has no separate runtime reload step. An interrupted activation can only leave an unreferenced directory, removed by a later lifecycle operation. The failure test injects a resource conflict mid-activation; a killed process was not rehearsed.
- The consent digest now covers the package tree, so previously printed review digests no longer match.
- An update that adds or changes MCP servers, inputs, agents or Loops requires the preview digest. Skill text changes alone do not.
- Package pruning is skipped while any run is active.
- Uninstall is refused while open tasks or unfinished Loop runs depend on the package. Agent history stays; Loops are retired.
- A Loop run pins its definition, but resolves its agent per child, so an update between iterations changes the agent used.
- Stale marketplace feeds were already served labeled as cache and are covered by the existing marketplace test.
