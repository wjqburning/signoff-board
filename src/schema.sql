CREATE TABLE tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    criteria_json TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ready'
        CHECK (status IN ('ready', 'in_progress', 'in_review', 'done')),
    agent TEXT,
    claim_id TEXT,
    latest_verification_id INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK ((status = 'ready' AND agent IS NULL AND claim_id IS NULL)
        OR (status != 'ready' AND agent IS NOT NULL AND claim_id IS NOT NULL)),
    CHECK (status NOT IN ('in_review', 'done') OR latest_verification_id IS NOT NULL)
);

CREATE INDEX tasks_by_status ON tasks(status, id DESC);

CREATE TABLE task_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id),
    kind TEXT NOT NULL
        CHECK (kind IN ('created', 'claimed', 'progress', 'agent_verification', 'approved', 'returned')),
    actor TEXT NOT NULL,
    note TEXT NOT NULL,
    data_json TEXT,
    request_id TEXT UNIQUE,
    claim_id TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX events_by_task ON task_events(task_id, id DESC);
