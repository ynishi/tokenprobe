-- The go of a run in which the instruction of a go of the subagent was given. Of the session itself a
-- go is its prompt.
CREATE TABLE given_in (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    turn TEXT NOT NULL,
    in_turn TEXT NOT NULL,
    PRIMARY KEY (session, agent, said)
) STRICT, WITHOUT ROWID;
