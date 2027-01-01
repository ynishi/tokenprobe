-- What is read of a subagent out of a form no one promises. It is held apart from `started_by`, which
-- an older program takes for what a record says.
--
-- The tool call that seems to have started a subagent.
CREATE TABLE seems_started_by (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    PRIMARY KEY (session, agent, said)
) STRICT, WITHOUT ROWID;

-- A tool call that sent the subagent a message.
CREATE TABLE sent_to (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    agent TEXT NOT NULL,
    tool_call TEXT NOT NULL,
    PRIMARY KEY (session, agent, said)
) STRICT, WITHOUT ROWID;
