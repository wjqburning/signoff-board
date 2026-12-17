-- Separate streams can share a timestamp. Capture the comment boundary in the
-- same statement as the verification. Older snapshots have no known boundary.
DROP TRIGGER snapshot_verification;
CREATE TRIGGER snapshot_verification
AFTER INSERT ON task_events
WHEN NEW.kind = 'agent_verification' AND NEW.verification_criteria_json IS NULL
BEGIN
    UPDATE task_events
    SET (verification_criteria_json, verification_brief_json) =
        (SELECT criteria_json, json_object(
             'title', title, 'description', description,
             'last_comment_id', coalesce((SELECT max(id) FROM task_comments WHERE task_id = NEW.task_id), 0))
         FROM tasks WHERE id = NEW.task_id)
    WHERE id = NEW.id;
END;
