-- Version 2: one company Google Drive (docs/v2/LAPTOP.md, "As built: one company Google Drive"). The owner connects
-- the company's Google account once, in the app. That sign-in is kept sealed on this server (`drive_accounts` of
-- 0010, where the old archive kept its own). When a person presses "Send to Drive", this server asks Google for a
-- one-time upload link for each file and the laptop sends the file straight to Google: no file passes through here.
-- Nobody but the owner ever signs in to Google for Drive. This migration adds columns and one table beside what is
-- there and changes none of it. What 0028 added for each person's own Drive stays as it is; `own_drive_folders` is
-- no longer read.

-- 1. The company's account. `company`: connected by the owner in the app, with the Google client people sign in with.
-- (An account the old archive connected from the command line was made with another kind of Google client: it keeps
-- `company = false` and is never used again.) `needs_connect_at`: Google said this sign-in has ended (it does so
-- every 7 days while the Google app is in "Testing"); the owner has to connect again, and nothing is lost meanwhile.
-- `root_folder_id` is the folder "Tavio Generator" at the top of that Drive ('' until the first file is sent).
ALTER TABLE drive_accounts ADD COLUMN company boolean NOT NULL DEFAULT false, ADD COLUMN needs_connect_at timestamptz;

-- 2. A project's folder in the company Drive is a row of `drive_projects` (0010): one folder per project, named after
-- it. `link` opens the folder in a browser; `anyone`: a manager let anyone with the link view it (set on the folder
-- at Google by this server).
ALTER TABLE drive_projects ADD COLUMN link text, ADD COLUMN anyone boolean NOT NULL DEFAULT false;

-- 3. Which account holds the copy that `own_drive_id` and `own_drive_link` (0028) name. NULL: a link from the first
-- design, into its maker's own Drive (test data; it stays as it is). Set: the file is in that company account's
-- Drive, in its project's folder.
ALTER TABLE outputs ADD COLUMN drive_account uuid REFERENCES drive_accounts;

-- 4. An upload this server opened at Google for one take's full file: where, under which name and how big. The
-- upload link itself is never stored here. When the laptop says the file has arrived, the file Google has is
-- compared with this row before its link is recorded. `opens`: how often a link was asked for (a link lasts a week).
CREATE TABLE drive_uploads (
  generation_id uuid PRIMARY KEY REFERENCES generations,
  account_id uuid NOT NULL REFERENCES drive_accounts,
  folder_id text NOT NULL,
  name text NOT NULL,
  bytes bigint NOT NULL,
  opened_by uuid NOT NULL REFERENCES users,
  device text NOT NULL,
  opens int NOT NULL DEFAULT 1,
  opened_at timestamptz NOT NULL DEFAULT now(),
  done_at timestamptz
);
