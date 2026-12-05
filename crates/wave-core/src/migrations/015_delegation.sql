CREATE TABLE run_relations (
    child_task_id TEXT PRIMARY KEY,
    parent_task_id TEXT NOT NULL,
    parent_run_id TEXT NOT NULL,
    child_run_id TEXT UNIQUE,
    request_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('delegation')),
    ordinal INTEGER NOT NULL,
    digest TEXT NOT NULL CHECK (length(digest) = 64),
    held_cost INTEGER NOT NULL CHECK (held_cost >= 0),
    held_tokens INTEGER NOT NULL CHECK (held_tokens > 0),
    actual_cost INTEGER,
    actual_tokens INTEGER,
    completed_at TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE (parent_run_id, request_id),
    UNIQUE (parent_task_id, ordinal),
    CHECK (child_task_id <> parent_task_id)
);

CREATE INDEX idx_run_relations_parent ON run_relations (parent_task_id);

CREATE TABLE child_notifications (
    child_task_id TEXT PRIMARY KEY,
    parent_task_id TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('done', 'canceled')),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE delegation_fences (
    parent_task_id TEXT PRIMARY KEY,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE handoffs (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 70),
    source_session_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    target_agent_id TEXT NOT NULL,
    target_agent_revision INTEGER NOT NULL,
    context TEXT NOT NULL,
    context_digest TEXT NOT NULL UNIQUE CHECK (length(context_digest) = 64),
    status TEXT NOT NULL CHECK (status IN ('prepared', 'confirmed', 'delivered')),
    target_session_id TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
