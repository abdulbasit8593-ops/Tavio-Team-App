-- Each person's own Google Drive (docs/v2/LAPTOP.md, phase 2). Nothing here holds a Google sign-in: that is in the
-- Windows keychain and in the app core's memory only.

-- The link of the copy of a take's full file in its maker's own Google Drive, as the team server says it ("In
-- Drive", "Open in Drive"). NULL: the file is not in Drive.
ALTER TABLE generations ADD COLUMN drive_link TEXT;

-- A project's folders in people's own Google Drive, as the team server says them: a JSON list of
-- `{by, by_name, link, anyone}`, one for each person who sent files of the project. NULL: nobody did.
ALTER TABLE projects ADD COLUMN drive TEXT;

-- "Send to Drive" on a project: the send this person started here last. It carries on after the app is closed and
-- opened. `state`: 0 it runs, 1 the person stopped it, 2 it is finished, 3 it could not go on (`error` says why in a
-- sentence). `batch` names the send (the moment it was started, in milliseconds); the files of it carry the same
-- number. `folder_id` and `folder_link`: this person's Drive folder of the project (`Tavio Generator/<project
-- name>`), found again by its id the next time; `anyone`: anyone with the link can open it.
CREATE TABLE drive_sends (
  project_id INTEGER PRIMARY KEY REFERENCES projects(id),
  batch INTEGER NOT NULL,
  state INTEGER NOT NULL DEFAULT 0,
  error TEXT,
  folder_id TEXT,
  folder_link TEXT,
  anyone INTEGER NOT NULL DEFAULT 0
);

-- One row per take this laptop sends, or has sent, to its person's own Google Drive. `state`: 0 it waits or is being
-- sent, 1 it is in Drive and the team server knows, 2 it was skipped (the file was moved or deleted). `session` is
-- Drive's address of an upload that is under way (good for a week) and `sent` how many bytes Drive has confirmed:
-- the pieces go on from there after a break in the connection or a restart. `drive_id` and `link` are there once
-- Drive has the whole file; `told` once the team server knows.
CREATE TABLE drive_files (
  generation_id INTEGER PRIMARY KEY REFERENCES generations(id),
  project_id INTEGER NOT NULL,
  batch INTEGER NOT NULL,
  state INTEGER NOT NULL DEFAULT 0,
  path TEXT NOT NULL,
  name TEXT NOT NULL,
  bytes INTEGER NOT NULL DEFAULT 0,
  session TEXT,
  sent INTEGER NOT NULL DEFAULT 0,
  drive_id TEXT,
  link TEXT,
  told INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX drive_files_project ON drive_files (project_id, batch);
