CREATE TABLE budget_accounts (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 80),
    cost_limit INTEGER NOT NULL CHECK (cost_limit >= 0),
    token_limit INTEGER NOT NULL CHECK (token_limit >= 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE budget_reservations (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES budget_accounts (id),
    holder TEXT NOT NULL,
    cost INTEGER NOT NULL CHECK (cost >= 0),
    tokens INTEGER NOT NULL CHECK (tokens >= 0),
    actual_cost INTEGER,
    actual_tokens INTEGER,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'settled')),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE UNIQUE INDEX idx_budget_one_open_reservation
    ON budget_reservations (account_id, holder) WHERE status = 'open';

CREATE TABLE task_budgets (
    task_id TEXT PRIMARY KEY REFERENCES tasks (id) ON DELETE CASCADE,
    account_id TEXT NOT NULL REFERENCES budget_accounts (id)
);

CREATE TABLE loop_definitions (
    id TEXT NOT NULL CHECK (length(id) BETWEEN 1 AND 80),
    revision INTEGER NOT NULL CHECK (revision > 0),
    payload TEXT NOT NULL CHECK (json_valid(payload)),
    digest TEXT NOT NULL CHECK (length(digest) = 64),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (id, revision)
);

CREATE TRIGGER loop_definitions_immutable
BEFORE UPDATE ON loop_definitions
BEGIN
    SELECT RAISE(ABORT, 'loop_revision_immutable');
END;

CREATE TABLE loop_runs (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 80),
    definition_id TEXT NOT NULL,
    request_id TEXT NOT NULL CHECK (length(request_id) BETWEEN 1 AND 80),
    definition_snapshot TEXT NOT NULL CHECK (json_valid(definition_snapshot)),
    status TEXT NOT NULL CHECK (status IN ('running', 'waiting', 'finished')),
    phase TEXT NOT NULL CHECK (phase IN ('baseline', 'implement', 'review')),
    outcome TEXT CHECK (outcome IN
        ('done', 'no_op', 'blocked', 'failed', 'exhausted', 'stalled', 'canceled')),
    iteration INTEGER NOT NULL DEFAULT 0,
    attempt INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    revision INTEGER NOT NULL DEFAULT 1,
    budget_account_id TEXT NOT NULL REFERENCES budget_accounts (id),
    task_id TEXT,
    findings TEXT NOT NULL DEFAULT '',
    reason TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    finished_at TEXT,
    UNIQUE (definition_id, request_id),
    CHECK ((status = 'finished') = (outcome IS NOT NULL))
);

CREATE TRIGGER loop_runs_finished_immutable
BEFORE UPDATE ON loop_runs
WHEN OLD.status = 'finished'
BEGIN
    SELECT RAISE(ABORT, 'loop_run_finished');
END;

CREATE TABLE loop_steps (
    id TEXT PRIMARY KEY,
    loop_run_id TEXT NOT NULL REFERENCES loop_runs (id) ON DELETE CASCADE,
    iteration INTEGER NOT NULL,
    attempt INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('implement', 'verify', 'review')),
    status TEXT NOT NULL CHECK (status IN ('running', 'completed', 'failed', 'uncertain')),
    task_id TEXT,
    child_run_id TEXT,
    fingerprint TEXT,
    findings_digest TEXT,
    detail TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE (loop_run_id, iteration, attempt, kind)
);

CREATE TABLE loop_decisions (
    loop_run_id TEXT NOT NULL REFERENCES loop_runs (id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    action TEXT NOT NULL,
    actor TEXT NOT NULL,
    findings TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (loop_run_id, revision)
);
