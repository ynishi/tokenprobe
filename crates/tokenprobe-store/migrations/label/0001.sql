CREATE TABLE label (
    seq INTEGER PRIMARY KEY,
    id BLOB NOT NULL UNIQUE,
    subject_kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    says TEXT NOT NULL,
    tag TEXT,
    chart BLOB,
    version BLOB,
    account BLOB,
    writer TEXT NOT NULL,
    at_unix_nanos INTEGER NOT NULL,
    strength TEXT NOT NULL,
    replaces BLOB
) STRICT;
CREATE INDEX label_of ON label (subject_kind, subject);
-- Those given with a tool call, by when: of the many there are, few came after a moment.
CREATE INDEX label_made_with ON label (at_unix_nanos, subject) WHERE subject_kind = 'made_with';

-- What a tool call that gave a label was made in, as the hook told it.
CREATE TABLE placed (
    tool_call TEXT NOT NULL,
    kind TEXT NOT NULL,
    made_in TEXT NOT NULL,
    PRIMARY KEY (tool_call, kind, made_in)
) STRICT, WITHOUT ROWID;
CREATE INDEX placed_in ON placed (kind, made_in);
