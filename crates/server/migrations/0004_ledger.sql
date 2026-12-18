-- Phase 3b: the spend ledger, budgets, provider uploads kept for reuse, balance snapshots, sign-in failures per network
-- address, and input-video prices per resolution. Money is numeric(12,6) USD; Rust binds it as $n::float8::numeric.

-- USD per second of input video, by resolution (an empty object: the output rate applies). The old single figure
-- becomes one entry per resolution of the row; it is not read any more.
ALTER TABLE price_table ADD COLUMN video_input jsonb NOT NULL DEFAULT '{}';
UPDATE price_table
   SET video_input = COALESCE((SELECT jsonb_object_agg(k, video_input_usd_per_second::float8) FROM jsonb_object_keys(usd_per_second) AS k), '{}'::jsonb)
 WHERE video_input_usd_per_second > 0;

-- `rev` goes up when the account's key or options change (a worker rebuilds its adapter); the last fault is what
-- the overview shows of an account's health.
ALTER TABLE provider_accounts ADD COLUMN rev int NOT NULL DEFAULT 0, ADD COLUMN last_fault text, ADD COLUMN last_fault_at timestamptz;

-- The open hold's amount (NULL: none) and when the server took the request in (ops waits count from here, never
-- from the laptop's created_at). Neither is sent to a laptop, and no trigger looks at them, so they never bump `seq`.
ALTER TABLE generations ADD COLUMN held_usd numeric(12,6), ADD COLUMN received_at timestamptz NOT NULL DEFAULT now();
-- a person's open holds are summed at every submit while a limit is set
CREATE INDEX generations_open_holds ON generations (user_id) WHERE held_usd IS NOT NULL;

-- Rows are never changed: a hold at submit, then a release and a settle at the provider's charge, or a release
-- alone on failure. A release and a settle name the hold they close, and each closes it once.
CREATE TABLE usage_ledger (
  id bigserial PRIMARY KEY,
  at timestamptz NOT NULL DEFAULT now(),
  kind text NOT NULL CHECK (kind IN ('hold','release','settle','drift')),
  hold_id bigint REFERENCES usage_ledger,
  generation_id uuid REFERENCES generations,
  user_id uuid REFERENCES users,
  project_id uuid REFERENCES projects,
  provider_account_id uuid REFERENCES provider_accounts,
  provider text,
  model text,
  actor text NOT NULL DEFAULT 'human',
  amount_usd numeric(12,6) NOT NULL CHECK (amount_usd >= 0),
  detail jsonb NOT NULL DEFAULT '{}',
  CHECK ((kind IN ('release','settle')) = (hold_id IS NOT NULL))
);
CREATE UNIQUE INDEX usage_ledger_closes ON usage_ledger (hold_id, kind) WHERE kind IN ('release','settle');
CREATE INDEX usage_ledger_generation ON usage_ledger (generation_id);
CREATE INDEX usage_ledger_settled_user ON usage_ledger (user_id, at) WHERE kind = 'settle';
CREATE INDEX usage_ledger_settled_at ON usage_ledger (at) WHERE kind = 'settle';
CREATE FUNCTION ledger_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'usage_ledger is append-only'; END $$;
CREATE TRIGGER usage_ledger_append_only BEFORE UPDATE OR DELETE ON usage_ledger FOR EACH ROW EXECUTE FUNCTION ledger_append_only();
CREATE TRIGGER usage_ledger_no_truncate BEFORE TRUNCATE ON usage_ledger FOR EACH STATEMENT EXECUTE FUNCTION ledger_append_only();

-- Spending limits in USD: the whole team, or one person (`user_id` NULL on a person row is the default for everyone).
CREATE TABLE budgets (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  scope text NOT NULL CHECK (scope IN ('team','user')),
  user_id uuid REFERENCES users,
  period text NOT NULL CHECK (period IN ('day','month')),
  limit_usd numeric(12,2) NOT NULL CHECK (limit_usd >= 0),
  enabled boolean NOT NULL DEFAULT true,
  updated_at timestamptz NOT NULL DEFAULT now(),
  CHECK (scope = 'user' OR user_id IS NULL),
  UNIQUE NULLS NOT DISTINCT (scope, user_id, period)
);

-- A reference already at a provider, reused for that account until shortly before `expires_at`.
CREATE TABLE provider_uploads (
  provider_account_id uuid NOT NULL REFERENCES provider_accounts,
  ref_id uuid NOT NULL REFERENCES ref_files,
  url text NOT NULL,
  expires_at timestamptz NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (provider_account_id, ref_id)
);

CREATE TABLE provider_balance_snapshots (
  id bigserial PRIMARY KEY,
  provider_account_id uuid NOT NULL REFERENCES provider_accounts,
  at timestamptz NOT NULL DEFAULT now(),
  balance_usd numeric(14,6) NOT NULL
);

-- Failed sign-ins per network address (IPv6 counted per /64), beside the per-email count of 0001.
CREATE TABLE login_ip_failures (
  ip inet PRIMARY KEY,
  failures int NOT NULL DEFAULT 0,
  locked_until timestamptz,
  last_failed_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX login_ip_failures_last_failed ON login_ip_failures (last_failed_at);
