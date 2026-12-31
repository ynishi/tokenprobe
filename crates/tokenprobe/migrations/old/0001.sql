-- How far the ledger of JSON lines was read into this file.
CREATE TABLE old_ledger (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    bytes INTEGER NOT NULL,
    -- Where the line ends, when that place is in the middle of one.
    ends INTEGER,
    lines INTEGER NOT NULL,
    -- The digest of the bytes just before that place: a ledger that has others there is another.
    before BLOB NOT NULL,
    -- Entries of a kind that is not known.
    unknown INTEGER NOT NULL
) STRICT;

-- What of it was passed over, by line.
CREATE TABLE old_damaged (
    line INTEGER NOT NULL,
    why TEXT NOT NULL,
    PRIMARY KEY (line, why)
) STRICT, WITHOUT ROWID;

-- The entries that were taken in, and how often each was there. A ledger that is read again from
-- its start then takes no place of what was written here since.
CREATE TABLE old_entry (
    said BLOB PRIMARY KEY,
    times INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
