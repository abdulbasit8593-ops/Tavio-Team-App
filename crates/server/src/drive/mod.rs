//! The company's Google Drive: one Google account for the whole team, which the owner connects once, in the app.
//! Its sign-in (Google's refresh token) is kept on this server, sealed with the master key, next to the API keys.
//! Nobody else ever signs in to Google for Drive. `company.rs` is what the routes do with it: the laptops get one-time
//! upload links and send their full files straight to Google, so no file passes through this server.
//!
//! This file is what that needs while the server runs: the Google client (`google.rs`), the access token in memory
//! until it runs out, and the locks. Neither the refresh token nor an access token nor the client secret appears in a
//! log, an error, `Debug` output, the audit log or an answer (one answer carries an access token, and only when
//! `TAKES_DRIVE_UPLOAD_BEARER=1`: see `company::open_upload`).
//!
//! `archive.rs` is the first version's archive (this server uploading every finished video itself). It is switched
//! off for good: nothing starts it, and the server never uploads a file.

pub mod archive;
pub mod company;
pub mod google;

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use sqlx::PgPool;
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

use self::google::{Google, GoogleError, Secret};
use crate::cli::DriveAction;
use crate::{crypto, Config};

/// How many locks each of the two lock sets has (keys are spread over them by hash).
const STRIPES: usize = 32;

/// The connected company account: its Google address and the folder "Tavio Generator" at the top of its Drive ('' until
/// the first file is sent).
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Account {
    pub id: Uuid,
    pub email: String,
    pub root_folder_id: String,
}

/// An access token kept until shortly before it runs out.
struct CachedToken {
    account: Uuid,
    token: Secret,
    until: Instant,
}

/// What the server holds for the company Drive while it runs: the Google client, the current access token, the
/// folders it has seen in place lately, and the locks that keep two requests from making the same folder twice. One
/// server process does all of it, so these live in memory.
pub struct Drive {
    pub google: Google,
    token: Mutex<Option<CachedToken>>,
    /// The folders Google said are in place (not deleted, not in the bin), and when it said so.
    seen: std::sync::Mutex<HashMap<String, Instant>>,
    /// Taken around one folder's find-or-make; nothing else is taken while one is held.
    folder_locks: Vec<Mutex<()>>,
    /// Taken around a project folder's naming (one per account), a reference copy or an index sheet; only a folder lock
    /// is taken while one is held.
    outer_locks: Vec<Mutex<()>>,
}

impl std::fmt::Debug for Drive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Drive").field("google", &self.google).finish_non_exhaustive()
    }
}

fn stripe<'a>(locks: &'a [Mutex<()>], key: &str) -> &'a Mutex<()> {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    &locks[(h.finish() as usize) % locks.len()]
}

impl Drive {
    pub fn new(cfg: &Config) -> Result<Drive, String> {
        Ok(Drive {
            google: Google::new(cfg)?,
            token: Mutex::new(None),
            seen: std::sync::Mutex::new(HashMap::new()),
            folder_locks: (0..STRIPES).map(|_| Mutex::new(())).collect(),
            outer_locks: (0..STRIPES).map(|_| Mutex::new(())).collect(),
        })
    }

    pub async fn lock_folder(&self, key: &str) -> MutexGuard<'_, ()> {
        stripe(&self.folder_locks, key).lock().await
    }

    pub async fn lock_outer(&self, key: &str) -> MutexGuard<'_, ()> {
        stripe(&self.outer_locks, key).lock().await
    }

    /// An access token for `account`, refreshed with the sealed refresh token when the kept one has less than a minute
    /// left. One refresh at a time.
    pub async fn access_token(&self, db: &PgPool, master_key: &[u8; 32], account: Uuid) -> Result<Secret, GoogleError> {
        self.access_token_for(db, master_key, account, Duration::from_secs(60)).await.map(|(token, _)| token)
    }

    /// The same, with a token that is good for at least `at_least` more; the second value is how long it is good for.
    pub async fn access_token_for(&self, db: &PgPool, master_key: &[u8; 32], account: Uuid, at_least: Duration) -> Result<(Secret, Duration), GoogleError> {
        let mut slot = self.token.lock().await;
        if let Some(c) = slot.as_ref() {
            if c.account == account && c.until > Instant::now() + at_least {
                return Ok((c.token.clone(), c.until - Instant::now()));
            }
        }
        let sealed: Option<Vec<u8>> = sqlx::query_scalar("SELECT refresh_token_enc FROM drive_accounts WHERE id = $1 AND enabled")
            .bind(account)
            .fetch_optional(db)
            .await
            .map_err(|e| GoogleError::Local(format!("the database failed: {e}")))?;
        let sealed = sealed.ok_or_else(|| GoogleError::SignIn("the Drive account is not connected any more".to_string()))?;
        let plain = crypto::open(master_key, &sealed).map_err(GoogleError::SignIn)?;
        let refresh = Secret::new(String::from_utf8(plain).map_err(|_| GoogleError::SignIn("the stored sign-in cannot be read".to_string()))?);
        let t = self.google.refresh(&refresh).await?;
        *slot = Some(CachedToken { account, token: t.access.clone(), until: Instant::now() + t.expires_in });
        Ok((t.access, t.expires_in))
    }

    /// Drops the kept access token (Google refused it, or the account was disconnected).
    pub async fn forget_token(&self) {
        *self.token.lock().await = None;
    }

    /// Keeps an access token Google has just given for `account`.
    pub async fn keep_token(&self, account: Uuid, token: Secret, lasts: Duration) {
        *self.token.lock().await = Some(CachedToken { account, token, until: Instant::now() + lasts });
    }

    /// True when Google said within `lately` that the folder `id` is in place.
    pub fn seen(&self, id: &str, lately: Duration) -> bool {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|at| at.elapsed() < lately)
    }

    /// Google has just said the folder `id` is in place (`true`), or it is no longer (`false`).
    pub fn set_seen(&self, id: &str, there: bool) {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if there {
            seen.insert(id.to_string(), Instant::now());
        } else {
            seen.remove(id);
        }
    }
}

/// The company account whose sign-in can be used now, if any: connected by the owner, and Google has not ended it.
pub async fn connected(db: &PgPool) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as("SELECT id, email, root_folder_id FROM drive_accounts WHERE enabled AND company AND needs_connect_at IS NULL").fetch_optional(db).await
}

/// The link a person opens a Drive file with.
pub fn link(file_id: &str) -> String {
    format!("https://drive.google.com/file/d/{file_id}/view")
}

/// A name Windows keeps for a device (`CON`, `nul`, `COM1`, `LPT9.txt` ...: the part before the first dot, whatever the
/// case and trailing spaces); Windows cannot make a file or folder with one.
fn windows_device(name: &str) -> bool {
    let stem: Vec<char> = name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase().chars().collect();
    let text: String = stem.iter().collect();
    matches!(text.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (text.starts_with("COM") || text.starts_with("LPT")) && (stem[3].is_ascii_digit() || matches!(stem[3], '¹' | '²' | '³')))
}

/// A name Drive shows as it is and Windows can keep when the archive is synced to a PC: control characters and
/// `< > : " / \ | ? *` become spaces, runs of spaces become one, no dots or spaces at either end, at most `max`
/// characters, and a name Windows keeps for a device (`CON`, `nul.txt`) gets a `_` in front; `fallback` when nothing is
/// left.
pub fn clean_name(raw: &str, max: usize, fallback: &str) -> String {
    let mut out = String::new();
    let (mut count, mut gap) = (0usize, false);
    for c in raw.chars() {
        if count >= max {
            break;
        }
        if c.is_control() || c.is_whitespace() || "<>:\"/\\|?*".contains(c) {
            gap = !out.is_empty();
            continue;
        }
        if gap {
            out.push(' ');
            count += 1;
            gap = false;
        }
        out.push(c);
        count += 1;
    }
    let t = out.trim_matches(|c: char| c == '.' || c == ' ');
    if t.is_empty() {
        fallback.to_string()
    } else if windows_device(t) {
        let named: String = format!("_{t}").chars().take(max.max(1)).collect();
        named.trim_end_matches(['.', ' ']).to_string()
    } else {
        t.to_string()
    }
}

/// One word for a folder name: lower case, letters and digits only (`seedance-2.5` -> `seedance25`), at most `max`.
pub fn word(raw: &str, max: usize, fallback: &str) -> String {
    let w: String = raw.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).take(max).collect();
    if w.is_empty() {
        fallback.to_string()
    } else {
        w
    }
}

/// `takes-server drive status | disconnect`: one line to print. (Connecting is done by the owner in the app, Settings >
/// Company Google Drive: the sign-in needs a browser, and the old `drive connect` used another kind of Google client.)
pub async fn command(db: &PgPool, cfg: &Config, action: DriveAction) -> Result<String, String> {
    match action {
        DriveAction::Status => company::status_line(db, cfg).await,
        DriveAction::Disconnect => company::disconnect_line(db, cfg).await,
    }
}
