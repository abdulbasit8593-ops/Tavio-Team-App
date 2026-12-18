-- Version 2: making on the laptop (docs/v2/LAPTOP.md). The worker moves into the app on the maker's laptop; the queue,
-- the ledger and the keys stay here. This migration adds columns, an index and triggers beside what is there and
-- changes none of it; no row and no file is removed.

-- 1. The device a request came from (the header `X-Takes-Device`: a random id the app makes once). Only the app of the
-- row's own person on this device is handed the row to work on. NULL: a row from before this migration.
ALTER TABLE generations ADD COLUMN device text;

-- The state the row had when the try in hand began: what the old worker read as "the state it was claimed in". The
-- laptop keeps its lease from the first upload to the last write, so the server keeps this beside the row's state:
-- 5 here says an earlier create may have reached the provider (the row is then only ever sent again under its key).
-- Written at a claim and after every decision; never sent to a laptop's web view, and no `seq` trigger watches it.
ALTER TABLE generations ADD COLUMN claim_state smallint;

-- Since when the row waits for its laptop: it was ready to be taken for `TAKES_LAPTOP_WAIT_SECS` (10 minutes) and no
-- laptop took it (the app is closed or offline). Set by the server's small watch loop, cleared when the laptop takes
-- the row. Every app that sees the row is told (a new `seq`, the streams woken), so it can say "Waiting for <name>'s
-- laptop"; the row's state does not change.
ALTER TABLE generations ADD COLUMN waiting_since timestamptz;
CREATE TRIGGER generations_seq_waiting BEFORE UPDATE ON generations FOR EACH ROW
  WHEN (OLD.waiting_since IS DISTINCT FROM NEW.waiting_since) EXECUTE FUNCTION bump_seq();
CREATE TRIGGER generations_notify_waiting AFTER UPDATE ON generations FOR EACH ROW
  WHEN (OLD.waiting_since IS DISTINCT FROM NEW.waiting_since) EXECUTE FUNCTION notify_owner();

-- A laptop asks for its own rows that are due.
CREATE INDEX generations_laptop_queue ON generations (user_id, device, run_after) WHERE state IN (0, 1, 5, 6, 7);

-- 2. Where an output's file is when it is not in this server's media folder: `laptop` (the laptop of the take's
-- maker; `device` says which one) or, later, `drive`. NULL: in the media folder, as every file was until now. `ext` is
-- the type of a file that is not here (`mp4`, `png`, `jpg`, `webp`); for such a row `path` is empty and `hash` is 16
-- zero bytes unless the laptop named the file's own hash.
ALTER TABLE outputs ADD COLUMN place text CHECK (place IN ('laptop', 'drive')), ADD COLUMN device text, ADD COLUMN ext text;

-- 3. Every time a key is handed to a person's app there is an audit row `key_handed_out` (who, which key, which
-- generation; never the key). The People page reads the last 30 days of them per person.
CREATE INDEX audit_log_key_handouts ON audit_log (user_id, at DESC) WHERE action = 'key_handed_out';
