# Agent Platform Roadmap

**Status:** Proposed architecture and planning index; pending review. This document does not authorize implementation.

**Goal:** Extend WaveOS with durable agent work, bounded Loops, reliable supervision, and app integrations while preserving local ownership, budget governance, and verification evidence.

**Architecture:** Keep domain services in `wave-core`, ACP transport in `wave-acp`, and HTTP/IPC adapters in `wave-daemon`. CLI and web must call the same domain operations. SQLite remains authoritative; runtime processes and frontend snapshots are projections of persisted work.

**Stack:** Rust, Tokio, SQLx/SQLite, Axum, ACP, React, TypeScript, and the existing extension/MCP infrastructure.

## Research baseline

Compozy references are pinned to commit `ed10e3e20a01ff8f0a52404b6fc62195545ad6d5`. Observations below describe inspected contracts, not a full execution audit. Proposed WaveOS behavior is explicitly a design choice, not a claim that Compozy implements the same behavior.

| Evidence | Observed behavior | WaveOS implication |
| --- | --- | --- |
| [Session contracts](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/session/interfaces.go) | Session prompts carry turn, session, run, workspace, and generation identity | Separate conversation identity from task and execution identity |
| [Task leases](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/task/lease.go) | Claims have expiration and token-fenced heartbeat/release requests | Ownership must be checked when accepting worker mutations |
| [Loop settlement](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/loop/settlement.go) | Terminal causes distinguish success, no-op, failure, exhaustion, stall, and cancellation | Do not collapse every unsuccessful outcome into one generic error |
| [Scheduled claims](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/automation/schedule_claim.go) | Dispatch uses scheduled identities, persistent claims, and missed-fire handling | Persist a firing before starting its execution |
| [Extension manifest](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/internal/extension/manifest.go) | Extensions describe agents, Loops, automation, tools, MCP servers, and capabilities | Extend the existing WaveOS resource model incrementally |
| [Extension SDK](https://github.com/compozy/compozy/blob/ed10e3e20a01ff8f0a52404b6fc62195545ad6d5/sdk/typescript/src/index.ts) | SDK exports transport, capability errors, tool handlers, views, and watch sources | Separate extension protocol from external app client contracts |

The root license and nested licenses must be checked before copying any implementation. Compozy's current README identifies MIT core code and separately licensed Cloud areas. Port domain concepts into Rust; evaluate TypeScript reuse per file and dependency graph.

## Existing WaveOS foundations

- `crates/wave-core/src/domain.rs`: task identity, lifecycle, dependencies, budgets, and evidence.
- `crates/wave-core/src/engine.rs`: bounded task execution, verification, approval boundaries, and workspace handling.
- `crates/wave-acp/src/lib.rs`: ACP handshake, `session/new`, prompt execution, permissions, and MCP injection. Session continuation needs a separate capability-aware design.
- `crates/wave-daemon/src/web/catalog.rs`: agent documents and interval scheduling currently owned by the HTTP module.
- `crates/wave-core/src/extensions/manifest.rs`: skills, MCP declarations, inputs, and authentication metadata.
- `crates/wave-core/src/extensions/oauth.rs`: OAuth discovery, login state, token loading, and refresh-related metadata. Reuse this implementation after tracing its lifecycle and tests.
- `crates/wave-core/src/extensions/runtime.rs`: subprocess handshake, tool definitions, permissions, and a limited Host API. Protocol types alone do not prove end-to-end tool exposure to agents.
- `crates/wave-core/src/marketplace/`: existing catalog implementation; this is an evolution rather than a replacement.
- `web/src/sessions.tsx`: the current sessions surface operates on tasks.
- `web/src/api.ts`: HTTP access and SSE snapshot consumption.

## Approach and alternatives

**Recommended: incremental domain services.** Introduce execution identity first, then agents and supervision, then a small Loop runtime. Evolve app connections and resource distribution against those contracts. Existing task execution remains usable after every migration.

**Alternative: Loop-first orchestration.** Fastest route to a visible workflow feature, but ownership, run history, and crash recovery would initially remain coupled to tasks. This creates migration work precisely where retries and cancellation need clear identity.

**Alternative: broad Compozy parity.** Build the graph editor, full extension host, multi-agent coordination, and recurring agents together. This maximizes scope before validating the central workflow and is deferred.

## Planning documents to produce

The feature plans below have been drafted for review. Each contains current behavior, proposed contracts, data changes, implementation tasks, acceptance scenarios, skills, and deferred scope. Defaults and interfaces remain proposals until approved. See the [skill guide](2026-12-04-agent-platform-skills.md) for task-specific guidance and instruction precedence.

| Order | Planned filename | Deliverable and acceptance boundary |
| --- | --- | --- |
| 1 | [2026-12-04-durable-runs-and-sessions.md](2026-12-04-durable-runs-and-sessions.md) | Distinct Task, Run, Session, and Turn identities; immutable run history; legacy task migration; restart behavior without replaying uncertain effects |
| 2 | [2026-12-04-agent-definitions.md](2026-12-04-agent-definitions.md) | Versioned agent definitions with instructions, model selection, skills, MCP bindings, and effective permissions; each run records a resolved definition snapshot |
| 3 | [2026-12-04-heartbeat-leases-and-recovery.md](2026-12-04-heartbeat-leases-and-recovery.md) | Separate activity observation from ownership renewal; atomic claims; fenced writes; deterministic expiry and recovery tests |
| 4 | [2026-12-04-bounded-loops.md](2026-12-04-bounded-loops.md) | Sequential implement/verify/review cycles with persisted steps, aggregate budgets, iteration limits, human gates, and explicit outcomes |
| 5 | [2026-12-04-app-connections.md](2026-12-04-app-connections.md) | Profile-scoped connection lifecycle, credential references, capabilities, revocation, and one MCP-backed integration exercised end to end |
| 6 | [2026-12-04-marketplace-resource-packages.md](2026-12-04-marketplace-resource-packages.md) | Versioned resource packages for agents and Loops, compatibility checks, permission previews, transactional activation, and rollback |
| 7 | [2026-12-04-durable-automations-and-events.md](2026-12-04-durable-automations-and-events.md) | Core-owned scheduling, persistent firing identity, missed-fire policy, deduplication, and authenticated event delivery |
| 8 | [2026-12-04-delegation-and-handoff.md](2026-12-04-delegation-and-handoff.md) | Parent/child work, bounded delegation, explicit context transfer, capability-aware continuation, and cancellation propagation |
| 9 | [2026-12-04-recurring-agents-and-memory.md](2026-12-04-recurring-agents-and-memory.md) | Scheduled read-only checks, explicit notes, proposals, and bounded authorized actions using durable automation |
| 10 | [2026-12-04-observability-and-client-contracts.md](2026-12-04-observability-and-client-contracts.md) | Consistent lifecycle projections, typed client contracts, reconnect behavior, and operator diagnostics |

Cross-cutting observability is required in every feature. Document 10 consolidates contracts and external consumption; it must not postpone basic events or visibility until the end.

## Shared domain boundaries

### Work and conversations

`Task` describes desired work and verification requirements. `Run` records one execution of that work, including resolved configuration, budget accounting, workspace, and outcome. `Session` describes a conversation with an agent; `Turn` records one prompt and its response lifecycle.

Keep these identities independent. A task can have multiple runs; a session can contain multiple turns. Exact run/session cardinality and the public compatibility adapter must be finalized in document 1. Do not invent historical sessions during migration or claim native provider resumption when only transcript replay is available.

### Health, ownership, and recurring work

- Activity observation reports the last provider event or successful health observation. Silence alone is not proof of failure or lack of progress.
- A lease grants a worker temporary authority over a run. Renewal requires its current generation and claim credentials; stale workers cannot settle or change the run.
- A recurring check-in starts new work on a schedule. It may consume model budget and must never be implemented as a liveness heartbeat.

Expiry fences further accepted mutations but cannot undo filesystem writes or remote side effects already performed by a process. Recovery must stop or quarantine the old worker and reconcile evidence before authorizing replacement work.

### Loop orchestration

Start with a sequential, versioned definition rather than a general graph language. Persist the definition snapshot, current iteration, step attempts, decisions, and child run references. Use the existing engine for implementation and verification instead of creating a second execution path.

Proposed outcomes are `done`, `no_op`, `blocked`, `failed`, `exhausted`, `stalled`, and `canceled`. Human approval is a resumable wait, not a terminal outcome. Success requires the configured evidence; a model's statement is insufficient. No-op requires an explicit check that the desired state already holds.

Finalize budget reservation ownership in document 4: child spend must roll up to the Loop without double charging, and concurrent children must not independently reserve the same remaining budget. Retries never reset the parent ceiling.

### Agents and policies

An agent definition configures behavior; an agent instance owns runtime activity. Existing workspace profiles remain a separate configuration scope. Resolve effective permissions from workspace policy, agent configuration, extension grants, and explicit approval; configuration cannot silently expand authority.

Record the resolved configuration per run. Updating an agent affects future work, while an active run retains its snapshot unless an explicit, auditable operation changes it.

### App connections and extension distribution

Treat these as separate contracts:

1. A connection owns authentication state, scopes, profile binding, and credential references.
2. A tool provider exposes operations through MCP or the extension subprocess protocol.
3. An event source delivers notifications or polling results to durable automation.
4. A marketplace package distributes declarations and resources; installing one does not grant access to an account.

The initial connection plan should favor existing MCP/OAuth infrastructure. A native REST connector and a remote client accessing WaveOS are different integration types and require separate authentication contracts. Do not infer OAuth scope names or provider support from marketing material; verify the selected provider during detailed planning.

## Dependency sequence

Runs and sessions precede durable supervision and Loop execution. Agent snapshots precede selecting different agents for Loop steps. App connections can progress independently after profile and permission boundaries are fixed. Marketplace packaging follows stable agent and Loop schemas. Recurring agents depend on durable automations, connections when needed, and proposal approval contracts.

Delegation follows single-worker recovery and budget rollup. A visual graph editor, arbitrary extension views, remote gateways, distributed workers, and a public SDK release are deferred until their underlying contracts are stable.

## Implementation and migration rules

- Keep current CLI and HTTP task behavior available through explicit adapters while introducing new identities.
- Add schema migrations through the existing migration mechanism; rehearse against a populated legacy database and preserve evidence and budget records.
- Place business rules in core services; HTTP handlers and CLI commands adapt input/output only.
- Keep secrets out of manifests, SQLite domain records, events, logs, and fixtures. Reuse credential references and the existing secret store; review the storage backend before extending it.
- Do not automatically replay actions after an uncertain crash. Exactly-once external effects cannot be promised without provider support or reconciliation.
- Preserve workspace locking and path protections. Worktree isolation does not imply process or network isolation.
- Do not add source comments or doc comments unless explicitly requested.
- Implement one small reviewable change, report it, and wait for approval before continuing. Do not commit automatically.

## Verification strategy

Use focused domain tests for transitions, migrations, concurrent claims, stale generations, budget aggregation, approval waits, and cancellation. Inject a controllable clock for lease expiry and scheduling tests. Use ACP and extension fixtures to exercise interrupted streams, absent resume capabilities, permission requests, and subprocess death.

Exercise app disconnect, expired credentials, scope changes, and extension updates during active runs without logging credentials. Test SSE reconnects against authoritative persisted state. Browser validation, when requested, must use Dia after `zsh -ic dia-debug`.

For implementation changes, run the relevant focused checks, then the applicable repository gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, and `cargo test --workspace --locked`. Frontend changes require the existing web typecheck, tests, and build. These checks have not been run for this documentation-only step.

## Review checkpoints

- [ ] Review this roadmap and its proposed boundaries.
- [ ] Produce and review document 1 with concrete schema, interfaces, compatibility behavior, and migration acceptance tests.
- [x] Draft the complete feature planning set under the user's explicit batch documentation authorization.
- [ ] Review each feature plan and refine proposed contracts before implementation.
- [ ] Approve a first implementation slice only after its detailed plan has been reviewed.

## Open decisions for detailed plans

- Whether the first durable-session release requires native ACP resume or exposes replay as a distinct operation.
- Lease timing, health thresholds, and operator controls; do not copy Compozy defaults without measuring the local worker lifecycle.
- Whether Loop review is initially human-only or also supports a configured reviewer agent.
- The first app/provider to validate against actual MCP capabilities and authentication requirements.
- Whether agent and Loop package schemas need independent versions from the extension manifest.

These decisions do not block this roadmap. They must be resolved in their owning plan before implementation starts.
