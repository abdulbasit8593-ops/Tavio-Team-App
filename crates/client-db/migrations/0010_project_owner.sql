-- Who made each project, as the team server says it: the person's id and name. NULL for a project made on this computer
-- only, and for one the server sent before these columns existed (it counts as the editor's own until the server sends
-- it again). The Projects page uses them to keep "My projects" and "Shared with me" apart.
ALTER TABLE projects ADD COLUMN created_by TEXT;
ALTER TABLE projects ADD COLUMN owner_name TEXT;
