# 06: Fragments, deterministic rendering and PR policy

Status: Implemented locally; remote/platform checks below remain pending where applicable. Dependencies: 01, 05.

## Overview

Implement spec section 6. One validator/renderer owns metadata, deterministic ordering, exemptions and breaking-change guidance. PR text is untrusted input supplied via structured event data rather than injected shell text.

Read the [specification](../spec.md) and [implementation plan](../plan.md) before editing. This task is implemented in small reviewable steps; after each change, stop and report what changed and what comes next.

## Requirements

- MUST satisfy the referenced specification contract without duplicating business rules in workflow YAML.
- MUST preserve existing checks, unrelated files and user's staged/unstaged work.
- MUST avoid source comments unless requested, automatic commits and plaintext credentials.
- MUST provide the behavioral evidence below; no coverage percentage substitutes for observable correctness.

## Subtasks

- [x] Define fragment examples and strict metadata validation.
- [x] Render from explicit version and fragment inventory.
- [x] Validate changed-file requirements and justified PR-body exemptions.
- [x] Test initial release, subsequent range and archive preparation behavior.

## Implementation details

### Relevant and dependent files

- .release-notes/README.md (new)
- scripts/release-notes.ts (new)
- scripts/tests/release-notes.test.ts (new)
- .github/workflows/ci.yml
- Makefile

New files are proposed implementation outputs and are not created by this planning task. If the current repository changes before execution, adjust paths in this task with a concrete reason before expanding scope.

### Related ADRs

[ADR-005](../adrs/005-fragments-and-release.md)

## Deliverables

release-notes-check plus deterministic rendered notes; validation never archives or edits fragments.

Behavior tests belong in isolated temporary repositories/directories or existing relevant suites; do not mutate this checkout's index for fixtures. Static configuration checks are appropriate when they verify an actual executable contract; do not add tests that merely mirror Markdown.

## Tests and acceptance criteria

- [x] Unknown type, empty body, duplicate identity and malformed metadata fail.
- [x] Breaking fragment without migration guidance fails; incompatible version increment fails.
- [x] Same inputs yield identical bytes regardless of time or directory enumeration.
- [x] User-visible code change without fragment/exemption fails; docs-only change passes.
- [x] PR-body metacharacters remain text and cannot run commands.
- [x] Validation leaves active fragments and archives unchanged.

- [x] Affected local checks pass and actual command results are recorded.
- [x] Unrun remote/protected-environment checks remain explicitly pending.
- [x] Review report names changed files, outcome, limitations and the next unexecuted step.

## Scope boundary

Do not auto-write release claims using an LLM or commit messages.

## Verification evidence

See [progress.md](../progress.md) for commands and results. Local fixtures exercise the behavioral contracts. Real GitHub PR/release execution, Linux archive smoke and external protection configuration were not performed. No publication was authorized or attempted.
