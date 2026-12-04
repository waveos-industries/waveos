CREATE TABLE profiles (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 80),
    name TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(trim(name)) BETWEEN 1 AND 80),
    active INTEGER NOT NULL DEFAULT 0 CHECK (active IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE UNIQUE INDEX idx_profiles_single_active ON profiles (active) WHERE active = 1;

INSERT INTO profiles (id, name, active) VALUES ('default', 'Default', 1);
