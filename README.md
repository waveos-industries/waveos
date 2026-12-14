# WaveOS

**A local-first control plane for AI coding agents, built in Rust.**

WaveOS gives you a single, structured workspace to plan, route, execute, verify, and review AI-assisted software tasks—without babysitting scattered terminal windows or burning tokens on unbounded loops. It combines a lightweight Rust daemon, SQLite state persistence, a local Web UI embedded in the binary, and a full CLI.

## Why WaveOS?

Running coding agents ad hoc across terminals creates two recurring problems: operational chaos (conflicting edits, opaque progress, lost context) and runaway token spend (re-reading entire specs and using frontier models for mechanical tasks).

WaveOS addresses both with explicit engineering controls:

- **Local-First Control Plane:** A single Rust binary (`wave`) runs the backend, SQLite store, SSE event stream, and embedded React 19 interface locally on `127.0.0.1:4321`.
- **Two-Tier Model Routing:** Separates `fast` and `deep` model tiers in `waveos.toml`. Mechanical tasks (summaries, formatting, status) route to `fast`; implementation and investigation default to `deep`.
- **OpenAI-Compatible & ACP v1 Executors:** Connect any OpenAI-compatible Chat Completions endpoint or any Agent Client Protocol (ACP v1) agent/adapter (such as Codex or Claude Code).
- **Atomic Budget Governance:** Reserves conservative input/output token and microdollar budgets in SQLite before HTTP execution, enforces retry caps, and pauses for human approval (`NeedsYou`) on policy or budget boundaries.
- **Evidence-Driven Verification:** Every task requires an explicit `argv` verification command. By default, verification must fail before implementation and pass after, recording exit codes, bounded output, and SHA-256 repository fingerprints.
- **Deterministic Context Slicing:** Pulls only referenced `<!-- section: name -->` blocks from `.waveos/spec.md`, root `AGENTS.md`, and explicitly selected files—failing fast instead of silently truncating.
- **Flexible Workspaces:** Run tasks directly on the current `branch` with an exclusive writer lock, or isolate parallel work in Git `worktree` checkouts (`.waveos/worktrees/<TASK-ID>`).
- **Profiles, Extensions & Marketplace:** Isolate configurations across profiles, install `agent-plugin` packages (skills + MCP servers) with SHA-256 content-addressed caching and trust gates, and browse/refresh offline-capable marketplace catalogs.
- **Automations & Recovery:** Schedule recurring tasks with per-run budgets and recover interrupted executions safely into `NeedsYou`.

## Install

macOS (Apple silicon) and Linux (x86_64 with glibc 2.34 or newer):

```sh
curl -fsSL https://raw.githubusercontent.com/waveos-industries/waveos/main/scripts/install.sh | sh
```

or with Homebrew:

```sh
brew install waveos-industries/tap/waveos
```

The script verifies the SHA-256 checksum and installs `wave` and `wave-daemon` in `~/.local/bin`. Set `WAVE_INSTALL_DIR` or `WAVE_VERSION` to change the destination or pin a version.

Linux binaries are built on Ubuntu 22.04 and need `GLIBC_2.34` or newer (check with `ldd --version`). musl distributions such as Alpine are not supported. The script runs the downloaded binaries before installing them and keeps the existing installation if they do not run.

Then, inside a Git repository:

```sh
wave ui --open
```

CLI agents (Claude Code, Codex and others) must be installed and authenticated; their presets also need Node.js for `npx`.

## Quick Start

### Prerequisites

- **Rust 1.100+** and Cargo
- **Git**
- **macOS or Linux**

*(Node.js / Bun are only needed if you modify the frontend; the compiled `wave` binary already embeds all UI assets.)*

### Build from source

```sh
cargo build --workspace --release --locked
./target/release/wave ui --open
```

Open the address printed by `wave ui` (`http://127.0.0.1:4321/?auth=...`). Each launch generates a random access key, stored in `.waveos/web.token` with mode `0600`; the first visit exchanges it for an `HttpOnly` session cookie and removes it from the address bar. Requests without that session are rejected. The UI provides:

- Dock, persisted tabs, split panes, command/task palette, and light/dark themes
- Overview, Kanban/list sessions, agent conversation & activity timeline
- Context viewer, verification evidence, task creation/editing/approval/archival
- Default agents, custom profiles, extensions & marketplace browser
- Automations, workspace file explorer/editor, diff viewer, command terminal, usage tracking, and settings

To run against a different repository:

```sh
/path/to/waveos/target/release/wave --root /path/to/project ui --port 4322 --open
```

### Run from the CLI

```sh
# Initialize WaveOS in your target Git repository
wave init

# Add a task with an explicit verification command and context file
wave task add "Implement the requested behavior" \
  --id TASK-1 \
  --verify '["cargo","test","behavior"]' \
  --context src/lib.rs

# Inspect the resolved context pack
wave task show TASK-1 --context

# Execute the task and check status
wave task run TASK-1
wave status
```

> Configure an executor before running `wave task run`. The initial setup never triggers paid API calls.

## Executors & Model Routing

`fast` and `deep` tiers are configured independently in `waveos.toml`. Unknown task types default to `deep`, and `--tier fast|deep` overrides routing on any command.

### OpenAI-Compatible HTTP Transport

Uses a Chat Completions endpoint with JSON output, `max_tokens`, and usage accounting. Prices are configured in **integer microdollars per million tokens** (`1 USD = 1,000,000 micros`). API keys are always read from the environment variable named in `api_key_env`, never stored in TOML.

```sh
wave config set models.deep.transport openai
wave config set models.deep.name 'your-provider-model'
wave config set models.deep.endpoint 'https://your-provider.example/v1/chat/completions'
wave config set models.deep.max_output_tokens 2048
```

Zeroed prices are rejected before execution. File writes are pre-validated to block writes outside the workspace, protected paths, and symlink escapes.

### ACP v1 Transport

Spawns a configured ACP v1 agent or adapter, negotiates capabilities, injects enabled profile MCP servers into `session/new`, and streams prompts. Ready-to-use presets for Codex and Claude Code ACP adapters are available in the UI (your native CLI must already be installed and authenticated).

```sh
wave config set models.deep.transport acp
wave config set models.deep.command '["/absolute/path/to/acp-agent"]'
```

Because ACP does not provide a universal per-call spend cap, `policy.strict_budget = true` refuses ACP by default. To enable ACP with advisory accounting:

```sh
wave config set policy.strict_budget false
```

Permission requests pause the task in `NeedsYou`. Approvals are bound by a one-time hash of the action and workspace.

## Budgets, Verification & Approvals

- **Atomic Reservations:** HTTP executions reserve a conservative token and cost estimate in SQLite before sending a request, settling actual usage afterward. `wave budget` reports recorded spend and limits.
- **Verification Gate:** Commands run as explicit `argv` arrays (no implicit shell; pass `sh -c` explicitly if needed). Set `policy.require_red = false` for documentation or refactoring tasks where tests already pass.
- **Human-in-the-Loop (`NeedsYou`):** Failures, timeouts, missing context, insufficient budget, or permission prompts transition tasks to `NeedsYou` (default cap: 3 attempts per approval cycle).

```sh
wave task events TASK-1
wave approve TASK-1
wave approve TASK-1 --permission DISPLAYED_HASH
wave approve TASK-1 --extra-micros 500000 --extra-tokens 10000
wave task run TASK-1
```

## Planning, Context & Workspaces

Generate a structured plan with `wave plan "objective"` (using the `deep` HTTP tier) or import one offline without calling an LLM:

```sh
wave plan --from examples/plan.json
wave task show TASK-101
wave task set TASK-101 --context src/lib.rs
wave approve TASK-101
wave task run TASK-101
```

SQLite (`.waveos/state.db`) is the source of truth; `.waveos/tasks/_tasks.md` and `.waveos/memory/*.md` are regenerable Markdown projections.

- **`branch` mode:** Runs in the current checkout under an exclusive writer lock (no automatic stashing).
- **`worktree` mode:** Creates `.waveos/worktrees/<TASK-ID>` on branch `waveos/<TASK-ID>`:

```sh
wave task run TASK-1 --mode worktree
```

Worktrees isolate files (not network, ports, or host credentials) and are preserved for manual review. WaveOS never auto-commits, merges, or pushes.

## Profiles, Extensions & Marketplace

Manage isolated profiles, install `agent-plugin` extensions (skills + MCP servers), and query marketplace feeds from the UI or CLI:

```sh
# Profiles
wave profile list
wave profile create work "Work Profile"
wave profile use work

# Extensions
wave extension list
wave extension preview <source>
wave extension install <source>
wave extension enable <name>
wave extension disable <name>

# Marketplace
wave marketplace search <query>
wave marketplace info <source> <entry_id>
wave marketplace refresh
wave marketplace sources list
```

`search` lists entries as `<source>/<entry_id>`; `info` takes the two parts as separate arguments. `info` reads the local cache, so run `search` or `refresh` first. There is no install-by-name command: pass `payload.artifact_url`, `tier` and, when it is not empty, `digest_sha256` from `info` to `extension install`:

```sh
wave marketplace search linear
wave marketplace info waveos-catalog linear
wave extension install '<artifact_url>' --tier <tier> --digest <digest_sha256>
```

Keep the quotes: some URLs end in `#path=...`. Without `--tier`, an extension is `unverified`.

Extensions are verified against a SHA-256 content-addressed cache and trust gate (`official` / `community` vs `unverified`, blocked by default; to allow it, set `trust.allow_unverified = true` in `waveos.toml` and pass `--allow-unverified`). Secret inputs bind to environment variable names (`secret_env`) and are never persisted in plaintext.

## Daemon & TUI Board

```sh
wave daemon start
wave task run TASK-1 --daemon
wave daemon status
wave task cancel TASK-1
wave daemon stop

# Live ANSI board (or single snapshot)
wave board
wave board --once
```

The daemon listens on `.waveos/daemon.sock` (user-scoped permissions). In environments that restrict Unix sockets, run the daemon over newline-delimited JSON on stdio:

```sh
printf '%s\n' '{"method":"ping"}' '{"method":"status"}' '{"method":"shutdown"}' | ./target/release/wave-daemon --root /path/to/repo --stdio
```

Use `wave recover` after an unexpected interruption to move abandoned runs to `NeedsYou`.

## Architecture

| Crate / Directory | Responsibility |
| --- | --- |
| `crates/wave-core` | Domain model, SQLite store & migrations, model router, context slicer, engine, workspace locking, profiles, extensions runtime, marketplace catalog |
| `crates/wave-acp` | Agent Client Protocol (ACP v1) JSON-RPC client and MCP server injection |
| `crates/wave-daemon` | Local daemon (Unix socket & stdio), Axum HTTP API, SSE event stream, embedded UI assets |
| `crates/wave-cli` | `wave` binary and ANSI TUI board |
| `web/` | React 19 + React Compiler TypeScript frontend (bundled into `crates/wave-daemon/assets`) |

The Rust workspace forbids `unsafe` code (`unsafe_code = "forbid"`) and denies `unwrap_used` / `expect_used` via Clippy.

## Development & Verification

### Rust

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
```

To run the Unix socket integration test in environments that allow binding local sockets:

```sh
cargo test -p wave-daemon --test ipc -- --ignored
```

### Frontend

```sh
cd web
bun install --frozen-lockfile --ignore-scripts
bun run typecheck
bun test
bun run build
cd ..
cargo build --workspace --release --locked
```

`bun run build` writes the embedded assets to `crates/wave-daemon/assets`; rebuild the Rust workspace afterward so the binary serves the updated UI.

## Inspiration

WaveOS is inspired by [CompozyOS](https://compozy.com). It is an independent implementation in Rust and is not affiliated with Compozy.

## License

MIT

### Shared hooks, CI and release rehearsals

Use Bun **1.4.5** and the pinned Rust toolchain. Install both dependency roots explicitly:

```sh
make dependencies
make hooks-install
```

Husky checks staged content at commit time and the actual pushed commits before a push. It preserves unstaged changes and never formats or stages files automatically. Commit messages use `type: subject`, for example `ci: validate macOS builds`; attribution/signature trailers are prohibited. Existing custom hook settings are preserved. `make hooks-uninstall` removes only this checkout's managed setting.

Run `make verify` for frontend, embedded assets, Rust, IPC and hook contracts. `make security` also requires cargo-deny and network access to advisory databases. `make workflow-check` uses pinned Actionlint through Go and may download its toolchain on first use. CI runs these checks on Linux and macOS and exposes a stable **Verify** result.

If frontend sources change, run `make web` and review the generated files. `make assets-check` compares a temporary build against tracked embedded assets without rewriting them. Intentional emergency hook bypass is `HUSKY=0 git commit ...` or `HUSKY=0 git push ...`; it does not bypass CI.

Release-note fragments and publication instructions are in [.release-notes/README.md](.release-notes/README.md) and [the workflow guide](docs/verification.md). `make release-check VERSION=0.1.0` rehearses packaging for the current workspace version and never publishes. The release workflow defaults to rehearsal; real publication requires a prepared tag, successful CI on the exact commit, explicit dispatch and the protected `release` environment.
