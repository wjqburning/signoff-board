-- Only explicitly reported environments belong to a verification. The original
-- verification payload remains unchanged for request replay.
ALTER TABLE task_events ADD COLUMN delivery_environments_json TEXT
    CHECK (delivery_environments_json IS NULL OR (
        kind = 'agent_verification' AND json_valid(delivery_environments_json)
        AND json_type(delivery_environments_json) = 'array'
    ));
