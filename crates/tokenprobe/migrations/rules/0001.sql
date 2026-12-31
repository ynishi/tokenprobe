-- Every version that was put in place; the last one is.
CREATE TABLE rules (
    seq INTEGER PRIMARY KEY,
    id BLOB NOT NULL UNIQUE,
    writer TEXT NOT NULL,
    at_unix_nanos INTEGER NOT NULL,
    chart BLOB NOT NULL,
    rules TEXT NOT NULL
) STRICT;
