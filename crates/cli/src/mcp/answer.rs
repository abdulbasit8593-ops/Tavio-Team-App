//! The rules every answer of the agent door follows (docs/v2/MCP.md, "Rules for every answer"): an answer is whole or
//! says what is missing (lists carry `total`, `returned` and `next`), nothing is cut in the middle, the same content
//! goes out as text and as `structuredContent`, an error is an answer (`{ok: false, code, message, next}`, the
//! message being the server's own sentence), and one answer stays under 20,000 characters.

use serde_json::{json, Map, Value};

use crate::creds::{self, Creds};
use crate::door::{AppDoor, DoorError};
use crate::fmt::iso;
use crate::http::{Client, HttpError, Stop, LONG};
use crate::Fail;

/// The most characters the rows of one list take; the rest of the 20,000 is for what stands around them.
pub const ROWS_MAX: usize = 16_000;
/// The most rows in one page, whatever their size.
pub const PAGE_MAX: usize = 100;

const SIGN_IN: &str = "Ask the person to open Tavio Generator, go to Settings and press Connect Claude: that signs takes in as them. \
                       (Without the app, in a terminal: takes login <server> <email>, and then: takes agent-token new.) \
                       Never ask for, type or repeat a password or a token.";

/// An error as an answer: a short code, one sentence (the server's own when it refused) and what to do next.
#[derive(Clone, Debug)]
pub struct ToolError {
    pub code: String,
    pub message: String,
    pub next: String,
}

impl ToolError {
    pub fn new(code: &str, message: impl Into<String>, next: impl Into<String>) -> ToolError {
        ToolError { code: code.to_string(), message: message.into(), next: next.into() }
    }

    /// The input of a call is wrong; the sentence names the field.
    pub fn input(message: impl Into<String>) -> ToolError {
        ToolError::new("bad_input", message, "Change the input and call the tool again. `help` with the tool's name shows its inputs.")
    }

    pub fn json(&self) -> Value {
        json!({"ok": false, "code": self.code, "message": self.message, "next": self.next})
    }
}

/// What a tool answers: the content of a good answer (an object; `ok: true` is added), or an error.
pub type Answer = Result<Value, ToolError>;

/// What to do after the server refused with `code`, for the codes that have advice of their own.
pub fn advice(code: &str) -> Option<&'static str> {
    Some(match code {
        "forbidden" | "not_owner" => "Only a manager or the owner can do this. Tell the person; do not try another way.",
        "not_member" => "The person is not a member of that project. `projects_list` shows theirs.",
        "view_only" => "The project was shared with the person to look at only. Its maker or a manager can change that with `project_share`.",
        "not_yours_to_share" => "Only the person who made the project, a manager or the owner shares it or takes it back. Tell the person.",
        "not_yours" => "Only the person who made that take, a manager or the owner saves it to the library or takes it out. Tell the person.",
        "not_ready" => "Only a finished take can be saved to the library. `item_get` shows where it is now.",
        "no_person" | "person_off" | "is_owner" => "Check the name: only active people of the team can get a project, and its maker always has it.",
        "over_limit" => "Stop and tell the person: a daily or monthly limit is reached, and a manager raises limits. Do not split the work to get around it.",
        "too_many_active" => "Too much is being made. Wait with `jobs_wait`, then send the same call again.",
        "setting_not_allowed" => "A manager limited that setting. `models` shows what is allowed now; change the setting to one of those values.",
        "no_route" => "That model is switched off or has no key. `models` shows what can be used now; a manager can switch a model on.",
        "not_found" | "unknown_model" | "no_such_key" => "Check the id: `projects_list`, `items_list`, `models` and the manage lists show the real ones.",
        "not_cancellable" => "Only what is still queued can be cancelled. `item_get` shows where it is now.",
        "refs_missing" => "Put the files into the app with `refs_add` (or give `generate` their paths), then call again.",
        "no_device" => "Making happens in the app. Ask the person to open Tavio Generator on this laptop and sign in, then call the tool again.",
        "bad_since" => "Use a period such as 7d, 24h, 4w, today, month or a date like 2026-11-01.",
        "email_taken" => "That person already has an account. `manage_people_list` shows them.",
        "owner_only" => "Only the owner can do this. Tell the person; do not try another way.",
        "upgrade_required" => "The team's update deadline has passed and this takes is too old. Ask the person to open Tavio Generator and let it update (takes is updated with the app), then call the tool again.",
        "no_version" | "version_not_offered" => "A deadline can only name a version the team server offers. `manage_update_deadline` with no input shows the newest one.",
        "bad_deadline" => "Give `by` as a UTC time that is still to come, such as 2026-11-30T17:00:00Z, or as a wait such as 2h.",
        _ => return None,
    })
}

fn next_for(code: &str) -> &'static str {
    advice(code).unwrap_or("Change what the message says is wrong and call the tool again.")
}

/// The server's refusal (or no answer at all) as an error answer. The message is the server's own sentence.
pub fn refused(e: HttpError, origin: &str) -> ToolError {
    match e {
        HttpError::Offline(why) => {
            ToolError::new("offline", format!("Could not reach {origin} ({why})."), "Nothing was changed for certain. Check the connection, then call the tool again.")
        }
        HttpError::Unauthorized => ToolError::new("unauthorized", "The sign-in has ended or the token was revoked.", SIGN_IN),
        HttpError::Api { code, message, .. } => {
            let next = next_for(&code);
            ToolError::new(&code, message, next)
        }
    }
}

/// A sentence of our own (a file that cannot be read, a name that fits nothing) as an error answer.
pub fn local(message: impl Into<String>) -> ToolError {
    ToolError::new("refused", message, "Change what the message says is wrong and call the tool again.")
}

/// The team server as the signed-in person: every call answers the server's JSON or an error answer.
pub struct Api {
    pub client: Client,
    pub creds: Creds,
}

impl Api {
    /// The sign-in `takes login` and `takes agent-token new` keep on this computer; without one, the one sentence
    /// that says how to sign in.
    pub fn open() -> Result<Api, ToolError> {
        match creds::active() {
            Ok(creds) => Ok(Api { client: creds.client(), creds }),
            Err(Fail(line)) if line == creds::NOT_SIGNED_IN => Err(ToolError::new("not_signed_in", "Nobody is signed in to takes on this computer.", SIGN_IN)),
            Err(Fail(line)) => Err(ToolError::new("not_signed_in", line, SIGN_IN)),
        }
    }

    pub fn origin(&self) -> &str {
        self.client.origin()
    }

    pub fn refused(&self, e: HttpError) -> ToolError {
        refused(e, self.origin())
    }

    /// A step shared with the command line stopped: the server's refusal, or the step's own sentence.
    pub fn stopped(&self, stop: Stop) -> ToolError {
        match stop {
            Stop::Server(e) => self.refused(e),
            Stop::Local(line) => local(line),
        }
    }

    /// The app that runs on this laptop, open for this person: making happens there (`crate::door`). Without it,
    /// the one sentence that says what to do; nothing was sent.
    pub fn door(&self) -> Result<AppDoor, ToolError> {
        AppDoor::open(&self.creds).map_err(|e| self.app_said(e))
    }

    /// A call through the app did not go: the app's own sentence, or the server's refusal as the app passed it on.
    pub fn app_said(&self, e: DoorError) -> ToolError {
        match e {
            DoorError::Server(e) => self.refused(e),
            DoorError::App { code, message } => {
                let next = match code.as_str() {
                    "app_closed" | "app_signed_out" => {
                        "Ask the person to open Tavio Generator on this laptop and sign in, then call the tool again. Do not try another way: making happens in the app."
                    }
                    "app_other_person" => "Ask the person to sign in to the app as the person you act for, or to press Connect Claude in the app's Settings. Then call the tool again.",
                    "app_old" => "Ask the person to update Tavio Generator, then call the tool again.",
                    "app_refused" => "Ask the person to close Tavio Generator and open it again, then call the tool again.",
                    "offline" | "app_silent" => "Nothing was changed for certain. Look with `items_list` at what arrived, then call the tool again.",
                    _ => "Change what the message says is wrong and call the tool again.",
                };
                ToolError::new(&code, message, next)
            }
        }
    }

    pub fn get(&self, path: &[&str], query: &[(&str, String)]) -> Result<Value, ToolError> {
        self.client.get(path, query).map_err(|e| self.refused(e))
    }

    pub fn send(&self, method: &str, path: &[&str], body: &Value) -> Result<Value, ToolError> {
        self.client.send(method, path, body, LONG).map_err(|e| self.refused(e))
    }
}

/// The inputs of one call, already checked against the tool's schema.
pub struct Args<'a>(pub &'a Map<String, Value>);

impl<'a> Args<'a> {
    /// A text input, trimmed; `None` when it is missing, null or empty.
    pub fn text(&self, key: &str) -> Option<&'a str> {
        self.0.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())
    }

    pub fn flag(&self, key: &str) -> Option<bool> {
        self.0.get(key).and_then(Value::as_bool)
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        self.0.get(key).and_then(Value::as_i64)
    }

    pub fn list(&self, key: &str) -> &'a [Value] {
        self.0.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn object(&self, key: &str) -> Option<&'a Map<String, Value>> {
        self.0.get(key).and_then(Value::as_object)
    }

    /// Whether the input is there at all, null included.
    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// The most rows the caller wants in one page (`limit`, 1 to 100; 100 when it is left out).
    pub fn limit(&self) -> usize {
        self.int("limit").map_or(PAGE_MAX, |n| n.clamp(1, PAGE_MAX as i64) as usize)
    }
}

/// A time of the server (Unix milliseconds) as `2026-11-13T14:32:10Z`; null stays null.
pub fn when(ms: &Value) -> Value {
    ms.as_i64().map_or(Value::Null, |ms| json!(iso(ms)))
}

/// A setting's value in a sentence: text as it is, anything else as JSON.
pub fn plain(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// As many of `rows` from the front as fit in one answer: at most `limit` rows and `budget` characters, but always at
/// least one, and each one whole. Returns them and whether some were left out.
pub fn fit(rows: Vec<Value>, limit: usize, budget: usize) -> (Vec<Value>, bool) {
    let all = rows.len();
    let mut used = 0;
    let mut kept = Vec::new();
    for row in rows {
        let size = row.to_string().chars().count() + 1;
        if !kept.is_empty() && (kept.len() >= limit || used + size > budget) {
            break;
        }
        used += size;
        kept.push(row);
    }
    let more = kept.len() < all;
    (kept, more)
}

/// A list as every tool answers one: `total` (all that match), `returned` (in this answer), `next` (the cursor of the
/// following page, null on the last) and the rows under `name`.
pub fn listing(name: &str, total: usize, rows: Vec<Value>, next: Option<String>) -> Value {
    let mut out = Map::new();
    out.insert("total".into(), json!(total));
    out.insert("returned".into(), json!(rows.len()));
    out.insert("next".into(), json!(next));
    out.insert(name.into(), Value::Array(rows));
    Value::Object(out)
}

/// One page of a list this computer holds whole (the server gave all of it): from the place the cursor names, as many
/// rows as fit. The cursor is the place of the next row, as text.
pub fn page_of(name: &str, all: Vec<Value>, cursor: Option<&str>, limit: usize, budget: usize) -> Answer {
    let from = match cursor {
        None => 0,
        Some(c) => c.parse::<usize>().map_err(|_| ToolError::input("`cursor` must be the `next` of the answer before."))?,
    };
    let total = all.len();
    let (rows, more) = fit(all.into_iter().skip(from).collect(), limit, budget);
    let next = more.then(|| (from + rows.len()).to_string());
    Ok(listing(name, total, rows, next))
}

/// The text a schema's `type` asks for, in a sentence.
fn type_words(kind: &str) -> &'static str {
    match kind {
        "string" => "text",
        "boolean" => "true or false",
        "integer" => "a whole number",
        "number" => "a number",
        "array" => "a list",
        "object" => "an object",
        "null" => "null",
        _ => "another kind of value",
    }
}

fn is_type(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        _ => false,
    }
}

/// Checks an input against a tool's schema: the small part of JSON Schema the table uses (`type`, `enum`,
/// `properties`, `required`, `additionalProperties: false`, `items`, `minItems`, `maxItems`, `minimum`, `maximum`).
/// The error is one sentence that names the field (`at` is where we are, empty at the top).
pub fn check_input(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let name = if at.is_empty() { "The input".to_string() } else { format!("`{at}`") };
    let kinds: Vec<&str> = match schema.get("type") {
        Some(Value::String(kind)) => vec![kind.as_str()],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !kinds.is_empty() && !kinds.iter().any(|k| is_type(k, value)) {
        let wanted: Vec<&str> = kinds.iter().map(|k| type_words(k)).collect();
        return Err(format!("{name} must be {}.", wanted.join(" or ")));
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array) {
        if !options.contains(value) {
            let list: Vec<String> = options.iter().map(plain).collect();
            return Err(format!("{name} must be one of: {}.", list.join(", ")));
        }
    }
    if let Some(n) = value.as_i64() {
        let (low, high) = (schema.get("minimum").and_then(Value::as_i64), schema.get("maximum").and_then(Value::as_i64));
        if low.is_some_and(|l| n < l) || high.is_some_and(|h| n > h) {
            return Err(format!("{name} must be from {} to {}.", low.map_or("any number".to_string(), |l| l.to_string()), high.map_or("any number".to_string(), |h| h.to_string())));
        }
    }
    if let Value::Array(items) = value {
        let (low, high) = (schema.get("minItems").and_then(Value::as_u64), schema.get("maxItems").and_then(Value::as_u64));
        if low.is_some_and(|l| (items.len() as u64) < l) {
            return Err(format!("{name} needs at least {} entr{}.", low.unwrap_or(1), if low == Some(1) { "y" } else { "ies" }));
        }
        if high.is_some_and(|h| items.len() as u64 > h) {
            return Err(format!("{name} takes at most {} entries in one call.", high.unwrap_or(0)));
        }
        if let Some(item) = schema.get("items") {
            for (i, entry) in items.iter().enumerate() {
                check_input(item, entry, &format!("{at}[{}]", i + 1))?;
            }
        }
    }
    if let (Value::Object(fields), Some(Value::Object(properties))) = (value, schema.get("properties")) {
        let inside = |key: &str| if at.is_empty() { key.to_string() } else { format!("{at}.{key}") };
        for key in schema.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if !fields.contains_key(key) {
                return Err(format!("`{}` is missing.", inside(key)));
            }
        }
        let closed = schema.get("additionalProperties") == Some(&Value::Bool(false));
        for (key, entry) in fields {
            match properties.get(key) {
                Some(property) => check_input(property, entry, &inside(key))?,
                None if closed => {
                    let known: Vec<&str> = properties.keys().map(String::as_str).collect();
                    return Err(format!("`{}` is not an input here. Inputs: {}.", inside(key), known.join(", ")));
                }
                None => {}
            }
        }
    }
    Ok(())
}

/// The result of `tools/call`: the answer as text and, with the same content, as `structuredContent`.
pub fn wrap(answer: Answer) -> Value {
    let (body, is_error) = match answer {
        Ok(Value::Object(mut fields)) => {
            fields.insert("ok".into(), Value::Bool(true));
            (Value::Object(fields), false)
        }
        Ok(other) => (json!({"ok": true, "answer": other}), false),
        Err(e) => (e.json(), true),
    };
    json!({"content": [{"type": "text", "text": body.to_string()}], "structuredContent": body, "isError": is_error})
}
