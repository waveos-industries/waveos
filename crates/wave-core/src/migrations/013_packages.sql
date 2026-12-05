CREATE TABLE package_resources (
    profile_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('agent', 'loop')),
    resource_id TEXT NOT NULL,
    extension_name TEXT NOT NULL,
    digest TEXT NOT NULL CHECK (length(digest) = 64),
    PRIMARY KEY (profile_id, kind, resource_id)
);

CREATE TABLE loop_retired (
    id TEXT PRIMARY KEY,
    extension_name TEXT NOT NULL
);

CREATE TRIGGER package_resources_profile_cleanup
AFTER DELETE ON profiles
BEGIN
    DELETE FROM package_resources WHERE profile_id = OLD.id;
END;
