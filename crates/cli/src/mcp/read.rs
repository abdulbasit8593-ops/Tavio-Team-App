//! The tools everyone may call that only read: the briefing, the models, the person's projects and generations, and
//! the wait. Nothing here answers a cost, a price, an API's name or a key, with one exception the contract names: the
//! briefing tells a manager the team's spend. Every row is built field by field from the server's answer, so nothing
//! the server adds later comes through by accident.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use takes_core::manifest::{InputDef, Manifest, ModeDef, ModelView, ParamDef};

use super::answer::{fit, listing, local, page_of, when, Answer, Api, Args, ToolError, ROWS_MAX};
use crate::creds::{self, Kind};
use crate::files::parallel;
use crate::fmt::text;
use crate::http::HttpError;

/// How often a wait asks the server.
const POLL: Duration = Duration::from_secs(3);
/// The longest a wait lasts: under the minute most agent programs give a tool.
const WAIT_MAX_S: i64 = 50;

// ---------------------------------------------------------------- models

/// One reference slot of a mode: what kind of file, how many, and how the prompt names them.
fn slot(input: &InputDef, mode: &ModeDef) -> Value {
    let mut row = Map::new();
    row.insert("role".into(), json!(input.role));
    row.insert("kind".into(), json!(input.kind));
    row.insert("max".into(), json!(input.max));
    row.insert("required".into(), json!(mode.required.contains(&input.role)));
    if let Some(word) = &input.mention {
        row.insert("named_in_prompt".into(), json!(format!("@{word}1, @{word}2, ... in their order")));
    }
    if let Some(needs) = &input.requires {
        row.insert("needs".into(), json!(needs));
    }
    if let Some(ms) = input.max_total_ms {
        row.insert("max_seconds_together".into(), json!(ms / 1000));
    }
    if let (Some(low), Some(high)) = (input.min_ms, input.max_ms) {
        row.insert("seconds".into(), json!({"from": low / 1000, "to": high / 1000}));
    }
    Value::Object(row)
}

/// One setting: its id, and the values it takes now (a list, or a range of whole numbers), its default, and the value
/// a mode fixes.
pub fn setting_row(p: &ParamDef) -> Value {
    let mut row = Map::new();
    row.insert("id".into(), json!(p.id));
    row.insert("label".into(), json!(p.label));
    match (&p.only, p.kind.as_str()) {
        // the managers limited it: only these values are taken
        (Some(only), _) => row.insert("values".into(), json!(only)),
        (None, "enum") => row.insert("values".into(), json!(p.options)),
        (None, "bool") => row.insert("values".into(), json!([true, false])),
        (None, kind) => {
            row.insert("from".into(), json!(p.min));
            row.insert("to".into(), json!(p.max));
            if kind == "int_or_auto" {
                row.insert("or".into(), json!("auto"))
            } else {
                None
            }
        }
    };
    if let Some(unit) = &p.unit {
        row.insert("unit".into(), json!(unit));
    }
    row.insert("default".into(), p.default.clone());
    if let Some(lock) = &p.lock {
        row.insert("fixed".into(), json!({"in_modes": lock.modes, "value": lock.value}));
    }
    Value::Object(row)
}

/// A model as an answer row. With `caps` (what the server can do for this person), a setting that needs something the
/// server lacks is left out.
pub fn model_row(m: &Manifest, caps: Option<&[String]>) -> Value {
    let modes: Vec<Value> = m
        .modes
        .iter()
        .map(|mode| {
            let slots: Vec<Value> = mode.inputs.iter().filter_map(|role| m.inputs.iter().find(|i| i.role == *role)).map(|i| slot(i, mode)).collect();
            json!({"id": mode.id, "references": slots})
        })
        .collect();
    let usable = |p: &&ParamDef| caps.is_none_or(|caps| p.needs.as_ref().is_none_or(|need| caps.contains(need)));
    let settings: Vec<Value> = m.params.iter().filter(usable).map(setting_row).collect();
    json!({"id": m.id, "name": m.name, "kind": m.kind, "prompt_max_chars": m.prompt_max_chars, "modes": modes, "settings": settings})
}

/// The models the server offers this person, as it gives them (`GET /v1/models`).
pub fn model_views(api: &Api) -> Result<Vec<ModelView>, ToolError> {
    serde_json::from_value(api.get(&["v1", "models"], &[])?).map_err(|_| local("The server's model list cannot be read."))
}

fn model_rows(api: &Api) -> Result<Vec<Value>, ToolError> {
    Ok(model_views(api)?
        .iter()
        .map(|m| {
            let mut row = model_row(&m.manifest, Some(m.caps.as_slice()));
            // a model the team makes with Google Flow: made in the person's own Chrome on this laptop, not by an API
            if m.caps.iter().any(|c| c == "google_flow") {
                row["made_with"] = json!("Google Flow");
            }
            row
        })
        .collect())
}

/// What the briefing says of Google Flow, when a model this person is offered is made with it.
fn flow_part(models: &[Value]) -> Option<Value> {
    let with: Vec<&Value> = models.iter().filter(|m| m["made_with"] == "Google Flow").map(|m| &m["id"]).collect();
    (!with.is_empty()).then(|| {
        json!({
            "models_made_with_it": with,
            "how": "These models are made with Google Flow in the person's own Chrome on this laptop, signed in to the company's Google account (one account for the whole team, so a limit or a pause there is shared), not by an API. \
                    A take of them can wait for the person: Chrome is not open, the Chrome extension is not installed, nobody is signed in to Google Flow, or \
                    Google Flow paused after a warning. The app says why on the take and on its Needs you page; Settings, Google Flow shows the state and \
                    the steps. Only the person can sign in or press Resume: tell them, and `ui_show` can open the page.",
        })
    })
}

/// `models`.
pub fn models(a: &Args) -> Answer {
    let api = Api::open()?;
    let rows = model_rows(&api)?;
    match a.text("id") {
        Some(id) => match rows.into_iter().find(|m| text(m, "id") == id) {
            Some(model) => Ok(json!({"model": model})),
            None => Err(ToolError::new("unknown_model", format!("There is no model {id} for this person."), "`models` without an id lists the models.")),
        },
        None => page_of("models", rows, a.text("cursor"), a.limit(), ROWS_MAX),
    }
}

// ---------------------------------------------------------------- projects

/// The person's projects with who made each, its members and the person's own videos by state, the newest first.
pub fn my_projects(api: &Api) -> Result<Vec<Value>, ToolError> {
    let v = api.get(&["v1", "projects"], &[("full", "true".to_string())])?;
    let mut list = v.get("projects").and_then(Value::as_array).cloned().unwrap_or_default();
    list.sort_by_key(|p| std::cmp::Reverse(p["created_at"].as_i64().unwrap_or(0)));
    Ok(list)
}

/// Every project of the team, the newest first (`GET /v1/manage/projects`; managers and the owner).
pub fn team_projects(api: &Api, owner: Option<&str>, words: Option<&str>) -> Result<Vec<Value>, ToolError> {
    let query: Vec<(&str, String)> = [("owner", owner), ("q", words)].into_iter().filter_map(|(k, v)| v.map(|v| (k, v.to_string()))).collect();
    let v = api.get(&["v1", "manage", "projects"], &query)?;
    Ok(v.get("projects").and_then(Value::as_array).cloned().unwrap_or_default())
}

/// A project as an answer row, from either list of the server.
pub fn project_row(p: &Value) -> Value {
    let mut row = Map::new();
    for key in ["id", "short", "name", "mine", "access", "archived", "owner", "members"] {
        if let Some(v) = p.get(key) {
            row.insert(key.into(), v.clone());
        }
    }
    row.insert("created_at".into(), when(&p["created_at"]));
    row.insert("last_at".into(), when(&p["last_at"]));
    row.insert("videos".into(), p["counts"].clone());
    Value::Object(row)
}

/// The one project of `list` named by its id, its short id (p12) or its exact name. A name two projects have is
/// refused with both.
pub fn pick_project<'a>(list: &'a [Value], named: &str) -> Result<&'a Value, ToolError> {
    let named = named.trim();
    let lower = named.to_lowercase();
    if let Some(p) = list.iter().find(|p| text(p, "id") == lower || text(p, "short") == lower) {
        return Ok(p);
    }
    let mut same: Vec<&Value> = list.iter().filter(|p| text(p, "name") == named).collect();
    if same.is_empty() {
        same = list.iter().filter(|p| text(p, "name").to_lowercase() == lower).collect();
    }
    match same.as_slice() {
        [one] => Ok(one),
        [] => Err(ToolError::new("no_project", format!("There is no project \"{named}\" here."), "`projects_list` shows the projects; `project_create` makes one.")),
        many => {
            let which: Vec<String> = many.iter().map(|p| format!("{} (id {}, made by {})", text(p, "short"), text(p, "id"), text(&p["owner"], "name"))).collect();
            Err(ToolError::new(
                "project_name_twice",
                format!("{} projects are named \"{named}\": {}.", many.len(), which.join(" and ")),
                "Say which one by its short id or its id.",
            ))
        }
    }
}

/// One of the person's own projects (they made it or are a member), as the server lists it.
pub fn my_project(api: &Api, named: &str) -> Result<Value, ToolError> {
    pick_project(&my_projects(api)?, named).cloned()
}

/// `projects_list`.
pub fn projects_list(a: &Args) -> Answer {
    let api = Api::open()?;
    let rows: Vec<Value> = match a.text("scope") {
        Some("all") => team_projects(&api, None, a.text("text"))?.iter().map(project_row).collect(),
        scope => {
            let words = a.text("text").map(str::to_lowercase);
            my_projects(&api)?
                .iter()
                .filter(|p| match scope {
                    Some("mine") => p["mine"] == true,
                    Some("shared") => p["mine"] == false,
                    _ => true,
                })
                .filter(|p| words.as_ref().is_none_or(|w| text(p, "name").to_lowercase().contains(w)))
                .map(project_row)
                .collect()
        }
    };
    page_of("projects", rows, a.text("cursor"), a.limit(), ROWS_MAX)
}

/// `project_get`: one of the person's projects; a manager also gets any other project of the team.
pub fn project_get(a: &Args) -> Answer {
    let api = Api::open()?;
    let named = a.text("project").ok_or_else(|| ToolError::input("`project` is empty."))?;
    match pick_project(&my_projects(&api)?, named) {
        Ok(p) => Ok(json!({"project": project_row(p), "videos_of": "this person"})),
        Err(e) if e.code == "no_project" => match team_projects(&api, None, None) {
            Ok(all) => pick_project(&all, named).map(|p| json!({"project": project_row(p), "videos_of": "everyone"})),
            Err(_) => Err(e),
        },
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------- generations

/// The error of a failed generation: its code and the server's sentence; null for one that did not fail.
fn error_of(row: &Value) -> Value {
    match row.get("error_code").filter(|c| !c.is_null()) {
        Some(code) => json!({"code": code, "reason": row["error_reason"]}),
        None => Value::Null,
    }
}

/// A generation as a row of `items_list`, from the server's row with `full=true`.
fn item_row(r: &Value) -> Value {
    let references: Vec<Value> = r["refs"].as_array().into_iter().flatten().map(|f| json!({"role": f["role"], "name": f["name"], "kind": f["kind"], "hash": f["hash"]})).collect();
    json!({
        "id": r["id"], "short": r["short"], "project": r["project"], "batch": r["batch"], "key": r["key"],
        "state": r["state"], "progress": r["progress"], "model": r["model"], "mode": r["mode"],
        "prompt": r["prompt"], "settings": r["params"], "references": references, "error": error_of(r),
        "sent_by": r["actor"], "created_at": when(&r["created_at"]),
        "duration_s": r["duration_s"], "width": r["w"], "height": r["h"],
        "removed": r["removed"].as_bool().unwrap_or(false),
    })
}

/// Where the full file of a finished generation is: `where` is `laptop` (the laptop that made it; `pull` gives it when
/// that is this one) or `server` (one from before making moved to the laptop). `in_drive`: the person also sent it to
/// the team's Google Drive; `drive_link` opens it there, and is given only when anyone who has the link can open it.
/// Null while there is no full file.
fn full_file(v: &Value) -> Value {
    let file = &v["file"];
    if file.is_null() {
        return Value::Null;
    }
    let mut out = json!({"where": file["where"], "type": file["ext"], "bytes": file["bytes"], "in_drive": false});
    if let Some(link) = file["drive"].as_str().filter(|l| !l.is_empty()) {
        out["in_drive"] = json!(true);
        if file["drive_open"].as_bool().unwrap_or(true) {
            out["drive_link"] = json!(link);
        }
    }
    out
}

/// A generation in full, from `GET /v1/generations/{id}`.
fn item_full(v: &Value) -> Value {
    let references: Vec<Value> = v["refs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            json!({"role": f["role"], "name": f["name"], "kind": f["kind"], "hash": f["hash"], "bytes": f["bytes"],
                   "width": f["width"], "height": f["height"], "duration_s": f["duration_ms"].as_i64().unwrap_or(0) / 1000})
        })
        .collect();
    let mut settings = v["params"].as_object().cloned().unwrap_or_default();
    for stored in ["v", "model", "mode"] {
        settings.remove(stored);
    }
    json!({
        "id": v["id"], "short": v["short_id"], "project": v["project"], "project_id": v["project_id"], "batch": v["batch"], "key": v["key"],
        "state": v["state_name"], "progress": v["progress"], "model": v["model"], "mode": v["mode"],
        "prompt": v["prompt"], "settings": settings, "references": references, "error": error_of(v),
        "sent_by": v["actor"], "created_at": when(&v["created_at"]),
        "duration_s": v["duration_ms"].as_i64().unwrap_or(0) / 1000, "width": v["width"], "height": v["height"], "sound": v["has_audio"],
        "files": {"original": v["original"], "proxy": !v["proxy"].is_null(), "poster": !v["poster"].is_null(), "in_the_drive_archive": v["archived"]},
        "full_file": full_file(v),
        "waiting_for_its_laptop": v["waiting"].as_bool().unwrap_or(false),
    })
}

/// One page of the person's generations as the server lists them, already cut to what fits in one answer: the rows
/// through `row`, how many match in all, and the cursor of the following page.
fn items_page(api: &Api, mut query: Vec<(&'static str, String)>, limit: usize, budget: usize, row: fn(&Value) -> Value) -> Result<(Vec<Value>, usize, Option<String>), ToolError> {
    query.push(("limit", limit.to_string()));
    let v = api.get(&["v1", "generations"], &query)?;
    let rows: Vec<Value> = v["rows"].as_array().into_iter().flatten().map(row).collect();
    let (rows, cut) = fit(rows, limit, budget);
    let next = match cut {
        // the cursor of the server is the short id of a page's last row, so a shorter page has its own
        true => rows.last().map(|r| text(r, "short").to_string()),
        false => v["next"].as_str().map(str::to_string),
    };
    Ok((rows, v["total"].as_u64().unwrap_or(0) as usize, next))
}

/// `items_list`.
pub fn items_list(a: &Args) -> Answer {
    let api = Api::open()?;
    let mut query: Vec<(&'static str, String)> = vec![("full", "true".to_string())];
    if let Some(project) = a.text("project") {
        query.push(("project", text(&my_project(&api, project)?, "id").to_string()));
    }
    for (input, name) in [("batch", "batch"), ("state", "state"), ("text", "q"), ("cursor", "after")] {
        if let Some(value) = a.text(input) {
            query.push((name, if name == "q" { value.to_string() } else { value.to_lowercase() }));
        }
    }
    if a.flag("removed") == Some(true) {
        query.push(("removed", "true".to_string()));
    }
    let (rows, total, next) = items_page(&api, query, a.limit(), ROWS_MAX, item_row)?;
    Ok(listing("items", total, rows, next))
}

/// `item_get`.
pub fn item_get(a: &Args) -> Answer {
    let api = Api::open()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?.to_lowercase();
    Ok(json!({"item": item_full(&api.get(&["v1", "generations", &id], &[])?)}))
}

// ---------------------------------------------------------------- the wait

/// A generation in a list of the wait: what it is, and its error or how far it is.
fn waited_row(r: &Value) -> Value {
    json!({"id": r["id"], "short": r["short"], "key": r["key"], "state": r["state"], "progress": r["progress"], "error": error_of(r)})
}

/// The rows of a batch in `state` that fit a part of the answer, as a list of their own (`next` goes to `items_list`
/// with the same batch and state).
fn waited_part(api: &Api, batch: &str, state: &str) -> Result<Value, ToolError> {
    let query = vec![("batch", batch.to_string()), ("state", state.to_string())];
    let (rows, total, next) = items_page(api, query, 50, 5_000, waited_row)?;
    Ok(listing("items", total, rows, next))
}

/// Waits for a batch: asks its counts until nothing is queued or running, or the time is over. A dropped connection
/// while waiting is waited out.
fn wait_batch(api: &Api, batch: &str, deadline: Instant) -> Answer {
    let started = Instant::now();
    let counts = loop {
        match api.client.get(&["v1", "batches", batch], &[]) {
            Ok(v) if v["queued"].as_i64().unwrap_or(0) + v["running"].as_i64().unwrap_or(0) == 0 || Instant::now() >= deadline => break v,
            Ok(_) => {}
            Err(HttpError::Offline(_)) if Instant::now() < deadline => {}
            Err(e) => return Err(api.refused(e)),
        }
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())).max(Duration::from_millis(200)));
    };
    let making = counts["queued"].as_i64().unwrap_or(0) + counts["running"].as_i64().unwrap_or(0);
    Ok(json!({
        "finished": making == 0,
        "waited_s": started.elapsed().as_secs(),
        "batch": {"id": counts["id"], "short": counts["batch"], "name": counts["name"], "project": counts["project"]},
        "counts": {"total": counts["n"], "queued": counts["queued"], "running": counts["running"], "done": counts["done"], "failed": counts["failed"], "cancelled": counts["cancelled"]},
        "failed": waited_part(api, batch, "failed")?,
        "being_made": waited_part(api, batch, "active")?,
        "hint": if making == 0 { "`items_list` with this batch shows every one; `pull` gives the finished files." } else { "Call `jobs_wait` again." },
    }))
}

/// Waits for a list of generations: asks each one that is not over yet, until all are or the time is over. An id that
/// is not the person's is answered under `unknown`.
fn wait_ids(api: &Api, ids: &[String], deadline: Instant) -> Answer {
    let started = Instant::now();
    let over = |row: &Value| matches!(text(row, "state"), "done" | "failed" | "cancelled");
    let mut rows: Vec<Option<Value>> = vec![None; ids.len()];
    let mut unknown: Vec<usize> = Vec::new();
    loop {
        let open: Vec<usize> = (0..ids.len()).filter(|i| !unknown.contains(i) && !rows[*i].as_ref().is_some_and(over)).collect();
        let answers = parallel(open.len(), |n| api.client.get(&["v1", "generations", &ids[open[n]]], &[]));
        for (i, answer) in open.into_iter().zip(answers) {
            match answer {
                Ok(v) => rows[i] = Some(json!({"id": v["id"], "short": v["short_id"], "key": v["key"], "state": v["state_name"], "progress": v["progress"], "error_code": v["error_code"], "error_reason": v["error_reason"]})),
                Err(e) if e.status() == 404 => unknown.push(i),
                Err(HttpError::Offline(_)) if Instant::now() < deadline => {}
                Err(e) => return Err(api.refused(e)),
            }
        }
        let left = rows.iter().enumerate().filter(|(i, r)| !unknown.contains(i) && !r.as_ref().is_some_and(over)).count();
        if left == 0 || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())).max(Duration::from_millis(200)));
    }
    let known: Vec<Value> = rows.into_iter().flatten().collect();
    let part = |states: &[&str]| -> Value {
        let list: Vec<Value> = known.iter().filter(|r| states.contains(&text(r, "state"))).map(waited_row).collect();
        listing("items", list.len(), list, None)
    };
    let being_made: Vec<Value> = known.iter().filter(|r| !over(r)).map(waited_row).collect();
    Ok(json!({
        "finished": being_made.is_empty(),
        "waited_s": started.elapsed().as_secs(),
        "done": part(&["done"]),
        "failed": part(&["failed"]),
        "cancelled": part(&["cancelled"]),
        "being_made": listing("items", being_made.len(), being_made.clone(), None),
        "unknown": unknown.iter().map(|i| ids[*i].clone()).collect::<Vec<_>>(),
        "hint": if being_made.is_empty() { "`item_get` shows one in full; `pull` gives the finished files." } else { "Call `jobs_wait` again." },
    }))
}

/// `jobs_wait`.
pub fn jobs_wait(a: &Args) -> Answer {
    let api = Api::open()?;
    let deadline = Instant::now() + Duration::from_secs(a.int("timeout_s").unwrap_or(WAIT_MAX_S).clamp(1, WAIT_MAX_S) as u64);
    let ids: Vec<String> = a.list("ids").iter().filter_map(Value::as_str).map(|id| id.trim().to_lowercase()).filter(|id| !id.is_empty()).collect();
    match (a.text("batch"), ids.is_empty()) {
        (Some(batch), true) => wait_batch(&api, &batch.to_lowercase(), deadline),
        (None, false) => wait_ids(&api, &ids, deadline),
        _ => Err(ToolError::input("Give either `batch` or `ids`.")),
    }
}

// ---------------------------------------------------------------- the briefing

/// A part of the briefing: the rows that fit `budget` characters, as a list of their own.
fn part(rows: Vec<Value>, limit: usize, budget: usize) -> Value {
    let total = rows.len();
    let (rows, more) = fit(rows, limit, budget);
    let next = more.then(|| rows.len().to_string());
    listing("items", total, rows, next)
}

/// A generation that is being made, in the briefing.
fn making_row(r: &Value) -> Value {
    json!({"id": r["id"], "short": r["short"], "project": r["project"], "batch": r["batch"], "key": r["key"], "state": r["state"],
           "progress": r["progress"], "model": r["model"], "created_at": when(&r["created_at"])})
}

/// Keeps the role in the settings file as the server has it now, so the next session lists the right tools.
fn remember_role(api: &Api, role: &str) {
    if api.creds.kind == Kind::Env {
        return;
    }
    if let Some(mut cfg) = api.creds.cfg.clone().filter(|cfg| cfg.role != role && !role.is_empty()) {
        cfg.role = role.to_string();
        let _ = creds::save(&cfg);
    }
}

/// What only a manager's briefing has: the team's spend and the invites nobody has used yet.
fn managers_part(api: &Api, status: &Value, out: &mut Value) -> Result<(), ToolError> {
    out["team_spend"] = json!({"today_usd": status["today_usd"], "this_month_usd": status["month_usd"], "held_for_videos_being_made_usd": status["held_usd"]});
    let people = api.get(&["v1", "admin", "people"], &[])?;
    let invites: Vec<Value> = people["invites"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| json!({"id": i["id"], "name": i["name"], "email": i["email"], "role": i["role"], "created_at": when(&i["created_at"]), "expires_at": when(&i["expires_at"])}))
        .collect();
    out["open_invites"] = part(invites, 20, 2_500);
    Ok(())
}

/// `briefing`.
pub fn briefing(_: &Args) -> Answer {
    let api = Api::open()?;
    let me = api.get(&["v1", "me"], &[])?;
    let status = api.get(&["v1", "status"], &[])?;
    let health = api.get(&["v1", "health"], &[])?;
    let role = text(&status, "role");
    remember_role(&api, role);
    let projects: Vec<Value> = my_projects(&api)?.iter().map(project_row).collect();
    let (making, making_total, making_next) = items_page(&api, vec![("state", "active".to_string())], 25, 3_000, making_row)?;
    let models = model_rows(&api)?;
    let google_flow = flow_part(&models);
    let mut out = json!({
        "you_act_for": {"id": me["id"], "name": me["name"], "email": me["email"], "role": role},
        "recorded_as": status["actor"],
        "agent_token": status["token"],
        "server": {"address": api.origin(), "version": health["version"]},
        "takes_version": env!("CARGO_PKG_VERSION"),
        "models": part(models.clone(), 20, 6_000),
        "newest_projects": part(projects, 10, 4_000),
        "being_made": listing("items", making_total, making, making_next),
        "cursors": "`next` of models goes to `models`, of newest_projects to `projects_list`, of being_made to `items_list` with state active.",
    });
    if let Some(flow) = google_flow {
        out["google_flow"] = flow;
    }
    if text(&status, "actor") == "human" {
        out["note"] = json!("This sign-in has no agent token, so the work is recorded as the person's own. The person can run: takes agent-token new");
    }
    if matches!(role, "manager" | "admin") {
        managers_part(&api, &status, &mut out)?;
    }
    Ok(out)
}
