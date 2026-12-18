//! Every command but `submit`: one short reply each (`--json` prints the server's own answer instead). Errors are one
//! line that says what to do.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use takes_app_core::check_server_url;
use takes_core::manifest::ModelView;

use crate::creds::{self, Config, Creds, Kind, TokenRef};
use crate::door::{AppDoor, DoorError};
use crate::files;
use crate::fmt::{date, date_time, field, int, one_line, pick, text, usd};
use crate::http::{Client, HttpError};
use crate::sheet::{self, Item};
use crate::submit::{reply, rejected_of, write_rejected};
use crate::Fail;

/// How often `wait` asks.
const POLL: Duration = Duration::from_secs(5);
/// A page when a command reads every row of a batch.
const PAGE: u32 = 500;

/// Short ids are lower case (`G8K3` read off a sheet is `g8k3`).
fn norm(id: &str) -> String {
    id.trim().to_ascii_lowercase()
}

fn print_json(v: &Value) {
    println!("{v}");
}

/// A 404 as "no such <what>" with where to look.
fn missing(e: HttpError, what: &str, id: &str, see: &str, origin: &str) -> Fail {
    if e.status() == 404 {
        Fail(format!("No {what} {id} of yours. See: {see}"))
    } else {
        e.fail(origin)
    }
}

/// The one line of a call through the app that did not go: the app's own sentence, or the server's refusal as
/// `missing` words it.
fn not_done(e: DoorError, what: &str, id: &str, see: &str, origin: &str) -> Fail {
    match e {
        DoorError::Server(e) => missing(e, what, id, see, origin),
        app => app.fail(origin),
    }
}

/// The app that runs on this laptop, open for the person `c` is: making happens there.
fn app_of(c: &Creds) -> Result<AppDoor, Fail> {
    AppDoor::open(c).map_err(|e| e.fail(&c.server))
}

pub struct Project {
    pub id: String,
    pub short: String,
    pub name: String,
}

fn projects_of(client: &Client) -> Result<Vec<Value>, Fail> {
    let v = client.get(&["v1", "projects"], &[]).map_err(|e| e.fail(client.origin()))?;
    Ok(v.get("projects").and_then(Value::as_array).cloned().unwrap_or_default())
}

/// A project of the caller named by its short id (`p12`), its id, or its name (any case).
pub fn find_project(client: &Client, text_in: &str) -> Result<Project, Fail> {
    let t = text_in.trim();
    let lower = t.to_lowercase();
    let list = projects_of(client)?;
    let found = list
        .iter()
        .find(|p| text(p, "short") == lower)
        .or_else(|| list.iter().find(|p| text(p, "id") == t))
        .or_else(|| list.iter().find(|p| text(p, "name").to_lowercase() == lower));
    match found {
        Some(p) => Ok(Project { id: text(p, "id").to_string(), short: text(p, "short").to_string(), name: text(p, "name").to_string() }),
        None => Err(Fail(format!("No project \"{t}\" of yours. See: takes project ls (or make it: takes project new \"{t}\")"))),
    }
}

// ---------------------------------------------------------------- sign-in

/// `takes login <server> <email>`: the password from TAKES_PASSWORD or one line on stdin; the token goes to the keychain.
pub fn login(server: &str, email: &str, json_out: bool) -> Result<i32, Fail> {
    let origin = check_server_url(server).map_err(Fail)?;
    let password = creds::password()?;
    let client = Client::new(&origin, None);
    let body = json!({"email": email.trim(), "password": password, "device": creds::device()});
    let answer = client.post(&["v1", "sessions"], &body).map_err(|e| match &e {
        HttpError::Api { message, .. } => Fail(message.clone()),
        _ => e.fail(&origin),
    })?;
    let token = answer.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()).ok_or_else(|| Fail("The server's answer has no sign-in. Is this a Takes server?".into()))?;
    let user = answer.get("user").cloned().unwrap_or(Value::Null);
    let old = creds::load();
    let mut cfg = Config {
        server: origin.clone(),
        user_id: text(&user, "id").to_string(),
        email: text(&user, "email").to_string(),
        name: text(&user, "name").to_string(),
        role: text(&user, "role").to_string(),
        agent_token: None,
    };
    if let Some(old) = old {
        if old.server == cfg.server && old.user_id == cfg.user_id {
            // the same account: an agent token made here earlier stays in use
            cfg.agent_token = old.agent_token;
        } else {
            // another account: this computer forgets the old one's tokens
            creds::delete_secret(&old, "session");
            creds::delete_secret(&old, "agent");
        }
    }
    creds::set_secret(&cfg, "session", token)?;
    creds::save(&cfg)?;
    let actor = if cfg.agent_token.is_some() { "agent" } else { "human" };
    if json_out {
        print_json(&json!({"server": cfg.server, "user": cfg.email, "role": cfg.role, "actor": actor}));
    } else {
        println!("signed in user={} role={} server={} actor={actor}", cfg.email, cfg.role, cfg.server);
        if actor == "human" {
            println!("  for Claude Code, make an agent token so its work is marked actor=agent: takes agent-token new");
        }
    }
    Ok(0)
}

/// `takes logout`: revokes this computer's agent token, ends the sign-in, and forgets both.
pub fn logout(json_out: bool) -> Result<i32, Fail> {
    if creds::load().is_none() {
        if json_out {
            print_json(&json!({"signed_out": true}));
        } else {
            println!("signed out (nothing was signed in)");
        }
        return Ok(0);
    }
    // the same steps as the app's Disconnect (Settings, Connect Claude)
    let unreached = takes_app_core::takes_signin::sign_out();
    if json_out {
        print_json(&json!({"signed_out": true, "server_not_told": unreached}));
    } else if unreached.is_empty() {
        println!("signed out");
    } else {
        println!("signed out here; the server could not be told, so revoke it there later: takes agent-token ls / revoke");
    }
    Ok(0)
}

// ---------------------------------------------------------------- reading

/// `takes status`.
pub fn status(c: &Creds, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let v = client.get(&["v1", "status"], &[]).map_err(|e| e.fail(client.origin()))?;
    if json_out {
        print_json(&v);
        return Ok(0);
    }
    let mut line = format!("user={} role={} actor={} running={} queued={}", text(&v, "email"), text(&v, "role"), text(&v, "actor"), int(&v, "running"), int(&v, "queued"));
    if let Some(today) = v.get("today_usd").and_then(Value::as_f64) {
        line.push_str(&format!(" today={} month={} held={}", usd(today), usd(v["month_usd"].as_f64().unwrap_or(0.0)), usd(v["held_usd"].as_f64().unwrap_or(0.0))));
    }
    if c.kind == Kind::Env {
        line.push_str(" token=TAKES_TOKEN");
    }
    println!("{line}");
    Ok(0)
}

fn models_of(client: &Client) -> Result<Vec<ModelView>, Fail> {
    let v = client.get(&["v1", "models"], &[]).map_err(|e| e.fail(client.origin()))?;
    serde_json::from_value(v).map_err(|_| Fail("The server's model list cannot be read.".into()))
}

/// `takes models [id]`.
pub fn models(c: &Creds, id: Option<&str>, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let list = models_of(&client)?;
    let Some(id) = id else {
        if json_out {
            print_json(&serde_json::to_value(&list).unwrap_or(Value::Null));
            return Ok(0);
        }
        if list.is_empty() {
            println!("no models are on this server yet (a manager routes them)");
        }
        for m in &list {
            let modes: Vec<&str> = m.manifest.modes.iter().map(|d| d.id.as_str()).collect();
            println!("{}  {}  modes={}", m.manifest.id, m.manifest.name, modes.join(","));
        }
        return Ok(0);
    };
    let m = list.iter().find(|m| m.manifest.id == id.trim()).ok_or_else(|| Fail(format!("No model {id} on this server. See: takes models")))?;
    if json_out {
        print_json(&serde_json::to_value(m).unwrap_or(Value::Null));
        return Ok(0);
    }
    let man = &m.manifest;
    println!("{}  {}  prompt up to {} characters", man.id, man.name, man.prompt_max_chars);
    for mode in &man.modes {
        let files: Vec<String> = mode
            .inputs
            .iter()
            .map(|role| {
                let max = man.inputs.iter().find(|i| i.role == *role).map_or(1, |i| i.max);
                let need = if mode.required.contains(role) { ", required" } else { "" };
                format!("{role} (up to {max}{need})")
            })
            .collect();
        let files = if files.is_empty() { "no files".to_string() } else { files.join(", ") };
        println!("mode {}: {files}", mode.id);
    }
    for p in man.params.iter().filter(|p| p.needs.as_ref().is_none_or(|n| m.caps.contains(n))) {
        let name = if p.id == "aspect_ratio" { "ratio (aspect_ratio)".to_string() } else { p.id.clone() };
        let values = match (&p.only, p.kind.as_str()) {
            // the managers limited it: only these values are taken
            (Some(only), _) => only.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect::<Vec<_>>().join(" "),
            (None, "int_or_auto") => format!("{}-{} or auto", p.min.unwrap_or(0), p.max.unwrap_or(0)),
            (None, "int") => format!("{}-{}", p.min.unwrap_or(0), p.max.unwrap_or(0)),
            (None, "enum") => p.options.join(" "),
            (None, "bool") => "true false".to_string(),
            (None, other) => other.to_string(),
        };
        let lock = p.lock.as_ref().map(|l| format!(" ({}: {})", l.modes.join(", "), l.value)).unwrap_or_default();
        println!("{name}: {values}, default {}{lock}", p.default);
    }
    println!("files in a manifest row: start, end, source, image(s), video(s), audio(s); paths relative to the manifest");
    Ok(0)
}

/// Makes a project named `name`, or finds the caller's project of that name: its id, and whether it was made now.
pub fn project_make(client: &Client, name: &str) -> Result<(String, bool), HttpError> {
    match client.post(&["v1", "projects"], &json!({"name": name})) {
        Ok(v) => Ok((text(&v, "id").to_string(), true)),
        Err(HttpError::Api { code, extra, .. }) if code == "name_taken" => Ok((extra.get("id").and_then(Value::as_str).unwrap_or("").to_string(), false)),
        Err(e) => Err(e),
    }
}

/// `takes project new "<name>"`: the project's short id; the same name again answers the same project.
pub fn project_new(c: &Creds, name: &str, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let (id, made) = project_make(&client, name).map_err(|e| e.fail(client.origin()))?;
    let list = projects_of(&client)?;
    let p = list.iter().find(|p| text(p, "id") == id).ok_or_else(|| Fail("The new project is not in the list yet. Run: takes project ls".into()))?;
    if json_out {
        let mut v = p.clone();
        v["made"] = json!(made);
        print_json(&v);
    } else {
        let note = if made { "" } else { " (already there)" };
        println!("{}  {}{note}", text(p, "short"), text(p, "name"));
    }
    Ok(0)
}

/// `takes project ls`.
pub fn project_ls(c: &Creds, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let v = client.get(&["v1", "projects"], &[]).map_err(|e| e.fail(client.origin()))?;
    if json_out {
        print_json(&v);
        return Ok(0);
    }
    let list = v.get("projects").and_then(Value::as_array).cloned().unwrap_or_default();
    for p in &list {
        let last = p.get("last_at").and_then(Value::as_i64).map(date).unwrap_or_else(|| "-".into());
        let archived = if p.get("archived").and_then(Value::as_bool).unwrap_or(false) { "  archived" } else { "" };
        println!("{}  {}  videos={}  last={last}{archived}", text(p, "short"), text(p, "name"), int(p, "videos"));
    }
    println!("total={}", list.len());
    Ok(0)
}

/// `takes ref add <paths...>`: each file put into the app that runs on this laptop, once (deduplicated by content).
/// The app keeps the file in its own store and tells the team server its facts and its small picture.
pub fn ref_add(c: &Creds, paths: &[PathBuf], json_out: bool) -> Result<i32, Fail> {
    let door = app_of(c)?;
    let full: Vec<String> = paths.iter().map(|p| std::path::absolute(p).unwrap_or_else(|_| p.clone()).display().to_string()).collect();
    let answer = door.call("refs", json!({"paths": full})).map_err(|e| e.fail(&c.server))?;
    let files = answer.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut failed = 0;
    for f in &files {
        match f.get("error").and_then(Value::as_str) {
            Some(why) => {
                failed += 1;
                if !json_out {
                    eprintln!("error: {}: {why}", text(f, "path"));
                }
            }
            None if !json_out => println!("{} {}{}", text(f, "ref"), text(f, "name"), if f["new"] == true { " (new)" } else { "" }),
            None => {}
        }
    }
    if json_out {
        print_json(&Value::Array(files));
    }
    Ok(i32::from(failed > 0))
}

/// The one-line counts of a batch: `b42 done=231 fail=7 running=2 spent=$166.32`.
fn batch_line(v: &Value) -> String {
    let mut line = format!("{} done={} fail={} running={}", text(v, "batch"), int(v, "done"), int(v, "failed"), int(v, "running"));
    for (k, name) in [("queued", "queued"), ("cancelled", "cancelled")] {
        let n = int(v, k);
        if n > 0 {
            line.push_str(&format!(" {name}={n}"));
        }
    }
    if let Some(spent) = v.get("spent_usd").and_then(Value::as_f64) {
        line.push_str(&format!(" spent={}", usd(spent)));
    }
    line
}

/// `takes wait <batch> [--timeout 540]`: exit 0 when nothing is left in the making, 2 when the time ran out first.
pub fn wait(c: &Creds, batch: &str, timeout_s: u64, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let id = norm(batch);
    let deadline = Instant::now() + Duration::from_secs(timeout_s);
    loop {
        let answer = client.get(&["v1", "batches", &id], &[]);
        let now = Instant::now();
        match answer {
            Ok(v) => {
                let left = int(&v, "queued") + int(&v, "running");
                if left == 0 || now >= deadline {
                    if json_out {
                        let mut v = v;
                        v["finished"] = json!(left == 0);
                        print_json(&v);
                    } else {
                        println!("{}", batch_line(&v));
                    }
                    return Ok(if left == 0 { 0 } else { 2 });
                }
            }
            // a dropped connection while waiting is waited out; anything else stops
            Err(HttpError::Offline(why)) if now < deadline => {
                let _ = why;
            }
            Err(e) => return Err(missing(e, "batch", &id, "takes ls", client.origin())),
        }
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())).max(Duration::from_millis(200)));
    }
}

/// Every row of a batch in a state (all pages).
pub fn all_rows(client: &Client, batch: &str, state: Option<&str>) -> Result<Vec<Value>, HttpError> {
    let mut rows = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let mut q: Vec<(&str, String)> = vec![("batch", batch.to_string()), ("limit", PAGE.to_string())];
        if let Some(s) = state {
            q.push(("state", s.to_string()));
        }
        if let Some(a) = &after {
            q.push(("after", a.clone()));
        }
        let v = client.get(&["v1", "generations"], &q)?;
        rows.extend(v.get("rows").and_then(Value::as_array).cloned().unwrap_or_default());
        match v.get("next").and_then(Value::as_str) {
            Some(n) => after = Some(n.to_string()),
            None => return Ok(rows),
        }
    }
}

/// What a compact row says after its state: length and size when done, the reason when failed, progress while made.
fn row_detail(r: &Value) -> String {
    match text(r, "state") {
        "done" => format!("{}s {}x{}", int(r, "duration_s"), int(r, "w"), int(r, "h")),
        "failed" => format!("{}: {}", field(r, "error_code"), one_line(&field(r, "error_reason"))),
        "queued" | "cancelled" => String::new(),
        _ => format!("{}%", int(r, "progress")),
    }
}

pub struct LsArgs<'a> {
    pub batch: Option<&'a str>,
    pub project: Option<&'a str>,
    pub state: Option<&'a str>,
    pub key: Option<&'a str>,
    pub limit: u32,
    pub after: Option<&'a str>,
    pub fields: Option<&'a str>,
}

/// `takes ls [-b <batch>] [--state fail] [--limit 50] [--after <id>]`: compact rows and a total.
pub fn ls(c: &Creds, a: &LsArgs, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let mut q: Vec<(&str, String)> = vec![("limit", a.limit.to_string())];
    if let Some(b) = a.batch {
        q.push(("batch", norm(b)));
    }
    if let Some(p) = a.project {
        q.push(("project", find_project(&client, p)?.id));
    }
    if let Some(s) = a.state {
        q.push(("state", s.to_string()));
    }
    if let Some(k) = a.key {
        q.push(("key", k.to_string()));
    }
    if let Some(after) = a.after {
        q.push(("after", norm(after)));
    }
    let v = client.get(&["v1", "generations"], &q).map_err(|e| missing(e, "batch", a.batch.unwrap_or("?"), "takes ls", client.origin()))?;
    if json_out {
        print_json(&v);
        return Ok(0);
    }
    let rows = v.get("rows").and_then(Value::as_array).cloned().unwrap_or_default();
    for r in &rows {
        match a.fields {
            Some(f) => println!("{}", pick(r, f)),
            None => {
                let key = r.get("key").and_then(Value::as_str).unwrap_or("-");
                let detail = row_detail(r);
                let sep = if detail.is_empty() { "" } else { "  " };
                println!("{}  {}  {}{sep}{detail}", text(r, "short"), one_line(key), text(r, "state"));
            }
        }
    }
    let mut footer = format!("total={} shown={}", int(&v, "total"), rows.len());
    if let Some(next) = v.get("next").and_then(Value::as_str) {
        footer.push_str(&format!(" next={next} (--after {next})"));
    }
    println!("{footer}");
    Ok(0)
}

/// `takes show <id>`: one video in full.
pub fn show(c: &Creds, id: &str, fields: Option<&str>, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let id = norm(id);
    let v = client.get(&["v1", "generations", &id], &[]).map_err(|e| missing(e, "video", &id, "takes ls -b <batch>", client.origin()))?;
    if json_out {
        print_json(&v);
        return Ok(0);
    }
    if let Some(f) = fields {
        println!("{}", pick(&v, f));
        return Ok(0);
    }
    let key = v.get("key").and_then(Value::as_str).unwrap_or("-");
    println!(
        "{}  {}  {}  (batch {}, project {}, {})",
        text(&v, "short_id"),
        one_line(key),
        text(&v, "state_name"),
        field(&v, "batch"),
        field(&v, "project"),
        text(&v, "actor")
    );
    let params = v.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
    let settings: Vec<String> = params
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "v" | "model" | "mode"))
        .map(|(k, val)| format!("{}={}", if k == "aspect_ratio" { "ratio" } else { k }, val.as_str().map(str::to_string).unwrap_or_else(|| val.to_string())))
        .collect();
    println!("model={} mode={} {} size={}x{}", text(&v, "model"), text(&v, "mode"), settings.join(" "), int(&v, "width"), int(&v, "height"));
    println!("prompt: {}", text(&v, "prompt"));
    let refs = v.get("refs").and_then(Value::as_array).cloned().unwrap_or_default();
    if !refs.is_empty() {
        let list: Vec<String> = refs.iter().map(|r| format!("{}={} (r{})", text(r, "role"), text(r, "name"), &text(r, "hash").get(..6).unwrap_or(""))).collect();
        println!("files: {}", list.join(", "));
    }
    if text(&v, "state_name") == "failed" {
        println!("error: {}: {}", field(&v, "error_code"), one_line(&field(&v, "error_reason")));
    }
    println!("made: {}  {}", date_time(int(&v, "created_at")), files_line(&v));
    Ok(0)
}

/// Where the files of a video are, in words: its full file (on the laptop that made it, and in the team's Google
/// Drive when it was sent there, with the link when it opens for anyone; an older one on the server), then what the
/// team server keeps of it.
fn files_line(v: &Value) -> String {
    let file = &v["file"];
    let mut line = match file["where"].as_str() {
        Some("laptop") => "full file: on the laptop that made it (takes pull says where)".to_string(),
        Some("server") => "full file: on the server".to_string(),
        // one that failed or was cancelled never has a file
        _ if matches!(text(v, "state_name"), "failed" | "cancelled") => "full file: none".to_string(),
        _ => "full file: none yet".to_string(),
    };
    if let Some(link) = file["drive"].as_str().filter(|l| !l.is_empty()) {
        if file["drive_open"].as_bool().unwrap_or(true) {
            line.push_str(&format!(", and in the team's Google Drive: {link}"));
        } else {
            line.push_str(", and in the team's Google Drive");
        }
    }
    let mut kept = Vec::new();
    for (k, name) in [("poster", "its small picture"), ("proxy", "a copy to play")] {
        if v.get(k).is_some_and(|x| !x.is_null()) {
            kept.push(name);
        }
    }
    if !kept.is_empty() {
        line.push_str(&format!("  the server keeps: {}", kept.join(", ")));
    }
    line
}

/// `takes sheet <batch> [--per 12] [--to <dir>]`: contact sheets of the batch's finished videos and pictures; prints
/// their paths. The frames are cut from the items' own files, and those are on the laptop that made them: the app
/// that runs on this laptop says where each one is (as for `pull`). An item whose file is not on this laptop is not
/// on the sheets, and one line says how many those are.
pub fn sheet(c: &Creds, batch: &str, per: usize, to: Option<&Path>, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let id = norm(batch);
    let door = app_of(c)?;
    let rows = all_rows(&client, &id, Some("done")).map_err(|e| missing(e, "batch", &id, "takes ls", client.origin()))?;
    let got = files::pull(&door, &rows, None).map_err(|e| e.fail(&c.server))?;
    let items: Vec<Item> = got
        .here
        .iter()
        .map(|here| {
            let row = rows.iter().find(|r| text(r, "id") == here.id).unwrap_or(&Value::Null);
            Item {
                short: here.short.clone(),
                key: one_line(&here.key),
                file: here.file.clone(),
                duration_s: int(row, "duration_s") as f64,
                w: int(row, "w").max(0) as u32,
                h: int(row, "h").max(0) as u32,
            }
        })
        .collect();
    let not_here: Vec<Value> = got.elsewhere.iter().map(|(short, why)| json!({"short": short, "why": why})).collect();
    if items.is_empty() {
        if json_out {
            print_json(&json!({"batch": id, "sheets": [], "not_on_this_laptop": not_here}));
        } else if rows.is_empty() {
            println!("{id} has no finished videos yet (takes wait {id})");
        } else {
            println!("{id}: no finished file of it is on this laptop, so there is nothing to draw (takes pull {id} says where each one is)");
        }
        return Ok(0);
    }
    let out = to.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("takes-sheets"));
    let paths = sheet::make(&id, &items, per.clamp(1, 48), &out)?;
    if json_out {
        let list: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        print_json(&json!({"batch": id, "videos": items.len(), "sheets": list, "not_on_this_laptop": not_here}));
    } else {
        for p in &paths {
            println!("{}", p.display());
        }
        if !not_here.is_empty() {
            println!("  {} not on the sheets: the file is not on this laptop (takes pull {id} says where each one is)", not_here.len());
        }
    }
    Ok(0)
}

/// `k=v` -> a JSON value: true/false, a number, else the text. `ratio` is the aspect ratio.
fn setting(kv: &str) -> Result<(String, Value), Fail> {
    let (k, v) = kv.split_once('=').ok_or_else(|| Fail(format!("--set takes key=value, e.g. --set duration=6 (not \"{kv}\")")))?;
    let k = match k.trim() {
        "ratio" | "aspect" => "aspect_ratio".to_string(),
        other => other.to_string(),
    };
    let v = v.trim();
    let value = match v {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => match v.parse::<i64>() {
            Ok(n) => json!(n),
            Err(_) => match v.parse::<f64>() {
                Ok(f) if f.is_finite() => json!(f),
                _ => json!(v),
            },
        },
    };
    Ok((k, value))
}

/// `takes retry <batch> --failed [--set k=v]... [--dry-run]`: the failed rows again as a new batch.
pub fn retry(c: &Creds, batch: &str, failed: bool, set: &[String], dry_run: bool, json_out: bool) -> Result<i32, Fail> {
    if !failed {
        return Err(Fail(format!("Say which rows to send again: takes retry {batch} --failed [--set duration=6]")));
    }
    let id = norm(batch);
    let mut settings = Map::new();
    for kv in set {
        let (k, v) = setting(kv)?;
        settings.insert(k, v);
    }
    // the app sends them, so this laptop makes them
    let door = app_of(c)?;
    let v = door.call("retry", json!({"batch": id, "set": settings, "dry_run": dry_run})).map_err(|e| not_done(e, "batch", &id, "takes ls", &c.server))?;
    if json_out {
        print_json(&v);
        return Ok(0);
    }
    let n = int(&v, "n") as usize;
    if n == 0 {
        println!("{id} has no failed videos");
        return Ok(0);
    }
    let refused = rejected_of(&v);
    let file = if refused.is_empty() { None } else { write_rejected(&std::path::absolute(format!("{id}-retry.rejected.tsv")).unwrap_or_default(), &refused)? };
    let prefix = match (v.get("batch").and_then(Value::as_str), dry_run) {
        (Some(b), false) => b.to_string(),
        (Some(b), true) => format!("dry-run {b}"),
        (None, _) => "dry-run (new batch)".to_string(),
    };
    println!(
        "{}",
        reply(&prefix, n, int(&v, "ok") as usize, int(&v, "new") as usize, v.get("est_usd").and_then(Value::as_f64), &refused, file.as_deref())
    );
    Ok(0)
}

/// `takes pull <batch> [--to <dir>]`: the finished files of a batch, copied from this laptop's project folder into
/// `dir` as `<key>.mp4`; without `--to`, where each file is. The app that runs on this laptop says where the files
/// are; a file that is on another laptop is named with where it is. Nothing is downloaded and no original is touched.
pub fn pull(c: &Creds, batch: &str, to: Option<&Path>, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let id = norm(batch);
    let door = app_of(c)?;
    let rows = all_rows(&client, &id, Some("done")).map_err(|e| missing(e, "batch", &id, "takes ls", client.origin()))?;
    let dir = to.map(|to| std::path::absolute(to).unwrap_or_else(|_| to.to_path_buf()));
    let got = files::pull(&door, &rows, dir.as_deref()).map_err(|e| e.fail(&c.server))?;
    if json_out {
        let saved: Vec<String> = got.saved.iter().map(|p| p.display().to_string()).collect();
        let here: Vec<Value> = got.here.iter().map(|h| json!({"short": h.short, "key": h.key, "file": h.file.display().to_string()})).collect();
        let elsewhere: Vec<Value> = got.elsewhere.iter().map(|(short, why)| json!({"short": short, "why": why})).collect();
        print_json(&json!({"batch": id, "dir": dir.as_ref().map(|d| d.display().to_string()), "saved": saved, "already": got.already, "failed": got.failed,
                           "on_this_laptop": here, "no_file_here": elsewhere, "not_ready": got.not_ready}));
    } else {
        match &dir {
            Some(dir) => {
                let mut line = format!("{} files -> {}", got.saved.len(), dir.display());
                if got.already > 0 {
                    line.push_str(&format!(" ({} already there)", got.already));
                }
                if !got.failed.is_empty() {
                    line.push_str(&format!(" failed={}", got.failed.len()));
                }
                println!("{line}");
            }
            None => {
                for h in &got.here {
                    println!("{}  {}  {}", h.short, if h.key.is_empty() { "-" } else { h.key.as_str() }, h.file.display());
                }
                println!("on this laptop={}", got.here.len());
            }
        }
        for f in &got.failed {
            println!("  {f}");
        }
        for (short, why) in &got.elsewhere {
            println!("  {short}  {why}");
        }
    }
    Ok(i32::from(!got.failed.is_empty()))
}

/// `takes cost --by user|project|model|provider|actor --since 7d` (manager token).
pub fn cost(c: &Creds, by: &str, since: &str, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let v = client.get(&["v1", "admin", "cost"], &[("by", by.to_string()), ("since", since.to_string())]).map_err(|e| {
        if e.code() == "forbidden" {
            Fail("Only a manager can see spending (this token's person is not a manager).".into())
        } else {
            e.fail(client.origin())
        }
    })?;
    if json_out {
        print_json(&v);
        return Ok(0);
    }
    let rows = v.get("rows").and_then(Value::as_array).cloned().unwrap_or_default();
    let width = rows.iter().map(|r| text(r, "key").chars().count()).max().unwrap_or(4).max(5);
    println!("{:width$}  {:>6}  {:>10}  by={} since={}", text(&v, "by"), "videos", "spent", text(&v, "by"), date(int(&v, "since_at")));
    for r in &rows {
        let name = text(r, "name");
        let name = if name.is_empty() { String::new() } else { format!("  {name}") };
        println!("{:width$}  {:>6}  {:>10}{name}", text(r, "key"), int(r, "videos"), usd(r["spent_usd"].as_f64().unwrap_or(0.0)));
    }
    println!(
        "{:width$}  {:>6}  {:>10}  held now={}",
        "total",
        int(&v, "videos"),
        usd(v["total_usd"].as_f64().unwrap_or(0.0)),
        usd(v["held_usd"].as_f64().unwrap_or(0.0))
    );
    Ok(0)
}

/// What a cancel reached: a batch (the server's `{batch, cancelled, left}`) or one video (its row).
pub enum Cancelled {
    Batch(Value),
    Video(Value),
}

/// Cancels a batch's queued videos (`b42`, or a batch's id) or one queued video (`g8k3`, or its id), through the app
/// that runs on this laptop (it holds what it sent). The error says which of the two refused: "batch" or "video".
pub fn cancel_on(door: &AppDoor, id: &str) -> Result<Cancelled, (DoorError, &'static str)> {
    match door.call("cancel", json!({"id": id})) {
        // the app answers the batch's counts, or the video's row
        Ok(v) if v.get("batch").is_some_and(|b| !b.is_null()) => Ok(Cancelled::Batch(v["batch"].clone())),
        Ok(v) => Ok(Cancelled::Video(v["video"].clone())),
        // the server's refusal says which of the two it was about (409 not_cancellable carries the video's state)
        Err(DoorError::Server(HttpError::Api { status, code, message, extra })) => {
            let what = if extra.get("what").and_then(Value::as_str) == Some("batch") { "batch" } else { "video" };
            Err((DoorError::Server(HttpError::Api { status, code, message, extra }), what))
        }
        Err(e) => Err((e, "video")),
    }
}

/// `takes cancel <batch|video>`: queued videos only; ones already sent run on.
pub fn cancel(c: &Creds, id: &str, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let id = norm(id);
    let door = app_of(c)?;
    match cancel_on(&door, &id) {
        Ok(Cancelled::Batch(v)) => {
            if json_out {
                print_json(&v);
            } else {
                println!("{} cancelled={} left={}", text(&v, "batch"), int(&v, "cancelled"), int(&v, "left"));
            }
            Ok(0)
        }
        Ok(Cancelled::Video(v)) => {
            if json_out {
                print_json(&v);
            } else {
                let short = v.get("short_id").and_then(Value::as_str).unwrap_or(&id);
                println!("{short} cancelled");
            }
            Ok(0)
        }
        Err((e, "batch")) => Err(not_done(e, "batch", &id, "takes ls", client.origin())),
        Err((DoorError::Server(HttpError::Api { code, message, extra, .. }), _)) if code == "not_cancellable" => {
            let line = match extra.get("state").and_then(Value::as_str) {
                Some("done" | "failed" | "cancelled") => "This video is already over.".to_string(),
                Some(_) => "This video is already being made. It cannot be stopped now.".to_string(),
                None => message,
            };
            Err(Fail(format!("{id}: {line}")))
        }
        Err((e, _)) => Err(not_done(e, "video", &id, "takes ls -b <batch>", client.origin())),
    }
}

// ---------------------------------------------------------------- agent tokens

/// `takes agent-token new [--name claude]`: made with your own sign-in and kept in the keychain; from then on this
/// computer's `takes` acts as the agent (its work is marked actor=agent). The token is never printed.
pub fn token_new(name: Option<&str>, json_out: bool) -> Result<i32, Fail> {
    let me = creds::session()?;
    let mut cfg = me.cfg.clone().ok_or_else(|| Fail(creds::NOT_SIGNED_IN.into()))?;
    let client = me.client();
    let name = name.map(str::to_string).unwrap_or_else(creds::agent_token_name);
    let v = client.post(&["v1", "agent-tokens"], &json!({"name": name})).map_err(|e| e.fail(client.origin()))?;
    let token = v.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()).ok_or_else(|| Fail("The server's answer has no token.".into()))?;
    let made = TokenRef { id: text(&v, "id").to_string(), short: text(&v, "short").to_string() };
    // a token made here before is revoked: one agent token per computer
    if let (Some(old), Ok(Some(old_token))) = (cfg.agent_token.clone(), creds::get_secret(&cfg, "agent")) {
        let _ = Client::new(&cfg.server, Some(old_token)).delete(&["v1", "agent-tokens", &old.id]);
    }
    creds::set_secret(&cfg, "agent", token)?;
    cfg.agent_token = Some(made.clone());
    creds::save(&cfg)?;
    if json_out {
        print_json(&json!({"id": made.id, "short": made.short, "name": text(&v, "name"), "stored": "keychain"}));
    } else {
        println!("{} {} stored in the keychain; takes now acts as an agent (actor=agent)", made.short, text(&v, "name"));
    }
    Ok(0)
}

/// `takes agent-token ls`.
pub fn token_ls(c: &Creds, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let v = client.get(&["v1", "agent-tokens"], &[]).map_err(|e| e.fail(client.origin()))?;
    if json_out {
        print_json(&v);
        return Ok(0);
    }
    let here = c.cfg.as_ref().and_then(|cfg| cfg.agent_token.as_ref()).map(|t| t.id.clone());
    let list = v.get("tokens").and_then(Value::as_array).cloned().unwrap_or_default();
    for t in &list {
        let mut line = format!("{}  {}  made={}", text(t, "short"), one_line(text(t, "name")), date(int(t, "created_at")));
        match t.get("last_used_at").and_then(Value::as_i64) {
            Some(u) => line.push_str(&format!(" used={}", date(u))),
            None => line.push_str(" used=never"),
        }
        if let Some(r) = t.get("revoked_at").and_then(Value::as_i64) {
            line.push_str(&format!(" revoked={}", date(r)));
        }
        if here.as_deref() == Some(text(t, "id")) {
            line.push_str("  (this computer)");
        }
        println!("{line}");
    }
    println!("total={}", list.len());
    Ok(0)
}

/// `takes agent-token revoke <t12>`: the token stops working at once; when it is this computer's, it is forgotten here
/// too (takes goes back to your own sign-in).
pub fn token_revoke(c: &Creds, id: &str, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let id = norm(id);
    client.delete(&["v1", "agent-tokens", &id]).map_err(|e| missing(e, "agent token", &id, "takes agent-token ls", client.origin()))?;
    if let Some(mut cfg) = creds::load() {
        let mine = cfg.agent_token.as_ref().is_some_and(|t| t.short == id || t.id == id);
        if mine {
            creds::delete_secret(&cfg, "agent");
            cfg.agent_token = None;
            creds::save(&cfg)?;
        }
    }
    if json_out {
        print_json(&json!({"revoked": id}));
    } else {
        println!("{id} revoked");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_line() {
        let v = json!({"batch": "b42", "done": 231, "failed": 7, "running": 2, "queued": 0, "cancelled": 0});
        assert_eq!(batch_line(&v), "b42 done=231 fail=7 running=2");
        // queued and cancelled only when there are some; spent only when the server gave it (a manager's token)
        let v = json!({"batch": "b42", "done": 1, "failed": 0, "running": 0, "queued": 3, "cancelled": 2, "spent_usd": 166.32});
        assert_eq!(batch_line(&v), "b42 done=1 fail=0 running=0 queued=3 cancelled=2 spent=$166.32");
    }

    #[test]
    fn what_a_compact_row_says_after_its_state() {
        assert_eq!(row_detail(&json!({"state": "done", "duration_s": 6, "w": 720, "h": 1280})), "6s 720x1280");
        assert_eq!(row_detail(&json!({"state": "failed", "error_code": "provider_error", "error_reason": "The provider\nfailed."})), "provider_error: The provider failed.");
        assert_eq!(row_detail(&json!({"state": "failed"})), "-: -");
        assert_eq!(row_detail(&json!({"state": "queued"})), "");
        assert_eq!(row_detail(&json!({"state": "cancelled"})), "");
        assert_eq!(row_detail(&json!({"state": "running", "progress": 40})), "40%");
        assert_eq!(row_detail(&json!({"state": "processing", "progress": 98})), "98%");
    }

    #[test]
    fn a_set_flag_is_a_setting_and_its_value() {
        let ok = |kv: &str| setting(kv).unwrap_or_else(|Fail(e)| panic!("{kv}: {e}"));
        assert_eq!(ok("duration=6"), ("duration".to_string(), json!(6)));
        assert_eq!(ok("ratio=16:9"), ("aspect_ratio".to_string(), json!("16:9")));
        assert_eq!(ok("aspect=1:1"), ("aspect_ratio".to_string(), json!("1:1")));
        assert_eq!(ok(" sound = false "), ("sound".to_string(), json!(false)));
        assert_eq!(ok("web_search=true"), ("web_search".to_string(), json!(true)));
        assert_eq!(ok("x=1.5"), ("x".to_string(), json!(1.5)));
        assert_eq!(ok("duration=auto"), ("duration".to_string(), json!("auto")));
        assert_eq!(ok("resolution=720p"), ("resolution".to_string(), json!("720p")));
        let Err(Fail(e)) = setting("duration") else { panic!("a setting without a value") };
        assert_eq!(e, "--set takes key=value, e.g. --set duration=6 (not \"duration\")");
    }

    #[test]
    fn short_ids_are_read_in_any_case_and_a_404_names_where_to_look() {
        assert_eq!(norm("  G8K3 "), "g8k3");
        let Fail(line) = missing(HttpError::Api { status: 404, code: "not_found".into(), message: "That does not exist.".into(), extra: Map::new() }, "batch", "b99", "takes ls", "http://x");
        assert_eq!(line, "No batch b99 of yours. See: takes ls");
        // anything else keeps the server's own line
        let Fail(line) = missing(HttpError::Unauthorized, "batch", "b99", "takes ls", "http://x");
        assert_eq!(line, "The sign-in has ended or the token was revoked. Run: takes login <server> <email>");
    }

    #[test]
    fn every_kind_of_failure_is_one_line_that_says_what_to_do() {
        let api = |status: u16, code: &str, message: &str| HttpError::Api { status, code: code.into(), message: message.into(), extra: Map::new() };
        let lines = [
            HttpError::Offline("connection refused".into()).line("https://takes.example.com"),
            HttpError::Unauthorized.line("https://takes.example.com"),
            api(403, "forbidden", "You are not allowed to do that.").line("o"),
            api(402, "over_limit", "You have reached your limit for today. Ask your manager.").line("o"),
            api(429, "too_many_active", "You have too many videos in the making. Wait for some to finish.").line("o"),
            api(422, "bad_since", "Use --since 7d, 24h, 4w, today, month or a date such as 2026-11-01.").line("o"),
        ];
        assert_eq!(lines[0], "Could not reach https://takes.example.com (connection refused). Check the address and the connection, then run it again.");
        assert_eq!(lines[1], "The sign-in has ended or the token was revoked. Run: takes login <server> <email>");
        assert_eq!(lines[2], "You are not allowed to do that. (a manager token is needed for this)");
        assert_eq!(lines[3], "You have reached your limit for today. Ask your manager.");
        assert_eq!(lines[4], "You have too many videos in the making. Wait for some to finish.");
        assert_eq!(lines[5], "Use --since 7d, 24h, 4w, today, month or a date such as 2026-11-01. (bad_since)");
        for l in &lines {
            assert!(!l.contains('\n'), "{l}");
        }
        assert_eq!((HttpError::Unauthorized.status(), HttpError::Offline(String::new()).code()), (401, "offline"));
    }
}
