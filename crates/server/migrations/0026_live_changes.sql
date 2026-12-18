-- Version 2: changes that reach every app at once, and putting a removed item back.

-- 1. A removed item can be put back, and both ways are told to the apps. Until now no `seq` trigger watched
-- `removed_at`, so a removal changed nothing an app was sent: a second computer of the same person, and the other
-- members of a shared project, kept showing the item until their data was read afresh. Now a remove and a put-back
-- give the row a new `seq` and wake its maker's stream and the streams of the other members of its project. The change
-- feed sends a removed row to its maker as a whole row (it is listed under "Removed by me" and can be put back) and
-- to the other members as its id alone (it leaves their lists); a row that was put back is an ordinary row again.
CREATE TRIGGER generations_seq_removed BEFORE UPDATE ON generations FOR EACH ROW
  WHEN (OLD.removed_at IS DISTINCT FROM NEW.removed_at) EXECUTE FUNCTION bump_seq();
CREATE TRIGGER generations_notify_removed AFTER UPDATE ON generations FOR EACH ROW
  WHEN (OLD.removed_at IS DISTINCT FROM NEW.removed_at) EXECUTE FUNCTION notify_owner();

-- What was removed before this migration is told once too: each such row gets a new `seq`, so every app hears of it
-- at its next pull (its maker's lists it under "Removed by me"; it leaves the lists of everyone else).
UPDATE generations SET seq = nextval('change_seq') WHERE removed_at IS NOT NULL;

-- 2. What a manager sets reaches every editor's app within seconds. The list of models an editor gets depends on the
-- models (switch, allowed settings, name), on each model's list of keys, on the keys themselves, on the prices (a
-- model on an API without a price is not offered) and on the key a person is put on. A change of any of them wakes
-- every app's stream; each app then asks for the list's change mark (`GET /v1/models/rev`) in its next sync round and
-- reads the list again when the mark moved. Nothing is added to what an editor is sent: the wake says only "something
-- changed". (`notify_all` answers NULL and reads no row, so it serves a statement trigger as well.)
CREATE TRIGGER models_wake AFTER INSERT OR UPDATE ON models FOR EACH STATEMENT EXECUTE FUNCTION notify_all();
CREATE TRIGGER model_policy_wake AFTER INSERT OR UPDATE OR DELETE ON model_policy FOR EACH STATEMENT EXECUTE FUNCTION notify_all();
CREATE TRIGGER price_table_wake AFTER INSERT OR UPDATE OR DELETE ON price_table FOR EACH STATEMENT EXECUTE FUNCTION notify_all();
-- a key's fault note and balance are written often and change nothing an editor is offered: only these columns wake
CREATE TRIGGER provider_accounts_wake AFTER INSERT OR UPDATE OF enabled, rev, provider, options ON provider_accounts
  FOR EACH STATEMENT EXECUTE FUNCTION notify_all();
CREATE TRIGGER users_key_wake AFTER UPDATE OF provider_account_id ON users FOR EACH STATEMENT EXECUTE FUNCTION notify_all();
