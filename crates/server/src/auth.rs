//! Roles, password hashing, session tokens, the `Auth` extractor and the audit log.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::StatusCode;
use base64::Engine;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use takes_core::wire::{ACTOR_AGENT, ACTOR_HEADER};
use uuid::Uuid;

use crate::error::ApiError;
use crate::AppState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Editor,
    Manager,
    Admin,
}

impl Role {
    pub fn parse(text: &str) -> Option<Role> {
        match text {
            "editor" => Some(Role::Editor),
            "manager" => Some(Role::Manager),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Editor => "editor",
            Role::Manager => "manager",
            Role::Admin => "admin",
        }
    }
}

pub const MIN_PASSWORD_CHARS: usize = 10;
/// Password hashes running at once.
pub const ARGON_PARALLEL: usize = 4;

pub fn unauthorized() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "unauthorized", "Sign in again.")
}

pub fn forbidden() -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "forbidden", "You are not allowed to do that.")
}

pub fn weak_password() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "weak_password", "Choose a password with at least 10 characters.")
}

/// argon2id, m = 19456 KiB, t = 2, p = 1 (the OWASP minimum).
fn argon() -> Argon2<'static> {
    let params = Params::new(19456, 2, 1, None).expect("the argon2 parameters are valid");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the operating system's random numbers");
    bytes
}

static HASHES_MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many argon2 hashes this process has made (a test reads it to see that a refusal came before the hashing).
pub fn hashes_made() -> u64 {
    HASHES_MADE.load(std::sync::atomic::Ordering::Relaxed)
}

fn hash_any(pw: &str) -> Result<String, ApiError> {
    HASHES_MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let salt = SaltString::encode_b64(&random_bytes::<16>()).map_err(|e| {
        tracing::error!("could not make a salt: {e}");
        ApiError::internal()
    })?;
    argon()
        .hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| {
            tracing::error!("could not hash a password: {e}");
            ApiError::internal()
        })
}

/// An argon2id hash with its own salt; fewer than 10 characters is `weak_password`.
pub fn hash_password(pw: &str) -> Result<String, ApiError> {
    if pw.chars().count() < MIN_PASSWORD_CHARS {
        return Err(weak_password());
    }
    hash_any(pw)
}

/// The comparison inside argon2 is constant time. A hash that cannot be read is simply wrong.
pub fn verify_password(hash: &str, pw: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => argon().verify_password(pw.as_bytes(), &parsed).is_ok(),
        Err(_) => false,
    }
}

fn dummy_hash() -> &'static str {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DUMMY.get_or_init(|| hash_any("a password nobody has").expect("a dummy hash"))
}

/// Makes the fixed hash now, so the first unknown email is not slower than the rest.
pub fn warm_dummy() {
    dummy_hash();
}

/// Verifies against a fixed hash so an unknown email costs the same time as a wrong password.
pub fn verify_dummy(pw: &str) {
    let _ = verify_password(dummy_hash(), pw);
}

/// 32 random bytes as base64url (no padding) and their SHA-256. Only the hash is stored.
pub fn new_token() -> (String, [u8; 32]) {
    let bytes = random_bytes::<32>();
    (base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes), Sha256::digest(bytes).into())
}

/// The stored hash of a token a client sent; `None` when it is not 32 bytes of base64url.
pub fn token_hash(token: &str) -> Option<[u8; 32]> {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(token.trim()).ok()?;
    (bytes.len() == 32).then(|| Sha256::digest(&bytes).into())
}

/// One line in the append-only log. A failure to write is logged, never shown to the caller.
pub async fn audit(db: &PgPool, user: Option<Uuid>, action: &str, subject: &str, detail: Value) {
    let result = sqlx::query("INSERT INTO audit_log (user_id, action, subject, detail) VALUES ($1, $2, $3, $4)")
        .bind(user)
        .bind(action)
        .bind(subject)
        .bind(detail)
        .execute(db)
        .await;
    if let Err(e) = result {
        tracing::error!("could not write the audit log ({action}): {e}");
    }
}

/// `audit` for a signed-in caller: the line names the caller and is marked `actor = agent` when an agent token made the
/// call (the token's short id goes in the detail), or when the app sent it for the person's agent (`through_app`).
pub async fn audit_by(db: &PgPool, auth: &Auth, action: &str, subject: &str, detail: Value) {
    let mut detail = detail;
    if let (Some(token), Value::Object(map)) = (&auth.agent, &mut detail) {
        map.insert("agent_token".to_string(), Value::from(token.short_id.clone()));
    }
    if let (true, Value::Object(map)) = (auth.for_agent, &mut detail) {
        map.insert("through_app".to_string(), Value::Bool(true));
    }
    let result = sqlx::query("INSERT INTO audit_log (user_id, actor, action, subject, detail) VALUES ($1, $2, $3, $4, $5)")
        .bind(auth.user_id)
        .bind(auth.actor())
        .bind(action)
        .bind(subject)
        .bind(detail)
        .execute(db)
        .await;
    if let Err(e) = result {
        tracing::error!("could not write the audit log ({action}): {e}");
    }
}

/// An agent token a call was made with (phase 5): its row id and short id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentToken {
    pub id: Uuid,
    pub short_id: String,
}

/// Who is calling: a valid session, or a valid agent token, of an enabled user. Every handler behind a token takes one.
/// An agent token acts with its person's role (read at every call), never more; everything it writes is marked
/// `actor = agent`.
#[derive(Clone, Debug)]
pub struct Auth {
    pub user_id: Uuid,
    pub role: Role,
    /// The session's id; for an agent token, the token's id.
    pub session_id: Uuid,
    /// Set when the call came with an agent token.
    pub agent: Option<AgentToken>,
    /// The call came with the person's own session, and the app says it sends it for the person's AI agent (the
    /// request reached the app through its door; `ACTOR_HEADER`). Making happens in the app, so this is how an
    /// agent's work arrives now: it is the person's own call with the person's own rights, marked `actor = agent`
    /// like a call made with an agent token. Never set for an agent token.
    pub for_agent: bool,
}

impl Auth {
    /// 403 `forbidden` when the caller's role is below `min`.
    pub fn require(&self, min: Role) -> Result<(), ApiError> {
        if self.role >= min {
            Ok(())
        } else {
            Err(forbidden())
        }
    }

    /// `agent` for a call made with an agent token, and for one the app sends for the person's agent (`for_agent`);
    /// else `human` (the `actor` of generations, batches, ledger and audit rows).
    pub fn actor(&self) -> &'static str {
        if self.agent.is_some() || self.for_agent {
            "agent"
        } else {
            "human"
        }
    }

    /// Managers and admins (and their agent tokens) see estimates and spending; editors never do.
    pub fn sees_cost(&self) -> bool {
        self.role >= Role::Manager
    }
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Auth, ApiError> {
        let header = parts.headers.get(axum::http::header::AUTHORIZATION).and_then(|v| v.to_str().ok()).ok_or_else(unauthorized)?;
        let token = header.strip_prefix("Bearer ").ok_or_else(unauthorized)?;
        let hash = token_hash(token).ok_or_else(unauthorized)?;
        let row: Option<(Uuid, Uuid, String, bool)> = sqlx::query_as(
            "SELECT s.id, s.user_id, u.role, s.last_seen_at < now() - interval '1 minute'
               FROM sessions s JOIN users u ON u.id = s.user_id
              WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND NOT u.disabled
                AND s.last_seen_at > now() - make_interval(days => $2)",
        )
        .bind(&hash[..])
        .bind(state.cfg.session_days as i32)
        .fetch_optional(&state.db)
        .await?;
        if let Some((session_id, user_id, role, stale)) = row {
            let role = Role::parse(&role).ok_or_else(unauthorized)?;
            if stale {
                sqlx::query("UPDATE sessions SET last_seen_at = now() WHERE id = $1").bind(session_id).execute(&state.db).await?;
            }
            // the app says it sends this for the person's AI agent (it came in through the app's door)
            let for_agent = parts.headers.get(ACTOR_HEADER).and_then(|v| v.to_str().ok()).is_some_and(|v| v.trim().eq_ignore_ascii_case(ACTOR_AGENT));
            return Ok(Auth { user_id, role, session_id, agent: None, for_agent });
        }
        // not a session: an agent token of an enabled user (same token shape, its own table)
        let row: Option<(Uuid, String, Uuid, String, bool)> = sqlx::query_as(
            "SELECT t.id, t.short_id, t.user_id, u.role, t.last_used_at IS NULL OR t.last_used_at < now() - interval '1 minute'
               FROM agent_tokens t JOIN users u ON u.id = t.user_id
              WHERE t.token_hash = $1 AND t.revoked_at IS NULL AND NOT u.disabled",
        )
        .bind(&hash[..])
        .fetch_optional(&state.db)
        .await?;
        let (token_id, short_id, user_id, role, stale) = row.ok_or_else(unauthorized)?;
        let role = Role::parse(&role).ok_or_else(unauthorized)?;
        if stale {
            sqlx::query("UPDATE agent_tokens SET last_used_at = now() WHERE id = $1").bind(token_id).execute(&state.db).await?;
        }
        Ok(Auth { user_id, role, session_id: token_id, agent: Some(AgentToken { id: token_id, short_id }), for_agent: false })
    }
}
