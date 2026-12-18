-- The hourly balance check: each balance snapshot keeps the account's open holds at that moment, and an account keeps
-- the last difference between how far its balance fell and what the ledger settled on it in the same window (NULL:
-- the last check matched). Managers see it in the overview; it is never sent to an editor's app.
ALTER TABLE provider_balance_snapshots ADD COLUMN open_holds_usd numeric(12,6);
CREATE INDEX provider_balance_snapshots_account ON provider_balance_snapshots (provider_account_id, at);
ALTER TABLE provider_accounts ADD COLUMN drift_usd numeric(12,6), ADD COLUMN drift_at timestamptz;
CREATE INDEX usage_ledger_settled_account ON usage_ledger (provider_account_id, at) WHERE kind = 'settle';
