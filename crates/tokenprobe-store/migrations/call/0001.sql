-- One table for each kind of fact, one row for each fact, in the order of the calls. `said` is the
-- digest of the columns that have a value: SQLite holds two rows with a NULL for different, so the
-- columns alone would not keep a fact from being held twice. No agent stands for the session itself.
CREATE TABLE statement (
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
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;
CREATE INDEX statement_in ON statement (session, prompt, agent, call);

CREATE TABLE answer (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    answers TEXT NOT NULL,
    prompt TEXT,
    other TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE site (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    branch TEXT,
    worktree TEXT,
    repo TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE skill (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    skill TEXT NOT NULL,
    loaded_by TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE notice (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    session TEXT NOT NULL,
    prompt TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

-- That the call asked for it; the tool, when a record names it.
CREATE TABLE tool_use (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    tool TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE made (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    hash TEXT NOT NULL,
    how TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE worked_on (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    worktree TEXT,
    repo TEXT,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

CREATE TABLE sent (
    said BLOB NOT NULL,
    call TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    agent TEXT NOT NULL,
    PRIMARY KEY (call, said)
) STRICT, WITHOUT ROWID;

-- A commit of a tool call that was told without the call that asked for it. That call can be held, too.
CREATE TABLE unasked (
    said BLOB NOT NULL,
    tool_call TEXT NOT NULL,
    hash TEXT NOT NULL,
    how TEXT,
    PRIMARY KEY (tool_call, said)
) STRICT, WITHOUT ROWID;

-- The inputs that could not be read, each once.
CREATE TABLE unread (
    digest TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    path TEXT NOT NULL,
    why TEXT NOT NULL,
    at_unix_nanos INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- From the ledger of JSON lines: messages that tool calls sent and notices that began prompts, which
-- wait for the call they belong to. They lead from one call to another, and tell nothing without it.
CREATE TABLE old_waiting (
    said BLOB PRIMARY KEY,
    kind TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    agent TEXT,
    session TEXT,
    prompt TEXT
) STRICT, WITHOUT ROWID;
