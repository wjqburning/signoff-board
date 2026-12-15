-- Independent of the target's lifetime. No task contents or request payloads.
CREATE TABLE mcp_audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    operation TEXT NOT NULL,
    created_at TEXT NOT NULL,
    client TEXT NOT NULL,
    agent TEXT,
    tool TEXT NOT NULL,
    task_id INTEGER,
    resource TEXT NOT NULL,
    resource_id INTEGER,
    outcome TEXT NOT NULL CHECK (outcome IN ('created','updated','deleted','failed')),
    fields TEXT NOT NULL DEFAULT ''
);
CREATE INDEX mcp_audit_by_task ON mcp_audit(task_id, id DESC);
