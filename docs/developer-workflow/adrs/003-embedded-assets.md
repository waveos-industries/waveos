# ADR-003: Tracked assets with a drift contract

Date: 2026-12-05. Status: Accepted by user review on 2026-12-05.

## Context

The web build writes files embedded in the Rust binary. Current CI rebuilds those tracked files without detecting stale committed output.

## Decision

Retain tracked assets for source build compatibility. Pin the build runtime, verify full output inventory and bytes against committed assets, and build Rust with the exact verified output.

## Alternatives considered

Removing tracked assets simplifies reviews but changes build prerequisites. Accepting all rebuilt output hides drift between reviewed source and embedded files.

## Consequences

Bundle changes stay in diffs. Determinism must be measured before enforcement across OSes. Unexpected added and removed outputs are errors; no auto-commit or silent cleanup may hide them.

## Verification

Local implementation and verification are recorded in [progress.md](../progress.md). GitHub execution and external protection configuration remain pending as stated there.
