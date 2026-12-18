//! The tools everyone may call that change something: a new project, reference files, requests sent to be made,
//! cancelling, sending failed ones again, getting the finished files and hiding a generation. They use the same steps
//! as the command line (`takes project new`, `ref add`, `submit`, `cancel`, `retry`, `pull`), so both meet the same
//! rules and the same refusals. No answer here carries a cost, a price, an API's name or a key: the server's estimate
//! of a batch is not passed on, to anyone.
//!
//! Making happens in the app on the person's laptop. So `refs_add`, `generate`, `cancel`, `retry_failed` and `pull`
//! ask the app that runs on this computer (`crate::door`), which sends what is asked as its own; with the app closed,
//! or signed in as someone else, they answer the one sentence that says so, and nothing is sent.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use super::answer::{advice, fit, listing, local, when, Answer, Api, Args, ToolError, PAGE_MAX, ROWS_MAX};
use super::read::{model_views, my_project, my_projects, pick_project, project_row, team_projects};
use crate::cmd::{all_rows, cancel_on, project_make, Cancelled};
use crate::door::DoorError;
use crate::files::{self, PULL_INDEX};
use crate::fmt::{iso, text};
use crate::http::HttpError;
use crate::submit::{rejected, send_rows, setting_id, Rejected, Row};

/// `project_create`.
pub fn project_create(a: &Args) -> Answer {
    let api = Api::open()?;
    let name = a.text("name").ok_or_else(|| ToolError::input("`name` is empty."))?;
    let (id, made) = project_make(&api.client, name).map_err(|e| api.refused(e))?;
    let list = my_projects(&api)?;
    let project = list.iter().find(|p| text(p, "id") == id).ok_or_else(|| local("The project is made but not in the list yet. Call `projects_list`."))?;
    Ok(json!({"made": made, "project": project_row(project)}))
}

/// The project a share names: one of the person's own lists, or (for a manager) any project of the team.
fn project_to_share(api: &Api, named: &str) -> Result<Value, ToolError> {
    match my_project(api, named) {
        Ok(p) => Ok(p),
        Err(e) if e.code == "no_project" => match team_projects(api, None, None) {
            Ok(all) => pick_project(&all, named).cloned(),
            Err(_) => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// The one person of `people` (`{id, name}` rows) named by their id or their name. A name two people have is refused
/// with both ids.
fn pick_person(people: &[Value], named: &str) -> Result<String, ToolError> {
    let named = named.trim();
    let lower = named.to_lowercase();
    if let Some(p) = people.iter().find(|p| text(p, "id") == lower) {
        return Ok(text(p, "id").to_string());
    }
    let mut same: Vec<&Value> = people.iter().filter(|p| text(p, "name") == named).collect();
    if same.is_empty() {
        same = people.iter().filter(|p| text(p, "name").to_lowercase() == lower).collect();
    }
    match same.as_slice() {
        [one] => Ok(text(one, "id").to_string()),
        [] => Err(ToolError::new("no_person", format!("There is nobody named \"{named}\" to pick here."), "Use the name exactly as the team knows it, or the person's id.")),
        many => {
            let which: Vec<String> = many.iter().map(|p| format!("{} (id {})", text(p, "name"), text(p, "id"))).collect();
            Err(ToolError::new("name_twice", format!("{} people are named \"{named}\": {}.", many.len(), which.join(" and ")), "Say which one by their id."))
        }
    }
}

/// Who has a project, from the server's answer to a share, a change or a take-back.
fn shared_with(view: &Value) -> Value {
    let members: Vec<Value> = view["members"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| json!({"id": m["id"], "name": m["name"], "access": m["access"], "made_the_project": m["owner"], "shared_by": m["added_by"], "since": when(&m["added_at"])}))
        .collect();
    json!({"project": view["project"], "made_by": view["owner"], "members": members})
}

/// `project_share`: the person joins the project with `access` (edit when left out), or their access changes.
pub fn project_share(a: &Args) -> Answer {
    let api = Api::open()?;
    let project = project_to_share(&api, a.text("project").ok_or_else(|| ToolError::input("`project` is empty."))?)?;
    let named = a.text("person").ok_or_else(|| ToolError::input("`person` is empty."))?;
    let team = api.get(&["v1", "team"], &[])?;
    let person = pick_person(team["people"].as_array().map_or(&[][..], Vec::as_slice), named)?;
    let access = a.text("access").unwrap_or("edit");
    let view = api.send("PUT", &["v1", "projects", text(&project, "id"), "members", &person], &json!({"access": access}))?;
    Ok(shared_with(&view))
}

/// `project_unshare`: the person leaves the project. They are looked up among the people who have it.
pub fn project_unshare(a: &Args) -> Answer {
    let api = Api::open()?;
    let project = project_to_share(&api, a.text("project").ok_or_else(|| ToolError::input("`project` is empty."))?)?;
    let named = a.text("person").ok_or_else(|| ToolError::input("`person` is empty."))?;
    let id = text(&project, "id");
    let now = api.get(&["v1", "projects", id, "members"], &[])?;
    let person = pick_person(now["members"].as_array().map_or(&[][..], Vec::as_slice), named)?;
    let view = api.client.delete(&["v1", "projects", id, "members", &person]).map_err(|e| api.refused(e))?;
    Ok(shared_with(&view))
}

/// `refs_add`: each file put into the app that runs on this laptop, once (by its content). The app keeps the full
/// file and tells the team server its facts and its small picture.
pub fn refs_add(a: &Args) -> Answer {
    let api = Api::open()?;
    let door = api.door()?;
    let paths: Vec<String> =
        a.list("paths").iter().filter_map(Value::as_str).map(|p| std::path::absolute(p.trim()).map_or_else(|_| p.to_string(), |full| full.display().to_string())).collect();
    let answer = door.call("refs", json!({"paths": paths})).map_err(|e| api.app_said(e))?;
    let mut failed = 0;
    let files: Vec<Value> = answer["files"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| match f["error"].as_str() {
            Some(why) => {
                failed += 1;
                json!({"path": f["path"], "error": why})
            }
            None => json!({"path": f["path"], "ref": f["ref"], "hash": f["hash"], "name": f["name"], "kind": f["kind"], "bytes": f["bytes"], "added_now": f["new"]}),
        })
        .collect();
    Ok(json!({"in_the_app": files.len() - failed, "failed": failed, "files": files}))
}

/// A batch name nobody used before, for a call that names none: every such call sends.
fn new_batch_name() -> String {
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    format!("agent {} {:03}-{}", iso(ms), ms.rem_euclid(1000), CALLS.fetch_add(1, Ordering::Relaxed) + 1)
}

/// One request of `generate` as a row of a batch. Its settings are the call's shared ones with its own on top.
fn request_row(place: usize, request: &Value, shared: Option<&Map<String, Value>>) -> Result<Row, Rejected> {
    let own = |field: &str| request.get(field).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let key = own("key").unwrap_or_else(|| format!("r{}", place + 1));
    let prompt = request.get("prompt").and_then(Value::as_str).unwrap_or("");
    if prompt.trim().is_empty() {
        return Err(rejected(&key, "prompt_empty", "Write a prompt."));
    }
    let mut params = Map::new();
    for settings in [shared, request.get("settings").and_then(Value::as_object)].into_iter().flatten() {
        for (name, value) in settings {
            params.insert(setting_id(name).to_string(), value.clone());
        }
    }
    let mut refs = Vec::new();
    for file in request.get("references").and_then(Value::as_array).into_iter().flatten() {
        let path = PathBuf::from(text(file, "path").trim());
        if !path.is_file() {
            return Err(rejected(&key, "file", format!("{}: no such file. Give the full path of a file on this computer.", path.display())));
        }
        refs.push((text(file, "role").trim().to_string(), std::path::absolute(&path).unwrap_or(path)));
    }
    Ok(Row { key, model: own("model"), mode: own("mode"), prompt: prompt.to_string(), params, refs })
}

/// A refused row: its key, the code and the sentence, and what to do next where the code has advice of its own.
fn refused_row(r: &Rejected) -> Value {
    let mut row = json!({"key": r.key, "code": r.code, "message": r.message});
    if let Some(next) = advice(&r.code) {
        row["next"] = json!(next);
    }
    row
}

/// The refused rows of a call as a list of their own; when not all fit in the answer, a note says how many are left out.
fn refused_list(refused: &[Rejected]) -> Value {
    let rows: Vec<Value> = refused.iter().map(refused_row).collect();
    let total = rows.len();
    let (rows, more) = fit(rows, PAGE_MAX, ROWS_MAX);
    let left_out = total - rows.len();
    let mut out = listing("items", total, rows, None);
    if more {
        out["note"] = json!(format!("{left_out} more were refused and do not fit in this answer. Fix these and call again with `dry_run`: it lists what is still refused."));
    }
    out
}

/// `generate`: the requests checked and sent as one batch, through the step `takes submit` uses: the app that runs on
/// this laptop sends them as its own, and this laptop makes them.
pub fn generate(a: &Args) -> Answer {
    let api = Api::open()?;
    // first of all: without the open app nothing can be made, and nothing else is asked
    let door = api.door()?;
    let project = my_project(&api, a.text("project").ok_or_else(|| ToolError::input("`project` is empty."))?)?;
    let models = model_views(&api)?;
    if models.is_empty() {
        return Err(ToolError::new("no_models", "No model can be used right now.", "A manager switches models on and gives them keys. Tell the person."));
    }
    let default_model = a.text("model").map(str::to_string).or_else(|| models.first().map(|m| m.manifest.id.clone()));
    let rows: Vec<Result<Row, Rejected>> = a.list("requests").iter().enumerate().map(|(i, r)| request_row(i, r, a.object("settings"))).collect();
    let name = a.text("batch").map_or_else(new_batch_name, str::to_string);
    let dry_run = a.flag("dry_run").unwrap_or(false);
    let sent = send_rows(&door, text(&project, "id"), &name, &models, default_model, rows, dry_run).map_err(|e| api.app_said(e))?;
    let hint = match (dry_run, &sent.batch) {
        (true, _) => "Nothing was sent. Call `generate` again without `dry_run` to send.",
        (false, Some(_)) => "The app on this laptop makes them now, and the person sees them in the project. `jobs_wait` with this batch waits for them; `items_list` with this batch shows each one.",
        (false, None) => "Nothing was sent: every request was refused.",
    };
    Ok(json!({
        "dry_run": dry_run,
        "batch": sent.batch,
        "batch_name": name,
        "project": {"id": project["id"], "short": project["short"], "name": project["name"]},
        "requested": sent.total,
        "accepted": sent.ok,
        "new": sent.new,
        "rejected": refused_list(&sent.refused),
        "hint": hint,
    }))
}

/// `cancel`: a batch's queued generations, or one queued generation, through the app (it holds what it sent).
pub fn cancel(a: &Args) -> Answer {
    let api = Api::open()?;
    let door = api.door()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?.to_lowercase();
    match cancel_on(&door, &id) {
        Ok(Cancelled::Batch(v)) => Ok(json!({"batch": v["batch"], "cancelled": v["cancelled"], "still_being_made": v["left"]})),
        Ok(Cancelled::Video(v)) => Ok(json!({"item": {"id": v["id"], "short": v["short_id"], "state": "cancelled"}})),
        // the server's sentence, and what its state means for the person
        Err((DoorError::Server(HttpError::Api { code, message, extra, .. }), _)) if code == "not_cancellable" => {
            let next = match extra.get("state").and_then(Value::as_str) {
                Some(state @ ("done" | "failed" | "cancelled")) => format!("It is already over ({state}); there is nothing to cancel."),
                _ => "It was already sent to be made and runs on; it cannot be stopped now. `jobs_wait` waits for it.".to_string(),
            };
            Err(ToolError::new(&code, message, next))
        }
        Err((e, _)) => Err(api.app_said(e)),
    }
}

/// `retry_failed`: a batch's failed generations again, as a new batch that the app on this laptop sends and makes.
pub fn retry_failed(a: &Args) -> Answer {
    let api = Api::open()?;
    let door = api.door()?;
    let batch = a.text("batch").ok_or_else(|| ToolError::input("`batch` is empty."))?.to_lowercase();
    let set: Map<String, Value> = a.object("settings").into_iter().flatten().map(|(name, value)| (setting_id(name).to_string(), value.clone())).collect();
    let dry_run = a.flag("dry_run").unwrap_or(false);
    let v = door.call("retry", json!({"batch": batch, "set": set, "dry_run": dry_run})).map_err(|e| api.app_said(e))?;
    let refused = crate::submit::rejected_of(&v);
    let mut out = json!({
        "dry_run": dry_run,
        "from_batch": batch,
        "batch": v["batch"],
        "batch_name": v["name"],
        "requested": v["n"],
        "accepted": v["ok"],
        "new": v["new"],
        "rejected": refused_list(&refused),
    });
    if v["n"].as_u64() == Some(0) {
        out["note"] = json!("That batch has no failed generations.");
    }
    Ok(out)
}

/// The generations of `ids` as the rows a pull takes (`id`, `short`, `key`). One that is not the person's own keeps
/// the id as it was asked: the app may still know it, from a project that was shared with the person.
fn rows_of_ids(api: &Api, ids: &[String]) -> Result<Vec<Value>, ToolError> {
    let mut rows = Vec::new();
    for id in ids {
        match api.client.get(&["v1", "generations", id], &[]) {
            Ok(v) => rows.push(json!({"id": v["id"], "short": v["short_id"], "key": v["key"]})),
            Err(e) if e.status() == 404 => rows.push(json!({"id": id})),
            Err(e) => return Err(api.refused(e)),
        }
    }
    Ok(rows)
}

/// `pull`: the finished files of a batch or of a list of generations. They are on this laptop already (the app made
/// them into the project's folder): with `to` they are copied into that folder, without it the answer says where each
/// one is. A file that is on another laptop is answered with where it is.
pub fn pull(a: &Args) -> Answer {
    let api = Api::open()?;
    let door = api.door()?;
    let dir = a.text("to").map(|to| std::path::absolute(to).unwrap_or_else(|_| PathBuf::from(to)));
    let ids: Vec<String> = a.list("ids").iter().filter_map(Value::as_str).map(|id| id.trim().to_lowercase()).filter(|id| !id.is_empty()).collect();
    let rows = match (a.text("batch"), ids.is_empty()) {
        (Some(batch), true) => all_rows(&api.client, &batch.to_lowercase(), Some("done")).map_err(|e| api.refused(e))?,
        (None, false) => rows_of_ids(&api, &ids)?,
        _ => return Err(ToolError::input("Give either `batch` or `ids`.")),
    };
    let got = files::pull(&door, &rows, dir.as_deref()).map_err(|e| api.app_said(e))?;
    let mut notes: Vec<&str> = Vec::new();
    let elsewhere: Vec<Value> = got.elsewhere.iter().map(|(short, why)| json!({"short": short, "why": why})).collect();
    let (elsewhere, cut) = fit(elsewhere, usize::MAX, 3_000);
    if cut {
        notes.push("Not every item without a file here fits in this answer; call `pull` with fewer `ids` to read the rest.");
    }
    let (not_ready, cut) = fit(got.not_ready.iter().map(|id| json!(id)).collect(), usize::MAX, 2_000);
    if cut {
        notes.push("Not every unfinished item fits in this answer; `items_list` with `state` active shows them all.");
    }
    let mut out = json!({
        "folder": dir.as_ref().map(|d| d.display().to_string()),
        "saved": got.saved.len(),
        "already_there": got.already,
        "failed": got.failed,
        "not_ready": not_ready,
        "on_this_laptop": got.here.len(),
        "no_file_here": elsewhere,
    });
    match &dir {
        Some(dir) => {
            let names: Vec<Value> = got.saved.iter().filter_map(|p| p.file_name()).map(|n| json!(n.to_string_lossy())).collect();
            let (listed, cut) = fit(names, usize::MAX, ROWS_MAX / 2);
            if cut {
                notes.push("Not every file name fits in this answer; the index file in the folder lists them all.");
            }
            out["index"] = json!(dir.join(PULL_INDEX).display().to_string());
            out["files"] = json!(listed);
        }
        None => {
            // nothing was copied: where each item's own file is, in its project's folder
            let files: Vec<Value> = got.here.iter().map(|h| json!({"id": h.id, "short": h.short, "key": h.key, "file": h.file.display().to_string()})).collect();
            let (listed, cut) = fit(files, usize::MAX, ROWS_MAX / 2);
            if cut {
                notes.push("Not every file fits in this answer; call `pull` with fewer `ids`, or with `to` to copy them all into one folder.");
            }
            out["where"] = json!(listed);
            out["hint"] = json!("Nothing was copied. These are the items' own files in their project folders: read them, never move or change them. Give `to` to get copies.");
        }
    }
    if !notes.is_empty() {
        out["note"] = json!(notes.join(" "));
    }
    Ok(out)
}

/// `item_remove`: the server hides the generation from the person's lists and keeps the record.
pub fn item_remove(a: &Args) -> Answer {
    let api = Api::open()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?.to_lowercase();
    let v = api.send("POST", &["v1", "generations", &id, "remove"], &json!({}))?;
    Ok(json!({"item": {"id": v["id"], "short": v["short"], "removed_at": when(&v["removed_at"])}}))
}

/// `item_restore`: the server puts a removed generation back into the person's gallery.
pub fn item_restore(a: &Args) -> Answer {
    let api = Api::open()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?.to_lowercase();
    let v = api.send("POST", &["v1", "generations", &id, "restore"], &json!({}))?;
    Ok(json!({"item": {"id": v["id"], "short": v["short"], "removed": !v["removed_at"].is_null()}}))
}
