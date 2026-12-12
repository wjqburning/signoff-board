ALTER TABLE tasks ADD COLUMN due_date TEXT
    CHECK (due_date IS NULL OR (
        length(due_date) = 10
        AND due_date BETWEEN '0001-01-01' AND '9999-12-31'
        AND date(due_date) IS due_date
    ));

CREATE INDEX tasks_open_by_deadline ON tasks(due_date, -priority, -id)
WHERE archived_at IS NULL AND status <> 'done' AND due_date IS NOT NULL;
