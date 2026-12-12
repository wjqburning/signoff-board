-- Older rounds only recorded criteria. The current brief may have changed since then.
ALTER TABLE task_events ADD COLUMN verification_brief_json TEXT;
DROP TRIGGER snapshot_verification_criteria;
CREATE TRIGGER snapshot_verification
AFTER INSERT ON task_events
WHEN NEW.kind = 'agent_verification' AND NEW.verification_criteria_json IS NULL
BEGIN
    UPDATE task_events
    SET (verification_criteria_json, verification_brief_json) =
        (SELECT criteria_json, json_object('title', title, 'description', description)
         FROM tasks WHERE id = NEW.task_id)
    WHERE id = NEW.id;
END;

CREATE TABLE edit_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
    defect_id INTEGER REFERENCES defects(id) ON DELETE CASCADE,
    -- Only requirement changes made during an active assignment need acknowledgement.
    claim_event_id INTEGER REFERENCES task_events(id) ON DELETE CASCADE,
    actor TEXT NOT NULL,
    created_at TEXT NOT NULL,
    changes_json TEXT NOT NULL CHECK(json_array_length(changes_json) > 0),
    CHECK ((task_id IS NULL) <> (defect_id IS NULL)),
    CHECK (claim_event_id IS NULL OR task_id IS NOT NULL)
);
CREATE INDEX task_edits ON edit_history(task_id, id DESC) WHERE task_id IS NOT NULL;
CREATE INDEX defect_edits ON edit_history(defect_id, id DESC) WHERE defect_id IS NOT NULL;
CREATE INDEX claim_edits ON edit_history(claim_event_id, id DESC) WHERE claim_event_id IS NOT NULL;
