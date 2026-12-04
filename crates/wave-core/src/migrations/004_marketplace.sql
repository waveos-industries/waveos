CREATE TABLE marketplace_sources (
    name TEXT PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 80),
    kind TEXT NOT NULL CHECK (kind IN ('feed', 'preset', 'custom')),
    location TEXT NOT NULL CHECK (length(location) BETWEEN 1 AND 2048),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE marketplace_catalog_entries (
    source TEXT NOT NULL REFERENCES marketplace_sources (name) ON DELETE CASCADE,
    entry_id TEXT NOT NULL CHECK (length(entry_id) BETWEEN 1 AND 80),
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    version TEXT NOT NULL DEFAULT '',
    tier TEXT NOT NULL CHECK (tier IN ('official', 'community', 'unverified')),
    category TEXT NOT NULL DEFAULT '',
    featured INTEGER NOT NULL DEFAULT 0 CHECK (featured IN (0, 1)),
    digest_sha256 TEXT NOT NULL DEFAULT '',
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    PRIMARY KEY (source, entry_id)
);

CREATE INDEX idx_marketplace_entries_order
    ON marketplace_catalog_entries (name COLLATE NOCASE, source, entry_id);

CREATE TABLE marketplace_catalog_state (
    source TEXT PRIMARY KEY REFERENCES marketplace_sources (name) ON DELETE CASCADE,
    fetched_at INTEGER NOT NULL DEFAULT 0,
    stale INTEGER NOT NULL DEFAULT 0 CHECK (stale IN (0, 1)),
    last_error TEXT NOT NULL DEFAULT '',
    error_class TEXT NOT NULL DEFAULT '',
    document_digest TEXT NOT NULL DEFAULT '',
    entries INTEGER NOT NULL DEFAULT 0 CHECK (entries >= 0),
    generation INTEGER NOT NULL DEFAULT 0 CHECK (generation >= 0)
);
