//! Sign-in, joining by invite, sign-out and "who am I".

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use takes_core::wire::{AcceptInviteBody, SessionView, SignInBody, UserView};
use uuid::Uuid;

use crate::admin::{accept_invite, session_for};
use crate::auth::{audit, audit_by, token_hash, verify_dummy, verify_password, Auth};
use crate::error::ApiError;
use crate::netaddr::{bucket_key, client_ip};
use crate::AppState;

/// Wrong tries in a row (per email address) that lock it.
pub const MAX_FAILURES: i32 = 10;

fn bad_credentials() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "bad_credentials", "The email or the password is not right.")
}

pub(crate) fn locked() -> ApiError {
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, "locked", "Too many tries. Wait 15 minutes and try again.")
}

/// The address a failure is counted under: trimmed, lower case, cut at the longest valid address.
pub(crate) fn failure_key(email: &str) -> String {
    email.trim().to_lowercase().chars().take(254).collect()
}

type Account = (Uuid, String, String, String, Option<String>, bool);

/// Counts this try before any password work, so a burst of parallel guesses is counted one by one: the advisory
/// locks serialise the burst. One transaction, always in the same order (network address, then email), so two
/// bursts cannot deadlock. A lock already held on the network address refuses the try outright (nothing more is
/// counted); a lock held on the email refuses it too, but the address's count still rises, so one address hammering
/// a locked email runs into its own limit. Both locks answer alike, and the address count includes real and unknown
/// emails equally, so the pair never says which emails exist.
pub(crate) async fn reserve_try(db: &sqlx::PgPool, ip: &str, ip_max: i32, email: Option<&str>) -> Result<Reserved, ApiError> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))").bind(format!("ip:{ip}")).execute(&mut *tx).await?;
    let held: Option<bool> = sqlx::query_scalar("SELECT locked_until > now() FROM login_ip_failures WHERE ip = $1::inet")
        .bind(ip)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
    if held == Some(true) {
        tx.commit().await?;
        return Ok(Reserved::Refused);
    }
    // addresses idle for a day are forgotten, so the tables cannot grow for ever
    sqlx::query("DELETE FROM login_ip_failures WHERE last_failed_at < now() - interval '1 day'").execute(&mut *tx).await?;
    let mut locks: bool = sqlx::query_scalar(
        "INSERT INTO login_ip_failures (ip, failures) VALUES ($1::inet, 1)
         ON CONFLICT (ip) DO UPDATE SET
           failures = CASE WHEN login_ip_failures.locked_until <= now() THEN 1 ELSE login_ip_failures.failures + 1 END,
           locked_until = CASE WHEN login_ip_failures.locked_until <= now() THEN NULL
                               WHEN login_ip_failures.failures + 1 >= $2 THEN now() + interval '15 minutes'
                               ELSE login_ip_failures.locked_until END,
           last_failed_at = now()
         RETURNING coalesce(locked_until > now(), false)",
    )
    .bind(ip)
    .bind(ip_max)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(key) = email {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))").bind(key).execute(&mut *tx).await?;
        let held: Option<bool> = sqlx::query_scalar("SELECT locked_until > now() FROM login_failures WHERE email = $1")
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
        if held == Some(true) {
            tx.commit().await?;
            return Ok(Reserved::Refused);
        }
        sqlx::query("DELETE FROM login_failures WHERE last_failed_at < now() - interval '1 day'").execute(&mut *tx).await?;
        let email_locks: bool = sqlx::query_scalar(
            "INSERT INTO login_failures (email, failures) VALUES ($1, 1)
             ON CONFLICT (email) DO UPDATE SET
               failures = CASE WHEN login_failures.locked_until <= now() THEN 1 ELSE login_failures.failures + 1 END,
               locked_until = CASE WHEN login_failures.locked_until <= now() THEN NULL
                                   WHEN login_failures.failures + 1 >= $2 THEN now() + interval '15 minutes'
                                   ELSE login_failures.locked_until END,
               last_failed_at = now()
             RETURNING coalesce(locked_until > now(), false)",
        )
        .bind(key)
        .bind(MAX_FAILURES)
        .fetch_one(&mut *tx)
        .await?;
        locks |= email_locks;
    }
    tx.commit().await?;
    Ok(if locks { Reserved::LastTry } else { Reserved::Open })
}

pub(crate) enum Reserved {
    /// The network address or the email is locked: no password work.
    Refused,
    /// The try counts and nothing is locked yet.
    Open,
    /// This try is the one that locks: it is still checked, but a wrong password answers `locked`.
    LastTry,
}

/// A right try gives back its own count on the network address (a success never clears the wrong tries before it),
/// unless that very try is what locked it.
pub(crate) async fn refund_ip(db: &sqlx::PgPool, ip: &str) {
    let _ = sqlx::query(
        "UPDATE login_ip_failures SET failures = greatest(failures - 1, 0)
         WHERE ip = $1::inet AND (locked_until IS NULL OR locked_until <= now())",
    )
    .bind(ip)
    .execute(db)
    .await;
}

/// The network bucket this request counts under (see `netaddr`): the forwarded address only from a trusted proxy.
pub(crate) fn bucket_of(st: &AppState, peer: SocketAddr, headers: &HeaderMap) -> String {
    let forwarded = headers.get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",");
    let ip = client_ip(peer.ip(), Some(forwarded.as_str()).filter(|f| !f.is_empty()), &st.cfg.trusted_proxies);
    bucket_key(ip)
}

/// A short stand-in for an email or a network bucket in the log: the typed text itself may be a password.
pub(crate) fn log_subject(key: &str) -> String {
    Sha256::digest(key.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub async fn sign_in(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SignInBody>,
) -> Result<Json<SessionView>, ApiError> {
    let key = failure_key(&body.email);
    let net = bucket_of(&st, peer, &headers);
    // Every try is counted first, for real and unknown emails alike; a success clears the email's count.
    let reserved = reserve_try(&st.db, &net, st.cfg.ip_max_failures, Some(&key)).await?;
    if matches!(reserved, Reserved::Refused) {
        return Err(locked());
    }
    if matches!(reserved, Reserved::LastTry) {
        tracing::warn!(network = %log_subject(&net), "a sign-in lock was set on a network address or an email");
    }
    let user: Option<Account> = sqlx::query_as("SELECT id, email, name, role, password_hash, disabled FROM users WHERE lower(email) = $1")
        .bind(&key)
        .fetch_optional(&st.db)
        .await?;
    // An unknown address, a disabled user and a wrong password all take the same work and answer the same.
    let password = body.password;
    let permit = st.argon.clone().acquire_owned().await.map_err(|_| ApiError::internal())?;
    let (known, verified) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        match user {
            Some((id, email, name, role, Some(hash), false)) => {
                let ok = verify_password(&hash, &password);
                (Some((id, email, name, role)), ok)
            }
            other => {
                verify_dummy(&password);
                (other.map(|(id, email, name, role, _, _)| (id, email, name, role)), false)
            }
        }
    })
    .await
    .map_err(|_| ApiError::internal())?;
    let (id, email, name, role) = match (known, verified) {
        (Some(account), true) => account,
        (known, _) => {
            audit(
                &st.db,
                known.as_ref().map(|k| k.0),
                "sign_in_failed",
                &log_subject(&key),
                json!({"account": known.is_some(), "network": log_subject(&net)}),
            )
            .await;
            return Err(if matches!(reserved, Reserved::LastTry) { locked() } else { bad_credentials() });
        }
    };
    sqlx::query("DELETE FROM login_failures WHERE email = $1").bind(&key).execute(&st.db).await?;
    refund_ip(&st.db, &net).await;
    let token = session_for(&st.db, id, &body.device).await?;
    audit(&st.db, Some(id), "sign_in", &email, json!({"device": body.device.chars().take(200).collect::<String>()})).await;
    Ok(Json(SessionView { token, user: UserView { id: id.to_string(), email, name, role } }))
}

/// `AcceptInviteBody`, with `name` optional: an invite a manager wrote with the person's name needs none (the account
/// gets the invite's), so a newer app may leave it out; an older one still sends it.
#[derive(Deserialize)]
pub struct AcceptBody {
    pub token: String,
    #[serde(default)]
    pub name: String,
    pub password: String,
    pub device: String,
}

// keeps the two in step: a field added to the shared body stops this from building until it is added here too
impl From<AcceptInviteBody> for AcceptBody {
    fn from(b: AcceptInviteBody) -> AcceptBody {
        AcceptBody { token: b.token, name: b.name, password: b.password, device: b.device }
    }
}

pub async fn accept(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<AcceptBody>,
) -> Result<Json<SessionView>, ApiError> {
    // guessing invite links is a wrong try on the network address, like guessing passwords
    let net = bucket_of(&st, peer, &headers);
    let reserved = reserve_try(&st.db, &net, st.cfg.ip_max_failures, None).await?;
    if matches!(reserved, Reserved::Refused) {
        return Err(locked());
    }
    let _permit = st.argon.acquire().await.map_err(|_| ApiError::internal())?;
    let (id, email, name, role) = match accept_invite(&st.db, token_hash(&body.token), &body.name, &body.password).await {
        Ok(done) => done,
        Err(e) => {
            // only an invite that does not work is a wrong try; a too-short password or an empty name is not
            if e.code != "invite_invalid" {
                refund_ip(&st.db, &net).await;
            }
            return Err(if e.code == "invite_invalid" && matches!(reserved, Reserved::LastTry) { locked() } else { e });
        }
    };
    refund_ip(&st.db, &net).await;
    let token = session_for(&st.db, id, &body.device).await?;
    audit(&st.db, Some(id), "invite_accepted", &email, json!({"role": role.as_str()})).await;
    Ok(Json(SessionView { token, user: UserView { id: id.to_string(), email, name, role: role.as_str().to_string() } }))
}

pub async fn sign_out(State(st): State<AppState>, auth: Auth) -> Result<StatusCode, ApiError> {
    match &auth.agent {
        // an agent token signing out ends itself
        Some(token) => {
            sqlx::query("UPDATE agent_tokens SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL").bind(token.id).execute(&st.db).await?;
            audit_by(&st.db, &auth, "agent_token_revoked", &token.short_id, json!({})).await;
        }
        None => {
            sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1").bind(auth.session_id).execute(&st.db).await?;
            audit(&st.db, Some(auth.user_id), "sign_out", "", json!({})).await;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn me(State(st): State<AppState>, auth: Auth) -> Result<Json<UserView>, ApiError> {
    let (email, name, role): (String, String, String) =
        sqlx::query_as("SELECT email, name, role FROM users WHERE id = $1").bind(auth.user_id).fetch_one(&st.db).await?;
    Ok(Json(UserView { id: auth.user_id.to_string(), email, name, role }))
}
