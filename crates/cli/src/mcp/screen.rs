//! The screen: `ui_show` asks the app running on this computer to open a page. The app writes its door's address and
//! a secret to a file in its own data folder at start (`takes_app_core::door`); this reads the file and sends the
//! request to 127.0.0.1 only. An app that is not running, or one that refuses, is an answer: `shown` false with the
//! reason.

use std::time::Duration;

use serde_json::{json, Value};
use takes_app_core::door;

use super::answer::{Answer, Api, Args, ToolError};
use super::read::my_project;

const NOT_RUNNING: &str = "Tavio Generator is not running on this computer. Ask the person to open the app, then call `ui_show` again.";

/// `ui_show`.
pub fn ui_show(a: &Args) -> Answer {
    let page = a.text("page").ok_or_else(|| ToolError::input("`page` is empty."))?;
    let mut ask = json!({"page": page});
    if let Some(named) = a.text("project") {
        // the app knows a project by its id on the server
        ask["project"] = my_project(&Api::open()?, named)?["id"].clone();
    }
    if let Some(filters) = a.object("filters") {
        ask["filters"] = Value::Object(filters.clone());
    }
    let not_shown = |reason: &str| Ok(json!({"shown": false, "page": page, "reason": reason}));
    let Some(door) = door::data_dir().and_then(|dir| door::read_door(&dir)).filter(|door| door.url.starts_with("http://127.0.0.1:")) else {
        return not_shown(NOT_RUNNING);
    };
    let sent = ureq::post(&format!("{}/ui/show", door.url))
        .timeout(Duration::from_secs(5))
        .set("Authorization", &format!("Bearer {}", door.secret))
        .set("Content-Type", "application/json")
        .send_string(&ask.to_string());
    match sent {
        Ok(_) => Ok(json!({"shown": true, "page": page})),
        // the app's own reason: nobody signed in, a manager's page, a project it does not have
        Err(ureq::Error::Status(_, said)) => {
            let said: Value = said.into_string().ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null);
            not_shown(said["reason"].as_str().unwrap_or(NOT_RUNNING))
        }
        Err(ureq::Error::Transport(_)) => not_shown(NOT_RUNNING),
    }
}
