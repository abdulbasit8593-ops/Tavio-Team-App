//! The routes of the company's Google Drive (`drive/company.rs` does the work; docs/v2/LAPTOP.md, "As built: one
//! company Google Drive"). One Google account for the whole team: the owner connects it once in the app, its sign-in
//! is kept sealed on this server, and the laptops send their full files straight to Google with a one-time upload
//! link this server asks Google for. Team members never sign in to Google for Drive and are never told whose account
//! it is.
//!
//! - `GET /v1/drive/status`: everyone who is signed in.
//! - `GET /v1/drive/client`, `PUT /v1/manage/drive`, `DELETE /v1/manage/drive`: the owner only.
//! - `POST /v1/drive/uploads`, `PUT /v1/generations/{id}/drive`: a take's maker, from the laptop that has its file.
//! - `PUT /v1/projects/{id}/drive`: managers and the owner ("Anyone with the link can view").
//!
//! All of them are for the app (an agent's token gets 403 `app_only`). Nothing is ever deleted.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde_json::Value;
use takes_core::wire::{DriveClient, DriveConnectBody, DriveFileBody, DriveFolderBody, DriveStatusView, DriveUpload, DriveUploadBody, DEVICE_HEADER};
use uuid::Uuid;

use crate::auth::{Auth, Role};
use crate::drive::company;
use crate::error::ApiError;
use crate::AppState;

fn app_only(auth: &Auth) -> Result<(), ApiError> {
    if auth.agent.is_some() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "app_only", "Google Drive is used from the app on a laptop, not with an agent's sign-in."));
    }
    Ok(())
}

fn owner_only(auth: &Auth) -> Result<(), ApiError> {
    app_only(auth)?;
    if auth.role >= Role::Admin {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "owner_only", "Only the owner can connect or disconnect the team's Google Drive."))
    }
}

/// `GET /v1/drive/status` -> `{set_up, connected, needs_connect}`; for the owner also `email` (the company's Google
/// address), `since` and `by`. Never a token.
pub async fn status(State(st): State<AppState>, auth: Auth) -> Result<Json<DriveStatusView>, ApiError> {
    app_only(&auth)?;
    Ok(Json(company::status(&st, auth.role >= Role::Admin).await?))
}

/// `GET /v1/drive/client` -> `{client_id, client_secret, auth_url, token_url, api_url}`, for the owner's app core
/// only: the Google client it signs the company's Google account in with (the team's one Google client,
/// `TAKES_GOOGLE_SIGNIN_CLIENT_ID` and `_SECRET`), and where Google is. 404 `drive_off` when none is set. The secret
/// is in no log line.
pub async fn client(State(st): State<AppState>, auth: Auth) -> Result<Json<DriveClient>, ApiError> {
    owner_only(&auth)?;
    match (&st.cfg.google_signin_client_id, &st.cfg.google_signin_client_secret) {
        (Some(id), Some(secret)) => Ok(Json(DriveClient {
            client_id: id.clone(),
            client_secret: secret.clone(),
            auth_url: st.cfg.google_signin_auth_url.clone(),
            token_url: st.cfg.google_signin_token_url.clone(),
            api_url: st.cfg.google_api_url.clone(),
        })),
        _ => Err(company::off()),
    }
}

/// `PUT /v1/manage/drive` `{refresh_token}` -> the status as the owner gets it. The owner's app hands over the
/// sign-in it got from Google and forgets it. The body is read after the owner check, and is never logged.
pub async fn connect(State(st): State<AppState>, auth: Auth, body: axum::body::Bytes) -> Result<Json<DriveStatusView>, ApiError> {
    owner_only(&auth)?;
    let body: DriveConnectBody =
        serde_json::from_slice(&body).map_err(|_| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", "That is not a Google sign-in."))?;
    Ok(Json(company::connect(&st, &auth, &body.refresh_token).await?))
}

/// `DELETE /v1/manage/drive` -> the status. Forgets the stored sign-in (Google is told too, best effort). The files
/// stay in the Drive.
pub async fn disconnect(State(st): State<AppState>, auth: Auth) -> Result<Json<DriveStatusView>, ApiError> {
    owner_only(&auth)?;
    Ok(Json(company::disconnect(&st, &auth).await?))
}

/// `POST /v1/drive/uploads` `{generation, name, bytes, mime}` -> `{upload_url, expires_at}`: see
/// `company::open_upload`. The request names its laptop (`X-Takes-Device`): only the laptop that has the take's full
/// file can send it.
pub async fn uploads(State(st): State<AppState>, auth: Auth, headers: HeaderMap, Json(body): Json<DriveUploadBody>) -> Result<Json<DriveUpload>, ApiError> {
    app_only(&auth)?;
    let device = headers.get(DEVICE_HEADER).and_then(|v| v.to_str().ok()).map(str::trim).unwrap_or("");
    if device.is_empty() {
        return Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "no_device", "Send to Drive works in the app on the laptop that has the file."));
    }
    Ok(Json(company::open_upload(&st, &auth, device, &body).await?))
}

/// `PUT /v1/generations/{id}/drive` `{file_id}` -> `{ok, link, open}`: see `company::confirm`.
pub async fn put_file(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, Json(body): Json<DriveFileBody>) -> Result<Json<Value>, ApiError> {
    app_only(&auth)?;
    let id: Uuid = id.trim().parse().map_err(|_| ApiError::not_found())?;
    Ok(Json(company::confirm(&st, &auth, id, body.file_id.trim()).await?))
}

/// `PUT /v1/projects/{id}/drive` `{anyone}` -> `{anyone, link}`: see `company::share`. The body is read after the
/// role check.
pub async fn put_folder(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, body: axum::body::Bytes) -> Result<Json<Value>, ApiError> {
    app_only(&auth)?;
    auth.require(Role::Manager)?;
    let id: Uuid = id.trim().parse().map_err(|_| ApiError::not_found())?;
    let body: DriveFolderBody = serde_json::from_slice(&body).map_err(|_| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", "The request is not a JSON object."))?;
    Ok(Json(company::share(&st, &auth, id, body.anyone).await?))
}
