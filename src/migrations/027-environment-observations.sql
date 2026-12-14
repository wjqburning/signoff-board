-- Keep successful incremental reports when a later observation or a human edit changes state.
ALTER TABLE task_events ADD COLUMN environment_observations_json TEXT
    CHECK (environment_observations_json IS NULL OR (
        kind = 'agent_verification' AND json_valid(environment_observations_json)
        AND json_type(environment_observations_json) = 'array'
    ));
