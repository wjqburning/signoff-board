-- Local identity for incremental readers. Never copy it from an imported board.
CREATE TABLE board_generation (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    token TEXT NOT NULL DEFAULT (lower(hex(randomblob(16))))
);
INSERT INTO board_generation(id) VALUES(1);
