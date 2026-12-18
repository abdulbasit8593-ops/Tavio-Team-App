//! The commands of the team's Google Drive (`takes_app_core::drive`): the owner connecting the company's Google
//! account (the sign-in happens in the owner's own browser; the command waits for it off the IPC thread), "Send to
//! Drive" on a project, "Anyone with the link can view", and opening a Drive link in the browser. No command gets or
//! gives a token, a code, the Google client's secret, an upload link or a file's path: the web view names a project,
//! and gets counts, names of files and links to look at.

use takes_app_core::drive::{DrivePlan, DriveProgress, DriveStatusView};

use crate::{on_host, AppState};

/// `{set_up, connected, needs_connect}`: whether the team's Google Drive can be used. For the owner also `email`
/// (the company's Google address), `since` and `by`; the team server tells nobody else.
#[tauri::command]
pub async fn drive_status(state: tauri::State<'_, AppState>) -> Result<DriveStatusView, String> {
    on_host(&state, |host| host.drive_status()).await
}

/// The owner only: opens the browser at Google and waits (up to ten minutes) until the owner has signed the
/// company's account in; answers like `drive_status`. Rejects with the one sentence to show ("Connecting Google
/// Drive was cancelled." after `drive_cancel`).
#[tauri::command]
pub async fn drive_connect(state: tauri::State<'_, AppState>) -> Result<DriveStatusView, String> {
    on_host(&state, |host| host.drive_connect()).await
}

/// Stops waiting for the browser (the Cancel button): the waiting `drive_connect` then rejects.
#[tauri::command]
pub async fn drive_cancel() -> Result<(), String> {
    takes_app_core::drive::cancel();
    Ok(())
}

/// The owner only: the team server forgets the company account's sign-in (nothing in the Drive is touched).
#[tauri::command]
pub async fn drive_disconnect(state: tauri::State<'_, AppState>) -> Result<DriveStatusView, String> {
    on_host(&state, |host| host.drive_disconnect()).await
}

/// `{files, bytes, in_drive, to_tell, gone}`: what "Send to Drive" would send for the local project `id` now.
#[tauri::command]
pub async fn drive_plan(state: tauri::State<'_, AppState>, id: i64) -> Result<DrivePlan, String> {
    on_host(&state, move |host| host.drive_plan(id)).await
}

/// Starts sending the full files of the local project `id` to the team's Drive. It answers at once with where the
/// send is; `drive-changed` events (the same shape) follow as it goes.
#[tauri::command]
pub async fn drive_send(state: tauri::State<'_, AppState>, id: i64) -> Result<DriveProgress, String> {
    on_host(&state, move |host| host.drive_send(id)).await
}

/// Stops the send of the local project `id`.
#[tauri::command]
pub async fn drive_stop(state: tauri::State<'_, AppState>, id: i64) -> Result<DriveProgress, String> {
    on_host(&state, move |host| host.drive_stop(id)).await
}

/// Where the send of the local project `id` is: `{project_id, state, total, done, bytes_total, bytes_sent, current,
/// skipped, error, note, blocked}`.
#[tauri::command]
pub async fn drive_progress(state: tauri::State<'_, AppState>, id: i64) -> Result<DriveProgress, String> {
    on_host(&state, move |host| host.drive_progress(id)).await
}

/// "Anyone with the link can view", on or off, for the folder of a project in the team's Drive (managers and the
/// owner). The project is named by its local `id`, or by `project`, the team server's id (a manager's page lists
/// projects the manager is not in). Answers what holds now.
#[tauri::command]
pub async fn drive_share(state: tauri::State<'_, AppState>, id: Option<i64>, project: Option<String>, anyone: bool) -> Result<bool, String> {
    on_host(&state, move |host| match (id, project) {
        (Some(id), _) => host.drive_share(id, anyone),
        (None, Some(project)) => host.drive_share_of(&project, anyone),
        (None, None) => Err("That project does not exist.".to_string()),
    })
    .await
}

/// Opens a link to a file or a folder of Google Drive in the person's own browser. Any other link is refused.
#[tauri::command]
pub async fn drive_open(state: tauri::State<'_, AppState>, link: String) -> Result<(), String> {
    on_host(&state, move |host| host.drive_open(&link)).await
}
