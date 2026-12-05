CREATE TABLE agent_definitions (
    profile_id TEXT NOT NULL,
    id TEXT NOT NULL CHECK (length(id) BETWEEN 1 AND 80),
    revision INTEGER NOT NULL CHECK (revision > 0),
    schema_version INTEGER NOT NULL,
    payload TEXT NOT NULL CHECK (json_valid(payload)),
    digest TEXT NOT NULL CHECK (length(digest) = 64),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    archived_at TEXT,
    PRIMARY KEY (profile_id, id, revision)
);

CREATE TABLE agent_active (
    profile_id TEXT NOT NULL,
    id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    PRIMARY KEY (profile_id, id),
    FOREIGN KEY (profile_id, id, revision) REFERENCES agent_definitions (profile_id, id, revision)
);

CREATE TRIGGER agent_definitions_immutable
BEFORE UPDATE OF profile_id, id, revision, schema_version, payload, digest ON agent_definitions
BEGIN
    SELECT RAISE(ABORT, 'agent_revision_immutable');
END;

CREATE TRIGGER profiles_agent_cleanup
AFTER DELETE ON profiles
BEGIN
    DELETE FROM agent_active WHERE profile_id = OLD.id;
END;
