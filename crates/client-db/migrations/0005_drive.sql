-- Whether the original is in the team's Drive archive (the server says so once Drive's checksum matched; never where).
ALTER TABLE generations ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
