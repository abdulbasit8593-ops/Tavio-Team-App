//! The archive planner and workers.
//!
//! The planner (one loop) makes an archive job for every finished generation (state 2) whose original has no
//! `archived_at`, and once a day removes server-disk originals `archive_keep_days` after their verified upload (Drive's
//! copy is checked again first). Each worker claims one job (`FOR UPDATE SKIP LOCKED`, a lease with an owner token,
//! renewed every third of its length while it works, like the generation queue: every write checks the token) and puts
//! the video into `<root>/<Project>/<YYYY-MM>/<YYYY-MM-DD>/<YYYY-MM-DD_HHMM>_<model>_<editor>_<short id>/`:
//! `<short id>.mp4` (a picture: `<short id>.png`, `.jpg` or `.webp`, as the provider made it) with the prompt as its
//! description and search text (Drive's MD5 must equal the server file's before `archived_at` is set), `<short id>_prompt.txt`, `<short id>.json` (settings, times, editor, references with links; no
//! cost and no provider), shortcuts in `references/` to the project's `_references/<hash12>_<name>` copies, and exactly
//! one row in the project's `_index` sheet (found again by the short id and written over when an earlier try, or the
//! video's earlier archive, may have added it). Each part's id is saved when it is done, so a job that was cut off goes
//! on where it stopped, and before each upload the folder is searched for a copy an earlier try finished.
//!
//! No transaction is held across a Google call. A failure never touches the generation: the job waits (backing off up
//! to an hour, or until the next UTC day after Google's daily limit) and tries again. Nothing in Drive is deleted.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Map, Value};
use sqlx::PgPool;
use takes_core::manifest::request_params;
use takes_core::types::{original_type, ref_ext, Hash128};
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use super::google::{GoogleError, NewFile, Secret, FOLDER_MIME, SHEET_MIME, SHORTCUT_MIME};
use super::{clean_name, connected, link, word, Account, Drive};
use crate::auth::audit;
use crate::{worker, AppState};

/// How long a job waits when the account was switched off between its claim and its work.
const NO_ACCOUNT_WAIT: Duration = Duration::from_secs(60);
/// How often server-disk originals are swept.
const SWEEP_EVERY: Duration = Duration::from_secs(24 * 3600);
const ENQUEUE_BATCH: i64 = 500;
const SWEEP_BATCH: i64 = 500;
/// The pause after Google refused the stored sign-in (the owner must connect again).
const SIGN_IN_PAUSE: Duration = Duration::from_secs(15 * 60);
/// The pause after Google said the Drive account is full.
const FULL_PAUSE: Duration = Duration::from_secs(3600);
/// The longest wait between two tries of a job.
const MAX_BACKOFF: Duration = Duration::from_secs(3600);
const DESCRIPTION_MAX: usize = 4000;
const SEARCH_MAX: usize = 100_000;
const CELL_MAX: usize = 45_000;
/// The `_index` sheet's header row. The last column holds the video's short id (as its file names do), so the
/// video's one row can be found again.
const HEADER: [&str; 6] = ["Link", "Prompt", "Model", "Editor", "Created", "Id"];
/// The `_index` column that holds the short id: the last of `HEADER`.
const ID_COLUMN: &str = "F";
/// The lock the `seq` trigger takes (0001_init.sql). A transaction here that writes a synced row takes it first, before
/// any row lock (ruling Q15), so no other writer can wait on this one in the other order.
const SEQ_LOCK: i64 = 7_461_001;

/// One claimed job and the ids its earlier tries saved.
#[derive(sqlx::FromRow, Clone, Debug)]
struct JobRow {
    generation_id: Uuid,
    account_id: Option<Uuid>,
    attempt: i32,
    folder_id: Option<String>,
    prompt_id: Option<String>,
    json_id: Option<String>,
    refs_done: bool,
    indexed: bool,
    /// A row of this video was sent to the `_index` sheet before (`index_sent_at`): the sheet may hold it.
    index_sent: bool,
}

struct Job {
    row: JobRow,
    /// The lease token this claim wrote; every write of this worker checks it.
    token: Uuid,
}

impl Job {
    fn id(&self) -> Uuid {
        self.row.generation_id
    }
}

/// Why a job's work ended early.
enum Fault {
    /// A Google call failed; `upload`: it was sending a file's bytes (how Google's daily limit shows).
    Google { e: GoogleError, upload: bool },
    /// Trying again cannot help: the job gives up with these words.
    GiveUp(String),
    /// Another worker holds the job now: this one must not touch it.
    Lost,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for Fault {
    fn from(e: sqlx::Error) -> Fault {
        Fault::Db(e)
    }
}

impl From<GoogleError> for Fault {
    fn from(e: GoogleError) -> Fault {
        Fault::Google { e, upload: false }
    }
}

/// A failed upload of a file's bytes.
fn sent(e: GoogleError) -> Fault {
    Fault::Google { e, upload: true }
}

fn local(words: String) -> Fault {
    Fault::Google { e: GoogleError::Local(words), upload: false }
}

/// Picks one due job and leases it, only while an account is connected and not paused. Times are `clock_timestamp()`,
/// as in the generation queue.
const CLAIM: &str = "
WITH pick AS (
  SELECT j.generation_id FROM archive_jobs j
   WHERE j.state = 0
     AND j.run_after <= clock_timestamp()
     AND (j.lease_until IS NULL OR j.lease_until < clock_timestamp())
     AND EXISTS (SELECT 1 FROM drive_accounts a WHERE a.enabled AND (a.paused_until IS NULL OR a.paused_until <= clock_timestamp()))
   ORDER BY j.run_after, j.generation_id
   LIMIT 1
   FOR UPDATE OF j SKIP LOCKED
)
UPDATE archive_jobs j SET lease_until = clock_timestamp() + make_interval(secs => $1), lease_token = $2
  FROM pick WHERE j.generation_id = pick.generation_id
RETURNING j.generation_id, j.account_id, j.attempt, j.folder_id, j.prompt_id, j.json_id, j.refs_done, j.indexed_at IS NOT NULL AS indexed,
          j.index_sent_at IS NOT NULL AS index_sent";

async fn claim(db: &PgPool, lease: Duration) -> Result<Option<Job>, sqlx::Error> {
    let token = Uuid::new_v4();
    let row: Option<JobRow> = sqlx::query_as(CLAIM).bind(lease.as_secs_f64()).bind(token).fetch_optional(db).await?;
    Ok(row.map(|row| Job { row, token }))
}

type Q<'a> = sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// One write on the leased job ($1 the generation, $2 the token); `Lost` when another worker holds it.
async fn leased(db: &PgPool, job: &Job, sql: &'static str, bind: impl FnOnce(Q<'_>) -> Q<'_>) -> Result<(), Fault> {
    let q = sqlx::query(sql).bind(job.id()).bind(job.token);
    if bind(q).execute(db).await?.rows_affected() == 1 {
        Ok(())
    } else {
        Err(Fault::Lost)
    }
}

const SAVE_FOLDER: &str = "UPDATE archive_jobs SET folder_id = $3, updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
const SAVE_PROMPT: &str = "UPDATE archive_jobs SET prompt_id = $3, updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
const SAVE_JSON: &str = "UPDATE archive_jobs SET json_id = $3, updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
const REFS_DONE: &str = "UPDATE archive_jobs SET refs_done = true, updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
/// Written before the video's row is sent to the `_index` sheet: from then on the sheet may hold it.
const INDEX_SENT: &str = "UPDATE archive_jobs SET index_sent_at = now(), updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
const INDEXED: &str = "UPDATE archive_jobs SET indexed_at = now(), updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
const DONE: &str = "UPDATE archive_jobs SET state = 1, attempt = 0, last_error = NULL, done_at = now(), lease_until = NULL, lease_token = NULL,
                    updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
const GIVE_UP: &str = "UPDATE archive_jobs SET state = 2, last_error = $3, lease_until = NULL, lease_token = NULL, updated_at = now()
                       WHERE generation_id = $1 AND lease_token = $2";
const RETRY: &str = "UPDATE archive_jobs SET attempt = attempt + 1, run_after = now() + make_interval(secs => $3), last_error = $4,
                     lease_until = NULL, lease_token = NULL, updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
const LATER: &str = "UPDATE archive_jobs SET run_after = now() + make_interval(secs => $3), last_error = $4, lease_until = NULL,
                     lease_token = NULL, updated_at = now() WHERE generation_id = $1 AND lease_token = $2";
/// The ids saved so far belong to another account (or name places that are gone): start the parts again.
/// `index_sent_at` stays: the same sheet can be found again (the same Google account connected again, a folder deleted
/// below the project's) and hold the row.
const REBASE: &str = "UPDATE archive_jobs SET account_id = $3, folder_id = NULL, prompt_id = NULL, json_id = NULL, refs_done = false,
                      indexed_at = NULL, updated_at = now() WHERE generation_id = $1 AND lease_token = $2";

/// The wait after `attempt` failed tries: 30 s doubling, at most an hour.
fn backoff(attempt: i32) -> Duration {
    let n = attempt.clamp(0, 7) as u32;
    Duration::from_secs(30 * 2u64.pow(n)).min(MAX_BACKOFF)
}

/// Claims and works jobs until `stop` turns true. Sleeps `drive_idle` when nothing was due; a stop ends that sleep at
/// once.
pub async fn run(st: AppState, drive: Arc<Drive>, mut stop: watch::Receiver<bool>) {
    loop {
        if *stop.borrow() || stop.has_changed().is_err() {
            return;
        }
        if !work_next(&st, &drive).await {
            tokio::select! {
                _ = tokio::time::sleep(st.cfg.drive_idle) => {}
                _ = stop.wait_for(|s| *s) => return,
            }
        }
    }
}

/// One worker turn: claims one due job and works it to its end (done, given up, or waiting for its next try).
/// `false` when no job was due (or the jobs could not be read).
pub async fn work_next(st: &AppState, drive: &Drive) -> bool {
    match claim(&st.db, st.cfg.lease).await {
        Ok(Some(job)) => {
            let id = job.id();
            if let Err(e) = work(st, drive, job).await {
                tracing::warn!("archive of generation {id}: {e}");
            }
            true
        }
        Ok(None) => false,
        Err(e) => {
            tracing::error!("the archive jobs could not be read: {e}");
            false
        }
    }
}

/// Works one job while its lease is renewed, then writes how it ended.
async fn work(st: &AppState, drive: &Drive, job: Job) -> Result<(), String> {
    let outcome = keep_lease(st, &job, archive_one(st, drive, &job)).await;
    let written = match outcome {
        Ok(()) => Ok(()),
        Err(Fault::GiveUp(words)) => {
            tracing::warn!("archive of generation {}: given up: {words}", job.id());
            leased(&st.db, &job, GIVE_UP, |q| q.bind(words)).await
        }
        Err(Fault::Google { e, upload }) => on_google_error(st, drive, &job, e, upload).await,
        Err(other) => Err(other),
    };
    match written {
        Ok(()) => Ok(()),
        Err(Fault::Lost) => Err("the lease ran out and another worker has the job".to_string()),
        Err(Fault::Db(e)) => Err(format!("the database failed: {e}; the job is tried again when its lease runs out")),
        Err(Fault::GiveUp(w)) => Err(w),
        Err(Fault::Google { e, .. }) => Err(e.to_string()),
    }
}

/// Runs `work` while renewing the job's lease every third of its length; ends with `Lost` (dropping `work` where it
/// is) as soon as another worker holds the job.
async fn keep_lease(st: &AppState, job: &Job, work: impl Future<Output = Result<(), Fault>>) -> Result<(), Fault> {
    let length = st.cfg.lease;
    let every = (length / 3).max(Duration::from_millis(10));
    let renew = async {
        let mut tick = tokio::time::interval_at(Instant::now() + every, every);
        loop {
            tick.tick().await;
            let r = sqlx::query("UPDATE archive_jobs SET lease_until = now() + make_interval(secs => $3) WHERE generation_id = $1 AND lease_token = $2")
                .bind(job.id())
                .bind(job.token)
                .bind(length.as_secs_f64())
                .execute(&st.db)
                .await;
            match r {
                Ok(r) if r.rows_affected() == 1 => {}
                Ok(_) => match sqlx::query_scalar::<_, Option<Uuid>>("SELECT lease_token FROM archive_jobs WHERE generation_id = $1").bind(job.id()).fetch_optional(&st.db).await {
                    // another worker's token
                    Ok(Some(Some(_))) => return,
                    // this worker's own last write released it: nothing more to renew
                    Ok(_) => return std::future::pending::<()>().await,
                    Err(e) => tracing::warn!("archive of generation {}: could not read the lease: {e}", job.id()),
                },
                Err(e) => tracing::warn!("archive of generation {}: could not renew the lease: {e}", job.id()),
            }
        }
    };
    tokio::pin!(work);
    tokio::select! {
        biased;
        r = &mut work => r,
        () = renew => Err(Fault::Lost),
    }
}

/// What the archive needs of a generation.
#[derive(sqlx::FromRow)]
struct Gen {
    id: Uuid,
    short_id: String,
    project_id: Uuid,
    project_name: String,
    model: String,
    mode: String,
    prompt: String,
    params: Value,
    width: i32,
    height: i32,
    duration_ms: i32,
    resolution: i16,
    has_audio: bool,
    actor: String,
    state: i16,
    editor: String,
    /// In the team's time zone (`budget_tz`): `YYYY-MM`, `YYYY-MM-DD`, `YYYY-MM-DD_HHMM`, `YYYY-MM-DD HH:MM`.
    month: String,
    day: String,
    stamp: String,
    created_local: String,
    /// UTC, ISO 8601.
    created_utc: String,
    sent_utc: Option<String>,
    finished_utc: Option<String>,
    drive_id: Option<String>,
    archived: bool,
    /// Where the original is, relative to the media folder (`outputs.path`).
    original: Option<String>,
}

impl Gen {
    /// The original's file type and media type, by the place it is stored under: `mp4`, or a picture's own type.
    fn original_type(&self) -> (&'static str, &'static str) {
        original_type(self.original.as_deref().map_or("mp4", worker::stored_ext))
    }

    /// The name the original has in Drive: `<short id>.<its file type>`.
    fn original_name(&self) -> String {
        format!("{}.{}", self.short_id, self.original_type().0)
    }

    /// Where the original is on the server's disk.
    fn original_file(&self, media_dir: &Path) -> std::path::PathBuf {
        match &self.original {
            Some(stored) => media_dir.join(stored),
            None => worker::original_path(media_dir, self.id),
        }
    }
}

async fn load(db: &PgPool, tz: &str, id: Uuid) -> Result<Option<Gen>, sqlx::Error> {
    sqlx::query_as(
        "SELECT g.id, g.short_id, g.project_id, p.name AS project_name, g.model, g.mode, g.prompt, g.params, g.width, g.height,
                g.duration_ms, g.resolution, g.has_audio, g.actor, g.state, u.name AS editor,
                to_char(g.created_at AT TIME ZONE $2, 'YYYY-MM') AS month,
                to_char(g.created_at AT TIME ZONE $2, 'YYYY-MM-DD') AS day,
                to_char(g.created_at AT TIME ZONE $2, 'YYYY-MM-DD_HH24MI') AS stamp,
                to_char(g.created_at AT TIME ZONE $2, 'YYYY-MM-DD HH24:MI') AS created_local,
                to_char(g.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_utc,
                to_char(g.submitted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS sent_utc,
                to_char(g.finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS finished_utc,
                o.drive_id, (o.archived_at IS NOT NULL) AS archived, o.path AS original
           FROM generations g
           JOIN users u ON u.id = g.user_id
           JOIN projects p ON p.id = g.project_id
           LEFT JOIN outputs o ON o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0
          WHERE g.id = $1",
    )
    .bind(id)
    .bind(tz)
    .fetch_optional(db)
    .await
}

/// A reference of the generation.
#[derive(sqlx::FromRow)]
struct RefRow {
    role: String,
    ord: i32,
    ref_id: Uuid,
    name: String,
    hash: Vec<u8>,
    ext: String,
    kind: String,
}

async fn refs_of(db: &PgPool, id: Uuid) -> Result<Vec<RefRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.role, r.ord, r.ref_id, r.name, f.hash, f.ext, f.kind FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id
          WHERE r.generation_id = $1 ORDER BY r.role, r.ord",
    )
    .bind(id)
    .fetch_all(db)
    .await
}

/// How the prompt calls a reference: `@Image1` (by order), or its slot.
fn ref_label(r: &RefRow) -> String {
    let n = r.ord.max(0) + 1;
    match r.role.as_str() {
        "image" => format!("@Image{n}"),
        "video" => format!("@Video{n}"),
        "audio" => format!("@Audio{n}"),
        "start" => "Start frame".to_string(),
        "end" => "End frame".to_string(),
        "source" => "Source video".to_string(),
        other => other.to_string(),
    }
}

fn resolution_label(r: i16) -> &'static str {
    match r {
        1 => "720p",
        2 => "1080p",
        // a picture's sizes
        10 => "1K",
        11 => "1.5K",
        12 => "2K",
        13 => "4K",
        _ => "480p",
    }
}

fn cap(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// `<YYYY-MM-DD_HHMM>_<model>_<editor first name>_<short id>`.
fn video_folder_name(g: &Gen) -> String {
    let first = g.editor.split_whitespace().next().unwrap_or("");
    format!("{}_{}_{}_{}", g.stamp, word(&g.model, 30, "model"), word(first, 30, "editor"), g.short_id)
}

/// The MD5 of a file on the server (lower-case hex), read in pieces off the async threads.
async fn file_md5(path: &Path) -> Result<String, Fault> {
    let p = path.to_path_buf();
    let shown = path.display().to_string();
    let made = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        use md5::{Digest, Md5};
        use std::io::Read;
        let mut f = std::fs::File::open(&p)?;
        let mut h = Md5::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(hex(h.finalize().as_slice()))
    })
    .await;
    match made {
        Ok(Ok(md5)) => Ok(md5),
        Ok(Err(e)) => Err(local(format!("could not read {shown}: {e}"))),
        Err(e) => Err(local(format!("checking {shown} stopped: {e}"))),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn bytes_md5(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    hex(Md5::digest(bytes).as_slice())
}

/// Puts one finished video and everything about it into Drive; each part done is saved on the job.
async fn archive_one(st: &AppState, drive: &Drive, job: &Job) -> Result<(), Fault> {
    let db = &st.db;
    let Some(acct) = connected(db).await? else {
        return later(db, job, NO_ACCOUNT_WAIT, "no Drive account is connected").await;
    };
    let g = load(db, &st.cfg.budget_tz, job.id()).await?.ok_or_else(|| Fault::GiveUp("the generation is not there".to_string()))?;
    if g.state != 2 {
        return Err(Fault::GiveUp("the video is not finished".to_string()));
    }
    let mut row = job.row.clone();
    if row.account_id != Some(acct.id) {
        if g.archived && row.account_id.is_some() {
            return Err(Fault::GiveUp("the Drive account changed before this video's archive was complete".to_string()));
        }
        leased(db, job, REBASE, |q| q.bind(acct.id)).await?;
        row = JobRow { account_id: Some(acct.id), folder_id: None, prompt_id: None, json_id: None, refs_done: false, indexed: false, ..row };
    }
    let token = drive.access_token(db, &st.cfg.master_key, acct.id).await?;
    let project = ensure_project(st, drive, &acct, &token, g.project_id, &g.project_name).await?;
    let folder = match row.folder_id.clone() {
        Some(f) => f,
        None => {
            let month = ensure_folder(st, drive, &acct, &token, &project.folder_id, &g.month).await?;
            let day = ensure_folder(st, drive, &acct, &token, &month, &g.day).await?;
            let f = ensure_folder(st, drive, &acct, &token, &day, &video_folder_name(&g)).await?;
            leased(db, job, SAVE_FOLDER, |q| q.bind(f.clone())).await?;
            f
        }
    };
    let video = match (&g.drive_id, g.archived) {
        (Some(id), true) => id.clone(),
        _ => put_video(st, drive, job, &token, &g, &folder).await?,
    };
    if row.prompt_id.is_none() {
        let id = put_small(st, drive, &token, &folder, &format!("{}_prompt.txt", g.short_id), "text/plain", g.prompt.clone().into_bytes()).await?;
        leased(db, job, SAVE_PROMPT, |q| q.bind(id)).await?;
    }
    let refs = refs_of(db, g.id).await?;
    if !row.refs_done {
        if !refs.is_empty() {
            let shortcuts = ensure_folder(st, drive, &acct, &token, &folder, "references").await?;
            for r in &refs {
                if let Some(target) = ensure_ref(st, drive, &acct, &token, &project, r).await? {
                    let name = clean_name(&format!("{}_{}", word(&ref_label(r), 20, "ref"), r.name), 140, "reference");
                    if drive.google.find(&token, &shortcuts, &name, Some(SHORTCUT_MIME)).await?.is_none() {
                        drive.google.create_shortcut(&token, &shortcuts, &name, &target).await?;
                    }
                }
            }
        }
        leased(db, job, REFS_DONE, |q| q).await?;
    }
    if row.json_id.is_none() {
        let ids: Vec<Uuid> = refs.iter().map(|r| r.ref_id).collect();
        let links: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>("SELECT ref_id, file_id FROM drive_refs WHERE account_id = $1 AND project_id = $2 AND ref_id = ANY($3)")
            .bind(acct.id)
            .bind(g.project_id)
            .bind(&ids)
            .fetch_all(db)
            .await?
            .into_iter()
            .collect();
        let body = record(&g, &video, &refs, &links);
        let id = put_small(st, drive, &token, &folder, &format!("{}.json", g.short_id), "application/json", body).await?;
        leased(db, job, SAVE_JSON, |q| q.bind(id)).await?;
    }
    if !row.indexed {
        let sheet = ensure_index(st, drive, &acct, &token, &project).await?;
        let line = [link(&video), cap(&g.prompt, CELL_MAX), g.model.clone(), g.editor.clone(), g.created_local.clone(), g.short_id.clone()];
        put_index_row(st, drive, job, &token, &sheet, row.index_sent, &line).await?;
        leased(db, job, INDEXED, |q| q).await?;
    }
    leased(db, job, DONE, |q| q).await?;
    // a problem written earlier is over once a job goes through
    let _ = sqlx::query("UPDATE drive_accounts SET last_error = NULL, last_error_at = NULL WHERE id = $1 AND last_error IS NOT NULL").bind(acct.id).execute(db).await;
    Ok(())
}

/// The `<short id>.json` record: every setting, the times, the editor, the references with their Drive links. No cost
/// and no provider (editors can open Drive; both stay in the server's ledger).
fn record(g: &Gen, video: &str, refs: &[RefRow], links: &HashMap<Uuid, String>) -> Vec<u8> {
    let settings = match &g.params {
        Value::Object(m) => request_params(m),
        _ => Map::new(),
    };
    let references: Vec<Value> = refs
        .iter()
        .map(|r| {
            json!({
                "label": ref_label(r),
                "role": r.role,
                "order": r.ord.max(0) + 1,
                "kind": r.kind,
                "name": r.name,
                "link": links.get(&r.ref_id).map(|id| link(id)),
            })
        })
        .collect();
    let v = json!({
        "id": g.short_id,
        "project": g.project_name,
        "editor": g.editor,
        "made_by": g.actor,
        "model": g.model,
        "mode": g.mode,
        "prompt": g.prompt,
        "settings": settings,
        "video": {
            "file": g.original_name(),
            "link": link(video),
            "width": g.width,
            "height": g.height,
            "duration_ms": g.duration_ms,
            "resolution": resolution_label(g.resolution),
            "sound": g.has_audio,
        },
        "times": { "created": g.created_utc, "sent": g.sent_utc, "finished": g.finished_utc },
        "references": references,
    });
    serde_json::to_vec_pretty(&v).unwrap_or_default()
}

/// Uploads the original (unless a matching copy from an earlier try is already in the folder), checks Drive's MD5
/// against the server file's, and only then marks it archived: the job, the generation (which tells the editor's app)
/// and the original's `outputs` row, in one transaction.
async fn put_video(st: &AppState, drive: &Drive, job: &Job, token: &Secret, g: &Gen, folder: &str) -> Result<String, Fault> {
    let path = g.original_file(&st.cfg.media_dir);
    let len = match tokio::fs::metadata(&path).await {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Fault::GiveUp("the original is not on the server".to_string())),
        Err(e) => return Err(local(format!("could not read {}: {e}", path.display()))),
    };
    let md5 = file_md5(&path).await?;
    let name = g.original_name();
    let earlier = drive.google.find_all(token, folder, &name, None).await?.into_iter().find(|f| f.md5.as_deref() == Some(md5.as_str()));
    let file = match earlier {
        Some(f) => f,
        None => {
            let (description, search) = (cap(&g.prompt, DESCRIPTION_MAX), cap(&g.prompt, SEARCH_MAX));
            let meta = NewFile { parent: folder, name: &name, mime: g.original_type().1, description: Some(&description), search_text: Some(&search) };
            let f = drive.google.upload_file(token, &meta, &path, len).await.map_err(sent)?;
            count_bytes(st, len).await;
            f
        }
    };
    if file.md5.as_deref() != Some(md5.as_str()) {
        return Err(GoogleError::Other(format!("Drive's checksum of {name} differs from the server file's; it is sent again later")).into());
    }
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    let mine = sqlx::query("UPDATE archive_jobs SET video_id = $3, updated_at = now() WHERE generation_id = $1 AND lease_token = $2")
        .bind(job.id())
        .bind(job.token)
        .bind(&file.id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if mine != 1 {
        tx.rollback().await?;
        return Err(Fault::Lost);
    }
    sqlx::query("UPDATE generations SET archived_at = now() WHERE id = $1 AND archived_at IS NULL").bind(g.id).execute(&mut *tx).await?;
    sqlx::query("UPDATE outputs SET drive_id = $2, drive_md5 = $3, archived_at = now() WHERE generation_id = $1 AND kind = 'original' AND ord = 0")
        .bind(g.id)
        .bind(&file.id)
        .bind(&md5)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(file.id)
}

/// A small text file in `folder` (a copy an earlier try finished with the same name and MD5 is kept; a damaged or
/// outdated one is not), checked against Drive's MD5.
async fn put_small(st: &AppState, drive: &Drive, token: &Secret, folder: &str, name: &str, mime: &str, bytes: Vec<u8>) -> Result<String, Fault> {
    let (len, md5) = (bytes.len() as u64, bytes_md5(&bytes));
    if let Some(f) = drive.google.find_all(token, folder, name, None).await?.into_iter().find(|f| f.md5.as_deref() == Some(md5.as_str())) {
        return Ok(f.id);
    }
    let meta = NewFile { parent: folder, name, mime, description: None, search_text: None };
    let f = drive.google.upload_bytes(token, &meta, bytes).await.map_err(sent)?;
    count_bytes(st, len).await;
    if f.md5.as_deref() != Some(md5.as_str()) {
        return Err(GoogleError::Other(format!("Drive's checksum of {name} differs; it is sent again later")).into());
    }
    Ok(f.id)
}

/// The folder `name` in `parent`: from the cache, else found in Drive (made by an earlier try or connection), else made.
/// One worker at a time per folder, so two never make the same one.
async fn ensure_folder(st: &AppState, drive: &Drive, acct: &Account, token: &Secret, parent: &str, name: &str) -> Result<String, Fault> {
    if let Some(id) = cached_folder(&st.db, acct.id, parent, name).await? {
        return Ok(id);
    }
    let _one = drive.lock_folder(&format!("{parent}/{name}")).await;
    if let Some(id) = cached_folder(&st.db, acct.id, parent, name).await? {
        return Ok(id);
    }
    let id = match drive.google.find(token, parent, name, Some(FOLDER_MIME)).await? {
        Some(f) => f.id,
        None => drive.google.create_folder(token, parent, name).await?,
    };
    sqlx::query("INSERT INTO drive_folders (account_id, parent_id, name, folder_id) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING")
        .bind(acct.id)
        .bind(parent)
        .bind(name)
        .bind(&id)
        .execute(&st.db)
        .await?;
    Ok(id)
}

async fn cached_folder(db: &PgPool, account: Uuid, parent: &str, name: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT folder_id FROM drive_folders WHERE account_id = $1 AND parent_id = $2 AND name = $3")
        .bind(account)
        .bind(parent)
        .bind(name)
        .fetch_optional(db)
        .await
}

async fn cached_ref(db: &PgPool, account: Uuid, project: Uuid, reference: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT file_id FROM drive_refs WHERE account_id = $1 AND project_id = $2 AND ref_id = $3")
        .bind(account)
        .bind(project)
        .bind(reference)
        .fetch_optional(db)
        .await
}

/// A project's place in Drive.
#[derive(sqlx::FromRow, Clone)]
struct ProjectDir {
    project_id: Uuid,
    folder_id: String,
    index_sheet_id: Option<String>,
    index_ready: bool,
}

async fn project_dir(db: &PgPool, account: Uuid, project: Uuid) -> Result<Option<ProjectDir>, sqlx::Error> {
    sqlx::query_as("SELECT project_id, folder_id, index_sheet_id, index_ready FROM drive_projects WHERE account_id = $1 AND project_id = $2")
        .bind(account)
        .bind(project)
        .fetch_optional(db)
        .await
}

/// The project's folder under the archive root, named after the project when its first video is archived; a name another
/// project's folder already has (whatever the case) gets " (2)", " (3)" ... Choosing the name, making the folder and
/// recording it is one step per Drive account (one lock), so of two projects archived at the same moment the second
/// sees the first one's name: "Ads" and "ads" become "Ads" and "ads (2)", never two folders a PC cannot keep side by
/// side. The lock is in memory, like the archive's other locks: one server process does all archive work.
async fn ensure_project(st: &AppState, drive: &Drive, acct: &Account, token: &Secret, project: Uuid, project_name: &str) -> Result<ProjectDir, Fault> {
    if let Some(p) = project_dir(&st.db, acct.id, project).await? {
        return Ok(p);
    }
    let _one = drive.lock_outer(&format!("project names {}", acct.id)).await;
    if let Some(p) = project_dir(&st.db, acct.id, project).await? {
        return Ok(p);
    }
    let base = clean_name(project_name, 100, "Project");
    let taken: Vec<String> = sqlx::query_scalar("SELECT folder_name FROM drive_projects WHERE account_id = $1").bind(acct.id).fetch_all(&st.db).await?;
    let mut name = base.clone();
    let mut n = 2;
    // whatever the case: a PC syncing the archive cannot keep "Ads" and "ads" side by side
    while taken.iter().any(|t| t.to_lowercase() == name.to_lowercase()) {
        name = format!("{base} ({n})");
        n += 1;
    }
    let folder = ensure_folder(st, drive, acct, token, &acct.root_folder_id, &name).await?;
    sqlx::query("INSERT INTO drive_projects (account_id, project_id, folder_name, folder_id) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING")
        .bind(acct.id)
        .bind(project)
        .bind(&name)
        .bind(&folder)
        .execute(&st.db)
        .await?;
    project_dir(&st.db, acct.id, project)
        .await?
        .ok_or_else(|| Fault::from(GoogleError::Other("another project took the same folder name at the same moment; tried again later".to_string())))
}

/// The project's `_index` sheet, made with its header row the first time.
async fn ensure_index(st: &AppState, drive: &Drive, acct: &Account, token: &Secret, project: &ProjectDir) -> Result<String, Fault> {
    if let (Some(id), true) = (&project.index_sheet_id, project.index_ready) {
        return Ok(id.clone());
    }
    let _one = drive.lock_outer(&format!("index {}", project.project_id)).await;
    let p = project_dir(&st.db, acct.id, project.project_id).await?.unwrap_or_else(|| project.clone());
    if let (Some(id), true) = (&p.index_sheet_id, p.index_ready) {
        return Ok(id.clone());
    }
    let id = match p.index_sheet_id {
        Some(id) => id,
        None => {
            let id = match drive.google.find(token, &p.folder_id, "_index", Some(SHEET_MIME)).await? {
                Some(f) => f.id,
                None => drive.google.create_sheet(token, &p.folder_id, "_index").await?,
            };
            sqlx::query("UPDATE drive_projects SET index_sheet_id = $3 WHERE account_id = $1 AND project_id = $2")
                .bind(acct.id)
                .bind(p.project_id)
                .bind(&id)
                .execute(&st.db)
                .await?;
            id
        }
    };
    if drive.google.first_row_empty(token, &id).await? {
        let header: Vec<String> = HEADER.iter().map(|h| h.to_string()).collect();
        drive.google.append_row(token, &id, &header).await?;
    }
    sqlx::query("UPDATE drive_projects SET index_ready = true WHERE account_id = $1 AND project_id = $2").bind(acct.id).bind(p.project_id).execute(&st.db).await?;
    Ok(id)
}

/// The video's one row in the `_index` sheet (`line` ends with its short id). When a row of it may be there already
/// (`sent`: an earlier try sent one and its answer may have been lost, or the video is archived again after the sweep
/// found its copy gone), the id column is read first and the row found is written over in place, with the new link.
/// Otherwise the row is added, after the job notes that the sheet may hold it from now on; a first try with no doubt
/// reads nothing.
async fn put_index_row(st: &AppState, drive: &Drive, job: &Job, token: &Secret, sheet: &str, sent: bool, line: &[String]) -> Result<(), Fault> {
    let id = line.last().map(String::as_str).unwrap_or("");
    if sent {
        // row 1 is the header
        let ids = drive.google.column(token, sheet, ID_COLUMN).await?;
        if let Some(i) = ids.iter().skip(1).position(|cell| cell == id) {
            let n = i + 2;
            drive.google.update_row(token, sheet, &format!("A{n}:{ID_COLUMN}{n}"), line).await?;
            return Ok(());
        }
    }
    leased(&st.db, job, INDEX_SENT, |q| q).await?;
    drive.google.append_row(token, sheet, line).await?;
    Ok(())
}

/// The reference's one copy in the project's `_references/<hash12>_<name>` (uploaded once, checked against Drive's
/// MD5). `None` when the server no longer has the file: the archive goes on without it.
async fn ensure_ref(st: &AppState, drive: &Drive, acct: &Account, token: &Secret, project: &ProjectDir, r: &RefRow) -> Result<Option<String>, Fault> {
    if let Some(id) = cached_ref(&st.db, acct.id, project.project_id, r.ref_id).await? {
        return Ok(Some(id));
    }
    let _one = drive.lock_outer(&format!("ref {} {}", project.project_id, r.ref_id)).await;
    if let Some(id) = cached_ref(&st.db, acct.id, project.project_id, r.ref_id).await? {
        return Ok(Some(id));
    }
    let Ok(hash) = <[u8; 16]>::try_from(r.hash.as_slice()).map(Hash128) else {
        tracing::warn!("reference {}: its stored hash is {} bytes long; it is left out of the archive", r.ref_id, r.hash.len());
        return Ok(None);
    };
    let path = st.store.ref_path(hash, &r.ext);
    let len = match tokio::fs::metadata(&path).await {
        Ok(m) => m.len(),
        Err(_) => {
            tracing::warn!("reference {} is not on the server; it is left out of the archive", r.ref_id);
            return Ok(None);
        }
    };
    let dir = ensure_folder(st, drive, acct, token, &project.folder_id, "_references").await?;
    let name = format!("{}_{}", &hash.to_hex()[..12], clean_name(&r.name, 120, &format!("reference.{}", r.ext)));
    let md5 = file_md5(&path).await?;
    let earlier = drive.google.find_all(token, &dir, &name, None).await?.into_iter().find(|f| f.md5.as_deref() == Some(md5.as_str()));
    let file = match earlier {
        Some(f) => f,
        None => {
            let mime = ref_ext(&r.ext).map_or("application/octet-stream", |(_, t)| t);
            let meta = NewFile { parent: &dir, name: &name, mime, description: None, search_text: None };
            let f = drive.google.upload_file(token, &meta, &path, len).await.map_err(sent)?;
            count_bytes(st, len).await;
            f
        }
    };
    if file.md5.as_deref() != Some(md5.as_str()) {
        return Err(GoogleError::Other(format!("Drive's checksum of {name} differs from the server file's; it is sent again later")).into());
    }
    sqlx::query("INSERT INTO drive_refs (account_id, project_id, ref_id, file_id) VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING")
        .bind(acct.id)
        .bind(project.project_id)
        .bind(r.ref_id)
        .bind(&file.id)
        .execute(&st.db)
        .await?;
    Ok(Some(file.id))
}

/// Adds `n` bytes to today's (UTC) count. When the count first reaches `drive_warn_gb` in a day, one audit row
/// `drive_daily_warning` (managers see it) and one warning in the log. Uploading goes on until Google refuses.
async fn count_bytes(st: &AppState, n: u64) {
    let db = &st.db;
    let row: Result<(String, i64, bool), sqlx::Error> = sqlx::query_as(
        "INSERT INTO drive_daily_bytes (day, bytes) VALUES ((now() AT TIME ZONE 'UTC')::date, $1)
         ON CONFLICT (day) DO UPDATE SET bytes = drive_daily_bytes.bytes + EXCLUDED.bytes
         RETURNING day::text, bytes, warned_at IS NOT NULL",
    )
    .bind(i64::try_from(n).unwrap_or(i64::MAX))
    .fetch_one(db)
    .await;
    let warn_at = st.cfg.drive_warn_gb.saturating_mul(1_000_000_000);
    match row {
        Ok((day, total, false)) if total.max(0) as u64 >= warn_at => {
            let first = sqlx::query("UPDATE drive_daily_bytes SET warned_at = now() WHERE day = $1::date AND warned_at IS NULL")
                .bind(&day)
                .execute(db)
                .await
                .map(|r| r.rows_affected() == 1)
                .unwrap_or(false);
            if first {
                tracing::warn!("Drive archive: {:.1} GB sent today (UTC {day}); Google takes about 750 GB a day per account", total as f64 / 1e9);
                audit(db, None, "drive_daily_warning", &day, json!({ "bytes": total, "warn_gb": st.cfg.drive_warn_gb })).await;
            }
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("could not count the bytes sent to Drive: {e}"),
    }
}

/// Today's (UTC) count has reached the warning: a rate refusal of an upload is then read as Google's daily limit.
async fn over_warning(st: &AppState) -> bool {
    let today: Option<i64> = sqlx::query_scalar("SELECT bytes FROM drive_daily_bytes WHERE day = (now() AT TIME ZONE 'UTC')::date")
        .fetch_optional(&st.db)
        .await
        .ok()
        .flatten();
    today.is_some_and(|b| b.max(0) as u64 >= st.cfg.drive_warn_gb.saturating_mul(1_000_000_000))
}

/// The job waits `wait` without spending a try.
async fn later(db: &PgPool, job: &Job, wait: Duration, words: &str) -> Result<(), Fault> {
    let words = words.to_string();
    leased(db, job, LATER, |q| q.bind(wait.as_secs_f64()).bind(words)).await
}

/// The job spends a try and waits its backoff (or Google's `Retry-After` when that is longer, at most an hour).
async fn retry(st: &AppState, job: &Job, retry_after: Option<Duration>, words: &str) -> Result<(), Fault> {
    let wait = backoff(job.row.attempt).max(retry_after.unwrap_or(Duration::ZERO).min(MAX_BACKOFF));
    tracing::warn!("archive of generation {}: {words}; next try in {wait:?}", job.id());
    let words = words.to_string();
    leased(&st.db, job, RETRY, |q| q.bind(wait.as_secs_f64()).bind(words)).await
}

/// Pauses every upload for `wait` and writes `words` as the account's last problem; the audit row `action` and an
/// error line are written when the problem is new.
async fn pause(st: &AppState, wait: Duration, words: &str, action: &str) {
    let db = &st.db;
    let new = sqlx::query("UPDATE drive_accounts SET last_error = $1, last_error_at = now() WHERE enabled AND last_error IS DISTINCT FROM $1")
        .bind(words)
        .execute(db)
        .await
        .map(|r| r.rows_affected() > 0)
        .unwrap_or(false);
    if let Err(e) = sqlx::query("UPDATE drive_accounts SET paused_until = now() + make_interval(secs => $1) WHERE enabled").bind(wait.as_secs_f64()).execute(db).await {
        tracing::warn!("could not pause the Drive archive: {e}");
    }
    if new {
        tracing::error!("Drive archive paused for {} min: {words}", wait.as_secs() / 60);
        audit(db, None, action, "", json!({ "pause_s": wait.as_secs() })).await;
    }
}

/// Google's daily upload limit: every upload waits until a few minutes after the next UTC midnight; one audit row
/// `drive_daily_limit` the first time in a day.
async fn daily_limit(st: &AppState, job: &Job, words: &str) -> Result<(), Fault> {
    let db = &st.db;
    let wait_s: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM (date_trunc('day', now() AT TIME ZONE 'UTC') + interval '1 day 5 minutes') - (now() AT TIME ZONE 'UTC'))::float8",
    )
    .fetch_one(db)
    .await?;
    let wait = Duration::from_secs_f64(wait_s.max(60.0));
    sqlx::query("UPDATE drive_accounts SET paused_until = now() + make_interval(secs => $1), last_error = $2, last_error_at = now() WHERE enabled")
        .bind(wait.as_secs_f64())
        .bind("Google's daily upload limit was reached; uploads go on after midnight UTC.")
        .execute(db)
        .await?;
    let first: Option<(String, i64)> = sqlx::query_as(
        "INSERT INTO drive_daily_bytes (day, refused_at) VALUES ((now() AT TIME ZONE 'UTC')::date, now())
         ON CONFLICT (day) DO UPDATE SET refused_at = now() WHERE drive_daily_bytes.refused_at IS NULL
         RETURNING day::text, bytes",
    )
    .fetch_optional(db)
    .await?;
    if let Some((day, bytes)) = first {
        tracing::warn!("Drive archive: Google refused uploads for today (UTC {day}) after {:.1} GB; going on in {} min", bytes as f64 / 1e9, wait.as_secs() / 60);
        audit(db, None, "drive_daily_limit", &day, json!({ "bytes": bytes })).await;
    }
    later(db, job, wait, words).await
}

/// A folder or file the caches name is gone from Drive (deleted there): what this account knows of places is dropped
/// (found again or made anew on the next try), and the job starts its parts again. The video's own verified copy, when
/// there is one, is checked by the sweep before the server's copy ever goes.
async fn forget_places(st: &AppState, job: &Job) -> Result<(), Fault> {
    let db = &st.db;
    let project: Option<Uuid> = sqlx::query_scalar("SELECT project_id FROM generations WHERE id = $1").bind(job.id()).fetch_optional(db).await?;
    // the account this try worked in, as the job holds it now: a try that began on a new job (or one rebased to a new
    // account) wrote it after the claim, so the claimed row's value can be empty or old
    let account: Option<Uuid> = sqlx::query_scalar("SELECT account_id FROM archive_jobs WHERE generation_id = $1").bind(job.id()).fetch_optional(db).await?.flatten();
    if let (Some(account), Some(project)) = (account, project) {
        sqlx::query("DELETE FROM drive_folders WHERE account_id = $1").bind(account).execute(db).await?;
        sqlx::query("DELETE FROM drive_refs WHERE account_id = $1 AND project_id = $2").bind(account).bind(project).execute(db).await?;
        sqlx::query("DELETE FROM drive_projects WHERE account_id = $1 AND project_id = $2").bind(account).bind(project).execute(db).await?;
    }
    leased(db, job, REBASE, |q| q.bind(account)).await
}

/// What a Google failure does to the job (never to the generation).
async fn on_google_error(st: &AppState, drive: &Drive, job: &Job, e: GoogleError, upload: bool) -> Result<(), Fault> {
    let db = &st.db;
    let words = e.to_string();
    // a rate refusal of an upload after the day's warning is Google's daily upload limit
    let daily = upload && matches!(e, GoogleError::Busy { rate: true, .. }) && over_warning(st).await;
    match e {
        _ if daily => daily_limit(st, job, &words).await,
        GoogleError::SignIn(_) => {
            drive.forget_token().await;
            pause(st, SIGN_IN_PAUSE, "Google refused the stored sign-in. Run takes-server drive connect again.", "drive_signin_refused").await;
            later(db, job, SIGN_IN_PAUSE, &words).await
        }
        GoogleError::Full(_) => {
            pause(st, FULL_PAUSE, "The Drive account is full.", "drive_full").await;
            later(db, job, FULL_PAUSE, &words).await
        }
        GoogleError::Daily(_) => daily_limit(st, job, &words).await,
        GoogleError::Busy { retry_after, .. } => retry(st, job, retry_after, &words).await,
        GoogleError::Token => {
            drive.forget_token().await;
            retry(st, job, None, &words).await
        }
        GoogleError::NotFound(_) => {
            forget_places(st, job).await?;
            retry(st, job, None, &words).await
        }
        GoogleError::Local(_) | GoogleError::Other(_) => retry(st, job, None, &words).await,
    }
}

/// The planner: while an account is connected, queues finished videos for the archive every `drive_plan_every` and
/// sweeps server-disk originals once a day. Ends when `stop` turns true.
pub async fn plan(st: AppState, drive: Arc<Drive>, mut stop: watch::Receiver<bool>) {
    let mut last_sweep: Option<Instant> = None;
    loop {
        if *stop.borrow() || stop.has_changed().is_err() {
            return;
        }
        match connected(&st.db).await {
            Ok(Some(acct)) => {
                match enqueue(&st.db).await {
                    Ok(n) if n > 0 => tracing::info!("Drive archive: {n} finished videos queued"),
                    Ok(_) => {}
                    Err(e) => tracing::warn!("Drive archive: could not queue finished videos: {e}"),
                }
                if last_sweep.is_none_or(|t| t.elapsed() >= SWEEP_EVERY) {
                    last_sweep = Some(Instant::now());
                    match sweep(&st, &drive, &acct).await {
                        Ok(0) => {}
                        Ok(n) => tracing::info!("Drive archive: {n} originals removed from the server's disk ({} days after their verified upload)", st.cfg.archive_keep_days),
                        Err(Fault::Google { e, .. }) => tracing::warn!("Drive archive: the sweep stopped: {e}"),
                        Err(Fault::Db(e)) => tracing::warn!("Drive archive: the sweep stopped: the database failed: {e}"),
                        Err(_) => tracing::warn!("Drive archive: the sweep stopped"),
                    }
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("Drive archive: could not read the connected account: {e}"),
        }
        tokio::select! {
            _ = tokio::time::sleep(st.cfg.drive_plan_every) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
    }
}

/// A job for each finished generation whose original is not archived and has none yet (oldest first, at most 500 per
/// call); how many were made.
pub async fn enqueue(db: &PgPool) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "INSERT INTO archive_jobs (generation_id)
         SELECT o.generation_id FROM outputs o JOIN generations g ON g.id = o.generation_id
          WHERE o.kind = 'original' AND o.ord = 0 AND o.archived_at IS NULL AND g.state = 2
            AND NOT EXISTS (SELECT 1 FROM archive_jobs j WHERE j.generation_id = o.generation_id)
          ORDER BY g.finished_at NULLS LAST, g.id
          LIMIT $1
         ON CONFLICT (generation_id) DO NOTHING",
    )
    .bind(ENQUEUE_BATCH)
    .execute(db)
    .await?
    .rows_affected())
}

/// The planner's daily sweep, run once now for the connected account (none connected: nothing to do); how many
/// server-disk originals were removed.
pub async fn sweep_now(st: &AppState, drive: &Drive) -> Result<u64, String> {
    let Some(acct) = connected(&st.db).await.map_err(|e| format!("the database failed: {e}"))? else {
        return Ok(0);
    };
    sweep(st, drive, &acct).await.map_err(|f| match f {
        Fault::Google { e, .. } => e.to_string(),
        Fault::Db(e) => format!("the database failed: {e}"),
        Fault::GiveUp(w) => w,
        Fault::Lost => "the sweep stopped".to_string(),
    })
}

/// Removes server-disk originals `archive_keep_days` after their verified upload (only the main original: posters,
/// previews, proxies, extra files and last frames stay). Drive's copy is checked first: when it is gone, in the trash or
/// changed, the server keeps its file and the video is archived again.
async fn sweep(st: &AppState, drive: &Drive, acct: &Account) -> Result<u64, Fault> {
    let db = &st.db;
    let mut removed = 0u64;
    let mut after = Uuid::nil();
    loop {
        let rows: Vec<(Uuid, String, Option<String>, String)> = sqlx::query_as(
            "SELECT generation_id, drive_id, drive_md5, path FROM outputs
              WHERE kind = 'original' AND ord = 0 AND archived_at IS NOT NULL AND drive_id IS NOT NULL AND removed_at IS NULL
                AND archived_at < now() - make_interval(days => $1) AND generation_id > $2
              ORDER BY generation_id LIMIT $3",
        )
        .bind(i32::try_from(st.cfg.archive_keep_days).unwrap_or(i32::MAX))
        .bind(after)
        .bind(SWEEP_BATCH)
        .fetch_all(db)
        .await?;
        let Some(last) = rows.last() else { break };
        after = last.0;
        let token = drive.access_token(db, &st.cfg.master_key, acct.id).await?;
        for (id, file_id, md5, stored) in &rows {
            match drive.google.get(&token, file_id).await {
                Ok(f) if !f.trashed && f.md5.is_some() && f.md5 == *md5 => {
                    let path = st.cfg.media_dir.join(stored);
                    match tokio::fs::remove_file(&path).await {
                        Ok(()) => removed += 1,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => {
                            tracing::warn!("could not remove the archived original of generation {id}: {e}");
                            continue;
                        }
                    }
                    sqlx::query("UPDATE outputs SET removed_at = now() WHERE generation_id = $1 AND kind = 'original' AND ord = 0").bind(id).execute(db).await?;
                }
                Ok(_) | Err(GoogleError::NotFound(_)) => {
                    tracing::warn!("the Drive copy of generation {id} is gone or changed; the server keeps its file and archives it again");
                    archive_again(db, *id).await?;
                }
                Err(GoogleError::Token) => {
                    drive.forget_token().await;
                    return Err(GoogleError::Token.into());
                }
                Err(e) => tracing::warn!("could not check the Drive copy of generation {id}: {e}; the server keeps its file for now"),
            }
        }
    }
    Ok(removed)
}

/// Marks a video as not archived (its Drive copy is gone) and opens its job again, in one transaction (the seq lock
/// first, ruling Q15). The editor's app shows it as not archived until the new copy is verified. The `_index` sheet
/// holds the video's row with the dead link; the job keeps `index_sent_at`, so the new archive writes over that row.
async fn archive_again(db: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    sqlx::query("UPDATE generations SET archived_at = NULL WHERE id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE outputs SET drive_id = NULL, drive_md5 = NULL, archived_at = NULL WHERE generation_id = $1 AND kind = 'original' AND ord = 0")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE archive_jobs SET state = 0, attempt = 0, run_after = now(), folder_id = NULL, video_id = NULL, prompt_id = NULL, json_id = NULL,
                refs_done = false, indexed_at = NULL, done_at = NULL, last_error = 'the Drive copy was gone; archived again',
                lease_until = NULL, lease_token = NULL, updated_at = now()
          WHERE generation_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Why `original_from_drive` has no file to stream. The words never hold a token.
#[derive(Debug)]
pub enum OriginalError {
    /// Drive says the copy does not exist (deleted there for good; a copy in the trash still downloads): trying again
    /// cannot help.
    Gone(String),
    /// Anything else (no account connected, a sign-in Google refused, Google busy, failing or not reached): it may
    /// work later.
    Unavailable(String),
}

/// The original of finished video `id` (its Drive copy `file_id`) from Drive, for `GET /v1/generations/{id}/original`
/// once the server's copy is gone. The answer streams.
pub async fn original_from_drive(st: &AppState, id: Uuid, file_id: &str) -> Result<reqwest::Response, OriginalError> {
    use OriginalError::Unavailable;
    let drive = st.drive.as_ref().ok_or_else(|| Unavailable("the Drive archive is not set up on this server".to_string()))?;
    let db_failed = |e: sqlx::Error| Unavailable(format!("the database failed: {e}"));
    let acct = connected(&st.db).await.map_err(db_failed)?.ok_or_else(|| Unavailable("no Drive account is connected".to_string()))?;
    let token = drive.access_token(&st.db, &st.cfg.master_key, acct.id).await.map_err(|e| Unavailable(e.to_string()))?;
    match drive.google.download(&token, file_id).await {
        Ok(r) => Ok(r),
        Err(GoogleError::NotFound(words)) => {
            // with `drive.file` an account sees only the files it made: "not found" says the copy is gone only when the
            // Google account connected now is the one that made it (connected again or not)
            let maker: Option<String> =
                sqlx::query_scalar("SELECT a.email FROM archive_jobs j JOIN drive_accounts a ON a.id = j.account_id WHERE j.generation_id = $1")
                    .bind(id)
                    .fetch_optional(&st.db)
                    .await
                    .map_err(db_failed)?;
            match maker {
                Some(m) if !m.eq_ignore_ascii_case(&acct.email) => {
                    Err(Unavailable(format!("the copy was made by another Google account than the one connected now ({words})")))
                }
                _ => Err(OriginalError::Gone(words)),
            }
        }
        Err(e) => {
            if matches!(e, GoogleError::Token) {
                drive.forget_token().await;
            }
            Err(Unavailable(e.to_string()))
        }
    }
}
