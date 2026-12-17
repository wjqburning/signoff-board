SELECT d.id, d.title
FROM defects d JOIN edit_history h ON h.defect_id = d.id, json_each(h.changes_json) c
WHERE (:project IS NULL OR d.project_id = :project)
  AND (:before IS NULL OR d.id < :before)
  AND h.created_at >= :start AND h.created_at < :end AND unixepoch(h.created_at) <= :now
  AND json_extract(c.value, '$.field') = 'status' AND json_extract(c.value, '$.after') = 'closed'
GROUP BY d.id ORDER BY d.id DESC
