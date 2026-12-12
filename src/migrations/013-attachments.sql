-- Each file belongs to one record. Converted tasks also read their source defect's files.
CREATE TABLE attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
    defect_id INTEGER REFERENCES defects(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    content BLOB NOT NULL CHECK (typeof(content) = 'blob' AND length(content) <= 10485760),
    CHECK ((task_id IS NULL) <> (defect_id IS NULL))
);
CREATE INDEX attachments_by_task ON attachments(task_id);
CREATE INDEX attachments_by_defect ON attachments(defect_id);
