ALTER TABLE tasks ADD COLUMN project TEXT;
ALTER TABLE tasks ADD COLUMN repository TEXT;
ALTER TABLE tasks ADD COLUMN branch TEXT;
ALTER TABLE tasks ADD COLUMN pr_url TEXT;
ALTER TABLE tasks ADD COLUMN codex_url TEXT;
ALTER TABLE tasks ADD COLUMN edit_revision INTEGER NOT NULL DEFAULT 0;

ALTER TABLE task_events ADD COLUMN verification_criteria_json TEXT;

-- Before this migration, task criteria were immutable.
UPDATE task_events
SET verification_criteria_json = (SELECT criteria_json FROM tasks WHERE id = task_events.task_id)
WHERE kind = 'agent_verification';

CREATE TRIGGER snapshot_verification_criteria
AFTER INSERT ON task_events
WHEN NEW.kind = 'agent_verification'
BEGIN
    UPDATE task_events
    SET verification_criteria_json = (SELECT criteria_json FROM tasks WHERE id = NEW.task_id)
    WHERE id = NEW.id;
END;
