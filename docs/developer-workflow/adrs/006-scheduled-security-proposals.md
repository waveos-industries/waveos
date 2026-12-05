# ADR-006: Scheduled audits and isolated security fix proposals

Date: 2026-12-05. Status: Implemented for review under the user's explicit security-audit request.

## Context

PR-only audits do not detect advisories published after the last commit. Bun lockfiles lack native Dependabot security-update support, and the user requires controlled commit messages without attribution trailers.

## Decision

Audit Cargo and both Bun roots daily. Apply only compatible corrections in a read-only job, re-audit and run the complete verification gates, then publish a digest-bound data-only proposal from an isolated write-permission job. Create proposals through GitHub's API and explicitly dispatch CI; never approve or merge automatically.

## Alternatives considered

Native Dependabot PRs alone cannot cover Bun security updates. Running dependency updates with repository write credentials mixes package execution and publication authority. Blanket latest-version updates introduce unrelated breaking changes and are outside the requested remediation scope.

## Consequences

The workflow has explicit manual failure paths when a safe fix is unavailable. Cargo may refresh other compatible lock entries. Daily scanning and verification consume runner minutes. The host requires a combined create/approve-PR capability, which needs a clear user decision even though this code never approves PRs. See [security-audit.md](../security-audit.md) for activation, boundaries and evidence.
