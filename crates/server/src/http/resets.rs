//! A forgotten password, and a password for a person who has none (they joined with Google). A manager makes a reset
//! link for a person (`POST /v1/admin/people/{id}/reset-link`) and can take it back (`DELETE
//! /v1/admin/reset-links/{id}`); the app asks who a link is for (`GET /v1/reset-links/{token}`, no sign-in) and sets
//! the new password with it (`POST /v1/reset-links/use`, no sign-in: the person is then signed in). A signed-in person
//! sets or changes their own password (`GET` and `PUT /v1/me/password`). The link's own page is in `pages`.
//!
//! The link's secret is kept only as its SHA-256, as an invite's. A link works once, within 24 hours, and a new link
//! for a person ends the one before. Every make, take-back and use is an audit row that names who did it. No password
//! and no link is ever in a log line, an audit row or an error.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use takes_core::wire::{SessionView, UserView};
use uuid::Uuid;

use crate::admin::{hash_blocking, session_for};
use crate::auth::{audit, audit_by, new_token, token_hash, verify_password, weak_password, Auth, Role, MIN_PASSWORD_CHARS};
use crate::error::ApiError;
use crate::http::invites::{public_url, server_name};
use crate::http::sessions::{bucket_of, failure_key, locked, log_subject, refund_ip, reserve_try, Reserved};
use crate::AppState;

/// A reset link works for this long.
pub const RESET_HOURS: i32 = 24;

pub const RESET_GONE: &str = "This reset link does not work any more. Ask a manager for a new one.";

fn reset_invalid() -> ApiError {
    ApiError::new(StatusCode::GONE, "reset_invalid", RESET_GONE)
}

fn reset_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "reset_not_found", RESET_GONE)
}

fn no_person() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no such person.")
}

fn no_reset() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no such reset link.")
}

fn switched_off(name: &str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "switched_off", format!("{name} is switched off and cannot sign in. Switch them on first."))
}

/// A manager makes and takes back reset links of editors only; the owner of anyone.
fn owner_only(auth: &Auth, role: &str, what: &str) -> Result<(), ApiError> {
    if auth.role < Role::Admin && role != Role::Editor.as_str() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "forbidden", format!("Only the owner can {what} a reset link for a manager or for the owner.")));
    }
    Ok(())
}

/// The text a manager sends to the person: what the link is for, where to paste it and how long it works.
pub fn reset_message(name: &str, reset_url: &str) -> String {
    format!(
        "Hello {name}, here is your link to set a new password for Tavio Generator.\nOpen Tavio Generator. On the sign-in screen press \"I have a reset link\" and paste this link: {reset_url}\nThe link works once, within {RESET_HOURS} hours."
    )
}

/// A new reset link: its id, the link `<public_url>/reset/<secret>`, when it stops working (Unix ms) and how many
/// older links of the person it ended. `Debug` leaves the link out: its secret sets a password.
#[derive(Clone)]
pub struct NewReset {
    pub id: Uuid,
    pub link: String,
    pub expires_at: i64,
    pub replaced: u64,
}

impl std::fmt::Debug for NewReset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewReset").field("id", &self.id).field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// Writes a reset link for the person `user`, good for 24 hours and one use, made by `by` (none from the command
/// line). The person's links that could still be used end first (`revoked_at`), in the same transaction, so a person
/// has one open link at most. Only the secret's SHA-256 is stored. No audit row: the caller writes it, naming who asked.
pub async fn make_reset(db: &PgPool, public_url: &str, user: Uuid, by: Option<Uuid>) -> Result<NewReset, ApiError> {
    let (token, hash) = new_token();
    let id = Uuid::new_v4();
    let mut tx = db.begin().await?;
    // one make at a time for a person: two managers at once still leave one open link
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE").bind(user).execute(&mut *tx).await?;
    let replaced = sqlx::query("UPDATE password_resets SET revoked_at = now() WHERE user_id = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now()")
        .bind(user)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    let expires_at: i64 = sqlx::query_scalar(
        "INSERT INTO password_resets (id, token_hash, user_id, created_by, expires_at)
         VALUES ($1, $2, $3, $4, now() + make_interval(hours => $5))
         RETURNING (extract(epoch FROM expires_at) * 1000)::bigint",
    )
    .bind(id)
    .bind(&hash[..])
    .bind(user)
    .bind(by)
    .bind(RESET_HOURS)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(NewReset { id, link: format!("{}/reset/{token}", public_url.trim_end_matches('/')), expires_at, replaced })
}

fn made_detail(user: Uuid, made: &NewReset) -> Value {
    json!({"user": user.to_string(), "reset": made.id.to_string(), "replaced": made.replaced})
}

/// `takes-server user reset-link`: a reset link for the person with `email`, made on the server itself. It is the way
/// back in for an owner who forgot their password: nobody else can make the owner's. Audit `reset_link_created` with
/// no person (the command line). Returns the link.
pub async fn link_by_email(db: &PgPool, public_url: &str, email: &str) -> Result<String, ApiError> {
    let found: Option<(Uuid, String, String, bool)> =
        sqlx::query_as("SELECT id, email, name, disabled FROM users WHERE lower(email) = lower($1)").bind(email.trim()).fetch_optional(db).await?;
    let (id, email, name, disabled) = found.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no account with that email."))?;
    if disabled {
        return Err(switched_off(&name));
    }
    let made = make_reset(db, public_url, id, None).await?;
    audit(db, None, "reset_link_created", &email, made_detail(id, &made)).await;
    Ok(made.link)
}

/// `POST /v1/admin/people/{id}/reset-link` -> 201 `{id, reset_url, expires_at, message, person: {id, name, email}}`.
/// Managers and the owner: a manager for editors only (403), the owner for anyone, nobody for themselves (409
/// `not_yourself`: a signed-in person changes their own password in Settings). 409 `switched_off` for a person who is
/// switched off. The person's older open link ends. Audit `reset_link_created`.
pub async fn create(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<(StatusCode, Json<Value>), ApiError> {
    auth.require(Role::Manager)?;
    let id: Uuid = id.parse().map_err(|_| no_person())?;
    let found: Option<(String, String, String, bool)> =
        sqlx::query_as("SELECT email, name, role, disabled FROM users WHERE id = $1").bind(id).fetch_optional(&st.db).await?;
    let (email, name, role, disabled) = found.ok_or_else(no_person)?;
    if id == auth.user_id {
        return Err(ApiError::new(StatusCode::CONFLICT, "not_yourself", "You change your own password in Settings, under Your account."));
    }
    owner_only(&auth, &role, "make")?;
    if disabled {
        return Err(switched_off(&name));
    }
    let made = make_reset(&st.db, &public_url(&st), id, Some(auth.user_id)).await?;
    audit_by(&st.db, &auth, "reset_link_created", &email, made_detail(id, &made)).await;
    let message = reset_message(&name, &made.link);
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": made.id.to_string(), "reset_url": made.link, "expires_at": made.expires_at, "message": message,
            "person": {"id": id.to_string(), "name": name, "email": email},
        })),
    ))
}

/// `DELETE /v1/admin/reset-links/{id}` -> 204: the link stops working (the row stays, marked `revoked_at`). A manager
/// takes back an editor's link only; the owner anyone's. 404 for a link that does not exist; one already used, run out
/// or taken back answers 204 and changes nothing. Audit `reset_link_revoked`.
pub async fn revoke(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    auth.require(Role::Manager)?;
    let id: Uuid = id.parse().map_err(|_| no_reset())?;
    let found: Option<(Uuid, String, String)> =
        sqlx::query_as("SELECT u.id, u.email, u.role FROM password_resets r JOIN users u ON u.id = r.user_id WHERE r.id = $1").bind(id).fetch_optional(&st.db).await?;
    let (user, email, role) = found.ok_or_else(no_reset)?;
    owner_only(&auth, &role, "take back")?;
    let taken_back = sqlx::query("UPDATE password_resets SET revoked_at = now() WHERE id = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now()")
        .bind(id)
        .execute(&st.db)
        .await?
        .rows_affected();
    if taken_back > 0 {
        audit_by(&st.db, &auth, "reset_link_revoked", &email, json!({"user": user.to_string(), "reset": id.to_string()})).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Who a reset link that can still be used is for: (their id, name, email). `None` for anything else: a link that was
/// used, taken back or ended by a newer one, one that ran out, an unknown or malformed secret, and a person who is
/// switched off.
pub async fn open_reset(db: &PgPool, hash: Option<[u8; 32]>) -> Result<Option<(Uuid, String, String)>, ApiError> {
    let Some(hash) = hash else { return Ok(None) };
    Ok(sqlx::query_as(
        "SELECT u.id, u.name, u.email FROM password_resets r JOIN users u ON u.id = r.user_id
          WHERE r.token_hash = $1 AND r.used_at IS NULL AND r.revoked_at IS NULL AND r.expires_at > now() AND NOT u.disabled",
    )
    .bind(&hash[..])
    .fetch_optional(db)
    .await?)
}

/// `GET /v1/reset-links/{token}` (no sign-in) -> `{name, email, server_name}` for a reset link that can still be used;
/// 404 `reset_not_found` for anything else. It tells nothing more about the team.
pub async fn lookup(State(st): State<AppState>, Path(token): Path<String>) -> Result<Response, ApiError> {
    let (_, name, email) = open_reset(&st.db, token_hash(&token)).await?.ok_or_else(reset_not_found)?;
    let body = json!({"name": name, "email": email, "server_name": server_name(&public_url(&st))});
    Ok(([(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], Json(body)).into_response())
}

#[derive(Deserialize)]
pub struct UseBody {
    pub token: String,
    pub password: String,
    #[serde(default)]
    pub device: String,
}

/// `POST /v1/reset-links/use` `{token, password, device}` (no sign-in) -> `{token, user}`, as `POST /v1/sessions`: the
/// link is used up, the person's password is the new one, and the person is signed in on this computer. Every sign-in
/// the person had before ends: their sessions on other computers and their agent tokens (a reset is how a person gets
/// back in when the old password is lost or known to someone else; whoever had it could have made a token with it).
/// 410 `reset_invalid` for a link that does not work; 422 `weak_password` under 10 characters (the link stays good).
/// Tries are counted on the network address like wrong passwords (429 `locked`): only a link that does not work
/// counts. Audit `reset_link_used`, naming the person.
pub async fn use_link(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<UseBody>,
) -> Result<Json<SessionView>, ApiError> {
    let net = bucket_of(&st, peer, &headers);
    let reserved = reserve_try(&st.db, &net, st.cfg.ip_max_failures, None).await?;
    if matches!(reserved, Reserved::Refused) {
        return Err(locked());
    }
    if body.password.chars().count() < MIN_PASSWORD_CHARS {
        refund_ip(&st.db, &net).await;
        return Err(weak_password());
    }
    let wrong = || if matches!(reserved, Reserved::LastTry) { locked() } else { reset_invalid() };
    // only a look: the use-up below is what makes it single-use. A caller without a usable link never gets the
    // hashing work.
    let hash = match token_hash(&body.token) {
        Some(hash) if open_reset(&st.db, Some(hash)).await?.is_some() => hash,
        _ => {
            audit(&st.db, None, "reset_link_failed", &log_subject(&net), json!({})).await;
            return Err(wrong());
        }
    };
    let _permit = st.argon.acquire().await.map_err(|_| ApiError::internal())?;
    let password_hash = hash_blocking(&body.password).await?;
    let mut tx = st.db.begin().await?;
    let used: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE password_resets SET used_at = now() WHERE token_hash = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now()
         RETURNING id, user_id",
    )
    .bind(&hash[..])
    .fetch_optional(&mut *tx)
    .await?;
    // used, taken back or ended by a newer link in the moment since the look
    let Some((reset, user)) = used else { return Err(wrong()) };
    let person: Option<(String, String, String, bool)> =
        sqlx::query_as("SELECT email, name, role, password_hash IS NOT NULL FROM users WHERE id = $1 AND NOT disabled FOR UPDATE").bind(user).fetch_optional(&mut *tx).await?;
    // switched off in that moment: nothing is written, the link is not used up
    let Some((email, name, role, had_password)) = person else { return Err(wrong()) };
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1").bind(user).bind(&password_hash).execute(&mut *tx).await?;
    let sessions = sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL").bind(user).execute(&mut *tx).await?.rows_affected();
    // an agent token is a sign-in too (as when a person is switched off)
    let tokens = sqlx::query("UPDATE agent_tokens SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL").bind(user).execute(&mut *tx).await?.rows_affected();
    tx.commit().await?;
    // wrong passwords tried before the reset no longer lock the person out
    sqlx::query("DELETE FROM login_failures WHERE email = $1").bind(failure_key(&email)).execute(&st.db).await?;
    refund_ip(&st.db, &net).await;
    let token = session_for(&st.db, user, &body.device).await?;
    let detail = json!({
        "reset": reset.to_string(), "had_password": had_password, "sessions_ended": sessions, "agent_tokens_ended": tokens,
        "device": body.device.chars().take(200).collect::<String>(),
    });
    audit(&st.db, Some(user), "reset_link_used", &email, detail).await;
    Ok(Json(SessionView { token, user: UserView { id: user.to_string(), email, name, role } }))
}

/// `GET /v1/me/password` -> `{has_password}`: whether the signed-in person has a password (one who joined with Google
/// has none until they set one).
pub async fn my_password(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    let has: bool = sqlx::query_scalar("SELECT password_hash IS NOT NULL FROM users WHERE id = $1").bind(auth.user_id).fetch_one(&st.db).await?;
    Ok(Json(json!({"has_password": has})))
}

#[derive(Deserialize)]
pub struct MyPasswordBody {
    #[serde(default)]
    pub current: Option<String>,
    pub password: String,
}

/// `PUT /v1/me/password` `{current?, password}` -> `{has_password: true, sessions_ended}`: the signed-in person sets
/// their first password, or changes the one they have. A person who has a password must give it as `current` (403
/// `wrong_password`; a wrong one counts like a wrong password at sign-in, 429 `locked`); one who has none (they signed
/// in with Google) gives none. 422 `weak_password` under 10 characters. A change ends the person's sessions on other
/// computers, not this one, and no agent token; a first password ends nothing. Only the person does this, in the app:
/// a call made with an agent token is refused (403 `not_for_agents`). Audit `password_changed` or `password_set`.
pub async fn set_my_password(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    auth: Auth,
    Json(body): Json<MyPasswordBody>,
) -> Result<Json<Value>, ApiError> {
    if auth.agent.is_some() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "not_for_agents", "A password is set by the person, in the app's Settings."));
    }
    if body.password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(weak_password());
    }
    let (email, stored): (String, Option<String>) = sqlx::query_as("SELECT email, password_hash FROM users WHERE id = $1").bind(auth.user_id).fetch_one(&st.db).await?;
    let had_password = stored.is_some();
    if let Some(stored) = stored {
        let (key, net) = (failure_key(&email), bucket_of(&st, peer, &headers));
        let reserved = reserve_try(&st.db, &net, st.cfg.ip_max_failures, Some(&key)).await?;
        if matches!(reserved, Reserved::Refused) {
            return Err(locked());
        }
        let current = body.current.clone().unwrap_or_default();
        let permit = st.argon.clone().acquire_owned().await.map_err(|_| ApiError::internal())?;
        let right = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            verify_password(&stored, &current)
        })
        .await
        .map_err(|_| ApiError::internal())?;
        if !right {
            audit_by(&st.db, &auth, "password_change_failed", &email, json!({"network": log_subject(&net)})).await;
            return Err(if matches!(reserved, Reserved::LastTry) {
                locked()
            } else {
                ApiError::new(StatusCode::FORBIDDEN, "wrong_password", "The current password is not right.")
            });
        }
        sqlx::query("DELETE FROM login_failures WHERE email = $1").bind(&key).execute(&st.db).await?;
        refund_ip(&st.db, &net).await;
    }
    let _permit = st.argon.acquire().await.map_err(|_| ApiError::internal())?;
    let password_hash = hash_blocking(&body.password).await?;
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1").bind(auth.user_id).bind(&password_hash).execute(&st.db).await?;
    let ended = if had_password {
        sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL")
            .bind(auth.user_id)
            .bind(auth.session_id)
            .execute(&st.db)
            .await?
            .rows_affected()
    } else {
        0
    };
    audit_by(&st.db, &auth, if had_password { "password_changed" } else { "password_set" }, &email, json!({"sessions_ended": ended})).await;
    Ok(Json(json!({"has_password": true, "sessions_ended": ended})))
}
