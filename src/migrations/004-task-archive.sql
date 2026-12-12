ALTER TABLE tasks ADD COLUMN archived_at TEXT
    CHECK (archived_at IS NULL OR status = 'done');

DROP INDEX tasks_by_status;
CREATE INDEX active_tasks_by_status ON tasks(status, id DESC) WHERE archived_at IS NULL;
CREATE INDEX archived_tasks_by_date ON tasks(archived_at DESC, id DESC) WHERE archived_at IS NOT NULL;
