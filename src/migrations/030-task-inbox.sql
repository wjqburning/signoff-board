-- Inbox membership is explicit. Existing unassigned Planning tasks stay on the board.
CREATE TABLE task_inbox (
    task_id INTEGER PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE
);

CREATE TRIGGER validate_inbox_entry BEFORE INSERT ON task_inbox
WHEN NOT EXISTS (
    SELECT 1 FROM tasks WHERE id = NEW.task_id AND status = 'planned'
      AND archived_at IS NULL AND project_id IS NULL AND planned_date IS NULL AND due_date IS NULL
)
BEGIN
    SELECT RAISE(ABORT, 'Only unassigned, unscheduled Planning tasks can enter the inbox.');
END;

-- Cover edits, batch scheduling, approved plans and manual transitions in the same transaction.
CREATE TRIGGER file_inbox_task AFTER UPDATE OF status, project_id, planned_date, due_date, archived_at ON tasks
WHEN NEW.status <> 'planned' OR NEW.project_id IS NOT NULL OR NEW.planned_date IS NOT NULL
  OR NEW.due_date IS NOT NULL OR NEW.archived_at IS NOT NULL
BEGIN
    DELETE FROM task_inbox WHERE task_id = NEW.id;
END;
