//! How an adapter reaches its provider with the key (`guard/README.md`, `docs/v2/LAPTOP.md`).
//!
//! The team server calls a provider itself with the key (`Auth::Key`: a balance, a check of a new key). A laptop never
//! has the key. It is handed a sealed key that only the key guard can open (`Auth::Guard`), and every request that
//! would carry the key goes to `<guard>/pass` instead, with the address it would have called in `X-Takes-Target` and
//! the sealed key in `X-Takes-Key`, and with no key header of its own. The guard puts the real key on and passes the
//! request on. What comes back is the provider's own answer, marked `X-Takes-Guard: pass`, or the guard's own refusal,
//! marked with its code (`guard_...`). An answer without the mark came from neither: the guard's service answered by
//! itself. Requests that need no key (a result file on a plain link, an upload to a signed address) never come here.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{redirect, Client, Method, RequestBuilder, Response, Url};

use crate::net::{self, UrlRule};
use crate::ProviderError;

/// The request header that names the address a request is for.
pub const TARGET_HEADER: &str = "x-takes-target";
/// The request header that carries the sealed key.
pub const SEALED_HEADER: &str = "x-takes-key";
/// The answer header the guard marks every answer with: `pass`, or the code of its own refusal.
pub const GUARD_HEADER: &str = "x-takes-guard";
/// The extra data every sealed key is bound to (AES-256-GCM).
pub const SEALED_AAD: &[u8] = b"takes-guard-v1";
/// The largest request body the guard's service takes: Cloudflare's 100 MB on the free plan. A reference that goes up
/// through the guard (Kie's upload carries the key) must fit with its form around it.
pub const GUARD_BODY_MAX: u64 = 100_000_000;

/// The guard cannot be reached, or did not answer in time (the laptop's own word; the guard's own codes start with
/// `guard_` too).
pub const GUARD_UNREACHABLE: &str = "guard_unreachable";
/// The guard's service answered by itself: neither the guard nor the provider wrote the answer.
pub const GUARD_EDGE: &str = "guard_edge";
/// The sealed key ran out: the laptop renews its lease, which brings a fresh one, and sends the request once more.
pub const GUARD_EXPIRED: &str = "guard_expired";

/// Connect and headers.
const HEAD_LIMIT: Duration = Duration::from_secs(30);

/// A sealed key: the provider's key and where it may go, readable by the key guard only. The app core holds one for
/// each request it works on and puts a fresh one in at every renewal of its lease; the adapter reads it anew for each
/// request. It is never printed.
#[derive(Clone, Default)]
pub struct Sealed(Arc<RwLock<String>>);

impl Sealed {
    pub fn new(text: &str) -> Sealed {
        Sealed(Arc::new(RwLock::new(text.to_string())))
    }

    /// Puts a fresh sealed key in place of the one held.
    pub fn set(&self, text: &str) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = text.to_string();
    }

    fn get(&self) -> String {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `text` without the sealed key in it.
    pub fn hide(&self, text: &str) -> String {
        let held = self.get();
        if held.len() < 8 {
            return text.to_string();
        }
        text.replace(&held, "...")
    }
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sealed")
    }
}

/// With what an adapter calls its provider.
pub enum Auth {
    /// The key itself: the team server's own calls. Never on a laptop.
    Key(String),
    /// Through the key guard at `url`, with a sealed key: a laptop.
    Guard { url: String, sealed: Sealed },
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Auth::Key(_) => "Auth::Key",
            Auth::Guard { .. } => "Auth::Guard",
        })
    }
}

/// What the key guard is told of a key, inside the sealed key: the hosts the provider is called on with the key (lower
/// case; with `:port` when the port is not the usual one), and the headers that carry the key. The adapters say both
/// (`key_use`), so the team server that seals and the adapter that sends cannot drift apart.
pub struct KeyUse {
    pub hosts: Vec<String>,
    pub set: Vec<(String, String)>,
}

impl std::fmt::Debug for KeyUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyUse").field("hosts", &self.hosts).finish_non_exhaustive()
    }
}

/// The header that carries a bearer key: the one place that says so. An adapter's own client (`Keyed`) and what the
/// guard is told (`KeyUse.set`) are both made from it.
pub(crate) fn bearer(key: &str) -> Vec<(String, String)> {
    vec![("Authorization".to_string(), format!("Bearer {key}"))]
}

/// A provider address as the guard compares it: the host in lower case, with `:port` when the port is not the
/// scheme's own (what a browser calls `URL.host`).
pub(crate) fn host_of(url: &Url) -> Result<String, String> {
    let host = url.host_str().ok_or_else(|| "the provider address has no host".to_string())?.to_ascii_lowercase();
    Ok(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

/// The hosts of `urls`, each once, in their order.
pub(crate) fn hosts_of(urls: &[&Url]) -> Result<Vec<String>, String> {
    let mut hosts = Vec::new();
    for url in urls {
        let host = host_of(url)?;
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    Ok(hosts)
}

enum How {
    /// The client carries the key in these headers.
    Direct { headers: HeaderMap },
    /// The client carries no key: every request goes to the guard's `pass` address with the sealed key.
    Guard { pass: Url, sealed: Sealed },
}

/// The client for every request that needs the key. It never follows a redirect.
pub struct Keyed {
    client: Client,
    how: How,
}

impl Keyed {
    /// `key_headers`: the headers that carry the key (the adapter's own, the same `key_use` tells the guard).
    pub(crate) fn new(auth: Auth, key_headers: fn(&str) -> Vec<(String, String)>, local_ok: bool) -> Result<Keyed, String> {
        let builder = || Client::builder().redirect(redirect::Policy::none()).connect_timeout(HEAD_LIMIT);
        let failed = |_| "could not set up the provider connection".to_string();
        match auth {
            Auth::Key(key) => {
                let unsendable = "the provider key has characters that cannot be sent";
                let mut headers = HeaderMap::new();
                for (name, value) in key_headers(&key) {
                    let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| unsendable.to_string())?;
                    let mut value = HeaderValue::from_str(&value).map_err(|_| unsendable.to_string())?;
                    value.set_sensitive(true);
                    headers.insert(name, value);
                }
                let client = builder().default_headers(headers.clone()).build().map_err(failed)?;
                Ok(Keyed { client, how: How::Direct { headers } })
            }
            Auth::Guard { url, sealed } => {
                // the sealed key must never travel in clear either: plain http only in development (the local guard)
                let rule = UrlRule { local_ok, hosts: Vec::new() };
                let pass = net::check_url(&format!("{}/pass", url.trim().trim_end_matches('/')), &rule).map_err(|_| "the key guard's address must start with https://".to_string())?;
                let client = builder().build().map_err(failed)?;
                Ok(Keyed { client, how: How::Guard { pass, sealed } })
            }
        }
    }

    /// Whether requests go through the key guard (a laptop).
    pub(crate) fn through_guard(&self) -> bool {
        matches!(self.how, How::Guard { .. })
    }

    /// The headers that carry the key, when this client has the key itself (the team server): for the one request
    /// that needs the key on another client (Kie's upload). `None` on a laptop.
    pub(crate) fn key_headers(&self) -> Option<&HeaderMap> {
        match &self.how {
            How::Direct { headers } => Some(headers),
            How::Guard { .. } => None,
        }
    }

    /// A request for `target` that will carry the key: sent there with the key, or to the guard with the sealed key
    /// and `target` named in a header.
    pub(crate) fn request(&self, method: Method, target: Url) -> RequestBuilder {
        match &self.how {
            How::Direct { .. } => self.client.request(method, target),
            How::Guard { pass, sealed } => {
                let mut key = HeaderValue::from_str(&sealed.get()).unwrap_or_else(|_| HeaderValue::from_static(""));
                key.set_sensitive(true);
                self.client.request(method, pass.clone()).header(TARGET_HEADER, target.as_str()).header(SEALED_HEADER, key)
            }
        }
    }

    /// Sends a request made by `request` and waits at most `limit` for the answer's headers. Through the guard, only
    /// the provider's own answer comes back as an answer: the guard's refusals, an answer of the guard's service
    /// itself and a guard that cannot be reached are `ProviderError::Guard`, never the provider's failure.
    pub(crate) async fn send(&self, rb: RequestBuilder, limit: Duration) -> Result<Response, ProviderError> {
        let through = self.through_guard();
        let r = match tokio::time::timeout(limit, rb.send()).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) if through => {
                // a connection that was never made carried nothing; anything later may have gone on to the provider
                let sent = !e.is_connect();
                return Err(ProviderError::Guard { code: GUARD_UNREACHABLE.to_string(), sent, message: format!("the key guard cannot be reached: {}", e.without_url()) });
            }
            // without the URL: nothing about the request is repeated in the text
            Ok(Err(e)) => return Err(ProviderError::Network(e.without_url().to_string())),
            Err(_) if through => {
                return Err(ProviderError::Guard { code: GUARD_UNREACHABLE.to_string(), sent: true, message: "the key guard did not answer in time".to_string() })
            }
            Err(_) => return Err(ProviderError::Network("the provider did not answer in time".to_string())),
        };
        if !through {
            return Ok(r);
        }
        let mark = r.headers().get(GUARD_HEADER).and_then(|v| v.to_str().ok()).map(plain_word);
        match mark.as_deref() {
            Some("pass") => Ok(r),
            Some(code) => {
                let code = code.to_string();
                // the guard's own sentence (a fixed one; it never repeats the request)
                let said = match tokio::time::timeout(HEAD_LIMIT, r.bytes()).await {
                    Ok(Ok(b)) => serde_json::from_slice::<serde_json::Value>(&b).ok().and_then(|v| v["error"]["message"].as_str().map(plain_words)).unwrap_or_default(),
                    _ => String::new(),
                };
                // only when the guard could not reach the provider may a part of the request have gone on
                let sent = code == "guard_upstream";
                Err(ProviderError::Guard { message: format!("the key guard refused ({code}): {said}"), code, sent })
            }
            // Cloudflare itself refuses a body above its limit before the guard sees it: waiting changes nothing
            None if r.status().as_u16() == 413 => Err(ProviderError::Invalid(format!("the file is larger than can be sent through the key guard ({} MB)", GUARD_BODY_MAX / 1_000_000))),
            None => {
                let status = r.status().as_u16();
                // a refusal before the guard ran (too many requests, a block) passed nothing on; a fault may have
                Err(ProviderError::Guard { code: GUARD_EDGE.to_string(), sent: status >= 500, message: format!("the key guard's service answered {status} by itself") })
            }
        }
    }
}

/// A code as the guard writes one: lower-case letters, digits and `_`.
fn plain_word(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_').take(40).collect()
}

/// A short sentence of plain characters.
fn plain_words(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}
