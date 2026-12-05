# 02: Explicit Husky installation and root tooling

Status: Implemented locally; remote/platform checks below remain pending where applicable. Dependencies: 01.

## Overview

Implement spec sections 1 and 4 installation behavior. Resolve exact current-compatible Husky tooling and create a frozen root lockfile separately from web/bun.lock. Explicit setup must target only this checkout. No actual hook installation is authorized during planning.

Read the [specification](../spec.md) and [implementation plan](../plan.md) before editing. This task is implemented in small reviewable steps; after each change, stop and report what changed and what comes next.

## Requirements

- MUST satisfy the referenced specification contract without duplicating business rules in workflow YAML.
- MUST preserve existing checks, unrelated files and user's staged/unstaged work.
- MUST avoid source comments unless requested, automatic commits and plaintext credentials.
- MUST provide the behavioral evidence below; no coverage percentage substitutes for observable correctness.

## Subtasks

- [x] Review official Husky setup for the selected version.
- [x] Add exact root dependency and frozen lockfile.
- [x] Implement explicit install/uninstall with custom hooksPath conflict handling.
- [x] Exercise isolated repositories and worktrees.

## Implementation details

### Relevant and dependent files

- package.json
- bun.lock (new)
- .husky/ (new)
- Makefile
- scripts/hooks/install.sh (new)
- scripts/tests/hooks-install.sh (new)

New files are proposed implementation outputs and are not created by this planning task. If the current repository changes before execution, adjust paths in this task with a concrete reason before expanding scope.

### Related ADRs

[ADR-001](../adrs/001-canonical-validation.md), [ADR-002](../adrs/002-husky-hooks.md)

## Deliverables

make hooks-install/uninstall and a documented root dependency installation command; CI can install dependencies without installing hooks.

Behavior tests belong in isolated temporary repositories/directories or existing relevant suites; do not mutate this checkout's index for fixtures. Static configuration checks are appropriate when they verify an actual executable contract; do not add tests that merely mirror Markdown.

## Tests and acceptance criteria

- [x] Install changes only local repository hook configuration.
- [x] Existing custom hooksPath is preserved and setup fails with actionable guidance.
- [x] Repeated install/uninstall is idempotent; uninstall cannot clear another tool's setting.
- [x] CI installation with ignore-scripts leaves hooks uninstalled.

- [x] Affected local checks pass and actual command results are recorded.
- [x] Unrun remote/protected-environment checks remain explicitly pending.
- [x] Review report names changed files, outcome, limitations and the next unexecuted step.

## Scope boundary

Do not modify global Git configuration or rewrite AGENTS.md/skill files.

## Verification evidence

See [progress.md](../progress.md) for commands and results. Local fixtures exercise the behavioral contracts. Real GitHub PR/release execution, Linux archive smoke and external protection configuration were not performed. No publication was authorized or attempted.
