-- What is told of the calls of a client that is named. It has tables of its own, so that a program
-- that does not know them sees none of these calls, and takes them for no one else's. The columns and
-- `said` are as in the tables before.
--
-- What a record says of a call, with the client that made it and the provider that one named. The
-- first columns are those of `statement`, which has the calls told without a client.
CREATE TABLE client_statement (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    path TEXT NOT NULL,
    session TEXT NOT NULL,
    agent TEXT,
    agent_name TEXT,
    prompt TEXT,
    model TEXT,
    purpose TEXT,
    at_unix_nanos INTEGER,
    reported_cost TEXT,
    input INTEGER NOT NULL,
    output INTEGER NOT NULL,
    cache_read INTEGER NOT NULL,
    cache_write INTEGER NOT NULL,
    five_minutes INTEGER,
    one_hour INTEGER,
    client TEXT NOT NULL,
    provider TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;
CREATE INDEX client_statement_in ON client_statement (session, prompt, agent, call);

-- The go of the subagent whose instruction a call answers.
CREATE TABLE in_turn (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    turn TEXT NOT NULL,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

-- The run and the go of it that asked for a tool call, where it is not said by which call. No agent
-- stands for the session itself, and `turn` is then its prompt.
CREATE TABLE asked_in (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    client TEXT,
    agent TEXT,
    turn TEXT NOT NULL,
    PRIMARY KEY (session, tool_call, said)
) STRICT, WITHOUT ROWID;

-- One thing of a tool call of `asked_in`: the tool, or a place it worked on, or a subagent it sent a
-- message to.
CREATE TABLE asked_did (
    said BLOB NOT NULL,
    tool_call TEXT NOT NULL,
    tool TEXT,
    worktree TEXT,
    repo TEXT,
    sent_to TEXT,
    PRIMARY KEY (tool_call, said)
) STRICT, WITHOUT ROWID;

-- How far session records were read of a client that can have several for one run, by the name of the
-- file. It is no path: the name has no directory. The last two are only compared.
CREATE TABLE followed_file (
    client TEXT NOT NULL,
    name TEXT NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,              -- empty: the session itself
    size INTEGER NOT NULL,
    modified_unix_nanos INTEGER NOT NULL,
    PRIMARY KEY (client, name)
) STRICT, WITHOUT ROWID;
