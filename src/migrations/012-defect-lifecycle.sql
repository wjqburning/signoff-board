-- Older reports have no severity assessment. Keep them ungraded.
ALTER TABLE defects ADD COLUMN severity INTEGER CHECK (severity IN (1, 2, 3, 4));
ALTER TABLE defects ADD COLUMN resolution TEXT CHECK (
    (resolution IN ('ignored', 'false_positive', 'deferred', 'duplicate') AND task_id IS NULL)
    OR (resolution = 'closed' AND task_id IS NOT NULL)
);
ALTER TABLE defects ADD COLUMN duplicate_of INTEGER REFERENCES defects(id)
    CHECK ((resolution IS 'duplicate') = (duplicate_of IS NOT NULL) AND duplicate_of IS NOT id);
CREATE INDEX defects_by_original ON defects(duplicate_of) WHERE duplicate_of IS NOT NULL;
CREATE INDEX defects_by_project ON defects(project_id, id DESC);

-- Derive repair progress from the task, including tasks completed before this migration.
CREATE VIEW defect_overview AS
SELECT d.*,
       CASE WHEN d.resolution IS NOT NULL THEN d.resolution
            WHEN d.task_id IS NULL THEN 'needs_review'
            WHEN t.status = 'done' THEN 'awaiting_verification'
            ELSE 'converted' END AS status
FROM defects d LEFT JOIN tasks t ON t.id = d.task_id;
