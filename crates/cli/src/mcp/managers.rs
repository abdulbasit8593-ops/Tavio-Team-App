//! The tools for managers and the owner: models and the keys that serve them, the keys themselves, people and
//! invites, every project, the whole history and the spend. The server refuses an editor's sign-in on every route used
//! here (403), so an editor's agent gets the server's own sentence. These answers name APIs, keys (by label and last
//! four characters, never the key) and money: they are for managers only.

use serde_json::{json, Map, Value};
use takes_core::manifest::Manifest;

use super::answer::{fit, listing, page_of, plain, when, Answer, Api, Args, ToolError, ROWS_MAX};
use super::read::{pick_project, project_row, setting_row, team_projects};
use crate::fmt::text;
use crate::manage::{change_model, managed, set_routes};

// ---------------------------------------------------------------- models

/// A model as managers get it: its switch, the limit on its settings, every setting with all its values, and its keys
/// in order.
fn managed_row(m: &Value) -> Value {
    let settings: Vec<Value> = serde_json::from_value::<Manifest>(m["manifest"].clone()).map(|manifest| manifest.params.iter().map(setting_row).collect()).unwrap_or_default();
    let keys: Vec<Value> = m["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            json!({"place": r["priority"].as_i64().unwrap_or(0) + 1, "id": r["account_id"], "label": r["label"], "api": r["provider"],
                   "on_for_this_model": r["enabled"], "key_on": r["account_enabled"], "in_hand_now": r["in_flight"]})
        })
        .collect();
    let mut row = short_row(m);
    if let Some(map) = row.as_object_mut() {
        map.insert("allowed".into(), m["allowed"].clone());
        map.insert("settings".into(), Value::Array(settings));
        map.insert("keys".into(), Value::Array(keys));
        map.insert("prices".into(), m["prices"].as_array().map(|list| list.iter().map(price_row).collect()).unwrap_or_default());
        map.insert("ways_left_out".into(), m["left_out"].clone());
        map.insert("google_flow".into(), flow_row(m));
    }
    row
}

/// A time the server gives in seconds since 1970, as the answers write times.
fn when_s(seconds: &Value) -> Value {
    when(&seconds.as_i64().map_or(Value::Null, |s| json!(s * 1000)))
}

/// A model's price on one API, for managers: US dollars by the API's own tier names (`*`: one price for everything).
fn price_row(p: &Value) -> Value {
    json!({"api": p["provider"], "per": if p["unit"] == "per_image" { "picture" } else { "second" }, "usd": p["rates"], "usd_with_video_input": p["input"],
           "offered": p["offered"], "from_the_apis_list": p["from_list"]})
}

/// The ways of making a model has, in plain words, read from its manifest.
fn ways(m: &Value) -> Vec<String> {
    let modes = m["manifest"]["modes"].as_array().cloned().unwrap_or_default();
    let has_text = modes.iter().any(|d| d["id"] == "text");
    modes
        .iter()
        .map(|d| match (d["label"].as_str(), d["id"].as_str().unwrap_or("")) {
            (Some(label), id) if !(id == "refs" && has_text) => label.to_lowercase(),
            (_, "text") => "prompt only".to_string(),
            (_, "refs") => "prompt and references".to_string(),
            (_, "frames") => if d["inputs"].as_array().is_some_and(|i| i.iter().any(|r| r == "end")) { "start and end frame" } else { "start frame" }.to_string(),
            (_, "edit") => "edit a video".to_string(),
            (_, other) => other.to_string(),
        })
        .collect()
}

/// A model in one short row, for the long list: what it is, whether it is on and can be used, what it can do, its
/// lowest price and how many keys serve it. `manage_models_get` with its `id` gives everything.
fn short_row(m: &Value) -> Value {
    let lowest = m["prices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["offered"] != false)
        .flat_map(|p| p["rates"].as_object().into_iter().flat_map(|r| r.values().filter_map(Value::as_f64)).map(move |usd| (usd, p["unit"] == "per_image")))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let keys_on = m["routes"].as_array().map_or(0, |r| r.iter().filter(|x| x["enabled"] == true && x["account_enabled"] == true).count());
    json!({
        "id": m["id"], "label": m["label"], "kind": m["kind"], "maker": m["maker"], "enabled": m["enabled"],
        "can_be_used": m["unusable"].is_null() && m["offered"] != false,
        "why_not": if m["offered"] == false { json!("No API offers this model any more.") } else { m["unusable"].clone() },
        "arrived": when_s(&m["arrived_at"]),
        "ways": ways(m),
        "price_from_usd": lowest.map(|(usd, _)| usd),
        "price_per": lowest.map(|(_, picture)| if picture { "picture" } else { "second" }),
        "keys_on": keys_on,
        // only a model Google Flow can make has the choice: `api` or `google_flow` (null: always its API)
        "made_with": if m["flow"].is_null() { Value::Null } else if m["made_with"] == "flow" { json!("google_flow") } else { json!("api") },
    })
}

/// What Google Flow means for one model, in full: its name there, whether it is made with it now, and the notes.
fn flow_row(m: &Value) -> Value {
    if m["flow"].is_null() {
        return json!({"can_make_it": false, "note": "Google Flow has no such model: it is always made with its API."});
    }
    json!({
        "can_make_it": true,
        "name_on_google_flow": m["flow"]["name"],
        "set_to_google_flow": m["made_with"] == "flow",
        "made_with_google_flow_now": m["on_flow"],
        "uses_the_google_accounts_credits": m["flow"]["costs_credits"],
        "note": m["flow"]["note"],
        "how": "Made with Google Flow, a take is made in each person's own Chrome on their own laptop, signed in to the company's one Google account (its limits and pauses are shared by the whole team): no key, a cost of 0 in dollars, and the settings Google Flow offers. Every Veo model is made as Veo 3.1 - Lite [Lower Priority] there. It counts only while the team's Google Flow option is on (`manage_keys_list` shows it, `manage_key_set` with key \"Google Flow\" switches it).",
    })
}

/// `manage_models_get`. With `id`: one model, with everything. Without: the list in short rows, narrowed by `kind`
/// (video or image), `show` (on, off, new, cannot) and `q` (words in the name, the id or the maker). `new`: arrived
/// since the person last looked at the Models and APIs page.
pub fn models_get(a: &Args) -> Answer {
    let api = Api::open()?;
    let (whole, list) = managed(&api.client).map_err(|e| api.refused(e))?;
    if let Some(id) = a.text("id") {
        return match list.iter().find(|m| text(m, "id") == id) {
            Some(model) => Ok(json!({"model": managed_row(model)})),
            None => Err(ToolError::new("unknown_model", format!("There is no model {id} on this server."), "`manage_models_get` without an id lists the models.")),
        };
    }
    let seen = whole["seen_at"].as_i64().unwrap_or(0);
    let kind = a.text("kind").map(str::to_lowercase);
    let show = a.text("show").map(str::to_lowercase);
    if let Some(s) = show.as_deref().filter(|s| !matches!(*s, "all" | "on" | "off" | "new" | "cannot")) {
        return Err(ToolError::input(format!("`show` is one of all, on, off, new, cannot; not {s}.")));
    }
    let q = a.text("q").map(str::to_lowercase).unwrap_or_default();
    let rows: Vec<Value> = list
        .iter()
        .filter(|m| kind.as_deref().is_none_or(|k| text(m, "kind") == k || (k == "picture" && text(m, "kind") == "image")))
        .filter(|m| q.is_empty() || format!("{} {} {}", text(m, "label"), text(m, "id"), text(m, "maker")).to_lowercase().contains(&q))
        .filter(|m| {
            let usable = m["unusable"].is_null() && m["offered"] != false;
            match show.as_deref() {
                Some("on") => m["enabled"] == true,
                Some("off") => m["enabled"] != true && usable,
                Some("new") => m["source"] == "catalogue" && m["arrived_at"].as_i64().unwrap_or(0) > seen,
                Some("cannot") => !usable,
                _ => true,
            }
        })
        .map(short_row)
        .collect();
    let mut out = page_of("models", rows, a.text("cursor"), a.limit(), ROWS_MAX)?;
    out["list_last_read"] = when_s(&whole["refresh"]["at"]);
    out["list_last_read_found"] = whole["refresh"]["summary"].clone();
    Ok(out)
}

/// `manage_models_refresh`: the team server reads the APIs' own lists of models again (free; nothing is made).
pub fn models_refresh(_a: &Args) -> Answer {
    let api = Api::open()?;
    let v = api.client.send("POST", &["v1", "manage", "models", "refresh"], &json!({}), std::time::Duration::from_secs(240)).map_err(|e| api.refused(e))?;
    Ok(json!({"read_at": when_s(&v["refresh"]["at"]), "worked": v["refresh"]["ok"], "found": v["refresh"]["summary"]}))
}

/// `manage_model_set`: the switch and the allowed settings of a model, through the step `takes manage model` uses.
pub fn model_set(a: &Args) -> Answer {
    let api = Api::open()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?;
    let mut allow: Vec<(String, Option<Vec<String>>)> = Vec::new();
    for (setting, values) in a.object("allow").into_iter().flatten() {
        match values {
            Value::Null => allow.push((setting.clone(), None)),
            Value::Array(list) => allow.push((setting.clone(), (!list.is_empty()).then(|| list.iter().map(plain).collect()))),
            _ => return Err(ToolError::input(format!("`allow.{setting}` must be a list of values, or null to allow everything."))),
        }
    }
    let enabled = a.flag("enabled");
    let made_with = match a.text("made_with").map(|w| w.trim().to_lowercase().replace([' ', '-'], "_")) {
        None => None,
        Some(w) if w == "google_flow" || w == "flow" => Some("flow"),
        Some(w) if w == "api" => Some("api"),
        Some(w) => return Err(ToolError::input(format!("`made_with` is google_flow or api; not {w}."))),
    };
    if enabled.is_none() && allow.is_empty() && made_with.is_none() {
        return Err(ToolError::input("Say what to change: `enabled`, `allow`, `made_with`, or several of them."));
    }
    let mut model = change_model(&api.client, id, &allow, enabled).map_err(|e| api.stopped(e))?;
    if let Some(with) = made_with {
        model = api.send("PATCH", &["v1", "manage", "models", id.trim()], &json!({"made_with": with}))?;
    }
    Ok(json!({"model": managed_row(&model)}))
}

/// `manage_routes_set`: the keys of a model in order, through the step `takes manage routes` uses.
pub fn routes_set(a: &Args) -> Answer {
    let api = Api::open()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?;
    let keys: Vec<String> = a.list("keys").iter().filter_map(Value::as_str).map(str::to_string).collect();
    let model = set_routes(&api.client, id, &keys).map_err(|e| api.stopped(e))?;
    Ok(json!({"model": managed_row(&model)}))
}

// ---------------------------------------------------------------- keys

/// The four figures of spend the server gives a key or a person.
fn spend_into(row: &mut Map<String, Value>, from: &Value) {
    for figure in ["spent_today_usd", "spent_week_usd", "spent_month_usd", "spent_total_usd"] {
        row.insert(figure.into(), from[figure].clone());
    }
}

/// A key as managers get it: never the key, only its last four characters.
fn key_row(k: &Value) -> Value {
    let mut row = Map::new();
    for (name, from) in [("id", "id"), ("label", "label"), ("api", "provider"), ("last_four", "key_last4"), ("enabled", "enabled"), ("is_default", "is_default"),
                         ("people_on_it", "people"), ("in_hand_now", "in_flight"), ("last_trouble", "last_fault"), ("balance_usd", "balance_usd")] {
        row.insert(name.into(), k[from].clone());
    }
    row.insert("balance_read_at".into(), when(&k["balance_at"]));
    spend_into(&mut row, k);
    Value::Object(row)
}

fn all_keys(api: &Api) -> Result<Vec<Value>, ToolError> {
    Ok(api.get(&["v1", "admin", "keys"], &[])?.get("keys").and_then(Value::as_array).cloned().unwrap_or_default())
}

/// The one of `list` named by its id, or by `field` (a label, an email, a name): exactly as written first, then in any
/// case. None, or more than one, is refused with what there is.
fn pick<'a>(list: &'a [Value], named: &str, fields: &[&str], what: &str) -> Result<&'a Value, ToolError> {
    let named = named.trim();
    if let Some(found) = list.iter().find(|v| text(v, "id") == named.to_lowercase()) {
        return Ok(found);
    }
    let mut same: Vec<&Value> = list.iter().filter(|v| fields.iter().any(|f| text(v, f) == named)).collect();
    if same.is_empty() {
        same = list.iter().filter(|v| fields.iter().any(|f| text(v, f).to_lowercase() == named.to_lowercase())).collect();
    }
    let shown = |v: &&Value| format!("\"{}\" (id {})", text(v, fields[0]), text(v, "id"));
    match same.as_slice() {
        [one] => Ok(one),
        [] => {
            let known: Vec<String> = list.iter().map(|v| format!("\"{}\"", text(v, fields[0]))).collect();
            Err(ToolError::new("not_found", format!("There is no {what} \"{named}\". There {}: {}.", if known.len() == 1 { "is" } else { "are" }, if known.is_empty() { "none yet".to_string() } else { known.join(", ") }), "Use an id or a name of the list."))
        }
        many => Err(ToolError::new("name_twice", format!("\"{named}\" fits {} of them: {}.", many.len(), many.iter().map(shown).collect::<Vec<_>>().join(" and ")), "Say which one by its id.")),
    }
}

/// The team's Google Flow option as managers get it: no key, no balance, no price.
fn flow_option(f: &Value) -> Value {
    json!({
        "enabled": f["enabled"] == true,
        "models_set_to_it": f["models"],
        "takes_in_hand_now": f["in_hand"],
        "what": "A way of making without a key: some models (Omni 1.1 Flash, the Nano Banana models, Veo 3.1) can be made with Google Flow in each person's own Chrome, signed in to the company's one Google account. A cost of 0 in dollars is recorded; Google Flow uses that account's credits and daily limits, which the whole team shares. Switching it off sends its models back to the paid API: every take then costs money. `manage_key_set` with key \"Google Flow\" switches it; `manage_model_set` with `made_with` sets a model.",
    })
}

/// `manage_keys_list`.
pub fn keys_list(a: &Args) -> Answer {
    let api = Api::open()?;
    let all = api.get(&["v1", "admin", "keys"], &[])?;
    let keys: Vec<Value> = all.get("keys").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out = page_of("keys", keys.iter().map(key_row).collect(), a.text("cursor"), a.limit(), ROWS_MAX)?;
    if !all["flow"].is_null() {
        out["google_flow"] = flow_option(&all["flow"]);
    }
    Ok(out)
}

/// `manage_key_set`: a key switched on or off, or made the default.
pub fn key_set(a: &Args) -> Answer {
    let api = Api::open()?;
    let mut body = Map::new();
    if let Some(on) = a.flag("enabled") {
        body.insert("enabled".into(), json!(on));
    }
    if a.flag("make_default") == Some(true) {
        body.insert("default".into(), json!(true));
    }
    if body.is_empty() {
        return Err(ToolError::input("Say what to change: `enabled`, or `make_default` true."));
    }
    let named = a.text("key").ok_or_else(|| ToolError::input("`key` is empty."))?;
    // the team's Google Flow option is no key, but it is switched here, beside the keys
    if named.trim().eq_ignore_ascii_case("google flow") {
        let Some(on) = a.flag("enabled") else { return Err(ToolError::input("Google Flow can only be switched: say `enabled` true or false.")) };
        let flow = api.send("PUT", &["v1", "admin", "flow"], &json!({"enabled": on}))?;
        return Ok(json!({"google_flow": flow_option(&flow)}));
    }
    let keys = all_keys(&api)?;
    let key = pick(&keys, named, &["label"], "key")?;
    let changed = api.send("PATCH", &["v1", "admin", "keys", text(key, "id")], &Value::Object(body))?;
    Ok(json!({"key": key_row(&changed)}))
}

// ---------------------------------------------------------------- people

/// A person as managers get them.
fn person_row(p: &Value) -> Value {
    let mut row = Map::new();
    for field in ["id", "name", "email", "role"] {
        row.insert(field.into(), p[field].clone());
    }
    row.insert("status".into(), json!(if p["disabled"] == true { "off" } else { "on" }));
    row.insert("key".into(), if p["key_id"].is_null() { json!("the team's default") } else { json!({"id": p["key_id"], "label": p["key_label"]}) });
    row.insert("videos_today".into(), p["videos_today"].clone());
    row.insert("videos_in_all".into(), p["videos_total"].clone());
    spend_into(&mut row, p);
    row.insert("last_active_at".into(), when(&p["last_active_at"]));
    // a reset link a manager made for the person that nobody has used yet (never the link itself)
    row.insert("reset_link_open_until".into(), when(&p["reset_link"]["expires_at"]));
    Value::Object(row)
}

/// `manage_people_list`: the people a page at a time; the team's spend and the open invites with the first page.
pub fn people_list(a: &Args) -> Answer {
    let api = Api::open()?;
    let v = api.get(&["v1", "admin", "people"], &[])?;
    let people: Vec<Value> = v["people"].as_array().into_iter().flatten().map(person_row).collect();
    let mut out = page_of("people", people, a.text("cursor"), a.limit(), 11_000)?;
    if a.text("cursor").is_none() {
        let invites: Vec<Value> = v["invites"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| json!({"id": i["id"], "name": i["name"], "email": i["email"], "role": i["role"], "created_at": when(&i["created_at"]), "expires_at": when(&i["expires_at"])}))
            .collect();
        let total = invites.len();
        let (invites, more) = fit(invites, 50, 4_000);
        out["open_invites"] = listing("items", total, invites, None);
        if more {
            out["open_invites"]["note"] = json!("Not every open invite fits in this answer; the app's People page shows them all.");
        }
        out["team_spend"] = v["team"].clone();
    }
    Ok(out)
}

/// `manage_person_set`: a person put on a key, or switched off or on.
pub fn person_set(a: &Args) -> Answer {
    let api = Api::open()?;
    let mut body = Map::new();
    if a.has("key") {
        let key_id = match a.text("key") {
            Some(named) => json!(text(pick(&all_keys(&api)?, named, &["label"], "key")?, "id")),
            None => Value::Null,
        };
        body.insert("key_id".into(), key_id);
    }
    if let Some(off) = a.flag("disabled") {
        body.insert("disabled".into(), json!(off));
    }
    if body.is_empty() {
        return Err(ToolError::input("Say what to change: `key` or `disabled`."));
    }
    let people = api.get(&["v1", "admin", "people"], &[])?.get("people").and_then(Value::as_array).cloned().unwrap_or_default();
    let person = pick(&people, a.text("person").ok_or_else(|| ToolError::input("`person` is empty."))?, &["name", "email"], "person")?;
    let changed = api.send("PATCH", &["v1", "admin", "people", text(person, "id")], &Value::Object(body))?;
    Ok(json!({"person": person_row(&changed)}))
}

/// `manage_invite`: makes the invite; the message holds the person's own link and is for the manager to pass on.
pub fn invite(a: &Args) -> Answer {
    let api = Api::open()?;
    let (name, email, role) = (a.text("name").unwrap_or(""), a.text("email").unwrap_or(""), a.text("role").unwrap_or("editor"));
    let v = api.send("POST", &["v1", "admin", "invites"], &json!({"name": name, "email": email, "role": role}))?;
    Ok(json!({
        "invite": {"id": v["id"], "name": name, "email": email, "role": role, "expires_at": when(&v["expires_at"])},
        "message_to_send": v["message"],
        "download_page": v["download_url"],
        "hint": "Nothing was sent. Give the message to the manager to pass on to the person; the link in it is for that person only.",
    }))
}

/// `manage_reset_link`: makes a reset link for a person; the message holds their own link and is for the manager to
/// pass on.
pub fn reset_link(a: &Args) -> Answer {
    let api = Api::open()?;
    let people = api.get(&["v1", "admin", "people"], &[])?.get("people").and_then(Value::as_array).cloned().unwrap_or_default();
    let person = pick(&people, a.text("person").ok_or_else(|| ToolError::input("`person` is empty."))?, &["name", "email"], "person")?;
    let v = api.send("POST", &["v1", "admin", "people", text(person, "id"), "reset-link"], &json!({}))?;
    Ok(json!({
        "reset_link": {"id": v["id"], "person": v["person"], "expires_at": when(&v["expires_at"])},
        "message_to_send": v["message"],
        "hint": "Nothing was sent. Give the message to the manager to pass on to the person; the link in it is for that person only. It works once, within 24 hours, and an older reset link of the person no longer works.",
    }))
}

// ---------------------------------------------------------------- projects, history, spend

/// `manage_projects`.
pub fn projects(a: &Args) -> Answer {
    let api = Api::open()?;
    let rows: Vec<Value> = team_projects(&api, a.text("owner"), a.text("text"))?.iter().map(project_row).collect();
    page_of("projects", rows, a.text("cursor"), a.limit(), ROWS_MAX)
}

/// A generation of the history as managers get it.
fn history_row(r: &Value) -> Value {
    let mut settings = r["params"].as_object().cloned().unwrap_or_default();
    for stored in ["v", "model", "mode"] {
        settings.remove(stored);
    }
    let error = match r["error_code"].is_null() {
        true => Value::Null,
        false => json!({"code": r["error_code"], "reason": r["error_reason"], "the_apis_own_words": r["error_detail"]}),
    };
    json!({
        "id": r["id"], "short": r["short"], "person": r["user"], "sent_by": r["actor"], "project": r["project"],
        "model": r["model"], "mode": r["mode"], "ran_on": {"api": r["provider"], "key": r["account"]},
        "prompt": r["prompt"], "settings": settings, "references": r["refs"],
        "state": r["state"], "progress": r["progress"], "error": error, "cost_usd": r["cost_usd"],
        "created_at": when(&r["created_at"]), "finished_at": when(&r["finished_at"]), "removed_at": when(&r["removed_at"]),
        "width": r["width"], "height": r["height"], "duration_s": r["duration_ms"].as_i64().unwrap_or(0) / 1000,
    })
}

/// The id of the project a manager named: an id or a short id goes to the server as it is, a name is looked up among
/// every project of the team.
fn team_project_id(api: &Api, named: &str) -> Result<String, ToolError> {
    let short = named.len() > 1 && named.starts_with(['p', 'P']) && named[1..].chars().all(|c| c.is_ascii_alphanumeric());
    let id = named.len() == 36 && named.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    let all = team_projects(api, None, None)?;
    match pick_project(&all, named) {
        Ok(p) => Ok(text(p, "id").to_string()),
        // not in the list any more, but written like an id: the server says whether it exists
        Err(_) if short || id => Ok(named.to_lowercase()),
        Err(e) => Err(e),
    }
}

/// `manage_history`.
pub fn history(a: &Args) -> Answer {
    let api = Api::open()?;
    let mut query: Vec<(&str, String)> = Vec::new();
    if let Some(project) = a.text("project") {
        query.push(("project", team_project_id(&api, project)?));
    }
    for (input, name) in [("person", "user"), ("model", "model"), ("state", "state"), ("text", "q"), ("cursor", "before")] {
        if let Some(value) = a.text(input) {
            query.push((name, value.to_string()));
        }
    }
    if let Some(removed) = a.flag("removed") {
        query.push(("removed", removed.to_string()));
    }
    query.push(("limit", a.limit().to_string()));
    let v = api.get(&["v1", "manage", "history"], &query)?;
    let rows: Vec<Value> = v["rows"].as_array().into_iter().flatten().map(history_row).collect();
    let (rows, cut) = fit(rows, a.limit(), ROWS_MAX);
    let next = match cut {
        // the server's cursor is the id of a page's last row, so a shorter page has its own
        true => rows.last().map(|r| text(r, "id").to_string()),
        false => v["next"].as_str().map(str::to_string),
    };
    Ok(listing("items", v["total"].as_u64().unwrap_or(0) as usize, rows, next))
}

/// `manage_spend`: what was settled in a period, by group.
pub fn spend(a: &Args) -> Answer {
    let api = Api::open()?;
    let group = a.text("group_by").unwrap_or("person");
    let by = match group {
        "person" => "user",
        "api" => "provider",
        other => other,
    };
    let v = api.get(&["v1", "admin", "cost"], &[("by", by.to_string()), ("since", a.text("since").unwrap_or("7d").to_string())])?;
    let rows: Vec<Value> = v["rows"].as_array().into_iter().flatten().map(|r| json!({"group": r["key"], "name": r["name"], "videos": r["videos"], "spent_usd": r["spent_usd"]})).collect();
    let mut out = page_of("groups", rows, a.text("cursor"), a.limit(), ROWS_MAX)?;
    out["group_by"] = json!(group);
    out["since"] = when(&v["since_at"]);
    out["spent_usd"] = v["total_usd"].clone();
    out["videos"] = v["videos"].clone();
    out["held_for_videos_being_made_usd"] = v["held_usd"].clone();
    Ok(out)
}

// ---------------------------------------------------------------- the update deadline

/// The deadline as the tool answers it: every time as UTC text, and whether it has passed by the server's clock.
fn deadline_row(d: &Value) -> Value {
    let passed = match (d["deadline"].as_i64(), d["now"].as_i64()) {
        (Some(at), Some(now)) => json!(now >= at),
        _ => Value::Null,
    };
    json!({"newest_version_offered": d["newest"], "everyone_on_version": d["min_version"], "by": when(&d["deadline"]), "passed": passed,
           "set_by": d["set_by"], "set_at": when(&d["set_at"]), "server_time": when(&d["now"])})
}

/// A wait from now such as 30m, 2h or 3d, in milliseconds.
fn wait_ms(wait: &str) -> Option<i64> {
    let unit = wait.chars().last()?;
    let number: i64 = wait[..wait.len() - unit.len_utf8()].trim().parse().ok().filter(|n| *n > 0)?;
    let one = match unit {
        'm' => 60_000,
        'h' => 3_600_000,
        'd' => 86_400_000,
        _ => return None,
    };
    number.checked_mul(one)
}

/// `manage_update_deadline`: reads the deadline, sets or changes it (`by`), or clears it (`clear`). The server lets
/// only the owner set or clear it.
pub fn update_deadline(a: &Args) -> Answer {
    let api = Api::open()?;
    let path = ["v1", "manage", "update-deadline"];
    let stands = if a.flag("clear") == Some(true) {
        if a.has("by") || a.has("version") {
            return Err(ToolError::input("Give `clear` alone, or `by` to set a deadline."));
        }
        api.client.delete(&path).map_err(|e| api.refused(e))?
    } else if let Some(by) = a.text("by") {
        // a wait counts from the server's clock, the one the deadline is held against
        let deadline = match wait_ms(by) {
            Some(wait) => json!(api.get(&path, &[])?["now"].as_i64().unwrap_or(0) + wait),
            None => json!(by),
        };
        let mut body = json!({"deadline": deadline});
        if let Some(version) = a.text("version") {
            body["version"] = json!(version);
        }
        api.send("PUT", &path, &body)?
    } else if a.has("version") {
        return Err(ToolError::input("Say by when: `by`."));
    } else {
        api.get(&path, &[])?
    };
    Ok(json!({"update_deadline": deadline_row(&stands)}))
}
