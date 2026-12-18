//! The company's Google Drive, as the routes use it (`http/company_drive.rs`; docs/v2/LAPTOP.md, "As built: one
//! company Google Drive").
//!
//! - **The owner connects it once**, in the app: the app signs the company's Google account in (the desktop way,
//!   with PKCE) and hands this server the refresh token. The server proves it works, seals it with the master key and
//!   keeps it in `drive_accounts`. Nobody else ever signs in to Google for Drive.
//! - **Send to Drive.** For each file the laptop asks for an upload (`open_upload`). The server checks the take, makes
//!   sure the folders are there (`Tavio Generator`, then one per project), opens a resumable upload at Google for
//!   exactly that file and answers the address the bytes go to. The laptop sends the file straight to Google, with no
//!   token; no file ever passes through this server.
//! - **The laptop is not believed.** When it says the file has arrived (`confirm`), the server asks Google for the
//!   file's facts with its own sign-in, and records the link only when it is the file of the upload it opened: marked
//!   with the take's id, in that folder, of that size, not in the bin.
//! - **When Google ends the sign-in** (`invalid_grant`; every 7 days while the Google app is in "Testing"), the
//!   account is marked `needs_connect_at`, uploads are refused with `drive_not_connected`, and nothing is lost: the
//!   laptops wait and go on when the owner has connected again.
//!
//! Nothing in the Drive is ever deleted by this server.

use std::collections::HashMap;
use std::time::Duration;

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;
use takes_core::wire::{DriveFolderView, DriveStatusView, DriveUpload, DriveUploadBody};
use uuid::Uuid;

use super::google::{Facts, Google, GoogleError, Secret};
use super::{clean_name, connected, Account, Drive};
use crate::auth::{audit, audit_by, Auth, Role};
use crate::error::ApiError;
use crate::http::projects::SEQ_LOCK;
use crate::{crypto, AppState, Config};

/// The one permission asked of Google for Drive: the files and folders this app itself puts there, nothing else of
/// the Drive.
pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
/// The folder at the top of the company Drive; each project has its own folder inside it.
pub const ROOT_NAME: &str = "Tavio Generator";
/// Google forgets an upload that was not finished after a week. The laptops are told a day less.
const UPLOAD_LIFE: Duration = Duration::from_secs(6 * 24 * 3600);
/// How long a folder that Google said is in place is taken to be (one question per folder a minute, not per file).
const SEEN_FOR: Duration = Duration::from_secs(60);
/// With `TAKES_DRIVE_UPLOAD_BEARER=1`: an access token handed to a laptop is good for at least this long.
const BEARER_AT_LEAST: Duration = Duration::from_secs(20 * 60);

pub fn off() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "drive_off", "Google Drive is not set up for this team yet.")
}

/// No company account is connected, or Google ended its sign-in: only the owner can change that.
pub fn not_connected() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "drive_not_connected", "Your team's Google Drive is not connected yet. Ask the owner.")
}

fn busy() -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "drive_busy", "Google Drive could not be reached. Try again in a moment.")
}

fn refused() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "drive_refused", "Google Drive refused this. Try again in a moment.")
}

fn conflict(code: &'static str, message: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message.to_string())
}

fn bad_request(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

/// A failed Google call that is nobody's sign-in: busy, full, a daily limit, or a plain no.
fn plain(what: &str, e: &GoogleError) -> ApiError {
    tracing::warn!("company Drive, {what}: {e}");
    match e {
        GoogleError::SignIn(_) => not_connected(),
        GoogleError::Token | GoogleError::Busy { .. } => busy(),
        GoogleError::Full(_) => conflict("drive_full", "Your team's Google Drive is full. Tell the owner."),
        GoogleError::Daily(_) => conflict("drive_limit", "Google Drive takes no more files today. Send to Drive again tomorrow."),
        GoogleError::Local(_) => ApiError::internal(),
        GoogleError::NotFound(_) | GoogleError::Other(_) => refused(),
    }
}

/// What went wrong inside one of the steps below: a Google call (`trouble` decides what it means) or an answer that
/// is ready.
enum Fail {
    Google(&'static str, GoogleError),
    Api(ApiError),
}

impl From<ApiError> for Fail {
    fn from(e: ApiError) -> Fail {
        Fail::Api(e)
    }
}

impl From<sqlx::Error> for Fail {
    fn from(e: sqlx::Error) -> Fail {
        Fail::Api(ApiError::from(e))
    }
}

/// A Google call's result with the name of what was being done (for the log).
trait Named<T> {
    fn named(self, what: &'static str) -> Result<T, Fail>;
}

impl<T> Named<T> for Result<T, GoogleError> {
    fn named(self, what: &'static str) -> Result<T, Fail> {
        self.map_err(|e| Fail::Google(what, e))
    }
}

/// What a failed Google call means for the caller. Two kinds change something first: a sign-in Google has ended is
/// written down (the owner is asked to connect again), and an access token Google refused is dropped, so the next
/// call gets a new one.
async fn trouble(st: &AppState, drive: &Drive, account: &Account, fail: Fail) -> ApiError {
    let (what, e) = match fail {
        Fail::Api(e) => return e,
        Fail::Google(what, e) => (what, e),
    };
    match &e {
        GoogleError::SignIn(words) => {
            tracing::warn!("company Drive, {what}: {e}");
            drive.forget_token().await;
            let marked = sqlx::query(
                "UPDATE drive_accounts SET needs_connect_at = now(), last_error = $2, last_error_at = now() WHERE id = $1 AND enabled AND needs_connect_at IS NULL",
            )
            .bind(account.id)
            .bind(words)
            .execute(&st.db)
            .await
            .map(|r| r.rows_affected())
            .unwrap_or(0);
            if marked > 0 {
                audit(&st.db, None, "drive_sign_in_ended", &account.email, json!({ "account": account.id.to_string(), "google_said": words })).await;
            }
            not_connected()
        }
        GoogleError::Token => {
            drive.forget_token().await;
            plain(what, &e)
        }
        _ => plain(what, &e),
    }
}

/// The connected company account with an access token for it.
async fn signed_in(st: &AppState) -> Result<(&Drive, Account, Secret), ApiError> {
    let drive = st.drive.as_deref().ok_or_else(off)?;
    let account = connected(&st.db).await?.ok_or_else(not_connected)?;
    match drive.access_token(&st.db, &st.cfg.master_key, account.id).await {
        Ok(token) => Ok((drive, account, token)),
        Err(e) => Err(trouble(st, drive, &account, Fail::Google("the sign-in", e)).await),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Connected or not
// ---------------------------------------------------------------------------------------------------------------

/// Whether the company Drive can be used. `owner`: also whose Google account it is, since when and who connected it
/// (only the owner is ever told). Never a token.
pub async fn status(st: &AppState, owner: bool) -> Result<DriveStatusView, ApiError> {
    let row: Option<(String, bool, i64, Option<String>)> = sqlx::query_as(
        "SELECT a.email, a.needs_connect_at IS NOT NULL, (extract(epoch FROM a.connected_at) * 1000)::bigint, u.name
           FROM drive_accounts a LEFT JOIN users u ON u.id = a.connected_by WHERE a.enabled AND a.company",
    )
    .fetch_optional(&st.db)
    .await?;
    let set_up = st.drive.is_some();
    Ok(match row {
        Some((email, ended, since, by)) if set_up => DriveStatusView {
            set_up,
            connected: !ended,
            needs_connect: ended,
            email: owner.then_some(email),
            since: owner.then_some(since),
            by: by.filter(|_| owner),
        },
        _ => DriveStatusView { set_up, connected: false, needs_connect: false, email: None, since: None, by: None },
    })
}

/// The owner connects the company's Google account: `refresh_token` is what the owner's app got from Google's
/// desktop sign-in. The server proves that it works (it gets an access token with it and reads whose account it is),
/// seals it and keeps it. One company account at a time: another one that was connected is switched off (its sign-in
/// dropped; its files stay in its Drive). The same Google account again keeps its folders and links.
pub async fn connect(st: &AppState, auth: &Auth, refresh_token: &str) -> Result<DriveStatusView, ApiError> {
    let drive = st.drive.as_deref().ok_or_else(off)?;
    let text = refresh_token.trim();
    if text.is_empty() || text.len() > 4096 || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad_request("That is not a Google sign-in."));
    }
    let refresh = Secret::new(text.to_string());
    let said_no = || ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "drive_sign_in_refused", "Google did not accept this sign-in. Press Connect again.");
    let tokens = match drive.google.refresh(&refresh).await {
        Ok(t) => t,
        Err(e @ GoogleError::SignIn(_)) => {
            tracing::warn!("company Drive, connect: {e}");
            return Err(said_no());
        }
        Err(e) => return Err(plain("connect", &e)),
    };
    // a person can untick the Drive box on Google's page: such a sign-in is of no use
    if tokens.scope.as_deref().is_some_and(|granted| !granted.split(' ').any(|s| s == SCOPE)) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "drive_no_permission",
            "Google did not give Tavio Generator the permission for Drive. Connect again and leave its box ticked.",
        ));
    }
    let email = match drive.google.account_email(&tokens.access).await {
        Ok(email) => email,
        Err(e @ (GoogleError::SignIn(_) | GoogleError::Token)) => {
            tracing::warn!("company Drive, connect: {e}");
            return Err(said_no());
        }
        Err(e) => return Err(plain("connect", &e)),
    };
    let sealed = crypto::seal(&st.cfg.master_key, refresh.expose().as_bytes());
    let mut tx = st.db.begin().await?;
    let replaced: Vec<String> = sqlx::query_scalar(
        "UPDATE drive_accounts SET enabled = false, disconnected_at = now(), refresh_token_enc = ''::bytea
          WHERE enabled AND NOT (company AND lower(email) = lower($1)) RETURNING email",
    )
    .bind(&email)
    .fetch_all(&mut *tx)
    .await?;
    let again: Option<Uuid> = sqlx::query_scalar(
        "UPDATE drive_accounts
            SET enabled = true, refresh_token_enc = $2, needs_connect_at = NULL, connected_at = now(), connected_by = $3,
                disconnected_at = NULL, last_error = NULL, last_error_at = NULL
          WHERE id = (SELECT id FROM drive_accounts WHERE company AND lower(email) = lower($1) ORDER BY enabled DESC, connected_at DESC LIMIT 1)
          RETURNING id",
    )
    .bind(&email)
    .bind(&sealed)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let id = match again {
        Some(id) => id,
        None => {
            sqlx::query_scalar("INSERT INTO drive_accounts (email, refresh_token_enc, root_name, root_folder_id, connected_by, company) VALUES ($1, $2, $3, '', $4, true) RETURNING id")
                .bind(&email)
                .bind(&sealed)
                .bind(ROOT_NAME)
                .bind(auth.user_id)
                .fetch_one(&mut *tx)
                .await?
        }
    };
    tx.commit().await?;
    drive.keep_token(id, tokens.access, tokens.expires_in).await;
    audit_by(&st.db, auth, "drive_connected", &email, json!({ "account": id.to_string(), "again": again.is_some(), "replaced": replaced })).await;
    status(st, true).await
}

/// Forgets the stored sign-in of the connected company account (also one Google has ended). `google`: tell Google
/// too, best effort. The files stay in the Drive, and what the takes say of them stays. `None`: none was connected.
async fn forget(db: &PgPool, master_key: &[u8; 32], google: Option<&Google>) -> Result<Option<(Uuid, String, bool)>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let row: Option<(Uuid, String, Vec<u8>)> = sqlx::query_as("SELECT id, email, refresh_token_enc FROM drive_accounts WHERE enabled AND company FOR UPDATE").fetch_optional(&mut *tx).await?;
    let Some((id, email, sealed)) = row else { return Ok(None) };
    sqlx::query("UPDATE drive_accounts SET enabled = false, disconnected_at = now(), needs_connect_at = NULL, refresh_token_enc = ''::bytea WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    // best effort: the stored sign-in is gone either way
    let told = match (google, crypto::open(master_key, &sealed).ok().and_then(|plain| String::from_utf8(plain).ok())) {
        (Some(google), Some(token)) => google.revoke(&Secret::new(token)).await.is_ok(),
        _ => false,
    };
    Ok(Some((id, email, told)))
}

/// The owner disconnects the company Drive.
pub async fn disconnect(st: &AppState, auth: &Auth) -> Result<DriveStatusView, ApiError> {
    let drive = st.drive.as_deref();
    if let Some((id, email, told)) = forget(&st.db, &st.cfg.master_key, drive.map(|d| &d.google)).await? {
        if let Some(drive) = drive {
            drive.forget_token().await;
        }
        audit_by(&st.db, auth, "drive_disconnected", &email, json!({ "account": id.to_string(), "google_told": told })).await;
    }
    status(st, true).await
}

/// `takes-server drive status`: one line. Never a token.
pub async fn status_line(db: &PgPool, cfg: &Config) -> Result<String, String> {
    let off = if cfg.google_signin_configured() { "" } else { "; TAKES_GOOGLE_SIGNIN_CLIENT_ID and _SECRET are not set, so nothing can be sent" };
    let row: Option<(String, String, Option<String>, Option<String>, i64)> = sqlx::query_as(
        "SELECT a.email, to_char(a.connected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), u.name,
                CASE WHEN a.needs_connect_at IS NOT NULL THEN to_char(a.needs_connect_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI') END,
                (SELECT count(*) FROM outputs o WHERE o.drive_account = a.id)
           FROM drive_accounts a LEFT JOIN users u ON u.id = a.connected_by WHERE a.enabled AND a.company",
    )
    .fetch_optional(db)
    .await
    .map_err(|e| format!("the database failed: {e}"))?;
    let Some((email, since, by, ended, files)) = row else {
        return Ok(format!("drive: no company Google account is connected (the owner connects it in the app: Settings > Company Google Drive){off}"));
    };
    let by = by.map(|name| format!(" by {name}")).unwrap_or_default();
    let ended = ended.map(|at| format!("; Google ended the sign-in on {at} UTC: the owner has to connect again in the app")).unwrap_or_default();
    Ok(format!("drive: the company account {email}, connected {since} UTC{by}; {files} files sent there{ended}{off}"))
}

/// `takes-server drive disconnect`: forgets the stored sign-in. Nothing in the Drive is deleted.
pub async fn disconnect_line(db: &PgPool, cfg: &Config) -> Result<String, String> {
    let google = Google::new(cfg).ok();
    match forget(db, &cfg.master_key, google.as_ref()).await.map_err(|e| format!("the database failed: {e}"))? {
        None => Ok("drive: no company Google account is connected; nothing to do".to_string()),
        Some((id, email, told)) => {
            audit(db, None, "drive_disconnected", &email, json!({ "account": id.to_string(), "google_told": told })).await;
            let google_words = if told { "Google's access was ended" } else { "Google could not be told: remove the app's access at https://myaccount.google.com/permissions" };
            Ok(format!("drive: disconnected from {email}; the files stay in its Drive; {google_words}"))
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Folders
// ---------------------------------------------------------------------------------------------------------------

/// A project's folder in the company Drive.
#[derive(Clone)]
struct Folder {
    id: String,
    link: String,
}

fn folder_link(f: &Facts) -> String {
    f.link.clone().unwrap_or_else(|| format!("https://drive.google.com/drive/folders/{}", f.id))
}

async fn folder_row(db: &PgPool, account: Uuid, project: Uuid) -> Result<Option<(Folder, String)>, sqlx::Error> {
    let row: Option<(String, Option<String>, String)> = sqlx::query_as("SELECT folder_id, link, folder_name FROM drive_projects WHERE account_id = $1 AND project_id = $2")
        .bind(account)
        .bind(project)
        .fetch_optional(db)
        .await?;
    Ok(row.map(|(id, link, name)| {
        let link = link.filter(|l| !l.is_empty()).unwrap_or_else(|| format!("https://drive.google.com/drive/folders/{id}"));
        (Folder { id, link }, name)
    }))
}

/// True when the folder `id` is still in the Drive and not in the bin. Asked of Google at most once a minute.
async fn in_place(drive: &Drive, token: &Secret, id: &str) -> Result<bool, Fail> {
    if id.is_empty() {
        return Ok(false);
    }
    if drive.seen(id, SEEN_FOR) {
        return Ok(true);
    }
    let there = match drive.google.facts(token, id).await {
        Ok(f) => f.folder && !f.trashed,
        Err(GoogleError::NotFound(_)) => false,
        Err(e) => return Err(Fail::Google("looking at a folder", e)),
    };
    drive.set_seen(id, there);
    Ok(there)
}

/// The project's folder in the company Drive, made when it is not there: `Tavio Generator` at the top of the Drive,
/// and in it one folder per project, named after the project (a name another project's folder has gets " (2)", "
/// (3)" ...). The ids are kept in the database. A folder that was deleted or put in the bin is made again (what was
/// in it is not sent again by itself). One request at a time makes folders, so two never make the same one.
async fn project_folder(st: &AppState, drive: &Drive, account: &Account, token: &Secret, project: Uuid, project_name: &str) -> Result<Folder, Fail> {
    if let Some((folder, _)) = folder_row(&st.db, account.id, project).await? {
        if drive.seen(&folder.id, SEEN_FOR) {
            return Ok(folder);
        }
    }
    let _one = drive.lock_outer(&format!("company folders {}", account.id)).await;
    let mut root: String = sqlx::query_scalar("SELECT root_folder_id FROM drive_accounts WHERE id = $1").bind(account.id).fetch_one(&st.db).await?;
    if !in_place(drive, token, &root).await? {
        let top = match drive.google.find_folder(token, "root", ROOT_NAME).await.named("looking for the top folder")? {
            Some(found) => found,
            None => drive.google.new_folder(token, "root", ROOT_NAME).await.named("making the top folder")?,
        };
        sqlx::query("UPDATE drive_accounts SET root_folder_id = $2 WHERE id = $1").bind(account.id).bind(&top.id).execute(&st.db).await?;
        drive.set_seen(&top.id, true);
        root = top.id;
    }
    let before = folder_row(&st.db, account.id, project).await?;
    if let Some((folder, _)) = &before {
        if in_place(drive, token, &folder.id).await? {
            return Ok(folder.clone());
        }
    }
    let name = match before {
        // made again under the name it had
        Some((_, name)) => name,
        None => {
            let base = clean_name(project_name, 100, "Project");
            let taken: Vec<String> = sqlx::query_scalar("SELECT folder_name FROM drive_projects WHERE account_id = $1").bind(account.id).fetch_all(&st.db).await?;
            let mut name = base.clone();
            let mut n = 2;
            // whatever the case: a PC that syncs the Drive cannot keep "Ads" and "ads" side by side
            while taken.iter().any(|t| t.to_lowercase() == name.to_lowercase()) {
                name = format!("{base} ({n})");
                n += 1;
            }
            name
        }
    };
    // a folder of that name that is there with no record (a try that was cut off) is taken, not made twice
    let made = match drive.google.find_folder(token, &root, &name).await.named("looking for a project's folder")? {
        Some(found) => found,
        None => drive.google.new_folder(token, &root, &name).await.named("making a project's folder")?,
    };
    let folder = Folder { link: folder_link(&made), id: made.id };
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO drive_projects (account_id, project_id, folder_name, folder_id, link, anyone) VALUES ($1, $2, $3, $4, $5, false)
         ON CONFLICT (account_id, project_id) DO UPDATE SET folder_id = excluded.folder_id, link = excluded.link, anyone = false",
    )
    .bind(account.id)
    .bind(project)
    .bind(&name)
    .bind(&folder.id)
    .bind(&folder.link)
    .execute(&mut *tx)
    .await?;
    // the project gets a new `seq`: the app of everyone in it learns of the folder
    sqlx::query("UPDATE projects SET own_drive_at = clock_timestamp() WHERE id = $1").bind(project).execute(&mut *tx).await?;
    tx.commit().await?;
    drive.set_seen(&folder.id, true);
    Ok(folder)
}

/// The folder of each of the projects `ids` in the connected company Drive: its link and whether anyone with the link
/// can view it. A project nothing was sent of is not in the answer.
pub(crate) async fn folders_of(db: &PgPool, ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<DriveFolderView>>, ApiError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT d.project_id, COALESCE(d.link, ''), d.anyone FROM drive_projects d JOIN drive_accounts a ON a.id = d.account_id AND a.enabled AND a.company
          WHERE d.project_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(project, link, anyone)| (project, vec![DriveFolderView { by: String::new(), by_name: String::new(), link, anyone }])).collect())
}

/// "Anyone with the link can view" for the project's folder, on or off: set (or taken back) on the folder at Google,
/// then written down. The project and its takes in that folder get a new `seq`, so every app shows or hides its
/// "Open in Drive" within seconds. For managers and the owner. Answers `{anyone, link}`.
pub async fn share(st: &AppState, auth: &Auth, project: Uuid, anyone: bool) -> Result<Value, ApiError> {
    auth.require(Role::Manager)?;
    if sqlx::query_scalar::<_, i32>("SELECT 1 FROM projects WHERE id = $1").bind(project).fetch_optional(&st.db).await?.is_none() {
        return Err(ApiError::not_found());
    }
    let (drive, account, token) = signed_in(st).await?;
    let no_folder = || conflict("drive_no_folder", "This project has no folder in your team's Google Drive yet. Send it to Drive first.");
    let (folder, _) = folder_row(&st.db, account.id, project).await?.ok_or_else(no_folder)?;
    match in_place(drive, &token, &folder.id).await {
        Ok(true) => {}
        Ok(false) => return Err(conflict("drive_no_folder", "The folder is no longer in your team's Google Drive. Send the project to Drive again.")),
        Err(fail) => return Err(trouble(st, drive, &account, fail).await),
    }
    if let Err(e) = drive.google.share(&token, &folder.id, anyone).await {
        return Err(trouble(st, drive, &account, Fail::Google("who can view a folder", e)).await);
    }
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    sqlx::query("UPDATE drive_projects SET anyone = $3 WHERE account_id = $1 AND project_id = $2").bind(account.id).bind(project).bind(anyone).execute(&mut *tx).await?;
    sqlx::query("UPDATE projects SET own_drive_at = clock_timestamp() WHERE id = $1").bind(project).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE generations g SET own_drive_at = clock_timestamp() FROM outputs o
          WHERE o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0 AND o.drive_account = $1 AND g.project_id = $2",
    )
    .bind(account.id)
    .bind(project)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    audit_by(&st.db, auth, "drive_folder_link", &project.to_string(), json!({ "anyone": anyone })).await;
    Ok(json!({ "anyone": anyone, "link": folder.link }))
}

// ---------------------------------------------------------------------------------------------------------------
// Send to Drive
// ---------------------------------------------------------------------------------------------------------------

/// A file's type by the end of its name: what a take's full file can be.
fn mime_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("mp4") => "video/mp4",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn file_link(f: &Facts) -> String {
    f.link.clone().unwrap_or_else(|| super::link(&f.id))
}

fn already(link: &str, open: bool) -> ApiError {
    conflict("in_drive", "This file is already in your team's Google Drive.").with("link", link).with("open", open)
}

/// The take's row as both steps below need it.
#[derive(sqlx::FromRow)]
struct Take {
    state: i16,
    project_id: Uuid,
    project_name: String,
    has_file: bool,
    place: Option<String>,
    device: Option<String>,
    drive_id: Option<String>,
    drive_link: Option<String>,
    /// Anyone with the link can view the copy that is in Drive already.
    drive_open: bool,
}

/// The caller's own take `id`, finished and with a full file. 404, 409 `not_finished`, 409 `no_file`.
async fn own_take(st: &AppState, auth: &Auth, id: Uuid) -> Result<Take, ApiError> {
    let take: Option<Take> = sqlx::query_as(
        "SELECT g.state, g.project_id, p.name AS project_name, o.generation_id IS NOT NULL AS has_file, o.place, o.device,
                o.own_drive_id AS drive_id, o.own_drive_link AS drive_link,
                (o.drive_account IS NULL OR COALESCE((SELECT d.anyone FROM drive_projects d WHERE d.account_id = o.drive_account AND d.project_id = g.project_id), false)) AS drive_open
           FROM generations g JOIN projects p ON p.id = g.project_id
           LEFT JOIN outputs o ON o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0
          WHERE g.id = $1 AND g.user_id = $2",
    )
    .bind(id)
    .bind(auth.user_id)
    .fetch_optional(&st.db)
    .await?;
    let take = take.ok_or_else(ApiError::not_found)?;
    if take.state != 2 {
        return Err(conflict("not_finished", "Only a finished take has a file to send."));
    }
    if !take.has_file {
        return Err(conflict("no_file", "This take has no full file."));
    }
    Ok(take)
}

/// Writes down that the take's full file is in the company Drive as `file`, and gives the take a new `seq`, so every
/// app that sees it says "In Drive" within seconds. Answers `{ok, link, open}` (`open`: anyone with the link can view
/// it now).
async fn record(st: &AppState, auth: &Auth, account: &Account, generation: Uuid, project: Uuid, file: &Facts) -> Result<Value, ApiError> {
    let link = file_link(file);
    let mut tx = st.db.begin().await?;
    // the lock of the `seq` trigger first, before any row lock (the order every writer of synced rows keeps)
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE outputs SET own_drive_id = $2, own_drive_link = $3, own_drive_at = now(), drive_account = $4
          WHERE generation_id = $1 AND kind = 'original' AND ord = 0",
    )
    .bind(generation)
    .bind(&file.id)
    .bind(&link)
    .bind(account.id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE generations SET own_drive_at = clock_timestamp() WHERE id = $1").bind(generation).execute(&mut *tx).await?;
    sqlx::query("UPDATE drive_uploads SET done_at = now() WHERE generation_id = $1").bind(generation).execute(&mut *tx).await?;
    let open: Option<bool> = sqlx::query_scalar("SELECT anyone FROM drive_projects WHERE account_id = $1 AND project_id = $2").bind(account.id).bind(project).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    audit_by(&st.db, auth, "drive_file", &generation.to_string(), json!({ "drive_id": file.id, "bytes": file.size })).await;
    Ok(json!({ "ok": true, "link": link, "open": open.unwrap_or(false) }))
}

/// True when `file` is what the upload opened for `generation` left in `folder`: marked with the take's id (only this
/// server's own sign-in can write that mark), in that folder, of that size, under that name, and not in the bin.
fn is_the_upload(file: &Facts, generation: Uuid, folder: &str, name: &str, bytes: i64) -> bool {
    !file.folder
        && !file.trashed
        && file.take.as_deref() == Some(generation.to_string().as_str())
        && file.parents.iter().any(|p| p == folder)
        && file.size.and_then(|s| i64::try_from(s).ok()) == Some(bytes)
        && file.name == name
}

/// `POST /v1/drive/uploads`: one of the caller's own finished takes, whose full file is on the laptop that asks
/// (`device`), is to go to the company Drive. Answers the upload's address and until when it is good, and nothing else
/// (with `TAKES_DRIVE_UPLOAD_BEARER=1` also a short-lived access token, for the case that Google does not take the
/// address alone). `renew`: only that token again, for an upload that is under way.
pub async fn open_upload(st: &AppState, auth: &Auth, device: &str, ask: &DriveUploadBody) -> Result<DriveUpload, ApiError> {
    let generation: Uuid = ask.generation.trim().parse().map_err(|_| ApiError::not_found())?;
    let take = own_take(st, auth, generation).await?;
    if let (Some(_), Some(link)) = (&take.drive_id, &take.drive_link) {
        return Err(already(link, take.drive_open));
    }
    if take.place.as_deref() != Some("laptop") || take.device.as_deref() != Some(device) {
        return Err(conflict("not_on_this_laptop", "The full file of this take is not on this laptop."));
    }
    if ask.renew {
        return renew(st, auth, generation).await;
    }
    let max = i64::try_from(st.cfg.max_output_bytes).unwrap_or(i64::MAX);
    if ask.bytes < 1 || ask.bytes > max {
        return Err(bad_request("That file cannot be sent: it is empty or too big."));
    }
    let name = clean_name(&ask.name, 200, "");
    if name.is_empty() {
        return Err(bad_request("The file needs a name."));
    }
    let mime = match ask.mime.as_deref().map(str::trim) {
        Some(m @ ("video/mp4" | "image/png" | "image/jpeg" | "image/webp")) => m,
        _ => mime_of(&name),
    };
    let (drive, account, token) = signed_in(st).await?;
    let opened = async {
        let folder = project_folder(st, drive, &account, &token, take.project_id, &take.project_name).await?;
        // An upload was opened for this take before: Google may have the whole file already (the laptop was closed
        // between Google's last answer and its note to this server, and the old address ran out). It is written
        // down and not sent a second time.
        let before: Option<(String, i64)> = sqlx::query_as("SELECT name, bytes FROM drive_uploads WHERE generation_id = $1 AND account_id = $2").bind(generation).bind(account.id).fetch_optional(&st.db).await?;
        if let Some((old_name, old_bytes)) = before {
            if let Some(file) = drive.google.find_take(&token, &folder.id, &generation.to_string()).await.named("looking for a file that was sent before")? {
                if is_the_upload(&file, generation, &folder.id, &old_name, old_bytes) {
                    let said = record(st, auth, &account, generation, take.project_id, &file).await?;
                    return Err(Fail::Api(already(said["link"].as_str().unwrap_or(""), said["open"] == true)));
                }
            }
        }
        let address = drive.google.open_upload(&token, &folder.id, &name, mime, ask.bytes as u64, &generation.to_string()).await.named("opening an upload")?;
        sqlx::query(
            "INSERT INTO drive_uploads (generation_id, account_id, folder_id, name, bytes, opened_by, device) VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (generation_id) DO UPDATE SET account_id = excluded.account_id, folder_id = excluded.folder_id, name = excluded.name, bytes = excluded.bytes,
               opened_by = excluded.opened_by, device = excluded.device, opens = drive_uploads.opens + 1, opened_at = now(), done_at = NULL",
        )
        .bind(generation)
        .bind(account.id)
        .bind(&folder.id)
        .bind(&name)
        .bind(ask.bytes)
        .bind(auth.user_id)
        .bind(device)
        .execute(&st.db)
        .await?;
        Ok::<_, Fail>(address)
    }
    .await;
    let address = match opened {
        Ok(address) => address,
        Err(fail) => return Err(trouble(st, drive, &account, fail).await),
    };
    let bearer = if st.cfg.drive_upload_bearer { Some(bearer(st, auth, drive, &account, generation).await?) } else { None };
    let expires_at = chrono::Utc::now().timestamp() + UPLOAD_LIFE.as_secs() as i64;
    Ok(DriveUpload { upload_url: Some(address.into()), expires_at: Some(expires_at), bearer })
}

/// An access token of the company account for a laptop's upload requests (only with `TAKES_DRIVE_UPLOAD_BEARER=1`).
/// It is good for an hour at most; every hand-out is an audit row (who, for which take; never the token).
async fn bearer(st: &AppState, auth: &Auth, drive: &Drive, account: &Account, generation: Uuid) -> Result<String, ApiError> {
    match drive.access_token_for(&st.db, &st.cfg.master_key, account.id, BEARER_AT_LEAST).await {
        Ok((token, _)) => {
            audit_by(&st.db, auth, "drive_token_handed_out", &generation.to_string(), json!({ "account": account.id.to_string() })).await;
            Ok(token.expose().to_string())
        }
        Err(e) => Err(trouble(st, drive, account, Fail::Google("a token for a laptop", e)).await),
    }
}

/// `renew`: the laptop still has its upload's address and asks for a token to go on with. Without the switch there
/// is none to give: Google wanted a token for an upload address, which is the case the switch is for.
async fn renew(st: &AppState, auth: &Auth, generation: Uuid) -> Result<DriveUpload, ApiError> {
    if !st.cfg.drive_upload_bearer {
        tracing::warn!("company Drive: a laptop says Google wants a sign-in for an upload address. Set TAKES_DRIVE_UPLOAD_BEARER=1 and start the server again.");
        return Err(conflict("drive_no_token", "Google did not take the file from this laptop. Tell the owner: the team server needs a setting changed."));
    }
    let (drive, account, _) = signed_in(st).await?;
    let open: Option<i32> = sqlx::query_scalar("SELECT 1 FROM drive_uploads WHERE generation_id = $1 AND account_id = $2 AND opened_by = $3 AND done_at IS NULL")
        .bind(generation)
        .bind(account.id)
        .bind(auth.user_id)
        .fetch_optional(&st.db)
        .await?;
    if open.is_none() {
        return Err(conflict("drive_no_upload", "This file is not being sent."));
    }
    Ok(DriveUpload { upload_url: None, expires_at: None, bearer: Some(bearer(st, auth, drive, &account, generation).await?) })
}

/// `PUT /v1/generations/{id}/drive` `{file_id}`: the laptop says Google has the whole file, as `file_id`. That is
/// not believed: the server reads the file's facts from Google with its own sign-in and records the link only when it
/// is the file of the upload it opened for this take (`is_the_upload`). Anything else is 409 `drive_wrong_file`. Said
/// twice, it answers the same.
pub async fn confirm(st: &AppState, auth: &Auth, generation: Uuid, file_id: &str) -> Result<Value, ApiError> {
    let wrong = || conflict("drive_wrong_file", "That is not the file this take was sent as. Send it to Drive again.");
    if !(1..=200).contains(&file_id.len()) || !file_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(bad_request("That is not a file in Google Drive."));
    }
    let take = own_take(st, auth, generation).await?;
    if let (Some(id), Some(link)) = (&take.drive_id, &take.drive_link) {
        return if id == file_id { Ok(json!({ "ok": true, "link": link, "open": take.drive_open })) } else { Err(already(link, take.drive_open)) };
    }
    let opened: Option<(Uuid, String, String, i64)> = sqlx::query_as("SELECT account_id, folder_id, name, bytes FROM drive_uploads WHERE generation_id = $1 AND opened_by = $2")
        .bind(generation)
        .bind(auth.user_id)
        .fetch_optional(&st.db)
        .await?;
    let Some((opened_in, folder, name, bytes)) = opened else {
        audit_by(&st.db, auth, "drive_file_refused", &generation.to_string(), json!({ "why": "no upload was opened" })).await;
        return Err(wrong());
    };
    let (drive, account, token) = signed_in(st).await?;
    let file = match drive.google.facts(&token, file_id).await {
        Ok(file) => Some(file),
        Err(GoogleError::NotFound(_)) => None,
        Err(e) => return Err(trouble(st, drive, &account, Fail::Google("reading a file's facts", e)).await),
    };
    match file.filter(|f| opened_in == account.id && is_the_upload(f, generation, &folder, &name, bytes)) {
        Some(file) => record(st, auth, &account, generation, take.project_id, &file).await,
        None => {
            tracing::warn!("company Drive: a laptop named a file for the take {generation} that is not the upload opened for it");
            audit_by(&st.db, auth, "drive_file_refused", &generation.to_string(), json!({ "why": "not the file of the upload that was opened" })).await;
            Err(wrong())
        }
    }
}
