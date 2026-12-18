-- The team server's schema. Later phases add tables in new migrations; this file never changes once shipped.

-- Every write a laptop must pull gets the next `seq`. The advisory lock is held until the transaction ends,
-- so writers take numbers one at a time and a laptop's cursor never skips a row that commits late.
CREATE SEQUENCE change_seq;
CREATE SEQUENCE gen_short_seq START 1296;            -- 'g' || base36 -> g100, g101, ...

CREATE FUNCTION bump_seq() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN PERFORM pg_advisory_xact_lock(7461001); NEW.seq := nextval('change_seq'); RETURN NEW; END $$;

-- A generation change wakes only its owner's stream; a project change wakes everyone's.
CREATE FUNCTION notify_owner() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN PERFORM pg_notify('takes_changes', NEW.user_id::text); RETURN NULL; END $$;

CREATE FUNCTION notify_all() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN PERFORM pg_notify('takes_changes', '*'); RETURN NULL; END $$;

CREATE FUNCTION audit_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'audit_log is append-only'; END $$;

CREATE TABLE users (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  email text NOT NULL,
  name text NOT NULL,
  role text NOT NULL CHECK (role IN ('editor','manager','admin')),
  password_hash text,
  disabled boolean NOT NULL DEFAULT false,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_email ON users (lower(email));

CREATE TABLE invites (
  id uuid PRIMARY KEY,
  token_hash bytea NOT NULL UNIQUE,
  email text NOT NULL,
  role text NOT NULL,
  created_by uuid REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now(),
  expires_at timestamptz NOT NULL,
  used_at timestamptz
);

CREATE TABLE sessions (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES users,
  token_hash bytea NOT NULL UNIQUE,
  device text NOT NULL DEFAULT '',
  created_at timestamptz NOT NULL DEFAULT now(),
  last_seen_at timestamptz NOT NULL DEFAULT now(),
  revoked_at timestamptz
);

-- Failed sign-ins per address (lower case), counted for unknown addresses too so the lock never shows
-- which emails have an account.
CREATE TABLE login_failures (
  email text PRIMARY KEY,
  failures int NOT NULL DEFAULT 0,
  locked_until timestamptz,
  last_failed_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX login_failures_last_failed ON login_failures (last_failed_at);

CREATE TABLE projects (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  created_by uuid NOT NULL REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now(),
  seq bigint NOT NULL
);

CREATE TABLE project_members (
  project_id uuid REFERENCES projects,
  user_id uuid REFERENCES users,
  archived boolean NOT NULL DEFAULT false,
  added_at timestamptz NOT NULL DEFAULT now(),
  seq bigint NOT NULL,
  PRIMARY KEY (project_id, user_id)
);

CREATE TABLE ref_files (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  hash bytea NOT NULL UNIQUE,
  kind text NOT NULL,
  ext text NOT NULL,
  bytes bigint NOT NULL,
  width int NOT NULL DEFAULT 0,
  height int NOT NULL DEFAULT 0,
  duration_ms int NOT NULL DEFAULT 0,
  thumb_hash bytea,
  created_by uuid REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE ref_uploads (
  ref_id uuid REFERENCES ref_files,
  user_id uuid REFERENCES users,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (ref_id, user_id)
);

-- `options`: per-provider settings handed to the adapter (upload host, credit rate, ...).
CREATE TABLE provider_accounts (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  provider text NOT NULL,
  label text NOT NULL UNIQUE,
  base_url text NOT NULL,
  key_enc bytea NOT NULL,
  key_last4 text NOT NULL,
  enabled boolean NOT NULL DEFAULT true,
  max_submits_per_10s int NOT NULL DEFAULT 20,
  max_in_flight int NOT NULL DEFAULT 50,
  options jsonb NOT NULL DEFAULT '{}',
  created_at timestamptz NOT NULL DEFAULT now()
);

-- An ordered list of accounts per model: the lowest `priority` that is enabled is used.
CREATE TABLE model_policy (
  model text NOT NULL,
  provider_account_id uuid NOT NULL REFERENCES provider_accounts,
  priority int NOT NULL DEFAULT 0,
  enabled boolean NOT NULL DEFAULT true,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (model, provider_account_id),
  UNIQUE (model, priority)
);

CREATE TABLE generations (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  short_id text NOT NULL UNIQUE,
  client_key text NOT NULL,
  user_id uuid NOT NULL REFERENCES users,
  project_id uuid NOT NULL REFERENCES projects,
  actor text NOT NULL DEFAULT 'human' CHECK (actor IN ('human','agent')),
  provider_account_id uuid REFERENCES provider_accounts,
  provider text,
  model text NOT NULL,
  mode text NOT NULL,
  prompt text NOT NULL,
  params jsonb NOT NULL,
  state smallint NOT NULL DEFAULT 0 CHECK (state BETWEEN 0 AND 7),
  progress smallint NOT NULL DEFAULT 0,
  width int NOT NULL,
  height int NOT NULL,
  duration_ms int NOT NULL,
  resolution smallint NOT NULL,
  has_audio boolean NOT NULL,
  provider_task_id text,
  provider_cost_usd numeric(12,6),
  provider_detail text,
  error_code text,
  error_reason text,
  attempt int NOT NULL DEFAULT 0,
  run_after timestamptz NOT NULL DEFAULT now(),
  lease_until timestamptz,
  created_at timestamptz NOT NULL,
  submitted_at timestamptz,
  finished_at timestamptz,
  updated_at timestamptz NOT NULL DEFAULT now(),
  seq bigint NOT NULL,
  UNIQUE (user_id, client_key)
);
CREATE INDEX generations_feed ON generations (user_id, seq);
CREATE INDEX generations_queue ON generations (state, run_after) WHERE state IN (0,1,5,6,7);

CREATE TABLE generation_refs (
  generation_id uuid REFERENCES generations,
  role text NOT NULL,
  ord int NOT NULL,
  ref_id uuid NOT NULL REFERENCES ref_files,
  name text NOT NULL,
  PRIMARY KEY (generation_id, role, ord)
);

-- Several files per generation, several of one kind told apart by `ord` (a provider's last frames, for example).
CREATE TABLE outputs (
  generation_id uuid REFERENCES generations,
  kind text NOT NULL CHECK (kind IN ('original','proxy','preview','poster','last_frame')),
  ord int NOT NULL DEFAULT 0,
  hash bytea NOT NULL,
  path text NOT NULL,
  bytes bigint NOT NULL,
  width int NOT NULL DEFAULT 0,
  height int NOT NULL DEFAULT 0,
  duration_ms int NOT NULL DEFAULT 0,
  thumbhash bytea,
  drive_id text,
  archived_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (generation_id, kind, ord)
);
CREATE INDEX outputs_hash ON outputs (hash);

CREATE TABLE audit_log (
  id bigserial PRIMARY KEY,
  at timestamptz NOT NULL DEFAULT now(),
  user_id uuid,
  actor text NOT NULL DEFAULT 'human',
  action text NOT NULL,
  subject text NOT NULL DEFAULT '',
  detail jsonb NOT NULL DEFAULT '{}'
);

-- seq: on insert, and on an update only when a column a laptop sees changed.
-- A lease, run_after or attempt update keeps its seq and tells nobody.
CREATE TRIGGER projects_seq_insert BEFORE INSERT ON projects FOR EACH ROW EXECUTE FUNCTION bump_seq();
CREATE TRIGGER projects_seq_update BEFORE UPDATE ON projects FOR EACH ROW
  WHEN (OLD.name IS DISTINCT FROM NEW.name) EXECUTE FUNCTION bump_seq();
CREATE TRIGGER projects_notify_insert AFTER INSERT ON projects FOR EACH ROW EXECUTE FUNCTION notify_all();
CREATE TRIGGER projects_notify_update AFTER UPDATE ON projects FOR EACH ROW
  WHEN (OLD.name IS DISTINCT FROM NEW.name) EXECUTE FUNCTION notify_all();

CREATE TRIGGER project_members_seq_insert BEFORE INSERT ON project_members FOR EACH ROW EXECUTE FUNCTION bump_seq();
CREATE TRIGGER project_members_seq_update BEFORE UPDATE ON project_members FOR EACH ROW
  WHEN (OLD.archived IS DISTINCT FROM NEW.archived) EXECUTE FUNCTION bump_seq();
CREATE TRIGGER project_members_notify_insert AFTER INSERT ON project_members FOR EACH ROW EXECUTE FUNCTION notify_all();
CREATE TRIGGER project_members_notify_update AFTER UPDATE ON project_members FOR EACH ROW
  WHEN (OLD.archived IS DISTINCT FROM NEW.archived) EXECUTE FUNCTION notify_all();

CREATE TRIGGER generations_seq_insert BEFORE INSERT ON generations FOR EACH ROW EXECUTE FUNCTION bump_seq();
CREATE TRIGGER generations_seq_update BEFORE UPDATE ON generations FOR EACH ROW
  WHEN (OLD.state IS DISTINCT FROM NEW.state OR OLD.progress IS DISTINCT FROM NEW.progress
     OR OLD.error_code IS DISTINCT FROM NEW.error_code OR OLD.error_reason IS DISTINCT FROM NEW.error_reason
     OR OLD.width IS DISTINCT FROM NEW.width OR OLD.height IS DISTINCT FROM NEW.height
     OR OLD.duration_ms IS DISTINCT FROM NEW.duration_ms OR OLD.has_audio IS DISTINCT FROM NEW.has_audio
     OR OLD.project_id IS DISTINCT FROM NEW.project_id)
  EXECUTE FUNCTION bump_seq();
CREATE TRIGGER generations_notify_insert AFTER INSERT ON generations FOR EACH ROW EXECUTE FUNCTION notify_owner();
CREATE TRIGGER generations_notify_update AFTER UPDATE ON generations FOR EACH ROW
  WHEN (OLD.state IS DISTINCT FROM NEW.state OR OLD.progress IS DISTINCT FROM NEW.progress
     OR OLD.error_code IS DISTINCT FROM NEW.error_code OR OLD.error_reason IS DISTINCT FROM NEW.error_reason
     OR OLD.width IS DISTINCT FROM NEW.width OR OLD.height IS DISTINCT FROM NEW.height
     OR OLD.duration_ms IS DISTINCT FROM NEW.duration_ms OR OLD.has_audio IS DISTINCT FROM NEW.has_audio
     OR OLD.project_id IS DISTINCT FROM NEW.project_id)
  EXECUTE FUNCTION notify_owner();

CREATE TRIGGER audit_log_append_only BEFORE UPDATE OR DELETE ON audit_log FOR EACH ROW EXECUTE FUNCTION audit_append_only();
CREATE TRIGGER audit_log_no_truncate BEFORE TRUNCATE ON audit_log FOR EACH STATEMENT EXECUTE FUNCTION audit_append_only();
