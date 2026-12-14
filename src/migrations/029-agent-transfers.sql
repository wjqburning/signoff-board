-- Existing handoffs were open to any claimant. Only a newly confirmed transfer
-- reserves the next claim for the recipient of its new launch token.
ALTER TABLE pending_agent_launches ADD COLUMN is_transfer INTEGER NOT NULL DEFAULT 0
    CHECK (is_transfer IN (0, 1));

-- A session belongs to a specific attempt. Keep its link with the human's
-- handoff note when the task is redirected to another session.
ALTER TABLE task_comments ADD COLUMN previous_session_url TEXT
    CHECK (previous_session_url IS NULL OR (agent IS NULL AND length(previous_session_url) BETWEEN 1 AND 2000));
