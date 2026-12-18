use crate::schema::{Db, DbError};
use rusqlite::params;
use takes_core::types::{Hash128, Resolution, Status};

pub struct NewProject {
    pub name: String,
    pub archived: bool,
    pub created_at: i64,
    pub opened_at: i64,
}

pub struct NewGeneration {
    pub project_id: i64,
    pub created_at: i64,
    pub status: Status,
    pub progress: u8,
    pub mode: String,
    pub prompt: String,
    pub params_json: String,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub resolution: Resolution,
    pub has_audio: bool,
    pub downloaded: bool,
    pub error_code: Option<String>,
    pub error_reason: Option<String>,
    pub poster: Option<Hash128>,
    pub preview: Option<Hash128>,
    pub proxy: Option<Hash128>,
    pub thumbhash: Option<Vec<u8>>,
    pub model: String,
    pub refs: Vec<(String, i64)>,
}

fn hash_bytes(h: &Option<Hash128>) -> Option<&[u8]> {
    h.as_ref().map(|h| h.0.as_slice())
}

impl Db {
    pub fn insert_project(&self, p: &NewProject) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO projects(name, archived, created_at, opened_at) VALUES (?1, ?2, ?3, ?4)",
            params![p.name, p.archived, p.created_at, p.opened_at],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// All rows in one transaction.
    pub fn insert_generations(&mut self, rows: &[NewGeneration]) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare(
                "INSERT INTO generations(project_id, created_at, state, progress, mode, prompt, params,
                   width, height, duration_ms, resolution, has_audio, downloaded, error_code, error_reason,
                   poster_hash, preview_hash, proxy_hash, thumbhash, model)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            )?;
            for g in rows {
                st.execute(params![
                    g.project_id,
                    g.created_at,
                    g.status as u8,
                    g.progress,
                    g.mode,
                    g.prompt,
                    g.params_json,
                    g.width,
                    g.height,
                    g.duration_ms,
                    g.resolution as u8,
                    g.has_audio,
                    g.downloaded,
                    g.error_code,
                    g.error_reason,
                    hash_bytes(&g.poster),
                    hash_bytes(&g.preview),
                    hash_bytes(&g.proxy),
                    g.thumbhash,
                    g.model,
                ])?;
                crate::refs::insert_refs(&tx, tx.last_insert_rowid(), &g.refs)?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
