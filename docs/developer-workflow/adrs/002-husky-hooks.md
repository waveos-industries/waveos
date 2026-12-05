# ADR-002: Husky with explicit, non-mutating hooks

Date: 2026-12-05. Status: Accepted by user review on 2026-12-05.

## Context

The user explicitly requested .husky to establish a shared standard; the root package currently has no hook tooling.

## Decision

Add Husky at the root with explicit local installation. pre-commit validates staged content, commit-msg enforces a small documented grammar, and pre-push checks the pushed refs. All rule scripts are CI-testable and no hook auto-stages or autoformats.

## Alternatives considered

Native .githooks would avoid a JS dependency but does not meet the user's chosen tooling. Commitlint adds packages for a grammar a small script can own; reconsider only if grammar becomes complex.

## Consequences

Root tooling introduces a lockfile and setup step. Hooks are bypassable and CI stays authoritative. Snapshot testing is needed for partial staging. Existing custom hooksPath requires approval before replacement.

## Verification

Local implementation and verification are recorded in [progress.md](../progress.md). GitHub execution and external protection configuration remain pending as stated there.
