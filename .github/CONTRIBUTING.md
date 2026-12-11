# Contributing to WaveOS

Thanks for contributing to WaveOS.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (`rustup` picks it up automatically)
- Bun pinned in `.bun-version` (`1.4.5`)

## Local setup

```bash
make dependencies
make hooks-install
```

## Development workflow

- Run the daemon + web UI locally: `bun run dev`
- Rebuild and verify the frontend (`oxfmt`, `oxlint`, `tsc`, tests, bundle): `make web`
- Run Rust checks: `make fmt && make lint && make test && make integration`
- Run full verification before opening a PR: `make verify`
- Optional frontend health checks: `make knip` and `make doctor`

## Commit format

Commits follow `type: subject` (without scope), enforced by `.commitlintrc.yaml` and `.husky/commit-msg`:

- Allowed types: `feat`, `fix`, `refactor`, `perf`, `docs`, `test`, `build`, `ci`, `chore`, `revert`
- Do not include `Co-Authored-By`, `Signed-off-by`, or automated attribution trailers

## Pull requests

- Keep PRs focused and fill out `.github/PULL_REQUEST_TEMPLATE.md`
- Rebuild embedded assets (`make web`) whenever `web/` changes
- Add a release-note fragment under `.release-notes/` for user-facing or runtime changes
