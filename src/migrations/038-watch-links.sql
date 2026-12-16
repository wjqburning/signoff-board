-- Links do not change a task's original source or a defect's remediation task.
CREATE TABLE watch_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    watch_id INTEGER NOT NULL REFERENCES watch_items(id) ON DELETE CASCADE,
    task_id INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
    defect_id INTEGER REFERENCES defects(id) ON DELETE CASCADE,
    converted INTEGER NOT NULL DEFAULT 0 CHECK (converted IN (0,1)),
    CHECK ((task_id IS NULL) <> (defect_id IS NULL)),
    CHECK (converted=0 OR task_id IS NOT NULL),
    UNIQUE (watch_id, task_id),
    UNIQUE (watch_id, defect_id)
);
CREATE UNIQUE INDEX watch_conversion ON watch_links(watch_id) WHERE converted=1;
CREATE INDEX watch_links_by_watch ON watch_links(watch_id, id DESC);
CREATE INDEX watch_links_by_task ON watch_links(task_id, id DESC) WHERE task_id IS NOT NULL;
CREATE INDEX watch_links_by_defect ON watch_links(defect_id, id DESC) WHERE defect_id IS NOT NULL;
