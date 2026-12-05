CREATE TABLE connections (
    profile_id TEXT NOT NULL CHECK (length(profile_id) BETWEEN 1 AND 80),
    id TEXT NOT NULL CHECK (length(id) BETWEEN 1 AND 80),
    extension_id TEXT NOT NULL REFERENCES extensions (name) ON DELETE CASCADE,
    server_name TEXT NOT NULL,
    auth_mode TEXT NOT NULL CHECK (auth_mode IN ('oauth', 'environment', 'none')),
    status TEXT NOT NULL CHECK (status IN
        ('disconnected', 'connected', 'expired', 'degraded', 'unsupported')),
    scopes TEXT NOT NULL CHECK (json_valid(scopes)),
    credential_ref TEXT,
    disabled INTEGER NOT NULL DEFAULT 0 CHECK (disabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (profile_id, id),
    UNIQUE (profile_id, extension_id, server_name)
);

CREATE TRIGGER connections_profile_cleanup
AFTER DELETE ON profiles
BEGIN
    DELETE FROM connections WHERE profile_id = OLD.id;
END;
