-- Extend the two CHECK constraints without renaming tables referenced by child rows.
DROP VIEW unfinished_task_dependencies;
DROP VIEW defect_overview;

CREATE TABLE tasks_v20 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    criteria_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ready'
        CHECK (status IN ('planned', 'ready', 'in_progress', 'in_review', 'done', 'canceled')),
    agent TEXT,
    claim_id TEXT,
    latest_verification_id INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    branch TEXT,
    pr_url TEXT,
    session_url TEXT,
    edit_revision INTEGER NOT NULL DEFAULT 0,
    archived_at TEXT CHECK (archived_at IS NULL OR status IN ('done', 'canceled')),
    source_url TEXT,
    session_launch_id TEXT,
    project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
    priority INTEGER NOT NULL DEFAULT 1 CHECK (priority IN (0, 1, 2)),
    due_date TEXT
    CHECK (due_date IS NULL OR (
        length(due_date) = 10
        AND due_date BETWEEN '0001-01-01' AND '9999-12-31'
        AND date(due_date) IS due_date
    )),
    planned_date TEXT
    CHECK (planned_date IS NULL OR (
        length(planned_date) = 10
        AND planned_date BETWEEN '0001-01-01' AND '9999-12-31'
        AND date(planned_date) IS planned_date
    )),
    board_position INTEGER,
    -- Retain provenance when a canceled repair returns its defect to triage.
    -- Snapshot restore inserts tasks before defects in the same transaction.
    canceled_defect_id INTEGER REFERENCES defects(id) ON DELETE SET NULL DEFERRABLE INITIALLY DEFERRED,
    CHECK (status <> 'canceled' OR archived_at IS NOT NULL),
    CHECK (status = 'canceled' OR canceled_defect_id IS NULL),
    CHECK ((agent IS NULL) = (claim_id IS NULL)),
    CHECK (status NOT IN ('planned', 'ready', 'canceled') OR agent IS NULL),
    CHECK (status != 'ready' OR json_array_length(criteria_json) BETWEEN 1 AND 20),
    CHECK (status != 'in_review' OR agent IS NOT NULL),
    CHECK (status NOT IN ('in_review', 'done') OR agent IS NULL OR latest_verification_id IS NOT NULL)
);

CREATE TABLE task_events_v20 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id),
    kind TEXT NOT NULL CHECK (kind IN (
        'created', 'claimed', 'progress', 'agent_verification', 'approved', 'returned', 'released',
        'planned', 'marked_ready', 'manual_started', 'manual_completed', 'canceled', 'reopened'
    )),
    actor TEXT NOT NULL,
    note TEXT NOT NULL CHECK (kind <> 'canceled' OR length(trim(note)) > 0),
    data_json TEXT,
    request_id TEXT UNIQUE,
    claim_id TEXT,
    created_at TEXT NOT NULL,
    verification_criteria_json TEXT,
    verification_brief_json TEXT
);

INSERT INTO tasks_v20 SELECT *, NULL FROM tasks;
INSERT INTO task_events_v20 SELECT * FROM task_events;

-- Preserve high-water marks even if the last task and its events were deleted.
DELETE FROM sqlite_sequence WHERE name IN ('tasks_v20', 'task_events_v20');
INSERT INTO sqlite_sequence(name, seq)
SELECT name || '_v20', seq FROM sqlite_sequence WHERE name IN ('tasks', 'task_events');

DROP TABLE task_events;
DROP TABLE tasks;
ALTER TABLE tasks_v20 RENAME TO tasks;
ALTER TABLE task_events_v20 RENAME TO task_events;

CREATE INDEX active_tasks_by_status ON tasks(status, id DESC) WHERE archived_at IS NULL;

CREATE INDEX ready_tasks_by_priority ON tasks(priority DESC, id DESC)
WHERE status = 'ready' AND archived_at IS NULL;

CREATE INDEX archived_tasks_by_date ON tasks(archived_at DESC, id DESC) WHERE archived_at IS NOT NULL;

CREATE INDEX tasks_by_project ON tasks(project_id);

CREATE INDEX events_by_task ON task_events(task_id, id DESC);

CREATE VIEW unfinished_task_dependencies AS
SELECT d.task_id, blocker.id, blocker.title, blocker.status
FROM task_dependencies AS d JOIN tasks AS blocker ON blocker.id = d.blocker_id
WHERE blocker.status <> 'done';

CREATE TRIGGER prevent_start_with_unfinished_prerequisites
BEFORE UPDATE OF status ON tasks
WHEN OLD.status IN ('planned', 'ready') AND NEW.status = 'in_progress'
  AND EXISTS (SELECT 1 FROM unfinished_task_dependencies WHERE task_id = OLD.id)
BEGIN
    SELECT RAISE(ABORT, 'Finish the prerequisite tasks before starting this task.');
END;

CREATE INDEX tasks_open_by_deadline ON tasks(due_date, -priority, -id)
WHERE archived_at IS NULL AND status <> 'done' AND due_date IS NOT NULL;

CREATE VIEW defect_overview AS
SELECT d.*,
       CASE WHEN d.resolution IS NOT NULL THEN d.resolution
            WHEN d.task_id IS NULL THEN 'needs_review'
            WHEN t.status = 'done' THEN 'awaiting_verification'
            ELSE 'converted' END AS status
FROM defects d LEFT JOIN tasks t ON t.id = d.task_id;

CREATE INDEX tasks_open_by_plan ON tasks(planned_date, priority DESC, id DESC)
WHERE archived_at IS NULL AND status <> 'done' AND planned_date IS NOT NULL;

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

CREATE TRIGGER reset_board_position AFTER UPDATE OF status ON tasks
WHEN NEW.status <> OLD.status AND NEW.board_position IS NOT NULL
BEGIN
    UPDATE tasks SET board_position = NULL WHERE id = NEW.id;
END;
