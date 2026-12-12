ALTER TABLE tasks ADD COLUMN planned_date TEXT
    CHECK (planned_date IS NULL OR (
        length(planned_date) = 10
        AND planned_date BETWEEN '0001-01-01' AND '9999-12-31'
        AND date(planned_date) IS planned_date
    ));

CREATE INDEX tasks_open_by_plan ON tasks(planned_date, priority DESC, id DESC)
WHERE archived_at IS NULL AND status <> 'done' AND planned_date IS NOT NULL;
