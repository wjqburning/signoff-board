CREATE TABLE task_tags (
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    name TEXT NOT NULL COLLATE NOCASE
        CHECK (length(name) BETWEEN 1 AND 32 AND name = trim(name)
               AND instr(name, ',') = 0 AND instr(name, '，') = 0),
    PRIMARY KEY (task_id, name)
) WITHOUT ROWID;

CREATE INDEX task_tags_by_name ON task_tags(name, task_id);
