-- Only a content change starts a new observation. An unchanged check advances
-- the last check on the latest row without rewriting its original attribution.
CREATE TABLE watch_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    watch_id INTEGER NOT NULL REFERENCES watch_items(id),
    title TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 300),
    state TEXT CHECK (state IN ('open','draft','closed','merged','unknown')),
    summary TEXT NOT NULL CHECK (length(summary) <= 4000),
    remote_updated_at TEXT CHECK (remote_updated_at IS NULL OR (
        strftime('%Y-%m-%dT%H:%M:%SZ',remote_updated_at,'+0 seconds') IS remote_updated_at
        AND remote_updated_at <= observed_at
    )),
    observed_at TEXT NOT NULL CHECK (strftime('%Y-%m-%dT%H:%M:%SZ',observed_at,'+0 seconds') IS observed_at),
    agent TEXT NOT NULL CHECK (length(trim(agent)) BETWEEN 1 AND 120),
    checked_at TEXT NOT NULL CHECK (
        strftime('%Y-%m-%dT%H:%M:%SZ',checked_at,'+0 seconds') IS checked_at
        AND checked_at >= observed_at
    ),
    checked_by TEXT NOT NULL CHECK (length(trim(checked_by)) BETWEEN 1 AND 120)
);
CREATE INDEX watch_snapshots_history ON watch_snapshots(watch_id, id DESC);
