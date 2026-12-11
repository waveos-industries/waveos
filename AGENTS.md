# WaveOS Agent Guide

## Architecture

- `crates/wave-core`: domain types, configuration, storage, and shared runtime primitives.
- `crates/wave-acp`: ACP protocol integration and agent process execution.
- `crates/wave-daemon`: local-first daemon, HTTP/SSE/IPC APIs, SQLite state, and embedded web assets (`crates/wave-daemon/assets/`).
- `crates/wave-cli`: CLI entrypoints (`wave ui`, daemon control, diagnostics).
- `web/`: React 19 + TypeScript frontend bundled with Bun (`web/build.ts`) into `crates/wave-daemon/assets/`.
- `scripts/`: workflow, git-hook, release, release-notes, and security-audit automation (tested under `scripts/tests/`).

## Toolchains

- Rust: pinned in `rust-toolchain.toml` (`edition = "2024"`, `rust-version = "1.100"`).
- Bun: pinned in `.bun-version` and `package.json` (`bun@1.4.5`).

## Code Constraints

- Rust workspace lints enforce `unsafe_code = "forbid"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.
- Frontend and scripts use `oxfmt` (`.oxfmtrc.json`) and `oxlint --deny-warnings` (`.oxlintrc.json`) with React Compiler enabled.
- Any change under `web/` must rebuild embedded assets via `make web` so `make assets-check` stays green.

## Verification Commands

- Full verification: `make verify`
- Rust checks: `make fmt`, `make lint`, `make test`, `make integration`
- Frontend checks: `make web` (`web-fmt`, `web-lint`, `web-typecheck`, `web-test`, `web-build`)
- Dead-code & React health: `make knip`, `make doctor`
- Workflow & hook tests: `make hooks-check`
- Security & dependency policy: `make security`

## Commits & PRs

- Format: `type: subject` (no scope), validated by `.commitlintrc.yaml` and `scripts/workflow.ts`.
- Allowed types: `feat`, `fix`, `refactor`, `perf`, `docs`, `test`, `build`, `ci`, `chore`, `revert`.
- Never add `Co-Authored-By`, `Signed-off-by`, or agent attribution lines.
- Non-docs PRs require a release-note fragment under `.release-notes/` (validated by `make release-notes-check`).
