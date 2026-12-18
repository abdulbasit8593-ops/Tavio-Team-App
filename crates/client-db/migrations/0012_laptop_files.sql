-- Making on the laptop (docs/v2/LAPTOP.md). The team server keeps no full file any more: it says where the full
-- file of a take is, `laptop` (on its maker's laptop), `drive`, or `server` for a take from before that, whose files
-- the server still has. NULL for a take that is not finished, for one a server that does not say sent, and for one
-- made on this computer that the server has not answered yet.
ALTER TABLE generations ADD COLUMN file_where TEXT;
-- For `laptop`: the device the file is on (the random id of that app's data folder), as the server says it. The app
-- compares it with its own to know "the file is on this very laptop".
ALTER TABLE generations ADD COLUMN file_device TEXT;
-- The take waits for its maker's laptop (the app there is closed or offline), as the team server says it.
ALTER TABLE generations ADD COLUMN waiting INTEGER NOT NULL DEFAULT 0;
