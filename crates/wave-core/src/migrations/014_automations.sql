CREATE TABLE automation_firings (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 70),
    definition_id TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('schedule', 'event')),
    delivery_key TEXT NOT NULL DEFAULT '',
    scheduled_at INTEGER NOT NULL,
    missed INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL CHECK (status IN ('pending', 'dispatched', 'failed')),
    target_kind TEXT NOT NULL CHECK (target_kind IN ('task', 'loop')),
    template_id TEXT NOT NULL,
    target_id TEXT,
    reserved INTEGER NOT NULL CHECK (reserved >= 0),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 3),
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    started_at INTEGER,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE (definition_id, source, scheduled_at, delivery_key)
);

CREATE INDEX idx_automation_firings_pending
    ON automation_firings (next_attempt_at) WHERE status = 'pending';

CREATE TABLE event_deliveries (
    source_id TEXT NOT NULL,
    delivery_id TEXT NOT NULL CHECK (length(delivery_id) BETWEEN 1 AND 128),
    digest TEXT NOT NULL CHECK (length(digest) = 64),
    received_at INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('accepted', 'rejected')),
    firing_id TEXT,
    reason TEXT,
    PRIMARY KEY (source_id, delivery_id)
);
