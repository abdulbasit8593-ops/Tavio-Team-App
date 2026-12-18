//! The commands of signing in with Google (`takes_app_core::google`). The sign-in itself happens in the person's own
//! browser; these commands wait for it off the IPC thread. No command gets or gives a password, a code or a token.

use takes_app_core::google::SignInWays;
use takes_app_core::AuthState;

use crate::{on_host, AppState};

/// `{google}`: whether the server at `place` (a server address, or an invite link) offers Google sign-in. It never
/// fails: no answer means no Google button.
#[tauri::command]
pub async fn sign_in_ways(state: tauri::State<'_, AppState>, place: String) -> Result<SignInWays, String> {
    on_host(&state, move |host| Ok(host.sign_in_ways(&place))).await
}

/// Opens the browser at Google's sign-in page and waits (up to ten minutes) until the person is back; answers like
/// `sign_in`. Rejects with the one sentence to show ("Google sign-in was cancelled." after `google_cancel`).
#[tauri::command]
pub async fn google_sign_in(state: tauri::State<'_, AppState>, server: String) -> Result<AuthState, String> {
    let updates = state.updates.clone();
    let auth = on_host(&state, move |host| host.google_sign_in(&server)).await?;
    // a new sign-in asks its server for a newer app at once
    updates.kick();
    Ok(auth)
}

/// Joins with an invite link and a Google account whose address is the invite's; answers like `accept_invite`. `name`
/// is what the person typed for an invite without a name (may be empty).
#[tauri::command]
pub async fn google_join(state: tauri::State<'_, AppState>, link: String, name: String) -> Result<AuthState, String> {
    let updates = state.updates.clone();
    let auth = on_host(&state, move |host| host.google_join(&link, &name)).await?;
    updates.kick();
    Ok(auth)
}

/// Stops waiting for the browser (the Cancel button): the waiting `google_sign_in` or `google_join` then rejects.
#[tauri::command]
pub async fn google_cancel() -> Result<(), String> {
    takes_app_core::google::cancel();
    Ok(())
}
