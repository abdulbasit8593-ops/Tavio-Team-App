-- Version 2: sharing a project. Sharing adds a person to the project (a `project_members` row); it never makes a copy.

-- What a member may do: `edit` (make things in the project, like its maker) or `view` (look only). `added_by` is who
-- shared it (NULL for the maker's own row). `joined_seq` is a number from `change_seq` taken when the share was made
-- (0 for the maker): the app stores it, and a number it has not seen tells it that it was added to a project whose
-- older generations it never pulled (their `seq` is below its cursor), so it reads everything again from the start.
ALTER TABLE project_members
  ADD COLUMN access text NOT NULL DEFAULT 'edit' CHECK (access IN ('edit', 'view')),
  ADD COLUMN added_by uuid REFERENCES users,
  ADD COLUMN joined_seq bigint NOT NULL DEFAULT 0;

-- A share that was taken back. Nothing is erased: the member's row moves here as it was, with who took it back and
-- when, and gets a `seq` of its own, so the change feed can tell that person's app "this project is gone".
CREATE TABLE project_members_past (
  id bigserial PRIMARY KEY,
  project_id uuid NOT NULL REFERENCES projects,
  user_id uuid NOT NULL REFERENCES users,
  access text NOT NULL,
  added_at timestamptz NOT NULL,
  added_by uuid REFERENCES users,
  removed_at timestamptz NOT NULL DEFAULT now(),
  removed_by uuid REFERENCES users,
  seq bigint NOT NULL
);
CREATE INDEX project_members_past_feed ON project_members_past (user_id, seq);
CREATE TRIGGER project_members_past_seq_insert BEFORE INSERT ON project_members_past FOR EACH ROW EXECUTE FUNCTION bump_seq();
CREATE TRIGGER project_members_past_notify_insert AFTER INSERT ON project_members_past FOR EACH ROW EXECUTE FUNCTION notify_all();

-- A member's row is sent again when the access changes, as it is when the archive flag does.
DROP TRIGGER project_members_seq_update ON project_members;
CREATE TRIGGER project_members_seq_update BEFORE UPDATE ON project_members FOR EACH ROW
  WHEN (OLD.archived IS DISTINCT FROM NEW.archived OR OLD.access IS DISTINCT FROM NEW.access) EXECUTE FUNCTION bump_seq();
DROP TRIGGER project_members_notify_update ON project_members;
CREATE TRIGGER project_members_notify_update AFTER UPDATE ON project_members FOR EACH ROW
  WHEN (OLD.archived IS DISTINCT FROM NEW.archived OR OLD.access IS DISTINCT FROM NEW.access) EXECUTE FUNCTION notify_all();

-- The change feed now reads the generations of every project the caller is in, in `seq` order.
CREATE INDEX generations_project_feed ON generations (project_id, seq);

-- A generation's change wakes the stream of its maker and of every other member of its project.
CREATE OR REPLACE FUNCTION notify_owner() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  PERFORM pg_notify('takes_changes', NEW.user_id::text);
  PERFORM pg_notify('takes_changes', m.user_id::text) FROM project_members m
    WHERE m.project_id = NEW.project_id AND m.user_id <> NEW.user_id;
  RETURN NULL;
END $$;
