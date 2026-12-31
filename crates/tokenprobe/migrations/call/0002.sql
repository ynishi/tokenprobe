-- The inputs of `unread` that were read since, by a program that could. Nothing takes one out again.
CREATE TABLE read_since (
    digest TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;
