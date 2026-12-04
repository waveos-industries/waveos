# WaveOS — Initial Diagnostic

Date: 2026-12-04.

This first pass covers the workspace structure, the main execution flow, file and terminal routes, and frontend state. It is not an exhaustive audit of every file or export. Pre-existing changes were preserved.

Skills applied: `find-rules`, `architectural-analysis`, `no-workarounds`, and `verification-before-completion`, from `.agents/skills`.

## Findings

### 1. High — Credential redaction does not cover all configured models and agents

References: `crates/wave-core/src/provider.rs:254`, `crates/wave-core/src/engine.rs:307`, `crates/wave-core/src/engine.rs:366`, `crates/wave-daemon/src/web/terminal.rs:26`, and `crates/wave-daemon/src/web/files.rs:106`.

`Model.api_key_env` allows any environment variable name. However, several code paths pass only `WAVE_API_KEY` to `redact`. The function also scans for `TOKEN`, `SECRET`, `PASSWORD`, and `API_KEY` in variable names, but a credential configured as `PROVIDER_AUTH` falls outside that filter. Its value can reach evidence, events, file responses, and persisted terminal history. The final agent summary already uses `model.api_key_env`, showing inconsistent application of the same rule.

High confidence by inspection. No real credential values were inspected and no exposure of real data was demonstrated. Suggested fix: build a redaction policy from configured models and agents and apply it before persistence and responses. Test with synthetic values only.

### 2. Medium — Re-saving can restore the original content

Reference: `web/src/workspace.tsx:27`.

The textarea displays `value ?? saved ?? data.content`, whereas `save()` sends `value ?? data?.content ?? ''`. After editing and saving, entering edit mode again and clicking Discard clears `value` while keeping `saved`. When reopening edit mode and saving without typing, the UI displays the saved version, but the request sends the original version from `data.content`.

High confidence by inspection; browser reproduction still pending. Suggested fix: keep a single representation of the current content and use the same source for both display and persistence. Cover the sequence edit → save → edit → discard → edit → save.

### 3. Medium — Activity persistence failures are ignored

Reference: `crates/wave-core/src/engine.rs:349` (`persist_update`).

Calls to `store.record` for `agent_chunk` and `tool_activity` discard their errors with `let _ =`. A SQLite failure can drop parts of the history while execution continues without signaling data loss, weakening the traceability promised by the UI.

High confidence regarding the discarded errors; the desired behavior on failure needs to be defined. Propagating the error also requires handling agent shutdown and task state transitions cleanly.

## Structure and Maintenance

Core responsibilities are separated across core, ACP, daemon, CLI, and frontend. Public Rust modules should not be classified as dead code solely due to the absence of internal consumers.

`web/src/marketplace.tsx` has 743 lines and `extensions/oauth.rs` has 561 lines. They are candidates for a later responsibility review; file size alone does not justify refactoring. Several UI components pack functions and JSX into long single lines, making state paths (such as finding 2) harder to review.

No dead files, dependency cycles, or duplication clusters were confirmed at this stage.

## Verification Run

- `cargo test --offline --workspace --locked`: 78 tests passed; 1 ignored.
- `bun run --cwd web typecheck`: passed.
- `bun test --cwd web`: 5 tests passed.
- `cargo fmt --all --check`: passed.

Clippy, release build, browser tests, and calls to commercial providers were not run at this stage. Passing existing tests does not invalidate the issues identified by inspection.

## Proposed Next Step

Investigate and fix finding 1 in a dedicated step, with regression tests using synthetic credentials and without modifying in-progress features. Wait for user review before implementing.

## Fixes After Authorization

The user authorized implementing all improvements from the diagnostic. All three findings above were addressed; the earlier references and results represent the initial analysis.

### Credentials

Added `crates/wave-core/src/redaction.rs`, providing a shared policy built from both tiers, custom agents, and the previously recognized sensitive variable patterns. Overlapping values are redacted from longest to shortest, and strings inside JSON payloads are redacted before serialization.

The engine applies this policy to summaries, events, evidence, and interruption reasons. Secrets from resolved extensions are merged during execution. The API applies the same policy to files, diffs, terminal, snapshot, task details, and errors. File writes and commands containing configured credentials are rejected before persistence. OAuth errors are redacted before HTML escaping.

Preserved the minimum four-byte threshold for redacted values. This does not replace the recommendation to pass credentials through environment variables. No real credentials were inspected and no existing history was migrated or deleted.

### Editor

In `web/src/workspace.tsx`, display and persistence now share the same current content source. The draft is cleared after saving, Discard preserves the saved version, and edit controls are disabled while a save is in flight.

Regression reproduced and verified in Dia, after running `zsh -ic dia-debug`, in a temporary repository:

| Version | Content shown after discard | Content written on re-save |
| ------- | --------------------------- | -------------------------- |
| Before  | `saved content`             | `original content`         |
| Fixed   | `saved content`             | `saved content`            |

The sequence tested was edit → save → edit other content → discard → edit → save without typing. The script lives in `.audits/editor-regression.js` and refuses projects outside the temporary review directory. It is not part of the Bun test suite and was executed through the Dia MCP. The temporary instance and test tab were closed.

### Activity Persistence

`persist_update` now returns `Result`. SQLite failures propagate through ACP stream processing, abort execution, and transition the task to `NeedsYou` instead of allowing completion without history. When the database remains reachable, the failure reason is recorded on the task state; if the database itself is unavailable, the error is returned to the caller.

The test uses a real SQLite database with a trigger that rejects activity inserts. It covers messages, tool calls, and call updates; it verifies the `NeedsYou` state, the failure reason, and the absence of subsequent verification.

### Final Validation

- `cargo test --offline --workspace --locked`: 83 passed; 1 ignored.
- `cargo clippy --offline --workspace --all-targets --all-features --locked -- -D warnings`: passed.
- `cargo build --offline --workspace --release --locked`: passed.
- `python3 scripts/smoke.py`: passed, covering release CLI, branch, worktree, evidence, routing, budget, and stdio daemon.
- `bun run --cwd web typecheck`: passed.
- `bun test --cwd web`: 5 passed.
- `bun run --cwd web build`: passed; embedded assets updated.
- `cargo fmt --all --check` and `git diff --check`: passed.
- Dia: editor regression failed before and passed after the fix.

Credential tests use synthetic values only, in isolated subprocesses, without mutating the global test environment. They reproduce the failure before the fix and cover tiers, custom agents, files, write blocking, terminal, diff, snapshot, details, errors, and overlapping values. No calls were made to commercial agents.

The analysis remains bounded to the initial scope. There is not enough evidence at this stage to remove public code or refactor marketplace and OAuth based on file size alone.
