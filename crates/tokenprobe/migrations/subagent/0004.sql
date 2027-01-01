-- By what the id of the tool call is known, of one that is kept apart from `started_by`. An older
-- program writes nothing, and what it kept here was taken out of a text.
ALTER TABLE seems_started_by ADD COLUMN known_by TEXT;
