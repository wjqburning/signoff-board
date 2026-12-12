CREATE TABLE task_parents (
    child_id INTEGER PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    parent_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    CHECK (child_id <> parent_id)
);

CREATE INDEX task_children_by_parent ON task_parents(parent_id, child_id);

CREATE TABLE task_dependencies (
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    blocker_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    PRIMARY KEY (task_id, blocker_id),
    CHECK (task_id <> blocker_id)
);

CREATE VIEW unfinished_task_dependencies AS
SELECT d.task_id, blocker.id, blocker.title, blocker.status
FROM task_dependencies AS d JOIN tasks AS blocker ON blocker.id = d.blocker_id
WHERE blocker.status <> 'done';

-- An already running desktop or MCP process may still use the previous Rust code.
CREATE TRIGGER prevent_start_with_unfinished_prerequisites
BEFORE UPDATE OF status ON tasks
WHEN OLD.status IN ('planned', 'ready') AND NEW.status = 'in_progress'
  AND EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = OLD.id)
BEGIN
    SELECT RAISE(ABORT, 'Finish the prerequisite tasks before starting this task.');
END;
