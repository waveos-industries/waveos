# 08: Guarded publication and contributor handoff

Status: Implemented locally; remote/platform checks below remain pending where applicable. Dependencies: 07.

## Overview

Complete spec section 7 publication gates and contributor guidance. Publication needs explicit dispatch authorization plus verified external environment protection; code alone is insufficient. Separate reviewed archival/version preparation from artifact upload.

Read the [specification](../spec.md) and [implementation plan](../plan.md) before editing. This task is implemented in small reviewable steps; after each change, stop and report what changed and what comes next.

## Requirements

- MUST satisfy the referenced specification contract without duplicating business rules in workflow YAML.
- MUST preserve existing checks, unrelated files and user's staged/unstaged work.
- MUST avoid source comments unless requested, automatic commits and plaintext credentials.
- MUST provide the behavioral evidence below; no coverage percentage substitutes for observable correctness.

## Subtasks

- [x] Document install/uninstall, bypass and required CI behavior.
- [x] Describe reviewed release-preparation commits and archival.
- [x] Gate publication on exact identity, validated artifacts and protected environment.
- [x] Make retries recognize identical artifacts and reject conflicting content.
- [x] Record branch/environment protection verification or leave publication blocked.

## Implementation details

### Relevant and dependent files

- .github/workflows/release.yml
- README.md
- docs/verification.md
- .release-notes/README.md
- scripts/tests/release-fixtures.sh

New files are proposed implementation outputs and are not created by this planning task. If the current repository changes before execution, adjust paths in this task with a concrete reason before expanding scope.

### Related ADRs

[ADR-002](../adrs/002-husky-hooks.md), [ADR-004](../adrs/004-ci-platforms-and-trust.md), [ADR-005](../adrs/005-fragments-and-release.md)

## Deliverables

Protected publication path, idempotent digest checks, setup/recovery documentation and an external-settings checklist with actual status.

Behavior tests belong in isolated temporary repositories/directories or existing relevant suites; do not mutate this checkout's index for fixtures. Static configuration checks are appropriate when they verify an actual executable contract; do not add tests that merely mirror Markdown.

## Tests and acceptance criteria

- [x] Missing protection verification keeps workflow in rehearsal/draft mode.
- [x] Re-run with identical version/digests recognizes existing content without replacement.
- [x] Conflicting bytes for an existing release version fail safely.
- [x] PR jobs cannot access publication permissions or protected secrets.
- [x] Contributor instructions reproduce setup and explain intentional bypass consequences.

- [x] Affected local checks pass and actual command results are recorded.
- [x] Unrun remote/protected-environment checks remain explicitly pending.
- [x] Review report names changed files, outcome, limitations and the next unexecuted step.

## Scope boundary

Do not push, create tags/releases, change branch protection or configure secrets without explicit authorization.

## Verification evidence

See [progress.md](../progress.md) for commands and results. Local fixtures exercise the behavioral contracts. Real GitHub PR/release execution, Linux archive smoke and external protection configuration were not performed. No publication was authorized or attempted.
