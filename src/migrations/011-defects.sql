CREATE TABLE defects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    description TEXT NOT NULL,
    project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
    task_id INTEGER UNIQUE REFERENCES tasks(id) ON DELETE RESTRICT,
    reporting_agent TEXT,
    request_id TEXT UNIQUE,
    request_hash BLOB,
    edit_revision INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    CHECK (
        (reporting_agent IS NULL AND request_id IS NULL AND request_hash IS NULL)
        OR (reporting_agent IS NOT NULL AND request_id IS NOT NULL AND request_hash IS NOT NULL)
    )
);

CREATE INDEX defects_by_conversion ON defects((task_id IS NOT NULL), id DESC);
