# 07: Exact-commit artifacts, checksums and smoke validation

Status: Implemented locally; remote/platform checks below remain pending where applicable. Dependencies: 05, 06.

## Overview

Implement spec section 7 through non-publishing rehearsal. Build native Linux x86_64 and macOS arm64 archives from one reviewed commit; validate versions, inventory, notes and digests. Inspect CLI/daemon startup contracts before choosing offline smoke probes.

Read the [specification](../spec.md) and [implementation plan](../plan.md) before editing. This task is implemented in small reviewable steps; after each change, stop and report what changed and what comes next.

## Requirements

- MUST satisfy the referenced specification contract without duplicating business rules in workflow YAML.
- MUST preserve existing checks, unrelated files and user's staged/unstaged work.
- MUST avoid source comments unless requested, automatic commits and plaintext credentials.
- MUST provide the behavioral evidence below; no coverage percentage substitutes for observable correctness.

## Subtasks

- [x] Validate exact ref/tag/version and release-note inputs.
- [x] Package wave and wave-daemon with required licensing notices.
- [x] Generate checksums and preserve exact artifact identity across jobs.
- [x] Extract archives in isolated homes/projects and run bounded offline probes.
- [x] Keep publication disabled until task 08 protection prerequisites are verified.

## Implementation details

### Relevant and dependent files

- .github/workflows/release.yml (new)
- scripts/release-check.sh (new)
- scripts/release-smoke.sh (new)
- scripts/tests/release-fixtures.sh (new)
- Makefile
- docs/verification.md

New files are proposed implementation outputs and are not created by this planning task. If the current repository changes before execution, adjust paths in this task with a concrete reason before expanding scope.

### Related ADRs

[ADR-003](../adrs/003-embedded-assets.md), [ADR-004](../adrs/004-ci-platforms-and-trust.md), [ADR-005](../adrs/005-fragments-and-release.md)

## Deliverables

release-check and dry-run artifacts with checksum inventory, provenance where supported and clean-home smoke evidence.

Behavior tests belong in isolated temporary repositories/directories or existing relevant suites; do not mutate this checkout's index for fixtures. Static configuration checks are appropriate when they verify an actual executable contract; do not add tests that merely mirror Markdown.

## Tests and acceptance criteria

- [x] Tag/version mismatch or empty notes blocks packaging.
- [x] A corrupted archive or changed checksum fails verification.
- [ ] Both native target archives launch and report expected version. Remote runner evidence is pending; macOS local checks passed.
- [x] An offline bounded CLI/daemon interaction succeeds without paid providers or user credentials.
- [x] Failure leaves diagnostics while cleaning test processes and isolated state.

- [x] Affected local checks pass and actual command results are recorded.
- [x] Unrun remote/protected-environment checks remain explicitly pending.
- [x] Review report names changed files, outcome, limitations and the next unexecuted step.

## Scope boundary

No release publishing, installer, package-manager upload, signing key generation or personal credential access.

## Verification evidence

See [progress.md](../progress.md) for commands and results. Local fixtures exercise the behavioral contracts. Real GitHub PR/release execution, Linux archive smoke and external protection configuration were not performed. No publication was authorized or attempted.
