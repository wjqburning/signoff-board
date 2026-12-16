-- Keep GitHub's shared issue/PR number space separate from Codeup MRs.
CREATE TABLE watch_items_new (
    provider TEXT NOT NULL CHECK (provider IN ('github','codeup')),
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    repository TEXT NOT NULL COLLATE NOCASE CHECK (
        repository GLOB '?*/?*' AND (provider='codeup' OR repository NOT GLOB '*/*/*')
        AND repository NOT GLOB '*[^a-zA-Z0-9._/-]*'
    ),
    number INTEGER NOT NULL CHECK (typeof(number) = 'integer' AND number BETWEEN 1 AND 9007199254740991),
    is_pr INTEGER NOT NULL CHECK (is_pr IN (0, 1)),
    title TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 300),
    stage TEXT NOT NULL CHECK (stage IN ('watching','planned','working','waiting','review','action','done')),
    relation TEXT NOT NULL CHECK (relation IN ('following','author','participant','dependency')),
    priority INTEGER NOT NULL CHECK (priority IN (0, 1, 2)),
    reason TEXT NOT NULL CHECK (length(reason) <= 4000),
    favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    revision TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    CHECK (provider='github' OR is_pr=1),
    UNIQUE(provider, repository, number)
);
INSERT INTO watch_items_new SELECT 'github', * FROM watch_items;
DROP TABLE watch_items;
ALTER TABLE watch_items_new RENAME TO watch_items;
CREATE INDEX watch_list_order ON watch_items(archived, favorite DESC, priority DESC, id DESC);

-- Previously observed fields stay intact. No review or CI result is inferred.
ALTER TABLE watch_snapshots ADD COLUMN checks TEXT NOT NULL DEFAULT '{}'
    CHECK (json_valid(checks) AND json_type(checks) = 'object');
