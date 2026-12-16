-- A question can span multiple observations. Only the latest snapshot can
-- point to an actionable question. Existing snapshots have no question.
CREATE TABLE watch_decisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    watch_id INTEGER NOT NULL REFERENCES watch_items(id),
    question TEXT NOT NULL CHECK(length(trim(question)) BETWEEN 1 AND 500),
    acknowledged_at TEXT
);
ALTER TABLE watch_snapshots ADD COLUMN decision_id INTEGER REFERENCES watch_decisions(id);

CREATE VIEW pending_watch_decisions AS
SELECT w.id AS watch_id, w.revision, w.title, s.id AS snapshot_id, d.id AS decision_id, d.question
FROM watch_items w
JOIN watch_snapshots s ON s.id=(SELECT id FROM watch_snapshots WHERE watch_id=w.id ORDER BY id DESC LIMIT 1)
JOIN watch_decisions d ON d.id=s.decision_id AND d.watch_id=w.id
WHERE w.archived=0 AND d.acknowledged_at IS NULL;

CREATE VIEW watch_projects AS
SELECT l.watch_id, t.project_id FROM watch_links l JOIN tasks t ON t.id=l.task_id WHERE t.project_id IS NOT NULL
UNION ALL
SELECT l.watch_id, d.project_id FROM watch_links l JOIN defects d ON d.id=l.defect_id WHERE d.project_id IS NOT NULL;
