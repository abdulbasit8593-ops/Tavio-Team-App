//! What the laptop's own worker reads and writes of the local rows (`app-core/src/work.rs`): a take by its server id,
//! where its full file is, and the references of a request. Nothing here knows a key, a price or an API name.

use crate::schema::{Db, DbError};
use rusqlite::{params, OptionalExtension};
use takes_core::types::Hash128;

/// A take of this person as the worker needs it to name and place its file.
#[derive(Clone, Debug)]
pub struct OwnTake {
    pub id: i64,
    pub project_id: i64,
    pub project_name: String,
    /// Unix seconds.
    pub created_at: i64,
    pub short_id: Option<String>,
    /// The file the last download (or the worker) wrote: the one the row is marked downloaded with, or a result that
    /// is not checked yet (`<name>.part`; the row is then not marked downloaded).
    pub file: Option<String>,
}

/// A reference file in the laptop's own store.
#[derive(Clone, Debug)]
pub struct StoredRef {
    pub ext: String,
    pub kind: String,
    pub name: String,
    pub bytes: i64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub thumb: Option<Hash128>,
}

/// A finished take that was made with Google Flow, on this laptop or on another one of the team, as "Get in 4K"
/// needs it.
#[derive(Clone, Debug)]
pub struct FlowItem {
    pub project_id: i64,
    pub project_name: String,
    /// Unix seconds.
    pub created_at: i64,
    pub short_id: Option<String>,
    /// The helper's own id of the take; `None` for a take another laptop made (this laptop's helper never knew it).
    pub take: Option<String>,
    /// Flow's project and Flow's id of the file.
    pub project: String,
    pub media: String,
    /// The take's own file in the project's folder, when the row is marked downloaded with one.
    pub file: Option<String>,
    /// The quality byte: a picture is told by its size.
    pub resolution: u8,
    /// The bigger files fetched so far: a JSON object from the size to the file (`{"4k": "<path>"}`), or empty.
    pub big_files: String,
}

impl Db {
    /// Flow's own ids of a take this laptop made with Google Flow: the helper's id of the take, Flow's project and
    /// Flow's id of the file.
    pub fn set_flow_ids(&self, id: i64, take: &str, project: &str, media: &str) -> Result<(), DbError> {
        self.conn.execute("UPDATE generations SET flow_take = ?2, flow_project = ?3, flow_media = ?4 WHERE id = ?1", params![id, take, project, media])?;
        Ok(())
    }

    /// Flow's own project and Flow's id of the file of the take `id`, when it has them.
    pub fn flow_ids(&self, id: i64) -> Result<Option<(String, String)>, DbError> {
        Ok(self
            .conn
            .prepare_cached("SELECT flow_project, flow_media FROM generations WHERE id = ?1 AND flow_project IS NOT NULL AND flow_media IS NOT NULL")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    /// The finished take `id` when it was made with Google Flow (here, or on another laptop that told the team
    /// server Flow's ids of it); `None` for every other item.
    pub fn flow_item(&self, id: i64) -> Result<Option<FlowItem>, DbError> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT g.project_id, p.name, g.created_at, g.short_id, g.flow_take, g.flow_project, g.flow_media,
                        CASE WHEN g.downloaded = 1 THEN g.download_path END, g.resolution, COALESCE(g.big_files, '')
                   FROM generations g JOIN projects p ON p.id = g.project_id
                  WHERE g.id = ?1 AND g.state = 2 AND g.flow_project IS NOT NULL AND g.flow_media IS NOT NULL",
            )?
            .query_row([id], |r| {
                Ok(FlowItem {
                    project_id: r.get(0)?,
                    project_name: r.get(1)?,
                    created_at: r.get(2)?,
                    short_id: r.get(3)?,
                    take: r.get(4)?,
                    project: r.get(5)?,
                    media: r.get(6)?,
                    file: r.get(7)?,
                    resolution: r.get::<_, i64>(8).map(|n| u8::try_from(n).unwrap_or(u8::MAX))?,
                    big_files: r.get(9)?,
                })
            })
            .optional()?)
    }

    /// A bigger file of the take was saved: `size` is `2k`, `4k` or `1080p` (letters and digits only).
    pub fn set_big_file(&self, id: i64, size: &str, path: &str) -> Result<(), DbError> {
        if size.is_empty() || !size.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Ok(());
        }
        self.conn.execute(
            "UPDATE generations SET big_files = json_set(COALESCE(big_files, '{}'), ?2, ?3) WHERE id = ?1",
            params![id, format!("$.\"{size}\""), path],
        )?;
        Ok(())
    }

    /// Every finished take that was made with Google Flow and whose ids at Flow are known here: its id and its
    /// bigger files (the JSON object, or empty).
    pub fn flow_items(&self) -> Result<Vec<(i64, String)>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, COALESCE(big_files, '') FROM generations WHERE flow_media IS NOT NULL AND flow_project IS NOT NULL AND state = 2 AND removed = 0",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// The local row of the server's generation `server_id`; `None` when this laptop has no such row (yet).
    pub fn take_by_server_id(&self, server_id: &str) -> Result<Option<OwnTake>, DbError> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT g.id, g.project_id, p.name, g.created_at, g.short_id, g.download_path
                   FROM generations g JOIN projects p ON p.id = g.project_id WHERE g.server_id = ?1",
            )?
            .query_row([server_id], |r| {
                Ok(OwnTake { id: r.get(0)?, project_id: r.get(1)?, project_name: r.get(2)?, created_at: r.get(3)?, short_id: r.get(4)?, file: r.get(5)? })
            })
            .optional()?)
    }

    /// The row's own file in the project's folder, by the local id: the file it is marked downloaded with, or a
    /// result that is not checked yet (the worker's check reads that one).
    pub fn own_file(&self, id: i64) -> Result<Option<String>, DbError> {
        Ok(self
            .conn
            .prepare_cached("SELECT download_path FROM generations WHERE id = ?1 AND download_path IS NOT NULL")?
            .query_row([id], |r| r.get(0))
            .optional()?)
    }

    /// The reference with this content hash, as the laptop's store keeps it.
    pub fn stored_ref(&self, hash: Hash128) -> Result<Option<StoredRef>, DbError> {
        Ok(self
            .conn
            .prepare_cached("SELECT ext, kind, name, bytes, width, height, duration_ms, thumb_hash FROM ref_files WHERE hash = ?1")?
            .query_row([hash.0.as_slice()], |r| {
                let thumb: Option<Vec<u8>> = r.get(7)?;
                Ok(StoredRef {
                    ext: r.get(0)?,
                    kind: r.get(1)?,
                    name: r.get(2)?,
                    bytes: r.get(3)?,
                    width: r.get(4)?,
                    height: r.get(5)?,
                    duration_ms: r.get(6)?,
                    thumb: thumb.and_then(|b| <[u8; 16]>::try_from(b.as_slice()).ok()).map(Hash128),
                })
            })
            .optional()?)
    }

    /// The small picture of a take is in the laptop's store: its row shows it at once (the server's copy of the row
    /// names the same hash later, and is then not fetched). Returns the row's project.
    pub fn set_own_poster(&self, id: i64, poster: Hash128, thumbhash: Option<&[u8]>) -> Result<Option<i64>, DbError> {
        Ok(self
            .conn
            .prepare_cached(
                "UPDATE generations SET poster_hash = ?2, remote_poster = NULL, thumbhash = COALESCE(?3, thumbhash) WHERE id = ?1 RETURNING project_id",
            )?
            .query_row(params![id, poster.0.as_slice(), thumbhash], |r| r.get(0))
            .optional()?)
    }

    /// The server ids of this person's own takes that are still in the making (every active state) and that the
    /// server has: the rows the laptop's worker may have to go on with.
    pub fn own_active_count(&self) -> Result<i64, DbError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM generations WHERE state IN (0, 1, 5, 6, 7) AND removed = 0 AND server_id IS NOT NULL
                AND (made_by IS NULL
                  OR made_by = COALESCE((SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account'), made_by))",
            [],
            |r| r.get(0),
        )?)
    }
}
