# ADR-004: Platform CI with stable gates and restricted trust

Date: 2026-12-05. Status: Accepted by user review on 2026-12-05.

## Context

Current CI is one Linux job despite macOS-specific code. It has pinned Actions and read-only permissions that should be retained.

## Decision

Split checks into bounded jobs, cover Linux/macOS, preserve IPC and dependency checks, and aggregate required results into Verify. Add runtime-aware caches and PR cancellation. Keep publication permissions out of PR jobs.

## Alternatives considered

A single job is simpler but slower to diagnose. Copying Compozy's full matrix, merge queue and remote cache adds unneeded operations. Path filtering is deferred until timings justify it.

## Consequences

Required-check names need an explicit branch-protection migration. Skips and cancellations must fail required aggregates. Shared caches cannot be writable by untrusted PR execution.

## Verification

Local implementation and verification are recorded in [progress.md](../progress.md). GitHub execution and external protection configuration remain pending as stated there.
