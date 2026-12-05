# Implementation Progress

Plan: docs/developer-workflow/plan.md. Baseline: c3e674b. Branch: docs/developer-workflow-ci-releases.

The user authorized continuous execution of all eight tasks on 2026-12-05 and subsequently authorized continuing with commit, PR and remote CI validation. Publication, merge, protection changes and secret provisioning require a concrete separate approval.

## Decisions

- Implement natively and preserve the approved branch. The existing documentation is untracked user-authorized work and must be retained.
- Use Bun 1.4.5, available locally and identified by current official Bun documentation. Verify against the existing frozen web lock and build.
- Use TypeScript/Bun for Git-aware script logic and tests, with thin shell hook entrypoints. This avoids fragile shell parsing of paths and lets release tooling share the existing runtime.
- External GitHub execution and protection settings require separate authorization; retain these as explicit pending evidence.

## Tasks

1. Canonical commands: complete locally.
2. Husky installation: complete locally; activated in this checkout.
3. Commit hooks: complete locally.
4. Pre-push: complete locally.
5. CI: implemented and Actionlint-validated; remote runs pending.
6. Release notes: complete locally.
7. Release rehearsal: macOS archive passed; Linux runner pending.
8. Publication and docs: implemented with local I/O fixtures; publication/protection configuration not performed.

## Implementation evidence and rulings

- Initial script tests failed before implementation. Asset inventory, commit grammar, aggregate gate, staged Rust preservation, hook setup, multi-ref push and fragment rendering now pass focused tests.
- Root dependency installation resolved Husky 9.1.7 with its frozen lockfile. Hook activation was initially deferred until fixture checks; the final make hooks-install succeeded with scoped Git configuration approval.
- `make assets-check` reproduces the existing committed bundle with Bun 1.4.5; no asset regeneration was necessary.
- Ruling: use scripts/workflow.ts and scripts/release.ts instead of multiple shell implementations. Hook entrypoints remain in .husky; Bun owns safe argument/path processing.
- Ruling: serialize top-level Make orchestration with .NOTPARALLEL. This favors correctness under make -j over parallel local compilation while CI jobs still run independently.
- Ruling: release preparation/tagging remains a human-reviewed operation. Local check artifacts are marked publishable=false; publication requires archived notes, a clean tagged source, exact-commit CI evidence and a verified protected environment.
- GitHub runner documentation confirms macos-15 is arm64. Release Action SHAs were resolved through GitHub refs; current existing CI Action pins are retained.


## Final verification

- make verify -j8: PASS on local macOS arm64 outside the socket-restricted sandbox. Rust suites recorded 115 test passes, including the explicit IPC run. Frontend typecheck, five web tests, deterministic asset check, Clippy and release build passed.
- make hooks-check assets-check web-typecheck web-test: PASS after the final script changes. The workflow fixture suite contains 29 tests; see the final evidence command result rather than inferring remote CI success.
- make workflow-check: PASS with Actionlint 1.7.12. This validates workflow syntax/expressions, not GitHub runner execution. Shellcheck is not installed and was explicitly disabled; shell entrypoints are minimal and exercised through fixtures.
- make security with cargo-deny 0.22.3 from /private/tmp/waveos-ci-tools/bin: PASS. Both Bun audits found no vulnerabilities; Rust advisories, bans, licenses and sources passed with existing duplicate-version warnings.
- make release-check VERSION=0.1.0: PASS after adding the missing root MIT LICENSE matching the already-declared project license. Produced a real macOS arm64 archive marked publishable=false. Re-ran its smoke probe after final smoke validation changes; executable versions and ping/status/shutdown passed.
- make hooks-install: PASS after sandbox escalation allowed writing this checkout's .git/config. Effective local core.hooksPath is .husky/_. No custom setting was replaced. Generated wrappers are ignored.
- Frozen root dependency installation: PASS. Existing web/bun.lock and generated embedded assets did not change.
- git diff --check: PASS. Local links and trailing whitespace in 23 Markdown files: PASS. Final hook/script suite: 29 passed, 0 failed (155 assertions).

## Final review and fixes

Self-review performed against the specification and actual changed files; no agents were spawned because this plan explicitly requires native execution. This is not an independent review.

Behavioral regressions were reproduced before fixing:

- Unrelated unstaged package metadata blocked documentation commits: dependency linkage now runs only for the checks that need it.
- Husky setup wrote shared config in linked worktrees: configured worktrees now use config.worktree, and shared worktrees without that extension fail with explicit setup guidance.
- Repeated local SHA on different remote bases skipped a push range: deduplication now includes both identities.
- Aggregate accepted an incomplete prerequisite map: it now requires exactly web, rust and security, all successful.
- Publication could rely on a tag checked before the build: it now rechecks tag identity and exact-commit CI evidence, including another tag check immediately before draft publication.
- Direct base/head release policy misclassified a docs-only branch when main advanced: policy now uses the actual merge-base.

Publication fixtures simulate only the gh I/O boundary. They prove identical-retry acceptance and conflicting-artifact rejection without contacting GitHub or publishing anything.

## Remaining external evidence

- A real GitHub PR run showing the stable Verify result on Linux/macOS.
- Linux x86_64 release archive and native smoke through the release runner.
- Repository branch protection migration to Verify.
- A release environment with required reviewers, verified through the API before authorized publication.
- Optional attestation support/variable configuration for the repository.
- A prepared release commit, archived notes and authorized version tag. None was created here.

During initial local implementation, no commit, push, tag, public release, account credential or repository protection setting was created or changed. The local Husky hooks path was activated. The separately authorized remote integration phase is recorded below.


## Remote integration follow-up

- Fast-forwarded the feature branch to origin/main at d66b35d, incorporating the merged agent-platform work without overlapping infrastructure changes.
- Added non-publishing native archive rehearsal to both CI platform jobs so Linux artifacts can be validated on this PR without merging or creating release tags. Archives are marked publishable=false and retained for seven days.
- GitHub read-only inspection: main is unprotected, no environments are configured, and the rulesets API rejects the current private repository plan with an upgrade-required 403. No attempt was made to change visibility, purchase a plan or bypass those restrictions.
- PR and CI evidence: pending the branch push and run below.


### First remote run and corrections

- PR #4: https://github.com/waveos-industries/waveos/pull/4. First run: 47481598352 on b17e30a.
- Dependency policy passed. The macOS native Rust gates and actual archive smoke passed.
- The frontend contract suite exposed an inherited GITHUB_EVENT_PATH in the fixture that supplied PR_BODY. Reproduced locally with a synthetic GitHub event, then isolated the fixture environment without weakening production PR-body precedence.
- Archive creation succeeded, but upload-artifact excluded the hidden .artifacts directory. Added explicit include-hidden-files only for narrowly scoped generated-output/log paths, with a regression contract test covering all uploads (including the release workflow).
- Updated GitHub-owned checkout/cache/upload/download Actions to reviewed current commit SHAs whose action metadata uses Node 24, resolving the actual runner deprecation annotations.

### Additional security-audit request

- The user requested daily vulnerability monitoring with automatic fix PRs. Added Dependency Audit and ADR-006 with read-only scan/repair and an API-only publisher.
- The corrected infrastructure CI run 47482368447 passed Verify and produced both native rehearsal artifacts. No merge or release publication occurred.
- Actual local JSON scan of Cargo.lock, bun.lock and web/bun.lock reported no known vulnerabilities; no artificial fix PR was created.
- Reproduced and fixed two security-publisher boundary cases: a forged receipt with a workflow patch is rejected before mutation, and automatic Bun changes cannot cross major/pre-1.0 minor boundaries.
- GitHub settings inspection: vulnerability alerts disabled, automatic native security fixes disabled, and Actions create/approve-PR capability disabled. The combined capability requires explicit confirmation; default workflow permission remains read.


### Security automation activation

- The user explicitly approved alert and automatic-PR activation, and subsequently approved enabling the inherited organization setting after the repository API returned HTTP 409.
- Enabled vulnerability alerts. Enabled the organization's combined Actions create/approve-PR option through the authenticated Dia UI while preserving its read-only default. The CLI token was not expanded with admin:org scope.
- Read-back confirmed repository default_workflow_permissions=read and can_approve_pull_request_reviews=true; SECURITY_FIX_PRS=true. The code never calls approval or merge endpoints.
- Native automated-security-fixes remain disabled: the new controlled workflow owns fix PRs for both Cargo and Bun instead.
- Actual scan of current locks reported no known advisories. No deliberately vulnerable library was added and no artificial security PR was opened.
- Local fixtures cover validated patch production, failed-verification blocking, forged-path rejection, compatible-version boundaries and API-only PR creation with explicit CI dispatch. The prior CI run verified both platform archives; this extension is submitted for another complete PR run.

- Final security-extension validation: 40 local tests passed under a synthetic GitHub event environment, Actionlint passed for all workflows/composite references, and the live current-lockfile audit reported no known advisories. Repository activation settings were read back successfully. The default-branch schedule awaits review and merge.

## Full-lock audit correction

The earlier clean Rust results covered the active dependency graph and were insufficient to establish that the entire lockfile was clean. cargo-audit 0.23.0 detected eight existing RustSec advisories in optional Quinn dependencies. The scanner and shared CI setup now use cargo-audit for the entire Cargo.lock while retaining cargo-deny for dependency policy. quinn-proto 0.11.19 and quinn-udp 0.5.16 resolve those advisories; the subsequent full-lock audit reported zero vulnerabilities and warnings. Workspace tests passed (187 passed, two ignored), and Clippy passed with warnings denied.
