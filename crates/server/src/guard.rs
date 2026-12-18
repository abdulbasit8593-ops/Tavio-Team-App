//! The key guard, as the team server knows it (`guard/README.md`; `docs/v2/LAPTOP.md`, "The key in the app").
//!
//! A laptop never gets an API key. It gets a sealed key: the key, the hosts it may go to, the headers that carry it
//! and when it runs out, sealed with a secret that only this server and the key guard hold (`TAKES_GUARD_KEY`). The
//! laptop sends its requests to the guard (`TAKES_GUARD_URL`), which opens the sealed key and puts the real key on.
//! Without the two settings this server hands out no work.
//!
//! The shape: base64url of a 12-byte nonce followed by the AES-256-GCM cipher text with its tag; the extra data is
//! the text `takes-guard-v1`; the plain text is JSON `{"v":1,"exp":<unix seconds>,"hosts":[...],"set":[[name, value]],
//! "gen":"<generation>","who":"<person>"}`. `guard/worker.js` reads the same.

use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use base64::Engine;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde_json::{json, Value};
use takes_core::wire::WorkGuard;
use takes_providers::{KeyUse, GUARD_EDGE, GUARD_HEADER, GUARD_UNREACHABLE, SEALED_AAD, SEALED_HEADER, TARGET_HEADER};
use uuid::Uuid;

use crate::error::ApiError;

/// How long a sealed key is good for when `TAKES_GUARD_SEALED_S` does not say: 10 minutes. The app renews its lease
/// every 40 seconds and gets a fresh one each time.
pub const DEFAULT_SEALED_SECS: u64 = 600;
/// What a manager reads while the two settings are missing; also `claim`'s refusal.
pub const NOT_SET_UP: &str = "The key guard is not set up on the team server.";
/// A laptop's report of trouble with the guard counts for this long. A laptop whose take waits for the guard says
/// so again well within it.
const NOTE_LASTS: Duration = Duration::from_secs(120);

/// Where the key guard is and the secret this server shares with it.
#[derive(Clone)]
pub struct Guard {
    /// The guard's address (`TAKES_GUARD_URL`), without a `/` at its end. Laptops send to `<url>/pass`.
    pub url: String,
    /// The shared secret (`TAKES_GUARD_KEY`: base64 of 32 bytes). Never printed.
    key: [u8; 32],
    /// How long a sealed key is good for (`TAKES_GUARD_SEALED_S`).
    pub sealed_life: Duration,
}

/// The address is no secret; the key is never printed.
impl fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Guard").field("url", &self.url).field("key", &"<hidden>").field("sealed_life", &self.sealed_life).finish()
    }
}

/// 409 `guard_off`: the server has no key guard, so it hands out no work (and never a plain key).
pub fn off() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "guard_off", NOT_SET_UP)
}

impl Guard {
    /// The guard's settings. `None` when neither `TAKES_GUARD_URL` nor `TAKES_GUARD_KEY` is set (no work is handed
    /// out then). An error names the setting, never a value.
    pub fn from_env(env: &dyn Fn(&str) -> Option<String>, dev: bool) -> Result<Option<Guard>, String> {
        let optional = |name: &str| env(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let (url, key) = match (optional("TAKES_GUARD_URL"), optional("TAKES_GUARD_KEY")) {
            (None, None) => return Ok(None),
            (Some(url), Some(key)) => (url, key),
            _ => return Err("set both TAKES_GUARD_URL and TAKES_GUARD_KEY, or neither (no work is handed out then)".to_string()),
        };
        let url = url.trim_end_matches('/').to_string();
        // a sealed key travels to it: https, or http in development only (the local guard)
        match url::Url::parse(&url) {
            Ok(u) if u.host_str().is_some() && (u.scheme() == "https" || (dev && u.scheme() == "http")) => {}
            _ => return Err("TAKES_GUARD_URL must be an https:// address".to_string()),
        }
        let key: [u8; 32] = base64::engine::general_purpose::STANDARD
            .decode(&key)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(|| "TAKES_GUARD_KEY must be base64 of 32 bytes".to_string())?;
        let life = match optional("TAKES_GUARD_SEALED_S") {
            None => DEFAULT_SEALED_SECS,
            Some(v) => v.parse::<u64>().ok().filter(|s| (1..=86_400).contains(s)).ok_or_else(|| "TAKES_GUARD_SEALED_S must be a whole number of seconds from 1 to 86400".to_string())?,
        };
        Ok(Some(Guard { url, key, sealed_life: Duration::from_secs(life) }))
    }

    /// Seals `key_use` (a provider key, the hosts it may go to and the headers that carry it) for the laptop that
    /// works `generation` for `user`. The error says nothing of what was sealed.
    pub fn seal(&self, key_use: &KeyUse, generation: Uuid, user: Uuid) -> Result<WorkGuard, String> {
        let failed = || "a key could not be sealed for the key guard".to_string();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let expires_at = i64::try_from(now + self.sealed_life.as_secs()).unwrap_or(i64::MAX);
        let inside = json!({"v": 1, "exp": expires_at, "hosts": key_use.hosts, "set": key_use.set, "gen": generation.to_string(), "who": user.to_string()});
        // sealed where it stands: the plain bytes become the cipher text
        let mut data = serde_json::to_vec(&inside).map_err(|_| failed())?;
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).map_err(|_| failed())?;
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &self.key).map_err(|_| failed())?);
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(SEALED_AAD), &mut data).map_err(|_| failed())?;
        let mut all = nonce.to_vec();
        all.extend_from_slice(&data);
        Ok(WorkGuard { url: self.url.clone(), sealed: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(all), expires_at })
    }

    /// Asks the guard to open a sealed key made here that is for no host at all. A guard that answers and has this
    /// server's secret refuses it with `guard_host`: that is the good answer. No provider is called and no key is in
    /// it. `Err`: the code of what is wrong (`guard_unreachable`, `guard_sealed_bad`, ...).
    pub async fn check(&self) -> Result<(), String> {
        let sealed = self.seal(&KeyUse { hosts: Vec::new(), set: Vec::new() }, Uuid::nil(), Uuid::nil()).map_err(|_| "guard_sealed_bad".to_string())?;
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(10)).build().map_err(|_| GUARD_UNREACHABLE.to_string())?;
        let answer = client
            .get(format!("{}/pass", self.url))
            .header(TARGET_HEADER, "https://check.invalid/")
            .header(SEALED_HEADER, sealed.sealed)
            .send()
            .await
            .map_err(|_| GUARD_UNREACHABLE.to_string())?;
        match answer.headers().get(GUARD_HEADER).and_then(|v| v.to_str().ok()) {
            Some("guard_host") => Ok(()),
            Some(code) => Err(code.chars().filter(|c| c.is_ascii_lowercase() || *c == '_').take(40).collect()),
            None => Err(GUARD_EDGE.to_string()),
        }
    }
}

/// What is wrong with the guard, as one plain sentence a manager reads, for the trouble `code` (the guard's own
/// codes, and the laptop's `guard_unreachable` and `guard_edge`).
pub fn problem(code: &str) -> &'static str {
    match code {
        GUARD_UNREACHABLE => "The key guard cannot be reached.",
        "guard_upstream" => "The key guard cannot reach the API.",
        "guard_sealed_bad" => "The key guard cannot open what the team server sealed: the two do not have the same secret.",
        "guard_host" => "The key guard does not allow the address of an API: look at its list of allowed hosts.",
        "guard_expired" => "The key guard says the sealed keys have run out: the team server's clock may be wrong.",
        GUARD_EDGE => "The key guard's service refuses requests by itself: too many in one day, or a fault there.",
        _ => "The key guard does not take requests.",
    }
}

struct Note {
    code: String,
    since: SystemTime,
    last: Instant,
}

/// What the laptops last said of the key guard, for the managers' Keys page. It is kept in memory only: a laptop
/// whose take waits for the guard reports again every few seconds, and the first request that goes through clears it.
#[derive(Default)]
pub struct Watch(Mutex<Option<Note>>);

impl Watch {
    /// A laptop could not get a request through the guard. `true` when this is news: no trouble was noted, or
    /// another kind.
    pub fn note(&self, code: &str) -> bool {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match held.as_mut() {
            Some(n) if n.code == code && n.last.elapsed() < NOTE_LASTS => {
                n.last = Instant::now();
                false
            }
            _ => {
                *held = Some(Note { code: code.to_string(), since: SystemTime::now(), last: Instant::now() });
                true
            }
        }
    }

    /// A laptop's request went through the guard to its provider. `true` when trouble was noted until now.
    pub fn clear(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take().is_some()
    }

    /// The trouble that holds now: its code and since when (Unix seconds).
    fn now(&self) -> Option<(String, i64)> {
        let held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        held.as_ref().filter(|n| n.last.elapsed() < NOTE_LASTS).map(|n| (n.code.clone(), n.since.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)))
    }
}

/// The key guard as the managers' Keys page shows it: `{set_up, problem, since}`. `problem` is one plain sentence
/// (`null` when nothing is known to be wrong), `since` Unix seconds.
pub fn state(guard: Option<&Guard>, watch: &Watch) -> Value {
    match (guard, watch.now()) {
        (None, _) => json!({"set_up": false, "problem": format!("{NOT_SET_UP} Nobody can make anything until it is."), "since": null}),
        (Some(_), Some((code, since))) => json!({"set_up": true, "problem": format!("{} Takes wait and go on when it works again.", problem(&code)), "since": since}),
        (Some(_), None) => json!({"set_up": true, "problem": null, "since": null}),
    }
}
