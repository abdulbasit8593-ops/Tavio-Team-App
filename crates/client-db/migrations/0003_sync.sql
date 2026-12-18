ALTER TABLE generations ADD COLUMN remote_poster BLOB;
ALTER TABLE generations ADD COLUMN seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outbox ADD COLUMN tries INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ref_files ADD COLUMN uploaded INTEGER NOT NULL DEFAULT 0;
DROP INDEX generations_active;
CREATE INDEX generations_active ON generations(project_id) WHERE state IN (0, 1, 5, 6, 7);
CREATE INDEX generations_poster_wanted ON generations(project_id, created_at DESC) WHERE remote_poster IS NOT NULL AND poster_hash IS NULL;
CREATE INDEX generations_remote_poster ON generations(remote_poster) WHERE remote_poster IS NOT NULL;
