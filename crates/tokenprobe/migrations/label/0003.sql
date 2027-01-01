-- What a label rests on: when it was given, or by what the id it was given with is known. How sure
-- it is follows from it. The strength is still written beside it, which is all an older program
-- writes and reads.
ALTER TABLE label ADD COLUMN warrant TEXT;
