# Developer Workflow, CI and Releases Implementation Plan

> For implementation agents: use native execution after review. Do not spawn agents or commit automatically.

Status: All eight tasks implemented locally following user review and explicit authorization. Spec: [spec.md](spec.md). Remote verification and external protection settings remain pending.

## Goal and architecture

Make and small scripts own validation, Husky provides local feedback, GitHub Actions enforces shared gates, and reviewed fragments feed reproducible release artifacts. Preserve the existing Rust/Bun architecture and avoid a monorepo tool migration.

## Global constraints

Follow the user's small-step approval workflow and no-code-comment preference. Secrets never enter commands, logs or versioned artifacts. Do not change runtime features or SQLite migrations. Pin actual dependency/Action versions after checking current primary documentation at implementation time; this document does not nominate unverified future versions.

## Delivery order

| Task | Deliverable | Depends on |
| --- | --- | --- |
| [01](tasks/01-canonical-commands.md) | Shared commands, runtime pinning, asset ordering | None |
| [02](tasks/02-husky-installation.md) | Root tooling and explicit hook installation | 01 |
| [03](tasks/03-commit-hooks.md) | Staged checks and message validation | 02 |
| [04](tasks/04-pre-push.md) | Reliable pushed-ref classification and checks | 01, 02 |
| [05](tasks/05-ci.md) | Linux/macOS gates, cache and aggregate | 01, 03, 04 |
| [06](tasks/06-release-notes.md) | Fragments, renderer and PR policy | 01, 05 |
| [07](tasks/07-release-rehearsal.md) | Exact-commit artifacts and smoke test | 05, 06 |
| [08](tasks/08-publication-and-docs.md) | Guarded publication and contributor docs | 07 |

Each task is independently reviewable; take smaller edit/review steps inside a task. A stop for approval is not completion of the whole task. Record verification evidence in the task; never mark an unchecked acceptance item complete.

## Review focus

- Hooks must inspect staged/pushed content while preserving unrelated unstaged work.
- Missing remote history must not bypass checks.
- Asset checks must detect changed, new and removed outputs, and builds must consume those exact outputs.
- Conditional CI jobs cannot let a failed/canceled prerequisite become success.
- Validation cannot archive fragments, publish releases or leak credentials.

## Skills routing

Read SKILL.md at use time, announcing the skill selected. User rules override suggestions to auto-commit, add comments or delegate.

| Work | Skills and purpose |
| --- | --- |
| Discovery and planning | find-rules, brainstorming, superpowers:writing-plans |
| Native execution | superpowers:executing-plans |
| Hook and renderer tests | testing-boss; test observable Git/process behavior with isolated fixtures |
| Rust verification | rust-best-practices; preserve toolchain and lint contracts |
| CI and publishing trust | security-audit; untrusted PR data, caches, permissions and artifacts |
| Bun/Husky APIs | context7 or official current documentation; verify exact versions |
| Markdown review | writing-guidelines when reviewing contributor-facing prose |
| Unexpected failures | systematic-debugging and no-workarounds |
| Delivery claims | verification-before-completion |

Skills are available in the session catalog; shared custom skills belong in ~/.agents/skills. Do not add tools/frameworks solely to use a skill. No browser test is necessary for shell/CI work; if requested, use Dia.

## Verification policy

Use focused fixture tests for scripts and real local command execution for Make contracts. YAML lint is not a substitute for a real GitHub run. Record remote execution as pending until authorized to push/run workflows. Rehearse release preparation and dry-run packaging without publication. Runtime behavior tests need not be rewritten for infrastructure-only changes.

## Completion evidence

- [x] Each task records local results and external checks still pending.
- [x] Existing Rust/frontend/security/IPC gates remain enforced.
- [ ] New aggregate reports correctly on a real PR run when authorized.
- [x] Local rehearsal validates its macOS archive and notes; Linux awaits its runner.
- [x] Branch/environment protection configuration is explicitly pending.
- [x] Documentation explains installation, bypass, recovery and publication limits.

## Authorized scope extension: scheduled security remediation

The user subsequently requested daily vulnerability detection and fix PRs, and explicitly approved enabling alerts plus Actions' combined create/approve-PR capability on 2026-12-05. Implementation and activation are documented in [security-audit.md](security-audit.md); no approval or merge operation is automated. This extension keeps the original infrastructure PR open for final CI verification.
