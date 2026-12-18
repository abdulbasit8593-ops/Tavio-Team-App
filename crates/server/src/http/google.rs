//! Sign in with Google, and joining with Google (version 2, F4).
//!
//! The app opens the person's own browser at Google and listens on a loopback address (`http://127.0.0.1:<port>/`) for
//! the one answer: an authorization code, protected by PKCE and a `state` the app checks. The server holds the Google
//! client (its id and secret never reach the app): it builds the address the browser opens (`start`), swaps the code
//! for Google's ID token, checks the token (its signature against Google's keys, who issued it, whom it is for, that it
//! has not run out, that Google verified the address) and then finds the person by that address and starts a session
//! exactly as the password sign-in does.
//!
//! Nothing here keeps a Google token: the ID token is read once and dropped, and no access to the person's Google
//! account is asked for (the scope is `openid email profile`). A code, a verifier, the client's secret and the token
//! are never part of an error sentence or a log line.

use std::net::SocketAddr;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use takes_core::wire::{SessionView, UserView};
use uuid::Uuid;

use crate::admin::{invite_invalid, name_empty, session_for, NAME_MAX};
use crate::auth::{audit, token_hash};
use crate::error::ApiError;
use crate::http::sessions::{bucket_of, locked, log_subject, refund_ip, reserve_try, Reserved};
use crate::AppState;

/// What is asked of Google: who the person is, nothing in their account.
pub const SCOPE: &str = "openid email profile";
/// The two names Google signs its ID tokens with.
const ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];
const FORM: &str = "application/x-www-form-urlencoded";
/// How long one call to Google may take: well inside the 30 s the app waits for the server's answer.
const CALL_LIMIT: Duration = Duration::from_secs(15);
/// Google's signing keys are read again after this long.
const KEYS_FRESH: Duration = Duration::from_secs(3600);
/// A key id that is not in the list reads the keys again (Google changed them), but not more often than this.
const KEYS_AGAIN: Duration = Duration::from_secs(60);
/// A clock that is a little off does not refuse a token that has just run out.
const CLOCK_SLACK_SECS: u64 = 60;

fn off() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "google_off", "Google sign-in is not set up on this server. Sign in with your password.")
}

fn bad_start() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", "Google sign-in could not start. Close the app, open it again and try once more.")
}

fn unreachable() -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "google_unreachable", "Google could not be reached. Try again in a moment.")
}

fn refused() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "google_refused", "Google did not confirm this sign-in. Try again.")
}

/// One sentence for an address nobody signs in with and for a person who is switched off, as the password way has one.
fn no_account(email: &str) -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "no_account",
        format!("Nobody on this team signs in with {email}. Pick another Google account, or ask a manager for an invite."),
    )
}

fn wrong_address(invite: &str, google: &str) -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "wrong_google_address",
        format!("This invite is for {invite}, but you signed in to Google as {google}. Sign in to Google as {invite}, or ask your manager to change the invite."),
    )
}

/// The sign-in's Google client: (id, secret). 404 `google_off` when none is set.
fn client(st: &AppState) -> Result<(&str, &str), ApiError> {
    match (&st.cfg.google_signin_client_id, &st.cfg.google_signin_client_secret) {
        (Some(id), Some(secret)) => Ok((id, secret)),
        _ => Err(off()),
    }
}

fn http() -> &'static reqwest::Client {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        reqwest::Client::builder()
            // a redirect could carry the code or the secret elsewhere
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("the Google sign-in connection can be set up")
    })
}

/// `GET /v1/sign-in-ways` (no sign-in) -> `{password, google}`: the ways this server lets a person in. The app shows
/// its Google buttons only when `google` is true.
pub async fn ways(State(st): State<AppState>) -> Json<Value> {
    Json(json!({"password": true, "google": st.cfg.google_signin_configured()}))
}

#[derive(Deserialize)]
pub struct StartBody {
    pub redirect_uri: String,
    pub state: String,
    pub code_challenge: String,
    /// The address Google's page starts with (the invite's, when joining). The person can still pick another.
    #[serde(default)]
    pub login_hint: Option<String>,
}

/// Letters, digits, `-` and `_` only, within the lengths PKCE allows.
fn url_safe(text: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The app's own listening address and nothing else: `http://127.0.0.1:<port>/`.
fn loopback(redirect_uri: &str) -> bool {
    match url::Url::parse(redirect_uri) {
        Ok(u) => {
            u.scheme() == "http"
                && u.host_str() == Some("127.0.0.1")
                && u.port().is_some()
                && u.path() == "/"
                && u.query().is_none()
                && u.fragment().is_none()
                && u.username().is_empty()
                && u.password().is_none()
        }
        Err(_) => false,
    }
}

/// `POST /v1/sessions/google/start` (no sign-in) `{redirect_uri, state, code_challenge, login_hint?}` -> `{url}`: the
/// address the app opens in the person's browser. `redirect_uri` must be the app's own loopback address
/// (`http://127.0.0.1:<port>/`); `code_challenge` is the SHA-256 of the app's verifier (PKCE, `S256`). Google always
/// shows its account chooser, so a person with several Google accounts picks the right one.
pub async fn start(State(st): State<AppState>, Json(body): Json<StartBody>) -> Result<Json<Value>, ApiError> {
    let (client_id, _) = client(&st)?;
    if !loopback(&body.redirect_uri) || !url_safe(&body.state, 16, 128) || !url_safe(&body.code_challenge, 43, 128) {
        return Err(bad_start());
    }
    let mut url = url::Url::parse(&st.cfg.google_signin_auth_url).map_err(|_| ApiError::internal())?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("client_id", client_id)
            .append_pair("redirect_uri", &body.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", SCOPE)
            .append_pair("state", &body.state)
            .append_pair("code_challenge", &body.code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");
        if let Some(hint) = body.login_hint.as_deref().map(str::trim).filter(|h| !h.is_empty() && h.len() <= 254) {
            q.append_pair("login_hint", hint);
        }
    }
    Ok(Json(json!({"url": url.to_string()})))
}

/// Who Google says signed in.
struct Identity {
    /// Google's own id of the account.
    sub: String,
    email: String,
    name: Option<String>,
}

/// Why a code gave no identity. The words are for the log; they never hold a code, a secret or a token.
enum Failed {
    /// Google was not reached, or failed by itself: not the caller's doing.
    Unreachable(String),
    /// Google refused the code, or its ID token failed a check.
    Refused(String),
}

fn decode(part: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok()
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

/// One of Google's signing keys: its id and the RSA public key's two numbers (big-endian).
struct SigningKey {
    kid: String,
    n: Vec<u8>,
    e: Vec<u8>,
}

/// The keys as they were last read from `url`.
struct Keys {
    url: String,
    read_at: Instant,
    keys: Vec<SigningKey>,
}

static KEYS: tokio::sync::Mutex<Option<Keys>> = tokio::sync::Mutex::const_new(None);

async fn read_keys(url: &str) -> Result<Keys, Failed> {
    let net = |e: reqwest::Error| Failed::Unreachable(format!("Google's keys were not read: {}", e.without_url()));
    let answer = tokio::time::timeout(CALL_LIMIT, async {
        let r = http().get(url).send().await.map_err(net)?;
        if !r.status().is_success() {
            return Err(Failed::Unreachable(format!("Google's keys were not read: answer {}", r.status().as_u16())));
        }
        r.bytes().await.map_err(net)
    })
    .await
    .map_err(|_| Failed::Unreachable("Google's keys were not read in time".to_string()))??;
    let v: Value = serde_json::from_slice(&answer).map_err(|_| Failed::Unreachable("Google's keys could not be read".to_string()))?;
    let strip = |bytes: Vec<u8>| bytes.into_iter().skip_while(|b| *b == 0).collect::<Vec<u8>>();
    let keys: Vec<SigningKey> = v["keys"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|k| k["kty"] == "RSA")
                .filter_map(|k| Some(SigningKey { kid: k["kid"].as_str()?.to_string(), n: strip(decode(k["n"].as_str()?)?), e: strip(decode(k["e"].as_str()?)?) }))
                .collect()
        })
        .unwrap_or_default();
    if keys.is_empty() {
        return Err(Failed::Unreachable("Google's key list is empty".to_string()));
    }
    Ok(Keys { url: url.to_string(), read_at: Instant::now(), keys })
}

/// The key called `kid`, from the list kept in memory (read again after an hour, and at once, at most every minute, for
/// an id that is not in it).
async fn key_for(url: &str, kid: &str) -> Result<(Vec<u8>, Vec<u8>), Failed> {
    let mut held = KEYS.lock().await;
    let find = |held: &Option<Keys>| held.as_ref().and_then(|k| k.keys.iter().find(|key| key.kid == kid).map(|key| (key.n.clone(), key.e.clone())));
    let age = held.as_ref().filter(|k| k.url == url).map(|k| k.read_at.elapsed());
    if age.is_some_and(|a| a < KEYS_FRESH) {
        if let Some(key) = find(&*held) {
            return Ok(key);
        }
    }
    if age.is_none_or(|a| a >= KEYS_AGAIN) {
        *held = Some(read_keys(url).await?);
    }
    find(&*held).ok_or_else(|| Failed::Refused("the ID token names a key that is not one of Google's".to_string()))
}

/// Checks Google's ID token and reads who it is about. Checked: it is signed (RS256) with one of Google's keys, Google
/// issued it, it is for this server's client, it has not run out, and Google verified the email address.
async fn verify(keys_url: &str, client_id: &str, token: &str) -> Result<Identity, Failed> {
    let no = |words: &str| Failed::Refused(words.to_string());
    let mut parts = token.split('.');
    let (Some(head), Some(body), Some(sig), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(no("the ID token has not three parts"));
    };
    let header: Value = decode(head).and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| no("the ID token's header cannot be read"))?;
    if header["alg"] != "RS256" {
        return Err(no("the ID token is not signed the way Google signs"));
    }
    let kid = header["kid"].as_str().ok_or_else(|| no("the ID token names no key"))?;
    let (n, e) = key_for(keys_url, kid).await?;
    let signature = decode(sig).ok_or_else(|| no("the ID token's signature cannot be read"))?;
    let signed = &token.as_bytes()[..head.len() + 1 + body.len()];
    ring::signature::RsaPublicKeyComponents { n: &n, e: &e }
        .verify(&ring::signature::RSA_PKCS1_2048_8192_SHA256, signed, &signature)
        .map_err(|_| no("the ID token's signature is not Google's"))?;
    let claims: Value = decode(body).and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| no("the ID token's body cannot be read"))?;
    if !claims["iss"].as_str().is_some_and(|iss| ISSUERS.contains(&iss)) {
        return Err(no("the ID token was not issued by Google"));
    }
    if claims["aud"].as_str() != Some(client_id) {
        return Err(no("the ID token is for another app"));
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if !claims["exp"].as_u64().is_some_and(|exp| now < exp.saturating_add(CLOCK_SLACK_SECS)) {
        return Err(no("the ID token has run out"));
    }
    if !(claims["email_verified"] == true || claims["email_verified"] == "true") {
        return Err(no("Google has not verified this email address"));
    }
    let text = |name: &str| claims[name].as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let email = text("email").filter(|e| e.len() <= 254 && e.contains('@')).ok_or_else(|| no("the ID token has no email address"))?;
    let sub = text("sub").filter(|s| s.len() <= 255).ok_or_else(|| no("the ID token names no account"))?;
    Ok(Identity { sub, email, name: text("name") })
}

/// Swaps the browser's code for Google's ID token (with the client's secret and the app's PKCE verifier) and checks it.
async fn identity(st: &AppState, code: &str, verifier: &str, redirect_uri: &str) -> Result<Identity, Failed> {
    let (client_id, secret) = client(st).map_err(|_| Failed::Unreachable("Google sign-in is not set up".to_string()))?;
    // a code and a verifier are short; anything else was not made by Google or by the app
    if code.is_empty() || code.len() > 2048 || !url_safe(verifier, 43, 128) || !loopback(redirect_uri) {
        return Err(Failed::Refused("the code, the verifier or the address is not well formed".to_string()));
    }
    let body = form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", client_id),
        ("client_secret", secret),
        ("redirect_uri", redirect_uri),
        ("code_verifier", verifier),
    ]);
    let net = |e: reqwest::Error| Failed::Unreachable(format!("Google was not reached: {}", e.without_url()));
    let (status, answer) = tokio::time::timeout(CALL_LIMIT, async {
        let r = http().post(&st.cfg.google_signin_token_url).header(reqwest::header::CONTENT_TYPE, FORM).body(body).send().await.map_err(net)?;
        let status = r.status().as_u16();
        Ok::<_, Failed>((status, r.bytes().await.map_err(net)?))
    })
    .await
    .map_err(|_| Failed::Unreachable("Google did not answer in time".to_string()))??;
    let v: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        // Google's own word for it ("invalid_grant", "invalid_client"), never its description (it can quote the request)
        let word: String = v["error"].as_str().unwrap_or("").chars().filter(char::is_ascii_alphanumeric).take(40).collect();
        let words = format!("Google answered {status} {word}");
        return Err(if status >= 500 || status == 429 { Failed::Unreachable(words) } else { Failed::Refused(words) });
    }
    let token = v["id_token"].as_str().ok_or_else(|| Failed::Refused("Google's answer has no ID token".to_string()))?;
    verify(&st.cfg.google_signin_keys_url, client_id, token).await
}

/// The answer for a code that gave no identity. Google not reached is nobody's wrong try (the try is given back);
/// anything else counts on the network address, like a wrong password.
async fn failed(st: &AppState, net: &str, why: Failed, reserved: &Reserved) -> ApiError {
    match why {
        Failed::Unreachable(words) => {
            tracing::warn!("google sign-in: {words}");
            refund_ip(&st.db, net).await;
            unreachable()
        }
        Failed::Refused(words) => {
            tracing::warn!(network = %log_subject(net), "google sign-in refused: {words}");
            if matches!(reserved, Reserved::LastTry) {
                locked()
            } else {
                refused()
            }
        }
    }
}

#[derive(Deserialize)]
pub struct SignInBody {
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub device: String,
}

/// `POST /v1/sessions/google` (no sign-in) `{code, code_verifier, redirect_uri, device}` -> the session, as
/// `POST /v1/sessions` answers it. The person is the active one whose email is the Google address (any case). An
/// address nobody has, and a person who is switched off, get one sentence (403 `no_account`): it tells the owner of
/// that Google address about their own address only. Tries are counted on the network address like wrong passwords.
pub async fn sign_in(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SignInBody>,
) -> Result<Json<SessionView>, ApiError> {
    client(&st)?;
    let net = bucket_of(&st, peer, &headers);
    let reserved = reserve_try(&st.db, &net, st.cfg.ip_max_failures, None).await?;
    if matches!(reserved, Reserved::Refused) {
        return Err(locked());
    }
    let who = match identity(&st, &body.code, &body.code_verifier, &body.redirect_uri).await {
        Ok(who) => who,
        Err(why) => return Err(failed(&st, &net, why, &reserved).await),
    };
    let user: Option<(Uuid, String, String, String, bool, Option<String>)> =
        sqlx::query_as("SELECT id, email, name, role, disabled, google_sub FROM users WHERE lower(email) = lower($1)").bind(&who.email).fetch_optional(&st.db).await?;
    let (id, email, name, role, before) = match user {
        Some((id, email, name, role, false, before)) => (id, email, name, role, before),
        other => {
            // the address is Google's word, not typed text, so it is kept as it is: a manager can see who tried
            audit(
                &st.db,
                other.as_ref().map(|u| u.0),
                "sign_in_failed",
                &who.email,
                json!({"way": "google", "account": other.is_some(), "network": log_subject(&net)}),
            )
            .await;
            return Err(if matches!(reserved, Reserved::LastTry) { locked() } else { no_account(&who.email) });
        }
    };
    refund_ip(&st.db, &net).await;
    if before.as_deref() != Some(who.sub.as_str()) {
        sqlx::query("UPDATE users SET google_sub = $2 WHERE id = $1").bind(id).bind(&who.sub).execute(&st.db).await?;
    }
    let token = session_for(&st.db, id, &body.device).await?;
    let mut detail = json!({"device": body.device.chars().take(200).collect::<String>(), "way": "google"});
    if before.as_deref().is_some_and(|b| b != who.sub) {
        // the same address, another Google account behind it than last time
        detail["google_account_changed"] = Value::Bool(true);
    }
    audit(&st.db, Some(id), "sign_in", &email, detail).await;
    Ok(Json(SessionView { token, user: UserView { id: id.to_string(), email, name, role } }))
}

#[derive(Deserialize)]
pub struct JoinBody {
    /// The invite's token.
    pub token: String,
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub device: String,
    /// The name the person typed, for an invite a manager wrote without one.
    #[serde(default)]
    pub name: String,
}

/// A name for the account from what a person typed or Google said: one line, at most 80 characters.
fn tidy_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// `POST /v1/invites/accept/google` (no sign-in) `{token, code, code_verifier, redirect_uri, device, name?}` -> the
/// session, as `POST /v1/invites/accept` answers it. The Google address must be the invite's own (any case): another
/// one is refused with a sentence that names both (403 `wrong_google_address`) and written to the audit log
/// (`invite_wrong_google`), so a manager sees it on the People page; the invite stays open. The account gets no
/// password. Its name is the invite's, else the typed one, else the name Google gives.
pub async fn join(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<JoinBody>,
) -> Result<Json<SessionView>, ApiError> {
    client(&st)?;
    let net = bucket_of(&st, peer, &headers);
    let reserved = reserve_try(&st.db, &net, st.cfg.ip_max_failures, None).await?;
    if matches!(reserved, Reserved::Refused) {
        return Err(locked());
    }
    // the invite first: a caller without a usable one never makes the server ask Google, and it is a wrong try
    let invite: Option<(Uuid, String, Option<String>)> = match token_hash(&body.token) {
        Some(hash) => {
            sqlx::query_as("SELECT id, email, name FROM invites WHERE token_hash = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now()")
                .bind(&hash[..])
                .fetch_optional(&st.db)
                .await?
        }
        None => None,
    };
    let Some((invite_id, invite_email, invite_name)) = invite else {
        return Err(if matches!(reserved, Reserved::LastTry) { locked() } else { invite_invalid() });
    };
    let who = match identity(&st, &body.code, &body.code_verifier, &body.redirect_uri).await {
        Ok(who) => who,
        Err(why) => return Err(failed(&st, &net, why, &reserved).await),
    };
    if !who.email.eq_ignore_ascii_case(&invite_email) {
        audit(
            &st.db,
            None,
            "invite_wrong_google",
            &invite_email,
            json!({"invite": invite_id.to_string(), "google_email": who.email, "name": invite_name, "network": log_subject(&net)}),
        )
        .await;
        return Err(wrong_address(&invite_email, &who.email));
    }
    let name = invite_name.as_deref().and_then(tidy_name).or_else(|| tidy_name(&body.name)).or_else(|| who.name.as_deref().and_then(tidy_name)).ok_or_else(name_empty)?;
    let mut tx = st.db.begin().await?;
    // the use-up is what makes the invite single-use
    let role: Option<String> =
        sqlx::query_scalar("UPDATE invites SET used_at = now() WHERE id = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > now() RETURNING role")
            .bind(invite_id)
            .fetch_optional(&mut *tx)
            .await?;
    let role = role.filter(|r| crate::auth::Role::parse(r).is_some()).ok_or_else(invite_invalid)?;
    let id: Uuid = sqlx::query_scalar("INSERT INTO users (email, name, role, google_sub) VALUES ($1, $2, $3, $4) RETURNING id")
        .bind(&invite_email)
        .bind(&name)
        .bind(&role)
        .bind(&who.sub)
        .fetch_one(&mut *tx)
        .await
        // an account made some other way since the invite was written: the invite is no use any more
        .map_err(|e| match &e {
            sqlx::Error::Database(d) if d.is_unique_violation() => invite_invalid(),
            _ => e.into(),
        })?;
    tx.commit().await?;
    refund_ip(&st.db, &net).await;
    let token = session_for(&st.db, id, &body.device).await?;
    audit(&st.db, Some(id), "invite_accepted", &invite_email, json!({"role": role, "way": "google"})).await;
    Ok(Json(SessionView { token, user: UserView { id: id.to_string(), email: invite_email, name, role } }))
}
