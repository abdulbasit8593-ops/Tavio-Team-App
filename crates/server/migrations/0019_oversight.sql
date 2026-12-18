-- Version 2, step S2: managers see everything and nothing is erased.

-- An editor's "remove" only hides: `removed_at` (and who did it) takes the row out of the editor's own lists, the
-- change feed included, and nothing else; managers still see it. No row is ever deleted. No `seq` trigger watches the
-- two columns: a removal changes nothing a laptop is sent.
ALTER TABLE generations ADD COLUMN removed_at timestamptz, ADD COLUMN removed_by uuid REFERENCES users;

-- A compressed picture of every reference (a JPEG, its long side at most 1024 px; for a video its first frame), made
-- when the reference is uploaded: where it is, relative to the media folder, and its size. NULL: none (a sound, or a
-- file no picture could be made of).
ALTER TABLE ref_files ADD COLUMN preview_path text, ADD COLUMN preview_bytes int;

-- The managers' history reads everyone's generations newest first, and a project's cards read its newest ones.
CREATE INDEX generations_history ON generations (created_at DESC, id DESC);
CREATE INDEX generations_project ON generations (project_id, created_at DESC);
