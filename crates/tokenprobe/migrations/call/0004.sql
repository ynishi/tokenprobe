-- How far the session records were read, by the ids they are named for: all that a record told as it
-- stood so is in this file. The last three are only compared. `beside` is of a subagent when what says
-- how it was started was written, and of the session itself how many subagents of workflows it has.
-- No path is kept.
CREATE TABLE followed (
    session TEXT NOT NULL,
    agent TEXT NOT NULL,              -- empty: the session itself
    size INTEGER NOT NULL,
    modified_unix_nanos INTEGER NOT NULL,
    beside INTEGER NOT NULL,
    PRIMARY KEY (session, agent)
) STRICT, WITHOUT ROWID;
-- Since when records are followed. One row. What did not change since is left to `import`.
CREATE TABLE followed_since (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    at_unix_nanos INTEGER NOT NULL
) STRICT;
