//! Making accounts, invites and sessions. The HTTP handlers and the `takes-server` commands both call these.

use std::time::Duration;

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;
use takes_core::manifest::builtin_models;
use uuid::Uuid;

use crate::auth::{audit, audit_by, hash_password, new_token, weak_password, Auth, Role};
use crate::budgets::{Period, Scope};
use crate::crypto;
use crate::error::ApiError;
use crate::Config;

pub const INVITE_DAYS: i32 = 7;

/// The longest name a manager types for a person (as it shows in Slack), in characters.
pub const NAME_MAX: usize = 80;

/// One audit line for a change made by `by`: a signed-in manager (their id and `actor`, as `audit_by` writes it) or,
/// with `None`, the command line (no person).
async fn audit_as(db: &PgPool, by: Option<&Auth>, action: &str, subject: &str, detail: Value) {
    match by {
        Some(auth) => audit_by(db, auth, action, subject, detail).await,
        None => audit(db, None, action, subject, detail).await,
    }
}

pub fn bad_name() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_name", "Enter the name as it shows in Slack, 1 to 80 characters on one line.")
}

/// A person's name as a manager typed it: trimmed, 1 to 80 characters, none of them a control character (a line break
/// or a tab). 422 `bad_name` otherwise.
pub fn clean_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX || name.chars().any(char::is_control) {
        return Err(bad_name());
    }
    Ok(name.to_string())
}

pub fn email_taken() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "email_taken", "Someone already has an account with that email.")
}

pub fn invite_invalid() -> ApiError {
    ApiError::new(StatusCode::GONE, "invite_invalid", "This invite link is not valid any more. Ask for a new one.")
}

pub fn name_empty() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "name_empty", "Enter your name.")
}

fn clean_email(email: &str) -> Result<String, ApiError> {
    let email = email.trim();
    let ok = email.len() <= 254 && email.split_once('@').is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'));
    if ok {
        Ok(email.to_string())
    } else {
        Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_email", "Enter a valid email address."))
    }
}

fn unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
}

/// A new user with a password. 409 `email_taken` when the address (any case) has an account.
pub async fn create_user(db: &PgPool, email: &str, name: &str, role: Role, password: &str) -> Result<Uuid, ApiError> {
    let email = clean_email(email)?;
    let name = name.trim();
    if name.is_empty() {
        return Err(name_empty());
    }
    let hash = hash_blocking(password).await?;
    insert_user(db, &email, name, role, &hash).await
}

async fn insert_user(db: impl sqlx::PgExecutor<'_>, email: &str, name: &str, role: Role, hash: &str) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("INSERT INTO users (email, name, role, password_hash) VALUES ($1, $2, $3, $4) RETURNING id")
        .bind(email)
        .bind(name)
        .bind(role.as_str())
        .bind(hash)
        .fetch_one(db)
        .await
        .map_err(|e| if unique_violation(&e) { email_taken() } else { e.into() })
}

/// Hashing takes tens of milliseconds of CPU: keep it off the async threads.
pub async fn hash_blocking(password: &str) -> Result<String, ApiError> {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || hash_password(&password)).await.map_err(|_| ApiError::internal())?
}

/// A new invite: its id, its email as stored, its link `<public_url>/invite/<token>` and when it stops working (Unix
/// ms). `Debug` leaves the link out: the token in it opens an account.
#[derive(Clone)]
pub struct NewInvite {
    pub id: Uuid,
    pub email: String,
    pub link: String,
    pub expires_at: i64,
}

impl std::fmt::Debug for NewInvite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewInvite").field("id", &self.id).field("email", &self.email).field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// Writes an invite for `email`, good for 7 days and one use, made by `by` (none from the command line). `name` is kept
/// with it when given (the person's name as Slack shows it, `clean_name`'s rule, 422 `bad_name`); the account gets it
/// when the invite is used. 409 `email_taken` when the address (any case) has an account. An older invite of the same
/// address that could still be used stops working. Only the token's SHA-256 is stored. No audit row: the caller
/// writes it, naming who asked.
pub async fn create_named_invite(db: &PgPool, cfg: &Config, email: &str, role: Role, name: Option<&str>, by: Option<Uuid>) -> Result<NewInvite, ApiError> {
    let name = name.map(clean_name).transpose()?;
    let email = clean_email(email)?;
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = lower($1))").bind(&email).fetch_one(db).await?;
    if taken {
        return Err(email_taken());
    }
    // A person has one open invite at most: a new one ends the older ones of the same address, so the People page
    // never lists a person twice. (Never an owner's invite: only an owner takes that back.)
    sqlx::query("UPDATE invites SET revoked_at = now() WHERE lower(email) = lower($1) AND used_at IS NULL AND revoked_at IS NULL AND role <> 'admin'")
        .bind(&email)
        .execute(db)
        .await?;
    let (token, hash) = new_token();
    let id = Uuid::new_v4();
    let expires_at: i64 = sqlx::query_scalar(
        "INSERT INTO invites (id, token_hash, email, role, created_by, expires_at, name)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(days => $6), $7)
         RETURNING (extract(epoch FROM expires_at) * 1000)::bigint",
    )
    .bind(id)
    .bind(&hash[..])
    .bind(&email)
    .bind(role.as_str())
    .bind(by)
    .bind(INVITE_DAYS)
    .bind(&name)
    .fetch_one(db)
    .await?;
    Ok(NewInvite { id, email, link: format!("{}/invite/{token}", cfg.public_url.trim_end_matches('/')), expires_at })
}

/// The detail of the audit row `invite_created`.
pub fn invite_detail(made: &NewInvite, role: Role, name: Option<&str>) -> Value {
    json!({"role": role.as_str(), "name": name.map(str::trim), "invite": made.id.to_string()})
}

/// An invite for `email`, good for 7 days and one use. Returns the link `<public_url>/invite/<token>`.
pub async fn create_invite(db: &PgPool, cfg: &Config, email: &str, role: Role, by: Option<Uuid>) -> Result<String, ApiError> {
    invite_with_name(db, cfg, email, role, None, by).await
}

/// `create_named_invite` with its audit row `invite_created` (naming `by`; none from the command line). Returns the
/// link. `takes-server invite [--name]` calls this.
pub async fn invite_with_name(db: &PgPool, cfg: &Config, email: &str, role: Role, name: Option<&str>, by: Option<Uuid>) -> Result<String, ApiError> {
    let made = create_named_invite(db, cfg, email, role, name, by).await?;
    audit(db, by, "invite_created", &made.email, invite_detail(&made, role, name)).await;
    Ok(made.link)
}

/// Who an invite that can still be used is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenInvite {
    pub name: Option<String>,
    pub email: String,
    pub role: String,
}

/// The invite with this token while it can still be used: not used, not taken back, not run out, and its email has no
/// account yet (using it would fail). `None` for anything else, an unknown or malformed token too.
pub async fn open_invite(db: &PgPool, token_hash: Option<[u8; 32]>) -> Result<Option<OpenInvite>, ApiError> {
    let Some(hash) = token_hash else { return Ok(None) };
    let row: Option<(Option<String>, String, String)> = sqlx::query_as(
        "SELECT i.name, i.email, i.role FROM invites i
          WHERE i.token_hash = $1 AND i.used_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
            AND NOT EXISTS (SELECT 1 FROM users u WHERE lower(u.email) = lower(i.email))",
    )
    .bind(&hash[..])
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(name, email, role)| OpenInvite { name, email, role }))
}

/// Uses the invite up and makes its user, in one transaction; every way an invite can fail (used, run out, taken back,
/// unknown) is `invite_invalid`. The account gets the invite's name when it has one, and `name` is then not looked at
/// (older apps still send one); otherwise `name` it is, 422 `name_empty` when blank. The invite is looked at before the
/// password is hashed, so a caller without a usable invite never gets the hashing work. Returns the new user's id,
/// email, name and role.
pub async fn accept_invite(db: &PgPool, token_hash: Option<[u8; 32]>, name: &str, password: &str) -> Result<(Uuid, String, String, Role), ApiError> {
    if password.chars().count() < crate::auth::MIN_PASSWORD_CHARS {
        return Err(weak_password());
    }
    let hash = token_hash.ok_or_else(invite_invalid)?;
    // only a look: the use-up below is what makes it single-use
    let named: Option<Option<String>> =
        sqlx::query_scalar("SELECT name FROM invites WHERE token_hash = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now()")
            .bind(&hash[..])
            .fetch_optional(db)
            .await?;
    let Some(named) = named else { return Err(invite_invalid()) };
    let typed = name.trim();
    if named.is_none() && typed.is_empty() {
        return Err(name_empty());
    }
    let password_hash = hash_blocking(password).await?;
    let mut tx = db.begin().await?;
    let invite: Option<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        "UPDATE invites SET used_at = now() WHERE token_hash = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now()
         RETURNING id, email, role, name",
    )
    .bind(&hash[..])
    .fetch_optional(&mut *tx)
    .await?;
    let (_, email, role, named) = invite.ok_or_else(invite_invalid)?;
    let role = Role::parse(&role).ok_or_else(invite_invalid)?;
    let name = match named {
        Some(n) => n,
        None if typed.is_empty() => return Err(name_empty()),
        None => typed.to_string(),
    };
    // an account made some other way since the invite was written: the invite is no use any more
    let id = insert_user(&mut *tx, &email, &name, role, &password_hash).await.map_err(|e| if e.code == "email_taken" { invite_invalid() } else { e })?;
    tx.commit().await?;
    Ok((id, email, name, role))
}

fn no_person() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no account with that email.")
}

/// Switches a person off: `users.disabled` set, every live session and agent token ended (`revoked_at`), and each of
/// their requests that was never sent cancelled (state 4, its hold released; `queue::cancel_unsent_of`). Videos already
/// at a provider are finished and kept; nothing is deleted. 422 `last_admin` for the last enabled admin. Audit
/// `user_disabled` with the counts. Returns (sessions ended, requests cancelled).
pub async fn disable_user(db: &PgPool, email: &str) -> Result<(u64, u64), ApiError> {
    disable_user_as(db, email, None).await
}

/// `disable_user` done by `by`, a signed-in manager (`PATCH /v1/admin/people/{id}`): the same steps, and the audit row
/// names them. `None` is the command line.
pub async fn disable_user_as(db: &PgPool, email: &str, by: Option<&Auth>) -> Result<(u64, u64), ApiError> {
    let user: Option<(Uuid, String, bool)> = sqlx::query_as("SELECT id, role, disabled FROM users WHERE lower(email) = lower($1)").bind(email.trim()).fetch_optional(db).await?;
    let (id, role, _) = user.ok_or_else(no_person)?;
    let mut tx = db.begin().await?;
    // one switch-off at a time (its own lock class, held alone), so two managers cannot switch off the last two
    // admins together
    sqlx::query("SELECT pg_advisory_xact_lock(6000005, 0)").execute(&mut *tx).await?;
    if role == "admin" {
        let others: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE role = 'admin' AND NOT disabled AND id <> $1").bind(id).fetch_one(&mut *tx).await?;
        if others == 0 {
            return Err(unprocessable("last_admin", "There must be one admin left."));
        }
    }
    sqlx::query("UPDATE users SET disabled = true WHERE id = $1").bind(id).execute(&mut *tx).await?;
    let sessions = sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL").bind(id).execute(&mut *tx).await?.rows_affected();
    // an agent token is a sign-in too: switching the person on again does not bring it back
    let tokens =
        sqlx::query("UPDATE agent_tokens SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL").bind(id).execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;
    // after the switch: a worker that claims one of their queued rows from now on cancels it itself (ruling C7)
    let cancelled = crate::queue::cancel_unsent_of(db, id).await?;
    let detail = json!({"user": id.to_string(), "sessions": sessions, "agent_tokens": tokens, "cancelled": cancelled});
    audit_as(db, by, "user_disabled", email.trim(), detail).await;
    Ok((sessions, cancelled))
}

/// Switches a person on again: only the flag is cleared (they sign in again; cancelled requests stay cancelled).
/// Audit `user_enabled`.
pub async fn enable_user(db: &PgPool, email: &str) -> Result<(), ApiError> {
    enable_user_as(db, email, None).await
}

/// `enable_user` done by `by`, a signed-in manager; the audit row names them. `None` is the command line.
pub async fn enable_user_as(db: &PgPool, email: &str, by: Option<&Auth>) -> Result<(), ApiError> {
    let id: Option<Uuid> = sqlx::query_scalar("UPDATE users SET disabled = false WHERE lower(email) = lower($1) RETURNING id").bind(email.trim()).fetch_optional(db).await?;
    let id = id.ok_or_else(no_person)?;
    audit_as(db, by, "user_enabled", email.trim(), json!({"user": id.to_string()})).await;
    Ok(())
}

/// Puts the person with `email` in a project (nothing happens when they already are). 404 for an unknown project or email.
pub async fn add_member(db: &PgPool, project: Uuid, email: &str) -> Result<(), ApiError> {
    let user: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = lower($1)").bind(email.trim()).fetch_optional(db).await?;
    let user = user.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no account with that email."))?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM projects WHERE id = $1)").bind(project).fetch_one(db).await?;
    if !exists {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no project with that id."));
    }
    let added = sqlx::query("INSERT INTO project_members (project_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(project)
        .bind(user)
        .execute(db)
        .await?
        .rows_affected();
    if added > 0 {
        audit(db, None, "member_added", &project.to_string(), json!({"user": user.to_string()})).await;
    }
    Ok(())
}

/// A new session for `user`; returns its token (only the hash is stored).
pub async fn session_for(db: &PgPool, user: Uuid, device: &str) -> Result<String, ApiError> {
    let (token, hash) = new_token();
    let device: String = device.chars().take(200).collect();
    sqlx::query("INSERT INTO sessions (id, user_id, token_hash, device) VALUES ($1, $2, $3, $4)")
        .bind(Uuid::new_v4())
        .bind(user)
        .bind(&hash[..])
        .bind(device)
        .execute(db)
        .await?;
    Ok(token)
}

fn unprocessable(code: &'static str, message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// 404 `unknown_model` unless the team's list has the model (a model of this build, or one from a provider's list).
async fn known_model(db: &PgPool, model: &str) -> Result<(), ApiError> {
    let there: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM models WHERE id = $1)").bind(model).fetch_one(db).await?;
    if there || builtin_models().iter().any(|m| m.id == model) {
        Ok(())
    } else {
        Err(unknown_model())
    }
}

fn unknown_model() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "unknown_model", "This build does not know that model.")
}

/// Keys shorter than this are refused so that the last four characters kept for display never reveal one.
const MIN_KEY_CHARS: usize = 8;

/// True for an address that is not `https`: outside development a key never travels in clear, not even to this
/// computer (3b, Q3). An address that is no URL at all is left to the adapter, which refuses it.
fn not_https(base_url: &str) -> bool {
    url::Url::parse(base_url).is_ok_and(|u| u.scheme() != "https")
}

/// A provider account. The key is sealed with the master key before it is written; only the sealed bytes and its last
/// four characters are stored. The key is in no error text and no audit line. 409 `label_taken` for a used label.
/// `options` is the account's settings object (`usd_per_credit` for Kie, `upload_base`, `download_hosts`, ...); the
/// adapter is built with it once, so options it refuses are refused here.
pub async fn add_provider(db: &PgPool, cfg: &Config, provider: &str, label: &str, base_url: &str, key: &str, options: &Value) -> Result<Uuid, ApiError> {
    add_provider_as(db, cfg, provider, label, base_url, key, options, None).await
}

/// `add_provider` done by `by`, a signed-in manager (`POST /v1/admin/keys`); the audit row names them.
#[allow(clippy::too_many_arguments)]
pub async fn add_provider_as(
    db: &PgPool,
    cfg: &Config,
    provider: &str,
    label: &str,
    base_url: &str,
    key: &str,
    options: &Value,
    by: Option<&Auth>,
) -> Result<Uuid, ApiError> {
    let (provider, label, base_url) = (provider.trim(), label.trim(), base_url.trim());
    if label.is_empty() {
        return Err(unprocessable("bad_label", "Give the account a label."));
    }
    check_key(key)?;
    if !cfg.dev && not_https(base_url) {
        return Err(unprocessable("bad_provider_url", "The provider address must start with https://."));
    }
    let Some(object) = options.as_object() else {
        return Err(unprocessable("bad_provider_options", "The account options must be a JSON object."));
    };
    check_options(object)?;
    // build once to refuse an unknown provider, a bad address, options the adapter cannot use or a key that cannot be
    // sent; its errors never hold the key
    takes_providers::build(provider, base_url, key, options, cfg.dev).map_err(|e| unprocessable("bad_provider", &e))?;
    let last4 = last4_of(key);
    let sealed = crypto::seal(&cfg.master_key, key.as_bytes());
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO provider_accounts (provider, label, base_url, key_enc, key_last4, options) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(provider)
    .bind(label)
    .bind(base_url)
    .bind(&sealed)
    .bind(&last4)
    .bind(options)
    .fetch_one(db)
    .await
    .map_err(|e| if unique_violation(&e) { label_taken() } else { e.into() })?;
    audit_as(db, by, "provider_added", label, json!({"provider": provider, "account": id.to_string()})).await;
    Ok(id)
}

/// A key long enough that its last four characters never reveal it (422 `bad_key`).
pub fn check_key(key: &str) -> Result<(), ApiError> {
    if key.chars().count() < MIN_KEY_CHARS {
        return Err(unprocessable("bad_key", "The provider key is missing or too short."));
    }
    Ok(())
}

/// The last four characters of a key (what managers see of it).
fn last4_of(key: &str) -> String {
    key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect()
}

/// The account options the server knows.
pub const ACCOUNT_OPTIONS: &[&str] = &["usd_per_credit", "upload_base", "download_hosts", "hold_margin", "drift_tolerance_usd"];

/// Refuses an option name the server does not know and a value of the wrong kind, with a sentence. The adapter
/// checks the rest (Kie's `usd_per_credit`, the `upload_base` address) when it is built.
fn check_options(options: &serde_json::Map<String, Value>) -> Result<(), ApiError> {
    let bad = |m: String| Err(unprocessable("bad_provider_options", &m));
    for (name, value) in options {
        match name.as_str() {
            "usd_per_credit" if !value.as_f64().is_some_and(|v| v.is_finite() && v > 0.0) => return bad("usd_per_credit must be a number above 0.".into()),
            "hold_margin" if !value.as_f64().is_some_and(|v| v.is_finite() && v >= 1.0) => return bad("hold_margin must be a number of 1 or more.".into()),
            "drift_tolerance_usd" if !value.as_f64().is_some_and(|v| v.is_finite() && v >= 0.0) => {
                return bad("drift_tolerance_usd must be a number of 0 or more.".into())
            }
            "upload_base" if !value.is_string() => return bad("upload_base must be an address.".into()),
            "download_hosts" if !value.as_array().is_some_and(|a| a.iter().all(Value::is_string)) => {
                return bad("download_hosts must be a list of host names.".into())
            }
            known if ACCOUNT_OPTIONS.contains(&known) => {}
            other => return bad(format!("unknown option {other}")),
        }
    }
    Ok(())
}

/// "k=v" items into option pairs: a number, `true` / `false`, or text; `download_hosts=a.com,b.com` is a list (an
/// empty value an empty list: any public host).
pub fn parse_options(items: &[String]) -> Result<Vec<(String, Value)>, String> {
    items
        .iter()
        .map(|item| {
            let (name, value) = item.split_once('=').ok_or_else(|| format!("\"{item}\" is not NAME=VALUE, for example usd_per_credit=0.005"))?;
            let (name, value) = (name.trim(), value.trim());
            if name.is_empty() {
                return Err(format!("\"{item}\" has no name before ="));
            }
            let value = if name == "download_hosts" {
                Value::Array(value.split(',').map(str::trim).filter(|h| !h.is_empty()).map(|h| Value::String(h.to_string())).collect())
            } else if let Ok(n) = value.parse::<f64>() {
                if !n.is_finite() {
                    return Err(format!("\"{item}\" is not a usable number"));
                }
                json!(n)
            } else if value == "true" || value == "false" {
                Value::Bool(value == "true")
            } else {
                Value::String(value.to_string())
            };
            Ok((name.to_string(), value))
        })
        .collect()
}

fn no_account() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no provider account with that label.")
}

/// The account row's parts a change needs: (id, provider, base url, sealed key, options).
async fn account_by_label(db: &PgPool, label: &str) -> Result<(Uuid, String, String, Vec<u8>, Value), ApiError> {
    let row: Option<(Uuid, String, String, Vec<u8>, Value)> = sqlx::query_as("SELECT id, provider, base_url, key_enc, options FROM provider_accounts WHERE label = $1 AND removed_at IS NULL")
        .bind(label.trim())
        .fetch_optional(db)
        .await?;
    row.ok_or_else(no_account)
}

/// Seals a new key for the account called `label` (the key comes from the environment or stdin, never an
/// argument). The adapter is built with it first, so a key that cannot be sent is refused; `rev` goes up, so every
/// worker builds its adapter again with the new key without a restart. Audit `provider_key_rotated` with the last
/// four characters only.
pub async fn rotate_key(db: &PgPool, cfg: &Config, label: &str, key: &str) -> Result<(), ApiError> {
    rotate_key_as(db, cfg, label, key, None).await
}

/// `rotate_key` done by `by`, a signed-in manager (`POST /v1/admin/keys/{id}/key`); the audit row names them.
pub async fn rotate_key_as(db: &PgPool, cfg: &Config, label: &str, key: &str, by: Option<&Auth>) -> Result<(), ApiError> {
    check_key(key)?;
    let (id, provider, base_url, _, options) = account_by_label(db, label).await?;
    takes_providers::build(&provider, &base_url, key, &options, cfg.dev).map_err(|e| unprocessable("bad_provider", &e))?;
    let last4 = last4_of(key);
    let sealed = crypto::seal(&cfg.master_key, key.as_bytes());
    sqlx::query("UPDATE provider_accounts SET key_enc = $2, key_last4 = $3, rev = rev + 1 WHERE id = $1")
        .bind(id)
        .bind(&sealed)
        .bind(&last4)
        .execute(db)
        .await?;
    audit_as(db, by, "provider_key_rotated", label.trim(), json!({"account": id.to_string(), "last4": last4})).await;
    Ok(())
}

/// Changes the account's options (merged into the stored ones; names from `ACCOUNT_OPTIONS`) and limits. The adapter
/// is built once with the new values before anything is written, so options it refuses are refused here with its
/// sentence. `rev` goes up (workers rebuild their adapter). Audit `provider_updated` (never the key).
pub async fn set_account(db: &PgPool, cfg: &Config, label: &str, options: &[(String, Value)], max_in_flight: Option<i32>, per_10s: Option<i32>) -> Result<(), ApiError> {
    if max_in_flight.is_some_and(|n| n < 1) || per_10s.is_some_and(|n| n < 1) {
        return Err(unprocessable("bad_provider_options", "--max-in-flight and --per-10s must be 1 or more."));
    }
    let (id, provider, base_url, enc, stored) = account_by_label(db, label).await?;
    let mut merged = stored.as_object().cloned().unwrap_or_default();
    for (name, value) in options {
        merged.insert(name.clone(), value.clone());
    }
    check_options(&merged)?;
    let merged = Value::Object(merged);
    let key = crate::routing::open_key(&cfg.master_key, id, &enc)?;
    takes_providers::build(&provider, &base_url, &key, &merged, cfg.dev).map_err(|e| unprocessable("bad_provider", &e))?;
    drop(key);
    sqlx::query(
        "UPDATE provider_accounts SET options = $2, max_in_flight = COALESCE($3, max_in_flight), max_submits_per_10s = COALESCE($4, max_submits_per_10s),
                rev = rev + 1
          WHERE id = $1",
    )
    .bind(id)
    .bind(&merged)
    .bind(max_in_flight)
    .bind(per_10s)
    .execute(db)
    .await?;
    let names: Vec<&str> = options.iter().map(|(n, _)| n.as_str()).collect();
    audit(
        db,
        None,
        "provider_updated",
        label.trim(),
        json!({"account": id.to_string(), "options": names, "max_in_flight": max_in_flight, "per_10s": per_10s}),
    )
    .await;
    Ok(())
}

/// Switches the account on or off. Off: it takes no new request (it leaves every model's route), and what it was
/// sent still finishes there. Audit `provider_enabled` / `provider_disabled`.
pub async fn enable_account(db: &PgPool, label: &str, on: bool) -> Result<(), ApiError> {
    enable_account_as(db, label, on, None).await
}

/// `enable_account` done by `by`, a signed-in manager (`PATCH /v1/admin/keys/{id}`); the audit row names them.
pub async fn enable_account_as(db: &PgPool, label: &str, on: bool, by: Option<&Auth>) -> Result<(), ApiError> {
    let id: Option<Uuid> = sqlx::query_scalar("UPDATE provider_accounts SET enabled = $2, rev = rev + 1 WHERE label = $1 AND removed_at IS NULL RETURNING id")
        .bind(label.trim())
        .bind(on)
        .fetch_optional(db)
        .await?;
    let id = id.ok_or_else(no_account)?;
    audit_as(db, by, if on { "provider_enabled" } else { "provider_disabled" }, label.trim(), json!({"account": id.to_string()})).await;
    Ok(())
}

pub fn label_taken() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "label_taken", "A key is already called that. Give this one another name.")
}

/// Gives the account `id` the label `label` (already checked by the caller). 409 `label_taken` for a label another
/// account has, 404 when there is no such account. Nothing else changes (the adapter is not rebuilt). Audit
/// `provider_renamed` (from, to), naming `by`.
pub async fn rename_account_as(db: &PgPool, id: Uuid, label: &str, by: Option<&Auth>) -> Result<(), ApiError> {
    let mut tx = db.begin().await?;
    let old: Option<String> = sqlx::query_scalar("SELECT label FROM provider_accounts WHERE id = $1 AND removed_at IS NULL FOR UPDATE").bind(id).fetch_optional(&mut *tx).await?;
    let old = old.ok_or_else(no_account)?;
    if old == label {
        return Ok(());
    }
    sqlx::query("UPDATE provider_accounts SET label = $2 WHERE id = $1")
        .bind(id)
        .bind(label)
        .execute(&mut *tx)
        .await
        .map_err(|e| if unique_violation(&e) { label_taken() } else { e.into() })?;
    tx.commit().await?;
    audit_as(db, by, "provider_renamed", label, json!({"account": id.to_string(), "from": old, "to": label})).await;
    Ok(())
}

/// Removes the key `id` for good (`DELETE /v1/admin/keys/{id}`). Its secret is erased: an empty sealed text takes
/// its place, so nothing on the server can ever send with it again. It is switched off, leaves every model's list,
/// and the people who were put on it go back to the team's keys. The row itself stays (`removed_at`), because costs
/// and history point at it; its label gets " (removed)" so the name is free for a new key. A take that is being made
/// with it can no longer be fetched and fails. 404 for a key that is not there (or was removed before) and for the
/// Google Flow option, which is no key. Audit `provider_removed`, naming `by`. Returns the label the key had.
pub async fn remove_account_as(db: &PgPool, cfg: &Config, id: Uuid, by: Option<&Auth>) -> Result<String, ApiError> {
    let mut tx = db.begin().await?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT label, provider FROM provider_accounts WHERE id = $1 AND removed_at IS NULL FOR UPDATE").bind(id).fetch_optional(&mut *tx).await?;
    let (label, provider) = row.ok_or_else(no_account)?;
    if provider == takes_providers::flow::PROVIDER {
        return Err(no_account());
    }
    // a name no other row has: "<label> (removed)", then "(removed 2)", ...
    let mut gone = format!("{label} (removed)");
    let mut n = 1;
    while sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM provider_accounts WHERE label = $1)").bind(&gone).fetch_one(&mut *tx).await? {
        n += 1;
        gone = format!("{label} (removed {n})");
    }
    let nothing = crypto::seal(&cfg.master_key, b"");
    sqlx::query(
        "UPDATE provider_accounts SET key_enc = $2, key_last4 = '', enabled = false, label = $3, removed_at = now(), rev = rev + 1,
                last_fault = NULL, last_fault_at = NULL, drift_usd = NULL, drift_at = NULL
          WHERE id = $1",
    )
    .bind(id)
    .bind(&nothing)
    .bind(&gone)
    .execute(&mut *tx)
    .await?;
    let models = sqlx::query("DELETE FROM model_policy WHERE provider_account_id = $1").bind(id).execute(&mut *tx).await?.rows_affected();
    let people = sqlx::query("UPDATE users SET provider_account_id = NULL WHERE provider_account_id = $1").bind(id).execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;
    audit_as(db, by, "provider_removed", &label, json!({"account": id.to_string(), "provider": provider, "models": models, "people": people})).await;
    Ok(label)
}

/// What one balance read gave.
#[derive(Clone, Debug, PartialEq)]
pub enum Balance {
    /// The balance in USD (kept as a snapshot).
    Read(f64),
    /// The provider gave none: `refused` when it did not accept the key; `words` say why (never with the key).
    Failed { refused: bool, words: String },
}

/// Asks the account `id`'s provider for its balance once, through its adapter, waiting at most `wait` for the answer
/// (a manager's app waits 30 s for the server's: a provider that holds the call must not make the server look
/// unreachable). A balance it gives is kept as a `provider_balance_snapshots` row, and a fault the answer disproves is
/// cleared ("key refused" always, "no credit" when there is money). When it gives none, or not in time, nothing is
/// written. 404 is the caller's: an unknown account is `no_route` here.
pub async fn read_balance(db: &PgPool, providers: &crate::routing::Providers, id: Uuid, wait: Duration) -> Result<Balance, ApiError> {
    let route = providers.by_account(db, id).await?;
    let Ok(answer) = tokio::time::timeout(wait, route.provider.balance()).await else {
        return Ok(Balance::Failed { refused: false, words: "the provider did not answer in time".to_string() });
    };
    let usd = match answer {
        Ok(usd) if usd.is_finite() => usd,
        Ok(_) => return Ok(Balance::Failed { refused: false, words: "the provider's balance is not a number".to_string() }),
        Err(e) => return Ok(Balance::Failed { refused: e == takes_providers::ProviderError::Auth, words: e.to_string() }),
    };
    crate::balance::snapshot(db, id, usd).await?;
    let fault: Option<String> = sqlx::query_scalar("SELECT last_fault FROM provider_accounts WHERE id = $1").bind(id).fetch_one(db).await?;
    if fault.as_deref() == Some("key refused") || (fault.as_deref() == Some("no credit") && usd > 0.0) {
        providers.clear_fault(db, id).await?;
    }
    Ok(Balance::Read(usd))
}

/// One line per account, by label: `<label> <provider> on|off key …<last4> in-flight <n> [fault: <words>]`
/// (in flight: its rows being sent or made, states 1 and 5). Never more of a key than its last four characters.
pub async fn list_accounts(db: &PgPool) -> Result<Vec<String>, ApiError> {
    let rows: Vec<(String, String, bool, String, i64, Option<String>, Option<f64>)> = sqlx::query_as(
        "SELECT a.label, a.provider, a.enabled, a.key_last4,
                (SELECT count(*) FROM generations g WHERE g.provider_account_id = a.id AND g.state IN (1, 5)),
                a.last_fault, a.drift_usd::float8
           FROM provider_accounts a WHERE a.removed_at IS NULL ORDER BY a.label",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(label, provider, on, last4, in_flight, fault, drift)| {
            let mut line = format!("{label} {provider} {} key \u{2026}{last4} in-flight {in_flight}", if on { "on" } else { "off" });
            if let Some(f) = fault {
                line.push_str(&format!(" fault: {f}"));
            }
            if let Some(d) = drift {
                line.push_str(&format!(" drift: {d:.2} USD"));
            }
            line
        })
        .collect())
}

/// Asks the account's provider for its balance in USD and keeps it as a `provider_balance_snapshots` row. For a
/// manager's terminal only: it is never sent to the app.
pub async fn account_balance(db: &PgPool, providers: &crate::routing::Providers, label: &str) -> Result<f64, ApiError> {
    let (id, ..) = account_by_label(db, label).await?;
    let route = providers.by_account(db, id).await?;
    let usd = route
        .provider
        .balance()
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, "provider_error", format!("The provider did not give a balance: {e}")))?;
    if !usd.is_finite() {
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "provider_error", "The provider's balance is not a number."));
    }
    crate::balance::snapshot(db, id, usd).await?;
    Ok(usd)
}

/// What `provider` charges for `model`: USD per output second for every resolution the model offers, and USD per
/// second of input video (reference videos and an edit's source) by resolution — either one figure for every
/// resolution or none (the output rate then applies). For a picture model the two are USD per picture made, by size,
/// and USD per input picture, by size (none: input pictures cost nothing); the row's `unit` says which
/// (`per_second` or `per_image`). Routing needs this row before it switches the pair on; the ledger's holds are
/// priced from it. 422 `bad_price` for a missing, extra or unknown size or a figure that is not above zero; nothing is
/// written then.
pub async fn set_price(db: &PgPool, provider: &str, model: &str, usd_per_second: &[(&str, f64)], video_input: &[(&str, f64)]) -> Result<(), ApiError> {
    set_price_as(db, provider, model, usd_per_second, video_input, None).await
}

/// `set_price` done by `by`, a signed-in manager (a key's default prices); the audit row names them.
pub async fn set_price_as(
    db: &PgPool,
    provider: &str,
    model: &str,
    usd_per_second: &[(&str, f64)],
    video_input: &[(&str, f64)],
    by: Option<&Auth>,
) -> Result<(), ApiError> {
    let manifest = builtin_models().into_iter().find(|m| m.id == model).ok_or_else(unknown_model)?;
    let mut wanted: Vec<String> = manifest.params.iter().find(|p| p.id == "resolution").map(|p| p.options.clone()).unwrap_or_default();
    wanted.sort();
    let covers = |prices: &[(&str, f64)]| {
        let mut given: Vec<String> = prices.iter().map(|(r, _)| r.to_string()).collect();
        given.sort();
        given == wanted && prices.iter().all(|(_, v)| v.is_finite() && *v > 0.0)
    };
    if !covers(usd_per_second) || !(video_input.is_empty() || covers(video_input)) {
        return Err(unprocessable(
            "bad_price",
            &format!("Give a price above zero for each of: {}. Input-video prices are given for each of them too, or not at all.", wanted.join(", ")),
        ));
    }
    let map = |prices: &[(&str, f64)]| -> serde_json::Map<String, serde_json::Value> { prices.iter().map(|(r, v)| (r.to_string(), json!(v))).collect() };
    let (per_second, video_input) = (map(usd_per_second), map(video_input));
    let unit = price_unit(&manifest.kind);
    sqlx::query(
        "INSERT INTO price_table (provider, model, usd_per_second, video_input, unit) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (provider, model) DO UPDATE
           SET usd_per_second = EXCLUDED.usd_per_second, video_input = EXCLUDED.video_input, unit = EXCLUDED.unit, updated_at = now()",
    )
    .bind(provider.trim())
    .bind(model)
    .bind(serde_json::Value::Object(per_second.clone()))
    .bind(serde_json::Value::Object(video_input.clone()))
    .bind(unit)
    .execute(db)
    .await?;
    audit_as(db, by, "price_set", &format!("{}/{model}", provider.trim()), json!({"usd_per_second": per_second, "video_input": video_input, "unit": unit})).await;
    Ok(())
}

/// What a price row's figures are for, by the kind of its model: `per_image` for a picture model, else `per_second`.
pub fn price_unit(kind: &str) -> &'static str {
    if kind == "image" {
        "per_image"
    } else {
        "per_second"
    }
}

/// Puts the account called `label` first in the model's list. 422 `no_price` until the account's provider has a price
/// row for the model; 404 `unknown_model` / `not_found` for a model or label that does not exist.
pub async fn set_route(db: &PgPool, model: &str, label: &str) -> Result<(), ApiError> {
    set_route_as(db, model, label, None).await
}

/// `set_route` done by `by`, a signed-in manager (a key made the team default); the audit row names them.
pub async fn set_route_as(db: &PgPool, model: &str, label: &str, by: Option<&Auth>) -> Result<(), ApiError> {
    known_model(db, model).await?;
    let account: Option<(Uuid, String)> = sqlx::query_as("SELECT id, provider FROM provider_accounts WHERE label = $1").bind(label.trim()).fetch_optional(db).await?;
    let (account, provider) = account.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no provider account with that label."))?;
    let priced: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM price_table WHERE provider = $1 AND model = $2)").bind(&provider).bind(model).fetch_one(db).await?;
    if !priced {
        return Err(unprocessable("no_price", "That model has no price for this provider yet. Set one first."));
    }
    sqlx::query(
        "INSERT INTO model_policy (model, provider_account_id, priority, enabled)
         VALUES ($1, $2, COALESCE((SELECT min(priority) FROM model_policy WHERE model = $1 AND provider_account_id <> $2), 1) - 1, true)
         ON CONFLICT (model, provider_account_id) DO UPDATE SET priority = EXCLUDED.priority, enabled = true, updated_at = now()",
    )
    .bind(model)
    .bind(account)
    .execute(db)
    .await?;
    audit_as(db, by, "route_set", model, json!({"account": account.to_string(), "label": label.trim()})).await;
    Ok(())
}

/// The account called `label` and its provider, for the route commands; 404 when there is none.
async fn route_account(db: &PgPool, model: &str, label: &str) -> Result<(Uuid, String), ApiError> {
    known_model(db, model).await?;
    let account: Option<(Uuid, String)> = sqlx::query_as("SELECT id, provider FROM provider_accounts WHERE label = $1").bind(label.trim()).fetch_optional(db).await?;
    account.ok_or_else(no_account)
}

/// Puts the account called `label` last in the model's list (the fallback): priority = the list's highest + 1 (an
/// account already in the list moves to the end and is switched on). 422 `no_price` until its provider has a price
/// row for the model.
pub async fn add_route(db: &PgPool, model: &str, label: &str) -> Result<(), ApiError> {
    add_route_as(db, model, label, None).await
}

/// `add_route` done by `by`, a signed-in manager (a key added after the first); the audit row names them.
pub async fn add_route_as(db: &PgPool, model: &str, label: &str, by: Option<&Auth>) -> Result<(), ApiError> {
    let (account, provider) = route_account(db, model, label).await?;
    let priced: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM price_table WHERE provider = $1 AND model = $2)").bind(&provider).bind(model).fetch_one(db).await?;
    if !priced {
        return Err(unprocessable("no_price", "That model has no price for this provider yet. Set one first."));
    }
    sqlx::query(
        "INSERT INTO model_policy (model, provider_account_id, priority, enabled)
         VALUES ($1, $2, COALESCE((SELECT max(priority) FROM model_policy WHERE model = $1 AND provider_account_id <> $2), -1) + 1, true)
         ON CONFLICT (model, provider_account_id) DO UPDATE SET priority = EXCLUDED.priority, enabled = true, updated_at = now()",
    )
    .bind(model)
    .bind(account)
    .execute(db)
    .await?;
    audit_as(db, by, "route_added", model, json!({"account": account.to_string(), "label": label.trim()})).await;
    Ok(())
}

/// Switches the account called `label` off in the model's list (the row stays; `route set` / `route add` switch it
/// on again). 404 when the account is not in the list.
pub async fn disable_route(db: &PgPool, model: &str, label: &str) -> Result<(), ApiError> {
    let (account, _) = route_account(db, model, label).await?;
    let changed = sqlx::query("UPDATE model_policy SET enabled = false, updated_at = now() WHERE model = $1 AND provider_account_id = $2")
        .bind(model)
        .bind(account)
        .execute(db)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "not_found", "That account is not in the model's list."));
    }
    audit(db, None, "route_disabled", model, json!({"account": account.to_string(), "label": label.trim()})).await;
    Ok(())
}

/// The model's list in order: `1 <label> <provider> on|off` (off when the entry or the account is switched off).
pub async fn list_routes(db: &PgPool, model: &str) -> Result<Vec<String>, ApiError> {
    known_model(db, model).await?;
    let rows: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT a.label, a.provider, p.enabled AND a.enabled
           FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
          WHERE p.model = $1 ORDER BY p.priority",
    )
    .bind(model)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().enumerate().map(|(n, (label, provider, on))| format!("{} {label} {provider} {}", n + 1, if on { "on" } else { "off" })).collect())
}

/// The largest limit a budget row holds (`numeric(12,2)`).
const BUDGET_MAX_USD: f64 = 9_999_999_999.0;

/// The person a budget row is for: `None` for the team and for the default of everyone. 422 `bad_budget` for an email
/// with scope `team`; 404 for an email nobody has.
async fn budget_person(db: &PgPool, scope: Scope, email: Option<&str>) -> Result<Option<(Uuid, String)>, ApiError> {
    let Some(email) = email.map(str::trim) else { return Ok(None) };
    if scope == Scope::Team {
        return Err(unprocessable("bad_budget", "--email is only for --scope user: a team limit is for everyone together."));
    }
    let user: Option<(Uuid, String)> = sqlx::query_as("SELECT id, email FROM users WHERE lower(email) = lower($1)").bind(email).fetch_optional(db).await?;
    user.map(Some).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no account with that email."))
}

fn budget_subject(scope: Scope, person: &Option<(Uuid, String)>, period: Period) -> String {
    match (scope, person) {
        (Scope::Team, _) => format!("team/{period}"),
        (Scope::User, None) => format!("user/*/{period}"),
        (Scope::User, Some((_, email))) => format!("user/{email}/{period}"),
    }
}

fn budget_detail(scope: Scope, person: &Option<(Uuid, String)>, period: Period, usd: f64) -> serde_json::Value {
    json!({
        "scope": scope.as_str(),
        "user": person.as_ref().map(|(id, _)| id.to_string()),
        "email": person.as_ref().map(|(_, e)| e.clone()),
        "period": period.as_str(),
        "usd": usd,
    })
}

/// Sets a spending limit in USD: the team's (`email` must be `None`), one person's (`Some(email)`), or the default
/// for every person without their own (`Scope::User` and `None`). Replaces and switches on an earlier row of the
/// same scope, person and period. 422 `bad_budget` for a figure that is not 0 or more; audit `budget_set`.
pub async fn set_budget(db: &PgPool, scope: Scope, email: Option<&str>, period: Period, usd: f64) -> Result<(), ApiError> {
    if !(usd.is_finite() && (0.0..=BUDGET_MAX_USD).contains(&usd)) {
        return Err(unprocessable("bad_budget", "Give a limit of 0 or more in USD, for example 150 or 25.50."));
    }
    let person = budget_person(db, scope, email).await?;
    let usd: f64 = sqlx::query_scalar(
        "INSERT INTO budgets (scope, user_id, period, limit_usd, enabled) VALUES ($1, $2, $3, $4::float8::numeric, true)
         ON CONFLICT (scope, user_id, period) DO UPDATE SET limit_usd = EXCLUDED.limit_usd, enabled = true, updated_at = now()
         RETURNING limit_usd::float8",
    )
    .bind(scope.as_str())
    .bind(person.as_ref().map(|(id, _)| *id))
    .bind(period.as_str())
    .bind(usd)
    .fetch_one(db)
    .await?;
    audit(db, None, "budget_set", &budget_subject(scope, &person, period), budget_detail(scope, &person, period, usd)).await;
    Ok(())
}

/// Switches a limit off (the row stays, `enabled = false`); a person's own row cleared lets the default apply again.
/// `false` when no such limit was on (nothing written). Audit `budget_cleared` with the figure that was set.
pub async fn clear_budget(db: &PgPool, scope: Scope, email: Option<&str>, period: Period) -> Result<bool, ApiError> {
    let person = budget_person(db, scope, email).await?;
    let old: Option<f64> = sqlx::query_scalar(
        "UPDATE budgets SET enabled = false, updated_at = now()
          WHERE scope = $1 AND user_id IS NOT DISTINCT FROM $2 AND period = $3 AND enabled
          RETURNING limit_usd::float8",
    )
    .bind(scope.as_str())
    .bind(person.as_ref().map(|(id, _)| *id))
    .bind(period.as_str())
    .fetch_optional(db)
    .await?;
    let Some(usd) = old else { return Ok(false) };
    audit(db, None, "budget_cleared", &budget_subject(scope, &person, period), budget_detail(scope, &person, period, usd)).await;
    Ok(true)
}

/// The limits that are on, one line each: `team day 150.00`, `user * month 300.00` (the default for everyone),
/// `user a@x day 25.00`. The team first, then the default, then people by email; days before months.
pub async fn list_budgets(db: &PgPool) -> Result<Vec<String>, ApiError> {
    let rows: Vec<(String, Option<String>, String, String)> = sqlx::query_as(
        "SELECT b.scope, u.email, b.period, to_char(b.limit_usd, 'FM9999999999990.00')
           FROM budgets b LEFT JOIN users u ON u.id = b.user_id
          WHERE b.enabled
          ORDER BY b.scope, u.email NULLS FIRST, b.period",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(scope, email, period, usd)| match scope.as_str() {
            "team" => format!("team {period} {usd}"),
            _ => format!("user {} {period} {usd}", email.as_deref().unwrap_or("*")),
        })
        .collect())
}

/// Development only (the caller checks `TAKES_DEV`): adds `items` finished generations for the editor with `email` in
/// the project called `project` (made, with the editor as its only member, when they have none of that name). Each
/// copies the newest finished generation of that editor and shares its output files (same hashes and paths), and
/// they are spread evenly over the last 400 days. The generations and their outputs go in with one statement inside
/// one transaction. Returns how many were added.
pub async fn seed_history(db: &PgPool, email: &str, project: &str, items: u32) -> Result<u64, ApiError> {
    if items == 0 {
        return Err(unprocessable("bad_items", "Give a number of items above 0."));
    }
    let name = project.trim();
    if name.is_empty() {
        return Err(unprocessable("bad_project", "Give the project a name."));
    }
    let user: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = lower($1)").bind(email.trim()).fetch_optional(db).await?;
    let user = user.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no account with that email."))?;
    let mut tx = db.begin().await?;
    let template: Option<Uuid> = sqlx::query_scalar(
        "SELECT g.id FROM generations g
         WHERE g.user_id = $1 AND g.state = 2 AND EXISTS (SELECT 1 FROM outputs o WHERE o.generation_id = g.id)
         ORDER BY g.finished_at DESC NULLS LAST, g.seq DESC LIMIT 1",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;
    let template = template.ok_or_else(|| unprocessable("no_template", "There is no finished video to copy yet. Make one first."))?;
    let existing: Option<Uuid> = sqlx::query_scalar("SELECT p.id FROM projects p JOIN project_members m ON m.project_id = p.id WHERE m.user_id = $1 AND lower(p.name) = lower($2)")
        .bind(user)
        .bind(name)
        .fetch_optional(&mut *tx)
        .await?;
    let project_id = match existing {
        Some(id) => id,
        None => {
            let id: Uuid = sqlx::query_scalar("INSERT INTO projects (name, created_by) VALUES ($1, $2) RETURNING id").bind(name).bind(user).fetch_one(&mut *tx).await?;
            sqlx::query("INSERT INTO project_members (project_id, user_id) VALUES ($1, $2)").bind(id).bind(user).execute(&mut *tx).await?;
            id
        }
    };
    // 'g-' + hex never matches a real short id (base 36, no dash)
    sqlx::query(
        "WITH tpl AS (SELECT * FROM generations WHERE id = $1),
              ins AS (
                INSERT INTO generations
                  (short_id, client_key, user_id, project_id, provider_account_id, provider, model, mode, prompt, params, state, progress,
                   width, height, duration_ms, resolution, has_audio, provider_cost_usd, created_at, submitted_at, finished_at)
                SELECT 'g-' || to_hex(nextval('gen_short_seq')), 'seed-' || gen_random_uuid()::text, tpl.user_id, $2, tpl.provider_account_id,
                       tpl.provider, tpl.model, tpl.mode, tpl.prompt || ' #' || s.i, tpl.params, 2, tpl.progress,
                       tpl.width, tpl.height, tpl.duration_ms, tpl.resolution, tpl.has_audio, tpl.provider_cost_usd,
                       now() - interval '1 day' * (400.0 * s.i / $3::float8),
                       now() - interval '1 day' * (400.0 * s.i / $3::float8) + interval '5 seconds',
                       now() - interval '1 day' * (400.0 * s.i / $3::float8) + interval '1 minute'
                FROM tpl, generate_series(1, $3::bigint) AS s(i)
                RETURNING id)
         INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes, width, height, duration_ms, thumbhash)
         SELECT ins.id, o.kind, o.ord, o.hash, o.path, o.bytes, o.width, o.height, o.duration_ms, o.thumbhash
         FROM ins CROSS JOIN outputs o WHERE o.generation_id = $1",
    )
    .bind(template)
    .bind(project_id)
    .bind(i64::from(items))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    audit(db, None, "history_seeded", &project_id.to_string(), json!({"items": items, "user": user.to_string()})).await;
    Ok(u64::from(items))
}
