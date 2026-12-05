ALTER TABLE events ADD COLUMN run_id TEXT;
ALTER TABLE events ADD COLUMN attempt INTEGER;
CREATE INDEX idx_events_run ON events (run_id, seq) WHERE run_id IS NOT NULL;

CREATE TABLE run_usage (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
    attempt INTEGER NOT NULL,
    cost_micros INTEGER NOT NULL CHECK (cost_micros >= 0),
    tokens INTEGER NOT NULL CHECK (tokens >= 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX idx_run_usage_run ON run_usage (run_id, id);
