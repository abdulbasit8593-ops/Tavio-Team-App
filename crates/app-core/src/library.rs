//! The team's library (`/v1/library` on the server): finished takes that someone saved for everyone on the team to
//! find and use again. Everyone reads it; a take's maker, a manager or the owner saves it and takes it out (the server
//! decides, and answers with a sentence when someone may not). The answers are passed on to the web view as the
//! server wrote them (their shape is in `app/src/lib/library.ts`): a clip's name, prompt, model and settings, who
//! made it and who saved it. Never a cost, a provider, a key, the project it came from or its references.
//!
//! A clip of another person is not in this computer's database: the page reads the list from the server, a page at a
//! time, and its pictures and videos come through the `media` scheme, which fetches each file from the server the
//! first time it is shown and keeps it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::host::{Event, Host};
use crate::remote::Remote;

const NEEDS_SERVER: &str = "The library is on the team server. Sign in to see it.";
const NO_TAKE: &str = "That item does not exist.";
const NOT_ON_SERVER: &str = "This item has not reached the server yet. Try again in a moment.";
const NOT_DOWNLOADED: &str = "This clip is not downloaded yet.";
const FILE_GONE: &str = "The downloaded file is not there any more. Download it again.";

/// The filters of `GET /v1/library`; a field left out does not filter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryQuery {
    /// Words: each one is looked for in a clip's name, its prompt and its maker's name.
    #[serde(default)]
    pub q: Option<String>,
    /// `video` or `picture`.
    #[serde(default)]
    pub kind: Option<String>,
    /// A model's id or name.
    #[serde(default)]
    pub model: Option<String>,
    /// The `next` of the page before.
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Where each library clip downloaded in this run was saved, by the server's id of its take (for Show in folder).
fn saved() -> &'static Mutex<HashMap<String, PathBuf>> {
    static SAVED: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    SAVED.get_or_init(|| Mutex::new(HashMap::new()))
}

impl Host {
    /// The open account's server.
    fn library_remote(&self) -> Result<Arc<dyn Remote>, String> {
        self.core()?.remote.clone().ok_or_else(|| NEEDS_SERVER.to_string())
    }

    /// The server's id of the take a save or a take-out is about: the app's own row `id`, or `generation`, the
    /// server's id a library clip came with.
    fn library_take(&self, id: Option<i64>, generation: Option<&str>) -> Result<String, String> {
        if let Some(generation) = generation.map(str::trim).filter(|g| !g.is_empty()) {
            return Ok(generation.to_string());
        }
        let id = id.ok_or_else(|| NO_TAKE.to_string())?;
        let server_id: Option<String> = self
            .core()?
            .db
            .read(|db| Ok(db.conn().prepare_cached("SELECT server_id FROM generations WHERE id = ?1")?.query_row([id], |r| r.get(0))?))
            .map_err(|_| NO_TAKE.to_string())?;
        server_id.ok_or_else(|| NOT_ON_SERVER.to_string())
    }

    /// `{total, rows: [...], next, models}`: one page of the team's library, the newest save first; `next` goes back
    /// as `before`.
    pub fn library_list(&self, query: &LibraryQuery) -> Result<Value, String> {
        let q = query.clone();
        let pairs: Vec<(String, String)> = [("q", q.q), ("kind", q.kind), ("model", q.model), ("before", q.before), ("limit", q.limit.map(|l| l.to_string()))]
            .into_iter()
            .filter_map(|(name, value)| value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).map(|v| (name.to_string(), v)))
            .collect();
        let mut answer = self.library_remote()?.library_list(&pairs).map_err(|e| e.sentence())?;
        self.mark_own_files(&mut answer);
        Ok(answer)
    }

    /// A clip whose take this laptop made has its full file here: each such row gets `own_file` (the file as the
    /// `media` scheme names it, `own/<local id>.<ext>`) and `local_id` (the app's own id of the take, for Show in
    /// folder). Every other clip's full file is on the laptop of the person who made it.
    fn mark_own_files(&self, answer: &mut Value) {
        let Ok(core) = self.core() else { return };
        let Some(rows) = answer.get_mut("rows").and_then(Value::as_array_mut) else { return };
        for row in rows {
            let Some(server_id) = row.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
            let Ok(Some(take)) = core.db.read(|db| db.take_by_server_id(&server_id)) else { continue };
            let Some(file) = take.file.as_deref().map(std::path::Path::new).filter(|f| f.is_file()) else { continue };
            let ext = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if let (true, Some(map)) = (matches!(ext.as_str(), "mp4" | "png" | "jpg" | "webp"), row.as_object_mut()) {
                map.insert("own_file".into(), json!(format!("own/{}.{ext}", take.id)));
                map.insert("local_id".into(), json!(take.id));
            }
        }
    }

    /// `{marks: [{id, name}]}`: which of the takes on this computer are in the library now (`id` is the app's own id
    /// of the take, `name` the clip's name there). The app marks those takes "in the library".
    pub fn library_marks(&self) -> Result<Value, String> {
        let core = self.core()?;
        let remote = core.remote.clone().ok_or_else(|| NEEDS_SERVER.to_string())?;
        let answer = remote.library_marks().map_err(|e| e.sentence())?;
        let list: Vec<(String, String)> = answer
            .get("marks")
            .and_then(Value::as_array)
            .map(|marks| {
                marks
                    .iter()
                    .filter_map(|m| Some((m.get("id")?.as_str()?.to_string(), m.get("name").and_then(Value::as_str).unwrap_or("").to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let marks = core
            .db
            .read(|db| {
                let mut find = db.conn().prepare_cached("SELECT id FROM generations WHERE server_id = ?1")?;
                let mut out = Vec::new();
                for (server_id, name) in &list {
                    let mut rows = find.query([server_id])?;
                    if let Some(row) = rows.next()? {
                        let id: i64 = row.get(0)?;
                        out.push(json!({"id": id, "name": name}));
                    }
                }
                Ok(out)
            })
            .map_err(|e| e.to_string())?;
        Ok(json!({ "marks": marks }))
    }

    /// Saves a finished take to the library with `name` (may be empty), or gives a clip that is there a new name ->
    /// `{clip}`. The take is the app's own row `id` or the server's id `generation`. The web view is told at once that
    /// the library changed.
    pub fn library_save(&self, id: Option<i64>, generation: Option<&str>, name: &str) -> Result<Value, String> {
        let take = self.library_take(id, generation)?;
        let answer = self.library_remote()?.library_save(&take, name).map_err(|e| e.sentence())?;
        self.emit(Event::Library);
        Ok(answer)
    }

    /// Takes a clip out of the library: it leaves everyone's Library. Nothing is erased; the take stays in its project
    /// and in the managers' history.
    pub fn library_remove(&self, id: Option<i64>, generation: Option<&str>) -> Result<Value, String> {
        let take = self.library_take(id, generation)?;
        let answer = self.library_remote()?.library_remove(&take).map_err(|e| e.sentence())?;
        self.emit(Event::Library);
        Ok(answer)
    }

    /// Saves a library clip's own file into `<downloads>/<app name>/Library` and returns the path (`Core::
    /// download_library`). `generation` is the server's id of the clip's take; `short`, `name` and `picture` are the
    /// clip's own, as the list gave them (they only name the file and the words of a failure).
    pub fn library_download(&self, generation: &str, short: &str, name: &str, picture: bool) -> Result<String, String> {
        let path = self.core()?.download_library(generation, short, name, picture)?;
        saved().lock().unwrap_or_else(|e| e.into_inner()).insert(generation.to_string(), PathBuf::from(&path));
        Ok(path)
    }

    /// The file the clip's last download in this run wrote, for Show in folder. A clip never downloaded, or whose file
    /// was moved or deleted since, is a sentence for the person.
    pub fn library_downloaded(&self, generation: &str) -> Result<PathBuf, String> {
        let path = saved().lock().unwrap_or_else(|e| e.into_inner()).get(generation).cloned().ok_or_else(|| NOT_DOWNLOADED.to_string())?;
        let path = std::path::absolute(&path).unwrap_or(path);
        if !path.is_file() {
            return Err(FILE_GONE.into());
        }
        Ok(path)
    }
}
