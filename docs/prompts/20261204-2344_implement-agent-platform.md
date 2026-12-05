---
type: feature
created: 2026-12-04 23:44
source: WaveOS local workspace; Compozy-inspired agent platform planning set
---

# Implement the WaveOS agent platform incrementally from the existing plans

## Problem

Extend WaveOS with durable sessions and runs, reusable agents, reliable supervision, bounded Loops, app connections, richer marketplace packages, durable automations, delegation, recurring agents, explicit memory, and consistent client contracts. The user wants the planned capabilities implemented in the existing Rust application, while preserving its local-first execution, verification evidence, budget controls, and human approval workflow.

You are the implementation agent. Use the planning set below as the working design, inspect the current repository, and start with the first small change in the foundation plan. Do not stop after proposing another roadmap, and do not implement the entire platform without review checkpoints.

## Read first

1. Applicable repository instructions and the user's instructions reproduced below.
2. [Agent Platform Roadmap](../superpowers/plans/2026-12-04-agent-platform-roadmap.md).
3. [Agent Platform Skill Guide](../superpowers/plans/2026-12-04-agent-platform-skills.md).
4. [Durable Runs and Sessions](../superpowers/plans/2026-12-04-durable-runs-and-sessions.md).
5. Existing source and tests for the first task before making edits.

Read subsequent feature plans when approaching their implementation. Do not assume the planning documents' proposed types or services already exist.

## Current state and evidence

WaveOS is a Rust workspace containing wave-core, wave-acp, wave-daemon and wave-cli, with a React 19/TypeScript frontend in web/. README.md and Cargo.toml describe the architecture and development gates.

Relevant source excerpts inspected during planning:

- `crates/wave-core/src/domain.rs` defines `pub struct Task` and `pub enum State`. Task currently holds execution state, attempts, budget fields and workspace references.
- `crates/wave-acp/src/lib.rs` invokes `"session/new"` before prompt execution. Durable provider resumption needs capability-aware handling rather than assuming this call resumes a conversation.
- `crates/wave-daemon/src/web/catalog.rs` defines `struct Agent` and `struct Schedule`; agent management and interval scheduling currently have responsibilities in the HTTP module.
- `crates/wave-core/src/migrations.rs` currently declares `static MIGRATIONS: [&str; 5]`; the latest inspected migration is 005. Recheck before allocating migration numbers.
- `crates/wave-core/src/extensions/oauth.rs`, `secrets.rs`, and `runtime.rs` already provide OAuth, secret references and subprocess foundations. Secret storage uses macOS Keychain; other platforms currently require supported alternatives such as environment bindings, without a plaintext persistence fallback.
- `web/src/sessions.tsx` presents task records as sessions; `web/src/api.ts` consumes HTTP and SSE snapshots.

The planning documents are present in the local working tree and were untracked at handoff. Do not discard them or assume a clean checkout has them. Inspect git status before editing and preserve unrelated changes. No feature implementation or runtime test results are supplied by this handoff.

Compozy was inspected at commit `ed10e3e20a01ff8f0a52404b6fc62195545ad6d5`. Its contracts are reference material; adapt concepts to WaveOS rather than porting its Go architecture wholesale. Check per-file licensing before copying code. Current external provider APIs require fresh primary-source verification when their integration is implemented.

## Requirements and implementation sequence

Implement in dependency order, using the acceptance scenarios and deferred scope in each plan:

1. [Durable Runs and Sessions](../superpowers/plans/2026-12-04-durable-runs-and-sessions.md): separate desired work, execution history, conversation and turns; preserve legacy tasks, evidence and accounting.
2. [Versioned Agent Definitions](../superpowers/plans/2026-12-04-agent-definitions.md): reusable instructions, models, resource bindings and effective policy, resolved into stable run snapshots.
3. [Heartbeat, Leases and Recovery](../superpowers/plans/2026-12-04-heartbeat-leases-and-recovery.md): distinguish activity, ownership renewal and progress; reject stale-worker mutations and reconcile uncertain work.
4. [Bounded Loops](../superpowers/plans/2026-12-04-bounded-loops.md): persisted implementation/verification/review cycles, parent budgets, approval waits and honest terminal outcomes.
5. [App Connections](../superpowers/plans/2026-12-04-app-connections.md): profile-scoped authentication and tool availability, reusing MCP/OAuth and existing credential handling.
6. [Marketplace Resource Packages](../superpowers/plans/2026-12-04-marketplace-resource-packages.md): compatible agents and Loops, permission previews and recoverable package activation.
7. [Durable Automations and Events](../superpowers/plans/2026-12-04-durable-automations-and-events.md): core-owned scheduling, persistent firing identity, bounded retries and authenticated delivery.
8. [Delegation and Handoff](../superpowers/plans/2026-12-04-delegation-and-handoff.md): bounded children, worktree ownership, explicit context transfer and cancellation propagation.
9. [Recurring Agents and Explicit Memory](../superpowers/plans/2026-12-04-recurring-agents-and-memory.md): approved-source checks, reports, proposals and scoped revisioned notes.
10. [Observability and Client Contracts](../superpowers/plans/2026-12-04-observability-and-client-contracts.md): shared projections, durable events, resumable reads and typed client adapters.

Introduce necessary observability with each feature; do not defer operator visibility until item 10. Preserve the dependency relationships even if later independent tasks become ready earlier.

## Decision status

The user requested implementation from the existing planning set. That authorizes starting the first reviewable implementation step; it does not remove their incremental approval rule. The plans label interfaces, numeric defaults, schema details and unresolved capabilities as proposals. Validate those choices against current source and explain consequential deviations before dependent implementation. Do not present every generated detail as separately user-approved.

Make ordinary implementation choices within the documented intent. For an unresolved product decision that blocks the current slice, ask one focused question and continue only independent authorized work while waiting. Do not ask for information already available in the code or plans.

## Mandatory user workflow

- Work in small steps: make one coherent change, report exactly which files changed and what changed, then stop.
- While the user reviews, make no further changes. Continue only when they explicitly approve and say to proceed. If they request an adjustment, make that adjustment and stop again.
- At the end of every step, state the next step without executing it.
- Do not add source comments or doc comments unless explicitly requested. Explanations belong in the review message or appropriate documentation.
- Do not commit unless requested. If asked to commit, use only the commit message, without Co-Authored-By, Signed-off-by, generated attribution, email attribution or other signatures.
- Never embed passwords, API keys, tokens or sensitive data in command text, logs, versioned files or permission rules. Use environment variables or the supported credential store. If a step would persist a plaintext secret, stop first and explain where it would be recorded. If an existing leak is discovered, report it immediately and propose remediation without exposing the value.
- Requested browser tests must use Dia through MCP. Run `zsh -ic dia-debug` first. Do not substitute Playwright or standard Chrome DevTools.
- For Cloudflare interactions, use cf unless the project has a Wrangler configuration. No Cloudflare provisioning is implied by these plans.
- Preserve unrelated work. Do not reset, overwrite or remove existing changes to obtain a clean state.
- Implement natively. This handoff does not authorize spawning subagents. Skill suggestions about delegation or automatic commits do not override these rules.

## Skills

Follow the skill guide and read each selected SKILL.md when applying it. Announce relevant skill use. Start with repository-rule discovery, native plan execution, Rust guidance and behavioral testing guidance. Apply async patterns for worker lifecycle, security/LLM guidance for credentials and untrusted context, and React/UI guidance for operator surfaces.

Use systematic debugging when a failure occurs and verification-before-completion before claiming success. Do not install frameworks or dependencies merely to match a skill. Shared new or edited skills belong in `~/.agents/skills/<name>/SKILL.md`.

## Verification

Use each feature plan's acceptance scenarios. Prefer the existing suite at the lowest layer that observes the invariant. Test populated legacy migrations, claim races, stale generations, crash boundaries, aggregate budgets and approval idempotency where relevant. Fixtures prove contract behavior; they do not prove a real app integration.

Run focused checks after each coherent implementation change. At the applicable feature delivery gate, run:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
```

For frontend changes:

```sh
bun run --cwd web typecheck
bun run --cwd web test
bun run --cwd web build
```

The frontend build updates embedded assets; rebuild the affected Rust binary when validating served UI. Report actual commands, outcomes and limitations; never mark unchecked behavior as passing. Avoid rerunning broad checks for unchanged inputs without a reason.

## First action and progress tracking

Inspect current instructions, git status, the foundation plan and the owning storage/engine tests. Implement the smallest coherent first slice of Task 1 in Durable Runs and Sessions, including meaningful verification. Do not proceed into the next slice while awaiting review.

Keep the owning plan's checkboxes accurate as work is completed. At each stop, report in Portuguese:

1. The behavior delivered and changed files.
2. Verification evidence and any material limitation.
3. The next planned step, explicitly not yet executed.

Do not claim the platform is complete until every implemented scope has its acceptance evidence; retain deferred scope as deferred unless the user expands authorization.
