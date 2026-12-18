//! App updates through the team server, so no third-party host is involved.
//!
//! `GET /v1/app/update/{target}/{arch}/{current_version}` answers the app's updater from
//! `TAKES_RELEASES_DIR/latest.json`: 204 when nothing newer is published for that platform, else the updater's JSON
//! `{version, notes, pub_date, url, signature}`. `GET /v1/app/files/{name}` streams the installer files of that folder,
//! and `newest_installer` finds the one `GET /download` (in `pages`) hands to a person who has no app yet.
//! Both are public (no token): an installer and its signature hold nothing secret, and an editor whose session ended
//! must still get a fixed version. Without `TAKES_RELEASES_DIR` updates are off: every check answers 204 and every
//! file 404.
//!
//! `latest.json` is what `node tools/release/release.mjs build` writes:
//! `{"version":"0.2.0","notes":"...","pub_date":"<RFC 3339>","platforms":{"windows-x86_64":{"url":"...","signature":"..."}}}`.
//! A platform's `url` is an absolute address or a file name in the folder; a file name is served from this server's
//! public address (`TAKES_PUBLIC_URL`). The signature is checked by the app against its built-in public key, never
//! here, so a changed `latest.json` cannot make the app install anything that was not signed with the release key.

use std::collections::HashMap;
use std::path::Path as FsPath;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::AppState;

/// The releases folder's description of the newest release.
pub const LATEST: &str = "latest.json";

/// The longest file name the files route accepts.
const NAME_MAX: usize = 128;

/// The extensions of the files a release consists of.
const EXTENSIONS: [&str; 6] = ["exe", "msi", "sig", "zip", "gz", "json"];

#[derive(Deserialize)]
struct Latest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    pub_date: Option<String>,
    /// Keyed `<target>-<arch>`, for example `windows-x86_64`.
    #[serde(default)]
    platforms: HashMap<String, Platform>,
}

#[derive(Deserialize)]
struct Platform {
    url: String,
    signature: String,
}

/// "Nothing newer": the updater reads a 204 as no update.
fn no_update() -> Response {
    (StatusCode::NO_CONTENT, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

/// A version as the updater writes it (`0.2.0`, also accepted with a leading `v`).
fn parse_version(text: &str) -> Option<semver::Version> {
    semver::Version::parse(text.trim().trim_start_matches('v')).ok()
}

/// `GET /v1/app/update/{target}/{arch}/{current_version}`.
pub async fn check(
    State(st): State<AppState>,
    Path((target, arch, current)): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let current = parse_version(&current)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "bad_version", "That is not a version number."))?;
    // anyone may ask: a platform name the updater never sends ends here, before it can reach the log
    let plain = |s: &str| !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !plain(&target) || !plain(&arch) {
        return Ok(no_update());
    }
    let Some(dir) = &st.cfg.releases_dir else { return Ok(no_update()) };
    let Some(latest) = read_latest(dir).await else { return Ok(no_update()) };
    let Some(version) = parse_version(&latest.version) else {
        tracing::warn!("{LATEST} in the releases folder: {:?} is not a version number", latest.version);
        return Ok(no_update());
    };
    if version <= current {
        return Ok(no_update());
    }
    let Some(platform) = latest.platforms.get(&format!("{target}-{arch}")) else { return Ok(no_update()) };
    let url = match download_url(dir, &st.cfg.public_url, &platform.url).await {
        Ok(url) => url,
        Err(why) => {
            tracing::warn!("{LATEST} in the releases folder: the url of {target}-{arch} {why}");
            return Ok(no_update());
        }
    };
    let mut body = json!({
        "version": version.to_string(),
        "notes": latest.notes.unwrap_or_default(),
        "url": url,
        "signature": platform.signature.trim(),
    });
    // the updater refuses the whole answer over a date it cannot read, so a bad one is left out
    if let Some(date) = latest.pub_date.filter(|d| chrono::DateTime::parse_from_rfc3339(d.trim()).is_ok()) {
        body["pub_date"] = json!(date.trim());
    }
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
}

/// Where the newest Windows installer is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installer {
    /// A file of the releases folder, by its name (served by `file`).
    Here(String),
    /// An address elsewhere.
    Elsewhere(String),
}

/// Whether a file name is an installer (`.exe` or `.msi`), not a signature, an updater archive or a description.
fn is_installer(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".exe") || lower.ends_with(".msi")
}

/// The Windows installer `latest.json` names (its `windows-x86_64` build, else another Windows one), for
/// `GET /download`: a file of the folder once it is copied in, or an `http(s)` address elsewhere. `None` when updates
/// are off, nothing is published, its file is not there (yet), or what it names is no installer.
pub async fn newest_installer(dir: Option<&FsPath>, public_url: &str) -> Option<Installer> {
    let dir = dir?;
    let latest = read_latest(dir).await?;
    let mut windows: Vec<(&String, &Platform)> = latest.platforms.iter().filter(|(k, _)| k.starts_with("windows-")).collect();
    windows.sort_by_key(|(k, _)| (k.as_str() != "windows-x86_64", k.to_string()));
    let url = windows.first()?.1.url.trim();
    let own = format!("{}/v1/app/files/", public_url.trim_end_matches('/'));
    let name = match url.strip_prefix(&own) {
        Some(name) => name,
        None if url.starts_with("https://") || url.starts_with("http://") => {
            let last = url::Url::parse(url).ok()?.path_segments()?.next_back()?.to_string();
            return is_installer(&last).then(|| Installer::Elsewhere(url.to_string()));
        }
        None => url.strip_prefix("/v1/app/files/").unwrap_or(url),
    };
    if !valid_name(name) || !is_installer(name) {
        return None;
    }
    match tokio::fs::symlink_metadata(dir.join(name)).await {
        Ok(meta) if meta.is_file() => Some(Installer::Here(name.to_string())),
        _ => None,
    }
}

/// `latest.json` of the folder; none when it is missing (nothing published yet) or unreadable (logged).
async fn read_latest(dir: &FsPath) -> Option<Latest> {
    let text = match tokio::fs::read_to_string(dir.join(LATEST)).await {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!("{LATEST} in the releases folder cannot be read: {e}");
            return None;
        }
    };
    // a file saved by a Windows editor may start with a byte order mark
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(latest) => Some(latest),
        Err(e) => {
            tracing::warn!("{LATEST} in the releases folder is not valid: {e}");
            None
        }
    }
}

/// A release file of the folder (a bare name, `/v1/app/files/<name>` or this server's own address of it) as this
/// server's `/v1/app/files/<name>`, once the file is there: a release whose installer is not copied in yet is not
/// offered. Any other `http(s)` address is passed on as it is.
async fn download_url(dir: &FsPath, public_url: &str, url: &str) -> Result<String, &'static str> {
    let url = url.trim();
    let own = format!("{}/v1/app/files/", public_url.trim_end_matches('/'));
    let name = match url.strip_prefix(&own) {
        Some(name) => name,
        None if url.starts_with("https://") || url.starts_with("http://") => return Ok(url.to_string()),
        None => url.strip_prefix("/v1/app/files/").unwrap_or(url),
    };
    if !valid_name(name) {
        return Err("is neither an address nor a release file name");
    }
    match tokio::fs::symlink_metadata(dir.join(name)).await {
        Ok(meta) if meta.is_file() => Ok(format!("{own}{name}")),
        _ => Err("names a file that is not in the folder (yet)"),
    }
}

/// A release file's name: at most 128 ASCII letters, digits, `.`, `_` and `-`, starting with a letter or digit, no
/// `..`, one of the release extensions, and never a Windows device name. Nothing that passes can name a path outside
/// the folder.
pub fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty()
        || bytes.len() > NAME_MAX
        || !bytes[0].is_ascii_alphanumeric()
        || !bytes.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        || name.contains("..")
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let Some((_, ext)) = lower.rsplit_once('.') else { return false };
    // Windows reads `nul.exe` as the device `nul`: the part before the first dot decides
    let stem = lower.split('.').next().unwrap_or_default();
    let device = matches!(stem, "con" | "prn" | "aux" | "nul")
        || ((stem.starts_with("com") || stem.starts_with("lpt")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    EXTENSIONS.contains(&ext) && !device
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("json") => "application/json",
        Some("sig") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// `GET /v1/app/files/{name}`: a regular file directly in the releases folder (no link, folder or device), streamed in
/// chunks. Anything else is the same 404.
pub async fn file(State(st): State<AppState>, Path(name): Path<String>) -> Result<Response, ApiError> {
    let dir = st.cfg.releases_dir.as_ref().ok_or_else(ApiError::not_found)?;
    if !valid_name(&name) {
        return Err(ApiError::not_found());
    }
    let path = dir.join(&name);
    let meta = tokio::fs::symlink_metadata(&path).await.map_err(|_| ApiError::not_found())?;
    if !meta.is_file() {
        return Err(ApiError::not_found());
    }
    let file = tokio::fs::File::open(&path).await.map_err(|_| ApiError::not_found())?;
    let len = file.metadata().await.map_err(|_| ApiError::not_found())?.len();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type(&name))
        .header(header::CONTENT_LENGTH, len)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        // a version may be built again under the same name: never serve an old copy
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))
        .body(Body::from_stream(tokio_util::io::ReaderStream::new(file)))
        .map_err(|_| ApiError::internal())
}

// ---------------------------------------------------------------- the update deadline
//
// "Everyone must be on version X or newer by a moment." The owner sets it (`PUT /v1/manage/update-deadline`), changes
// it the same way and clears it (`DELETE`); managers may read it with who set it (`GET`); every app reads it without
// a token (`GET /v1/app/deadline`) to show "Update by ..." and to count down. From the moment on, `gate` refuses
// every request of an app or of `takes` that names an older version, or none, with 426 `upgrade_required`.

/// The header an app and `takes` name their version in (`0.2.0`).
pub const VERSION_HEADER: &str = "x-takes-version";

/// "Everyone must be on `min` or newer by `at`."
#[derive(Clone, Debug)]
pub struct Deadline {
    pub min: semver::Version,
    pub at: chrono::DateTime<chrono::Utc>,
}

/// The deadline that holds now, kept in memory so every request is checked without a read of the database. Read at
/// start (`load_deadline`) and replaced by the two routes that change it.
pub type DeadlineCell = std::sync::Arc<std::sync::RwLock<Option<Deadline>>>;

/// The newest row of `update_deadlines`: the deadline that holds, or none (never set, or cleared).
pub async fn load_deadline(db: &sqlx::PgPool) -> Result<Option<Deadline>, sqlx::Error> {
    let row: Option<(Option<String>, Option<chrono::DateTime<chrono::Utc>>)> =
        sqlx::query_as("SELECT min_version, deadline FROM update_deadlines ORDER BY id DESC LIMIT 1").fetch_optional(db).await?;
    Ok(match row {
        Some((Some(version), Some(at))) => parse_version(&version).map(|min| Deadline { min, at }),
        _ => None,
    })
}

/// What an old app still gets after the deadline: what it needs to update itself (the check, the files, the deadline),
/// to sign in (a signed-out app cannot ask for its update) and to sign out; the owner's own route for the deadline (so
/// a deadline that locks everyone out can be cleared from an old app); and the pages a browser opens, the download
/// page among them (a browser is no app and names no version). Signing in means every way in: the password's and
/// Google's (a person who joined with Google has no password, so without these they could not get to their update),
/// and a reset link (a person who forgot their password is as locked out).
fn always_allowed(method: &axum::http::Method, path: &str) -> bool {
    !path.starts_with("/v1/")
        || path.starts_with("/v1/app/")
        || path == "/v1/health"
        || path == "/v1/manage/update-deadline"
        || path == "/v1/sessions"
        || path == "/v1/sessions/current"
        || path == "/v1/sign-in-ways"
        || path == "/v1/sessions/google/start"
        || path == "/v1/sessions/google"
        || path == "/v1/invites/accept"
        || path == "/v1/invites/accept/google"
        || (method == axum::http::Method::GET && path.starts_with("/v1/invites/"))
        || path == "/v1/reset-links/use"
        || (method == axum::http::Method::GET && path.starts_with("/v1/reset-links/"))
}

fn too_old(held: &Deadline) -> ApiError {
    ApiError::new(
        StatusCode::UPGRADE_REQUIRED,
        "upgrade_required",
        format!("This version is too old to go on: open Tavio Generator and let it update to version {} or newer.", held.min),
    )
    .with("min_version", held.min.to_string())
    .with("deadline", held.at.timestamp_millis())
}

/// In front of every route: once the deadline has passed, a request that names an older version in `x-takes-version`,
/// or names none (an old `takes`, a script), is refused with 426 `upgrade_required` and one sentence.
pub async fn gate(State(st): State<AppState>, req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let held = st.deadline.read().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(held) = held {
        if chrono::Utc::now() >= held.at && !always_allowed(req.method(), req.uri().path()) {
            let named = req.headers().get(VERSION_HEADER).and_then(|v| v.to_str().ok()).and_then(parse_version);
            if named.is_none_or(|version| version < held.min) {
                return too_old(&held).into_response();
            }
        }
    }
    next.run(req).await
}

/// The newest version the releases folder offers, if any.
async fn newest_offered(st: &AppState) -> Option<semver::Version> {
    parse_version(&read_latest(st.cfg.releases_dir.as_ref()?).await?.version)
}

/// `{newest, min_version, deadline, now}`: the newest version the server offers, the deadline that holds (both null
/// when none is set) and the server's own clock, so an app counts down right even when its computer's clock is wrong.
/// Times are Unix milliseconds. `with_who` adds `set_by` (a name) and `set_at`, for managers and the owner.
async fn deadline_json(st: &AppState, with_who: bool) -> Result<Value, ApiError> {
    let row: Option<(Option<String>, Option<chrono::DateTime<chrono::Utc>>, Option<String>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT d.min_version, d.deadline, u.name, d.set_at FROM update_deadlines d LEFT JOIN users u ON u.id = d.set_by
          ORDER BY d.id DESC LIMIT 1",
    )
    .fetch_optional(&st.db)
    .await?;
    let mut out = json!({
        "newest": newest_offered(st).await.map(|v| v.to_string()),
        "min_version": null,
        "deadline": null,
        "now": chrono::Utc::now().timestamp_millis(),
    });
    if let Some((Some(version), Some(at), who, set_at)) = row {
        out["min_version"] = json!(version);
        out["deadline"] = json!(at.timestamp_millis());
        if with_who {
            out["set_by"] = json!(who);
            out["set_at"] = json!(set_at.timestamp_millis());
        }
    }
    Ok(out)
}

/// `GET /v1/app/deadline`: public, like the update check (an app whose session ended must still learn of it).
pub async fn deadline(State(st): State<AppState>) -> Result<Response, ApiError> {
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(deadline_json(&st, false).await?)).into_response())
}

/// `GET /v1/manage/update-deadline`: the same with who set it and when; managers and the owner.
pub async fn manage_deadline(State(st): State<AppState>, auth: crate::auth::Auth) -> Result<Json<Value>, ApiError> {
    auth.require(crate::auth::Role::Manager)?;
    Ok(Json(deadline_json(&st, true).await?))
}

fn owner_only(auth: &crate::auth::Auth) -> Result<(), ApiError> {
    if auth.role >= crate::auth::Role::Admin {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "owner_only", "Only the owner can set or clear the update deadline."))
    }
}

fn unprocessable(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// `PUT /v1/manage/update-deadline` with `{version?, deadline}`: the owner only. `version` is the newest the server
/// offers when left out, and never above it (nobody could update to a version that is not there). `deadline` is Unix
/// milliseconds or an RFC 3339 time, and still to come. A new row is written (the old ones stay), and an audit row
/// `update_deadline_set` names who set it. Answers what `GET` answers.
pub async fn set_deadline(State(st): State<AppState>, auth: crate::auth::Auth, body: axum::body::Bytes) -> Result<Json<Value>, ApiError> {
    owner_only(&auth)?;
    let body = crate::http::object_body(&body)?;
    let Some(newest) = newest_offered(&st).await else {
        return Err(ApiError::new(StatusCode::CONFLICT, "no_version", "The team server has no version to offer yet. Publish the new version first."));
    };
    let min = match body.get("version").filter(|v| !v.is_null()) {
        None => newest.clone(),
        Some(v) => v.as_str().and_then(parse_version).ok_or_else(|| unprocessable("bad_version", "That is not a version number."))?,
    };
    if min > newest {
        return Err(unprocessable("version_not_offered", format!("The team server offers version {newest} at most. Publish the new version first.")));
    }
    let at = match body.get("deadline") {
        Some(Value::Number(ms)) => ms.as_i64().and_then(chrono::DateTime::from_timestamp_millis),
        Some(Value::String(text)) => chrono::DateTime::parse_from_rfc3339(text.trim()).ok().map(|t| t.with_timezone(&chrono::Utc)),
        _ => None,
    }
    .ok_or_else(|| unprocessable("bad_deadline", "Say by when: a day and a time."))?;
    if at <= chrono::Utc::now() {
        return Err(unprocessable("bad_deadline", "The deadline must be a time that is still to come."));
    }
    sqlx::query("INSERT INTO update_deadlines (min_version, deadline, set_by) VALUES ($1, $2, $3)")
        .bind(min.to_string())
        .bind(at)
        .bind(auth.user_id)
        .execute(&st.db)
        .await?;
    *st.deadline.write().unwrap_or_else(|e| e.into_inner()) = Some(Deadline { min: min.clone(), at });
    crate::auth::audit_by(&st.db, &auth, "update_deadline_set", &min.to_string(), json!({"deadline": at.to_rfc3339()})).await;
    Ok(Json(deadline_json(&st, true).await?))
}

/// `DELETE /v1/manage/update-deadline`: the owner only. Clearing writes a row with no version (the history stays) and
/// an audit row `update_deadline_cleared`; from then on no version is refused. Answers what `GET` answers.
pub async fn clear_deadline(State(st): State<AppState>, auth: crate::auth::Auth) -> Result<Json<Value>, ApiError> {
    owner_only(&auth)?;
    if let Some(held) = load_deadline(&st.db).await? {
        sqlx::query("INSERT INTO update_deadlines (min_version, deadline, set_by) VALUES (NULL, NULL, $1)").bind(auth.user_id).execute(&st.db).await?;
        crate::auth::audit_by(&st.db, &auth, "update_deadline_cleared", &held.min.to_string(), json!({"deadline": held.at.to_rfc3339()})).await;
    }
    *st.deadline.write().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(Json(deadline_json(&st, true).await?))
}
