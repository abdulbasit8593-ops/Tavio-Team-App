//! Making through the app's door (`docs/v2/MCP.md`, "How the making tools reach the app"; `docs/v2/LAPTOP.md`, phase
//! 2). Making happens in the app on the person's laptop, so the person's agent (`takes mcp`, and the `takes` command
//! line) no longer sends a request to the team server itself: it asks the running app, through the door (`door.rs`:
//! 127.0.0.1 only, behind the door's secret), and the app sends it as its own. That means: with the app's own sign-in
//! and its device, so this laptop makes it and the file lands in the project's folder here; and marked as the agent's
//! (`Remote::agent_call`), so the team server records it as the work of the person's AI agent.
//!
//! What the door takes (`POST /work/<what>`, a JSON body, a JSON answer):
//!
//! - `who`: who is signed in to the app. Nothing is checked and nothing is changed.
//! - `refs`: reference files of this computer, by path, go into the app's own store, and the team server is told
//!   their facts and small pictures.
//! - `generate`: requests for a project, as one batch; `dry_run` checks everything and sends nothing.
//! - `retry`: a batch's failed requests again.
//! - `cancel`: what is still waiting of a batch, or one waiting request.
//! - `files`: where the full file of each finished item is on this laptop, or the sentence that says where it is.
//!
//! Every call but `who` says who the caller is signed in as (`as: {server, user}`), and is refused when that is not
//! the person who is signed in to the app. The agent has no rights of its own here: each request goes to the team
//! server as the person's own, and the server refuses what the person may not do. Nothing here answers a key, a
//! token, a cost the server did not put in its own answer, or anything about another person's account.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use takes_client_db::RefFile;

use crate::core::Core;
use crate::drain::tell_ref;
use crate::host::{Event, Host};
use crate::remote::{Remote, RemoteError};
use crate::sync::unix_now;

/// The largest body of a making call (a set of requests with long prompts).
pub(crate) const WORK_BODY_MAX: usize = 32 * 1024 * 1024;
/// The most requests one call sends (the team server's own limit for one call).
const ROWS_MAX: usize = 500;
/// The most reference files one call takes.
const PATHS_MAX: usize = 500;
/// The most items one `files` call asks about.
const IDS_MAX: usize = 2000;
/// How long the web view has to read the length of new video and sound references before their facts go to the
/// server without it.
const PROBE_WAIT: Duration = Duration::from_secs(7);

const NOBODY: &str = "Nobody is signed in to Tavio Generator on this laptop. Sign in there and send this again: making happens in the app.";
const OFFLINE: &str = "Tavio Generator could not reach the team server, so nothing was sent for certain. Check the connection and try again.";
const TROUBLE: &str = "The team server has a problem, so nothing was sent for certain. Try again in a moment.";
const UNREADABLE: &str = "The request cannot be read.";
const NOT_IN_APP: &str = "That item is not in the app on this laptop.";

/// Why the door did not do what was asked: a status, a short code and one plain sentence (for a refusal of the team
/// server: its own code, sentence and extra fields, passed on as they came).
pub(crate) struct Refusal {
    status: u16,
    code: String,
    message: String,
    extra: Map<String, Value>,
}

impl Refusal {
    fn new(status: u16, code: &str, message: impl Into<String>) -> Refusal {
        Refusal { status, code: code.to_string(), message: message.into(), extra: Map::new() }
    }

    fn input(message: impl Into<String>) -> Refusal {
        Refusal::new(400, "bad_input", message)
    }

    fn json(&self) -> String {
        json!({"ok": false, "code": self.code, "message": self.message, "extra": self.extra}).to_string()
    }
}

impl From<RemoteError> for Refusal {
    fn from(e: RemoteError) -> Refusal {
        match e {
            RemoteError::Offline(_) => Refusal::new(503, "offline", OFFLINE),
            RemoteError::Server(_) => Refusal::new(502, "offline", TROUBLE),
            // the app's own sign-in has ended: the sync loop shows the sign-in screen in a moment
            RemoteError::Unauthorized => Refusal::new(409, "app_signed_out", NOBODY),
            RemoteError::Api { status, code, message, extra } => Refusal { status: if (400..500).contains(&status) { status } else { 409 }, code, message, extra },
        }
    }
}

type Done = Result<Value, Refusal>;

/// The signed-in account a call works on: its `Core` and its team server.
struct Account {
    core: Arc<Core>,
    remote: Arc<dyn Remote>,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

/// Who is signed in to the app: `{signed_in, server, user: {id, name, email, role}}`. `signed_in` is false when
/// nobody is (and in a mode without a team server, where nothing can be sent).
fn who(host: &Host) -> Value {
    match host.account_core() {
        Ok((server, user, _)) => json!({"signed_in": true, "server": server, "user": {"id": user.id, "name": user.name, "email": user.email, "role": user.role}}),
        Err(_) => json!({"signed_in": false, "server": host.auth_state().server, "user": null}),
    }
}

/// The account of the app, when the caller is signed in as its person on its server (`as: {server, user}`: the team
/// server's address and the person's id there, as `takes` knows them from its own sign-in). Refused with one sentence
/// when nobody is signed in to the app, or when it is someone else.
fn account(host: &Host, ask: &Value) -> Result<Account, Refusal> {
    let (server, user, core) = host.account_core().map_err(|_| Refusal::new(409, "app_signed_out", NOBODY))?;
    let remote = core.remote.clone().ok_or_else(|| Refusal::new(409, "app_signed_out", NOBODY))?;
    let caller = ask.get("as").unwrap_or(&Value::Null);
    let same_server = text(caller, "server").trim_end_matches('/').eq_ignore_ascii_case(server.trim_end_matches('/'));
    if !same_server || text(caller, "user") != user.id {
        return Err(Refusal::new(
            409,
            "app_other_person",
            format!(
                "Tavio Generator on this laptop is signed in as {} ({}), and takes is signed in as someone else, so nothing was sent. \
                 Sign in to the app as the same person, or press Connect Claude in the app's Settings.",
                user.name, user.email
            ),
        ));
    }
    Ok(Account { core, remote })
}

/// A list of texts of the request; `None` when the field is not such a list.
fn texts(ask: &Value, key: &str) -> Option<Vec<String>> {
    ask.get(key)?.as_array()?.iter().map(|v| v.as_str().map(str::to_string)).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// reference files
// ---------------------------------------------------------------------------------------------------------------

/// A reference file that is in the app's store and that the team server knows of.
#[derive(Clone)]
struct Added {
    file: RefFile,
    /// The team server did not know this file before this call.
    new: bool,
}

impl Added {
    fn json(&self, path: &str) -> Value {
        let f = &self.file;
        json!({"path": path, "ref": format!("r{}", f.hash.get(..6).unwrap_or(&f.hash)), "hash": f.hash, "name": f.name, "kind": f.kind, "bytes": f.bytes, "new": self.new})
    }
}

/// Puts each file of `paths` (each path once) into the app's own store of reference files, by its content, and tells
/// the team server its facts and its small picture. Each path's answer is the file, or the sentence that says why it
/// could not be taken. A video or a sound file that is new: the web view reads its length (and a frame of a video)
/// first, as it does for a file dropped into the Make form; when no window answers in time the facts go without.
/// `Err` only when the team server cannot be reached or the app's sign-in has ended: nothing more can be done then.
fn add_refs(host: &Host, a: &Account, paths: &[String]) -> Result<HashMap<String, Result<Added, String>>, Refusal> {
    let mut out: HashMap<String, Result<Added, String>> = HashMap::new();
    // 1. into the app's store (the full file stays on this laptop), and whether the server knows it
    let mut fresh: Vec<(String, RefFile)> = Vec::new();
    for path in paths {
        if out.contains_key(path) || fresh.iter().any(|(p, _)| p == path) {
            continue;
        }
        let file = match a.core.ref_add_path(Path::new(path), unix_now()) {
            Ok(file) => file,
            Err(why) => {
                // the app's own sentences say "That file": here the file is named
                let why = if Path::new(path).is_file() { why } else { "There is no such file. Give the full path of a file on this computer.".to_string() };
                out.insert(path.clone(), Err(why));
                continue;
            }
        };
        match a.remote.claim_ref(&file.hash) {
            Ok(true) => {
                out.insert(path.clone(), Ok(Added { file, new: false }));
            }
            Ok(false) => fresh.push((path.clone(), file)),
            Err(RemoteError::Api { message, .. }) => {
                out.insert(path.clone(), Err(message));
            }
            Err(e) => return Err(e.into()),
        }
    }
    // 2. what only the web view can read of a new video or sound file
    let unread: Vec<i64> = fresh.iter().filter(|(_, f)| matches!(f.kind.as_str(), "video" | "audio") && f.duration_ms == 0).map(|(_, f)| f.id).collect();
    if !unread.is_empty() {
        for (_, file) in fresh.iter().filter(|(_, f)| unread.contains(&f.id)) {
            host.emit(Event::RefProbe(file.clone()));
        }
        let until = Instant::now() + PROBE_WAIT;
        loop {
            let read = a.core.ref_files(&unread).unwrap_or_default();
            if read.iter().all(|f| f.duration_ms > 0) || Instant::now() >= until {
                for (_, file) in fresh.iter_mut() {
                    if let Some(now) = read.iter().find(|f| f.id == file.id) {
                        *file = now.clone();
                    }
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    // 3. the facts and the small picture of each new one
    for (path, file) in fresh {
        let told = match tell_ref(&a.core, a.remote.as_ref(), &file.hash, &file.ext) {
            Ok(true) => {
                let _ = a.core.db.write(|db| db.set_ref_uploaded(&file.hash, true));
                Ok(Added { file, new: true })
            }
            Ok(false) => Err("The file could not be kept in the app.".to_string()),
            Err(RemoteError::Api { message, .. }) => Err(message),
            Err(e) => return Err(e.into()),
        };
        out.insert(path, told);
    }
    Ok(out)
}

/// `refs`: `{as, paths}` -> `{files: [{path, ref, hash, name, kind, bytes, new} | {path, error}]}`, in the order asked.
fn refs(host: &Host, ask: &Value) -> Done {
    let a = account(host, ask)?;
    let paths = texts(ask, "paths").filter(|p| !p.is_empty() && p.len() <= PATHS_MAX).ok_or_else(|| Refusal::input(format!("Give `paths`: 1 to {PATHS_MAX} files.")))?;
    let added = add_refs(host, &a, &paths)?;
    let files: Vec<Value> = paths
        .iter()
        .map(|path| match added.get(path) {
            Some(Ok(file)) => file.json(path),
            Some(Err(why)) => json!({"path": path, "error": why}),
            None => json!({"path": path, "error": "The file was not read."}),
        })
        .collect();
    Ok(json!({"files": files}))
}

// ---------------------------------------------------------------------------------------------------------------
// requests
// ---------------------------------------------------------------------------------------------------------------

/// `generate`: `{as, project, name, rows: [{key, model, mode?, prompt, params, refs: [{role, path}]}], dry_run}` ->
/// the team server's own answer to a batch (`{batch, id, name, project, dry_run, n, ok, new, rejected: [{key, code,
/// message}], est_usd}`; `est_usd` only when the server says it, which it does to a manager). `project` is the
/// project's id on the server. The files of the rows are put into the app first (`add_refs`), also for a dry run: the
/// server checks a request against the facts of its files. A row whose file cannot be taken is refused here, with
/// its key, and the others go on. The rows are sent as one call to the server (`POST /v1/batches`) with the app's
/// own sign-in and device, marked as the agent's: this laptop makes them.
fn generate(host: &Host, ask: &Value) -> Done {
    let a = account(host, ask)?;
    let project = text(ask, "project");
    let name = text(ask, "name");
    let rows = ask.get("rows").and_then(Value::as_array).filter(|r| !r.is_empty() && r.len() <= ROWS_MAX);
    let (false, false, Some(rows)) = (project.is_empty(), name.is_empty(), rows) else {
        return Err(Refusal::input(format!("Give `project`, `name` and `rows` (1 to {ROWS_MAX}).")));
    };
    let dry_run = ask.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
    let files_of = |row: &Value| -> Vec<(String, String)> {
        row.get("refs").and_then(Value::as_array).into_iter().flatten().map(|r| (text(r, "role").to_string(), text(r, "path").to_string())).collect()
    };
    let mut paths: Vec<String> = Vec::new();
    for (_, path) in rows.iter().flat_map(files_of) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let added = if paths.is_empty() { HashMap::new() } else { add_refs(host, &a, &paths)? };
    let mut rejected: Vec<Value> = Vec::new();
    let mut wire: Vec<Value> = Vec::new();
    'rows: for row in rows {
        let key = text(row, "key");
        let mut refs = Vec::new();
        for (role, path) in files_of(row) {
            match added.get(&path) {
                Some(Ok(file)) => refs.push(json!({"role": role, "hash": file.file.hash, "name": file.file.name})),
                Some(Err(why)) => {
                    rejected.push(json!({"key": key, "code": "file", "message": format!("{path}: {why}")}));
                    continue 'rows;
                }
                None => {
                    rejected.push(json!({"key": key, "code": "file", "message": format!("{path}: the file was not read.")}));
                    continue 'rows;
                }
            }
        }
        let mut sent = json!({"key": key, "model": row.get("model"), "prompt": row.get("prompt"), "params": row.get("params").filter(|p| p.is_object()).cloned().unwrap_or_else(|| json!({})), "refs": refs});
        if let Some(mode) = row.get("mode").and_then(Value::as_str).filter(|m| !m.trim().is_empty()) {
            sent["mode"] = json!(mode);
        }
        wire.push(sent);
    }
    let mut answer = if wire.is_empty() {
        // every row was refused here: nothing goes to the server
        json!({"batch": null, "id": null, "name": name, "dry_run": dry_run, "n": 0, "ok": 0, "new": 0, "rejected": []})
    } else {
        a.remote.agent_call("POST", &["v1", "batches"], Some(&json!({"project_id": project, "name": name, "rows": wire, "dry_run": dry_run})))?
    };
    // the rows this door refused stand before the server's own, and count as asked for
    if let Some(theirs) = answer.get("rejected").and_then(Value::as_array) {
        rejected.extend(theirs.iter().cloned());
    }
    answer["n"] = json!(rows.len());
    answer["rejected"] = Value::Array(rejected);
    if !dry_run && answer.get("new").and_then(Value::as_u64).unwrap_or(0) > 0 {
        // the app reads its new rows now (the open gallery shows them), and its worker asks for them
        host.kick();
    }
    Ok(answer)
}

/// `retry`: `{as, batch, set, dry_run}` -> the team server's own answer (the shape of `generate`'s): a batch's failed
/// requests again, as a new batch, with the settings of `set` changed. This laptop makes them.
fn retry(host: &Host, ask: &Value) -> Done {
    let a = account(host, ask)?;
    let batch = text(ask, "batch");
    if batch.is_empty() {
        return Err(Refusal::input("Give `batch`."));
    }
    let set = ask.get("set").filter(|s| s.is_object()).cloned().unwrap_or_else(|| json!({}));
    let dry_run = ask.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
    let answer = a.remote.agent_call("POST", &["v1", "batches", batch, "retry"], Some(&json!({"failed": true, "set": set, "dry_run": dry_run})))?;
    if !dry_run && answer.get("new").and_then(Value::as_u64).unwrap_or(0) > 0 {
        host.kick();
    }
    Ok(answer)
}

/// `cancel`: `{as, id}` -> `{batch: {batch, cancelled, left}}` for a batch (`b42`, or a batch's id), or `{video: <the
/// row>}` for one request (`g8k3`, or its id). Only what was not sent yet is cancelled. A refusal says which of the
/// two refused (`extra.what`: `batch` or `video`).
fn cancel(host: &Host, ask: &Value) -> Done {
    let a = account(host, ask)?;
    let id = text(ask, "id").to_ascii_lowercase();
    if id.is_empty() {
        return Err(Refusal::input("Give `id`."));
    }
    let of = |what: &str, e: RemoteError| {
        let mut refusal = Refusal::from(e);
        refusal.extra.insert("what".into(), json!(what));
        refusal
    };
    let uuid = id.len() == 36 && id.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-');
    let done = 'done: {
        if id.starts_with('b') || uuid {
            match a.remote.agent_call("POST", &["v1", "batches", &id, "cancel"], Some(&json!({}))) {
                Ok(v) => break 'done json!({"batch": v}),
                // an id that is no batch of the person's may be a request's
                Err(RemoteError::Api { status: 404, .. }) if uuid => {}
                Err(e) => return Err(of("batch", e)),
            }
        }
        match a.remote.agent_call("POST", &["v1", "generations", &id, "cancel"], Some(&json!({}))) {
            Ok(v) => json!({"video": v}),
            Err(e) => return Err(of("video", e)),
        }
    };
    // the app's own rows follow at once
    host.kick();
    Ok(done)
}

// ---------------------------------------------------------------------------------------------------------------
// files
// ---------------------------------------------------------------------------------------------------------------

/// The name of a state, as the team server says it.
fn state_name(state: u8) -> &'static str {
    match state {
        0 => "queued",
        1 => "running",
        2 => "done",
        3 => "failed",
        4 => "cancelled",
        5 => "submitting",
        6 => "downloading",
        7 => "processing",
        _ => "unknown",
    }
}

/// `why` (the sentence that says why an item's file cannot be given here), and after it where else the file is: in
/// the team's Google Drive, when its maker sent it there. The link is given only when it opens for anyone who has it
/// (a manager let anyone with the link view the project's folder).
fn with_drive(core: &Core, local: i64, why: String) -> String {
    let row = core.db.read(|db| db.rows(&[local])).ok().and_then(|rows| rows.into_iter().next());
    let Some((row, link)) = row.and_then(|r| r.drive_link.clone().filter(|l| !l.is_empty()).map(|l| (r, l))) else { return why };
    if row.drive_open {
        format!("{why} It is also in your team's Google Drive: {link}")
    } else {
        format!("{why} It is also in your team's Google Drive.")
    }
}

/// `files`: `{as, ids}` -> `{items: [{asked, id, short, state, file} | {asked, id?, short?, state?, problem}]}`, in the
/// order asked. Each id is an item's id on the server or its short id (`g8k3`), of any project this app has: the
/// person's own items and those of the projects shared with them. `file` is the full path of the item's own file on
/// this laptop (it is only read; the caller copies it). `problem` is the sentence that says why there is none: the
/// item is not finished, its file is on another person's laptop or on another laptop of this person, or it was moved
/// or deleted. When such a file is also in the team's Google Drive, the sentence says so (with the link, when it opens).
/// An older item whose file the team server still has is fetched into the project's folder first, as the app's own
/// Download does.
fn files(host: &Host, ask: &Value) -> Done {
    let a = account(host, ask)?;
    let ids = texts(ask, "ids").filter(|ids| !ids.is_empty() && ids.len() <= IDS_MAX).ok_or_else(|| Refusal::input(format!("Give `ids`: 1 to {IDS_MAX} items.")))?;
    let offset_min = chrono::Local::now().offset().local_minus_utc() / 60;
    let mut items = Vec::with_capacity(ids.len());
    for asked in &ids {
        let named = asked.trim().to_ascii_lowercase();
        let found: Option<(i64, Option<String>, Option<String>, u8)> = a
            .core
            .db
            .read(|db| {
                let mut st = db.conn().prepare_cached("SELECT id, server_id, short_id, state FROM generations WHERE server_id = ?1 OR short_id = ?1 ORDER BY id LIMIT 1")?;
                let mut rows = st.query([named.as_str()])?;
                Ok(match rows.next()? {
                    Some(r) => Some((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    None => None,
                })
            })
            .ok()
            .flatten();
        let Some((local, server_id, short, state)) = found else {
            items.push(json!({"asked": asked, "problem": NOT_IN_APP}));
            continue;
        };
        let mut item = json!({"asked": asked, "id": server_id, "short": short, "state": state_name(state)});
        match a.core.download(local, offset_min) {
            Ok(path) => {
                let path = PathBuf::from(path);
                let path = std::path::absolute(&path).unwrap_or(path);
                item["file"] = json!(path.display().to_string());
            }
            Err(why) => item["problem"] = json!(with_drive(&a.core, local, why)),
        }
        items.push(item);
    }
    Ok(json!({"items": items}))
}

/// The door's answer to `POST /work/<what>`: the status and the JSON. A good answer is 200 with the content as it is
/// (the team server's own answer where there is one: its `ok` is a count, so nothing is added to it); a refusal is
/// another status with `{ok: false, code, message, extra}`.
pub(crate) fn answer(host: &Host, what: &str, body: &[u8]) -> (u16, String) {
    let ask: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(body) {
            Ok(ask) => ask,
            Err(_) => return (400, Refusal::input(UNREADABLE).json()),
        }
    };
    let done = match what {
        "who" => Ok(who(host)),
        "refs" => refs(host, &ask),
        "generate" => generate(host, &ask),
        "retry" => retry(host, &ask),
        "cancel" => cancel(host, &ask),
        "files" => files(host, &ask),
        _ => Err(Refusal::new(404, "no_door", "There is no such door.")),
    };
    match done {
        Ok(content) => (200, content.to_string()),
        Err(refusal) => (refusal.status, refusal.json()),
    }
}
