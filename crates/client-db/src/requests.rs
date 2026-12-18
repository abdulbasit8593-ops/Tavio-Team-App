use crate::refs::insert_refs;
use crate::schema::{Db, DbError};
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension};
use takes_core::types::{Hash128, Resolution, Status};

pub struct NewRequest {
    pub project_id: i64,
    pub created_at: i64,
    pub model: String,
    pub mode: String,
    pub prompt: String,
    pub params_json: String,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub resolution: Resolution,
    pub has_audio: bool,
    pub client_key: String,
    /// (role, reference file id), in order.
    pub refs: Vec<(String, i64)>,
}

#[derive(Clone, Debug)]
pub struct OutboxItem {
    pub id: i64,
    pub generation_id: i64,
    pub client_key: String,
    pub created_at: i64,
}

#[derive(Clone, Debug)]
pub struct Media {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub has_audio: bool,
    pub poster: Option<Hash128>,
    pub preview: Option<Hash128>,
    pub proxy: Option<Hash128>,
    pub thumbhash: Option<Vec<u8>>,
}

/// A video the simulator may move: made by this app's Generate and not finished yet.
#[derive(Clone, Debug)]
pub struct ActiveGen {
    pub id: i64,
    pub project_id: i64,
    pub status: u8,
    pub progress: u8,
    pub created_at: i64,
    pub prompt: String,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
}

/// What to change; a field left `None` keeps its stored value.
#[derive(Default)]
pub struct GenPatch {
    pub status: Option<Status>,
    pub progress: Option<u8>,
    /// (error_code, error_reason)
    pub error: Option<(String, String)>,
    pub media: Option<Media>,
}

fn blob(h: &Option<Hash128>) -> Value {
    h.as_ref().map_or(Value::Null, |h| Value::Blob(h.0.to_vec()))
}

impl Db {
    /// One transaction: the generation (queued, progress 0), its refs, one outbox row, and the project's `opened_at`.
    pub fn insert_request(&mut self, r: &NewRequest) -> Result<i64, DbError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO generations(project_id, created_at, state, progress, mode, prompt, params, width, height,
               duration_ms, resolution, has_audio, model, client_key)
             VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                r.project_id,
                r.created_at,
                Status::Queued as u8,
                r.mode,
                r.prompt,
                r.params_json,
                r.width,
                r.height,
                r.duration_ms,
                r.resolution as u8,
                r.has_audio,
                r.model,
                r.client_key
            ],
        )?;
        let id = tx.last_insert_rowid();
        insert_refs(&tx, id, &r.refs)?;
        tx.execute("INSERT INTO outbox(generation_id, created_at) VALUES (?1, ?2)", params![id, r.created_at])?;
        tx.execute("UPDATE projects SET opened_at = ?2 WHERE id = ?1", params![r.project_id, r.created_at])?;
        tx.commit()?;
        Ok(id)
    }

    /// Requests not yet sent, oldest first.
    pub fn outbox_pending(&self) -> Result<Vec<OutboxItem>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT o.id, o.generation_id, g.client_key, o.created_at FROM outbox o JOIN generations g ON g.id = o.generation_id
             WHERE o.sent_at IS NULL ORDER BY o.created_at, o.id",
        )?;
        let out = st
            .query_map([], |r| {
                Ok(OutboxItem { id: r.get(0)?, generation_id: r.get(1)?, client_key: r.get(2)?, created_at: r.get(3)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }

    /// The server took a queued request (in phase 2 the simulator stands in for it): the video runs at `progress` and its
    /// outbox entry is marked sent at `at` (an entry already sent keeps its time), in one transaction.
    pub fn start_generation(&mut self, id: i64, progress: u8, at: i64) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE generations SET state = ?2, progress = ?3 WHERE id = ?1",
            params![id, Status::Running as u8, progress],
        )?;
        tx.execute("UPDATE outbox SET sent_at = ?2 WHERE generation_id = ?1 AND sent_at IS NULL", params![id, at])?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_downloaded(&self, id: i64, path: &str) -> Result<(), DbError> {
        self.conn.execute("UPDATE generations SET downloaded = 1, download_path = ?2 WHERE id = ?1", params![id, path])?;
        Ok(())
    }

    /// A result that was fetched and is not checked yet: the row names its file (`<name>.part`, the app's own
    /// temporary file) and is not marked downloaded, so nothing shows or plays it. `set_downloaded` follows when it
    /// could be read.
    pub fn set_unchecked(&self, id: i64, path: &str) -> Result<(), DbError> {
        self.conn.execute("UPDATE generations SET downloaded = 0, download_path = ?2 WHERE id = ?1", params![id, path])?;
        Ok(())
    }

    /// The row has no file on this computer after all: a result that could not be read was taken away again.
    pub fn clear_downloaded(&self, id: i64) -> Result<(), DbError> {
        self.conn.execute("UPDATE generations SET downloaded = 0, download_path = NULL WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// This person's own videos in progress (every active state), all projects; not the ones the editor removed, and
    /// not what other people are making in a shared project.
    pub fn running_count(&self) -> Result<i64, DbError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM generations WHERE state IN (0, 1, 5, 6, 7) AND removed = 0
                AND (made_by IS NULL
                  OR made_by = COALESCE((SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account'), made_by))", // ACTIVE_STATES
            [],
            |r| r.get(0),
        )?)
    }

    /// Marks a video as removed from the gallery (`removed` true: it leaves the walls, the project cards and the count
    /// of videos in the making, and is listed under "Removed by me") or as put back (false: an ordinary item again).
    /// The row always stays. `seq` is the row's number on the server after that change, when the server said it: an
    /// older page of the change feed, read before the change, then cannot undo it (`apply_on` ignores an older row).
    /// Returns the project it is in; `None` when there is no such row.
    pub fn set_removed(&self, id: i64, removed: bool, seq: Option<i64>) -> Result<Option<i64>, DbError> {
        Ok(self
            .conn
            .prepare_cached("UPDATE generations SET removed = ?2, seq = MAX(seq, COALESCE(?3, seq)) WHERE id = ?1 RETURNING project_id")?
            .query_row(params![id, removed, seq], |r| r.get(0))
            .optional()?)
    }

    pub fn update_generation(&self, id: i64, p: &GenPatch) -> Result<(), DbError> {
        let mut sets: Vec<&str> = Vec::new();
        let mut args: Vec<Value> = vec![id.into()];
        let mut set = |col: &'static str, v: Value| {
            args.push(v);
            sets.push(col);
        };
        if let Some(s) = p.status {
            set("state", i64::from(s as u8).into());
        }
        if let Some(n) = p.progress {
            set("progress", i64::from(n).into());
        }
        if let Some((code, reason)) = &p.error {
            set("error_code", code.clone().into());
            set("error_reason", reason.clone().into());
        }
        if let Some(m) = &p.media {
            set("width", i64::from(m.width).into());
            set("height", i64::from(m.height).into());
            set("duration_ms", i64::from(m.duration_ms).into());
            set("has_audio", i64::from(m.has_audio).into());
            set("poster_hash", blob(&m.poster));
            set("preview_hash", blob(&m.preview));
            set("proxy_hash", blob(&m.proxy));
            set("thumbhash", m.thumbhash.clone().map_or(Value::Null, Value::Blob));
        }
        if sets.is_empty() {
            return Ok(());
        }
        let list: Vec<String> = sets.iter().enumerate().map(|(i, c)| format!("{c} = ?{}", i + 2)).collect();
        self.conn.execute(&format!("UPDATE generations SET {} WHERE id = ?1", list.join(", ")), params_from_iter(args))?;
        Ok(())
    }

    /// Videos in progress (every active state) that carry a `client_key` (made by Generate, never seeded history), oldest first.
    pub fn local_active(&self) -> Result<Vec<ActiveGen>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, project_id, state, progress, created_at, prompt, width, height, has_audio FROM generations
             WHERE state IN (0, 1, 5, 6, 7) AND client_key IS NOT NULL ORDER BY created_at, id",
        )?;
        let out = st
            .query_map([], |r| {
                Ok(ActiveGen {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    status: r.get(2)?,
                    progress: r.get(3)?,
                    created_at: r.get(4)?,
                    prompt: r.get(5)?,
                    width: r.get(6)?,
                    height: r.get(7)?,
                    has_audio: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }

    /// Bench only: moves every running video of the project on by `step` percent, wrapping at 100
    /// (`progress = (progress + step) % 100`), and returns their ids.
    pub fn bump_running(&self, project_id: i64, step: u8) -> Result<Vec<i64>, DbError> {
        let mut st = self.conn.prepare_cached(
            "UPDATE generations SET progress = (progress + ?3) % 100 WHERE project_id = ?1 AND state = ?2 RETURNING id",
        )?;
        let ids = st
            .query_map(params![project_id, Status::Running as u8, step], |r| r.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;
        Ok(ids)
    }

    /// Bench only: a new finished video in the project, created at `now`, that copies the size, length, settings and media
    /// hashes of the project's newest finished video; its id. Fails when the project has no finished video.
    pub fn bench_arrive(&self, project_id: i64, now: i64) -> Result<i64, DbError> {
        let added = self.conn.prepare_cached(
            "INSERT INTO generations(project_id, created_at, state, progress, mode, prompt, params, width, height, duration_ms,
               resolution, has_audio, model, poster_hash, preview_hash, proxy_hash, thumbhash)
             SELECT project_id, ?2, ?3, 100, mode, prompt, params, width, height, duration_ms,
               resolution, has_audio, model, poster_hash, preview_hash, proxy_hash, thumbhash
             FROM generations WHERE project_id = ?1 AND state = ?3 ORDER BY created_at DESC, id DESC LIMIT 1",
        )?
        .execute(params![project_id, now, Status::Done as u8])?;
        if added == 0 {
            return Err(DbError::Other(format!("project {project_id} has no finished video to copy")));
        }
        Ok(self.conn.last_insert_rowid())
    }

    /// Bench only: deletes these videos (with their references and outbox entries) in one transaction.
    pub fn bench_remove(&mut self, ids: &[i64]) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        for id in ids {
            tx.execute("DELETE FROM generation_refs WHERE generation_id = ?1", [id])?;
            tx.execute("DELETE FROM outbox WHERE generation_id = ?1", [id])?;
            tx.execute("DELETE FROM generations WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Finished videos with a proxy, one per distinct proxy (the lowest id), lowest id first.
    pub fn sample_media(&self, limit: usize) -> Result<Vec<Media>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT width, height, duration_ms, has_audio, poster_hash, preview_hash, proxy_hash, thumbhash FROM generations
             WHERE id IN (SELECT MIN(id) FROM generations WHERE state = ?1 AND proxy_hash IS NOT NULL GROUP BY proxy_hash)
             ORDER BY id LIMIT ?2",
        )?;
        let hash = |b: Option<Vec<u8>>| b.and_then(|b| <[u8; 16]>::try_from(b.as_slice()).ok()).map(Hash128);
        let out = st
            .query_map(params![Status::Done as u8, limit as i64], |r| {
                Ok(Media {
                    width: r.get(0)?,
                    height: r.get(1)?,
                    duration_ms: r.get(2)?,
                    has_audio: r.get(3)?,
                    poster: hash(r.get(4)?),
                    preview: hash(r.get(5)?),
                    proxy: hash(r.get(6)?),
                    thumbhash: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }
}
