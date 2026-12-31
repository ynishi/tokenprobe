CREATE TABLE state (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    -- One more with every write: a write that rests on an earlier one is refused.
    revision INTEGER NOT NULL,
    chosen BLOB
) STRICT;
INSERT INTO state (one, revision, chosen) VALUES (1, 0, NULL);

CREATE TABLE chart (
    id BLOB PRIMARY KEY,
    name TEXT NOT NULL,
    owner TEXT NOT NULL,
    copied_chart BLOB,
    copied_version BLOB
) STRICT, WITHOUT ROWID;

CREATE TABLE version (
    chart BLOB NOT NULL REFERENCES chart (id),
    number INTEGER NOT NULL,
    id BLOB NOT NULL,
    writer TEXT NOT NULL,
    at_unix_nanos INTEGER NOT NULL,
    changes TEXT NOT NULL,
    PRIMARY KEY (chart, number)
) STRICT, WITHOUT ROWID;
