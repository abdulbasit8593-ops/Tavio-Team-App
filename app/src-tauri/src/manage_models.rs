//! The commands of the manager's Models page: every model with its switch, the managers' limit on its settings and
//! the keys that serve it. Each runs its `Host` function off the IPC thread and answers only a manager or an admin
//! (`MANAGERS_ONLY` otherwise, with nothing sent); errors are the server's own sentences. The answers are the
//! server's JSON (typed for the web view in `app/src/lib/manageModels.ts`).

use serde_json::Value;
use takes_app_core::manage_models::{ModelPatch, RouteEntry};

use crate::{on_host, AppState};

/// `{models: [{id, label, kind, enabled, allowed, manifest, routes}]}`.
#[tauri::command]
pub async fn manage_models(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    on_host(&state, |host| host.manage_models()).await
}

/// Changes only the fields that are set (`enabled`, `allowed`, `label`); answers the model.
#[tauri::command]
pub async fn manage_patch_model(state: tauri::State<'_, AppState>, id: String, patch: ModelPatch) -> Result<Value, String> {
    on_host(&state, move |host| host.patch_model(&id, &patch)).await
}

/// Reads the providers' own lists of models again; answers `{refresh: {at, ok, summary}}`.
#[tauri::command]
pub async fn manage_refresh_models(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    on_host(&state, |host| host.refresh_models()).await
}

/// Switches several models on or off at once; answers `{changed, skipped}`.
#[tauri::command]
pub async fn manage_switch_models(state: tauri::State<'_, AppState>, ids: Vec<String>, enabled: bool) -> Result<Value, String> {
    on_host(&state, move |host| host.switch_models(&ids, enabled)).await
}

/// The managers' switch "Make Omni and Nano Banana with Google Flow": `flow` true sets them all to Google Flow, false
/// back to their API; answers `{changed, flow_on}`.
#[tauri::command]
pub async fn manage_made_with_all(state: tauri::State<'_, AppState>, flow: bool) -> Result<Value, String> {
    on_host(&state, move |host| host.made_with_all(flow)).await
}

/// Switches the team's Google Flow option on or off (the Keys page); answers `{exists, enabled, models, in_hand}`.
#[tauri::command]
pub async fn manage_flow_switch(state: tauri::State<'_, AppState>, enabled: bool) -> Result<Value, String> {
    on_host(&state, move |host| host.flow_switch(enabled)).await
}

/// The manager has looked at the list of models; answers `{seen_at}`.
#[tauri::command]
pub async fn manage_models_seen(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    on_host(&state, |host| host.models_seen()).await
}

/// The model's keys, in order; answers the model.
#[tauri::command]
pub async fn manage_set_routes(state: tauri::State<'_, AppState>, id: String, routes: Vec<RouteEntry>) -> Result<Value, String> {
    on_host(&state, move |host| host.set_routes(&id, &routes)).await
}
