//! The commands of the manager's screens and of the join screen's invite lookup. Each runs its `Host` function off the
//! IPC thread. The manager's commands answer only a manager or an admin (`MANAGERS_ONLY` otherwise, with nothing sent);
//! errors are the server's own sentences. A provider key's text arrives here once, goes to the server and is dropped:
//! it is never logged, stored or part of an answer.

use takes_app_core::manage::{InviteLookup, InviteMade, Key, KeyPatch, Keys, People, Person, PersonPatch};

use crate::{on_host, AppState};

/// Who a pasted invite link is for, asked of its server without a session: `found` (with the name the manager typed,
/// when there is one), `refused` (the server's sentence) or `unknown` (no answer; the join screen asks for the name).
#[tauri::command]
pub async fn invite_info(state: tauri::State<'_, AppState>, link: String) -> Result<InviteLookup, String> {
    on_host(&state, move |host| Ok(host.invite_info(&link))).await
}

/// The team's spend (today, this week, this month, all time), its people and the open invites.
#[tauri::command]
pub async fn manage_people(state: tauri::State<'_, AppState>) -> Result<People, String> {
    on_host(&state, |host| host.people()).await
}

/// Changes only the fields that are set; `key_id: null` puts the person on the team default.
#[tauri::command]
pub async fn manage_patch_person(state: tauri::State<'_, AppState>, id: String, patch: PersonPatch) -> Result<Person, String> {
    on_host(&state, move |host| host.patch_person(&id, &patch)).await
}

/// The invite's links and the message to paste into Slack.
#[tauri::command]
pub async fn manage_invite(state: tauri::State<'_, AppState>, name: String, email: String, role: String) -> Result<InviteMade, String> {
    on_host(&state, move |host| host.invite_person(&name, &email, &role)).await
}

#[tauri::command]
pub async fn manage_cancel_invite(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    on_host(&state, move |host| host.cancel_invite(&id)).await
}

#[tauri::command]
pub async fn manage_keys(state: tauri::State<'_, AppState>) -> Result<Keys, String> {
    on_host(&state, |host| host.keys()).await
}

/// `usd_per_credit` only for Kie (dollars paid divided by credits received).
#[tauri::command]
pub async fn manage_add_key(
    state: tauri::State<'_, AppState>,
    provider: String,
    label: String,
    key: String,
    usd_per_credit: Option<f64>,
) -> Result<Key, String> {
    on_host(&state, move |host| host.add_key(&provider, &label, &key, usd_per_credit)).await
}

/// The key's new text, used by the server at once.
#[tauri::command]
pub async fn manage_replace_key(state: tauri::State<'_, AppState>, id: String, key: String) -> Result<Key, String> {
    on_host(&state, move |host| host.replace_key(&id, &key)).await
}

/// Label, switched on or off, or `default: true`.
#[tauri::command]
pub async fn manage_patch_key(state: tauri::State<'_, AppState>, id: String, patch: KeyPatch) -> Result<Key, String> {
    on_host(&state, move |host| host.patch_key(&id, &patch)).await
}

/// Removes the key for good: its secret is erased on the team server. Its costs and history stay.
#[tauri::command]
pub async fn manage_remove_key(state: tauri::State<'_, AppState>, id: String) -> Result<(), String> {
    on_host(&state, move |host| host.remove_key(&id)).await
}

#[tauri::command]
pub async fn manage_refresh_balance(state: tauri::State<'_, AppState>, id: String) -> Result<Key, String> {
    on_host(&state, move |host| host.refresh_balance(&id)).await
}
