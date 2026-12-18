ALTER TABLE generations ADD COLUMN model TEXT NOT NULL DEFAULT 'seedance-2.5';
ALTER TABLE generations ADD COLUMN client_key TEXT;
ALTER TABLE generations ADD COLUMN download_path TEXT;
CREATE UNIQUE INDEX generations_client_key ON generations(client_key) WHERE client_key IS NOT NULL;
CREATE INDEX generations_active ON generations(project_id) WHERE state < 2;
CREATE TABLE ref_files(id INTEGER PRIMARY KEY, hash BLOB NOT NULL UNIQUE, kind TEXT NOT NULL, ext TEXT NOT NULL, name TEXT NOT NULL,
  bytes INTEGER NOT NULL, width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0,
  thumb_hash BLOB, created_at INTEGER NOT NULL);
CREATE TABLE generation_refs(generation_id INTEGER NOT NULL REFERENCES generations(id), role TEXT NOT NULL, ord INTEGER NOT NULL,
  ref_id INTEGER NOT NULL REFERENCES ref_files(id), PRIMARY KEY(generation_id, role, ord)) WITHOUT ROWID;
CREATE TABLE outbox(id INTEGER PRIMARY KEY, generation_id INTEGER NOT NULL UNIQUE REFERENCES generations(id), created_at INTEGER NOT NULL, sent_at INTEGER);
