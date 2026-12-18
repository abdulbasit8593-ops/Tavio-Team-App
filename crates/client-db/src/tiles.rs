use crate::fts::match_expr;
use crate::schema::{Db, DbError};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{params_from_iter, Row as SqlRow};
use serde::Deserialize;
use takes_core::tile::{
    aspect_of, encode_tiles, TileRecord, FLAG_AUDIO, FLAG_DOWNLOADED, FLAG_ELSEWHERE, FLAG_IN_DRIVE, FLAG_POSTER, FLAG_PREVIEW, FLAG_PROXY, FLAG_WAITING,
    REASON_NONE, REASON_OTHER, REASON_CANCELLED, REASON_REAL_PERSON, REASON_REFUSED, REASON_TIMED_OUT,
};
use takes_core::types::{Hash128, Status};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Filter {
    pub query: String,
    pub since: Option<i64>,
    pub hide_failed: bool,
    pub downloaded_only: bool,
    /// "Removed by me": the items this person removed from their gallery, instead of the ones that are in it.
    #[serde(default)]
    pub removed_only: bool,
}

impl Db {
    /// The project's videos as one tile-index blob, newest first.
    pub fn tile_index(&self, project_id: i64, f: &Filter) -> Result<Vec<u8>, DbError> {
        self.tiles(project_id, f, None)
    }

    /// The asked ids that are in the project and pass the filter, as one tile-index blob, newest first.
    pub fn tiles_for(&self, project_id: i64, f: &Filter, ids: &[i64]) -> Result<Vec<u8>, DbError> {
        if ids.is_empty() {
            return Ok(encode_tiles(&[]));
        }
        self.tiles(project_id, f, Some(ids))
    }

    fn tiles(&self, project_id: i64, f: &Filter, ids: Option<&[i64]>) -> Result<Vec<u8>, DbError> {
        let mut sql = String::from(
            "SELECT id, created_at, width, height, duration_ms, state, resolution, progress, has_audio, downloaded,
               poster_hash, preview_hash, proxy_hash, thumbhash, error_code, error_reason,
               downloaded = 1 AND download_path IS NOT NULL, waiting, file_where = 'laptop', drive_link IS NOT NULL
             FROM generations WHERE project_id = ?",
        );
        // the gallery holds what is not removed; "Removed by me" holds this person's own removed items (one that
        // another member of a shared project removed is hidden here too, but it is not theirs to put back)
        sql.push_str(if f.removed_only {
            " AND removed = 1 AND (made_by IS NULL
               OR made_by = COALESCE((SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account'), made_by))"
        } else {
            " AND removed = 0"
        });
        let mut args: Vec<Value> = vec![project_id.into()];
        if let Some(since) = f.since {
            sql.push_str(" AND created_at >= ?");
            args.push(since.into());
        }
        if f.hide_failed {
            sql.push_str(" AND state NOT IN (?, ?)");
            args.push(i64::from(Status::Failed as u8).into());
            args.push(i64::from(Status::Cancelled as u8).into());
        }
        if f.downloaded_only {
            sql.push_str(" AND downloaded = 1");
        }
        if let Some(m) = match_expr(&f.query) {
            sql.push_str(" AND id IN (SELECT rowid FROM generations_fts WHERE generations_fts MATCH ?)");
            args.push(m.into());
        }
        if let Some(ids) = ids {
            sql.push_str(" AND id IN (");
            sql.push_str(&vec!["?"; ids.len()].join(","));
            sql.push(')');
            args.extend(ids.iter().map(|&id| Value::from(id)));
        }
        sql.push_str(" ORDER BY created_at DESC, id DESC");

        let mut st = self.conn.prepare_cached(&sql)?;
        let records = st.query_map(params_from_iter(args), tile_of)?.collect::<Result<Vec<_>, _>>()?;
        Ok(encode_tiles(&records))
    }
}

/// Why a video failed, from its stored `error_code`; the one place that maps codes to reason bytes.
fn reason_of(state: u8, error_code: Option<&str>, error_reason: Option<&str>) -> u8 {
    if state == Status::Cancelled as u8 {
        return REASON_CANCELLED;
    }
    if state != Status::Failed as u8 {
        return REASON_NONE;
    }
    match error_code {
        Some("content_policy") if error_reason == Some("real_person") => REASON_REAL_PERSON,
        Some("content_policy") => REASON_REFUSED,
        Some("timeout") => REASON_TIMED_OUT,
        _ => REASON_OTHER,
    }
}

fn hash_of(r: &SqlRow, i: usize) -> rusqlite::Result<Option<Hash128>> {
    Ok(r.get_ref(i)?.as_blob_or_null()?.and_then(|b| <[u8; 16]>::try_from(b).ok()).map(Hash128))
}

/// A number column read without failing the whole index: an integer as stored, a real truncated, anything else `None`.
fn int_of(r: &SqlRow, i: usize) -> rusqlite::Result<Option<i64>> {
    Ok(match r.get_ref(i)? {
        ValueRef::Integer(n) => Some(n),
        ValueRef::Real(f) => Some(f as i64),
        _ => None,
    })
}

/// A flag column: on when it holds a non-zero number, off for zero or anything that is not a number.
fn flag_of(r: &SqlRow, i: usize) -> rusqlite::Result<bool> {
    Ok(match r.get_ref(i)? {
        ValueRef::Integer(n) => n != 0,
        ValueRef::Real(f) => f != 0.0,
        _ => false,
    })
}

fn tile_of(r: &SqlRow) -> rusqlite::Result<TileRecord> {
    let poster = hash_of(r, 10)?;
    let preview = hash_of(r, 11)?;
    let proxy = hash_of(r, 12)?;
    let mut flags = 0;
    if flag_of(r, 9)? {
        flags |= FLAG_DOWNLOADED;
    }
    if flag_of(r, 8)? {
        flags |= FLAG_AUDIO;
    }
    if poster.is_some() {
        flags |= FLAG_POSTER;
    }
    if preview.is_some() {
        flags |= FLAG_PREVIEW;
    }
    if proxy.is_some() {
        flags |= FLAG_PROXY;
    }
    // An item whose own file is on this laptop plays from that file (under the pointer and in the viewer): the tile
    // says so with the same two marks an item with a preview and a playable copy has.
    let here = flag_of(r, 16)?;
    if here {
        flags |= FLAG_PREVIEW | FLAG_PROXY;
    }
    if flag_of(r, 17)? {
        flags |= FLAG_WAITING;
    }
    // An unknown status or quality reads as 255 ("unknown"); progress is clamped to 0-100 (not a number: 0).
    let byte = |i: usize| -> rusqlite::Result<u8> { Ok(int_of(r, i)?.and_then(|n| u8::try_from(n).ok()).unwrap_or(u8::MAX)) };
    let state = byte(5)?;
    let resolution = byte(6)?;
    // A finished item whose full file is on the laptop that made it, and that laptop is not this one: the tile says
    // where it is, and whether its maker also sent it to their Google Drive.
    if state == Status::Done as u8 && !here && flag_of(r, 18)? {
        flags |= FLAG_ELSEWHERE;
        if flag_of(r, 19)? {
            flags |= FLAG_IN_DRIVE;
        }
    }
    let error_code: Option<String> = r.get(14)?;
    let error_reason: Option<String> = r.get(15)?;
    Ok(TileRecord {
        id: r.get::<_, i64>(0)? as u32,
        created_at: r.get::<_, i64>(1)? as u32,
        aspect: aspect_of(r.get(2)?, r.get(3)?),
        duration_ds: (r.get::<_, i64>(4)? / 100).clamp(0, 65_535) as u16,
        status: state,
        flags,
        resolution,
        progress: int_of(r, 7)?.unwrap_or(0).clamp(0, 100) as u8,
        reason: reason_of(state, error_code.as_deref(), error_reason.as_deref()),
        poster: poster.unwrap_or(Hash128([0; 16])),
        thumbhash: r.get_ref(13)?.as_blob_or_null()?.map(<[u8]>::to_vec).unwrap_or_default(),
    })
}
