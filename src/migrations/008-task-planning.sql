-- Extend the status and event constraints while retaining the existing task and event IDs.
ALTER TABLE task_events RENAME TO task_events_v7;
ALTER TABLE tasks RENAME TO tasks_v7;

CREATE TABLE tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    criteria_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ready'
        CHECK (status IN ('planned', 'ready', 'in_progress', 'in_review', 'done')),
    agent TEXT,
    claim_id TEXT,
    latest_verification_id INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    branch TEXT,
    pr_url TEXT,
    codex_url TEXT,
    edit_revision INTEGER NOT NULL DEFAULT 0,
    archived_at TEXT CHECK (archived_at IS NULL OR status = 'done'),
    source_url TEXT,
    codex_launch_id TEXT,
    project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
    priority INTEGER NOT NULL DEFAULT 1 CHECK (priority IN (0, 1, 2)),
    CHECK ((agent IS NULL) = (claim_id IS NULL)),
    CHECK (status NOT IN ('planned', 'ready') OR agent IS NULL),
    CHECK (status != 'ready' OR json_array_length(criteria_json) BETWEEN 1 AND 20),
    CHECK (status != 'in_review' OR agent IS NOT NULL),
    CHECK (status NOT IN ('in_review', 'done') OR agent IS NULL OR latest_verification_id IS NOT NULL)
);

INSERT INTO tasks (id, title, description, criteria_json, status, agent, claim_id,
    latest_verification_id, created_at, updated_at, branch, pr_url, codex_url, edit_revision,
    archived_at, source_url, codex_launch_id, project_id)
SELECT id, title, description, criteria_json, status, agent, claim_id,
    latest_verification_id, created_at, updated_at, branch, pr_url, codex_url, edit_revision,
    archived_at, source_url, codex_launch_id, project_id
FROM tasks_v7;

CREATE TABLE task_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id),
    kind TEXT NOT NULL CHECK (kind IN (
        'created', 'claimed', 'progress', 'agent_verification', 'approved', 'returned', 'released',
        'planned', 'marked_ready', 'manual_started', 'manual_completed'
    )),
    actor TEXT NOT NULL,
    note TEXT NOT NULL,
    data_json TEXT,
    request_id TEXT UNIQUE,
    claim_id TEXT,
    created_at TEXT NOT NULL,
    verification_criteria_json TEXT
);

INSERT INTO task_events (id, task_id, kind, actor, note, data_json, request_id, claim_id, created_at, verification_criteria_json)
SELECT id, task_id, kind, actor, note, data_json, request_id, claim_id, created_at, verification_criteria_json
FROM task_events_v7;

DELETE FROM sqlite_sequence WHERE name IN ('tasks', 'task_events');
INSERT INTO sqlite_sequence (name, seq)
SELECT 'tasks', seq FROM sqlite_sequence WHERE name = 'tasks_v7'
UNION ALL
SELECT 'task_events', seq FROM sqlite_sequence WHERE name = 'task_events_v7';

DROP TABLE task_events_v7;
DROP TABLE tasks_v7;

CREATE INDEX active_tasks_by_status ON tasks(status, id DESC) WHERE archived_at IS NULL;
CREATE INDEX ready_tasks_by_priority ON tasks(priority DESC, id DESC)
WHERE status = 'ready' AND archived_at IS NULL;
CREATE INDEX archived_tasks_by_date ON tasks(archived_at DESC, id DESC) WHERE archived_at IS NOT NULL;
CREATE INDEX tasks_by_project ON tasks(project_id);
CREATE INDEX events_by_task ON task_events(task_id, id DESC);

CREATE TRIGGER snapshot_verification_criteria
AFTER INSERT ON task_events
WHEN NEW.kind = 'agent_verification'
BEGIN
    UPDATE task_events
    SET verification_criteria_json = (SELECT criteria_json FROM tasks WHERE id = NEW.task_id)
    WHERE id = NEW.id;
END;
