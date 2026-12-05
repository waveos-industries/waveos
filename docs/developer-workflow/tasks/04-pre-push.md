# 04: Pushed-ref validation without silent skips

Status: Implemented locally; remote/platform checks below remain pending where applicable. Dependencies: 01, 02.

## Overview

Implement spec section 4 pre-push. Use stdin tuples from Git, support every pushed ref, classify renamed/deleted inputs, and handle unavailable history conservatively. Paths and untrusted ref names must never become executable shell code.

Read the [specification](../spec.md) and [implementation plan](../plan.md) before editing. This task is implemented in small reviewable steps; after each change, stop and report what changed and what comes next.

## Requirements

- MUST satisfy the referenced specification contract without duplicating business rules in workflow YAML.
- MUST preserve existing checks, unrelated files and user's staged/unstaged work.
- MUST avoid source comments unless requested, automatic commits and plaintext credentials.
- MUST provide the behavioral evidence below; no coverage percentage substitutes for observable correctness.

## Subtasks

- [x] Parse multi-ref push input and distinguish deletion from creation/update.
- [x] Resolve a trustworthy comparison range without hidden network access.
- [x] Classify paths including global configuration and lockfile invalidation.
- [x] Run selected gates and exercise remote/ref fixtures.

## Implementation details

### Relevant and dependent files

- .husky/pre-push (new)
- scripts/hooks/pre-push.sh (new)
- scripts/hooks/classify-paths.sh (new)
- scripts/tests/pre-push.sh (new)
- Makefile

New files are proposed implementation outputs and are not created by this planning task. If the current repository changes before execution, adjust paths in this task with a concrete reason before expanding scope.

### Related ADRs

[ADR-002](../adrs/002-husky-hooks.md)

## Deliverables

Pre-push selects canonical checks for the actual pushed commits; explicit bypass is documented and CI remains mandatory.

Behavior tests belong in isolated temporary repositories/directories or existing relevant suites; do not mutate this checkout's index for fixtures. Static configuration checks are appropriate when they verify an actual executable contract; do not add tests that merely mirror Markdown.

## Tests and acceptance criteria

- [x] An update to a non-main branch compares the intended remote ref.
- [x] New branches with absent history choose full checks or actionable failure.
- [x] Deleted refs skip code checks; renamed/deleted files still invalidate affected gates.
- [x] A multi-ref push cannot ignore a failing second ref.
- [x] Spaces, leading dashes and shell metacharacters in fixture paths remain data.
- [x] No automatic bypass occurs for agent environment markers.

- [x] Affected local checks pass and actual command results are recorded.
- [x] Unrun remote/protected-environment checks remain explicitly pending.
- [x] Review report names changed files, outcome, limitations and the next unexecuted step.

## Scope boundary

No hardcoded assumption that origin/main always exists and no hidden git fetch.

## Verification evidence

See [progress.md](../progress.md) for commands and results. Local fixtures exercise the behavioral contracts. Real GitHub PR/release execution, Linux archive smoke and external protection configuration were not performed. No publication was authorized or attempted.
