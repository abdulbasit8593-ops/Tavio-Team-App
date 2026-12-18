-- The server's short id of the video (`g1a`), the id its Drive archive files carry; NULL for a video made on this computer
-- only, or one the server sent before this column existed. A download is named with it (else the local id).
ALTER TABLE generations ADD COLUMN short_id TEXT;
