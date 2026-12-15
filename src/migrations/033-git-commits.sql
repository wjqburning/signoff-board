-- A branch link alone is not evidence that any specific commit belongs to a task.
ALTER TABLE task_git_links ADD COLUMN commits_json TEXT CHECK (
    commits_json IS NULL OR (json_valid(commits_json)
        AND json_type(commits_json, '$.head') IS 'text'
        AND json_type(commits_json, '$.items') IS 'array'
        AND json_array_length(commits_json, '$.items') <= 100)
);
CREATE INDEX git_links_by_branch ON task_git_links(repository, branch);
