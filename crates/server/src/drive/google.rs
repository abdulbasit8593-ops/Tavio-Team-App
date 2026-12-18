//! The few Google calls this server makes for the company's Google Drive (`company.rs`): access tokens from the stored
//! sign-in, whose account it is, folders, the one-time upload link of a file, a file's facts, and "anyone with the
//! link". It signs in as the one Google client the team has (the Desktop client people sign in with,
//! `TAKES_GOOGLE_SIGNIN_CLIENT_ID`). The calls of the old archive (shortcuts, a sheet, uploads from this server, a
//! download, Sheets rows) are still here for `archive.rs`, which is switched off.
//!
//! Secrets: the client secret and the refresh and access tokens travel only in a form body or an `Authorization`
//! header marked sensitive, never in an address. `Secret` prints as `<hidden>`. No error text holds a token or an
//! upload address (`reqwest` errors lose their address first). An upload address is itself the permission to upload,
//! so no token is ever sent to it, and it must be on the API's own host.

use std::fmt;
use std::io::SeekFrom;
use std::path::Path;
use std::time::Duration;

use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, LOCATION, RANGE, RETRY_AFTER};
use reqwest::{redirect, Client, RequestBuilder, Response, Url};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::Config;

/// The only scope asked for: files this app makes (or the person opens with it), nothing else in the Drive.
pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
pub const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
pub const SHORTCUT_MIME: &str = "application/vnd.google-apps.shortcut";
pub const SHEET_MIME: &str = "application/vnd.google-apps.spreadsheet";

const FORM: &str = "application/x-www-form-urlencoded";
/// How long a call may wait for its answer (and a small answer's body).
const CALL_LIMIT: Duration = Duration::from_secs(60);
/// How long one upload request may take.
const PIECE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// A resumable piece is a multiple of this, as Drive requires (`Config::drive_piece_bytes` is rounded down to one).
const PIECE_UNIT: u64 = 256 * 1024;
/// How many cut-off pieces one upload gets past (asking Drive where it stands each time) before it gives up for now.
const PIECE_TRIES: u32 = 4;
/// The longest error words kept from an answer.
const WORDS_MAX: usize = 200;

/// A token or code. Prints as `<hidden>`.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: String) -> Secret {
        Secret(value)
    }

    /// The value itself, only for a header or a form body.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<hidden>")
    }
}

/// How a Google call failed, in words without any secret.
#[derive(Debug)]
pub enum GoogleError {
    /// Google refused the stored sign-in or the client (revoked, expired, a wrong secret): connect again.
    SignIn(String),
    /// The access token was refused (401): a new one is needed.
    Token,
    /// Too many requests, Google busy or not reached: try again later (after `retry_after` when Google gave one).
    /// `rate`: Google said a rate limit (403 rate reasons or 429), which is also how the daily upload limit shows.
    Busy { detail: String, retry_after: Option<Duration>, rate: bool },
    /// The Drive account is full.
    Full(String),
    /// A daily limit of the account or of the Google project.
    Daily(String),
    /// The file or folder the call named is not there (any more) or the app may not see it.
    NotFound(String),
    /// The server's own side: a file it could not read, its database.
    Local(String),
    /// Any other refusal: trying the same call again will not change it.
    Other(String),
}

impl fmt::Display for GoogleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GoogleError::SignIn(w) => write!(f, "Google refused the sign-in: {w}"),
            GoogleError::Token => f.write_str("Google refused the access token"),
            GoogleError::Busy { detail, .. } => write!(f, "Google is busy or not reached: {detail}"),
            GoogleError::Full(w) => write!(f, "the Drive account is full: {w}"),
            GoogleError::Daily(w) => write!(f, "a daily Google limit was reached: {w}"),
            GoogleError::NotFound(w) => write!(f, "not found in Drive: {w}"),
            GoogleError::Local(w) => f.write_str(w),
            GoogleError::Other(w) => write!(f, "Google refused: {w}"),
        }
    }
}

impl std::error::Error for GoogleError {}

/// A file or folder in Drive: its id and, for uploaded content, Drive's own MD5 (lower-case hex) and size; `trashed`
/// only from `get` (a search leaves trashed files out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveFile {
    pub id: String,
    pub md5: Option<String>,
    pub size: Option<u64>,
    pub trashed: bool,
}

/// A file to make: where, its name and type, and what Drive shows and searches for it.
pub struct NewFile<'a> {
    pub parent: &'a str,
    pub name: &'a str,
    pub mime: &'a str,
    pub description: Option<&'a str>,
    pub search_text: Option<&'a str>,
}

/// Tokens from a sign-in or a refresh.
#[derive(Debug)]
pub struct Tokens {
    pub access: Secret,
    pub expires_in: Duration,
    /// Only a sign-in gives one.
    pub refresh: Option<Secret>,
    /// The permissions Google says the token has (space separated), when it says.
    pub scope: Option<String>,
}

/// What Google says of one file or folder in the company Drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub id: String,
    pub name: String,
    /// A file's size in bytes; a folder has none.
    pub size: Option<u64>,
    /// The folders it is in.
    pub parents: Vec<String>,
    /// In the bin (itself, or a folder it is in).
    pub trashed: bool,
    pub folder: bool,
    /// The address that opens it in a browser.
    pub link: Option<String>,
    /// The take a file was opened for: this server writes the take's id on every upload it opens (`appProperties`,
    /// which only this app can set and read).
    pub take: Option<String>,
}

/// What one upload request left: the finished file, or where the next piece starts.
enum Piece {
    Done(DriveFile),
    Next(u64),
}

pub struct Google {
    http: Client,
    /// Where a refresh token is swapped for an access token.
    token: Url,
    /// Where Google is told that a sign-in is no longer used: beside the token address.
    revoke: Url,
    api: Url,
    sheets: Url,
    client_id: String,
    client_secret: Secret,
    /// Files up to this size go up in one request; larger ones in resumable pieces (`Config::drive_small_upload_bytes`).
    small_upload: u64,
    /// One resumable piece: a multiple of 256 KiB (`Config::drive_piece_bytes`).
    piece: u64,
}

impl fmt::Debug for Google {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Google").field("token", &self.token.as_str()).field("api", &self.api.as_str()).finish_non_exhaustive()
    }
}

fn busy(detail: impl Into<String>) -> GoogleError {
    GoogleError::Busy { detail: detail.into(), retry_after: None, rate: false }
}

/// A network failure without its address.
fn net(e: reqwest::Error) -> GoogleError {
    busy(e.without_url().to_string())
}

fn timed_out() -> GoogleError {
    busy("Google did not answer in time")
}

async fn send(rb: RequestBuilder, limit: Duration) -> Result<Response, GoogleError> {
    match tokio::time::timeout(limit, rb.send()).await {
        Ok(Ok(r)) => Ok(r),
        Ok(Err(e)) => Err(net(e)),
        Err(_) => Err(timed_out()),
    }
}

/// The answer's body as JSON (`Null` when it is not JSON).
async fn body_of(r: Response) -> Result<Value, GoogleError> {
    match tokio::time::timeout(CALL_LIMIT, r.bytes()).await {
        Ok(Ok(b)) => Ok(serde_json::from_slice(&b).unwrap_or(Value::Null)),
        Ok(Err(e)) => Err(net(e)),
        Err(_) => Err(timed_out()),
    }
}

/// A success's JSON, or the failure in neutral words.
async fn json_of(r: Response) -> Result<Value, GoogleError> {
    if !r.status().is_success() {
        return Err(failure(r).await);
    }
    body_of(r).await
}

async fn failure(r: Response) -> GoogleError {
    let status = r.status().as_u16();
    let retry_after = r.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<u64>().ok()).map(Duration::from_secs);
    let body = body_of(r).await.unwrap_or(Value::Null);
    classify(status, retry_after, &body)
}

fn short(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(WORDS_MAX).collect()
}

/// A Google error answer in neutral words. Drive and Sheets answer `{"error": {"code", "message", "errors": [{"reason"}],
/// "status"}}`; the sign-in service `{"error": "invalid_grant", "error_description": "..."}`.
pub fn classify(status: u16, retry_after: Option<Duration>, body: &Value) -> GoogleError {
    if let Some(code) = body["error"].as_str() {
        let words = short(&format!("{code} {}", body["error_description"].as_str().unwrap_or("")));
        return match code {
            "invalid_grant" | "invalid_client" | "unauthorized_client" | "access_denied" | "invalid_scope" | "org_internal" => GoogleError::SignIn(words),
            _ if status == 429 || status >= 500 => GoogleError::Busy { detail: words, retry_after, rate: status == 429 },
            _ => GoogleError::Other(words),
        };
    }
    let reason = body["error"]["errors"][0]["reason"].as_str().or_else(|| body["error"]["status"].as_str()).unwrap_or("");
    let message = body["error"]["message"].as_str().unwrap_or("");
    let words = short(&format!("{status} {reason} {message}"));
    match (status, reason) {
        (401, _) => GoogleError::Token,
        (403, "storageQuotaExceeded" | "quotaExceeded" | "teamDriveFileLimitExceeded") => GoogleError::Full(words),
        (403, "dailyLimitExceeded" | "dailyLimitExceededUnreg" | "uploadLimitExceeded") => GoogleError::Daily(words),
        (403, "userRateLimitExceeded" | "rateLimitExceeded" | "sharingRateLimitExceeded" | "RESOURCE_EXHAUSTED") | (429, _) => {
            GoogleError::Busy { detail: words, retry_after, rate: true }
        }
        (404, _) => GoogleError::NotFound(words),
        (408, _) | (500..=599, _) => GoogleError::Busy { detail: words, retry_after, rate: false },
        _ => GoogleError::Other(words),
    }
}

/// An id Drive gave: letters, digits, `-` and `_` only (it goes into addresses and queries).
fn file_id(v: &Value) -> Result<String, GoogleError> {
    v["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .map(str::to_string)
        .ok_or_else(|| GoogleError::Other("Drive's answer has no usable file id".to_string()))
}

fn file_of(v: &Value) -> Result<DriveFile, GoogleError> {
    Ok(DriveFile {
        id: file_id(v)?,
        md5: v["md5Checksum"].as_str().map(str::to_ascii_lowercase),
        size: v["size"].as_str().and_then(|s| s.parse().ok()).or_else(|| v["size"].as_u64()),
        trashed: v["trashed"].as_bool().unwrap_or(false),
    })
}

/// The fields `Facts` is read from.
const FACTS: &str = "id,name,size,parents,trashed,mimeType,webViewLink,appProperties";

fn facts_of(v: &Value) -> Result<Facts, GoogleError> {
    Ok(Facts {
        id: file_id(v)?,
        name: v["name"].as_str().unwrap_or("").to_string(),
        size: v["size"].as_str().and_then(|s| s.parse().ok()).or_else(|| v["size"].as_u64()),
        parents: v["parents"].as_array().map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        trashed: v["trashed"].as_bool().unwrap_or(false),
        folder: v["mimeType"] == FOLDER_MIME,
        link: v["webViewLink"].as_str().filter(|l| !l.is_empty()).map(str::to_string),
        take: v["appProperties"]["take"].as_str().map(str::to_string),
    })
}

/// A string literal inside a Drive query.
fn quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

fn bearer(token: &Secret) -> Result<HeaderValue, GoogleError> {
    let mut v = HeaderValue::from_str(&format!("Bearer {}", token.expose())).map_err(|_| GoogleError::Other("the access token cannot be sent".to_string()))?;
    v.set_sensitive(true);
    Ok(v)
}

/// `base` with `segments` added to its path, each one escaped.
fn under(base: &Url, segments: &[&str]) -> Url {
    let mut u = base.clone();
    if let Ok(mut path) = u.path_segments_mut() {
        path.pop_if_empty();
        for s in segments {
            path.push(s);
        }
    }
    u
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme() && a.host_str() == b.host_str() && a.port_or_known_default() == b.port_or_known_default()
}

/// The metadata of a new file.
fn meta(f: &NewFile<'_>) -> Value {
    let mut m = json!({ "name": f.name, "parents": [f.parent], "mimeType": f.mime });
    if let Some(d) = f.description {
        m["description"] = json!(d);
    }
    if let Some(t) = f.search_text {
        m["contentHints"] = json!({ "indexableText": t });
    }
    m
}

/// The type a part of an upload is sent with (text says its character set).
fn part_type(mime: &str) -> String {
    if mime.starts_with("text/") || mime == "application/json" {
        format!("{mime}; charset=UTF-8")
    } else {
        mime.to_string()
    }
}

/// The answer to one resumable upload request: 200/201 the file, 308 how much Drive holds ("Range: bytes=0-N"), 404 or
/// 410 a session Drive ended (the next try starts a new one; no file or folder is missing).
async fn piece_answer(r: Response) -> Result<Piece, GoogleError> {
    match r.status().as_u16() {
        200 | 201 => json_of(r).await.and_then(|v| file_of(&v)).map(Piece::Done),
        404 | 410 => Err(busy("Drive ended the upload session")),
        308 => {
            let held = r.headers().get(RANGE).and_then(|v| v.to_str().ok()).and_then(|s| s.rsplit('-').next()).and_then(|n| n.trim().parse::<u64>().ok());
            Ok(Piece::Next(held.map_or(0, |n| n + 1)))
        }
        _ => Err(failure(r).await),
    }
}

impl Google {
    /// The client for the team's one Google client (the sign-in's) and the configured addresses. `Err` when the client
    /// is not set.
    pub fn new(cfg: &Config) -> Result<Google, String> {
        let (Some(id), Some(secret)) = (&cfg.google_signin_client_id, &cfg.google_signin_client_secret) else {
            return Err("TAKES_GOOGLE_SIGNIN_CLIENT_ID and TAKES_GOOGLE_SIGNIN_CLIENT_SECRET are not set".to_string());
        };
        let parse = |name: &str, s: &str| Url::parse(s).map_err(|_| format!("{name} is not a valid address"));
        let http = Client::builder()
            // Drive answers a resumable piece with 308, which must not be followed; nothing else here redirects
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "could not set up the Google connection".to_string())?;
        let token = parse("TAKES_GOOGLE_SIGNIN_TOKEN_URL", &cfg.google_signin_token_url)?;
        // `https://oauth2.googleapis.com/token` and `.../revoke`: one host, so a check that points the token address
        // at a stand-in can never tell the real Google anything
        let mut revoke = token.clone();
        if let Ok(mut path) = revoke.path_segments_mut() {
            path.pop().push("revoke");
        }
        Ok(Google {
            http,
            token,
            revoke,
            api: parse("TAKES_GOOGLE_API_URL", &cfg.google_api_url)?,
            sheets: parse("TAKES_GOOGLE_SHEETS_URL", &cfg.google_sheets_url)?,
            client_id: id.clone(),
            client_secret: Secret(secret.clone()),
            small_upload: cfg.drive_small_upload_bytes,
            piece: (cfg.drive_piece_bytes / PIECE_UNIT).max(1) * PIECE_UNIT,
        })
    }

    fn drive(&self, segments: &[&str]) -> Url {
        under(&under(&self.api, &["drive", "v3"]), segments)
    }

    fn upload(&self) -> Url {
        under(&self.api, &["upload", "drive", "v3", "files"])
    }

    fn token_post(&self, body: String) -> RequestBuilder {
        self.http.post(self.token.clone()).header(CONTENT_TYPE, FORM).body(body)
    }

    fn tokens(v: &Value) -> Result<Tokens, GoogleError> {
        let access = v["access_token"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| GoogleError::Other("Google's answer has no access token".to_string()))?;
        Ok(Tokens {
            access: Secret(access.to_string()),
            expires_in: Duration::from_secs(v["expires_in"].as_u64().unwrap_or(3600).clamp(60, 24 * 3600)),
            refresh: v["refresh_token"].as_str().filter(|s| !s.is_empty()).map(|s| Secret(s.to_string())),
            scope: v["scope"].as_str().map(str::to_string),
        })
    }

    /// A new access token from the stored refresh token.
    pub async fn refresh(&self, refresh: &Secret) -> Result<Tokens, GoogleError> {
        let body = form(&[
            ("client_id", &self.client_id),
            ("client_secret", self.client_secret.expose()),
            ("refresh_token", refresh.expose()),
            ("grant_type", "refresh_token"),
        ]);
        let v = json_of(send(self.token_post(body), CALL_LIMIT).await?).await?;
        Google::tokens(&v)
    }

    /// Tells Google the refresh token is no longer used (its access ends at once).
    pub async fn revoke(&self, token: &Secret) -> Result<(), GoogleError> {
        let rb = self.http.post(self.revoke.clone()).header(CONTENT_TYPE, FORM).body(form(&[("token", token.expose())]));
        json_of(send(rb, CALL_LIMIT).await?).await.map(|_| ())
    }

    /// The signed-in account's email address.
    pub async fn account_email(&self, at: &Secret) -> Result<String, GoogleError> {
        let mut u = self.drive(&["about"]);
        u.query_pairs_mut().append_pair("fields", "user(emailAddress)");
        let v = json_of(send(self.http.get(u).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?).await?;
        v["user"]["emailAddress"].as_str().map(str::to_string).ok_or_else(|| GoogleError::Other("Google did not say which account this is".to_string()))
    }

    /// The files called `name` in the folder `parent` (not in the trash), of type `mime` when given.
    pub async fn find_all(&self, at: &Secret, parent: &str, name: &str, mime: Option<&str>) -> Result<Vec<DriveFile>, GoogleError> {
        let mut q = format!("'{}' in parents and name = '{}' and trashed = false", quote(parent), quote(name));
        if let Some(m) = mime {
            q.push_str(&format!(" and mimeType = '{}'", quote(m)));
        }
        let mut u = self.drive(&["files"]);
        u.query_pairs_mut()
            .append_pair("q", &q)
            .append_pair("fields", "files(id,md5Checksum,size)")
            .append_pair("pageSize", "20")
            .append_pair("spaces", "drive");
        let v = json_of(send(self.http.get(u).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?).await?;
        v["files"].as_array().map(|a| a.iter().map(file_of).collect()).unwrap_or_else(|| Ok(Vec::new()))
    }

    /// The first of `find_all`.
    pub async fn find(&self, at: &Secret, parent: &str, name: &str, mime: Option<&str>) -> Result<Option<DriveFile>, GoogleError> {
        Ok(self.find_all(at, parent, name, mime).await?.into_iter().next())
    }

    /// A file's id, MD5, size and whether it is in the trash.
    pub async fn get(&self, at: &Secret, id: &str) -> Result<DriveFile, GoogleError> {
        let mut u = self.drive(&["files", id]);
        u.query_pairs_mut().append_pair("fields", "id,md5Checksum,size,trashed");
        json_of(send(self.http.get(u).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?).await.and_then(|v| file_of(&v))
    }

    async fn create(&self, at: &Secret, meta: Value) -> Result<String, GoogleError> {
        let mut u = self.drive(&["files"]);
        u.query_pairs_mut().append_pair("fields", "id");
        let v = json_of(send(self.http.post(u).header(AUTHORIZATION, bearer(at)?).json(&meta), CALL_LIMIT).await?).await?;
        file_id(&v)
    }

    pub async fn create_folder(&self, at: &Secret, parent: &str, name: &str) -> Result<String, GoogleError> {
        self.create(at, json!({ "name": name, "mimeType": FOLDER_MIME, "parents": [parent] })).await
    }

    pub async fn create_shortcut(&self, at: &Secret, parent: &str, name: &str, target: &str) -> Result<String, GoogleError> {
        self.create(at, json!({ "name": name, "mimeType": SHORTCUT_MIME, "parents": [parent], "shortcutDetails": { "targetId": target } })).await
    }

    /// An empty Google Sheet in `parent`.
    pub async fn create_sheet(&self, at: &Secret, parent: &str, name: &str) -> Result<String, GoogleError> {
        self.create(at, json!({ "name": name, "mimeType": SHEET_MIME, "parents": [parent] })).await
    }

    // ----- the company Drive (`company.rs`) -----

    /// What Google says of the file or folder `id`. `NotFound` when it is not there (or was never this app's).
    pub async fn facts(&self, at: &Secret, id: &str) -> Result<Facts, GoogleError> {
        let mut u = self.drive(&["files", id]);
        u.query_pairs_mut().append_pair("fields", FACTS);
        json_of(send(self.http.get(u).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?).await.and_then(|v| facts_of(&v))
    }

    /// The first thing a search finds (the oldest), not in the bin.
    async fn first(&self, at: &Secret, q: &str) -> Result<Option<Facts>, GoogleError> {
        let mut u = self.drive(&["files"]);
        u.query_pairs_mut()
            .append_pair("q", &format!("{q} and trashed = false"))
            .append_pair("fields", &format!("files({FACTS})"))
            .append_pair("pageSize", "10")
            .append_pair("orderBy", "createdTime")
            .append_pair("spaces", "drive");
        let v = json_of(send(self.http.get(u).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?).await?;
        v["files"].as_array().and_then(|list| list.first()).map(facts_of).transpose()
    }

    /// The folder called `name` in `parent` (`root`: the top of the Drive) that this app made there, when there is one.
    pub async fn find_folder(&self, at: &Secret, parent: &str, name: &str) -> Result<Option<Facts>, GoogleError> {
        self.first(at, &format!("'{}' in parents and name = '{}' and mimeType = '{FOLDER_MIME}'", quote(parent), quote(name))).await
    }

    /// The file in `folder` that an upload opened for the take `take` left there, when there is one.
    pub async fn find_take(&self, at: &Secret, folder: &str, take: &str) -> Result<Option<Facts>, GoogleError> {
        self.first(at, &format!("'{}' in parents and appProperties has {{ key='take' and value='{}' }}", quote(folder), quote(take))).await
    }

    /// A new folder in `parent`.
    pub async fn new_folder(&self, at: &Secret, parent: &str, name: &str) -> Result<Facts, GoogleError> {
        let mut u = self.drive(&["files"]);
        u.query_pairs_mut().append_pair("fields", FACTS);
        let meta = json!({ "name": name, "mimeType": FOLDER_MIME, "parents": [parent] });
        json_of(send(self.http.post(u).header(AUTHORIZATION, bearer(at)?).json(&meta), CALL_LIMIT).await?).await.and_then(|v| facts_of(&v))
    }

    /// Opens a resumable upload of one new file of `len` bytes in `folder`, marked as the take's, and gives the
    /// address its bytes go to: the one-time upload link a laptop sends the file to. Whoever holds that address can
    /// send this one file and do nothing else, and Google forgets it after a week. Nothing is in the Drive until the
    /// last byte has arrived. Google's last answer on that address is the new file's id and nothing more.
    pub async fn open_upload(&self, at: &Secret, folder: &str, name: &str, mime: &str, len: u64, take: &str) -> Result<Url, GoogleError> {
        let mut u = self.upload();
        u.query_pairs_mut().append_pair("uploadType", "resumable").append_pair("fields", "id");
        let rb = self
            .http
            .post(u)
            .header(AUTHORIZATION, bearer(at)?)
            .header("X-Upload-Content-Type", mime)
            .header("X-Upload-Content-Length", len)
            .json(&json!({ "name": name, "parents": [folder], "mimeType": mime, "appProperties": { "take": take } }));
        let r = send(rb, CALL_LIMIT).await?;
        if !r.status().is_success() {
            return Err(failure(r).await);
        }
        let address = r
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| Url::parse(s).ok())
            .ok_or_else(|| GoogleError::Other("Drive gave no upload address".to_string()))?;
        if !same_origin(&address, &self.api) {
            return Err(GoogleError::Other("Drive's upload address is not on the API's host".to_string()));
        }
        Ok(address)
    }

    /// Lets anyone with the link view `id` (a reader; nothing in it can be changed), or takes that back.
    pub async fn share(&self, at: &Secret, id: &str, anyone: bool) -> Result<(), GoogleError> {
        if anyone {
            let rb = self.http.post(self.drive(&["files", id, "permissions"])).header(AUTHORIZATION, bearer(at)?).json(&json!({ "role": "reader", "type": "anyone" }));
            return json_of(send(rb, CALL_LIMIT).await?).await.map(|_| ());
        }
        let r = send(self.http.delete(self.drive(&["files", id, "permissions", "anyoneWithLink"])).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?;
        if r.status().is_success() {
            return Ok(());
        }
        match failure(r).await {
            // the permission is not there: it was off already (a folder that is gone is told by `facts`)
            GoogleError::NotFound(_) => Ok(()),
            e => Err(e),
        }
    }

    /// A small file in one request (`multipart/related`): metadata, then the bytes.
    pub async fn upload_bytes(&self, at: &Secret, f: &NewFile<'_>, bytes: Vec<u8>) -> Result<DriveFile, GoogleError> {
        let boundary = format!("takes{}", uuid::Uuid::new_v4().simple());
        let mut body = Vec::with_capacity(bytes.len() + 1024);
        body.extend_from_slice(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes());
        body.extend_from_slice(meta(f).to_string().as_bytes());
        body.extend_from_slice(format!("\r\n--{boundary}\r\nContent-Type: {}\r\n\r\n", part_type(f.mime)).as_bytes());
        body.extend_from_slice(&bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut u = self.upload();
        u.query_pairs_mut().append_pair("uploadType", "multipart").append_pair("fields", "id,md5Checksum,size");
        let rb = self
            .http
            .post(u)
            .header(AUTHORIZATION, bearer(at)?)
            .header(CONTENT_TYPE, format!("multipart/related; boundary={boundary}"))
            .body(body);
        json_of(send(rb, PIECE_LIMIT).await?).await.and_then(|v| file_of(&v))
    }

    /// The file at `path` (`len` bytes): small ones in one request, larger ones as a resumable upload in pieces read
    /// from the disk as they are sent. A piece that is cut off is asked about and the upload goes on from where Drive
    /// stands. A session left unfinished makes no file in Drive.
    pub async fn upload_file(&self, at: &Secret, f: &NewFile<'_>, path: &Path, len: u64) -> Result<DriveFile, GoogleError> {
        if len <= self.small_upload {
            let bytes = tokio::fs::read(path).await.map_err(|e| GoogleError::Local(format!("could not read {}: {e}", path.display())))?;
            return self.upload_bytes(at, f, bytes).await;
        }
        let mut u = self.upload();
        u.query_pairs_mut().append_pair("uploadType", "resumable").append_pair("fields", "id,md5Checksum,size");
        let rb = self
            .http
            .post(u)
            .header(AUTHORIZATION, bearer(at)?)
            .header("X-Upload-Content-Type", f.mime)
            .header("X-Upload-Content-Length", len)
            .json(&meta(f));
        let r = send(rb, CALL_LIMIT).await?;
        if !r.status().is_success() {
            return Err(failure(r).await);
        }
        let session = r
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| Url::parse(s).ok())
            .ok_or_else(|| GoogleError::Other("Drive gave no upload address".to_string()))?;
        if !same_origin(&session, &self.api) {
            return Err(GoogleError::Other("Drive's upload address is not on the API's host".to_string()));
        }
        let (mut offset, mut faults) = (0u64, 0u32);
        loop {
            if offset >= len {
                // Drive holds every byte: its answer to the status question is the file
                match self.ask_offset(&session, len).await? {
                    Piece::Done(file) => return Ok(file),
                    Piece::Next(next) if next < len && faults < PIECE_TRIES => {
                        faults += 1;
                        offset = next;
                        continue;
                    }
                    Piece::Next(_) => return Err(busy("Drive holds the whole file but did not finish it")),
                }
            }
            let piece = self.piece.min(len - offset);
            match self.put_piece(&session, path, offset, piece, len).await {
                Ok(Piece::Done(file)) => return Ok(file),
                Ok(Piece::Next(next)) if next > offset && next <= len => offset = next,
                // Drive kept nothing of the piece: send it again, a few times at most
                Ok(Piece::Next(next)) => {
                    faults += 1;
                    if faults > PIECE_TRIES {
                        return Err(busy("Drive did not keep the uploaded piece"));
                    }
                    offset = next.min(offset);
                }
                Err(e @ GoogleError::Busy { .. }) => {
                    faults += 1;
                    if faults > PIECE_TRIES {
                        return Err(e);
                    }
                    tokio::time::sleep(Duration::from_secs(2u64.pow(faults))).await;
                    match self.ask_offset(&session, len).await? {
                        Piece::Done(file) => return Ok(file),
                        Piece::Next(next) => offset = next.min(len),
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn put_piece(&self, session: &Url, path: &Path, offset: u64, piece: u64, len: u64) -> Result<Piece, GoogleError> {
        let local = |e: std::io::Error| GoogleError::Local(format!("could not read {}: {e}", path.display()));
        let mut file = tokio::fs::File::open(path).await.map_err(local)?;
        file.seek(SeekFrom::Start(offset)).await.map_err(local)?;
        let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file.take(piece)));
        let rb = self
            .http
            .put(session.clone())
            .header(CONTENT_LENGTH, piece)
            .header(CONTENT_RANGE, format!("bytes {}-{}/{}", offset, offset + piece - 1, len))
            .body(body);
        piece_answer(send(rb, PIECE_LIMIT).await?).await
    }

    async fn ask_offset(&self, session: &Url, len: u64) -> Result<Piece, GoogleError> {
        let rb = self.http.put(session.clone()).header(CONTENT_LENGTH, 0).header(CONTENT_RANGE, format!("bytes */{len}"));
        piece_answer(send(rb, CALL_LIMIT).await?).await
    }

    /// A file's content, as an answer whose body is read as it streams. A redirect is followed (at most 3) only to an
    /// https Google host, and without the token.
    pub async fn download(&self, at: &Secret, id: &str) -> Result<Response, GoogleError> {
        let mut u = self.drive(&["files", id]);
        u.query_pairs_mut().append_pair("alt", "media");
        let mut r = send(self.http.get(u).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?;
        for _ in 0..3 {
            if !r.status().is_redirection() {
                break;
            }
            let next = r
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| Url::parse(s).ok())
                .filter(|n| n.scheme() == "https" && n.host_str().is_some_and(|h| h.ends_with(".googleusercontent.com") || h.ends_with(".googleapis.com")))
                .ok_or_else(|| GoogleError::Other("Drive sent the download to an address it will not be fetched from".to_string()))?;
            r = send(self.http.get(next), CALL_LIMIT).await?;
        }
        if r.status().is_success() {
            Ok(r)
        } else {
            Err(failure(r).await)
        }
    }

    fn values(&self, sheet: &str, range: &str) -> Url {
        under(&self.sheets, &["v4", "spreadsheets", sheet, "values", range])
    }

    /// True when the first sheet's first row is empty (a new sheet with no header yet).
    pub async fn first_row_empty(&self, at: &Secret, sheet: &str) -> Result<bool, GoogleError> {
        let v = json_of(send(self.http.get(self.values(sheet, "A1:F1")).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?).await?;
        Ok(v["values"].as_array().is_none_or(|rows| rows.is_empty()))
    }

    /// One row added under the last one of the first sheet. Values are stored as they are (RAW): a prompt that starts
    /// with `=` stays text and never becomes a formula.
    pub async fn append_row(&self, at: &Secret, sheet: &str, row: &[String]) -> Result<(), GoogleError> {
        let mut u = self.values(sheet, "A1:append");
        u.query_pairs_mut().append_pair("valueInputOption", "RAW").append_pair("insertDataOption", "INSERT_ROWS");
        let rb = self.http.post(u).header(AUTHORIZATION, bearer(at)?).json(&json!({ "values": [row] }));
        json_of(send(rb, CALL_LIMIT).await?).await.map(|_| ())
    }

    /// The cells of one column (`F`) of the first sheet, from row 1 down to its last filled cell (index 0 is row 1; an
    /// empty cell is "").
    pub async fn column(&self, at: &Secret, sheet: &str, column: &str) -> Result<Vec<String>, GoogleError> {
        let range = format!("{column}:{column}");
        let v = json_of(send(self.http.get(self.values(sheet, &range)).header(AUTHORIZATION, bearer(at)?), CALL_LIMIT).await?).await?;
        Ok(v["values"].as_array().map(|rows| rows.iter().map(|r| r[0].as_str().unwrap_or("").to_string()).collect()).unwrap_or_default())
    }

    /// Writes `row` over the cells of `range` (one row of the first sheet, `A7:F7`), stored as they are (RAW, like
    /// `append_row`).
    pub async fn update_row(&self, at: &Secret, sheet: &str, range: &str, row: &[String]) -> Result<(), GoogleError> {
        let mut u = self.values(sheet, range);
        u.query_pairs_mut().append_pair("valueInputOption", "RAW");
        let rb = self.http.put(u).header(AUTHORIZATION, bearer(at)?).json(&json!({ "values": [row] }));
        json_of(send(rb, CALL_LIMIT).await?).await.map(|_| ())
    }
}
