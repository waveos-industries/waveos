# WaveOS agent platform: contracts and diagnosis

All interfaces read the project database `.waveos/state.db`. Back it up before upgrading: an older binary rejects a migrated database.

## Read contracts

| Need | CLI | HTTP | Daemon IPC |
| --- | --- | --- | --- |
| Current state and event cursor | `wave overview` | `GET /api/overview` | `{"method":"overview"}` |
| Event history | `wave events --after N --limit N` | `GET /api/domain-events?after=N&limit=N` | `{"method":"domain_events","after":N,"limit":N}` |
| Live events | | `GET /api/domain-events/stream` (`Last-Event-ID` or `?after=N`) | |

HTTP routes need the local session cookie. Pages hold at most 500 events. Examples that both the Rust and TypeScript tests validate are in `fixtures/agent-platform.json`. Errors are `{"error": string}`.

An event envelope has `event_id`, `sequence`, `timestamp` (UTC), `schema_version`, `profile_id` (empty for project-wide entities), `entity {kind, id}`, `kind` and `payload`. Payloads carry identifiers and states, not conversation text.

Consumers must:

- read the overview first and follow events after its `cursor`;
- ignore an `event_id` already seen;
- reload the overview on `resync_required` or an unknown `schema_version`.

The database keeps the last 10,000 events. Runs, evidence and turns are not affected by that limit. Sequence numbers describe local commit order only.

## Status fields

`phase` is `pending`, `active`, `waiting` or `finished`. `waiting_on` is `approval`, `review` or `connection`. `health` (`healthy`, `quiet`, `lease_expired`) applies to active runs and never means progress or success. `outcome` is set only for finished work. Connection status is the last recorded value; `wave connection inspect ID` checks it live.

## Diagnosis

### Expired lease

A run shows `health: lease_expired`. Inspect it with `wave task runs TASK_ID`, then `wave recover RUN_ID`. If the answer is `held`, a process still owns the task lock: find and stop it before recovering again. Check the workspace for processes or partial edits left behind.

### Uncertain execution

A run or turn ends `uncertain` when WaveOS cannot know whether an external effect happened. Read `wave task events TASK_ID` and `wave session turns SESSION_ID`, inspect the workspace and any remote system, then `wave approve TASK_ID` and run again. Nothing is replayed automatically.

### Exhausted Loop

`wave loop show RUN_ID` lists steps, decisions, balance and the stop reason. A finished Loop is immutable. Fix the cause, publish a new definition revision if limits must change, and start with a new request ID.

### Disconnected app

`wave connection inspect ID` reports `disconnected`, `expired`, `degraded` or `unsupported`. Complete the extension's sign-in from the web Connections view, or set the environment variable the extension names, then inspect again. `wave connection tools ID` lists what is exposed.

### Failed automation firing

`wave automation history ID` shows scheduled time, attempts, skipped times, target and error, plus rejected deliveries. A firing fails after three refused launches and returns its reservation. Failures after launch are on the target task (`wave task events`) or Loop (`wave loop show`).

### Delegated work blocking a parent

`wave delegate join RUN_ID` lists children. Finish or cancel them, then commit and merge each finished child branch `waveos/CHILD_ID` into the parent checkout.

### Recurring agent

`wave instance reports ID` lists checks with outcome, items and cost. A failed check does not advance the source cursor. `wave instance proposals ID` lists work awaiting a decision.

## Not included

There is no published SDK, remote authentication, telemetry export or monitoring service.
