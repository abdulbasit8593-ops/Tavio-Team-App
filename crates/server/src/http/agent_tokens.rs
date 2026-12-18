//! Agent tokens (phase 5): a person makes one for the command line that Claude Code drives. It acts with that person's
//! role, read at every call (never more), and everything it writes is marked `actor = agent`. The token is shown once,
//! when it is made; only its SHA-256 is kept. Only a signed-in person (not another agent token) can make one, so
//! revoking a token always ends what it can do.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{audit_by, new_token, Auth, Role};
use crate::error::ApiError;
use crate::AppState;

/// Tokens a person may have that are not revoked.
pub const MAX_LIVE: i64 = 20;
const NAME_MAX: usize = 60;

#[derive(Debug, Default, Deserialize)]
pub struct NewTokenBody {
    #[serde(default)]
    pub name: String,
}

/// `POST /v1/agent-tokens` `{name}` -> `{id, short, name, token, created_at}`; the token is in this answer only.
pub async fn create(State(st): State<AppState>, auth: Auth, Json(body): Json<NewTokenBody>) -> Result<(StatusCode, Json<Value>), ApiError> {
    if auth.agent.is_some() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "agent_cannot_make_tokens",
            "An agent token cannot make tokens. Sign in as yourself (takes login) and run it again.",
        ));
    }
    let name: String = body.name.trim().chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
    let name = if name.is_empty() { "agent".to_string() } else { name };
    let live: i64 =
        sqlx::query_scalar("SELECT count(*) FROM agent_tokens WHERE user_id = $1 AND revoked_at IS NULL").bind(auth.user_id).fetch_one(&st.db).await?;
    if live >= MAX_LIVE {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "too_many_tokens",
            format!("You have {MAX_LIVE} agent tokens. Revoke one first (takes agent-token ls, then takes agent-token revoke <id>)."),
        ));
    }
    let (token, hash) = new_token();
    let (id, short_id, created_at): (Uuid, String, i64) = sqlx::query_as(
        "INSERT INTO agent_tokens (user_id, token_hash, name) VALUES ($1, $2, $3)
         RETURNING id, short_id, (extract(epoch FROM created_at) * 1000)::bigint",
    )
    .bind(auth.user_id)
    .bind(&hash[..])
    .bind(&name)
    .fetch_one(&st.db)
    .await?;
    audit_by(&st.db, &auth, "agent_token_created", &short_id, json!({"name": name})).await;
    Ok((StatusCode::CREATED, Json(json!({"id": id.to_string(), "short": short_id, "name": name, "token": token, "created_at": created_at}))))
}

/// `GET /v1/agent-tokens`: the caller's tokens, newest first, never the token itself -> `{total, tokens}`.
pub async fn list(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    let rows: Vec<(Uuid, String, String, i64, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT id, short_id, name, (extract(epoch FROM created_at) * 1000)::bigint,
                (extract(epoch FROM last_used_at) * 1000)::bigint, (extract(epoch FROM revoked_at) * 1000)::bigint
           FROM agent_tokens WHERE user_id = $1 ORDER BY created_at DESC",
    )
    .bind(auth.user_id)
    .fetch_all(&st.db)
    .await?;
    let current = auth.agent.as_ref().map(|t| t.id);
    let tokens: Vec<Value> = rows
        .into_iter()
        .map(|(id, short, name, created, used, revoked)| {
            json!({"id": id.to_string(), "short": short, "name": name, "created_at": created, "last_used_at": used,
                   "revoked_at": revoked, "current": Some(id) == current})
        })
        .collect();
    Ok(Json(json!({"total": tokens.len(), "tokens": tokens})))
}

/// `DELETE /v1/agent-tokens/{id}` (id or short id): revokes one of the caller's tokens (an admin may revoke anyone's).
/// Revoking a revoked token is fine.
pub async fn revoke(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    let text = id.trim();
    let by_id = text.parse::<Uuid>().ok();
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, short_id FROM agent_tokens
          WHERE (($1::uuid IS NOT NULL AND id = $1) OR ($1::uuid IS NULL AND short_id = lower($2))) AND (user_id = $3 OR $4)",
    )
    .bind(by_id)
    .bind(text)
    .bind(auth.user_id)
    .bind(auth.role >= Role::Admin)
    .fetch_optional(&st.db)
    .await?;
    let (token_id, short_id) = row.ok_or_else(ApiError::not_found)?;
    let changed = sqlx::query("UPDATE agent_tokens SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL").bind(token_id).execute(&st.db).await?.rows_affected();
    if changed > 0 {
        audit_by(&st.db, &auth, "agent_token_revoked", &short_id, json!({})).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
