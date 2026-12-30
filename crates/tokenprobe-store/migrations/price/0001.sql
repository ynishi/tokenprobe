CREATE TABLE price_table (
    line TEXT PRIMARY KEY,
    basis TEXT NOT NULL,
    writer TEXT NOT NULL,
    at_unix_nanos INTEGER NOT NULL,
    prices TEXT NOT NULL
) STRICT, WITHOUT ROWID;
