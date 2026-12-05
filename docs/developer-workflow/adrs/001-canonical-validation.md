# ADR-001: Canonical validation commands

Date: 2026-12-05. Status: Accepted by user review on 2026-12-05.

## Context

Make verify currently omits the frontend while CI spells out both sets of checks. Drift in command ownership can make a local pass weaker than CI.

## Decision

Make and small scripts own checks. CI and hooks invoke those commands at appropriate scope. Rust uses rust-toolchain.toml and Bun is selected, verified and pinned consistently. Root and web keep separate lockfiles.

## Alternatives considered

Duplicating commands in each workflow is easy initially but creates divergence. Turborepo is unnecessary for this repository's current size.

## Consequences

Make prerequisites must serialize asset generation even with -j. Security checks that need fresh advisory data stay distinct from offline checks. Some narrow hook checks require additional script entrypoints.

## Verification

Local implementation and verification are recorded in [progress.md](../progress.md). GitHub execution and external protection configuration remain pending as stated there.
