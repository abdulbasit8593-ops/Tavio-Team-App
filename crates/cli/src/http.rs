//! The team server over HTTP. One agent, no redirects (a redirect could carry the token or the password elsewhere); the
//! token travels only in the `Authorization` header and is never part of an error, a log line or `Debug`.

use std::io::Read;
use std::time::Duration;

use serde_json::{Map, Value};
use url::Url;

use crate::Fail;

/// Time to open a connection.
const CONNECT: Duration = Duration::from_secs(10);
/// A JSON answer.
pub const ANSWER: Duration = Duration::from_secs(120);
/// A batch of up to 500 rows, or a whole file.
pub const LONG: Duration = Duration::from_secs(900);
/// JSON answers larger than this are not read.
const JSON_MAX: u64 = 256 * 1024 * 1024;
const ERROR_MAX: u64 = 64 * 1024;

#[derive(Clone, Debug)]
pub enum HttpError {
    /// No answer, a 5xx, or an answer that cannot be read. The text is the cause, for the one-line message.
    Offline(String),
    /// The token is not valid any more (signed out, revoked, expired, or the person was switched off).
    Unauthorized,
    /// The server refused with its own code and sentence.
    Api { status: u16, code: String, message: String, extra: Map<String, Value> },
}

impl HttpError {
    pub fn code(&self) -> &str {
        match self {
            HttpError::Api { code, .. } => code,
            HttpError::Unauthorized => "unauthorized",
            HttpError::Offline(_) => "offline",
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            HttpError::Api { status, .. } => *status,
            HttpError::Unauthorized => 401,
            HttpError::Offline(_) => 0,
        }
    }

    /// The one line the person (or Claude) reads, with what to do about it.
    pub fn line(&self, origin: &str) -> String {
        match self {
            HttpError::Offline(why) => format!("Could not reach {origin} ({why}). Check the address and the connection, then run it again."),
            HttpError::Unauthorized => "The sign-in has ended or the token was revoked. Run: takes login <server> <email>".to_string(),
            HttpError::Api { code, message, .. } => match code.as_str() {
                "forbidden" => format!("{message} (a manager token is needed for this)"),
                "over_limit" | "too_many_active" => message.clone(),
                _ => format!("{message} ({code})"),
            },
        }
    }

    pub fn fail(&self, origin: &str) -> Fail {
        Fail(self.line(origin))
    }
}

/// Why a step that the command line and the agent door share stopped: the server's answer, or a sentence of our own.
#[derive(Clone, Debug)]
pub enum Stop {
    Server(HttpError),
    Local(String),
}

impl Stop {
    pub fn fail(&self, origin: &str) -> Fail {
        match self {
            Stop::Server(e) => e.fail(origin),
            Stop::Local(line) => Fail(line.clone()),
        }
    }
}

impl From<HttpError> for Stop {
    fn from(e: HttpError) -> Stop {
        Stop::Server(e)
    }
}

impl From<Fail> for Stop {
    fn from(Fail(line): Fail) -> Stop {
        Stop::Local(line)
    }
}

pub struct Client {
    origin: String,
    token: Option<String>,
    agent: ureq::Agent,
}

/// Shows the server only: the token never appears in `Debug`.
impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("origin", &self.origin).finish_non_exhaustive()
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(CONNECT)
        .timeout_read(LONG)
        .timeout_write(LONG)
        .redirects(0)
        .user_agent(concat!("takes-cli/", env!("CARGO_PKG_VERSION")))
        // every request names this version: after an update deadline the server refuses an older one (426)
        .middleware(|req: ureq::Request, next: ureq::MiddlewareNext| next.handle(req.set("X-Takes-Version", env!("CARGO_PKG_VERSION"))))
        .build()
}

fn status_error(status: u16, resp: ureq::Response, signed_in: bool) -> HttpError {
    if status >= 500 {
        return HttpError::Offline(format!("server error {status}"));
    }
    let body: Option<Value> = serde_json::from_reader(resp.into_reader().take(ERROR_MAX)).ok();
    let error = body.as_ref().and_then(|b| b.get("error")).and_then(Value::as_object);
    match error {
        Some(e) => {
            let code = e.get("code").and_then(Value::as_str).unwrap_or("error").to_string();
            if status == 401 && signed_in {
                return HttpError::Unauthorized;
            }
            let message = e.get("message").and_then(Value::as_str).unwrap_or("The server refused.").to_string();
            let extra: Map<String, Value> = e.iter().filter(|(k, _)| *k != "code" && *k != "message").map(|(k, v)| (k.clone(), v.clone())).collect();
            HttpError::Api { status, code, message, extra }
        }
        None if status == 401 => HttpError::Unauthorized,
        // a 404 without the server's error body is not the team server answering (a proxy, a wrong address)
        None => HttpError::Offline(format!("an answer {status} that is not from a Takes server")),
    }
}

fn answer(result: Result<ureq::Response, ureq::Error>, signed_in: bool) -> Result<ureq::Response, HttpError> {
    match result {
        Ok(resp) if (200..300).contains(&resp.status()) => Ok(resp),
        Ok(resp) => Err(HttpError::Offline(format!("unexpected answer {}", resp.status()))),
        Err(ureq::Error::Status(status, resp)) => Err(status_error(status, resp, signed_in)),
        Err(ureq::Error::Transport(t)) => Err(HttpError::Offline(t.kind().to_string())),
    }
}

fn json_of(resp: ureq::Response) -> Result<Value, HttpError> {
    if resp.status() == 204 {
        return Ok(Value::Null);
    }
    let mut text = String::new();
    resp.into_reader().take(JSON_MAX).read_to_string(&mut text).map_err(|e| HttpError::Offline(format!("the answer broke off: {e}")))?;
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&text).map_err(|_| HttpError::Offline("an answer that is not JSON".into()))
}

impl Client {
    /// A client for `origin` (already checked with `check_server_url`), signed in with `token` or not at all.
    pub fn new(origin: &str, token: Option<String>) -> Client {
        Client { origin: origin.trim_end_matches('/').to_string(), token, agent: agent() }
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    fn url(&self, segments: &[&str], query: &[(&str, String)]) -> Result<String, HttpError> {
        let mut url = Url::parse(&self.origin).map_err(|_| HttpError::Offline("a server address that cannot be read".into()))?;
        url.path_segments_mut().map_err(|_| HttpError::Offline("a server address that cannot be read".into()))?.clear().extend(segments);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
        }
        Ok(url.into())
    }

    fn request(&self, method: &str, segments: &[&str], query: &[(&str, String)], timeout: Duration) -> Result<ureq::Request, HttpError> {
        let mut req = self.agent.request(method, &self.url(segments, query)?).timeout(timeout);
        if let Some(token) = &self.token {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        Ok(req)
    }

    pub fn get(&self, segments: &[&str], query: &[(&str, String)]) -> Result<Value, HttpError> {
        let req = self.request("GET", segments, query, ANSWER)?;
        json_of(answer(req.call(), self.token.is_some())?)
    }

    /// A JSON body; a 204 answers `Value::Null`.
    pub fn send(&self, method: &str, segments: &[&str], body: &Value, timeout: Duration) -> Result<Value, HttpError> {
        let req = self.request(method, segments, &[], timeout)?.set("Content-Type", "application/json");
        let text = serde_json::to_string(body).map_err(|e| HttpError::Offline(e.to_string()))?;
        json_of(answer(req.send_string(&text), self.token.is_some())?)
    }

    pub fn post(&self, segments: &[&str], body: &Value) -> Result<Value, HttpError> {
        self.send("POST", segments, body, ANSWER)
    }

    pub fn delete(&self, segments: &[&str]) -> Result<Value, HttpError> {
        let req = self.request("DELETE", segments, &[], ANSWER)?;
        json_of(answer(req.call(), self.token.is_some())?)
    }
}
