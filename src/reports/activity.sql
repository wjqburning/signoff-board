-- Keep one preceding event to carry an open interval into the period.
-- Window only the keys and timestamps, never the evidence payloads.
WITH spans AS (
    SELECT e.id, e.task_id, e.created_at >= :start AS in_period,
           max(0, min(:now, lead(unixepoch(e.created_at), 1, unixepoch(:end))
                         OVER (PARTITION BY t.id ORDER BY e.id))
                  - max(unixepoch(e.created_at), unixepoch(:start))) AS seconds
    FROM tasks t CROSS JOIN task_events e
    WHERE (:project IS NULL OR t.project_id = :project)
      AND (:before IS NULL OR t.id < :before)
      AND e.task_id = t.id AND e.created_at < :end AND unixepoch(e.created_at) <= :now
      AND e.id >= coalesce((SELECT prior.id FROM task_events prior
                           WHERE prior.task_id = t.id AND prior.created_at < :start
                           ORDER BY prior.id DESC LIMIT 1), 0)
)
SELECT t.id, t.title, t.source_url, t.pr_url, e.kind, s.in_period, s.seconds,
       CASE WHEN s.in_period THEN e.note END AS note,
       CASE WHEN e.kind IN ('progress','agent_verification') THEN e.data_json END AS payload,
       e.delivery_reviews_json, e.id AS event_id,
       v.actor AS submitted_by, previous.kind = 'approved' AS retest,
       CASE WHEN c.created_at <= v.created_at
            THEN unixepoch(v.created_at) - unixepoch(c.created_at) END AS delivery_seconds,
       -- The first later edit contains the deadline in effect at completion.
       CASE WHEN s.in_period AND e.kind IN ('approved','manual_completed') THEN
          date(coalesce((SELECT json_extract(c.value, '$.before')
                         FROM edit_history h, json_each(h.changes_json) c
                         WHERE h.task_id = t.id AND h.created_at > e.created_at
                           AND json_extract(c.value, '$.field') = 'due_date'
                         ORDER BY h.id LIMIT 1), t.due_date)) < date(e.created_at, 'localtime')
       END AS late
FROM spans s JOIN tasks t ON t.id = s.task_id JOIN task_events e ON e.id = s.id
-- Resolve only human decisions, including submissions before the reporting window.
-- A failed defect retest follows an approval, not a new submission.
-- Cursor pages need review notes but no per-agent attribution or delivery timing.
LEFT JOIN task_events previous ON previous.id = CASE WHEN :before IS NULL AND e.kind IN ('approved','returned') THEN
    (SELECT max(id) FROM task_events WHERE task_id = e.task_id AND id < e.id) END
LEFT JOIN task_events v ON v.id = CASE
    WHEN e.kind = 'returned' AND previous.kind = 'approved' THEN
        (SELECT max(id) FROM task_events WHERE task_id = e.task_id AND id < previous.id)
    ELSE previous.id END AND v.kind = 'agent_verification'
LEFT JOIN task_events c ON c.request_id = CASE WHEN e.kind = 'approved' THEN v.claim_id END
    AND c.task_id = v.task_id AND c.kind = 'claimed' AND c.id < v.id
WHERE s.in_period OR (s.seconds > 0 AND e.kind IN ('claimed','manual_started','progress','agent_verification'))
ORDER BY t.id DESC, e.id
