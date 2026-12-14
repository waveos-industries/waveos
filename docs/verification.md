# Development verification and release operations

## Tooling and setup

Use Rust from rust-toolchain.toml and Bun 1.4.5. Root and web dependency trees have separate frozen lockfiles:

```sh
make dependencies
make hooks-install
```

Installation is explicit; neither dependency installation nor CI sets up Git hooks automatically. Husky 9.1.7 is pinned in root package.json/bun.lock. Setup refuses a different effective core.hooksPath. Uninstall removes only the managed .husky/_ setting, leaving generated ignored wrappers available for reinstall.

For repositories with multiple worktrees, explicitly enable `extensions.worktreeConfig` after reviewing Git's worktree configuration migration requirements; hook installation then targets config.worktree through GIT_CONFIG. Setup otherwise refuses to change a shared hook setting. Do not enable that extension automatically in tooling.

## Canonical checks

| Command | Behavior |
| --- | --- |
| make fmt | Rust formatting check |
| make web | Frontend typecheck, tests and explicit asset regeneration |
| make assets-check | Build into temporary output and compare full inventory/bytes without rewriting assets |
| make lint | Clippy with workspace lint policy |
| make test | Workspace Rust tests |
| make integration | Socket-dependent IPC tests |
| make build | Verify a fresh web build matches embedded files, then build release binaries |
| make hooks-check | Isolated Git/script tests; installs hooks only inside disposable fixtures |
| make verify | All mandatory local web/Rust/asset/IPC/hook/build gates |
| make security | Root/web Bun audits, full Cargo.lock audit and cargo-deny policy; needs network, cargo-audit and cargo-deny |
| make workflow-check | Actionlint 1.7.12 via Go; first use can download dependencies/toolchain |

Make orchestration is intentionally serialized, including under make -j, to prevent races in the assets directory. CI parallelizes independent jobs instead. Build and asset checks fail on drift; regenerate deliberately with make web rather than silently accepting new bytes.

Go is required only for the Actionlint developer/CI check, not WaveOS compilation or runtime. A host Go capable of automatic toolchain download can run the pinned tool. CI installs pinned cargo-audit 0.23.0 and cargo-deny 0.22.3 through the shared auditor setup action.

## Hook behavior

- pre-commit exports the index to a temporary repository, checks staged Rust formatting and staged web types, validates fragment syntax and Git whitespace. Unstaged hunks are not staged, formatted or read as source for those checks.
- Dependency trees may be reused only when the relevant manifest/lockfile matches the checked snapshot. If they differ, verify/install that snapshot separately or use explicit bypass and rely on CI. Tooling does not install packages or fetch Git refs inside hooks.
- commit-msg accepts feat, fix, refactor, perf, docs, test, build, ci, chore and revert subjects. Git merge/revert/fixup/squash/amend workflows have explicit exceptions. Co-Authored-By, Signed-off-by and generated attribution are rejected even in those exceptions.
- pre-push consumes all Git update tuples, skips deleted refs, compares non-deletion commits with a trustworthy merge base and validates isolated committed snapshots. New branches use the remote default branch when known; absent history triggers full checks. Force pushes do not silently skip checks.
- Ordinary docs-only pushes avoid Rust/web gates; manifests, lockfiles, scripts, Makefile, hooks and workflows invalidate broad checks. Files with spaces or shell metacharacters remain argument data.

The explicit bypass is HUSKY=0 for the Git command, or Git's supported --no-verify option. No automatic agent-session exemption exists. CI is authoritative.

## GitHub CI and trust

The CI workflow runs on PRs, main pushes and manual dispatch. Frontend/contract checks, Linux/macOS Rust/integration builds and dependency policy feed Verify. Each platform also rehearses its native archive with publishable=false and uploads it for seven days, allowing PR validation without release tags. The aggregate rejects failed, skipped or canceled prerequisites. PR titles use the ordinary commit grammar; release-note exemptions are read from structured event JSON.

Actions are SHA-pinned and checkouts do not retain credentials. PR jobs have read-only repository permissions and do not receive release credentials. Rust caches include OS, architecture, toolchain, Bun and both dependency locks; only main pushes save trusted caches. Native Rust and rehearsal jobs run on Ubuntu 22.04 and macOS 15, the same images releases use (x86_64 and arm64); frontend, dependency-policy and aggregate jobs run on Ubuntu 24.04. The Linux build therefore needs GLIBC 2.34 or newer.

## Release preparation

1. Review the changes and choose a stable major.minor.patch version. Align Cargo workspace version and regenerate Cargo.lock through Cargo; retain the private frontend package's independent metadata.
2. Add meaningful release fragments or reviewed no-note exemptions during PRs. Breaking notes require migration guidance and a major bump (minor while below 1.0).
3. Move only the consumed fragments into .release-notes/archive/vVERSION/ in the reviewed preparation change. Render with `bun scripts/release-notes.ts render VERSION PREVIOUS_VERSION` and review the result. Validation does not archive anything.
4. Merge the approved preparation change and obtain green CI for that exact main commit. Creating/pushing the version tag is a separately authorized operation.
5. Dispatch Release from main with version and publish=false first. The workflow resolves the existing tag and requires a successful CI workflow for that exact main commit.
6. Review the two native target archives, checksums, receipts and smoke results from that run. Publication rebuilds from the same exact tagged source and rejects version/source drift. Artifacts are retained for 14 days. An identical retained artifact may be retried; newly rebuilt differing bytes cannot overwrite an existing version.
7. Configure and verify the external protection requirements below. Only then authorize a dispatch with publish=true. The environment's reviewers must approve the publication job.

Local `make release-check VERSION=...` creates .artifacts/rehearsal-* output and marks it publishable=false. It can include uncommitted local changes and must never be described as an exact tagged release. Publishable packages require a clean checkout, matching tag/workspace version and committed versioned notes. Both wave and wave-daemon are included with the MIT license, release notes and commit/target metadata.

The archive smoke test clears inherited provider environment variables, uses an isolated HOME/project, checks both executable versions and exchanges ping/status/shutdown through stdio with a timeout. It invokes no paid provider. Rehearsal does not exercise all application behavior or replace workspace tests.

## Homebrew formula

After a release is published, render the formula from its checksums and push it to the `waveos-industries/homebrew-tap` repository:

```sh
gh release download v0.1.0 --repo waveos-industries/waveos --pattern SHA256SUMS.txt --dir .artifacts/homebrew
bun scripts/homebrew.ts 0.1.0 .artifacts/homebrew/SHA256SUMS.txt > .artifacts/homebrew/waveos.rb
```

## Publication controls and recovery

Publication first validates both receipts and archive digests, checks archive metadata and release-body equality, re-reads the current tag and exact-commit CI evidence, and verifies required environment reviewers through GitHub's API. It creates/uploads a draft before publishing. Existing identical assets are accepted; differing identity, body or bytes fail without overwrite. A partially uploaded draft can resume. After an upload failure, prefer GitHub Re-run failed jobs so the already-built artifacts remain identical; rebuilding different archive bytes intentionally fails instead of replacing an existing version. Published incomplete releases are not silently repaired.

Concurrent operations for the same version are serialized and not canceled automatically. `scripts/install.sh` installs from GitHub releases and `scripts/homebrew.ts` renders the Homebrew formula; the tap itself is created and updated by hand (see the steps below). No npm, signing, notarization or auto-update channel is configured. Optional GitHub provenance runs only when the repository variable RELEASE_ATTESTATIONS is true and the repository supports attestations; this variable does not authorize publication or substitute environment protection.

External settings not configured by this implementation:

- Require the stable Verify check in branch protection only after observing a successful real PR run. Retire the old check name without creating a merge gap.
- Create the release environment with actual required reviewers. Enable prevent self-review only when someone other than the person dispatching can approve; with a single maintainer it would block publication. Restrict deployment branches to main where available. Missing reviewers or unavailable environment metadata blocks publication; no boolean variable substitutes this check.
- Confirm token permissions and repository plan support before enabling attestation/publication. Use GitHub-provided short-lived credentials; do not add plaintext tokens to configuration or commands.

No release workflow was dispatched, no protection setting was changed and no release was published during local implementation. The follow-up PR runs CI and non-publishing platform rehearsals. See [implementation evidence](developer-workflow/progress.md) for actual results and pending remote/platform checks.

## Daily vulnerability monitoring

The separate Dependency Audit workflow scans Cargo.lock and both Bun locks daily at 08:17 UTC, even with no new commits. It can propose compatible, fully re-audited fixes after make verify succeeds, using an isolated API-only publisher. It never auto-approves or merges. See [the security audit guide](developer-workflow/security-audit.md) for the host permission switch, activation on main, failure semantics and current evidence.

For a read-only local check with cargo-audit and cargo-deny on PATH: `bun scripts/security-audit.ts scan`. Do not run `repair` in a personal checkout with unrelated work; it requires a clean disposable checkout and deliberately updates dependency data and generated assets.
