# First release (v0.1.0)

Goal: publish v0.1.0 so it can be installed with `curl | sh` and Homebrew. Release notes live in [`.release-notes/`](../../.release-notes/README.md).

## Tasks

| # | Task | Status |
|---|---|---|
| 1 | Show full task IDs in the CLI | in review |
| 2 | Name the missing agent program in errors | in review |
| 3 | Show untracked files in the change view | in review |
| 4 | Opt in to advisory budget from the agent form | in review |
| 5 | Add `install.sh` with SHA256 verification | pending |
| 6 | Add the Homebrew tap and formula | pending |
| 7 | Document installation in the README | pending |
| 8 | Scan history for secrets and make the repository public | pending |
| 9 | Create the `release` environment with required reviewers | pending |
| 10 | Archive the notes, tag `v0.1.0`, rehearse and publish | pending |

## After v0.1.0

- Ship the marketplace catalog with the binary; today it is only found inside the WaveOS repository.
- Support project paths longer than the Unix socket limit.
- Ask for a new link when a `wave ui` session expires, instead of reconnecting forever.
- Add macOS x86_64 and Linux arm64 targets.
- Add font and third-party licenses to the archive.
- Sign and notarize the macOS binaries.
