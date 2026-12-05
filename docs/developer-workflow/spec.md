# Developer Workflow, CI and Releases Specification

Status: Approved by user review; implemented locally. Date: 2026-12-05.

The current-state table describes baseline c3e674b. See [progress.md](progress.md) for actual implementation evidence and deviations.

## Problem and source evidence

| Concern | Current ownership | Gap |
| --- | --- | --- |
| Local gates | [Makefile](../../Makefile) | verify runs Rust only; web has a separate target |
| CI | [.github/workflows/ci.yml](../../.github/workflows/ci.yml) | One Linux job, no explicit Bun version, no timeout or concurrency policy |
| Embedded UI | [web/build.ts](../../web/build.ts) and crates/wave-daemon/assets | Build overwrites tracked assets without a drift gate |
| Dependency roots | [package.json](../../package.json), web/package.json and web/bun.lock | Root currently has no hook tooling or lockfile |
| Rust runtime | [rust-toolchain.toml](../../rust-toolchain.toml) | Version is pinned; preserve it as canonical |
| Release delivery | Only CI workflow was found | No local release-note or release workflow contract |
| macOS code | crates/wave-core/src/extensions/secrets.rs | Linux CI does not compile target-specific Keychain paths |

The root package is private and currently delegates commands to web. Keep separate root and web Bun dependency roots; adding Husky does not require a workspace migration.

## Scope and architecture

Contributor -> Husky -> canonical Make/script commands
PR -> GitHub Actions -> the same commands -> stable Verify result
Change fragment -> deterministic renderer -> versioned release notes
Exact release commit -> platform builds -> checksums -> smoke test -> draft artifacts

Make owns orchestration. Scripts own Git-aware and release-specific logic. GitHub Actions selects runners and permissions; it does not duplicate the checks. Hooks are a convenience boundary, never an authorization or security boundary.

No daemon, schema, ACP protocol or application domain change belongs in this feature.

## 1. Toolchain and installation

Preserve rust-toolchain.toml as the Rust version authority. Select and verify one Bun version compatible with the current lockfile/build, then pin it consistently in package metadata, CI and documentation. Determine Husky and any new development tooling versions from current official documentation at implementation time and commit exact resolutions in a new root bun.lock. Preserve web/bun.lock.

Provide explicit `make hooks-install` and `make hooks-uninstall` commands. Installation configures this checkout's hooks path using the selected Husky version; it does not modify global Git configuration. Refuse to overwrite a pre-existing custom local core.hooksPath without explicit user approval. Uninstall removes only this feature's own local setting. Keep dependency installation script-free in CI and install hooks explicitly for contributors; do not rely on prepare during `--ignore-scripts`.

## 2. Canonical command contract

| Command | Contract |
| --- | --- |
| make fmt | Check Rust formatting; no rewrites |
| make web | Typecheck, test and build the frontend |
| make assets-check | Build web and fail if tracked embedded assets differ or unexpected outputs exist |
| make lint | Current Clippy gate with all targets/features and locked dependencies |
| make test | Current workspace Rust tests |
| make integration | Explicit IPC tests currently ignored for socket restrictions |
| make build | Build frontend before the release Rust binaries |
| make verify | All mandatory local frontend/Rust/build/asset checks in dependency order |
| make security | Existing bun audit and cargo-deny policy checks |
| make hooks-check | Run hook script fixture tests without installing hooks |
| make release-notes-check BASE=<ref> HEAD=<ref> | Validate fragments and changed-file policy across an explicit commit range |
| make release-check VERSION=<version> | Non-publishing version, note and artifact rehearsal |

Use dependencies that remain correct under `make -j`; two targets must not concurrently mutate the embedded assets directory. Keep security dependency-data freshness separate from offline formatting checks. Verify/check commands never stage, commit or format source automatically. Build commands may regenerate documented assets.

## 3. Embedded assets

Retain tracked assets for current source-build compatibility. Build with the pinned Bun version, compare the entire expected output inventory against the committed files, and reject added, removed or changed assets. The author regenerates and reviews assets explicitly.

CI first detects committed asset drift, then supplies that same verified output to Rust compilation. Upload/download artifacts only if needed to separate jobs; verify inventory and digest before consuming them. Do not allow stale target cache or artifacts from another run to substitute outputs.

If identical inputs produce different outputs across supported platforms, investigate the build and define a canonical generation platform explicitly before enabling a hard cross-platform byte comparison. Do not silently accept all drift.

## 4. Husky hooks

All hooks run the same script entrypoints that CI can test. Scripts use repository-root resolution, safe argument arrays and NUL-delimited Git paths.

### pre-commit

Check the staged snapshot, including partially staged files, rather than unrelated unstaged work. Rust changes run formatting checks against staged contents. Changes to TS/TSX run the web typecheck against an isolated index snapshot with all indexed dependencies/configuration represented; never stage unstaged hunks to make it pass. Documentation-only changes use whitespace validation and fragment syntax checks. If snapshot isolation makes typechecking too expensive, keep it in pre-push and record the measured trade-off in ADR-002 before changing the contract.

No whole-tree autofix or workspace build is permitted during pre-commit. A missing required tool produces actionable failure with explicit bypass guidance; no silent success for a selected check.

### commit-msg

Enforce `type: subject` with types feat, fix, refactor, perf, docs, test, build, ci, chore, revert. Subject must be non-empty. Version 1 allows a descriptive body but forbids Co-Authored-By, Signed-off-by and generated-attribution trailers. Use a small local validator rather than introducing Commitlint solely for this grammar. Preserve Git-generated merge/revert messages and support fixup/squash workflows through explicit tested exceptions.

Validate squash PR titles with the same ordinary-message grammar in CI; commits on PR branches need not be rewritten solely to meet the squash title rule.

### pre-push

Parse Git's supplied stdin update tuples and inspect the commits actually being pushed. Validate every non-deletion update; support non-main destinations, new branches and force updates. Resolve a merge base using fetched remote refs without a hidden network fetch. If no trustworthy base exists, run full checks or fail with guidance; never silently skip.

Run Rust fmt/lint when Rust/build configuration changes; run web typecheck/tests when web input changes. Run assets-check when web inputs or embedding rules change. Cargo.lock, root manifests, toolchain files, scripts and workflow changes invalidate the relevant broad checks. Deleted and renamed paths participate in classification. A documented explicit bypass is allowed; CI still enforces required checks. Do not copy Compozy's automatic agent-session bypass.

## 5. CI

Introduce jobs for frontend/assets, Rust verification, Linux/macOS platform integration, security and a stable aggregate Verify check. Use the same canonical commands. The Rust build consumes freshly verified web outputs.

PRs and main pushes run mandatory gates. Avoid duplicate branch-push and PR runs by limiting ordinary pushes to main. Add workflow_dispatch; optional scheduled security checks may run independently. Cancel obsolete PR runs, but do not cancel a publication already in progress. Set explicit job timeouts and bound artifact retention.

Pin third-party Actions by reviewed full SHA. Use contents: read by default, disable persisted checkout credentials where not needed, and scope publishing/OIDC permissions to release jobs. Cache keys include OS, architecture, Rust/Bun versions, Cargo.lock and the relevant Bun lock. PRs must not write shared trusted publication caches.

Initially run all normal gates for every code PR. Do not implement change-based required-job skipping or merge queues until measured durations justify it. Verify must fail when a required job fails, is canceled or is unexpectedly skipped. Hook fixtures and workflow/command syntax checks are required when their owners change.

Compile and test both Linux and macOS. Keychain-specific tests use isolated test entries and cleanup; never access personal credentials. Compilation alone is not proof of Keychain integration.

## 6. Release-note fragments

Add .release-notes/README.md and one Markdown fragment per user-visible change. Metadata contract: title, type (feature/fix/change/breaking), and optional migration text; filename is a unique slug. Reject malformed metadata, unknown types, empty bodies and duplicate fragment identities. Content explains observable behavior; sensitive data is prohibited.

Code changes affecting users require a new fragment or an explicit reviewed `Release-Note: none — <reason>` PR-body declaration. Docs-only and CI-only changes are exempt; changes to policy, renderer or scripts run their own validation. A breaking fragment requires migration guidance. Stable release version policy must reject a patch release containing declared breaking changes; before 1.0, breaking changes require a minor bump.

A renderer takes an exact version and sorted fragment inventory and emits deterministic release Markdown without current-time dependence. Archive consumed fragments under .release-notes/archive/v<version>/ in the reviewed release-preparation commit. Never archive them as a side effect of validation. Do not synthesize release claims from commit subjects alone.

## 7. Release pipeline

Separate release preparation, build/rehearsal and publication. A release-preparation change aligns Cargo workspace version, relevant lockfile metadata and any executable version contracts. The web private package version is not a public release authority.

Initial supported artifact targets: x86_64-unknown-linux-gnu and aarch64-apple-darwin, built on appropriate native runners. Other targets require a later support decision. Publish both wave and wave-daemon, or establish through a clean-install smoke test that the daemon binary is unnecessary before narrowing the archive.

Validate tag/version consistency, exact commit identity, non-empty rendered notes and required CI evidence. Build once from that commit, generate SHA-256 inventory and provenance when supported, and smoke-test the exact archives using a clean isolated project/home. Probes must be offline and must not invoke paid model APIs. Verify reported version and a bounded daemon/CLI interaction.

Upload draft artifacts first. Publication requires an explicitly authorized workflow dispatch and a protected GitHub environment with required reviewers configured outside the workflow. Until that protection is verified, only rehearsal/draft generation is allowed. Retry must not overwrite different content under an existing version; identical already-uploaded artifacts are recognized by digest. Serialize release operations by version.

Homebrew, npm, installers, auto-updates, signing/notarization and cloud deployments are deferred. Never fabricate signing credentials or provision secrets as part of implementation.

## Files and replacement map

| Existing file | Planned responsibility change |
| --- | --- |
| Makefile | Canonical checks, safe build ordering and release entrypoints |
| package.json | Exact Bun metadata and root Husky dependency |
| .github/workflows/ci.yml | Split gates, platform coverage and stable aggregate |
| README.md, docs/verification.md | Contributor setup, bypass policy and supported gates |
| web/build.ts | Change only if output inventory/determinism requires it |

New implementation files: .husky/pre-commit, commit-msg, pre-push; scripts/hooks/*.sh; scripts/check-commit-message.sh; scripts/release-notes.ts; fixture tests under scripts/tests/; root bun.lock; .release-notes/README.md; .github/workflows/release.yml. Implementation consolidates the planned shell helpers into scripts/workflow.ts and scripts/release.ts, with Bun fixture suites under scripts/tests/. See progress.md for the actual file map.

## Acceptance and rollout

1. Commands are executable from a clean checkout after explicit dependency setup, and make -j cannot race asset generation.
2. Hook fixtures prove partial staging, whitespace paths, deletion, rename, absent base, new branch and multi-ref push behavior without changing the real index.
3. Every enforced local rule has CI coverage or a documented CI equivalent.
4. A deliberately stale embedded bundle fails CI.
5. Linux and macOS results are visible through a stable aggregate result; failed/skipped prerequisites cannot turn green.
6. Fragment renderer output is deterministic and breaking changes require migration guidance.
7. Non-publishing rehearsal builds and exercises actual archives; no test account or real credential is required.
8. Existing Rust, web, dependency audits and IPC coverage remain present.

Roll out commands first, hooks second, CI third, fragments fourth and release rehearsal last. Configure required branch checks only after the new aggregate has reported successfully. Branch protection and environment protection are external settings requiring authorized administration; this feature's code cannot assert they were configured.

## Architecture Decision Records

- [ADR-001](adrs/001-canonical-validation.md): canonical Make/script commands and versioned toolchains.
- [ADR-002](adrs/002-husky-hooks.md): explicit Husky installation and non-mutating hooks.
- [ADR-003](adrs/003-embedded-assets.md): retain tracked assets with a drift contract.
- [ADR-004](adrs/004-ci-platforms-and-trust.md): platform coverage, stable gates and least privilege.
- [ADR-005](adrs/005-fragments-and-release.md): reviewed fragments and staged publication.
