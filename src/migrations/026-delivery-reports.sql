-- Append reports separately so verification fingerprints and delivery state stay intact.
ALTER TABLE task_events ADD COLUMN delivery_reports_json TEXT
    CHECK (delivery_reports_json IS NULL OR (
        kind = 'agent_verification' AND json_valid(delivery_reports_json)
        AND json_type(delivery_reports_json) = 'array'
    ));
CREATE INDEX reported_rounds ON task_events(task_id, id)
    WHERE delivery_reports_json IS NOT NULL;
