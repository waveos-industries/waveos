# WaveOS — Structure, Security, Performance and Code Quality Review

Date: 2026-12-04. Scope: `crates/*` (Rust, ~13k lines) and `web/src` (React). Analysis only; no source file was changed.

Skills applied from `.claude/skills`: `architectural-analysis`, `rust-best-practices`, `rust-async-patterns`, `rust-coding-guidelines`, `no-workarounds`. This report complements `architectural-analysis-2026-12-04.md`, whose three findings are already fixed.

Baseline: `cargo clippy --offline --workspace --all-targets --locked -- -D warnings` passes. Findings below come from code inspection; none was reproduced at runtime. Confidence is stated per item.

## What is already solid

- Workspace split (`wave-core`, `wave-acp`, `wave-daemon`, `wave-cli`) with no dependency cycles; `unsafe_code = "forbid"`, `unwrap_used`/`expect_used = "deny"`.
- Web guard: Host allowlist (DNS-rebinding defense), same-origin + `X-WaveOS-Client` header for mutations, CSP, `nosniff`, `no-store`, 2 MB body limit.
- Processes: argv execution for verification, process groups killed on timeout/drop, bounded output.
- Outbound: HTTPS-only endpoints (loopback HTTP allowed), provider client with redirects disabled, PKCE + `state` + TTL for OAuth, Keychain writes via hex over stdin.
- Extensions: symlinks rejected in packages, SHA-256 content addressing, trust tiers.
- Budget: atomic reservation/settlement in SQLite; Unix socket created with `0600`.

## Security

### S1 — High — Web API has no authentication beyond browser-oriented checks

`crates/wave-daemon/src/web/mod.rs:248` (`guard`)

The guard stops browsers (DNS rebinding, CSRF) but any non-browser client that can reach `127.0.0.1:<port>` can send the right `Host`, no `Origin` and `X-WaveOS-Client: web`. That gives full access to `/api/terminal` (`sh -c`), `/api/file` writes, extension install and MCP probing (which spawns configured commands). Reachable by other OS users on a shared machine, containers sharing the network namespace, or any local process (for example a malicious package install script). The Unix-socket daemon already restricts access with `0600`; the HTTP surface does not have an equivalent.

Confidence: high. Fix: generate a random per-launch token, store it in `.waveos/` with `0600`, deliver it to the UI as an `HttpOnly; SameSite=Strict` cookie set when `wave ui --open` opens a one-time URL, and require it in `guard` for every `/api/*` request.

### S2 — Medium — Outbound clients follow redirects without re-validating the target

`extensions/cache.rs:107`, `marketplace/source.rs:81`, `extensions/oauth.rs:505`, `extensions/mcp_probe.rs:298`

`validate_endpoint` checks only the first URL. reqwest follows up to 10 redirects by default, so an HTTPS URL can redirect to plain HTTP or to internal addresses (`169.254.169.254`, LAN services). `provider.rs:61` already uses `redirect::Policy::none()`; the other four clients do not.

Confidence: high. Fix: one shared client builder in `wave-core` with a custom redirect policy that runs `validate_endpoint` on every hop (or disables redirects where they are not needed).

### S3 — Medium — Unbounded downloads and archive extraction

`extensions/cache.rs:121`, `marketplace/source.rs:98`, `extensions/cache.rs:192`

`response.bytes()` buffers the whole body before the size check, so a hostile catalog or extension URL can exhaust memory. `extract_archive` then runs `tar -xzf` with no limit on decompressed size or file count; `copy_dir_safe` counts only after everything was written to disk (decompression bomb). Archives without a declared digest are accepted (`verify_digest` with `None`), relying solely on the trust gate.

Confidence: high for the buffering, medium for practical impact. Fix: reject on `Content-Length` above the limit and read with `bytes_stream()` under a running cap; extract in-process (`flate2` + `tar` crates) with byte/file-count limits and path checks per entry.

### S4 — Medium — Daemon IPC still uses the legacy narrow redaction

`crates/wave-daemon/src/lib.rs:153`, `:216`, `:241`

`serve_stdio` and `connection` call `provider::redact(&error, "WAVE_API_KEY")`, which ignores custom `api_key_env` names and agent credentials. One call persists the result as an `execution_error` event in SQLite. The web layer and engine were moved to `Redactor::for_config`; these three paths were missed.

Confidence: high. Fix: use `Redactor::for_config` in the daemon and remove `provider::redact` so the narrow variant cannot be reused.

### S5 — Low/Medium — File API checks the requested path, not the resolved target

`crates/wave-daemon/src/web/files.rs:48` (`permitted`), `crates/wave-core/src/context.rs:60` (`project_file`)

`permitted` validates the relative path before canonicalization. A symlink inside the repository pointing to `.env`, `.git/config` or `.git/hooks/pre-commit` passes both checks, because the target is still inside the root. Writing through such a link to a Git hook leads to code execution on the next commit. The denylist also misses common secret files (`.npmrc`, `.pypirc`, `*.pem`, `.aws/`, `.ssh/`).

Confidence: medium (requires a symlink planted in the repo, for example by an agent). Fix: run `permitted` on `canonical.strip_prefix(root)`, refuse symlinks on write (open with `O_NOFOLLOW`), and extend the denylist.

## Performance

### P1 — High — SSE rebuilds the full snapshot every second per client

`crates/wave-daemon/src/web/mod.rs:315` (`events`), `:299` (`snapshot_value`)

Each tick, per open tab: reads `waveos.toml`, runs ~8 queries, deserializes every task, loads terminal history (up to 30 entries of 100 KB), builds a `Redactor` (another query plus a full `std::env` scan), string-replaces over the whole JSON and sends it even when nothing changed. Cost grows with tasks × history × tabs and competes with the engine for the single SQLite connection (P2).

Confidence: high. Fix: have `Store` publish a change counter (`tokio::sync::watch`/`broadcast`) on writes; SSE waits on it and sends only on change; move heavy parts (terminal output, extension details) to on-demand endpoints.

### P2 — High — SQLite pool limited to one connection

`crates/wave-core/src/store.rs:25`

`max_connections(1)` serializes every read and write. WAL mode is enabled, so readers could run in parallel with the writer. SSE polling, file/terminal checks and engine event inserts all queue behind each other.

Confidence: high. Fix: a read pool (several connections, `read_only(true)`) plus a single-connection write pool.

### P3 — Medium — Missing index on `events.task_id`, and full event scans in the engine

`crates/wave-core/src/migrations/001_base.sql`, `store.rs` (`events`, `delete_task`), `engine.rs:140` (`has_baseline`)

`events` has no index on `task_id`, and it receives one row per agent chunk. `has_baseline` loads and parses every event of the task (including all chunks) only to look for one `evidence` row.

Confidence: high. Fix: migration `005` with `CREATE INDEX idx_events_task ON events(task_id, seq)`; a targeted query (`kind = 'evidence'` plus `json_extract`) for the baseline.

### P4 — Medium — Agent updates are dropped silently when the writer lags

`crates/wave-acp/src/lib.rs:173`, `crates/wave-core/src/engine.rs:321`

Updates go through a bounded channel (64) with `try_send`, whose error is discarded. Each chunk is a separate `INSERT` on the single connection (P2), so under load the channel fills and history is lost without any signal. This defeats the goal of the earlier persistence fix.

Confidence: high on the code path, medium on frequency. Fix: coalesce chunks (flush by size or interval), use `send().await` for backpressure, and record a counter if anything must still be dropped.

### P5 — Medium — `Redactor` rebuilt on every API request

`crates/wave-daemon/src/web/mod.rs:276`

`guard` loads config, queries agents and scans the environment for every `/api/*` request, though the redactor is only used for error responses. Several handlers then build it again.

Confidence: high. Fix: build lazily only on error, or cache it in `App` and invalidate on config/agent changes.

### P6 — Low/Medium — Blocking I/O on Tokio worker threads

`workspace.rs:116` (`fingerprint` hashes the whole repository with `std::fs`), `extensions/secrets.rs` (`/usr/bin/security` via `std::process`), `extensions/cache.rs:196`, `web/files.rs` (`std::fs::read_to_string`/`write`).

Confidence: high. Fix: `tokio::task::spawn_blocking` for hashing, Keychain and archive work; `tokio::fs` for handler I/O.

### P7 — Low — Full task list to answer "is anything running?"

`web/files.rs:123`, `web/terminal.rs:43`, `engine.rs:267`

`store.list()` deserializes every task to test `state.active()`. Fix: `SELECT EXISTS(... json_extract(payload,'$.state') IN (...))`, or a real `state` column with an index.

### P8 — Low — Polling loops instead of notifications

`web/mod.rs:342` (`wait_shutdown`, 100 ms), `engine.rs:444` (`wait_cancel`, file polling every 100 ms), `web/catalog.rs:216` (scheduler, 1 s).

Fix: `CancellationToken` (tokio-util) / `Notify` inside the process; keep the cancel file only for cross-process cancellation.

## Code Quality and Structure

### Q1 — Medium — Scheduler swallows errors and one bad schedule blocks all others

`crates/wave-daemon/src/web/catalog.rs:222`, `:233`

`let _ = tick(&app).await;` discards errors. Inside `tick`, `?` on deserialization or `store.get(&schedule.task_id)` aborts the whole loop, so a corrupt schedule or a deleted template task silently stops every schedule after it, retrying every second.

Confidence: high. Fix: handle errors per schedule, store them in that schedule's `last_error`, and log the tick failure.

### Q2 — Medium — Duplicated JSON-RPC dispatch in the daemon

`crates/wave-daemon/src/lib.rs:79` (`serve_stdio`) and `:163` (`connection`)

The same methods are implemented twice with different rules: the socket path checks capacity and `State::Planned` before `run`; stdio does not. Fix: one typed `dispatch(Request) -> Result<Value>` (serde enum for methods) used by both transports.

### Q3 — Low/Medium — Stringly-typed domain values

`mode: Option<String>` (`"branch"`/`"worktree"`), `transport` (`"acp"`/`"openai"`), and `documents` rows (agents, schedules, terminal) stored and passed as `serde_json::Value`. Validation is spread across call sites (`workspace.rs:80`, `engine.rs:117`, `catalog.rs`). Fix: serde enums and typed structs per document kind, validated at the boundary (`rust-coding-guidelines`: newtypes/enums for domain semantics).

### Q4 — Low — Every API error is HTTP 400

`crates/wave-daemon/src/web/mod.rs:54`

Database failures, missing tasks and lock conflicts all return 400, which hides server faults from the UI and from logs. Fix: map `wave_core::Error` variants to 404/409/500. Backend messages also mix Portuguese and English.

### Q5 — Low — Silenced results elsewhere

`extensions/lifecycle.rs` (11× `let _ = cache.prune(...)` with `unwrap_or_default()` on the referenced roots, which could prune with an empty keep-set if that query fails), `web/tasks.rs:182,191`, `lib.rs:62`. Fix: log or propagate; `unwrap_or_default()` before a destructive prune should become an early return. Consider `clippy::let_underscore_must_use` to keep new cases visible.

### Q6 — Low — Readability and tooling

- Very long single-line statements (`daemon/lib.rs:170-180`, `store.rs:203`, 36 lines over 300 characters in `web/src/*.tsx`) make state paths hard to review, as noted in the previous report.
- Large modules still worth a responsibility review: `web/src/marketplace.tsx` (743), `extensions/oauth.rs` (561), `extensions/registry.rs` (489).
- CI has no dependency audit. Add `cargo deny` (advisories, licenses, duplicate crates) and a Bun audit step; consider Dependabot.

## Recommended order

1. S1 (API token) — largest exposure, self-contained change in `guard` plus UI bootstrap.
2. S4 and Q1 — small, high-confidence fixes.
3. P3 + P4 — index and chunk coalescing (data loss plus performance).
4. P2 + P1 — read pool, then change-driven SSE.
5. S2 + S3 — shared hardened HTTP client and bounded download/extraction.
6. S5, P5–P8, Q2–Q6.

## Fixes After Authorization

Each finding was checked against the current code before it was changed. Every regression test below was written to fail on the previous behavior. Several were confirmed by temporarily reverting the fix: the ACP backpressure test received only `["0;","6;"]` on the old `try_send`, and the prune-safety test failed with `unwrap_or_default()` restored.

### S1 — Fixed
- Files: `crates/wave-core/src/security.rs` (new; `random_token` from `/dev/urandom`, `constant_time_eq`, shared `base64url_encode`), `crates/wave-daemon/src/web/mod.rs`, `crates/wave-cli/src/main.rs`, `README.md`.
- Each `wave ui` launch generates a 256-bit token. It is printed as `/?auth=<token>` and written to `.waveos/web.token` with mode `0600`; the file is removed on shutdown. With `--open`, a `0600` launcher file `.waveos/web-open.html` is opened instead, so the token never appears in another process's argv.
- The first visit to `/?auth=` is answered with a 303 to `/` and sets `waveos_session_<port>` with `HttpOnly; SameSite=Lax; Path=/`. Every other route, including static assets, requires that cookie, compared in constant time. API requests without it get a 401 JSON body; other routes get a 401 HTML page. The Host allowlist, the Origin check and the `x-waveos-client` check on mutations are unchanged.
- Why SameSite=Lax rather than Strict: the OAuth callback arrives as a cross-site top-level GET and needs the cookie. Cross-site mutations remain blocked by the Origin and header checks.
- Tests: `requests_without_a_valid_session_are_rejected`, `bootstrap_url_sets_an_http_only_session_cookie_and_leaves_the_url`, the security unit tests, and all existing web tests (now sent with the cookie).

### S2 — Fixed
- Files: `crates/wave-core/src/net.rs` (new), `provider.rs`, `extensions/oauth.rs`, `extensions/cache.rs`, `extensions/mcp_probe.rs`, `marketplace/source.rs`.
- One `http_client(timeout, Redirects)` replaces the separate clients.
  - Provider calls refuse redirects.
  - Catalog and artifact downloads validate every hop: HTTPS only, plain HTTP only from a local origin to a local target, no userinfo, no private, loopback, link-local, CGNAT or ULA targets unless the origin was already local, at most 5 hops.
  - OAuth and MCP clients additionally require every hop to stay on the same origin.
- Deliberate deviation: a hop is not passed through `validate_endpoint`, because that function rejects query strings, which signed CDN redirects need.
- Tests: `redirect_policy_accepts_https_hops_and_rejects_downgrades_and_local_targets`, `same_origin_policy_rejects_cross_origin_hops`, `client_refuses_redirects_to_disallowed_targets`.

### S3 — Fixed
- Files: `crates/wave-core/src/net.rs`, `extensions/cache.rs`, workspace and `wave-core` `Cargo.toml`.
- All HTTP bodies are read through `read_capped`/`read_limited`/`read_json`, which check Content-Length and stop a chunked stream at the limit. Limits: artifacts 32 MiB, OAuth 1 MiB, MCP 2 MB, provider 4 MB.
- The system `tar` process was replaced by in-process `flate2` + `tar` extraction, with these rules:
  - The decompressed stream is capped.
  - At most 2000 files and 32 MiB in total.
  - Only Normal path components are accepted; absolute paths, `..` and prefixes are rejected.
  - Symlinks, hardlinks and device, FIFO and other special entries are rejected.
  - Files are created with `create_new`, mode 0644 or 0755.
  - Truncated entries are detected.
- Staging always removes its directory, and a failed cleanup is reported instead of ignored.
- Tests: `extracts_regular_files_in_process_and_keeps_executable_bits`, `rejects_links_special_files_and_escaping_paths`, `rejects_decompression_bombs_by_size_and_file_count`, `bounded_reads_reject_declared_and_streamed_oversize_bodies`.

### S4 — Fixed
- Files: `crates/wave-daemon/src/lib.rs`, `crates/wave-core/src/provider.rs` (`redact` removed), `redaction.rs` (`for_models`), `context.rs`, `extensions/resolve.rs`, `engine.rs`, `web/tasks.rs`, `wave-cli/src/{main,commands}.rs`.
- The daemon's replies and persisted `execution_error` events now go through `Redactor::for_config`. CLI errors use the same configured redactor.
- Test: `stdio_daemon_redacts_custom_credentials_in_replies_and_persisted_errors`. It uses a synthetic secret, set only on the child process.

### S5 — Fixed
- Files: `crates/wave-core/src/context.rs` (shared `is_protected`), `crates/wave-daemon/src/web/files.rs`, `crates/wave-daemon/Cargo.toml` (`libc`, already in the lockfile).
- The denylist now also covers `.npmrc`, `.pypirc`, `.netrc`, `.git-credentials`, `.aws`, `.ssh`, `.gnupg`, `*.pem` and `*.key`.
- Reads check both the requested path and the canonical path relative to the workspace.
- Writes refuse any path component that is a symlink (checked with `symlink_metadata`) and open the file with `O_NOFOLLOW`.
- Agent context (`task_pack_in`) also checks the resolved target.
- Tests: `file_api_checks_resolved_targets_and_refuses_writes_through_symlinks` covers symlinks to `.env`, to `.git/hooks/pre-commit` and through a symlinked `.git` directory, plus the new denylist entries. Also `context_refuses_symlinks_that_resolve_to_protected_files`.

### P1 — Fixed
- File: `crates/wave-daemon/src/web/mod.rs` (`EventFeed`, `monitor_changes`).
- SSE no longer rebuilds the snapshot every second. It waits for a change version, debounces for 100 ms and skips snapshots identical to the last one sent.
- In-process writes call `Store::touch`. Changes from other processes are found every 2 s through `PRAGMA data_version` on a dedicated connection and a `waveos.toml` stamp (mtime and length).
- Tests: `event_stream_sends_snapshots_only_when_state_changes`, `event_stream_reports_changes_written_by_another_process`, `event_stream_finishes_when_shutdown_starts`.

### P2 — Fixed
- Files: `crates/wave-core/src/store.rs`, `profile.rs`, `extensions/registry.rs`, `marketplace/service.rs`.
- WAL mode with a reader pool of 4 read-only connections and a writer pool of 1 connection, which also runs the migrations.
- Tests: `reads_proceed_while_a_write_transaction_is_open`, `reader_connections_cannot_write`, `change_probe_sees_commits_from_other_connections`.

### P3 — Fixed
- Files: `crates/wave-core/src/migrations/005_events_task_index.sql`, `migrations.rs`, `store.rs` (`has_evidence`), `engine.rs`.
- New `idx_events_task(task_id, seq)` index. The engine's baseline check now runs one `EXISTS` query on phase and command instead of scanning every event.
- Tests: `task_event_queries_use_the_task_index` (checks EXPLAIN QUERY PLAN), `baseline_lookup_matches_only_the_exact_phase_and_command`.

### P4 — Fixed
- Files: `crates/wave-acp/src/lib.rs`, `crates/wave-core/src/engine.rs`.
- `try_send` was replaced by `send().await`, so a slow consumer applies backpressure instead of losing updates.
- Message chunks are coalesced. A batch is flushed at 4096 bytes (bounded by `output_bytes`), 250 ms after its first chunk, before any tool activity, and at the end of the stream. The existing behavior on persistence failure and its test are unchanged.
- Tests: `slow_update_consumers_apply_backpressure_instead_of_losing_updates`, `streamed_agent_chunks_are_coalesced_without_losing_text`.

### P5 — Fixed
- File: `crates/wave-daemon/src/web/mod.rs`.
- The guard builds the redactor only when an `/api` response is 4xx or 5xx. If loading the redaction policy fails, the response fails closed with a generic 500. Snapshot redaction now runs only when the snapshot has changed (see P1).
- Test: `credential_policy_is_loaded_only_for_error_responses_and_fails_closed`.

### P6 — Fixed
- `Workspace::fingerprint` hashing runs in `spawn_blocking`.
- Keychain calls to `/usr/bin/security` run in `spawn_blocking`, so `SecretStore`, `oauth::{load_token,status,disconnect}` and resolve are now async. Resolve reads all stored secrets before rendering.
- Archive verification, extraction, hashing, rename and prune run in `spawn_blocking`.
- The file API read and write handlers and `save_config` use `tokio::fs`.
- Remaining small synchronous reads (`Config::load`, `Lock::acquire`, context files) are bounded and were left as they are.
- Covered by the existing tests for extensions, OAuth, secrets and execution, plus the new archive tests.

### P7 — Fixed
- Files: `store.rs` (`any_active`, `active_ids`), `web/files.rs`, `web/terminal.rs`, `web/catalog.rs`, `engine.rs` (`recover`).
- The "is anything running?" checks are now `EXISTS` and id-only queries on `json_extract(payload,'$.state')`.
- Test: `active_task_lookup_matches_only_running_states`.

### P8 — Fixed
- Shutdown uses a `watch<bool>` channel, which replaces the 100 ms `wait_shutdown` loop.
- In-process cancellation uses `Store::request_cancel` and `Store::canceled`, built on `tokio::sync::watch`; no new dependency was needed. `wave_daemon::cancel` signals in-process and still writes the cancel file. The engine waits on both, and the file is now polled only for cancellation from another process (every 250 ms, using `tokio::fs`).
- The scheduler keeps a 1 s `interval`, because it is time-based. It now selects on the shutdown signal.
- Test: `in_process_cancellation_does_not_depend_on_the_cancel_file`. The existing `cancellation_of_running_agent_becomes_terminal` test covers the file path.

### Q1 — Fixed
- File: `crates/wave-daemon/src/web/catalog.rs`.
- Schedules are read as raw documents.
  - A schedule that cannot be parsed is disabled and given `last_error`.
  - A schedule that fails at run time records `last_error` and moves `next_run` forward.
  - Neither case blocks the other schedules.
- Tick errors are logged after redaction.
- Test: `broken_schedules_record_their_own_error_without_blocking_valid_ones`.

### Q2 — Fixed
- File: `crates/wave-daemon/src/lib.rs`.
- The Unix socket and stdio transports now share one dispatch. It uses a serde-tagged `Request` enum and an `Outcome` result, and enforces a 64 KiB request limit, capacity, the Planned-state check and redaction.
- Covered by the existing stdio and ipc tests (including the ignored one) and the new stdio redaction test.

### Q3 — Partially fixed
- Files: `domain.rs` (`WorkspaceMode`), `config.rs` (`Transport`), `workspace.rs`, `engine.rs`, `planning.rs`, `web/{files,tasks}.rs`, `wave-cli/src/commands.rs`.
- `mode` and `transport` are now lowercase serde enums, so their stored format is unchanged. Invalid values are rejected when deserialized.
- Test: `typed_mode_and_transport_keep_the_stored_format` checks that old TOML and task JSON still load and serialize identically, and that invalid values are rejected.
- Deferred: typed structs for the `documents` rows (agents, schedules, terminal). The frontend and the scheduler's corrupt-row handling both depend on the current `Value` shape, so this is a larger refactor that needs its own migration and review.

### Q4 — Fixed
- Files: `crates/wave-core/src/lib.rs` (`Error::NotFound`, `Error::Conflict`, `Error::kind()`), `store.rs`, `profile.rs`, `extensions/registry.rs`, `marketplace/service.rs`, `workspace.rs` (`Lock`), `web/{mod,tasks,terminal,files,catalog,extensions}.rs`.
- `ApiError` now carries a status:
  - Invalid → 400.
  - NotFound, `RowNotFound` and io NotFound → 404.
  - Lock contention, duplicates, invalid transitions and busy states → 409.
  - Database, JSON, config and other io errors → 500.
- Error bodies are still redacted by the guard.
- Test: `api_errors_use_status_codes_that_match_their_cause`. The lock and duplicate-profile assertions were deliberately changed from 400 to 409.

### Q5 — Fixed
- `lifecycle.rs` now calls `prune_unreferenced`, which propagates a failed `referenced_roots()` and never prunes with an empty keep-set. On error paths it is used through `discard`, which keeps the original error and appends any cleanup error.
- `Cache::prune` propagates errors.
- `web/tasks.rs` logs failures to record or export, after redaction.
- `web/extensions.rs` logs rollback deletions and propagates direct deletions.
- `keychain_delete` checks the exit status; exit 44 (item not found) counts as success.
- The MCP `initialized` notification is checked.
- `marketplace/service.rs` no longer discards the refresh result.
- The `let _` cases left are best-effort kills, a terminal flush and the `Drop` cleanup.
- Test: `failed_reference_lookup_never_prunes_installed_packages`.

### Q6 — Partially fixed
- `deny.toml` added (advisories, licenses, bans, sources). CI now runs `EmbarkStudios/cargo-deny-action@v2` and `bun audit`.
- The long SQL and `select!` lines that were touched in `store.rs` and `catalog.rs` were split.
- `bun audit` locally: no vulnerabilities (48 packages).
- `cargo deny` was not run locally: it is not installed and the work was offline. Its license list was derived from `cargo metadata`.
- Deferred, because they are responsibility refactors with no behavior change and are best reviewed separately:
  - the long JSX lines in `web/src/*.tsx`;
  - splitting `marketplace.tsx`, `oauth.rs` and `registry.rs`;
  - Dependabot.

### New dependencies
- `flate2 1.1` and `tar 0.4` (no default features). They bring in `filetime`, `miniz_oxide`, `crc32fast`, `adler2` and `simd-adler32`; `zlib-rs` appears in the lockfile but is not compiled.
- `libc 0.2` is now a direct dependency of `wave-daemon`. It was already in the lockfile.
- No crate was added for tokens or cancellation.

### Final Validation
- `cargo fmt --all --check` → pass
- `cargo clippy --offline --workspace --all-targets --all-features --locked -- -D warnings` → pass, no warnings
- `cargo test --offline --workspace --locked` → pass (114 passed, 0 failed, 1 ignored)
- `cargo test -p wave-daemon --test ipc --locked -- --ignored` → pass (1 passed)
- `cargo build --offline --workspace --release --locked` → pass
- `python3 scripts/smoke.py` → `PASS: release CLI, branch task, isolated worktree task, evidence, routing, board, budget, memory and stdio daemon`
- `bun run --cwd web typecheck` → pass
- `bun test --cwd web` → 5 pass, 0 fail
- `bun run --cwd web build` → built 2 assets. The output is identical to the committed `crates/wave-daemon/assets`, because no frontend source changed.
- `bun audit` (web) → no vulnerabilities
- `git diff --check` → clean
- Dia browser check, run on a temporary repository with `wave ui --port 4399 --open`:
  - The launcher redirected to `/` with no token left in the URL, and the UI loaded.
  - `/api/snapshot` returned 200.
  - A profile create (POST) and delete (DELETE) both returned 200.
  - The session cookie is not readable from `document.cookie`.
  - A request without credentials returned 401 with the session error.
  - An unknown task returned 404.
  - After shutdown, `web.token` and `web-open.html` were gone. The tab was closed and the temporary repository deleted.
