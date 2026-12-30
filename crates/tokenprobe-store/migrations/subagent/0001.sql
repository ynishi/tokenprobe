-- One table for each kind of fact, one row for each fact, in the order of the subagents. `said` is
-- the digest of the columns that have a value: SQLite holds two rows with a NULL for different, so
-- the columns alone would not keep a fact from being held twice.
CREATE TABLE subagent (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    PRIMARY KEY (session, agent, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE started_by (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    PRIMARY KEY (session, agent, said)
) STRICT, WITHOUT ROWID;

-- No parent stands for the session itself.
CREATE TABLE is_under (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    parent TEXT,
    PRIMARY KEY (session, agent, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE began_in (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    prompt TEXT NOT NULL,
    PRIMARY KEY (session, agent, said)
) STRICT, WITHOUT ROWID;

-- From the ledger of JSON lines: the prompt a session made such a tool call in. That of the one
-- that started a subagent is the prompt it began in.
CREATE TABLE old_used (
    session TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    prompt TEXT NOT NULL,
    PRIMARY KEY (session, tool_call, prompt)
) STRICT, WITHOUT ROWID;
