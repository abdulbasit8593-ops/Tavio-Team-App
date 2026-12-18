-- Phase 4: the Google Drive archive. One connected Google account at a time (its refresh token sealed with the master
-- key, like the provider keys), the folders already made in Drive, each project's folder, references and index sheet,
-- one archive job per finished generation (leased like the generation queue; no transaction is ever held across a
-- Google call) and the bytes sent to Drive per UTC day. Nothing here is sent to a laptop except `generations.archived_at`
-- (as a yes/no). This migration adds tables, columns and triggers beside 0001-0004's and changes none of theirs.

-- `connected_by`: the person named with `drive connect --by`, else NULL. `paused_until`: no uploads before it (Google's
-- daily limit, a full Drive, a sign-in Google refused). `last_error`: the last problem, in words without any secret.
-- A disconnected account keeps its row (history) but not its token (`refresh_token_enc` is emptied).
CREATE TABLE drive_accounts (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  email text NOT NULL,
  refresh_token_enc bytea NOT NULL,
  root_name text NOT NULL,
  root_folder_id text NOT NULL,
  enabled boolean NOT NULL DEFAULT true,
  connected_at timestamptz NOT NULL DEFAULT now(),
  connected_by uuid REFERENCES users,
  disconnected_at timestamptz,
  paused_until timestamptz,
  last_error text,
  last_error_at timestamptz
);
-- at most one connected account
CREATE UNIQUE INDEX drive_accounts_enabled ON drive_accounts (enabled) WHERE enabled;

-- Folders made (or found) in Drive, by parent and name, so a path is walked without asking Google again.
CREATE TABLE drive_folders (
  account_id uuid NOT NULL REFERENCES drive_accounts,
  parent_id text NOT NULL,
  name text NOT NULL,
  folder_id text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (account_id, parent_id, name)
);
CREATE INDEX drive_folders_folder ON drive_folders (folder_id);

-- Each project's folder under the archive root (its name taken when the first video was archived) and its _index sheet
-- (`index_ready`: the header row is in).
CREATE TABLE drive_projects (
  account_id uuid NOT NULL REFERENCES drive_accounts,
  project_id uuid NOT NULL REFERENCES projects,
  folder_name text NOT NULL,
  folder_id text NOT NULL,
  index_sheet_id text,
  index_ready boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (account_id, project_id),
  UNIQUE (account_id, folder_name)
);

-- A reference stored once per project, in <Project>/_references/<hash12>_<original name>.
CREATE TABLE drive_refs (
  account_id uuid NOT NULL REFERENCES drive_accounts,
  project_id uuid NOT NULL REFERENCES projects,
  ref_id uuid NOT NULL REFERENCES ref_files,
  file_id text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (account_id, project_id, ref_id)
);

-- One job per finished generation. state: 0 open, 1 done, 2 given up (a problem trying again cannot fix, for example an
-- original no longer on the server; `last_error` says which). The ids saved as each part is finished let a job that was
-- cut off go on where it stopped; `account_id` is the account those ids belong to.
CREATE TABLE archive_jobs (
  generation_id uuid PRIMARY KEY REFERENCES generations,
  account_id uuid REFERENCES drive_accounts,
  state smallint NOT NULL DEFAULT 0 CHECK (state BETWEEN 0 AND 2),
  attempt int NOT NULL DEFAULT 0,
  run_after timestamptz NOT NULL DEFAULT now(),
  lease_until timestamptz,
  lease_token uuid,
  folder_id text,
  video_id text,
  prompt_id text,
  json_id text,
  refs_done boolean NOT NULL DEFAULT false,
  indexed_at timestamptz,
  last_error text,
  created_at timestamptz NOT NULL DEFAULT now(),
  done_at timestamptz,
  updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX archive_jobs_due ON archive_jobs (run_after) WHERE state = 0;

-- Bytes sent to Drive per UTC day (Google takes about 750 GB a day per account). `warned_at`: the warning row was
-- written (once a day); `refused_at`: Google refused an upload for the day's limit.
CREATE TABLE drive_daily_bytes (
  day date PRIMARY KEY,
  bytes bigint NOT NULL DEFAULT 0,
  warned_at timestamptz,
  refused_at timestamptz
);

-- Drive's MD5 of the archived original (equal to the server file's when it was verified; the daily sweep checks it again
-- before the server's copy goes) and when the server-disk copy was removed (downloads then come from Drive). The row stays.
ALTER TABLE outputs ADD COLUMN drive_md5 text, ADD COLUMN removed_at timestamptz;
CREATE INDEX outputs_unarchived ON outputs (generation_id) WHERE kind = 'original' AND ord = 0 AND archived_at IS NULL;
CREATE INDEX outputs_archived_on_disk ON outputs (archived_at)
  WHERE kind = 'original' AND ord = 0 AND archived_at IS NOT NULL AND removed_at IS NULL;

-- The editor sees that a video is archived (never where): a column of its own, set with the original's verified upload,
-- so the change bumps `seq` and wakes the owner's stream like any other change a laptop sees.
ALTER TABLE generations ADD COLUMN archived_at timestamptz;
CREATE TRIGGER generations_seq_archived BEFORE UPDATE ON generations FOR EACH ROW
  WHEN (OLD.archived_at IS DISTINCT FROM NEW.archived_at) EXECUTE FUNCTION bump_seq();
CREATE TRIGGER generations_notify_archived AFTER UPDATE ON generations FOR EACH ROW
  WHEN (OLD.archived_at IS DISTINCT FROM NEW.archived_at) EXECUTE FUNCTION notify_owner();
