-- Phase 5: the command line (`takes`) and Claude Code. Short ids for projects, agent tokens (revocable; each belongs
-- to a person and acts with that person's role, never more) and batches (one manifest sent by the command line).
-- Generations made through a batch carry the batch and the caller's own row key; `generations.actor` (0001) says
-- whether a person or an agent token sent them.

-- 'p' / 'b' / 't' || base36(n) -> p10, b10, t10, ... (the same digits as the generations' 'g' ids, made in Rust).
CREATE FUNCTION takes_base36(n bigint) RETURNS text LANGUAGE plpgsql IMMUTABLE STRICT AS $$
DECLARE
  digits constant text := '0123456789abcdefghijklmnopqrstuvwxyz';
  rest bigint := n;
  word text := '';
BEGIN
  IF rest <= 0 THEN RETURN '0'; END IF;
  WHILE rest > 0 LOOP
    word := substr(digits, (rest % 36)::int + 1, 1) || word;
    rest := rest / 36;
  END LOOP;
  RETURN word;
END $$;

-- A volatile default: every existing project gets its own number when the column is added. No trigger watches it, so
-- it never bumps `seq` (laptops do not see it).
CREATE SEQUENCE project_short_seq START 36;
ALTER TABLE projects ADD COLUMN short_id text NOT NULL DEFAULT ('p' || takes_base36(nextval('project_short_seq')));
CREATE UNIQUE INDEX projects_short_id ON projects (short_id);

-- Only the SHA-256 of a token is kept, as for sessions. A token works while it is not revoked and its person is not
-- switched off; its role is the person's role at every call.
CREATE SEQUENCE agent_token_short_seq START 36;
CREATE TABLE agent_tokens (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  short_id text NOT NULL UNIQUE DEFAULT ('t' || takes_base36(nextval('agent_token_short_seq'))),
  user_id uuid NOT NULL REFERENCES users,
  token_hash bytea NOT NULL UNIQUE,
  name text NOT NULL DEFAULT '',
  created_at timestamptz NOT NULL DEFAULT now(),
  last_used_at timestamptz,
  revoked_at timestamptz
);
CREATE INDEX agent_tokens_user ON agent_tokens (user_id);

-- A batch is found again by (person, project, name): sending the same manifest twice lands in the same batch, and each
-- row's request key is made from the person, the project, the batch name and the row key, so nothing is sent twice.
CREATE SEQUENCE batch_short_seq START 36;
CREATE TABLE batches (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  short_id text NOT NULL UNIQUE DEFAULT ('b' || takes_base36(nextval('batch_short_seq'))),
  name text NOT NULL,
  project_id uuid NOT NULL REFERENCES projects,
  user_id uuid NOT NULL REFERENCES users,
  actor text NOT NULL DEFAULT 'human' CHECK (actor IN ('human','agent')),
  parent_id uuid REFERENCES batches,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (user_id, project_id, name)
);

-- Neither column is watched by the `seq` triggers: both are written once, at the insert.
ALTER TABLE generations ADD COLUMN batch_id uuid REFERENCES batches, ADD COLUMN row_key text;
CREATE INDEX generations_batch ON generations (batch_id) WHERE batch_id IS NOT NULL;
