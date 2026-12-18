//! The commands of sharing a project: who it is shared with, sharing it with a person of the team (or changing what
//! they may do), and taking a share back. The server decides who may (the project's maker, a manager or an admin) and
//! its sentence comes back when someone may not. The answers are the server's JSON (typed for the web view in
//! `app/src/lib/sharing.ts`); they never carry an email, a role, a cost or a key.

use serde_json::Value;

use crate::{on_host, AppState};

/// `{project, owner, can_share, access, members: [{id, name, access, owner, added_at, added_by}], people: [{id,
/// name}]}` of the local project `id`; `people` (who it can be shared with) is filled only for someone who may share.
#[tauri::command]
pub async fn project_sharing(state: tauri::State<'_, AppState>, id: i64) -> Result<Value, String> {
    on_host(&state, move |host| host.project_sharing(id)).await
}

/// Shares the local project `id` with the person `user` (their id), or changes what they may do; `access` is `edit`
/// or `view`. Answers the members as `project_sharing` does.
#[tauri::command]
pub async fn project_share(state: tauri::State<'_, AppState>, id: i64, user: String, access: String) -> Result<Value, String> {
    on_host(&state, move |host| host.project_share(id, &user, &access)).await
}

/// Takes the share of the local project `id` back from the person `user`. Answers the members that are left.
#[tauri::command]
pub async fn project_unshare(state: tauri::State<'_, AppState>, id: i64, user: String) -> Result<Value, String> {
    on_host(&state, move |host| host.project_unshare(id, &user)).await
}
