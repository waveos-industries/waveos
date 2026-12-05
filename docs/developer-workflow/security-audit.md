# Scheduled Dependency Audit and Verified Fix Proposals

Status: Implemented for review after the user's request on 2026-12-05. Activation on the default branch requires merging the infrastructure PR. Repository settings are recorded separately below.

## Behavior

Dependency Audit runs daily at 08:17 UTC and by manual dispatch from main. It reads Cargo.lock, bun.lock and web/bun.lock, including development and transitive dependencies. The existing PR dependency-policy job remains in place.

The audit uses cargo-audit 0.23.0 against RustSec for the entire Cargo.lock, including optional dependencies absent from the active build graph, and Bun 1.4.5 against the registry advisory endpoint. cargo-deny 0.22.3 separately enforces dependency policy. A failed network request, invalid response or incomplete RustSec report fails the workflow; it never counts as a clean result or authorizes a repair. A detected vulnerability leaves the audit job red until fixed on main, even if a proposal is subsequently created.

A separate read-only repair job attempts compatible fixes:

- Bun uses `bun audit fix --ignore-scripts`, without --latest. This chooses safe versions and can update exact pins within compatible ranges.
- Cargo uses `cargo update` only after a confirmed RustSec vulnerability. It stays within existing manifest constraints and can refresh other compatible lock entries; it never edits Cargo.toml automatically.
- The job re-audits, rebuilds frontend assets, runs make verify and checks the complete dependency policy. It adds a release fragment and emits a digest-bound patch only after all checks pass.
- Missing compatible fixes, incompatible manifest changes or failing tests require manual remediation. No partial or unverified PR is proposed, and no advisory is automatically ignored.

A final job has narrowly scoped contents, pull-request and workflow-dispatch write permissions. It consumes only the validated artifact, checks source identity, digest, actual patch paths and manifest semantics, and does not install dependencies or execute patched code. Allowed changes are dependency manifests/locks, known generated assets and its release fragment. Workflow/script changes, new package sources, new direct dependencies and breaking Bun version bumps are rejected before applying the patch.

The publisher creates Git blobs, tree, commit, branch and PR through GitHub's API, passing credentials only through GH_TOKEN. No token is inserted into Git URLs, command text or Git configuration. Commit messages contain no signatures or attribution trailers. Branch names derive from patch digests; repeated proposals reuse existing PRs, existing branches are never force-overwritten, and at most three generated security PRs may remain open.

PRs created with GITHUB_TOKEN do not trigger ordinary PR workflows. The publisher explicitly dispatches CI on the generated branch. No approval, merge, release publication, major dependency update or new credential is automated.

## Why not native security-update PRs alone?

GitHub currently supports Bun version updates but not Bun security updates; relying solely on native security PRs would miss this project's Bun lockfiles. Native alerts complement the lockfile audits, while a single controlled publisher covers both ecosystems and preserves the user's commit-message rules.

Sources: [GitHub ecosystem support](https://docs.github.com/en/code-security/reference/supply-chain-security/supported-ecosystems-and-repositories), [Bun audit and compatible fixes](https://bun.sh/docs/pm/cli/audit), [GitHub-generated event behavior](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow).

## Owning files

- .github/workflows/audit.yml: schedule, read-only scan/repair jobs and isolated PR publication.
- .github/actions/setup-auditors/action.yml: pinned toolchains and trusted auditor cache.
- scripts/security-audit.ts: report validation, constrained repair, patch validation and PR API operations.
- scripts/tests/security-audit.test.ts: report failures, compatible manifests, repair receipt gating and forged-patch rejection.
- scripts/tests/ci.test.ts: workflow permissions and privileged-step boundaries.

## Activation and limitations

Initial inspection found vulnerability alerts and Actions PR creation disabled. The user explicitly authorized enabling both, then separately authorized the inherited organization policy change. Alerts are now enabled, SECURITY_FIX_PRS=true, and the repository reports can_approve_pull_request_reviews=true with default_workflow_permissions=read. The organization default remained read when its combined create/approve-PR switch was enabled through the authenticated Dia session; no CLI token scope was expanded. The workflow only creates PRs and never approves or merges them.

Activation sequence and current status:

1. Enable vulnerability alerts/dependency graph.
2. Enable Actions' combined create/approve-PR capability while retaining read as the default workflow permission, and set the non-secret repository variable SECURITY_FIX_PRS=true. Without that explicit opt-in, only read-only auditing runs. No workflow here sends approvals or performs merges.
3. Merge the reviewed PR so the daily schedule and manual workflow are available on main.
4. Observe the first actual audit run. Current clean scans must not generate a fabricated fix PR.

Native automated-security-fix PRs remain disabled because this implementation uses its own tested publisher. The protection/required-reviewer limitations of the private repository plan are unchanged. There is no claim that dependency audits detect every vulnerability or that an upstream fix always exists.

## Verification

- [x] Actual local scan of all current lockfiles: no known advisories reported by either source.
- [x] Parser tests distinguish vulnerabilities from registry/database/configuration failures.
- [x] Local subprocess fixtures emit a data-only patch only after successful verification.
- [x] Forged patch receipts cannot apply workflow changes in the privileged publisher.
- [x] Breaking automatic manifest changes are rejected.
- [x] Combined local tests and Actionlint passed; final evidence is recorded in progress.md.
- [x] Repository activation settings explicitly approved and verified through API/UI read-back.
- [ ] Default-branch scheduled/manual audit observed after merge.

The PR-creation path is exercised through local contract boundaries. The full-lock audit detected eight existing advisories in quinn-proto 0.11.14 and quinn-udp 0.5.14 that the active-graph policy check missed. Updating them to 0.11.19 and 0.5.16 resolved all eight. No vulnerable fixture was added to production dependencies and no artificial production security PR was created.
