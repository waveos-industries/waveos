CREATE TABLE agent_instances (
    id TEXT NOT NULL,
    profile_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    definition_revision INTEGER NOT NULL,
    sources TEXT NOT NULL,
    verify TEXT NOT NULL,
    interval_secs INTEGER NOT NULL CHECK (interval_secs BETWEEN 60 AND 86400),
    per_check_micros INTEGER NOT NULL CHECK (per_check_micros > 0),
    daily_micros INTEGER NOT NULL CHECK (daily_micros >= per_check_micros),
    enabled INTEGER NOT NULL,
    next_check INTEGER NOT NULL,
    cursor TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (profile_id, id)
);

CREATE TABLE checkin_runs (
    id TEXT PRIMARY KEY,
    profile_id TEXT NOT NULL,
    instance_id TEXT NOT NULL,
    firing_id TEXT NOT NULL,
    day INTEGER NOT NULL,
    items TEXT NOT NULL,
    outcome TEXT CHECK (outcome IN ('quiet', 'reported', 'proposed', 'failed', 'approved')),
    report TEXT,
    task_id TEXT,
    run_id TEXT,
    reserved_micros INTEGER NOT NULL,
    spent_micros INTEGER,
    created_at INTEGER NOT NULL,
    UNIQUE (profile_id, instance_id, firing_id)
);

CREATE TABLE proposals (
    id TEXT PRIMARY KEY,
    profile_id TEXT NOT NULL,
    instance_id TEXT NOT NULL,
    checkin_id TEXT NOT NULL UNIQUE,
    source_digest TEXT NOT NULL CHECK (length(source_digest) = 64),
    action TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'approved', 'rejected')),
    revision INTEGER NOT NULL,
    task_id TEXT,
    created_at INTEGER NOT NULL
);

CREATE TABLE memory_notes (
    profile_id TEXT NOT NULL,
    workspace_id TEXT NOT NULL,
    id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    author TEXT NOT NULL,
    source_run_id TEXT,
    content TEXT NOT NULL,
    digest TEXT NOT NULL CHECK (length(digest) = 64),
    selected INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (profile_id, workspace_id, id, revision)
);

CREATE TRIGGER agent_instances_profile_cleanup
AFTER DELETE ON profiles
BEGIN
    DELETE FROM agent_instances WHERE profile_id = OLD.id;
    DELETE FROM checkin_runs WHERE profile_id = OLD.id;
    DELETE FROM proposals WHERE profile_id = OLD.id;
    DELETE FROM memory_notes WHERE profile_id = OLD.id;
END;
