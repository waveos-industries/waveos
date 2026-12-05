# 01: Canonical commands, runtime pinning and asset ordering

Status: Implemented locally; remote/platform checks below remain pending where applicable. Dependencies: None.

## Overview

Implement spec sections 1–3. Preserve the Rust pin; verify a compatible Bun release using official sources and commit that selection consistently. Make commands share one definition of frontend, Rust, security and integration gates. Explicit dependency edges prevent parallel asset writers.

Read the [specification](../spec.md) and [implementation plan](../plan.md) before editing. This task is implemented in small reviewable steps; after each change, stop and report what changed and what comes next.

## Requirements

- MUST satisfy the referenced specification contract without duplicating business rules in workflow YAML.
- MUST preserve existing checks, unrelated files and user's staged/unstaged work.
- MUST avoid source comments unless requested, automatic commits and plaintext credentials.
- MUST provide the behavioral evidence below; no coverage percentage substitutes for observable correctness.

## Subtasks

- [x] Map existing commands and lockfiles before edits.
- [x] Add canonical Make dependencies and any asset-check script required by section 3.
- [x] Pin the verified Bun version and document clean dependency installation.
- [x] Run the commands against a clean build and deliberately stale assets.

## Implementation details

### Relevant and dependent files

- Makefile
- package.json
- web/build.ts
- docs/verification.md

New files are proposed implementation outputs and are not created by this planning task. If the current repository changes before execution, adjust paths in this task with a concrete reason before expanding scope.

### Related ADRs

[ADR-001](../adrs/001-canonical-validation.md), [ADR-003](../adrs/003-embedded-assets.md)

## Deliverables

make verify and make build invoke the documented gates in order; make assets-check is non-mutating to source/index and detects inventory/byte drift.

Behavior tests belong in isolated temporary repositories/directories or existing relevant suites; do not mutate this checkout's index for fixtures. Static configuration checks are appropriate when they verify an actual executable contract; do not add tests that merely mirror Markdown.

## Tests and acceptance criteria

- [x] A deliberately edited app.js fails assets-check without modifying the Git index.
- [x] Added/removed generated output fails inventory validation.
- [x] make -j verify cannot compile Rust before asset generation finishes.
- [x] Two identical frontend builds produce identical expected outputs.

- [x] Affected local checks pass and actual command results are recorded.
- [x] Unrun remote/protected-environment checks remain explicitly pending.
- [x] Review report names changed files, outcome, limitations and the next unexecuted step.

## Scope boundary

No broad formatting rollout or lockfile workspace migration.

## Verification evidence

See [progress.md](../progress.md) for commands and results. Local fixtures exercise the behavioral contracts. Real GitHub PR/release execution, Linux archive smoke and external protection configuration were not performed. No publication was authorized or attempted.
