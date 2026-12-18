//! The commands of a forgotten password (`takes_app_core::password`): a manager's reset link for a person, the sign-in
//! screen's reset form, and a signed-in person's own password in Settings. A password arrives here once, goes to the
//! server and is dropped: it is never logged, stored or part of an answer.

use takes_app_core::password::{PasswordState, ResetLookup, ResetMade};
use takes_app_core::AuthState;

use crate::{on_host, AppState};

/// A reset link for the person `id`, with the message to send them. Managers and the owner only.
#[tauri::command]
pub async fn manage_reset_link(state: tauri::State<'_, AppState>, id: String) -> Result<ResetMade, String> {
    on_host(&state, move |host| host.reset_link(&id)).await
}

/// Takes the reset link `id` back: it stops working.
#[tauri::command]
pub async fn manage_cancel_reset_link(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    on_host(&state, move |host| host.cancel_reset_link(&id)).await
}

/// Whose password a pasted reset link sets, asked of its server without a session: `found`, `refused` (the server's
/// sentence) or `unknown` (no answer).
#[tauri::command]
pub async fn reset_info(state: tauri::State<'_, AppState>, link: String) -> Result<ResetLookup, String> {
    on_host(&state, move |host| Ok(host.reset_info(&link))).await
}

/// Sets the new password with the reset link; answers like `sign_in` (the person is then signed in). Rejects with the
/// one sentence to show.
#[tauri::command]
pub async fn use_reset_link(state: tauri::State<'_, AppState>, link: String, password: String) -> Result<AuthState, String> {
    let updates = state.updates.clone();
    let auth = on_host(&state, move |host| host.use_reset_link(&link, &password)).await?;
    // a new sign-in asks its server for a newer app at once
    updates.kick();
    Ok(auth)
}

/// `{has_password}`: whether the signed-in person has a password.
#[tauri::command]
pub async fn my_password(state: tauri::State<'_, AppState>) -> Result<PasswordState, String> {
    on_host(&state, |host| host.my_password()).await
}

/// Sets the signed-in person's first password, or changes the one they have (`current` is then needed).
#[tauri::command]
pub async fn set_my_password(state: tauri::State<'_, AppState>, current: Option<String>, password: String) -> Result<PasswordState, String> {
    on_host(&state, move |host| host.set_my_password(current.as_deref(), &password)).await
}
