# WaveOS: Architecture and Design Proposal

> **WaveOS** is a local-first agent control plane built in **Rust**, designed around structured task routing, deterministic context slicing, preventive budget governance, and flexible workspace execution.

---

## 1. Overview and Positioning

**WaveOS** addresses two major sources of friction in AI-assisted software development:

1. **Operational chaos across multiple agents** (scattered terminals, concurrent edits on the same repository, poor visibility into blockers).
2. **Excessive cost and token waste** caused by repeatedly re-reading large specs and using frontier models for mechanical tasks.

### Core Design Pillars
* **Local Control Plane:** Rust daemon, SQLite state persistence, Agent Client Protocol (ACP) integration, Git worktree isolation, evidence-based verification (tests/commands), and a human-in-the-loop **Needs You** approval queue.
* **Cost & Context Discipline:** Task-based model routing (*Dynamic Model Router*), preventive budget caps (*Token Budgeting*), targeted context slicing instead of dumping full documents, and active output compaction.

---

## 2. Architecture Overview

```mermaid
flowchart TD
    subgraph Entry & Governance
        Human["Developer"]
        BudgetEngine["Token Budget & Policy Guard<br/>(Spend and retry caps)"]
    end

    subgraph WaveOS Control Plane [WaveOS Daemon]
        Router["Dynamic Model Router<br/>(Task complexity classifier)"]
        WorkspaceMgr["Workspace Engine<br/>(Isolated Worktree OR Direct Branch)"]
        ContextIndexer["Context Slicer<br/>(Targeted slicing without full re-reads)"]
    end

    subgraph Specialized Execution
        FastTier["Fast / Low-Cost Tier<br/>(Flash / Haiku / Mini)<br/>• Summaries and memory<br/>• Status and checklist updates<br/>• Formatting and simple checks"]
        DeepTier["Deep / High-Reasoning Tier<br/>(Sonnet / Opus / Pro / O3)<br/>• Architecture and design<br/>• Complex debugging<br/>• Refactoring and deep reviews"]
    end

    subgraph Verification & Handoff
        EvidenceGate["Evidence & Test Gate<br/>(Local verification commands)"]
        NeedsYou["'Needs You' Queue<br/>(Human approval on critical decisions)"]
    end

    Human --> BudgetEngine --> WaveOS Control Plane
    Router -->|Simple / mechanical task| FastTier
    Router -->|Complex / architecture task| DeepTier
    ContextIndexer --> Router
    FastTier --> WorkspaceMgr
    DeepTier --> WorkspaceMgr
    WorkspaceMgr --> EvidenceGate
    EvidenceGate -->|Blocker / Uncertainty| NeedsYou
```

---

## 3. Solving Token and Cost Waste

| Common Problem | WaveOS Approach | Target Impact |
| :--- | :--- | :--- |
| **Repetitive grounding:** Every subtask re-reads full specs, all ADRs, and the entire task list from scratch. | **Task Context Slicing:** Each task receives only the spec sections and files explicitly referenced for that task. | ~60%–75% fewer input tokens |
| **Single model for everything:** Trivial tasks (updating checkboxes, memory, git status) use the flagship model. | **Dynamic Model Router:** Mechanical tasks route to fast, low-cost models; complex work routes to deep models. | ~80% cost reduction on mechanical tasks |
| **Unbounded retry loops:** Agents repeatedly attempt fixes while accumulating long histories. | **Hard Budget Caps:** Configurable retry limits (e.g., max 3 iterations) and per-task spend ceilings. Reaching a limit escalates to *Needs You*. | Prevents runaway loop drift |
| **Log bloat in transcripts:** Long terminal outputs inflate context on every turn. | **Output Pruning & Compaction:** Bounds captured output while preserving relevant error tails. | ~40% fewer history tokens |

*(Note: percentage estimates above represent original design targets rather than measured benchmarks.)*

---

## 4. Development Workflow

1. **Structured Planning:**
   - Define the objective. WaveOS structures the plan and decomposes it into tasks with explicit dependencies and verification commands.
2. **Routing and Flexible Workspace Selection:**
   - Choose how to execute:
     - **Worktree Mode (for parallel agents):** Creates an isolated Git worktree without disturbing the primary working tree.
     - **Direct Branch Mode (optional):** Applies changes directly on the current branch under an exclusive writer lock.
   - The router selects the appropriate tier (`fast` or `deep`) for the task.
3. **Focused Execution:**
   - The agent runs with surgical context. Projections and workflow memory update mechanically without extra model calls.
4. **Evidence Gate:**
   - Work is only marked `Done` when verification commands pass with clean evidence.
5. **Human Decisions Only When Needed:**
   - Ambiguities, permission prompts, persistent failures, or budget boundaries escalate to *Needs You*.

---

## 5. Implementation Roadmap

### Phase 1: Dynamic Model Router
* **Goal:** Classify task types before dispatch and route to the right model tier:
  - **Fast Tier:** Documentation, status updates, formatting, checklist extraction, memory summaries.
  - **Deep Tier:** Feature implementation, refactoring, architecture, complex debugging.
* **Acceptance Criteria:** Zero-overhead heuristic classification with explicit tier overrides and per-token cost tracking.

### Phase 2: Context Slicer
* **Goal:** Extract only the spec sections (`<!-- section: name -->`) and files explicitly linked to each task.
* **Acceptance Criteria:** Inject only relevant slices and fail fast if required context exceeds the configured limit.

### Phase 3: Workspace Engine & Evidence Gate
* **Goal:** Support both isolated Git worktrees and locked direct branch execution, paired with mandatory verification commands and *Needs You* escalation.

---

## 6. Technical Specification

### 6.1 Technology Stack
* **Language:** **Rust** (Edition 2024 / 1.89+)
  - Low idle memory footprint for an always-on local daemon.
  - Memory safety and data-race freedom across concurrent agent runs.
  - Explicit state machine modeling with algebraic enums and exhaustive pattern matching.
  - Fast local routing and context slicing with no GC pauses.
* **Key Crates:**
  - Async runtime: `tokio` (including `tokio::process` for subprocess lifecycle management)
  - Database: `sqlx` with embedded SQLite for tasks, events, budgets, profiles, extensions, and marketplace state
  - HTTP / IPC: `axum` (local HTTP + SSE) and Unix Domain Sockets (`tokio::net::UnixListener`) + stdio fallback
  - Serialization: `serde`, `serde_json`, `toml`
  - Git & Worktrees: controlled Git subprocess invocation

### 6.2 Dynamic Model Router

#### Heuristic Routing Matrix
| Task Type | Prompt / Context Signals | Selected Tier |
| :--- | :--- | :--- |
| **Docs & Status** | `update _tasks.md`, `check checkboxes`, `write summary`, `compact memory` | **Fast Tier** |
| **Linting & Formatting** | `oxlint`, `eslint`, `gofmt`, `prettier`, spacing/import fixes | **Fast Tier** |
| **Checklist Extraction** | `extract acceptance criteria`, `build execution checklist` | **Fast Tier** |
| **Implementation** | `implement feature`, `write function`, `refactor module`, `add endpoint` | **Deep Tier** |
| **Debugging** | `test failed`, `stack trace`, `debug concurrency`, `investigate panic` | **Deep Tier** |
| **Architecture Review** | `review PRD`, `validate ADR`, `system design review` | **Deep Tier** |

#### Decision Contract (JSON)
```json
{
  "task_id": "TASK-102",
  "tier": "fast",
  "selected_model": "fast-model-example",
  "reason": "Task matches documentation and memory update heuristics",
  "token_budget_limit": 15000,
  "cost_ceiling_usd": 0.05
}
```

### 6.3 Context Slicer
1. Tasks reference named anchors in `.waveos/spec.md` (e.g., `<!-- section: auth_service -->`).
2. Explicitly selected workspace files are re-read on each attempt.
3. Global constraints in root `AGENTS.md` are preserved alongside the task-specific pack.

### 6.4 Workspace Engine (`branch` vs. `worktree`)
```toml
[workspace]
default_mode = "branch" # "branch" (current checkout with lock) or "worktree" (isolated)
worktree_prefix = ".waveos/worktrees/"
```
* **`branch` mode:** Runs directly in the repository checkout under an exclusive writer lock (no automatic stashing).
* **`worktree` mode:** Creates an isolated checkout via `git worktree add` for parallel agent execution.

### 6.5 Budget Governance & Guardrails
* **Per-Task Ceiling:** Configurable microdollar and token limits per task.
* **Stall / Loop Detection:** Stops after configurable consecutive failures (default: 3 attempts per approval cycle).
* **Boundary Action:** Freezes the task in **`NeedsYou`** until the user approves continuation or adds budget.

---

## 7. Command-Line Interface (`wave`)

```bash
# Initialization & configuration
wave init
wave config set workspace.default_mode branch

# Planning & tasks
wave plan "Add OAuth2 authentication"
wave task list
wave task show TASK-101 --context

# Execution
wave task run TASK-101
wave task run TASK-101 --mode branch
wave task run TASK-101 --mode worktree
wave task run TASK-101 --tier deep

# Monitoring, budgets & approvals
wave board
wave status
wave budget
wave approve TASK-101
```

---

## 8. Task Lifecycle State Machine

```mermaid
stateDiagram-v2
    [*] --> Planned: Task created or imported
    Planned --> Slicing: Context pack assembled
    Slicing --> Routing: Router selects Fast or Deep tier
    Routing --> InProgress: Execution starts in Branch or Worktree
    InProgress --> Verifying: Agent finishes, verification runs

    Verifying --> Done: Verification passes with clean evidence
    Verifying --> InProgress: Retryable failure (within attempt limit)
    Verifying --> NeedsYou: Persistent failure, permission prompt, or budget cap

    NeedsYou --> InProgress: User approves or extends budget
    NeedsYou --> Canceled: User cancels task
    Done --> [*]
    Canceled --> [*]
```

---

## 9. Evidence Gate

To prevent false completion claims or silent regressions:

1. **Pre-Change Signal (Red):** By default, verification runs before implementation to confirm the check fails before changes are made (`policy.require_red = true`).
2. **Post-Change Signal (Green):** After implementation, the same verification command runs again; the task only transitions to `Done` on exit code `0`.
3. **Persisted Evidence:** Command, working directory, exit code, bounded output, and SHA-256 repository fingerprints are stored in SQLite.

---

## 10. Workspace Layout

```text
waveos/
├── Cargo.toml
├── Cargo.lock
├── crates/
│   ├── wave-cli/       # CLI binary (`wave`) and ANSI TUI board
│   ├── wave-daemon/    # Local daemon (Unix socket / stdio), Axum HTTP/SSE API, embedded UI
│   ├── wave-core/      # Domain, SQLite store, router, slicer, engine, profiles, extensions, marketplace
│   └── wave-acp/       # ACP v1 JSON-RPC client
├── web/                # React 19 + React Compiler frontend
└── docs/               # Project documentation
```
