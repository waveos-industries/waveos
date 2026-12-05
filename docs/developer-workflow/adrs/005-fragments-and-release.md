# ADR-005: Reviewed change fragments and guarded publication

Date: 2026-12-05. Status: Accepted by user review on 2026-12-05.

## Context

There is no release-note or artifact publication contract in the inspected main branch. New user-visible behavior needs upgrade guidance tied to delivered versions.

## Decision

Use Markdown fragments, deterministic rendering and reviewed archival in a release-preparation commit. Build from exact commit/tag, validate archives and checksums, then publish only through an authorized protected environment.

## Alternatives considered

Commit-subject changelogs miss migration detail. Handwritten release summaries lose per-change ownership. Automated package-manager distribution adds channels before the binary contract is stable.

## Consequences

PR policy needs justified exemptions. Environment reviewers require external configuration. Publication retries compare digests and cannot overwrite conflicting version contents. Homebrew/npm/signing remain deferred.

## Verification

Local implementation and verification are recorded in [progress.md](../progress.md). GitHub execution and external protection configuration remain pending as stated there.
