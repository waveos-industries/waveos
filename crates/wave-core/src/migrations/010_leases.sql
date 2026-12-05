CREATE TABLE run_leases (
    run_id TEXT PRIMARY KEY REFERENCES runs (id) ON DELETE CASCADE,
    owner_id TEXT NOT NULL CHECK (length(owner_id) BETWEEN 1 AND 80),
    generation INTEGER NOT NULL CHECK (generation > 0),
    claim_hash TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    heartbeat_at INTEGER NOT NULL
);

CREATE TABLE run_health (
    run_id TEXT PRIMARY KEY REFERENCES runs (id) ON DELETE CASCADE,
    provider_event_at INTEGER,
    warning TEXT
);
