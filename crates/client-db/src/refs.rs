use crate::rows::hash_hex;
use crate::schema::{Db, DbError};
use rusqlite::{params, Connection};
use serde::Serialize;
use takes_core::types::{Hash128, RefKind};

pub struct NewRefFile {
    pub hash: Hash128,
    pub kind: RefKind,
    pub ext: String,
    pub name: String,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub thumb: Option<Hash128>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RefFile {
    pub id: i64,
    pub hash: String,
    pub kind: String,
    pub ext: String,
    pub name: String,
    pub bytes: i64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub thumb: Option<String>,
    /// The full file is in this laptop's own store. False for a reference that came with another person's take (or
    /// from another laptop): only its small picture is here. The app core fills this in (`Core::rows`).
    pub here: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RefUse {
    pub role: String,
    pub ord: u32,
    pub file: RefFile,
}

/// Reads the ten `ref_files` columns starting at `at`: id, hash, kind, ext, name, bytes, width, height, duration_ms, thumb_hash.
fn file_at(r: &rusqlite::Row, at: usize) -> rusqlite::Result<RefFile> {
    Ok(RefFile {
        id: r.get(at)?,
        hash: hash_hex(r.get(at + 1)?).unwrap_or_default(),
        kind: r.get(at + 2)?,
        ext: r.get(at + 3)?,
        name: r.get(at + 4)?,
        bytes: r.get(at + 5)?,
        width: r.get(at + 6)?,
        height: r.get(at + 7)?,
        duration_ms: r.get(at + 8)?,
        thumb: hash_hex(r.get(at + 9)?),
        here: true,
    })
}

/// Stores the (role, file) pairs of a generation; `ord` counts from 0 within a role, in the order given.
pub(crate) fn insert_refs(conn: &Connection, generation_id: i64, refs: &[(String, i64)]) -> Result<(), DbError> {
    let mut st = conn.prepare_cached("INSERT INTO generation_refs(generation_id, role, ord, ref_id) VALUES (?1, ?2, ?3, ?4)")?;
    let mut counts: Vec<(&str, u32)> = Vec::new();
    for (role, ref_id) in refs {
        let ord = match counts.iter_mut().find(|(r, _)| *r == role.as_str()) {
            Some((_, n)) => {
                *n += 1;
                *n - 1
            }
            None => {
                counts.push((role.as_str(), 1));
                0
            }
        };
        st.execute(params![generation_id, role, ord, ref_id])?;
    }
    Ok(())
}

/// Order: source, start, end, image, video, audio; then ord.
pub(crate) fn load_refs(conn: &Connection, generation_id: i64) -> Result<Vec<RefUse>, DbError> {
    let mut st = conn.prepare_cached(
        "SELECT g.role, g.ord, f.id, f.hash, f.kind, f.ext, f.name, f.bytes, f.width, f.height, f.duration_ms, f.thumb_hash
         FROM generation_refs g JOIN ref_files f ON f.id = g.ref_id WHERE g.generation_id = ?1
         ORDER BY CASE g.role WHEN 'source' THEN 0 WHEN 'start' THEN 1 WHEN 'end' THEN 2 WHEN 'image' THEN 3
                              WHEN 'video' THEN 4 WHEN 'audio' THEN 5 ELSE 6 END, g.ord",
    )?;
    let out = st
        .query_map([generation_id], |r| Ok(RefUse { role: r.get(0)?, ord: r.get(1)?, file: file_at(r, 2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

impl Db {
    /// The existing id when the hash is known.
    pub fn upsert_ref_file(&self, f: &NewRefFile) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO ref_files(hash, kind, ext, name, bytes, width, height, duration_ms, thumb_hash, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(hash) DO NOTHING",
            params![
                f.hash.0.as_slice(),
                f.kind.as_str(),
                f.ext,
                f.name,
                f.bytes as i64,
                f.width,
                f.height,
                f.duration_ms,
                f.thumb.as_ref().map(|h| h.0.as_slice()),
                f.created_at
            ],
        )?;
        Ok(self.conn.query_row("SELECT id FROM ref_files WHERE hash = ?1", [f.hash.0.as_slice()], |r| r.get(0))?)
    }

    pub fn set_ref_probe(&self, id: i64, width: u32, height: u32, duration_ms: u32, thumb: Option<Hash128>) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE ref_files SET width = ?2, height = ?3, duration_ms = ?4, thumb_hash = ?5 WHERE id = ?1",
            params![id, width, height, duration_ms, thumb.as_ref().map(|h| h.0.as_slice())],
        )?;
        Ok(())
    }

    /// In the asked order; unknown ids are skipped.
    pub fn ref_files(&self, ids: &[i64]) -> Result<Vec<RefFile>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, hash, kind, ext, name, bytes, width, height, duration_ms, thumb_hash FROM ref_files WHERE id = ?1",
        )?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            match st.query_row([id], |r| file_at(r, 0)) {
                Ok(f) => out.push(f),
                Err(rusqlite::Error::QueryReturnedNoRows) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(out)
    }
}
