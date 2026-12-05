# Developer Workflow, CI and Releases

Status: Implemented and verified locally after user review on 2026-12-05. GitHub workflow execution and external protection configuration are pending; see [progress.md](progress.md).

Branch: `docs/developer-workflow-ci-releases`, created from local `main` at `c3e674b`. The remote branch was not fetched; this baseline is the locally available main.

## Review order

1. [Technical specification](spec.md): scope, command contracts and acceptance requirements.
2. [Architecture decisions](adrs/README.md): rationale, alternatives and consequences.
3. [Implementation plan](plan.md): delivery order and review checkpoints.
4. [Task index](tasks/README.md): small implementation units and verification.

The user approved the complete planning set and authorized continuous implementation of all eight tasks. Husky is installed in this checkout. No commit, push, publication or external protection change was performed.

## Intended outcome

A contributor gets fast feedback from versioned Husky hooks, runs the same canonical checks locally and in CI, records user-facing changes in release-note fragments, and produces release artifacts from an exact reviewed commit. CI remains authoritative even when local hooks are skipped.

## Reference baseline

The inspected Compozy snapshot is `ed10e3e20a01ff8f0a52404b6fc62195545ad6d5`. Relevant references are its [.husky](https://github.com/compozy/compozy/tree/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/.husky), [CI](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/.github/workflows/ci.yml), [release-note example](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/.release-notes/archive/v0.8.2/rename-devices-computers.md), and [release-body validation](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/scripts/validate-release-body.sh).

Compozy's PR release-note dispatch workflow is disabled with `if: false` in that snapshot. Do not depend on it. This feature adopts selected contracts, not GoReleaser, Go tooling, cloud publishing, desktop builds or the full monorepo pipeline.

## Completion boundary

Complete the approved tasks with evidence, including isolated Git hook fixtures and a non-publishing release rehearsal. Actual release publication requires separate explicit authorization. Platform support is Linux and macOS; Windows distribution is outside this feature.

## Subsequent security automation

The user also requested [daily dependency audits and automatic fix proposals](security-audit.md). [ADR-006](adrs/006-scheduled-security-proposals.md) records the separate read-only validation and data-only PR publisher. This extends the original eight tasks and does not enable automatic merges.
