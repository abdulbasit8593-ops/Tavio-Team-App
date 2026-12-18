CREATE TABLE projects(
  id INTEGER PRIMARY KEY, server_id TEXT UNIQUE, name TEXT NOT NULL, archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, opened_at INTEGER NOT NULL);
CREATE TABLE generations(
  id INTEGER PRIMARY KEY, server_id TEXT UNIQUE, project_id INTEGER NOT NULL REFERENCES projects(id),
  created_at INTEGER NOT NULL, state INTEGER NOT NULL, progress INTEGER NOT NULL DEFAULT 0,
  mode TEXT NOT NULL, prompt TEXT NOT NULL, params TEXT NOT NULL,
  width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0,
  resolution INTEGER NOT NULL, has_audio INTEGER NOT NULL DEFAULT 0, downloaded INTEGER NOT NULL DEFAULT 0,
  error_code TEXT, error_reason TEXT,
  poster_hash BLOB, preview_hash BLOB, proxy_hash BLOB, thumbhash BLOB);
CREATE INDEX generations_feed ON generations(project_id, created_at DESC, id DESC);
CREATE VIRTUAL TABLE generations_fts USING fts5(prompt, content='generations', content_rowid='id',
  tokenize='unicode61 remove_diacritics 2');
CREATE TABLE sync_state(k TEXT PRIMARY KEY, v TEXT NOT NULL);

CREATE TRIGGER generations_ai AFTER INSERT ON generations BEGIN
  INSERT INTO generations_fts(rowid, prompt) VALUES (new.id, new.prompt);
END;
CREATE TRIGGER generations_ad AFTER DELETE ON generations BEGIN
  INSERT INTO generations_fts(generations_fts, rowid, prompt) VALUES ('delete', old.id, old.prompt);
END;
CREATE TRIGGER generations_au AFTER UPDATE OF prompt ON generations BEGIN
  INSERT INTO generations_fts(generations_fts, rowid, prompt) VALUES ('delete', old.id, old.prompt);
  INSERT INTO generations_fts(rowid, prompt) VALUES (new.id, new.prompt);
END;
