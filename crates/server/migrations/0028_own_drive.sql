-- Version 2: each person's own Google Drive (docs/v2/LAPTOP.md, phase 2). A person connects their own Google account
-- on their laptop and presses "Send to Drive" on a project; the laptop sends the full files there itself. This server
-- holds no Drive sign-in of anyone: it only keeps where each file and each folder is (an id and a link, small
-- things), so every app can say "In Drive" and offer "Open in Drive". This migration adds columns and one table
-- beside what is there and changes none of it. The old team archive (`drive_accounts`, `outputs.drive_id`,
-- `archived_at` and the rest of 0010) stays as it is, switched off.

-- 1. The copy of a take's full file in its maker's own Google Drive: Drive's id of the file, the link that opens it
-- in a browser, and when the laptop said so. NULL: the file is not in that Drive. Written on the `original` output
-- (ord 0); the file stays on the laptop as well (`place`).
ALTER TABLE outputs ADD COLUMN own_drive_id text, ADD COLUMN own_drive_link text, ADD COLUMN own_drive_at timestamptz;

-- When a take's Drive record last changed. Every app that sees the take is told (a new `seq`, the streams woken), so
-- "In Drive" appears for the other people of a shared project and for managers within seconds.
ALTER TABLE generations ADD COLUMN own_drive_at timestamptz;
CREATE TRIGGER generations_seq_own_drive BEFORE UPDATE ON generations FOR EACH ROW
  WHEN (OLD.own_drive_at IS DISTINCT FROM NEW.own_drive_at) EXECUTE FUNCTION bump_seq();
CREATE TRIGGER generations_notify_own_drive AFTER UPDATE ON generations FOR EACH ROW
  WHEN (OLD.own_drive_at IS DISTINCT FROM NEW.own_drive_at) EXECUTE FUNCTION notify_owner();

-- 2. A project's folder in one person's own Google Drive (`Tavio Generator/<project name>`): one row for each person
-- who sent files of the project. `anyone`: that person switched "Anyone with the link can open the folder" on (the
-- laptop set it on the folder in Drive; this is only what the laptop said).
CREATE TABLE own_drive_folders (
  project_id uuid NOT NULL REFERENCES projects,
  user_id uuid NOT NULL REFERENCES users,
  folder_id text NOT NULL,
  link text NOT NULL,
  anyone boolean NOT NULL DEFAULT false,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (project_id, user_id)
);

-- When a project's Drive folders last changed: the project gets a new `seq`, so the app of everyone in it reads the
-- project again and shows "Open the Drive folder".
ALTER TABLE projects ADD COLUMN own_drive_at timestamptz;
CREATE TRIGGER projects_seq_own_drive BEFORE UPDATE ON projects FOR EACH ROW
  WHEN (OLD.own_drive_at IS DISTINCT FROM NEW.own_drive_at) EXECUTE FUNCTION bump_seq();
CREATE TRIGGER projects_notify_own_drive AFTER UPDATE ON projects FOR EACH ROW
  WHEN (OLD.own_drive_at IS DISTINCT FROM NEW.own_drive_at) EXECUTE FUNCTION notify_all();
