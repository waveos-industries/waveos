# WaveOS Local Verification

Date: 2026-12-03. Platform: macOS ARM64. Compiler: rustc 1.89.0. Dependencies compiled offline with `Cargo.lock`.

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | Passed |
| `cargo clippy --offline --workspace --all-targets --all-features --locked -- -D warnings` | Passed, no warnings |
| `cargo test --offline --workspace --locked` | 44 tests passed; 1 socket test separated |
| `cargo build --offline --workspace --release --locked` | Passed |
| `python3 scripts/smoke.py` | Passed with release binaries |
| `wave status` in the initialized project directory | Passed |
| Commercial provider / real authenticated agent | Not executed; requires user configuration |
| Unix socket | Not validated in this sandbox; `bind` returns `Operation not permitted` |

The smoke test creates a temporary repository, runs a deterministic ACP agent subprocess, validates one task in `branch` mode and another in `worktree` mode, checks isolation, evidence, routing, board, memory, and advisory accounting, and communicates with the real daemon over stdio. No paid API calls are made.

The independent review was static. Issues found were fixed with tests covering duplicate charging, endpoints with userinfo, conflicting files, rollback when directory creation fails, workspace context, hashes with ephemeral identifiers, and fingerprints over large files. The suite also covers retry limits, concurrent recovery, and subprocess cancellation.

Unix socket validation can be executed in an environment that permits local socket binding using `cargo test -p wave-daemon --test ipc -- --ignored`. It is also included in the CI workflow.

Comparisons and percentage estimates in the original architecture proposal are initial hypotheses rather than measured benchmarks of this implementation. Known limitations and stack differences are documented in `README.md`.

## Graphical Interface — Update

The local web interface was implemented in React 19 with React Compiler, embedded in the Rust binary, and served by Axum on loopback. Launch it with `wave ui --open` (default port `4321`).

Validation results for the UI update: 55 Rust tests passed, 5 Bun tests passed, TypeScript typecheck clean, frontend built with React Compiler, `fmt`, Clippy, and release build passing. The legacy Unix socket test remains separated. HTTP route tests use `Router::oneshot` without binding a socket.

Initial browser navigation confirmed shell loading, SSE connection, and task creation via the form. Remaining exploratory UI checks were left for manual verification. No commercial agents were executed and no provider credentials were consumed.

The independent review identified and motivated fixes for SSE shutdown, exclusive write locking in worktrees, private file protection in diffs, refreshing displayed content after saving, and releasing an automation's budget reservation when execution capacity is unavailable. Backend tests cover all of these paths. An additional test reproduced lock retention across duplicated handles; release is now explicit in the guard's `Drop` implementation.

Task archival preserves accounting, evidence, and files. The interface never auto-commits or pushes. Current limitations (non-PTY command terminal and single-project instance per process) are documented in `README.md`.
