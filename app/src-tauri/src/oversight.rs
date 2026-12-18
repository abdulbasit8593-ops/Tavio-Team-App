//! The commands of what managers see of everyone's work (every project, the full history, what was spent) and of an
//! editor's Remove. The three manager commands answer only a manager or an admin (`MANAGERS_ONLY` otherwise, with
//! nothing sent) with the server's JSON (typed for the web view in `app/src/lib/oversight.ts` and `spend.ts`). Posters, previews and the compressed pictures
//! of references come through the `media` scheme as always; the server hands a manager anyone's.

use serde_json::Value;
use takes_app_core::oversight::{HistoryQuery, ProjectsQuery, SpendQuery};

use crate::{on_host, AppState};

/// `{total, projects: [...]}`: every project of the team, newest first; `query` may name an owner and words.
#[tauri::command]
pub async fn manage_projects(state: tauri::State<'_, AppState>, query: Option<ProjectsQuery>) -> Result<Value, String> {
    on_host(&state, move |host| host.manage_projects(&query.unwrap_or_default())).await
}

/// `{total, rows: [...], next}`: one page of everyone's generations, newest first; `next` goes back as `query.before`.
#[tauri::command]
pub async fn manage_history(state: tauri::State<'_, AppState>, query: Option<HistoryQuery>) -> Result<Value, String> {
    on_host(&state, move |host| host.manage_history(&query.unwrap_or_default())).await
}

/// `{by, since_at, rows: [{key, name, videos, spent_usd}], total_usd, videos, held_usd}`: what was spent since a moment,
/// grouped; `query` says by what (`by`) and from when (`since`). Typed for the web view in `app/src/lib/spend.ts`.
#[tauri::command]
pub async fn manage_spend(state: tauri::State<'_, AppState>, query: Option<SpendQuery>) -> Result<Value, String> {
    on_host(&state, move |host| host.manage_spend(&query.unwrap_or_default())).await
}

/// A manager gives up on a take whose laptop went silent (`id`: the server's id of the take, from the history):
/// `{id, short, state, released}`. It is marked failed, the money held for it is released, and its laptop is told to
/// drop it. Managers and the owner only (`MANAGERS_ONLY` otherwise, with nothing sent).
#[tauri::command]
pub async fn manage_give_up(state: tauri::State<'_, AppState>, id: String) -> Result<Value, String> {
    on_host(&state, move |host| host.manage_give_up(&id)).await
}

/// Removes one of the editor's own videos (its local id) from their lists. The server keeps the record and managers
/// still see it; `gens-changed` then tells the web view to read the video's project again.
#[tauri::command]
pub async fn generation_remove(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    on_host(&state, move |host| host.remove_generation(id)).await
}

/// Puts one of the editor's own removed videos (its local id) back into their gallery: an ordinary item again, here,
/// on the editor's other computers and for the other members of a shared project. `gens-changed` then tells the web
/// view to read the video's project again.
#[tauri::command]
pub async fn generation_restore(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    on_host(&state, move |host| host.restore_generation(id)).await
}
