-- Version 2: the team's library. A finished take that someone saved for everyone on the team to find and use again.
-- Saving adds a row here; it never copies or moves the take, which stays in its project. Taking it out marks the row
-- (`removed_at`, `removed_by`): nothing is erased, and saving the same take again later adds a new row.
--
-- `id` is the clip's number in the Library (the newest has the highest). `name` is the short name the person gave it
-- (may be empty: the prompt is searched anyway). `seq` comes from `change_seq` on every insert and change, so the
-- highest `seq` is the library's change number: an app that sees it move reads the Library again.
CREATE TABLE library (
  id bigserial PRIMARY KEY,
  generation_id uuid NOT NULL REFERENCES generations,
  name text NOT NULL DEFAULT '',
  saved_by uuid NOT NULL REFERENCES users,
  saved_at timestamptz NOT NULL DEFAULT now(),
  removed_at timestamptz,
  removed_by uuid REFERENCES users,
  seq bigint NOT NULL
);
-- A take is in the library at most once at a time.
CREATE UNIQUE INDEX library_one_live ON library (generation_id) WHERE removed_at IS NULL;
CREATE INDEX library_seq ON library (seq);

CREATE TRIGGER library_seq_insert BEFORE INSERT ON library FOR EACH ROW EXECUTE FUNCTION bump_seq();
CREATE TRIGGER library_seq_update BEFORE UPDATE ON library FOR EACH ROW EXECUTE FUNCTION bump_seq();
-- The library is everyone's: a save, a new name and a take-out wake every app's stream.
CREATE TRIGGER library_notify_insert AFTER INSERT ON library FOR EACH ROW EXECUTE FUNCTION notify_all();
CREATE TRIGGER library_notify_update AFTER UPDATE ON library FOR EACH ROW EXECUTE FUNCTION notify_all();
