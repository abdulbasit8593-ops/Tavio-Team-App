//! `takes manage ...`: the managers' side of models, for a manager's sign-in or a manager's agent token (so Claude can
//! do it): every model with its switch, the allowed settings and the keys that serve it; switching a model, limiting
//! its settings, and setting its list of keys. An editor's token is refused by the server (403).

use serde_json::{json, Map, Value};

use crate::creds::Creds;
use crate::fmt::{int, one_line, text};
use crate::http::{Client, HttpError, Stop, ANSWER};
use crate::Fail;

/// `GET /v1/manage/models`: the server's whole answer and its models.
pub fn managed(client: &Client) -> Result<(Value, Vec<Value>), HttpError> {
    let v = client.get(&["v1", "manage", "models"], &[])?;
    let models = v.get("models").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok((v, models))
}

fn no_model(id: &str) -> Fail {
    Fail(format!("No model {id} on this server. See: takes manage models"))
}

/// A setting's value in a line: text as it is, anything else as JSON.
fn shown(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// One model: `seedance-2.5  Seedance 2.5  video  on`, then its limits and its keys in order.
fn print_model(m: &Value) {
    println!("{}  {}  {}  {}", text(m, "id"), one_line(text(m, "label")), text(m, "kind"), on_off(m["enabled"].as_bool().unwrap_or(false)));
    let allowed = m.get("allowed").and_then(Value::as_object).cloned().unwrap_or_default();
    if allowed.is_empty() {
        println!("  allowed: every setting");
    }
    for (setting, values) in &allowed {
        let list: Vec<String> = values.as_array().map(|a| a.iter().map(shown).collect()).unwrap_or_default();
        println!("  allowed {setting}: {}", list.join(" "));
    }
    let routes = m.get("routes").and_then(Value::as_array).cloned().unwrap_or_default();
    if routes.is_empty() {
        println!("  no key serves this model yet (takes manage routes {} <key label>...)", text(m, "id"));
    }
    for r in &routes {
        let on = r["enabled"].as_bool().unwrap_or(false) && r["account_enabled"].as_bool().unwrap_or(true);
        println!("  key {}  {}  {}  {}  in-flight={}", int(r, "priority") + 1, one_line(text(r, "label")), text(r, "provider"), on_off(on), int(r, "in_flight"));
    }
}

/// `takes manage models`.
pub fn models(c: &Creds, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let (answer, list) = managed(&client).map_err(|e| e.fail(client.origin()))?;
    if json_out {
        println!("{answer}");
        return Ok(0);
    }
    for m in &list {
        print_model(m);
    }
    println!("total={}", list.len());
    Ok(0)
}

/// One typed value as the setting's own: an option of a list (or the only option that starts with it, so 480 is
/// 480p), true or false, a whole number, or a word such as auto.
fn value_of(p: &Value, typed: &str) -> Result<Value, Fail> {
    let not_a_value = |values: String| Fail(format!("{typed} is not a value of {}. Values: {values}.", text(p, "id")));
    match text(p, "kind") {
        "enum" => {
            let options: Vec<&str> = p["options"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            if options.contains(&typed) {
                return Ok(json!(typed));
            }
            match options.iter().filter(|o| o.starts_with(typed)).collect::<Vec<_>>().as_slice() {
                [one] => Ok(json!(one)),
                _ => Err(not_a_value(options.join(" "))),
            }
        }
        "bool" => match typed {
            "true" | "on" | "yes" => Ok(json!(true)),
            "false" | "off" | "no" => Ok(json!(false)),
            _ => Err(not_a_value("true false".into())),
        },
        _ => Ok(typed.parse::<i64>().map_or_else(|_| json!(typed), |n| json!(n))),
    }
}

/// The values a setting of `model` may be limited to, each as the setting's own (see `value_of`); `None` lifts the
/// limit. `ratio` is the aspect ratio. Answers the setting's id with the values as the server takes them.
pub fn allowed_values(model: &Value, name: &str, values: Option<&[String]>) -> Result<(String, Option<Vec<Value>>), Fail> {
    let name = match name.trim() {
        "ratio" | "aspect" => "aspect_ratio",
        other => other,
    };
    let params = model["manifest"]["params"].as_array().cloned().unwrap_or_default();
    let Some(p) = params.iter().find(|p| text(p, "id") == name) else {
        let ids: Vec<&str> = params.iter().map(|p| text(p, "id")).collect();
        return Err(Fail(format!("{name} is not a setting of this model. Settings: {}.", ids.join(", "))));
    };
    let Some(values) = values else { return Ok((name.to_string(), None)) };
    let list = values.iter().map(|v| value_of(p, v.trim())).collect::<Result<Vec<_>, _>>()?;
    Ok((name.to_string(), Some(list)))
}

/// `setting=v1,v2` of `--allow`: the setting's name and its values as typed; no values (`setting=` or `setting=*`)
/// lifts the limit.
fn allow_of(item: &str) -> Result<(String, Option<Vec<String>>), Fail> {
    let (name, values) =
        item.split_once('=').ok_or_else(|| Fail(format!("--allow takes setting=values, e.g. --allow resolution=480p,720p (not \"{item}\")")))?;
    let values = values.trim();
    if values.is_empty() || values == "*" {
        return Ok((name.to_string(), None));
    }
    Ok((name.to_string(), Some(values.split(',').map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).collect())))
}

/// Changes a model for everyone and answers it as the server has it now: `enabled` switches it on or off, and each
/// entry of `allow` limits one setting to its values (`None` lifts that limit; the other settings keep theirs). With
/// nothing to change, the model as it is.
pub fn change_model(client: &Client, id: &str, allow: &[(String, Option<Vec<String>>)], enabled: Option<bool>) -> Result<Value, Stop> {
    let id = id.trim();
    let (_, list) = managed(client).map_err(Stop::from)?;
    let current = list.iter().find(|m| text(m, "id") == id).ok_or_else(|| Stop::from(no_model(id)))?;
    let mut body = Map::new();
    if let Some(on) = enabled {
        body.insert("enabled".into(), json!(on));
    }
    if !allow.is_empty() {
        let mut allowed = current.get("allowed").and_then(Value::as_object).cloned().unwrap_or_default();
        for (name, values) in allow {
            match allowed_values(current, name, values.as_deref())? {
                (setting, Some(values)) => allowed.insert(setting, Value::Array(values)),
                (setting, None) => allowed.remove(&setting),
            };
        }
        body.insert("allowed".into(), Value::Object(allowed));
    }
    if body.is_empty() {
        return Ok(current.clone());
    }
    Ok(client.send("PATCH", &["v1", "manage", "models", id], &Value::Object(body), ANSWER)?)
}

/// `takes manage model <id> [--allow setting=values]... [--enable|--disable]`: without a flag, shows the model; with
/// one, changes it. `--allow` keeps the limits of the other settings.
pub fn model(c: &Creds, id: &str, allow: &[String], enable: bool, disable: bool, json_out: bool) -> Result<i32, Fail> {
    let client = c.client();
    let allow = allow.iter().map(|item| allow_of(item)).collect::<Result<Vec<_>, _>>()?;
    let view = change_model(&client, id, &allow, (enable || disable).then_some(enable)).map_err(|e| e.fail(client.origin()))?;
    if json_out {
        println!("{view}");
    } else {
        print_model(&view);
    }
    Ok(0)
}

/// Sets the keys that serve a model, named by their labels (or ids), in this order, all switched on; a key the list
/// leaves out stays in the model's list, switched off. Answers the model as the server has it now.
pub fn set_routes(client: &Client, id: &str, labels: &[String]) -> Result<Value, Stop> {
    let keys = client.get(&["v1", "admin", "keys"], &[])?;
    let keys = keys.get("keys").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut list = Vec::with_capacity(labels.len());
    for label in labels {
        let wanted = label.trim().to_lowercase();
        let Some(key) = keys.iter().find(|k| text(k, "label").to_lowercase() == wanted || text(k, "id") == wanted) else {
            let known: Vec<String> = keys.iter().map(|k| format!("\"{}\"", one_line(text(k, "label")))).collect();
            return Err(Stop::Local(format!("No key \"{}\". Keys: {}.", label.trim(), if known.is_empty() { "none yet".to_string() } else { known.join(", ") })));
        };
        list.push(json!({"account_id": text(key, "id"), "enabled": true}));
    }
    Ok(client.send("PUT", &["v1", "manage", "models", id.trim(), "routes"], &json!({"routes": list}), ANSWER)?)
}

/// `takes manage routes <id> [<key label>...]`: the keys that serve the model, in this order, all switched on. A key
/// the list leaves out stays in the model's list, switched off. Without labels, shows the model.
pub fn routes(c: &Creds, id: &str, labels: &[String], json_out: bool) -> Result<i32, Fail> {
    if labels.is_empty() {
        return model(c, id, &[], false, false, json_out);
    }
    let client = c.client();
    let v = set_routes(&client, id, labels).map_err(|e| e.fail(client.origin()))?;
    if json_out {
        println!("{v}");
    } else {
        print_model(&v);
    }
    Ok(0)
}
