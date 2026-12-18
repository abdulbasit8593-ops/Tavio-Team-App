//! `GET /v1/models`: the models managers have switched on that have a route, as the editor's app needs them: each
//! parameter cut down to what the managers allow (`Model::view`), with the options the model has only on the account
//! the caller's requests go to first (their own key when they are put on one). `manifest.kind` says what a model
//! makes: `video` or `image`. Model information only: no provider, account, address, cost or price ever appears here.
//!
//! `GET /v1/models/rev`: the change mark of that same list. Every app asks for it once per sync round and reads the
//! list again when the mark is another one than last time, so what a manager sets reaches every app within seconds.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use takes_core::manifest::ModelView;
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::ApiError;
use crate::{models, AppState};

/// The list `user` gets.
async fn list_for(st: &AppState, user: Uuid) -> Result<Vec<ModelView>, ApiError> {
    let mut out = Vec::new();
    for model in models::all(&st.db).await?.into_iter().filter(models::Model::offered_to_editors) {
        match st.providers.route_for(&st.db, &model.id, user).await {
            Ok(route) => out.push(ModelView { caps: route.provider.caps(&model.id).iter().map(|c| c.to_string()).collect(), manifest: model.view() }),
            Err(e) if e.code == "no_route" => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

pub async fn list(State(st): State<AppState>, auth: Auth) -> Result<Json<Vec<ModelView>>, ApiError> {
    Ok(Json(list_for(&st, auth.user_id).await?))
}

/// `GET /v1/models/rev` (everyone) -> `{rev}`: a short mark made from the very list `GET /v1/models` would answer the
/// caller now (16 hex characters of its SHA-256). The same list gives the same mark; a model switched on or off, a
/// setting allowed or not, a new name, another API or key behind a model, the first key: another mark. It is made
/// from the list itself, so it cannot miss a change, whatever on the server caused it; it says nothing of the list.
pub async fn rev(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    let list = list_for(&st, auth.user_id).await?;
    let text = serde_json::to_vec(&list).map_err(|_| ApiError::internal())?;
    let mark: String = Sha256::digest(&text).iter().take(8).map(|b| format!("{b:02x}")).collect();
    Ok(Json(json!({"rev": mark})))
}
