//! Invites by name: a manager invites a person under the name Slack shows for them (`POST /v1/admin/invites`) and can
//! take an invite back (`DELETE /v1/admin/invites/{id}`); the app asks who a link is for (`GET /v1/invites/{token}`,
//! no sign-in). The link's own page and the installer download are in `pages`.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::admin::{self, bad_name, clean_name, create_named_invite, invite_detail};
use crate::auth::{audit_by, forbidden, token_hash, Auth, Role};
use crate::error::ApiError;
use crate::http::object_body;
use crate::AppState;

pub const INVITE_GONE: &str = "This invite link does not work any more. Ask your manager for a new one.";

fn invite_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "invite_not_found", INVITE_GONE)
}

fn no_invite() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not_found", "There is no such invite.")
}

fn bad_role() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_role", "The role must be editor or manager.")
}

/// The server's public address without a trailing slash.
pub fn public_url(st: &AppState) -> String {
    st.cfg.public_url.trim_end_matches('/').to_string()
}

/// The host (and port) of the public address: what the app may show as the server's name.
pub fn server_name(public_url: &str) -> String {
    match url::Url::parse(public_url) {
        Ok(u) => match (u.host_str(), u.port()) {
            (Some(host), Some(port)) => format!("{host}:{port}"),
            (Some(host), None) => host.to_string(),
            _ => public_url.to_string(),
        },
        Err(_) => public_url.to_string(),
    }
}

/// The text a manager pastes into Slack: hello, the download link, what to do with the invite link, the invite link.
pub fn slack_message(name: &str, download_url: &str, invite_url: &str) -> String {
    format!(
        "Hello {name}, you are invited to Tavio Generator.\nDownload and install it: {download_url}\nThen open Tavio Generator and paste this link: {invite_url}\nThe link works for {} days.",
        admin::INVITE_DAYS
    )
}

/// `POST /v1/admin/invites` `{name, email, role}` -> 201 `{id, invite_url, download_url, expires_at, message}`. The name
/// (1 to 80 characters, as Slack shows it) is kept with the invite and becomes the account's name. Role `editor`
/// (the default) or `manager`; `admin` only by an admin. 409 `email_taken` for an address that has an account.
pub async fn create(State(st): State<AppState>, auth: Auth, body: Bytes) -> Result<(StatusCode, Json<Value>), ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let name = match fields.get("name") {
        Some(Value::String(s)) => clean_name(s)?,
        _ => return Err(bad_name()),
    };
    let email = fields.get("email").and_then(Value::as_str).unwrap_or("");
    let role = match fields.get("role") {
        None | Some(Value::Null) => Role::Editor,
        Some(Value::String(s)) => Role::parse(s.trim()).ok_or_else(bad_role)?,
        Some(_) => return Err(bad_role()),
    };
    if role == Role::Admin && auth.role < Role::Admin {
        return Err(forbidden());
    }
    let made = create_named_invite(&st.db, &st.cfg, email, role, Some(&name), Some(auth.user_id)).await?;
    audit_by(&st.db, &auth, "invite_created", &made.email, invite_detail(&made, role, Some(&name))).await;
    let download_url = format!("{}/download", public_url(&st));
    let message = slack_message(&name, &download_url, &made.link);
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": made.id.to_string(), "invite_url": made.link, "download_url": download_url, "expires_at": made.expires_at, "message": message})),
    ))
}

/// `DELETE /v1/admin/invites/{id}` -> 204: the invite's link stops working (the row stays, marked `revoked_at`). An
/// admin's invite is taken back by an admin only. 404 for an invite that does not exist; one already used, run out or
/// taken back answers 204 and changes nothing. Audit `invite_revoked`.
pub async fn revoke(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    auth.require(Role::Manager)?;
    let id: Uuid = id.parse().map_err(|_| no_invite())?;
    let found: Option<(String, String)> = sqlx::query_as("SELECT email, role FROM invites WHERE id = $1").bind(id).fetch_optional(&st.db).await?;
    let (email, role) = found.ok_or_else(no_invite)?;
    if role == Role::Admin.as_str() && auth.role < Role::Admin {
        return Err(forbidden());
    }
    let taken_back =
        sqlx::query("UPDATE invites SET revoked_at = now() WHERE id = $1 AND used_at IS NULL AND revoked_at IS NULL").bind(id).execute(&st.db).await?.rows_affected();
    if taken_back > 0 {
        audit_by(&st.db, &auth, "invite_revoked", &email, json!({"invite": id.to_string()})).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/invites/{token}` (no sign-in) -> `{name, email, role, server_name}` for an invite that can still be used;
/// 404 `invite_not_found` for anything else. It tells nothing more about the team.
pub async fn lookup(State(st): State<AppState>, Path(token): Path<String>) -> Result<Response, ApiError> {
    let invite = admin::open_invite(&st.db, token_hash(&token)).await?.ok_or_else(invite_not_found)?;
    let body = json!({"name": invite.name, "email": invite.email, "role": invite.role, "server_name": server_name(&public_url(&st))});
    Ok(([(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], Json(body)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_name_is_the_public_host() {
        assert_eq!(server_name("https://takes.example.com"), "takes.example.com");
        assert_eq!(server_name("http://127.0.0.1:8787"), "127.0.0.1:8787");
        assert_eq!(server_name("https://takes.example.com/team"), "takes.example.com");
        assert_eq!(server_name("not a url"), "not a url");
    }

    #[test]
    fn the_slack_message_reads_in_order() {
        let m = slack_message("Sara Khan", "https://x.co/download", "https://x.co/invite/abc");
        let lines: Vec<&str> = m.lines().collect();
        assert_eq!(lines[0], "Hello Sara Khan, you are invited to Tavio Generator.");
        assert!(lines[1].ends_with("https://x.co/download") && lines[2].contains("open Tavio Generator and paste this link: https://x.co/invite/abc"), "{m}");
    }
}
