//! The commands of the team's library: reading it a page at a time, which of this computer's takes are in it, saving
//! a finished take to it, taking a clip out, and saving a clip's own file to this computer. Everyone reads the
//! library; the server decides who may save and take out (a take's maker, a manager or the owner) and its sentence
//! comes back when someone may not. The answers are the server's JSON (typed for the web view in
//! `app/src/lib/library.ts`); they never carry a cost, a provider, a key or the project a clip came from. A clip's
//! pictures and videos come through the `media` scheme as always; the server hands a library clip's to everyone.

use serde_json::Value;
use takes_app_core::library::LibraryQuery;

use crate::{on_host, AppState};

/// `{total, rows: [...], next, models}`: one page of the library, the newest save first; `next` goes back as
/// `query.before`. `query` may name words (`q`), `kind` (video or picture) and a `model`.
#[tauri::command]
pub async fn library_list(state: tauri::State<'_, AppState>, query: Option<LibraryQuery>) -> Result<Value, String> {
    on_host(&state, move |host| host.library_list(&query.unwrap_or_default())).await
}

/// `{marks: [{id, name}]}`: the takes on this computer (their local ids) that are in the library now.
#[tauri::command]
pub async fn library_marks(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    on_host(&state, |host| host.library_marks()).await
}

/// Saves a finished take to the library under `name` (may be empty), or renames its clip -> `{clip}`. The take is the
/// local row `id`, or `generation` (the server's id a library clip came with).
#[tauri::command]
pub async fn library_save(state: tauri::State<'_, AppState>, id: Option<i64>, generation: Option<String>, name: String) -> Result<Value, String> {
    on_host(&state, move |host| host.library_save(id, generation.as_deref(), &name)).await
}

/// Takes a clip out of the library (nothing is erased). The take is named as for `library_save`.
#[tauri::command]
pub async fn library_remove(state: tauri::State<'_, AppState>, id: Option<i64>, generation: Option<String>) -> Result<Value, String> {
    on_host(&state, move |host| host.library_remove(id, generation.as_deref())).await
}

/// Saves a library clip's own file into `<downloads>/<app name>/Library` and answers the path.
#[tauri::command]
pub async fn library_download(state: tauri::State<'_, AppState>, generation: String, short: String, name: String, picture: bool) -> Result<String, String> {
    on_host(&state, move |host| host.library_download(&generation, &short, &name, picture)).await
}

/// Opens Windows Explorer at the file the clip's last download wrote, selected. The web view names the clip, never a
/// path: only a file this app saved in this run can be shown.
#[tauri::command]
pub async fn library_show_in_folder(state: tauri::State<'_, AppState>, generation: String) -> Result<(), String> {
    on_host(&state, move |host| {
        let file = host.library_downloaded(&generation)?;
        let mut explorer =
            takes_app_core::download::reveal_command(&file).spawn().map_err(|_| "Could not open the folder.".to_string())?;
        // Explorer hands the window to the running shell and exits at once (with code 1 even when it worked)
        std::thread::spawn(move || {
            let _ = explorer.wait();
        });
        Ok(())
    })
    .await
}
