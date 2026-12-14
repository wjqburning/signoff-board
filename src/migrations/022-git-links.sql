-- Existing project branches and task notes do not establish a checkout or its base.
ALTER TABLE projects ADD COLUMN target_environments TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid(target_environments) AND json_type(target_environments) = 'array');

-- Keep the repository at link time, even after a project move or deletion.
CREATE TABLE task_git_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    repository TEXT NOT NULL,
    worktree TEXT NOT NULL,
    branch TEXT NOT NULL,
    base_sha TEXT NOT NULL CHECK (length(base_sha) IN (40, 64) AND base_sha NOT GLOB '*[^0-9a-f]*'),
    UNIQUE(task_id, repository, branch)
);
