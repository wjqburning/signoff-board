ALTER TABLE projects ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0 CHECK(favorite IN (0,1));
ALTER TABLE projects ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1));
ALTER TABLE tasks ADD COLUMN board_position INTEGER;
CREATE TRIGGER reset_board_position AFTER UPDATE OF status ON tasks
WHEN NEW.status <> OLD.status AND NEW.board_position IS NOT NULL
BEGIN
    UPDATE tasks SET board_position = NULL WHERE id = NEW.id;
END;

CREATE TABLE recurrences (
    task_id INTEGER PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    cadence TEXT NOT NULL CHECK(cadence IN ('daily','weekly','monthly')),
    next_on TEXT NOT NULL CHECK(date(next_on,'+0 days') IS next_on),
    anchor_day INTEGER NOT NULL CHECK(anchor_day BETWEEN 1 AND 31)
);
CREATE INDEX recurrences_due ON recurrences(next_on);

CREATE TABLE subtask_proposals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    agent TEXT NOT NULL,
    request_id TEXT NOT NULL UNIQUE,
    plan_json TEXT NOT NULL CHECK(json_array_length(plan_json) BETWEEN 1 AND 30),
    decision TEXT CHECK(decision IN ('accepted','rejected'))
);
CREATE UNIQUE INDEX one_pending_plan ON subtask_proposals(parent_id) WHERE decision IS NULL;

CREATE TABLE task_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    description TEXT NOT NULL,
    criteria_json TEXT NOT NULL CHECK(json_type(criteria_json)='array')
);
