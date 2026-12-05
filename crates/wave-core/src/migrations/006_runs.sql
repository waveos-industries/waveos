CREATE TABLE runs (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 80),
    task_id TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    profile_id TEXT NOT NULL,
    request_id TEXT NOT NULL CHECK (length(request_id) BETWEEN 1 AND 80),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'finished')),
    config_snapshot TEXT CHECK (config_snapshot IS NULL OR json_valid(config_snapshot)),
    workspace TEXT,
    started_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    finished_at TEXT,
    outcome TEXT CHECK (outcome IN ('done', 'failed', 'canceled', 'uncertain')),
    UNIQUE (task_id, request_id),
    CHECK ((status = 'finished') = (finished_at IS NOT NULL)),
    CHECK ((status = 'finished') = (outcome IS NOT NULL))
);

CREATE UNIQUE INDEX idx_runs_single_active ON runs (task_id) WHERE status = 'active';

CREATE TRIGGER runs_finished_immutable
BEFORE UPDATE ON runs
WHEN OLD.status = 'finished'
BEGIN
    SELECT RAISE(ABORT, 'run_finished');
END;
