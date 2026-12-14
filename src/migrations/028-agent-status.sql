-- A launch token is allocated before contacting the client. Only a successful
-- handoff gets a waiting marker. Never infer one from an old token or chat URL.
CREATE TABLE pending_agent_launches (
    task_id INTEGER PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    agent TEXT NOT NULL CHECK(length(trim(agent)) > 0),
    created_at TEXT NOT NULL
);

CREATE TRIGGER end_pending_launch AFTER UPDATE OF status, session_launch_id ON tasks
WHEN NEW.status <> 'ready' OR NEW.session_launch_id IS NOT OLD.session_launch_id
BEGIN
    DELETE FROM pending_agent_launches WHERE task_id = NEW.id;
END;

-- The latest event supersedes all previous signals. Task edits and comments
-- are not progress. An unanswered question remains visible even when quiet.
CREATE VIEW current_agent_activity AS
WITH latest AS (
    SELECT t.id AS task_id, t.status, e.id AS event_id,
           CASE WHEN h.task_id IS NOT NULL THEN 'handoff' ELSE e.kind END AS kind,
           coalesce(h.created_at, e.created_at) AS created_at,
           coalesce(h.agent, t.agent, (SELECT actor FROM task_events
               WHERE task_id=t.id AND kind='claimed' ORDER BY id DESC LIMIT 1)) AS agent,
           CASE WHEN h.task_id IS NULL THEN e.note ELSE '' END AS note,
           CASE WHEN e.kind='progress' THEN json_extract(e.data_json,'$') END AS progress_state,
           CASE WHEN e.kind='agent_verification' THEN e.data_json END AS verification_json,
           CASE WHEN e.kind='agent_verification' AND t.status='in_progress' THEN
               (SELECT json_extract(c.value,'$.evidence') FROM json_each(e.data_json,'$.checks') c
                WHERE json_extract(c.value,'$.outcome')='blocked' LIMIT 1) END AS blocker
    FROM tasks t
    JOIN task_events e ON e.id=(SELECT max(id) FROM task_events WHERE task_id=t.id)
    LEFT JOIN pending_agent_launches h ON h.task_id=t.id
    WHERE t.archived_at IS NULL AND (
        t.status='in_review' OR (t.status='in_progress' AND t.agent IS NOT NULL)
        OR (t.status='ready' AND (h.task_id IS NOT NULL OR e.kind IN ('returned','released'))))
), signals AS (
    SELECT task_id, event_id, agent, kind, created_at, coalesce(blocker,note) AS note, verification_json,
           CASE WHEN kind='handoff' THEN 'waiting_start'
                WHEN status='ready' THEN 'interrupted'
                WHEN status='in_review' THEN 'in_review'
                WHEN blocker IS NOT NULL THEN 'blocked'
                ELSE coalesce(progress_state,'running') END AS signal,
           (unixepoch(created_at) + 3600) * 1000 AS quiet_at
    FROM latest
)
SELECT task_id, event_id, agent, kind, created_at, note, verification_json,
       CASE WHEN signal='running' AND quiet_at <= unixepoch('now')*1000 THEN 'unknown' ELSE signal END AS state,
       CASE WHEN signal='running' THEN quiet_at END AS quiet_at,
       CASE signal WHEN 'in_review' THEN 'review' WHEN 'interrupted' THEN 'interrupted' ELSE 'agent' END AS section,
       CASE WHEN signal IN ('waiting_input','blocked','failed','interrupted') THEN signal
            WHEN signal='in_review' THEN 'review' END AS decision_kind
FROM signals;
