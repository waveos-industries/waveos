ALTER TABLE sessions ADD COLUMN parent_session_id TEXT REFERENCES sessions (id) ON DELETE SET NULL;
ALTER TABLE sessions ADD COLUMN lineage_kind TEXT
    CHECK (lineage_kind IS NULL OR lineage_kind IN ('fork'));
