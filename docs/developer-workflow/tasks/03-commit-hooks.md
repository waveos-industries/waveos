# 03: Staged checks and commit-message rules

Status: Implemented locally; remote/platform checks below remain pending where applicable. Dependencies: 02.

## Overview

Implement spec section 4 pre-commit and commit-msg contracts. Validate the index snapshot, not the working tree; preserve partial staging. A local grammar validator owns ordinary message/title syntax and allowed Git workflow exceptions.

Read the [specification](../spec.md) and [implementation plan](../plan.md) before editing. This task is implemented in small reviewable steps; after each change, stop and report what changed and what comes next.

## Requirements

- MUST satisfy the referenced specification contract without duplicating business rules in workflow YAML.
- MUST preserve existing checks, unrelated files and user's staged/unstaged work.
- MUST avoid source comments unless requested, automatic commits and plaintext credentials.
- MUST provide the behavioral evidence below; no coverage percentage substitutes for observable correctness.

## Subtasks

- [x] Create index-snapshot validation without source autofix or git add.
- [x] Implement the documented message grammar and attribution exclusions.
- [x] Add safe handling of whitespace/NUL-delimited filenames.
- [x] Add isolated hook fixtures and run make hooks-check.

## Implementation details

### Relevant and dependent files

- .husky/pre-commit (new)
- .husky/commit-msg (new)
- scripts/hooks/pre-commit.sh (new)
- scripts/check-commit-message.sh (new)
- scripts/tests/commit-hooks.sh (new)
- Makefile

New files are proposed implementation outputs and are not created by this planning task. If the current repository changes before execution, adjust paths in this task with a concrete reason before expanding scope.

### Related ADRs

[ADR-002](../adrs/002-husky-hooks.md)

## Deliverables

Versioned pre-commit/commit-msg entrypoints and fixture-based checks reusable by CI.

Behavior tests belong in isolated temporary repositories/directories or existing relevant suites; do not mutate this checkout's index for fixtures. Static configuration checks are appropriate when they verify an actual executable contract; do not add tests that merely mirror Markdown.

## Tests and acceptance criteria

- [x] A staged formatting failure is rejected even if the working copy is fixed.
- [x] Valid staged content passes with unrelated invalid unstaged hunks; index and working files remain byte-identical.
- [x] Valid feat/chore subjects pass; empty subject, unsupported type and forbidden attribution trailers fail.
- [x] Merge, revert and fixup/squash exceptions behave as documented.
- [x] Missing tool produces an actionable failure rather than silent skip.

- [x] Affected local checks pass and actual command results are recorded.
- [x] Unrun remote/protected-environment checks remain explicitly pending.
- [x] Review report names changed files, outcome, limitations and the next unexecuted step.

## Scope boundary

Do not install formatters or alter all frontend files merely to establish a baseline.

## Verification evidence

See [progress.md](../progress.md) for commands and results. Local fixtures exercise the behavioral contracts. Real GitHub PR/release execution, Linux archive smoke and external protection configuration were not performed. No publication was authorized or attempted.
