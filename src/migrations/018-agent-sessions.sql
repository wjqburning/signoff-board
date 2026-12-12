ALTER TABLE tasks RENAME COLUMN codex_url TO session_url;
ALTER TABLE tasks RENAME COLUMN codex_launch_id TO session_launch_id;

-- Only change field identifiers. The before/after values are user content.
UPDATE edit_history
SET changes_json = (
    SELECT json_group_array(json(
        CASE WHEN value ->> '$.field' = 'codex_url'
             THEN json_set(value, '$.field', 'session_url') ELSE value END
    ) ORDER BY key)
    FROM json_each(edit_history.changes_json)
)
WHERE task_id IS NOT NULL AND EXISTS (
    SELECT 1 FROM json_each(edit_history.changes_json) WHERE value ->> '$.field' = 'codex_url'
);
