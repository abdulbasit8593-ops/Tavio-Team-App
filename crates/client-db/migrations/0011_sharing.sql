-- Sharing a project. What the signed-in person may do in each project (`edit` or `view`; NULL counts as `edit`), the
-- number the server took when the project was shared with them (0: their own; `sync.rs` reads everything again when
-- it meets a number it has not stored), how many other people the project is shared with, and a flag for a project
-- that is no longer shared with them: it leaves every list on this computer, and nothing is deleted.
ALTER TABLE projects ADD COLUMN access TEXT;
ALTER TABLE projects ADD COLUMN joined INTEGER NOT NULL DEFAULT 0;
ALTER TABLE projects ADD COLUMN shared_with INTEGER NOT NULL DEFAULT 0;
ALTER TABLE projects ADD COLUMN gone INTEGER NOT NULL DEFAULT 0;
-- Who made each generation, as the team server says it: a shared project holds the work of several people. NULL for
-- one made on this computer that the server has not answered yet (it is the signed-in person's own).
ALTER TABLE generations ADD COLUMN made_by TEXT;
ALTER TABLE generations ADD COLUMN made_by_name TEXT;
