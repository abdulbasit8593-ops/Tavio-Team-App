//! What the laptop keeps of the team server: the account it belongs to, the pull cursor, the server's changes applied to the
//! local rows, the outbox rule, and the posters still to fetch.

use crate::schema::{Db, DbError};
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use takes_core::types::{ref_ext, Hash128, Status};
use takes_core::wire::{Changes, GenerationView, ProjectView, RefView};

const ANOTHER_ACCOUNT: &str = "This database belongs to another account.";
const SIGN_IN_FIRST: &str = "Sign in first.";
/// The name a project gets when one of its videos arrives before the project itself.
const PLACEHOLDER_NAME: &str = "Project";

/// What one page of changes touched.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    /// (local project id, local ids ascending), projects ascending; only rows the page really changed.
    pub gens: Vec<(i64, Vec<i64>)>,
    pub projects_changed: bool,
    /// The page brought a project that was shared with this person after its generations were made: the cursor went
    /// back to 0, and the caller pulls again from the start (see `apply_changes`).
    pub restart: bool,
}

/// What `mark_sent` did with the server's answer to a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    pub project_id: i64,
    pub id: i64,
    /// The editor cancelled the request here while it was on its way: the row stayed cancelled (only the server id was
    /// stored), and the server's copy still has to be cancelled (marked until the server answers: `cancels_due`).
    pub cancelled_here: bool,
}

/// A queued request that may be sent now.
#[derive(Clone, Debug)]
pub struct OutboxJob {
    pub generation_id: i64,
    pub client_key: String,
    pub created_at: i64,
    pub project_id: i64,
    pub project_server_id: Option<String>,
    pub project_name: String,
    pub model: String,
    pub mode: String,
    pub prompt: String,
    pub params_json: String,
    /// In role order (source, start, end, image, video, audio), then ord.
    pub refs: Vec<OutboxRef>,
    /// Rounds that tried it and failed in a way that was its own (`bump_tries`).
    pub tries: i64,
}

#[derive(Clone, Debug)]
pub struct OutboxRef {
    pub ref_id: i64,
    pub role: String,
    /// Hex of the file's hash, as the server names it.
    pub hash: String,
    pub ext: String,
    pub name: String,
    /// The server already holds the file (uploaded or claimed by this laptop, or seen in a change).
    pub uploaded: bool,
}

/// What applying one view did to the local row.
struct Outcome {
    project_id: i64,
    id: i64,
    /// The project the row was in before, when the view moved it.
    moved_from: Option<i64>,
    changed: bool,
    /// The row is new here, or the view is a later version of it than the one stored (a higher `seq`).
    newer: bool,
}

fn state_get_on(conn: &Connection, k: &str) -> Result<Option<String>, DbError> {
    Ok(conn.prepare_cached("SELECT v FROM sync_state WHERE k = ?1")?.query_row([k], |r| r.get(0)).optional()?)
}

fn state_set_on(conn: &Connection, k: &str, v: &str) -> Result<(), DbError> {
    conn.prepare_cached("INSERT INTO sync_state(k, v) VALUES (?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v")?
        .execute([k, v])?;
    Ok(())
}

/// `first_sign_in_at`, or `None` before the database is bound to an account.
fn first_sign_in_on(conn: &Connection) -> Result<Option<i64>, DbError> {
    Ok(state_get_on(conn, "first_sign_in_at")?.and_then(|v| v.parse().ok()))
}

/// A hash the server sent as hex; anything else is treated as no hash.
fn hex_hash(s: Option<&str>) -> Option<Hash128> {
    s.and_then(Hash128::from_hex)
}

/// A reference thumbnail hash: hex, or the 16 bytes as base64 (how the server writes `RefView.thumb`).
fn thumb_hash(s: Option<&str>) -> Option<Hash128> {
    let s = s?;
    if let Some(h) = Hash128::from_hex(s) {
        return Some(h);
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
    <[u8; 16]>::try_from(bytes.as_slice()).ok().map(Hash128)
}

fn blob(h: &Option<Hash128>) -> Option<&[u8]> {
    h.as_ref().map(|h| h.0.as_slice())
}

/// The local id of server project `server_id`; a project not known yet is added as a placeholder.
fn local_project(conn: &Connection, server_id: &str, created_at: i64, known: &mut HashMap<String, i64>) -> Result<i64, DbError> {
    if let Some(&id) = known.get(server_id) {
        return Ok(id);
    }
    let found: Option<i64> =
        conn.prepare_cached("SELECT id FROM projects WHERE server_id = ?1")?.query_row([server_id], |r| r.get(0)).optional()?;
    let id = match found {
        Some(id) => id,
        None => {
            conn.prepare_cached(
                "INSERT INTO projects(server_id, name, archived, created_at, opened_at) VALUES (?1, ?2, 0, ?3, ?3)",
            )?
            .execute(params![server_id, PLACEHOLDER_NAME, created_at])?;
            conn.last_insert_rowid()
        }
    };
    known.insert(server_id.to_string(), id);
    Ok(id)
}

/// Writes the project as the server sent it. The answer's second part is true when the view carries a `joined` number
/// this database has not stored: the project was shared with this person (again), and its older generations were
/// never pulled here.
fn upsert_project_on(conn: &Connection, p: &ProjectView, known: &mut HashMap<String, i64>) -> Result<(i64, bool), DbError> {
    let found: Option<(i64, i64)> = conn
        .prepare_cached("SELECT id, joined FROM projects WHERE server_id = ?1")?
        .query_row([&p.id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    // who made it: an empty id or name (a server that does not say) leaves what is stored; so does an empty access.
    // A project the server sends is this person's own or shared with them: the "gone" flag is cleared.
    let id = match found {
        Some((id, _)) => {
            conn.prepare_cached(
                "UPDATE projects SET name = ?2, archived = ?3, created_by = COALESCE(NULLIF(?4, ''), created_by),
                        owner_name = COALESCE(NULLIF(?5, ''), owner_name), access = COALESCE(NULLIF(?6, ''), access),
                        joined = ?7, shared_with = ?8, gone = 0
                  WHERE id = ?1",
            )?
            .execute(params![id, p.name, p.archived, p.created_by, p.owner_name, p.access, p.joined, p.shared_with])?;
            id
        }
        None => {
            conn.prepare_cached(
                "INSERT INTO projects(server_id, name, archived, created_at, opened_at, created_by, owner_name, access, joined, shared_with)
                 VALUES (?1, ?2, ?3, ?4, ?4, NULLIF(?5, ''), NULLIF(?6, ''), NULLIF(?7, ''), ?8, ?9)",
            )?
            .execute(params![p.id, p.name, p.archived, p.created_at, p.created_by, p.owner_name, p.access, p.joined, p.shared_with])?;
            conn.last_insert_rowid()
        }
    };
    // its folder in the team's Google Drive, as the server's list of one (none: NULL)
    let drive = if p.drive.is_empty() { None } else { serde_json::to_string(&p.drive).ok() };
    conn.prepare_cached("UPDATE projects SET drive = ?2 WHERE id = ?1 AND drive IS NOT ?2")?.execute(params![id, drive])?;
    known.insert(p.id.clone(), id);
    let newly_joined = p.joined > 0 && found.is_none_or(|(_, joined)| joined != p.joined);
    Ok((id, newly_joined))
}

/// Upserts each reference file (the server holds it: `uploaded = 1`) and replaces the row's references when they differ.
/// A reference whose hash is not hex, or whose extension is not one `ref_ext` knows (it becomes part of a file name in
/// the local store), is skipped.
fn sync_refs(conn: &Connection, generation_id: i64, refs: &[RefView], created_at: i64) -> Result<(), DbError> {
    let mut want: Vec<(String, u32, i64)> = Vec::with_capacity(refs.len());
    if !refs.is_empty() {
        let mut up = conn.prepare_cached(
            "INSERT INTO ref_files(hash, kind, ext, name, bytes, width, height, duration_ms, thumb_hash, created_at, uploaded)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1)
             ON CONFLICT(hash) DO UPDATE SET uploaded = 1, thumb_hash = COALESCE(excluded.thumb_hash, ref_files.thumb_hash)
             RETURNING id",
        )?;
        for r in refs {
            let Some(hash) = Hash128::from_hex(&r.hash) else { continue };
            if ref_ext(&r.ext).is_none() {
                continue;
            }
            let thumb = thumb_hash(r.thumb.as_deref());
            let id: i64 = up.query_row(
                params![
                    hash.0.as_slice(),
                    r.kind,
                    r.ext,
                    r.name,
                    r.bytes,
                    r.width,
                    r.height,
                    r.duration_ms,
                    blob(&thumb),
                    created_at
                ],
                |row| row.get(0),
            )?;
            want.push((r.role.clone(), r.ord, id));
        }
    }
    // The stored order of a WITHOUT ROWID table: role then ord, byte-wise, as `String` sorts.
    want.sort();
    want.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let have: Vec<(String, u32, i64)> = conn
        .prepare_cached("SELECT role, ord, ref_id FROM generation_refs WHERE generation_id = ?1 ORDER BY role, ord")?
        .query_map([generation_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    if have != want {
        conn.prepare_cached("DELETE FROM generation_refs WHERE generation_id = ?1")?.execute([generation_id])?;
        let mut ins = conn.prepare_cached("INSERT INTO generation_refs(generation_id, role, ord, ref_id) VALUES (?1, ?2, ?3, ?4)")?;
        for (role, ord, ref_id) in &want {
            ins.execute(params![generation_id, role, ord, ref_id])?;
        }
    }
    Ok(())
}

/// The rules of `apply_generation`, inside the caller's transaction.
fn apply_on(conn: &Connection, g: &GenerationView, known: &mut HashMap<String, i64>) -> Result<Outcome, DbError> {
    // (id, project, seq, poster_hash, found by client_key, the server's copy is still to be cancelled)
    type Found = (i64, i64, i64, Option<Vec<u8>>, bool, bool);
    let mut found: Option<Found> = conn
        .prepare_cached(
            "SELECT id, project_id, seq, poster_hash,
                    EXISTS(SELECT 1 FROM outbox WHERE generation_id = generations.id AND cancel_pending = 1)
             FROM generations WHERE server_id = ?1",
        )?
        .query_row([&g.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, false, r.get(4)?)))
        .optional()?;
    if found.is_none() && !g.client_key.is_empty() {
        found = conn
            .prepare_cached(
                "SELECT id, project_id, seq, poster_hash,
                        EXISTS(SELECT 1 FROM outbox WHERE generation_id = generations.id AND cancel_pending = 1)
                 FROM generations WHERE client_key = ?1",
            )?
            .query_row([&g.client_key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, true, r.get(4)?)))
            .optional()?;
    }
    if let Some((id, old_project, seq, ..)) = &found {
        // Newer or equal wins: a row's seq may run ahead of the page cursor (Q22).
        if g.seq < *seq {
            return Ok(Outcome { project_id: *old_project, id: *id, moved_from: None, changed: false, newer: false });
        }
    }
    let newer = found.as_ref().is_none_or(|(_, _, seq, ..)| g.seq > *seq);

    let project_id = local_project(conn, &g.project_id, g.created_at, known)?;
    let poster = hex_hash(g.poster.as_deref());
    let preview = hex_hash(g.preview.as_deref());
    let proxy = hex_hash(g.proxy.as_deref());
    let thumbhash = g
        .thumbhash
        .as_deref()
        .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
        .filter(|b| !b.is_empty());
    let params_json = serde_json::to_string(&g.params).map_err(|e| DbError::Other(e.to_string()))?;
    let progress = g.progress.min(100);

    let outcome = match found {
        Some((id, old_project, _, poster_hash, by_key, cancel_pending)) => {
            // The poster is written only once the file is in the local store (`poster_arrived`).
            let have_poster = poster_hash.as_deref().and_then(|b| <[u8; 16]>::try_from(b).ok()).map(Hash128);
            let remote = if poster.is_some() && poster == have_poster { None } else { poster };
            // The editor cancelled it here and the server has not answered about that cancel yet: the server's queued
            // row is older news than the cancel and does not undo it. Any other state is shown as the server has it.
            let state = if cancel_pending && g.state == Status::Queued as u8 { Status::Cancelled as u8 } else { g.state };
            conn.prepare_cached(
                "UPDATE generations SET server_id = ?2, project_id = ?3, created_at = ?4, state = ?5, progress = ?6, mode = ?7,
                   model = ?8, params = ?9, width = ?10, height = ?11, duration_ms = ?12, resolution = ?13, has_audio = ?14,
                   error_code = ?15, error_reason = ?16, preview_hash = ?17, proxy_hash = ?18, thumbhash = ?19,
                   remote_poster = ?20, seq = ?21, made_by = COALESCE(NULLIF(?22, ''), made_by),
                   made_by_name = COALESCE(NULLIF(?23, ''), made_by_name)
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                g.id,
                project_id,
                g.created_at,
                state,
                progress,
                g.mode,
                g.model,
                params_json,
                g.width,
                g.height,
                g.duration_ms,
                g.resolution,
                g.has_audio,
                g.error_code,
                g.error_reason,
                blob(&preview),
                blob(&proxy),
                thumbhash,
                blob(&remote),
                g.seq,
                g.made_by,
                g.made_by_name
            ])?;
            // Only a new prompt touches the column, so the search index is rewritten only when the words changed.
            conn.prepare_cached("UPDATE generations SET prompt = ?2 WHERE id = ?1 AND prompt IS NOT ?2")?.execute(params![id, g.prompt])?;
            if by_key {
                conn.prepare_cached(
                    "UPDATE outbox SET sent_at = CAST(strftime('%s', 'now') AS INTEGER) WHERE generation_id = ?1 AND sent_at IS NULL",
                )?
                .execute([id])?;
            }
            Outcome { project_id, id, moved_from: (old_project != project_id).then_some(old_project), changed: true, newer }
        }
        None => {
            // `client_key` stays NULL: it only dedupes requests on the server (Q23); this laptop did not make the row.
            conn.prepare_cached(
                "INSERT INTO generations(server_id, project_id, created_at, state, progress, mode, prompt, params, width, height,
                   duration_ms, resolution, has_audio, error_code, error_reason, preview_hash, proxy_hash, thumbhash, model,
                   remote_poster, seq, made_by, made_by_name)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21,
                         NULLIF(?22, ''), NULLIF(?23, ''))",
            )?
            .execute(params![
                g.id,
                project_id,
                g.created_at,
                g.state,
                progress,
                g.mode,
                g.prompt,
                params_json,
                g.width,
                g.height,
                g.duration_ms,
                g.resolution,
                g.has_audio,
                g.error_code,
                g.error_reason,
                blob(&preview),
                blob(&proxy),
                thumbhash,
                g.model,
                blob(&poster),
                g.seq,
                g.made_by,
                g.made_by_name
            ])?;
            Outcome { project_id, id: conn.last_insert_rowid(), moved_from: None, changed: true, newer }
        }
    };
    // whether the original is in the team's Drive archive (never where)
    conn.prepare_cached("UPDATE generations SET archived = ?2 WHERE id = ?1 AND archived IS NOT ?2")?.execute(params![outcome.id, g.archived])?;
    // where the full file is (`laptop`, `server`, `drive`; none while there is no file), and whether the take waits
    // for its maker's laptop
    let place = g.file.as_ref().map(|f| f.place.as_str()).filter(|p| !p.is_empty());
    let device = g.file.as_ref().map(|f| f.device.as_str()).filter(|d| !d.is_empty());
    // the link of the file's copy in the team's Google Drive ("In Drive"), once its maker sent it there, and whether
    // anyone who has the link can open it
    let drive = g.file.as_ref().and_then(|f| f.drive.as_deref()).filter(|l| !l.is_empty());
    let drive_open = g.file.as_ref().is_none_or(|f| f.drive_open);
    conn.prepare_cached(
        "UPDATE generations SET file_where = ?2, waiting = ?3, file_device = ?4, drive_link = ?5, drive_open = ?6
          WHERE id = ?1 AND (file_where IS NOT ?2 OR waiting IS NOT ?3 OR file_device IS NOT ?4 OR drive_link IS NOT ?5 OR drive_open IS NOT ?6)",
    )?
    .execute(params![outcome.id, place, g.waiting, device, drive, drive_open])?;
    // the server's short id, which its Drive archive files carry and a download is named with (an empty one is none)
    conn.prepare_cached("UPDATE generations SET short_id = NULLIF(?2, '') WHERE id = ?1 AND short_id IS NOT NULLIF(?2, '')")?
        .execute(params![outcome.id, g.short_id])?;
    // Google Flow's own ids of the take's file, as its maker's laptop reported them: with them this laptop can ask
    // its own helper for the file in a bigger size. A row that has none keeps what it has (this laptop's own).
    if let (Some(project), Some(media)) = (g.flow_project.as_deref().filter(|t| !t.is_empty()), g.flow_media.as_deref().filter(|t| !t.is_empty())) {
        conn.prepare_cached("UPDATE generations SET flow_project = ?2, flow_media = ?3 WHERE id = ?1 AND (flow_project IS NOT ?2 OR flow_media IS NOT ?3)")?
            .execute(params![outcome.id, project, media])?;
    }
    sync_refs(conn, outcome.id, &g.refs, g.created_at)?;
    Ok(outcome)
}

/// Seconds a request waits after its `tries`-th failure of its own: 10, 20, 40, 80, 160, then 300.
pub fn retry_wait_secs(tries: i64) -> i64 {
    (5i64 << tries.clamp(0, 20)).min(300)
}

impl Db {
    pub fn state_get(&self, k: &str) -> Result<Option<String>, DbError> {
        state_get_on(&self.conn, k)
    }

    pub fn state_set(&self, k: &str, v: &str) -> Result<(), DbError> {
        state_set_on(&self.conn, k, v)
    }

    /// The server seq this laptop has pulled up to; 0 before the first page.
    pub fn cursor(&self) -> Result<i64, DbError> {
        Ok(self.state_get("cursor")?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    /// The first call binds the database to `account` (`<server origin>|<user id>`) and records `first_sign_in_at = now`;
    /// the same account again changes nothing; any other account is refused.
    pub fn bind_account(&mut self, account: &str, now: i64) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        match state_get_on(&tx, "account")? {
            Some(a) if a == account => {}
            Some(_) => return Err(DbError::Invalid(ANOTHER_ACCOUNT)),
            None => {
                state_set_on(&tx, "account", account)?;
                state_set_on(&tx, "first_sign_in_at", &now.to_string())?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// One page in one transaction: projects, then generations, then the generations that were removed from the
    /// gallery, then the projects that are no longer shared with this person (they leave every list; nothing is
    /// deleted), then `cursor = c.cursor` (never a row's seq).
    ///
    /// The `removed` flag follows the server: a row among `generations` that is a later version than the one stored
    /// is in the gallery (a removed one that was put back comes this way); a row among `removed` is this person's own
    /// removed one (kept whole, for "Removed by me"); an id among `hidden` is another person's removed one. A row of
    /// the same version leaves the flag alone, so a page read before a remove made on this computer cannot undo it
    /// (a server that does not tell removals never sends a removed row again).
    ///
    /// A project that was shared with this person later: its older generations have a `seq` below this database's
    /// cursor, so no later page would ever bring them. When a page asked above 0 brings a project with a `joined`
    /// number that is not stored yet, the cursor is set back to 0 instead (`Applied.restart`): the pages from 0 hold
    /// every generation of every project this person is in, and rows already here are simply written again. The number
    /// is stored with the project in this same transaction, so this happens once per share.
    pub fn apply_changes(&mut self, c: &Changes) -> Result<Applied, DbError> {
        let tx = self.conn.transaction()?;
        let asked_after: i64 = state_get_on(&tx, "cursor")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut known = HashMap::new();
        let mut newly_joined = false;
        for p in &c.projects {
            newly_joined |= upsert_project_on(&tx, p, &mut known)?.1;
        }
        let mut touched: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
        for g in &c.generations {
            let o = apply_on(&tx, g, &mut known)?;
            if o.changed {
                touched.entry(o.project_id).or_default().insert(o.id);
                if let Some(old) = o.moved_from {
                    touched.entry(old).or_default().insert(o.id);
                }
            }
            if o.newer {
                tx.prepare_cached("UPDATE generations SET removed = 0 WHERE id = ?1 AND removed <> 0")?.execute([o.id])?;
            }
        }
        for g in &c.removed {
            let o = apply_on(&tx, g, &mut known)?;
            if o.changed {
                tx.prepare_cached("UPDATE generations SET removed = 1 WHERE id = ?1 AND removed <> 1")?.execute([o.id])?;
                touched.entry(o.project_id).or_default().insert(o.id);
                if let Some(old) = o.moved_from {
                    touched.entry(old).or_default().insert(o.id);
                }
            }
        }
        for server_id in &c.hidden {
            let hit: Option<(i64, i64)> = tx
                .prepare_cached("UPDATE generations SET removed = 1 WHERE server_id = ?1 AND removed <> 1 RETURNING project_id, id")?
                .query_row([server_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            if let Some((project_id, id)) = hit {
                touched.entry(project_id).or_default().insert(id);
            }
        }
        let mut gone = false;
        for server_id in &c.gone {
            gone |= tx.prepare_cached("UPDATE projects SET gone = 1, joined = 0 WHERE server_id = ?1 AND gone = 0")?.execute([server_id])? > 0;
        }
        let restart = newly_joined && asked_after > 0;
        state_set_on(&tx, "cursor", &if restart { 0 } else { c.cursor }.to_string())?;
        tx.commit()?;
        Ok(Applied {
            gens: touched.into_iter().map(|(p, ids)| (p, ids.into_iter().collect())).collect(),
            projects_changed: !c.projects.is_empty() || gone,
            restart,
        })
    }

    /// Applies one view; returns (local project id, local id) of its row, also when the view was older and ignored.
    pub fn apply_generation(&mut self, g: &GenerationView) -> Result<(i64, i64), DbError> {
        let tx = self.conn.transaction()?;
        let o = apply_on(&tx, g, &mut HashMap::new())?;
        tx.commit()?;
        Ok((o.project_id, o.id))
    }

    /// Finds the project by `server_id` and sets its name and `archived`; a new one gets `opened_at = created_at`.
    pub fn upsert_project(&mut self, p: &ProjectView) -> Result<i64, DbError> {
        let tx = self.conn.transaction()?;
        let (id, _) = upsert_project_on(&tx, p, &mut HashMap::new())?;
        tx.commit()?;
        Ok(id)
    }

    /// Unsent requests still queued, made at or after the first sign-in or released by the pre-sign-in answer `send`;
    /// oldest first. Nothing before the database is bound to an account. Only requests whose `next_try_at` has come
    /// (`now`, unix seconds; a bumped request waits `retry_wait_secs`).
    pub fn outbox_ready(&self, now: i64) -> Result<Vec<OutboxJob>, DbError> {
        let Some(first) = first_sign_in_on(&self.conn)? else { return Ok(Vec::new()) };
        let released = self.state_get("presignin")?.as_deref() == Some("send");
        let mut st = self.conn.prepare_cached(
            "SELECT o.generation_id, g.client_key, g.created_at, g.project_id, p.server_id, p.name, g.model, g.mode, g.prompt, g.params,
                    o.tries
             FROM outbox o JOIN generations g ON g.id = o.generation_id JOIN projects p ON p.id = g.project_id
             WHERE o.sent_at IS NULL AND g.state = ?1 AND g.client_key IS NOT NULL AND (g.created_at >= ?2 OR ?3) AND o.next_try_at <= ?4
             ORDER BY o.created_at, o.id",
        )?;
        let mut jobs = st
            .query_map(params![Status::Queued as u8, first, released, now], |r| {
                Ok(OutboxJob {
                    generation_id: r.get(0)?,
                    client_key: r.get(1)?,
                    created_at: r.get(2)?,
                    project_id: r.get(3)?,
                    project_server_id: r.get(4)?,
                    project_name: r.get(5)?,
                    model: r.get(6)?,
                    mode: r.get(7)?,
                    prompt: r.get(8)?,
                    params_json: r.get(9)?,
                    refs: Vec::new(),
                    tries: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut refs = self.conn.prepare_cached(
            "SELECT g.ref_id, g.role, f.hash, f.ext, f.name, f.uploaded
             FROM generation_refs g JOIN ref_files f ON f.id = g.ref_id WHERE g.generation_id = ?1
             ORDER BY CASE g.role WHEN 'source' THEN 0 WHEN 'start' THEN 1 WHEN 'end' THEN 2 WHEN 'image' THEN 3
                                  WHEN 'video' THEN 4 WHEN 'audio' THEN 5 ELSE 6 END, g.ord",
        )?;
        for job in &mut jobs {
            job.refs = refs
                .query_map([job.generation_id], |r| {
                    let hash: Vec<u8> = r.get(2)?;
                    Ok(OutboxRef {
                        ref_id: r.get(0)?,
                        role: r.get(1)?,
                        hash: <[u8; 16]>::try_from(hash.as_slice()).map(|h| Hash128(h).to_hex()).unwrap_or_default(),
                        ext: r.get(3)?,
                        name: r.get(4)?,
                        uploaded: r.get(5)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
        }
        Ok(jobs)
    }

    /// Unsent queued requests made before the first sign-in, while the editor has not answered; else 0.
    pub fn presignin_count(&self) -> Result<i64, DbError> {
        let Some(first) = first_sign_in_on(&self.conn)? else { return Ok(0) };
        if self.state_get("presignin")?.is_some() {
            return Ok(0);
        }
        Ok(self.conn.prepare_cached(
            "SELECT COUNT(*) FROM outbox o JOIN generations g ON g.id = o.generation_id
             WHERE o.sent_at IS NULL AND g.state = ?1 AND g.created_at < ?2",
        )?
        .query_row(params![Status::Queued as u8, first], |r| r.get(0))?)
    }

    /// Stores the answer (`send` or `keep`). `keep` cancels those requests locally (state 4) and returns their
    /// (project id, id); `send` changes no row and returns nothing: `outbox_ready` lists them from now on.
    pub fn presignin_answer(&mut self, send: bool) -> Result<Vec<(i64, i64)>, DbError> {
        let tx = self.conn.transaction()?;
        let Some(first) = first_sign_in_on(&tx)? else { return Err(DbError::Invalid(SIGN_IN_FIRST)) };
        state_set_on(&tx, "presignin", if send { "send" } else { "keep" })?;
        let mut out = Vec::new();
        if !send {
            out = tx
                .prepare_cached(
                    "UPDATE generations SET state = ?1
                     WHERE state = ?2 AND created_at < ?3 AND id IN (SELECT generation_id FROM outbox WHERE sent_at IS NULL)
                     RETURNING project_id, id",
                )?
                .query_map(params![Status::Cancelled as u8, Status::Queued as u8, first], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<(i64, i64)>, _>>()?;
            out.sort_by_key(|&(_, id)| id);
        }
        tx.commit()?;
        Ok(out)
    }

    /// The server took the request: the row gets the server's id and the view, and its outbox entry is sent at `at`.
    /// When the editor cancelled the request here while it was on its way (the row is cancelled), the row keeps that
    /// state and only the server id is stored, with the mark that the server's copy is still to be cancelled (due at
    /// once, its tries counted afresh; `cancels_due`): `Sent.cancelled_here` tells the caller to cancel it now. When
    /// another local row already holds the view's server id, nothing is written and the request stays unsent.
    pub fn mark_sent(&mut self, generation_id: i64, g: &GenerationView, at: i64) -> Result<Sent, DbError> {
        let tx = self.conn.transaction()?;
        let holder: Option<i64> = tx
            .prepare_cached("SELECT id FROM generations WHERE server_id = ?1 AND id <> ?2")?
            .query_row(params![g.id, generation_id], |r| r.get(0))
            .optional()?;
        if let Some(other) = holder {
            return Err(DbError::Other(format!("server generation {} is already row {other}, not {generation_id}", g.id)));
        }
        let (project_id, state): (i64, u8) =
            tx.prepare_cached("SELECT project_id, state FROM generations WHERE id = ?1")?.query_row([generation_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        tx.prepare_cached("UPDATE generations SET server_id = ?2 WHERE id = ?1")?.execute(params![generation_id, g.id])?;
        // checked in the same transaction as the write: a cancel made here either landed before (kept) or comes after
        // and finds the server id (`cancel_queued`), never in between
        let sent = if state == Status::Cancelled as u8 {
            // in the same transaction as the server id: should the app stop before the server hears of the cancel, the
            // next start still sends it
            tx.prepare_cached("UPDATE outbox SET cancel_pending = 1, tries = 0, next_try_at = 0 WHERE generation_id = ?1")?
                .execute([generation_id])?;
            Sent { project_id, id: generation_id, cancelled_here: true }
        } else {
            let o = apply_on(&tx, g, &mut HashMap::new())?;
            Sent { project_id: o.project_id, id: o.id, cancelled_here: false }
        };
        tx.prepare_cached("UPDATE outbox SET sent_at = ?2 WHERE generation_id = ?1 AND sent_at IS NULL")?
            .execute(params![generation_id, at])?;
        tx.commit()?;
        Ok(sent)
    }

    /// The server refused the request for good: it fails with the server's sentence and leaves the outbox. Returns the
    /// row's (local project id, id).
    pub fn reject_request(&mut self, generation_id: i64, message: &str, at: i64) -> Result<(i64, i64), DbError> {
        let tx = self.conn.transaction()?;
        let project_id: i64 = tx
            .prepare_cached(
                "UPDATE generations SET state = ?2, error_code = 'rejected', error_reason = ?3 WHERE id = ?1 RETURNING project_id",
            )?
            .query_row(params![generation_id, Status::Failed as u8, message], |r| r.get(0))?;
        tx.prepare_cached("UPDATE outbox SET sent_at = ?2 WHERE generation_id = ?1 AND sent_at IS NULL")?
            .execute(params![generation_id, at])?;
        tx.commit()?;
        Ok((project_id, generation_id))
    }

    /// A queued video the editor cancels: state 4, and a request still waiting in the outbox is never sent. `server_id`
    /// is the server id the caller read when it chose where to cancel (`None`: the server did not have the request, so
    /// only this computer is told). When the row has another one now (the drain recorded the server's answer since),
    /// nothing changes: a cancel the server has not heard of never shows as done. `None` when nothing changed (not
    /// queued any more, or the server id moved on); else the row's local project id.
    pub fn cancel_queued(&mut self, generation_id: i64, server_id: Option<&str>, at: i64) -> Result<Option<i64>, DbError> {
        let tx = self.conn.transaction()?;
        let project_id: Option<i64> = tx
            .prepare_cached("UPDATE generations SET state = ?2 WHERE id = ?1 AND state = ?3 AND server_id IS ?4 RETURNING project_id")?
            .query_row(params![generation_id, Status::Cancelled as u8, Status::Queued as u8, server_id], |r| r.get(0))
            .optional()?;
        if project_id.is_some() {
            tx.prepare_cached("UPDATE outbox SET sent_at = ?2 WHERE generation_id = ?1 AND sent_at IS NULL")?.execute(params![generation_id, at])?;
        }
        tx.commit()?;
        Ok(project_id)
    }

    /// Requests whose copy on the server is still to be cancelled (`mark_sent` marked them) and whose next try has come
    /// (`now`, unix seconds; a try without an answer is spaced with `bump_tries`): (local id, server id), oldest first.
    pub fn cancels_due(&self, now: i64) -> Result<Vec<(i64, String)>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT o.generation_id, g.server_id FROM outbox o JOIN generations g ON g.id = o.generation_id
             WHERE o.cancel_pending = 1 AND o.next_try_at <= ?1 AND g.server_id IS NOT NULL
             ORDER BY o.created_at, o.id",
        )?;
        let due = st.query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(due)
    }

    /// The server answered about the cancel of its copy of the request: the mark is cleared, so its rows win again;
    /// the row takes `view` (the server's row, when the answer carried one), then `state` (the state the server named,
    /// when it said so). One transaction. Returns the row's (local project id, id).
    pub fn cancel_answered(&mut self, generation_id: i64, view: Option<&GenerationView>, state: Option<u8>) -> Result<(i64, i64), DbError> {
        let tx = self.conn.transaction()?;
        tx.prepare_cached("UPDATE outbox SET cancel_pending = 0 WHERE generation_id = ?1")?.execute([generation_id])?;
        if let Some(g) = view {
            apply_on(&tx, g, &mut HashMap::new())?;
        }
        let project_id: i64 = match state {
            Some(s) => tx
                .prepare_cached("UPDATE generations SET state = ?2 WHERE id = ?1 RETURNING project_id")?
                .query_row(params![generation_id, s], |r| r.get(0))?,
            None => tx.prepare_cached("SELECT project_id FROM generations WHERE id = ?1")?.query_row([generation_id], |r| r.get(0))?,
        };
        tx.commit()?;
        Ok((project_id, generation_id))
    }

    /// Counts a try that failed in the request's own way and spaces the next one (`retry_wait_secs` of the new count).
    /// The tries of a cancel still to send (`cancels_due`) are counted and spaced the same way.
    pub fn bump_tries(&self, generation_id: i64, now: i64) -> Result<(), DbError> {
        let tries: Option<i64> = self
            .conn
            .prepare_cached("UPDATE outbox SET tries = tries + 1 WHERE generation_id = ?1 RETURNING tries")?
            .query_row([generation_id], |r| r.get(0))
            .optional()?;
        if let Some(tries) = tries {
            self.conn
                .prepare_cached("UPDATE outbox SET next_try_at = ?2 WHERE generation_id = ?1")?
                .execute(params![generation_id, now + retry_wait_secs(tries)])?;
        }
        Ok(())
    }

    /// `hash` is hex, as in `OutboxRef.hash`.
    pub fn set_ref_uploaded(&self, hash: &str, uploaded: bool) -> Result<(), DbError> {
        let h = Hash128::from_hex(hash).ok_or_else(|| DbError::Other(format!("not a file hash: {hash}")))?;
        self.conn
            .prepare_cached("UPDATE ref_files SET uploaded = ?2 WHERE hash = ?1")?
            .execute(params![h.0.as_slice(), uploaded])?;
        Ok(())
    }

    /// Sets the project's `server_id`. When another local project already has it, this one's videos move there and the
    /// emptied row is removed (the survivor keeps the later `opened_at`); returns the surviving local id.
    pub fn bind_project(&mut self, local_id: i64, server_id: &str) -> Result<i64, DbError> {
        let tx = self.conn.transaction()?;
        let exists: Option<i64> = tx.query_row("SELECT id FROM projects WHERE id = ?1", [local_id], |r| r.get(0)).optional()?;
        if exists.is_none() {
            return Err(DbError::Other(format!("no project {local_id}")));
        }
        let holder: Option<i64> =
            tx.query_row("SELECT id FROM projects WHERE server_id = ?1", [server_id], |r| r.get(0)).optional()?;
        let survivor = match holder {
            None => {
                tx.execute("UPDATE projects SET server_id = ?2 WHERE id = ?1", params![local_id, server_id])?;
                local_id
            }
            Some(h) if h == local_id => local_id,
            Some(h) => {
                tx.execute("UPDATE generations SET project_id = ?2 WHERE project_id = ?1", params![local_id, h])?;
                tx.execute(
                    "UPDATE projects SET opened_at = MAX(opened_at, (SELECT opened_at FROM projects WHERE id = ?2)) WHERE id = ?1",
                    params![h, local_id],
                )?;
                // a placeholder (a video arrived before its project) takes the name the editor gave
                tx.execute(
                    "UPDATE projects SET name = (SELECT name FROM projects WHERE id = ?2) WHERE id = ?1 AND name = ?3",
                    params![h, local_id, PLACEHOLDER_NAME],
                )?;
                tx.execute(
                    "DELETE FROM projects WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM generations WHERE project_id = ?1)",
                    [local_id],
                )?;
                h
            }
        };
        tx.commit()?;
        Ok(survivor)
    }

    /// Rows whose poster is on the server but not in the local store: (project id, id, poster hash), the rows of
    /// `first_project` first, then newest first.
    pub fn posters_wanted(&self, first_project: Option<i64>, limit: usize) -> Result<Vec<(i64, i64, Hash128)>, DbError> {
        let mut st = self.conn.prepare_cached(
            "SELECT project_id, id, remote_poster FROM generations
             WHERE remote_poster IS NOT NULL AND poster_hash IS NULL
               AND project_id NOT IN (SELECT id FROM projects WHERE gone = 1)
             ORDER BY project_id IS ?1 DESC, created_at DESC, id DESC LIMIT ?2",
        )?;
        let rows = st
            .query_map(params![first_project, limit as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows.into_iter().filter_map(|(p, id, b)| <[u8; 16]>::try_from(b.as_slice()).ok().map(|h| (p, id, Hash128(h)))).collect())
    }

    /// The poster file is in the local store now: every row waiting for it gets it. Returns their (project id, id).
    pub fn poster_arrived(&self, hash: Hash128) -> Result<Vec<(i64, i64)>, DbError> {
        let mut out = self
            .conn
            .prepare_cached("UPDATE generations SET poster_hash = ?1, remote_poster = NULL WHERE remote_poster = ?1 RETURNING project_id, id")?
            .query_map([hash.0.as_slice()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<(i64, i64)>, _>>()?;
        out.sort_by_key(|&(_, id)| id);
        Ok(out)
    }
}
