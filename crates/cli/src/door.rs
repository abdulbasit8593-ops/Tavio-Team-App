//! The running app's door, as `takes` uses it to make things (`docs/v2/MCP.md`, "How the making tools reach the
//! app"). Making happens in the app on the person's laptop, so `takes` does not send a request to the team server
//! itself any more: it asks the app that runs on this computer, and the app sends it as its own (with its sign-in and
//! its device, so this laptop makes it), marked as the work of the person's AI agent. The app writes its door's
//! address and a secret to a file in its own data folder at start (`takes_app_core::door`); this reads the file and
//! talks to 127.0.0.1 only.
//!
//! Before anything is asked of the app, three things are made sure of, each with one plain sentence when it is not
//! so: the app is open, somebody is signed in to it, and that somebody is the person `takes` is signed in as (asked of
//! the team server with `takes`' own sign-in, so a sign-in that has ended is found here too). Nothing is sent then.

use std::time::Duration;

use serde_json::{json, Map, Value};
use takes_app_core::door as app_door;

use crate::creds::Creds;
use crate::http::{HttpError, LONG};
use crate::Fail;

pub const APP_CLOSED: &str = "Tavio Generator is not open on this laptop. Open it and sign in, then send this again: making happens in the app. Nothing was sent.";
const APP_SIGNED_OUT: &str = "Nobody is signed in to Tavio Generator on this laptop. Sign in there, then send this again: making happens in the app. Nothing was sent.";
const APP_OLD: &str = "The Tavio Generator that is open on this laptop is older than this takes and cannot take this. Update the app, then send this again. Nothing was sent.";
const APP_SILENT: &str = "Tavio Generator did not answer. Look whether it is still open and whether the work arrived there before sending it again.";

/// Why the app did not do what was asked.
#[derive(Clone, Debug)]
pub enum DoorError {
    /// The app is not open, nobody is signed in to it, it is signed in as someone else, or it could not reach the team
    /// server: a short code and one plain sentence.
    App { code: String, message: String },
    /// The team server refused (its own code and sentence, as the app passed them on), or `takes` itself could not
    /// reach it.
    Server(HttpError),
}

impl DoorError {
    fn app(code: &str, message: impl Into<String>) -> DoorError {
        DoorError::App { code: code.to_string(), message: message.into() }
    }

    /// The one line the command line prints.
    pub fn line(&self, origin: &str) -> String {
        match self {
            DoorError::App { message, .. } => message.clone(),
            DoorError::Server(e) => e.line(origin),
        }
    }

    pub fn fail(&self, origin: &str) -> Fail {
        Fail(self.line(origin))
    }
}

impl From<HttpError> for DoorError {
    fn from(e: HttpError) -> DoorError {
        DoorError::Server(e)
    }
}

/// The door of the app that runs on this computer, open for the person `takes` is signed in as.
pub struct AppDoor {
    url: String,
    secret: String,
    /// Who `takes` is signed in as: `{server, user}`, sent with every call.
    me: Value,
}

/// Shows where the door is, never its secret.
impl std::fmt::Debug for AppDoor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppDoor").field("url", &self.url).finish_non_exhaustive()
    }
}

/// One `POST` to the door. `Ok` is the app's JSON answer; a refusal is its `{code, message, extra}` with the status.
fn post(url: &str, secret: &str, what: &str, body: &Value, wait: Duration) -> Result<Value, DoorError> {
    let sent = ureq::post(&format!("{url}/work/{what}"))
        .timeout(wait)
        .set("Authorization", &format!("Bearer {secret}"))
        .set("Content-Type", "application/json")
        .send_string(&body.to_string());
    let read = |resp: ureq::Response| -> Value { resp.into_string().ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null) };
    match sent {
        Ok(resp) => Ok(read(resp)),
        Err(ureq::Error::Status(status, resp)) => {
            let said = read(resp);
            let code = said["code"].as_str().unwrap_or("app_refused").to_string();
            let message = said["message"].as_str().unwrap_or(APP_SILENT).to_string();
            Err(match code.as_str() {
                // an app from before the making door answers 404 to every `/work` call
                "app_refused" if status == 404 => DoorError::app("app_old", APP_OLD),
                "app_refused" | "app_signed_out" | "app_other_person" | "offline" | "bad_input" | "no_door" => DoorError::App { code, message },
                // the team server's own refusal, as the app got it
                _ => {
                    let extra: Map<String, Value> = said["extra"].as_object().cloned().unwrap_or_default();
                    DoorError::Server(HttpError::Api { status, code, message, extra })
                }
            })
        }
        // nothing listens where the door's file points: the app was closed (its file stays behind)
        Err(ureq::Error::Transport(t)) if t.kind() == ureq::ErrorKind::ConnectionFailed => Err(DoorError::app("app_closed", APP_CLOSED)),
        Err(ureq::Error::Transport(_)) => Err(DoorError::app("app_silent", APP_SILENT)),
    }
}

impl AppDoor {
    /// Finds the app that runs on this computer and makes sure it is signed in as the person `takes` is signed in
    /// as. Nothing is sent or changed by this.
    pub fn open(creds: &Creds) -> Result<AppDoor, DoorError> {
        let Some(door) = app_door::data_dir().and_then(|dir| app_door::read_door(&dir)).filter(|door| door.url.starts_with("http://127.0.0.1:")) else {
            return Err(DoorError::app("app_closed", APP_CLOSED));
        };
        let app = match post(&door.url, &door.secret, "who", &json!({}), Duration::from_secs(5)) {
            Ok(app) => app,
            // no answer at all in five seconds is a closed app too (another program may hold the old port)
            Err(DoorError::App { code, .. }) if code == "app_silent" => return Err(DoorError::app("app_closed", APP_CLOSED)),
            Err(e) => return Err(e),
        };
        if app["signed_in"] != true {
            return Err(DoorError::app("app_signed_out", APP_SIGNED_OUT));
        }
        // who takes is, asked of the team server with its own sign-in (one that has ended is found here)
        let me = creds.client().get(&["v1", "me"], &[])?;
        let same_server = app["server"].as_str().unwrap_or("").trim_end_matches('/').eq_ignore_ascii_case(creds.server.trim_end_matches('/'));
        if !same_server || app["user"]["id"] != me["id"] || me["id"].as_str().is_none() {
            let (theirs, mine) = (app["user"]["name"].as_str().unwrap_or("someone else"), me["name"].as_str().or(me["email"].as_str()).unwrap_or("someone else"));
            let message = if same_server {
                format!("Tavio Generator on this laptop is signed in as {theirs}, and takes is signed in as {mine}. Sign in to the app as {mine}, or press Connect Claude in the app's Settings. Nothing was sent.")
            } else {
                format!("Tavio Generator on this laptop is signed in to another team server than takes ({}). Press Connect Claude in the app's Settings, then send this again. Nothing was sent.", creds.server)
            };
            return Err(DoorError::app("app_other_person", message));
        }
        Ok(AppDoor { url: door.url, secret: door.secret, me: json!({"server": creds.server, "user": me["id"]}) })
    }

    /// Asks the app for `what` (`refs`, `generate`, `retry`, `cancel`, `files`) with `body` (an object), and waits
    /// for it: a set of requests is checked row by row, and reference files are read first.
    pub fn call(&self, what: &str, mut body: Value) -> Result<Value, DoorError> {
        body["as"] = self.me.clone();
        post(&self.url, &self.secret, what, &body, LONG)
    }
}
