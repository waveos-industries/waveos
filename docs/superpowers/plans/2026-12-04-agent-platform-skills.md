# Agent Platform Skill Guide

**Status:** Implementation guidance; no implementation is authorized by this document.

**Purpose:** Select skills by the task's actual engineering problem. Read the indicated SKILL.md when applying it; listing a skill here does not mean it was applied or that its optional workflow is mandatory.

## Precedence and execution

The user's instructions take precedence: no unsolicited code comments, no plaintext credentials, small changes followed by review, and no automatic commits. The user authorized creating the complete planning set in one documentation step. Future code implementation still requires review checkpoints.

Implement natively with [superpowers:executing-plans](~/.codex/plugins/cache/openai-curated-remote/superpowers/7.0.1/skills/executing-plans/SKILL.md) after plan approval. Do not interpret skill references to subagents, review agents or delegation as authorization to spawn agents.

Shared custom skills belong in `~/.agents/skills/<name>/SKILL.md`. Existing project-local skills can be read in place; do not create or edit shared skills in an agent-specific directory. Paths below describe this workspace environment and are not portable dependencies of WaveOS.

## Common implementation skills

| Skill | Apply when | Expected contribution |
| --- | --- | --- |
| [find-rules](../../../.agents/skills/find-rules/SKILL.md) | Starting a feature implementation | Discover relevant repository rules before editing |
| [rust-engineer](../../../.agents/skills/rust-engineer/SKILL.md) | Implementing core services, records, transport ownership | Explicit ownership, Result-based failures and safe module boundaries |
| [rust-best-practices](~/.agents/skills/rust-best-practices/SKILL.md) | Reviewing Rust implementation choices | Idiomatic APIs and error handling; repository forbids unsafe, unwrap and expect regardless of skill examples |
| [rust-async-patterns](../../../.agents/skills/rust-async-patterns/SKILL.md) | Worker supervision, streams, cancellation, schedulers | Correct task lifetime, cancellation and concurrency behavior |
| [testing-boss](~/.agents/skills/testing-boss/SKILL.md) | Choosing or writing behavioral tests | Test the observable invariant at its owning layer; avoid mock-only integration claims |
| [systematic-debugging](~/.agents/skills/systematic-debugging/SKILL.md) | A failure or unexpected behavior occurs | Reproduce and investigate before changing code |
| [no-workarounds](~/.agents/skills/no-workarounds/SKILL.md) | A proposed fix suppresses a symptom | Preserve ownership, authorization and recovery guarantees |
| [verification-before-completion](../../../.agents/skills/verification-before-completion/SKILL.md) | Claiming completion or passing checks | Require fresh evidence for the actual changed behavior |

Some Rust guidance requests doc comments or suggests expect. Those suggestions do not override the user's no-comment preference or this repository's lints.

## Security and integration skills

| Skill | Apply when | Expected contribution |
| --- | --- | --- |
| [security-audit](~/.agents/skills/security-audit/SKILL.md) | Credentials, OAuth, package trust, webhook ingress or new auth boundaries change | Trace credential exposure and authorization failures |
| [llm-security](~/.agents/skills/llm-security/SKILL.md) | Agents consume external context or invoke connected tools | Separate untrusted instructions from actual permissions |
| [mcp-builder](~/.agents/skills/mcp-builder/SKILL.md) | Implementing an MCP server or bridge | Design discoverable tools, schemas and recoverable errors; do not invoke solely to use an existing MCP client |
| [context7](~/.agents/skills/context7/SKILL.md) | A dependency or protocol API needs current documentation | Verify the exact version in use before implementing against it |
| [sourcebot](../../../.agents/skills/sourcebot/SKILL.md) | External library source behavior needs investigation | Confirm real implementation behavior when the tool is available |

App-provider authentication and supported tools must be researched against current primary documentation during implementation. The pinned Compozy snapshot is historical evidence, not an authority for a provider's current OAuth requirements.

## Frontend skills

| Skill | Apply when | Expected contribution |
| --- | --- | --- |
| [react](~/.agents/skills/react/SKILL.md) | Editing React components and hooks | Correct React 19/Compiler state and Effect behavior |
| [ui-craft](~/.agents/skills/ui-craft/SKILL.md) | Building feature forms, status, timeline or recovery controls | Useful operator flows and explicit loading/error/wait states |
| [typescript-advanced](~/.agents/skills/typescript-advanced/SKILL.md) | Shared event/client contracts require discriminated types | Version-aware payload typing without unsafe casts |
| [app-renderer-systems](~/.agents/skills/app-renderer-systems/SKILL.md) | A feature is approved to adopt a systems/domain layout | Keep adapters, hooks and public exports within a domain; do not impose a repository-wide reorganization |
| [tanstack](~/.agents/skills/tanstack/SKILL.md) | TanStack is already present or its adoption is explicitly approved | Consistent keys, scoped queries and mutations; do not add a dependency just to use the skill |

The current frontend uses plain CSS and its own API hooks. Tailwind, shadcn and Vitest skills are conditional on actual adoption; this plan does not introduce those dependencies. Requested browser tests use Dia, preceded by `zsh -ic dia-debug`.

## Feature routing

| Plan | Primary skills | Conditional support |
| --- | --- | --- |
| Durable runs and sessions | Rust engineer, async patterns, testing boss | React for history/conversation UI; debugging for transport recovery |
| Agent definitions | Rust best practices, LLM security, testing boss | React and UI craft for configuration previews |
| Heartbeat and leases | Async patterns, Rust engineer, testing boss | Systematic debugging for timing failures |
| Bounded Loops | Rust engineer, async patterns, testing boss | React/UI craft for review and budget controls |
| App connections | Security audit, LLM security, testing boss | MCP builder only for a bridge/server; current provider docs; React/UI craft |
| Marketplace packages | Rust best practices, security audit, testing boss | React/UI craft for permission expansion and compatibility |
| Durable automations | Async patterns, security audit, testing boss | React for firing history; current provider docs for webhook verification |
| Delegation and handoff | Async patterns, LLM security, testing boss | Rust engineer for workspace ownership; React for child work |
| Recurring agents and memory | LLM security, async patterns, testing boss | React/UI craft for proposals and explicit notes |
| Observability and clients | Rust best practices, TypeScript advanced, testing boss | React/UI craft; domain layout guidance only for an approved local split |

## Review process

1. Read the owning plan and dependencies; verify current files and tool availability.
2. Load only skills relevant to the next task and announce their use.
3. Resolve skill suggestions against the approved contract and user rules.
4. Implement one reviewable change and verify the observable behavior.
5. Report results and stop for approval before the next change.

No skill installation, new skill authoring, infrastructure provisioning, account connection, or external message sending is required to review these plans.

