//! The tools of the team's library: `library_search` (everyone reads it), and `library_save` and `library_remove`
//! (a take's maker, a manager or the owner; the server decides and answers with a sentence when someone may not). A
//! clip is a finished take someone saved for the whole team: its name, prompt, model and settings, who made it and who
//! saved it. No answer here carries a cost, a provider, a key or the project a clip came from.

use serde_json::{json, Value};

use super::answer::{fit, listing, when, Answer, Api, Args, ToolError, ROWS_MAX};

/// A clip as an agent gets it. `n` is its number in the library (the newest has the highest); `id` and `short` name
/// its take for `library_save`, `library_remove` and `pull`.
fn clip_row(c: &Value) -> Value {
    json!({
        "n": c["n"], "id": c["id"], "short": c["short"], "name": c["name"], "kind": c["kind"],
        "model": c["model"], "model_name": c["model_name"], "mode": c["mode"], "prompt": c["prompt"], "settings": c["params"],
        "width": c["width"], "height": c["height"], "seconds": c["duration_ms"].as_f64().map(|ms| ms / 1000.0),
        "made_by": c["made_by"]["name"], "made_at": when(&c["made_at"]),
        "saved_by": c["saved_by"]["name"], "saved_at": when(&c["saved_at"]),
        "mine": c["mine"], "can_remove": c["can_remove"],
    })
}

/// `library_search`: one page of the team's library, the newest save first.
pub fn library_search(a: &Args) -> Answer {
    let api = Api::open()?;
    let mut query: Vec<(&'static str, String)> = vec![("limit", a.limit().to_string())];
    for (input, name) in [("text", "q"), ("kind", "kind"), ("model", "model"), ("cursor", "before")] {
        if let Some(value) = a.text(input) {
            query.push((name, value.to_string()));
        }
    }
    let page = api.get(&["v1", "library"], &query)?;
    let total = page["total"].as_u64().unwrap_or(0) as usize;
    let all: Vec<Value> = page["rows"].as_array().map(|rows| rows.iter().map(clip_row).collect()).unwrap_or_default();
    let (rows, cut) = fit(all, a.limit(), ROWS_MAX);
    // a page that was cut to fit the answer goes on after its last clip; else the server says whether more follow
    let next = if cut { rows.last().and_then(|r| r["n"].as_i64()).map(|n| n.to_string()) } else { page["next"].as_str().map(str::to_string) };
    Ok(listing("clips", total, rows, next))
}

/// `library_save`: a finished take goes into the library, or its clip gets a new name.
pub fn library_save(a: &Args) -> Answer {
    let api = Api::open()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?.to_lowercase();
    let name = a.text("name").unwrap_or("");
    let v = api.send("PUT", &["v1", "library", &id], &json!({"name": name}))?;
    Ok(json!({"clip": clip_row(&v["clip"])}))
}

/// `library_remove`: the clip leaves everyone's Library; nothing is erased.
pub fn library_remove(a: &Args) -> Answer {
    let api = Api::open()?;
    let id = a.text("id").ok_or_else(|| ToolError::input("`id` is empty."))?.to_lowercase();
    let v = api.client.delete(&["v1", "library", &id]).map_err(|e| api.refused(e))?;
    Ok(json!({"id": v["id"], "short": v["short"], "in_library": false}))
}
