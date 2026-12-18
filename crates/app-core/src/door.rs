//! The app's local door for the person's own agent. The loopback server that serves media to the web view also takes
//! `POST /ui/show`: `takes mcp` (its `ui_show` tool) asks the running app to open a page with filters set, and the
//! request reaches the web view as the event `ui-show`. And it takes `POST /work/<what>`: making happens in the app,
//! so what the agent wants made, cancelled or handed over is asked of the app here, and the app sends it as its own
//! (`door_work.rs`). The door listens on 127.0.0.1 only and wants a secret that is made new at every start and
//! written, with the door's address, to `agent-door.json` in the app's data folder, a file only the current Windows
//! user can read. `takes` reads that file.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use takes_media::{post_body, serve_loopback_with_post, Loopback, PostHandler, StoreResolver, POST_MAX};

use crate::core::Core;
use crate::door_work;
use crate::host::{Event, Host};

/// The pages an agent may ask for.
pub const UI_PAGES: [&str; 12] = ["projects", "project", "library", "needs", "docs", "settings", "production", "history", "people", "models", "keys", "costs"];
/// The pages only a manager's or the owner's app shows.
const MANAGER_PAGES: [&str; 6] = ["production", "history", "people", "models", "keys", "costs"];
/// The door's file in the app's data folder.
pub const DOOR_FILE: &str = "agent-door.json";
/// The app's identifier (`identifier` in `app/src-tauri/tauri.conf.json`): the name of its data folder.
pub const APP_ID: &str = "com.tavio.generator";

/// The project a page is opened on, as this computer knows it: `id` is the one `list_projects` and `project_open` use.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UiProject {
    pub id: i64,
    pub server_id: String,
    pub name: String,
}

/// What the web view is asked to show: the payload of the `ui-show` event.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UiShow {
    /// One of `UI_PAGES`.
    pub page: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<UiProject>,
    /// What the page should show, as the agent wrote it (the page reads what it knows and ignores the rest).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filters: Option<Map<String, Value>>,
}

/// Where the running app's door is, as its file holds it. Not `Debug`: the secret is never printed.
#[derive(Clone, Serialize, Deserialize)]
pub struct Door {
    /// `http://127.0.0.1:<port>`
    pub url: String,
    pub secret: String,
    pub pid: u32,
}

/// The app's data folder as `takes` finds it: `TAKES_DATA` when it is set (the variable the app reads too), else the
/// app's own folder in the user's local app data. An app started with `--data` is found only through `TAKES_DATA`.
pub fn data_dir() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("TAKES_DATA").or_else(|| set("LOCALAPPDATA").map(|base| base.join(APP_ID)))
}

/// The door of the app that last started with this data folder; `None` when its file is missing or cannot be read.
pub fn read_door(dir: &Path) -> Option<Door> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(DOOR_FILE)).ok()?).ok()
}

/// Closes a file to everyone but the user who made it. `S-1-3-4` is Windows' "owner rights": with inheritance taken
/// off, it is the file's only entry.
#[cfg(windows)]
fn only_this_user(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    /// No console window flashes up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let done = Command::new(windows.join("System32").join("icacls.exe"))
        .arg(path)
        .args(["/inheritance:r", "/grant:r", "*S-1-3-4:F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if done.success() {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file could not be closed to other users"))
    }
}

#[cfg(not(windows))]
fn only_this_user(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

/// Writes the door's file: made empty, closed to other users, and only then filled, so the secret is never in a file
/// someone else could read.
fn write_door(dir: &Path, door: &Door) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(DOOR_FILE);
    std::fs::write(&path, b"")?;
    only_this_user(&path)?;
    std::fs::write(&path, serde_json::to_vec_pretty(door).map_err(io::Error::other)?)
}

/// 32 hex characters from the operating system's random numbers.
fn random_secret() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether two secrets are the same, in a time that does not tell where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// A refusal of the door itself, in the words of both kinds of call: `shown` and `reason` for a page to show, `ok`,
/// `code` and `message` for a making call.
fn refusal(status: u16, reason: &str) -> (u16, String) {
    (status, json!({"shown": false, "reason": reason, "ok": false, "code": "app_refused", "message": reason}).to_string())
}

/// The door's answer to one `POST`. `/ui/show`: `{"shown": true}` once the web view was told, else `{"shown": false,
/// "reason"}`. `/work/<what>`: the answer of `door_work`. The secret is checked before a byte of the body is read.
fn answer(host: &Host, secret: &str, path: &str, auth: Option<&str>, body: &mut dyn Read) -> (u16, String) {
    let work = path.strip_prefix("/work/");
    if path != "/ui/show" && work.is_none() {
        return refusal(404, "There is no such door.");
    }
    let given = auth.and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("");
    if !same(given.as_bytes(), secret.as_bytes()) {
        return refusal(401, "The app did not accept the request. Close the app, open it again and try once more.");
    }
    if let Some(what) = work {
        return match post_body(body, door_work::WORK_BODY_MAX) {
            Some(body) => door_work::answer(host, what, &body),
            None => refusal(413, "The request is too large for one call. Send fewer requests at a time."),
        };
    }
    let Some(ask) = post_body(body, POST_MAX).and_then(|body| serde_json::from_slice::<Value>(&body).ok()) else {
        return refusal(400, "The request cannot be read.");
    };
    match host.ui_request(&ask) {
        Ok(show) => {
            host.emit(Event::UiShow(show));
            (200, json!({"shown": true}).to_string())
        }
        Err(reason) => refusal(409, &reason),
    }
}

/// Starts the app's local web door: the loopback server that serves the signed-in account's media (404 when nobody is
/// signed in), which also takes `POST /ui/show` and `POST /work/<what>` from the person's own agent. A new secret is made and written, with
/// the door's address, to the data folder. When that file cannot be written the app still starts and serves media;
/// `ui_show` then answers that it cannot reach the app. The server holds the host weakly.
pub fn serve(host: &Arc<Host>) -> io::Result<Loopback> {
    let secret = random_secret()?;
    let (media, pages, wanted) = (Arc::downgrade(host), Arc::downgrade(host), secret.clone());
    let resolve: StoreResolver = Arc::new(move || media.upgrade()?.core().ok().map(|c| c.store.clone()));
    let post: PostHandler = Arc::new(move |path, auth, body| match pages.upgrade() {
        Some(host) => answer(&host, &wanted, path, auth, body),
        None => refusal(503, "The app is closing."),
    });
    let loopback = serve_loopback_with_post(resolve, post)?;
    let door = Door { url: format!("http://{}", loopback.addr), secret, pid: std::process::id() };
    if let Err(e) = write_door(host.data_dir(), &door) {
        eprintln!("the agent's door file could not be written: {e}");
    }
    Ok(loopback)
}

impl Host {
    /// Reads what an agent asks to see: a page of `UI_PAGES`, a project by its id on the server, and filters. Refused,
    /// with the reason in one sentence, when nobody is signed in to the app, when the page is a manager's and the
    /// person is not one, or when the project is not on this computer.
    pub(crate) fn ui_request(&self, ask: &Value) -> Result<UiShow, String> {
        let page = ask.get("page").and_then(Value::as_str).unwrap_or("");
        if !UI_PAGES.contains(&page) {
            return Err(format!("There is no page \"{page}\". Pages: {}.", UI_PAGES.join(", ")));
        }
        let auth = self.auth_state();
        if !auth.signed_in {
            return Err("Nobody is signed in to the app on this computer.".to_string());
        }
        let manager = matches!(auth.user.as_ref().map(|u| u.role.as_str()), Some("manager" | "admin"));
        if MANAGER_PAGES.contains(&page) && !manager {
            return Err("That page is for managers, and the person signed in to the app is not one.".to_string());
        }
        let project = match ask.get("project").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()) {
            Some(server_id) => Some(self.core()?.local_project(server_id)?),
            None if page == "project" => return Err("Say which project to open.".to_string()),
            None => None,
        };
        let filters = match ask.get("filters") {
            None | Some(Value::Null) => None,
            Some(Value::Object(filters)) => Some(filters.clone()),
            Some(_) => return Err("The filters cannot be read.".to_string()),
        };
        Ok(UiShow { page: page.to_string(), project, filters })
    }
}

impl Core {
    /// The project with this id on the server, as this computer has it.
    fn local_project(&self, server_id: &str) -> Result<UiProject, String> {
        let found: Result<(i64, String), _> = self.db.read(|db| {
            Ok(db.conn().prepare_cached("SELECT id, name FROM projects WHERE server_id = ?1")?.query_row([server_id], |r| Ok((r.get(0)?, r.get(1)?)))?)
        });
        match found {
            Ok((id, name)) => Ok(UiProject { id, server_id: server_id.to_string(), name }),
            Err(_) => Err("That project is not in the app on this computer (the app may be signed in as someone else, or has not received it yet).".to_string()),
        }
    }
}
