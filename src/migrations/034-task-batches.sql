-- Keep request and result IDs after deletion so a retry cannot recreate tasks.
CREATE TABLE task_batch_proposals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id TEXT NOT NULL UNIQUE,
    agent TEXT NOT NULL,
    project_id INTEGER,
    plan_json TEXT NOT NULL CHECK (json_type(plan_json) = 'array' AND json_array_length(plan_json) BETWEEN 1 AND 30),
    decision TEXT CHECK (decision IN ('accepted','rejected')),
    task_ids TEXT,
    CHECK (CASE WHEN decision = 'accepted'
        THEN json_type(task_ids) IS 'array' AND json_array_length(task_ids) = json_array_length(plan_json)
        ELSE task_ids IS NULL END)
);
CREATE INDEX pending_task_batches ON task_batch_proposals(project_id) WHERE decision IS NULL;
CREATE TRIGGER reject_deleted_project_batches AFTER DELETE ON projects
BEGIN
    UPDATE task_batch_proposals SET decision='rejected'
    WHERE project_id=OLD.id AND decision IS NULL;
END;
