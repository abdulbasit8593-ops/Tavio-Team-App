-- A video the editor removed: hidden from every list on this computer. The team server marks it removed too and keeps
-- the record (managers still see it). Nothing is deleted here either: the row stays, with this flag set.
ALTER TABLE generations ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;
