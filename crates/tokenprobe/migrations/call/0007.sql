-- The goes of a run by the steps of a strand, and where models were called. A program that does not
-- know these tables sees the calls without their places.
--
-- The go a step of a strand is of.
CREATE TABLE strand_step (
    said BLOB NOT NULL,
    strand TEXT NOT NULL,
    step INTEGER NOT NULL,
    turn TEXT NOT NULL,
    PRIMARY KEY (strand, step, said)
) STRICT, WITHOUT ROWID;

-- Where a run stood before a model was called in it: its conversation `own`, and the number of the
-- step to come. The columns of the place are those of `seen`. It is a table of its own because an
-- older program refuses a look of `seen` that it does not know.
CREATE TABLE called_at (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    own TEXT NOT NULL,
    step INTEGER NOT NULL,
    head TEXT,
    branch TEXT,
    tree TEXT,
    worktree TEXT,
    repo TEXT,
    PRIMARY KEY (session, said)
) STRICT, WITHOUT ROWID;
