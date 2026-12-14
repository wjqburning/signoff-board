-- Each small set of terms belongs to one report. Scope comes from the live
-- defect so moving a report or removing a project needs no index rewrite.
CREATE TABLE defect_terms (
    defect_id INTEGER NOT NULL REFERENCES defects(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('title','description','path','frame')),
    term TEXT NOT NULL,
    term_count INTEGER NOT NULL CHECK(term_count BETWEEN 1 AND 32),
    PRIMARY KEY(defect_id, kind, term)
) WITHOUT ROWID;
CREATE INDEX defects_by_term ON defect_terms(kind, term, defect_id);
