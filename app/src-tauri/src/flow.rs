//! The commands of Google Flow on this laptop (`takes_app_core::flow`): what the helper says of itself (is it
//! running, is Chrome connected, who is signed in to Google Flow, is the queue paused), the takes that wait for it,
//! the person's buttons (Resume, pause, "Show the Flow window"), the rules for Flow's warnings, and the folder of the
//! Chrome extension. No command gets or gives the helper's token. Every person has these: Google Flow is about their
//! own laptop and their own Google account.

use serde_json::{json, Value};

use crate::{on_host, AppState};

/// `{installed, running, problem, status, waits}`: Google Flow on this laptop as it is known now, without starting
/// anything. `status` is the helper's own (`ready`, `code`, `text`, `chrome_connected`, `signed_in`, `queue`, and
/// `account` only when `account` is true: Settings shows the Google address, no other page gets it). `waits`: this
/// laptop's takes that wait, each `{id, code, text}` with the helper's own sentence. Told again as `flow-changed`.
#[tauri::command]
pub async fn flow_state(state: tauri::State<'_, AppState>, account: Option<bool>) -> Result<Value, String> {
    on_host(&state, move |host| Ok(host.flow().view(account.unwrap_or(false)))).await
}

/// Settings > Google Flow was opened: starts the helper when it is not running (hidden; this can take some seconds),
/// makes sure the extension's folder is there, and answers like `flow_state` with the account, plus `extension_dir`
/// (the folder to pick in Chrome's "Load unpacked") and `extension_problem`.
#[tauri::command]
pub async fn flow_open(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    on_host(&state, |host| {
        let flow = host.flow();
        // why it could not start is in the view's `problem`
        let _ = flow.start();
        let mut view = flow.view(true);
        match flow.extension_dir() {
            Ok(dir) => view["extension_dir"] = json!(dir.display().to_string()),
            Err(why) => view["extension_problem"] = json!(why),
        }
        Ok(view)
    })
    .await
}

/// A button about Google Flow: `resume`, `pause` (with `minutes`), `wait`, `show` (brings the Flow window in Chrome to
/// the front), `check`. Answers the helper's sentence of what it did; rejects with one plain sentence.
#[tauri::command]
pub async fn flow_act(state: tauri::State<'_, AppState>, action: String, minutes: Option<u32>) -> Result<String, String> {
    on_host(&state, move |host| host.flow().act(&action, minutes)).await
}

/// The person's rules for Google Flow's warnings: `{settings: {flow49: {action, minutes}, flow50: {action, minutes},
/// ...}, limits}`.
#[tauri::command]
pub async fn flow_settings(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    on_host(&state, |host| host.flow().settings()).await
}

/// Changes some of those rules, for example `{"flow50": {"action": "pause", "minutes": 15}}`; answers them all.
#[tauri::command]
pub async fn flow_settings_set(state: tauri::State<'_, AppState>, settings: Value) -> Result<Value, String> {
    on_host(&state, move |host| host.flow().set_settings(&settings)).await
}

/// Opens the folder of the Chrome extension in Windows Explorer (the person's own press), and answers its path.
#[tauri::command]
pub async fn flow_extension_folder(state: tauri::State<'_, AppState>) -> Result<String, String> {
    on_host(&state, |host| {
        let dir = host.flow().extension_dir()?;
        let mut explorer = std::process::Command::new("explorer.exe").arg(&dir).spawn().map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            let _ = explorer.wait();
        });
        Ok(dir.display().to_string())
    })
    .await
}

/// `{items: [{id, sizes}]}`: every finished item this laptop made with Google Flow, each with the sizes of its bigger
/// files that are on this laptop (`2k`, `4k`, `1080p`). "Get in 4K" is offered on these items and on no other.
#[tauri::command]
pub async fn flow_items(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    on_host(&state, |host| host.flow().items(&*host.core()?)).await
}

/// "Get in 4K": fetches the finished item `id` from Google Flow in `size` (`2k` or `4k` for a picture, `1080p` or `4k`
/// for a video) and saves it beside the original, as `<name>_4K.<type>`. Answers `{state: "done", size, file}`,
/// `{state: "credits", credits, text}` (Google Flow asks credits for it: nothing was spent; ask the person and call
/// again with `allow_credits` true) or `{state: "limit", text, flow_says}` (Google Flow's limit for these downloads is
/// reached). Rejects with one plain sentence for everything else. It answers when Google Flow is done.
#[tauri::command]
pub async fn flow_bigger(state: tauri::State<'_, AppState>, id: i64, size: String, allow_credits: Option<bool>) -> Result<Value, String> {
    on_host(&state, move |host| host.flow().bigger(&*host.core()?, id, &size, allow_credits.unwrap_or(false))).await
}

/// Opens Windows Explorer at the item's bigger file of `size`, selected (the person's own press).
#[tauri::command]
pub async fn flow_bigger_show(state: tauri::State<'_, AppState>, id: i64, size: String) -> Result<(), String> {
    on_host(&state, move |host| {
        let file = host.flow().big_file(&*host.core()?, id, &size)?;
        let mut explorer = takes_app_core::download::reveal_command(&file).spawn().map_err(|_| "Could not open the folder.".to_string())?;
        std::thread::spawn(move || {
            let _ = explorer.wait();
        });
        Ok(())
    })
    .await
}
