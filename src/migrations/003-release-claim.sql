-- SQLite requires a table rebuild to extend the event kind constraint.
CREATE TABLE task_events_v3 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id),
    kind TEXT NOT NULL
        CHECK (kind IN ('created', 'claimed', 'progress', 'agent_verification', 'approved', 'returned', 'released')),
    actor TEXT NOT NULL,
    note TEXT NOT NULL,
    data_json TEXT,
    request_id TEXT UNIQUE,
    claim_id TEXT,
    created_at TEXT NOT NULL,
    verification_criteria_json TEXT
);

INSERT INTO task_events_v3 (id, task_id, kind, actor, note, data_json, request_id, claim_id, created_at, verification_criteria_json)
SELECT id, task_id, kind, actor, note, data_json, request_id, claim_id, created_at, verification_criteria_json
FROM task_events;

-- Keep the old high-water mark even if historical event rows have been removed.
DELETE FROM sqlite_sequence WHERE name = 'task_events_v3';
INSERT INTO sqlite_sequence (name, seq)
SELECT 'task_events_v3', seq FROM sqlite_sequence WHERE name = 'task_events';

DROP TABLE task_events;
ALTER TABLE task_events_v3 RENAME TO task_events;
CREATE INDEX events_by_task ON task_events(task_id, id DESC);

CREATE TRIGGER snapshot_verification_criteria
AFTER INSERT ON task_events
WHEN NEW.kind = 'agent_verification'
BEGIN
    UPDATE task_events
    SET verification_criteria_json = (SELECT criteria_json FROM tasks WHERE id = NEW.task_id)
    WHERE id = NEW.id;
END;
