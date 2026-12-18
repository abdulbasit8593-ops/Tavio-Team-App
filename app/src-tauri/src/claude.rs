//! The commands of the Connect Claude button (Settings). Each runs off the IPC thread. `claude_connect_line` only
//! looks; `claude_connect` signs the app's own `takes` program in as the person who is signed in to the app and runs
//! the `claude` program; `claude_disconnect` takes both back. They answer one plain sentence (as the error when it
//! could not be done, for example when the `claude` program is not found). No token ever reaches the web view.

use takes_app_core::claude::{self, ConnectLine};

use crate::{on_host, AppState};

/// The line the button will run, the line that undoes it, whether the `claude` and `takes` programs were found, and
/// whether `takes` is signed in as the app's person.
#[tauri::command]
pub async fn claude_connect_line(state: tauri::State<'_, AppState>) -> Result<ConnectLine, String> {
    on_host(&state, |host| Ok(claude::connect_line(host))).await
}

/// Signs `takes` in as the app's person (an agent token made with the app's sign-in, kept in the keychain), then runs
/// `claude mcp add --scope user tavio-generator -- "<install folder>\takes.exe" mcp`.
#[tauri::command]
pub async fn claude_connect(state: tauri::State<'_, AppState>) -> Result<String, String> {
    on_host(&state, claude::connect).await
}

/// The tools Claude has in this app, for the Docs page: `{tools: [{name, title, about, for, risk, input}]}`, printed
/// by the `takes` program beside the app from the one table its door is made from. An editor gets the tools for
/// everyone only.
#[tauri::command]
pub async fn claude_tools(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    on_host(&state, claude::tools).await
}

/// Signs `takes` out (its agent token is revoked on the server), then runs
/// `claude mcp remove --scope user tavio-generator`.
#[tauri::command]
pub async fn claude_disconnect() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(claude::disconnect).await.map_err(|e| e.to_string())?
}
