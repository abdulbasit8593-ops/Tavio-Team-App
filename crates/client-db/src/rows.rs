use crate::refs::{load_refs, RefUse};
use crate::schema::{Db, DbError};
use serde::Serialize;
use takes_core::types::Hash128;

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub id: i64,
    pub project_id: i64,
    pub created_at: i64,
    pub status: u8,
    pub progress: u8,
    pub mode: String,
    pub prompt: String,
    pub params_json: String,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub resolution: u8,
    pub has_audio: bool,
    pub downloaded: bool,
    pub error_code: Option<String>,
    pub error_reason: Option<String>,
    pub poster: Option<String>,
    pub preview: Option<String>,
    pub proxy: Option<String>,
    pub model: String,
    pub download_path: Option<String>,
    /// The original is in the team's Drive archive.
    pub archived: bool,
    /// False for a generation another person made (in a shared project).
    pub mine: bool,
    /// Who made it, when the team server said so.
    pub made_by_name: Option<String>,
    /// It was removed from the gallery ("Remove from my gallery"): its maker finds it under "Removed by me".
    pub removed: bool,
    /// The item's own file on this laptop, as the `media` scheme names it (`own/<id>.<ext>`): the file the row is
    /// marked downloaded with. `None` when this laptop has no file of it.
    pub own_file: Option<String>,
    /// That file is no longer where it was saved (moved or deleted). The app core fills this in (`Core::rows`).
    pub file_gone: bool,
    /// Where the full file is, as the team server says it: `laptop` (on its maker's laptop), `drive`, or `None` for
    /// an older item whose files the server still has.
    pub file_where: Option<String>,
    /// For `laptop`: the device the file is on. For the app core only (`Core::rows`); the web view is told what it
    /// means, not the id.
    #[serde(skip)]
    pub file_device: Option<String>,
    /// The take waits for its maker's laptop: the app there is closed or offline (the team server says so).
    pub waiting: bool,
    /// The link of the file's copy in the team's Google Drive, once its maker sent it there ("In Drive"); `None`
    /// when it is not in Drive.
    pub drive_link: Option<String>,
    /// Anyone who has that link can open it ("Open in Drive"). False: it opens only for someone signed in to the
    /// company's Google account, and the app shows the plain words "In Drive".
    pub drive_open: bool,
    pub refs: Vec<RefUse>,
}

/// `own/<id>.<ext>` for a saved file whose name ends in a type the `media` scheme serves.
fn own_name(id: i64, downloaded: bool, path: Option<&str>) -> Option<String> {
    let path = path.filter(|_| downloaded)?;
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    matches!(ext.as_str(), "mp4" | "png" | "jpg" | "webp").then(|| format!("own/{id}.{ext}"))
}

pub(crate) fn hash_hex(b: Option<Vec<u8>>) -> Option<String> {
    b.and_then(|b| <[u8; 16]>::try_from(b.as_slice()).ok()).map(|h| Hash128(h).to_hex())
}

impl Db {
    /// Rows in the order asked; unknown ids are skipped.
    pub fn rows(&self, ids: &[i64]) -> Result<Vec<Row>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, project_id, created_at, state, progress, mode, prompt, params, width, height, duration_ms,
               resolution, has_audio, downloaded, error_code, error_reason, poster_hash, preview_hash, proxy_hash,
               model, download_path, archived,
               made_by IS NULL
                 OR made_by = COALESCE((SELECT substr(v, instr(v, '|') + 1) FROM sync_state WHERE k = 'account'), made_by),
               made_by_name, removed, file_where, waiting, file_device, drive_link, drive_open
             FROM generations WHERE id = ?1",
        )?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let found = st.query_row([id], |r| {
                Ok(Row {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    created_at: r.get(2)?,
                    status: r.get(3)?,
                    progress: r.get(4)?,
                    mode: r.get(5)?,
                    prompt: r.get(6)?,
                    params_json: r.get(7)?,
                    width: r.get(8)?,
                    height: r.get(9)?,
                    duration_ms: r.get(10)?,
                    resolution: r.get(11)?,
                    has_audio: r.get(12)?,
                    downloaded: r.get(13)?,
                    error_code: r.get(14)?,
                    error_reason: r.get(15)?,
                    poster: hash_hex(r.get(16)?),
                    preview: hash_hex(r.get(17)?),
                    proxy: hash_hex(r.get(18)?),
                    model: r.get(19)?,
                    download_path: r.get(20)?,
                    archived: r.get(21)?,
                    mine: r.get(22)?,
                    made_by_name: r.get(23)?,
                    removed: r.get(24)?,
                    own_file: None,
                    file_gone: false,
                    file_where: r.get(25)?,
                    waiting: r.get(26)?,
                    file_device: r.get(27)?,
                    drive_link: r.get(28)?,
                    drive_open: r.get(29)?,
                    refs: Vec::new(),
                })
            });
            match found {
                Ok(mut row) => {
                    row.own_file = own_name(row.id, row.downloaded, row.download_path.as_deref());
                    row.refs = load_refs(&self.conn, row.id)?;
                    out.push(row);
                }
                Err(rusqlite::Error::QueryReturnedNoRows) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(out)
    }
}
