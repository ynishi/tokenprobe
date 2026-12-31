-- What was looked at of a place while the work went on, each look once. `look` is `asked`, with the
-- tool call and at most one of `agent` and `prompt`, or `ended`, with one of the two. Of the branch
-- `head` says that there is none, and `branch` names it; with neither it could not be told. `tree`
-- and `worktree` say the same of the worktree. No path is kept.
CREATE TABLE seen (
    said BLOB NOT NULL,
    session TEXT NOT NULL,
    tool_call TEXT,
    agent TEXT,
    prompt TEXT,
    look TEXT NOT NULL,
    head TEXT,
    branch TEXT,
    tree TEXT,
    worktree TEXT,
    repo TEXT,
    PRIMARY KEY (session, said)
) STRICT, WITHOUT ROWID;
