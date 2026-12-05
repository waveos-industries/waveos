CREATE TABLE sessions (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 80),
    run_id TEXT NOT NULL UNIQUE REFERENCES runs (id) ON DELETE CASCADE,
    provider_session_id TEXT,
    resume_mode TEXT NOT NULL DEFAULT 'none' CHECK (resume_mode IN ('none', 'native')),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE turns (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 80),
    session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    status TEXT NOT NULL DEFAULT 'active'
        CHECK (status IN ('active', 'completed', 'failed', 'canceled', 'uncertain')),
    input TEXT NOT NULL,
    provider_session_id TEXT,
    started_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    finished_at TEXT,
    UNIQUE (session_id, ordinal)
);

CREATE UNIQUE INDEX idx_turns_single_active ON turns (session_id) WHERE status = 'active';

CREATE TRIGGER turns_finished_immutable
BEFORE UPDATE ON turns
WHEN OLD.status <> 'active'
BEGIN
    SELECT RAISE(ABORT, 'turn_finished');
END;

ALTER TABLE events ADD COLUMN turn_id TEXT;
