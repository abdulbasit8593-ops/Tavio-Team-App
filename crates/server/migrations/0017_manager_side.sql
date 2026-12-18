-- The manager side (2026-11-14). A person may be put on one provider account, "their key" (NULL: the team default,
-- which is the model's route); routing tries it first for their videos while it is switched on and routed for the
-- model. An invite keeps the name the manager typed (the person's name as Slack shows it), and the account gets that
-- name when the invite is used. A manager can take an invite back (`revoked_at`): its link stops working, the row stays.
-- The balance and spend a manager sees come from what is already kept: the newest `provider_balance_snapshots` row of
-- an account and the ledger's settle rows. Nothing here is sent to an editor's app, and no `seq` trigger watches it.
ALTER TABLE users ADD COLUMN provider_account_id uuid REFERENCES provider_accounts;
CREATE INDEX users_provider_account ON users (provider_account_id) WHERE provider_account_id IS NOT NULL;
ALTER TABLE invites ADD COLUMN name text, ADD COLUMN revoked_at timestamptz;
