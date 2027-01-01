-- What is told by a client that names a run by a strand: an id that is in all it tells of the run,
-- where no one thing it tells says both which session the run is of and which run of it. A program
-- that does not know these tables sees the calls as those of the conversation they name.
--
-- One thing that is told of a strand: the session all of it is of, or the one the run has alone.
CREATE TABLE strand (
    said BLOB NOT NULL,
    strand TEXT NOT NULL,
    root TEXT,
    own TEXT,
    PRIMARY KEY (strand, said)
) STRICT, WITHOUT ROWID;
CREATE INDEX strand_root ON strand (root);
CREATE INDEX strand_own ON strand (own);

-- The strand and the go of it that a call was made on. Both columns are empty when what told of the
-- call named none.
CREATE TABLE made_on (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    strand TEXT,
    turn TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

-- The strand and the go of it that a tool call was asked for on, where it is not said by which call.
CREATE TABLE asked_on (
    said BLOB NOT NULL,
    tool_call TEXT NOT NULL,
    strand TEXT NOT NULL,
    turn TEXT NOT NULL,
    client TEXT,
    PRIMARY KEY (strand, tool_call, said)
) STRICT, WITHOUT ROWID;
CREATE INDEX asked_on_of ON asked_on (tool_call);

-- Another id a client knows a tool call of `asked_on` by. One row of `asked_did` still tells one
-- thing, and this is the fourth one it can tell.
ALTER TABLE asked_did ADD COLUMN known_as TEXT;
