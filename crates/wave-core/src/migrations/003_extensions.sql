CREATE TABLE extensions (
    name TEXT PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 80),
    version TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    format TEXT NOT NULL CHECK (format IN ('wave', 'agent-plugin')),
    tier TEXT NOT NULL CHECK (tier IN ('official', 'community', 'unverified')),
    origin_source TEXT NOT NULL DEFAULT '',
    origin_entry TEXT NOT NULL DEFAULT '',
    artifact_digest TEXT NOT NULL DEFAULT '',
    tree_digest TEXT NOT NULL CHECK (length(tree_digest) = 64),
    root_path TEXT NOT NULL,
    manifest_json TEXT NOT NULL CHECK (json_valid(manifest_json)),
    diagnostics_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(diagnostics_json)),
    installed_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE extension_installations (
    extension_name TEXT NOT NULL REFERENCES extensions (name) ON DELETE CASCADE,
    profile_id TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (extension_name, profile_id)
);

CREATE TABLE extension_inputs (
    extension_name TEXT NOT NULL REFERENCES extensions (name) ON DELETE CASCADE,
    profile_id TEXT NOT NULL DEFAULT '',
    input_id TEXT NOT NULL CHECK (length(input_id) BETWEEN 1 AND 80),
    secret INTEGER NOT NULL CHECK (secret IN (0, 1)),
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (extension_name, profile_id, input_id)
);

CREATE TRIGGER extension_installations_profile_exists
BEFORE INSERT ON extension_installations
WHEN NEW.profile_id <> '' AND NOT EXISTS (SELECT 1 FROM profiles WHERE id = NEW.profile_id)
BEGIN
    SELECT RAISE(ABORT, 'profile_not_found');
END;

CREATE TRIGGER extension_inputs_profile_exists
BEFORE INSERT ON extension_inputs
WHEN NEW.profile_id <> '' AND NOT EXISTS (SELECT 1 FROM profiles WHERE id = NEW.profile_id)
BEGIN
    SELECT RAISE(ABORT, 'profile_not_found');
END;

CREATE TRIGGER profiles_extension_cleanup
AFTER DELETE ON profiles
BEGIN
    DELETE FROM extension_inputs WHERE profile_id = OLD.id;
    DELETE FROM extension_installations WHERE profile_id = OLD.id;
END;

CREATE TRIGGER extensions_orphan_cleanup
AFTER DELETE ON extension_installations
WHEN NOT EXISTS (
    SELECT 1 FROM extension_installations WHERE extension_name = OLD.extension_name
)
BEGIN
    DELETE FROM extensions WHERE name = OLD.extension_name;
END;
