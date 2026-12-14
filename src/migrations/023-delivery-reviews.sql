-- Keep the original verification payload intact for exact request retries.
-- Only late MR/PR URLs are added here, keyed by the snapshotted Git link ID.
ALTER TABLE task_events ADD COLUMN delivery_reviews_json TEXT
    CHECK (delivery_reviews_json IS NULL OR (
        kind = 'agent_verification' AND json_valid(delivery_reviews_json)
        AND json_type(delivery_reviews_json) = 'object'
    ));
