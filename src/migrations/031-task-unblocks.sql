-- A current signal, not a task event: dependency changes must not overwrite
-- the latest Agent signal. No unblock time can be inferred for existing tasks.
CREATE TABLE task_unblocks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL UNIQUE REFERENCES tasks(id) ON DELETE CASCADE,
    blocker_id INTEGER NOT NULL,
    reason TEXT NOT NULL CHECK (reason IN ('completed', 'removed')),
    cleared_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX dependencies_by_blocker ON task_dependencies(blocker_id, task_id);

CREATE TRIGGER unblock_on_completion AFTER UPDATE OF status ON tasks
WHEN OLD.status <> 'done' AND NEW.status = 'done'
BEGIN
    INSERT INTO task_unblocks(task_id, blocker_id, reason)
    SELECT d.task_id, NEW.id, 'completed'
    FROM task_dependencies d JOIN tasks t ON t.id = d.task_id
    WHERE d.blocker_id = NEW.id AND t.status IN ('planned', 'ready')
      AND NOT EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = d.task_id);
END;

CREATE TRIGGER unblock_on_removal AFTER DELETE ON task_dependencies
WHEN EXISTS (SELECT 1 FROM tasks WHERE id = OLD.blocker_id AND status <> 'done')
  AND EXISTS (SELECT 1 FROM tasks WHERE id = OLD.task_id AND status IN ('planned', 'ready'))
  AND NOT EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = OLD.task_id)
BEGIN
    INSERT INTO task_unblocks(task_id, blocker_id, reason) VALUES (OLD.task_id, OLD.blocker_id, 'removed');
END;

CREATE TRIGGER clear_unblock_on_dependency AFTER INSERT ON task_dependencies
WHEN EXISTS (SELECT 1 FROM tasks WHERE id = NEW.blocker_id AND status <> 'done')
BEGIN
    DELETE FROM task_unblocks WHERE task_id = NEW.task_id;
END;

CREATE TRIGGER clear_unblock_on_reopen AFTER UPDATE OF status ON tasks
WHEN OLD.status = 'done' AND NEW.status <> 'done'
BEGIN
    DELETE FROM task_unblocks WHERE task_id IN (
        SELECT task_id FROM task_dependencies WHERE blocker_id = NEW.id
    );
END;

CREATE TRIGGER clear_unblock_on_exit AFTER UPDATE OF status ON tasks
WHEN NEW.status NOT IN ('planned', 'ready')
BEGIN
    DELETE FROM task_unblocks WHERE task_id = NEW.id;
END;
