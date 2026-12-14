-- Discussion is independent of claim/progress events and task revisions.
CREATE TABLE task_comments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    agent TEXT CHECK (agent IS NULL OR length(agent) BETWEEN 1 AND 120),
    body TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 8000),
    created_at TEXT NOT NULL,
    request_id TEXT NOT NULL UNIQUE,
    request_hash BLOB NOT NULL,
    event_id INTEGER REFERENCES task_events(id),
    edit_id INTEGER REFERENCES edit_history(id),
    reply_id INTEGER REFERENCES task_comments(id),
    CHECK ((event_id IS NOT NULL) + (edit_id IS NOT NULL) + (reply_id IS NOT NULL) <= 1),
    CHECK (reply_id IS NULL OR reply_id < id)
);
CREATE INDEX comments_by_task ON task_comments(task_id, id DESC);
CREATE INDEX comments_by_event ON task_comments(event_id) WHERE event_id IS NOT NULL;
CREATE INDEX comments_by_edit ON task_comments(edit_id) WHERE edit_id IS NOT NULL;
CREATE INDEX comments_by_reply ON task_comments(reply_id) WHERE reply_id IS NOT NULL;

-- Keep the existing attachment ids and blobs in place. A comment file is
-- owned by its task for deletion, but excluded from editable task files.
ALTER TABLE attachments ADD COLUMN comment_id INTEGER REFERENCES task_comments(id) ON DELETE CASCADE
    CHECK (comment_id IS NULL OR task_id IS NOT NULL);
DROP INDEX attachments_by_task;
CREATE INDEX attachments_by_task ON attachments(task_id, comment_id);
CREATE INDEX attachments_by_comment ON attachments(comment_id) WHERE comment_id IS NOT NULL;
