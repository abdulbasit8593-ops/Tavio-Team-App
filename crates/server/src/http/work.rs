//! The `work` routes (making on the laptop, docs/v2/LAPTOP.md): how the app core of the laptop that sent a request
//! takes the row to work on it, and tells the server each step.
//!
//! `POST /v1/work/claim` hands out one of the caller's own rows that came from the calling device, with the route and
//! a sealed key in its answer: never the key itself, which only the key guard can take out of it (`guard.rs`). A
//! server without a key guard hands out nothing (409 `guard_off`). Every other route is a write on a row the laptop holds: it names the lease
//! (`X-Takes-Lease`, or `lease` in a JSON body or in the query) and the device (`X-Takes-Device`), and is taken only
//! from the row's own maker, on that device, while the lease is this claim's. Anything else is 409 `lease_lost` (the
//! row was cancelled, or another claim has it): the laptop then stops and drops the key. A row that is not the
//! caller's is the same 404 as none. An agent token gets 403: making is the app's.
//!
//! No answer here goes to a web view. The decisions (what an error means, which key is next, what a failure is
//! called, the holds) are made in `work.rs`, as `worker.rs` made them.

use std::collections::HashMap;
use std::time::{Duration, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use takes_core::manifest::is_picture_size;
use takes_core::types::{picture_type, Hash128, MediaKind};
use takes_core::wire::{
    ClaimBody, FinishedBody, ProgressBody, QuoteBody, SucceededBody, TaskBody, UploadedBody, WorkAnswer, WorkErrorBody, DEVICE_HEADER, LEASE_HEADER,
};
use takes_providers::{Failure, OutFile, OutKind, ProviderError, Uploaded};
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::ApiError;
use crate::ledger;
use crate::queue::{self, Claimed, Finished, OnLaptop, Output};
use crate::work::{self, Next, Start, Step, Trouble};
use crate::worker::{self, Stop};
use crate::AppState;

/// How many rows one claim looks at before it answers "nothing": a row a check ends or puts back is skipped.
const CLAIM_TRIES: usize = 8;
/// The largest small picture taken (the app sends at most 200 KB).
pub(crate) const SMALL_PICTURE_MAX: usize = 512 * 1024;
/// The most result files one request can have.
const FILES_MAX: usize = 16;
/// The most extra result files that are recorded.
const EXTRAS_MAX: u32 = 8;
/// How long a take made with Google Flow may be "running" before the server gives up on it.
const FLOW_TIMEOUT: Duration = Duration::from_secs(24 * 3600);

/// 422 `no_device`: the request did not say which device it comes from (the command line and an agent, until they
/// send their requests through the app).
pub(crate) fn no_device() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "no_device", "Making happens in the app on your laptop. Open Tavio Generator there and send it again.")
}

/// The device a request names (`X-Takes-Device`): 1 to 128 visible ASCII characters.
pub(crate) fn device_of(headers: &HeaderMap) -> Result<String, ApiError> {
    let text = headers.get(DEVICE_HEADER).and_then(|v| v.to_str().ok()).map(str::trim).unwrap_or("");
    if text.is_empty() || text.len() > 128 || !text.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(no_device());
    }
    Ok(text.to_string())
}

fn lease_lost() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "lease_lost", "This request is no longer this app's to work on.")
}

fn app_only() -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, "app_only", "Making happens in the app on a laptop, not with an agent's sign-in.")
}

fn bad_request(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

/// 409 `wrong_step`: the write does not fit the state the row is in (`state` says which).
fn wrong_step(state: u8) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "wrong_step", "That step does not fit where this request is.").with("state", state)
}

fn stopped(e: Stop) -> ApiError {
    match e {
        Stop::Lost => lease_lost(),
        Stop::Db(e) => e.into(),
        Stop::State(s) => {
            tracing::error!("a row in state {s} was handed to a laptop");
            ApiError::internal()
        }
    }
}

fn ok() -> WorkAnswer {
    WorkAnswer { ok: true, ..WorkAnswer::default() }
}

/// A step that only a provider's own answer makes possible (an upload it took, a task id, a status): the laptop's
/// request went through the key guard, so whatever trouble with the guard was noted is over.
fn through_the_guard(st: &AppState) {
    if st.providers.guard.clear() {
        tracing::info!("requests go through the key guard again");
    }
}

/// A JSON body as a value (for its `lease`) and as its own type. An empty body is `{}`.
fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<(Value, T), ApiError> {
    let value: Value = if bytes.iter().all(u8::is_ascii_whitespace) { json!({}) } else { serde_json::from_slice(bytes).map_err(|_| bad_request("The request is not JSON."))? };
    let typed = serde_json::from_value(value.clone()).map_err(|_| bad_request("The request does not have the fields this step needs."))?;
    Ok((value, typed))
}

/// The lease a write names: the header, else `lease` in the query, else `lease` in the JSON body.
fn lease_of(headers: &HeaderMap, query: &HashMap<String, String>, body: Option<&Value>) -> Option<Uuid> {
    headers
        .get(LEASE_HEADER)
        .and_then(|v| v.to_str().ok())
        .or_else(|| query.get("lease").map(String::as_str))
        .or_else(|| body.and_then(|b| b.get("lease")).and_then(Value::as_str))
        .and_then(|text| text.trim().parse().ok())
}

#[derive(sqlx::FromRow)]
struct HeldRow {
    id: Uuid,
    state: i16,
    claim_state: Option<i16>,
    progress: i16,
    attempt: i32,
    provider_account_id: Option<Uuid>,
    provider_task_id: Option<String>,
    provider_detail: Option<String>,
    client_key: String,
    model: String,
    mode: String,
    prompt: String,
    params: Value,
    has_audio: bool,
    resolution: i16,
    since_submit_s: Option<f64>,
    since_created_s: f64,
    user_id: Uuid,
    project_id: Uuid,
    actor: String,
    device: Option<String>,
    lease_token: Option<Uuid>,
}

/// A row a laptop holds, as a write finds it.
struct Held {
    /// The row as the old worker read a claimed row: `state` is the state the try in hand began in.
    c: Claimed,
    /// The state the row is in now.
    now: u8,
    device: String,
    /// The size byte: 10 to 13 is a picture.
    resolution: u8,
}

/// The row `id` for a write of the laptop: the caller's own, sent from the calling device, leased to the lease the
/// write names. The lease is extended, as every write of the old worker's step ran under a renewed lease.
async fn held(st: &AppState, auth: &Auth, headers: &HeaderMap, query: &HashMap<String, String>, id: &str, body: Option<&Value>) -> Result<Held, ApiError> {
    if auth.agent.is_some() {
        return Err(app_only());
    }
    let device = device_of(headers)?;
    let id: Uuid = id.trim().parse().map_err(|_| ApiError::not_found())?;
    let row: Option<HeldRow> = sqlx::query_as(
        "SELECT g.id, g.state, g.claim_state, g.progress, g.attempt, g.provider_account_id, g.provider_task_id, g.provider_detail, g.client_key,
                g.model, g.mode, g.prompt, g.params, g.has_audio, g.resolution,
                EXTRACT(EPOCH FROM clock_timestamp() - g.submitted_at)::float8 AS since_submit_s,
                EXTRACT(EPOCH FROM clock_timestamp() - g.received_at)::float8 AS since_created_s, g.user_id, g.project_id, g.actor,
                g.device, g.lease_token
           FROM generations g WHERE g.id = $1 AND g.user_id = $2",
    )
    .bind(id)
    .bind(auth.user_id)
    .fetch_optional(&st.db)
    .await?;
    let r = row.ok_or_else(ApiError::not_found)?;
    let token = lease_of(headers, query, body).ok_or_else(lease_lost)?;
    let (Some(account), true, true) = (r.provider_account_id, r.device.as_deref() == Some(device.as_str()), r.lease_token == Some(token)) else {
        return Err(lease_lost());
    };
    let now = r.state.clamp(0, 255) as u8;
    let c = Claimed {
        id: r.id,
        state: r.claim_state.unwrap_or(r.state).clamp(0, 255) as u8,
        progress: r.progress.clamp(0, 100) as u8,
        attempt: r.attempt,
        provider_account_id: account,
        provider_task_id: r.provider_task_id,
        provider_detail: r.provider_detail,
        client_key: r.client_key,
        model: r.model,
        mode: r.mode,
        prompt: r.prompt,
        params: r.params,
        has_audio: r.has_audio,
        since_submit: r.since_submit_s.map(|s| Duration::try_from_secs_f64(s.max(0.0)).unwrap_or(Duration::ZERO)),
        since_created: Duration::try_from_secs_f64(r.since_created_s.max(0.0)).unwrap_or(Duration::ZERO),
        user_id: r.user_id,
        project_id: r.project_id,
        actor: r.actor,
        token,
    };
    if !queue::renew(&st.db, &c.lease(), st.cfg.lease).await? {
        return Err(lease_lost());
    }
    Ok(Held { c, now, device, resolution: r.resolution.clamp(0, 255) as u8 })
}

/// The answer that tells the laptop what the server decided. A reroute's answer carries the new key (its hand-out is
/// an audit row), this key's uploads and the new hold.
async fn decided(st: &AppState, h: &Held, next: Result<Next, Stop>) -> Result<Json<WorkAnswer>, ApiError> {
    let next = next.map_err(stopped)?;
    let id = h.c.id;
    let (state, attempt, account, code, reason): (i16, i32, Option<Uuid>, Option<String>, Option<String>) =
        sqlx::query_as("SELECT state, attempt, provider_account_id, error_code, error_reason FROM generations WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    let state = Some(state.clamp(0, 255) as u8);
    let answer = match next {
        Next::Wait(d) => WorkAnswer { next: Some("wait".into()), seconds: Some(d.as_secs_f64()), state, attempt: Some(attempt), ..WorkAnswer::default() },
        Next::Drop(d) => WorkAnswer { next: Some("drop".into()), seconds: Some(d.as_secs_f64()), ..WorkAnswer::default() },
        Next::Failed => WorkAnswer { next: Some("failed".into()), state, error_code: code, error_reason: reason, ..WorkAnswer::default() },
        Next::Reroute => {
            let account = account.ok_or_else(ApiError::internal)?;
            match work::hand_out(st, h.c.user_id, &h.device, id, account, "reroute").await {
                Ok(route) => WorkAnswer {
                    next: Some("reroute".into()),
                    state,
                    attempt: Some(attempt),
                    route: Some(route),
                    refs: Some(work::refs_of(st, id, account).await?),
                    max_cost_usd: ledger::open_hold(&st.db, id).await?.map(|(_, usd)| usd),
                    ..WorkAnswer::default()
                },
                Err(e) => {
                    // the new key cannot be handed out now: the row goes back to the queue and is claimed again later
                    tracing::warn!("generation {id}: the next key could not be handed out ({}); the row is given back", e.message);
                    let wait = queue::backoff(attempt);
                    let _ = queue::later(&st.db, &h.c.lease(), wait).await?;
                    WorkAnswer { next: Some("drop".into()), seconds: Some(wait.as_secs_f64()), ..WorkAnswer::default() }
                }
            }
        }
    };
    Ok(Json(answer))
}

/// `POST /v1/work/claim` (the app, with `X-Takes-Device`; body `{holding?: [ids]}`): one of the caller's own rows that
/// came from this device and is due, leased to this laptop -> the `Work` (with the route and a sealed key for the key
/// guard), or 204 when nothing is due or the laptop already holds four rows. It is today's claim (`queue::claim`: rows
/// that were started first, then the oldest; a queued row waits while its key has `max_in_flight` rows in hand) over
/// this person's and this device's rows only, followed by the checks the old worker made before anything left the
/// server (`work::start`). The hand-out is an audit row. 422 `no_device` without the header; 403 for an agent token;
/// 409 `guard_off` ("The key guard is not set up on the team server.") when the server has no key guard: no row is
/// taken then, and no plain key is ever sent instead.
pub async fn claim(State(st): State<AppState>, auth: Auth, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    if auth.agent.is_some() {
        return Err(app_only());
    }
    let device = device_of(&headers)?;
    // without a key guard nothing that needs a key is handed out; a take made with Google Flow needs none, so with
    // that option on the claim goes on (a row of a key is then given back by `hand_out`'s own refusal)
    if st.cfg.guard.is_none() && !crate::routing::flow_on(&st.db).await? {
        return Err(crate::guard::off());
    }
    let (_, body): (Value, ClaimBody) = read(&body)?;
    let holding: Option<Vec<Uuid>> = body.holding.map(|ids| ids.iter().filter_map(|t| t.trim().parse().ok()).collect());
    for _ in 0..CLAIM_TRIES {
        let Some(c) = queue::claim_for(&st.db, &st.cfg, auth.user_id, &device, holding.as_deref()).await? else {
            return Ok(StatusCode::NO_CONTENT.into_response());
        };
        match work::start(&st, &c).await {
            Ok(Start::Go(_)) => {}
            Ok(Start::Again) | Err(Stop::Lost) => continue,
            Err(e) => return Err(stopped(e)),
        }
        let handed = async {
            let route = work::hand_out(&st, auth.user_id, &device, c.id, c.provider_account_id, "claim").await?;
            work::clear_waiting(&st, &c).await?;
            work::work_of(&st, &c, route).await
        }
        .await;
        return match handed {
            Ok(w) => Ok(Json(w).into_response()),
            Err(e) => {
                // nobody got this lease: the row goes back to the queue
                let _ = queue::later(&st.db, &c.lease(), queue::backoff(c.attempt)).await;
                Err(e)
            }
        };
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

type Write = (State<AppState>, Auth, Path<String>, HeaderMap, Query<HashMap<String, String>>, Bytes);

/// `POST /v1/work/{id}/renew`: the laptop still works on the row (every 40 seconds) -> `{"ok": true, "guard": {url,
/// sealed, expires_at}}`: a fresh sealed key for the row's key, so the one the laptop has never runs out while it
/// works (`guard` is left out when none can be made now). Every other write extends the lease too, without a fresh
/// sealed key.
pub async fn renew((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, _): (Value, Value) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    let guard = work::fresh_guard(&st, &h.c).await;
    Ok(Json(WorkAnswer { guard, ..ok() }))
}

/// `POST /v1/work/{id}/uploaded` `{hash, upload: {id, valid_until?}}`: the reference `hash` of this row is at the
/// provider of the row's key now, under `id`, until `valid_until` (seconds since 1970) -> `{"ok": true}`. It is kept
/// for that key (`worker::keep_upload`: 20 hours when the provider names no end, and at most that on Kie), so the next
/// request that uses the file on that key does not send it again.
pub async fn uploaded((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, b): (Value, UploadedBody) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    let hash = Hash128::from_hex(b.hash.trim()).ok_or_else(|| bad_request("`hash` is not a file's hash."))?;
    let at = b.upload.id.trim();
    if at.is_empty() || at.len() > 4096 {
        return Err(bad_request("`upload.id` is the provider's id or address of the file."));
    }
    let found: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT f.id, a.provider FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id, provider_accounts a
          WHERE r.generation_id = $1 AND f.hash = $2 AND a.id = $3 LIMIT 1",
    )
    .bind(h.c.id)
    .bind(&hash.0[..])
    .bind(h.c.provider_account_id)
    .fetch_optional(&st.db)
    .await?;
    let (ref_id, provider) = found.ok_or_else(|| bad_request("That file is not one of this request's references."))?;
    let expires_at = b.upload.valid_until.map(|s| UNIX_EPOCH + Duration::from_secs(u64::try_from(s).unwrap_or(0)));
    worker::keep_upload(&st.db, h.c.provider_account_id, ref_id, &Uploaded { url: at.to_string(), expires_at }, provider == "kie").await?;
    through_the_guard(&st);
    Ok(Json(ok()))
}

/// `POST /v1/work/{id}/quote` `{usd}`: sent just before every first create; `usd` is the provider's own price for this
/// very request, `null` when the provider gives none. When the price is above the row's hold, the hold is raised to it
/// (`work::hold_quote`, the old worker's `hold_the_quote`); when that would pass a spending limit the row fails as
/// `over_limit` and the answer is `{"next": "failed"}`. Then the row is marked as being sent (state 5: from here on a
/// create may have reached the provider) -> `{"ok": true, "max_cost_usd": n}`: the most the provider may charge, which
/// the create carries. For a row that was claimed submitting (a resend under its key) nothing changes: it keeps the
/// hold it has.
pub async fn quote((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, b): (Value, QuoteBody) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    if !matches!(h.now, 0 | 5) {
        return Err(wrong_step(h.now));
    }
    if h.c.state == 0 {
        if let Some(usd) = b.usd.filter(|u| u.is_finite() && *u >= 0.0) {
            let route = st.providers.by_account(&st.db, h.c.provider_account_id).await?;
            match work::hold_quote(&st, &h.c, &route, usd).await {
                Ok(true) => {}
                Ok(false) => return decided(&st, &h, Ok(Next::Failed)).await,
                Err(e) => return Err(stopped(e)),
            }
        }
        // submitting only now, with every reference up: a laptop that stops before this line leaves a row nothing
        // was sent for
        if !queue::set_state(&st.db, &h.c.lease(), 5, 0).await? {
            return Err(lease_lost());
        }
    }
    let max_cost_usd = ledger::open_hold(&st.db, h.c.id).await?.map(|(_, usd)| usd);
    Ok(Json(WorkAnswer { ok: true, state: Some(5), max_cost_usd, ..WorkAnswer::default() }))
}

/// `POST /v1/work/{id}/task` `{task_id}`: the provider took the request -> `{"ok": true}`. The row is running (state
/// 1) with its task id (`queue::save_task`); the time-out counts from now. The same task id again changes nothing.
pub async fn task((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, b): (Value, TaskBody) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    let task_id = b.task_id.trim();
    if task_id.is_empty() || task_id.len() > 512 {
        return Err(bad_request("`task_id` is the provider's id of the task."));
    }
    match h.now {
        0 | 5 => {
            if h.now == 0 {
                // the task id is the only way back to a job the provider may charge for: it is kept all the same
                tracing::warn!("generation {}: its task id came before the app said it was about to send (no `quote`)", h.c.id);
            }
            // due at once: the laptop polls the task itself, and an app that comes back takes the row again without a wait
            if !queue::save_task_with(&st.db, &h.c.lease(), task_id, Duration::ZERO, Some(st.cfg.lease)).await? {
                return Err(lease_lost());
            }
            worker::clear_fault(&st, true, h.c.provider_account_id).await;
            if !crate::routing::is_flow(&st.db, h.c.provider_account_id).await? {
                through_the_guard(&st);
            }
            Ok(Json(ok()))
        }
        _ if h.c.provider_task_id.as_deref() == Some(task_id) => Ok(Json(ok())),
        other => Err(wrong_step(other)),
    }
}

/// `POST /v1/work/{id}/progress` `{percent?, queued?}`: the provider is still at it (not more often than every 5
/// seconds) -> `{"ok": true}`. The shown progress is the provider's percent kept within 1 to 95, or a guess that
/// climbs over the first 90 seconds when it gives none (`worker::progress_of`); `queued` changes nothing. This is also
/// where the time-out is decided: a task still queued or running `job_timeout` after it was sent fails as `timeout`
/// and the answer is `{"next": "failed"}`.
pub async fn progress((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, b): (Value, ProgressBody) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    if h.now != 1 {
        return Err(wrong_step(h.now));
    }
    let elapsed = h.c.since_submit.unwrap_or(Duration::ZERO);
    // a take made with Google Flow can wait for its person (a sign-in, a pause after Flow's warning): the helper has
    // its own time-outs for the making itself, so here only a whole day ends it
    let flow = crate::routing::is_flow(&st.db, h.c.provider_account_id).await?;
    if elapsed >= if flow { st.cfg.job_timeout.max(FLOW_TIMEOUT) } else { st.cfg.job_timeout } {
        let next = work::timed_out(&st, &h.c).await;
        return decided(&st, &h, next).await;
    }
    worker::clear_fault(&st, true, h.c.provider_account_id).await;
    if !flow {
        through_the_guard(&st);
    }
    if !b.queued {
        let p = worker::progress_of(b.percent.filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 100.0) as u8), elapsed);
        if p != h.c.progress && !queue::running_with(&st.db, &h.c.lease(), p, Duration::ZERO, Some(st.cfg.lease)).await? {
            return Err(lease_lost());
        }
    }
    Ok(Json(ok()))
}

/// `POST /v1/work/{id}/succeeded` `{files: [{kind, url}], cost_usd?}`: the provider finished -> `{"ok": true, "files":
/// [...]}` (the files under the kind the row itself says: a picture row's results are pictures). The row is
/// downloading (state 6) and its hold is settled, in one transaction (`queue::succeeded`): at what the provider
/// reports, or at the hold's own amount when it reports nothing. A reported figure below the price table's figure for
/// what was asked is not believed: the list price is settled (and an audit row `settle_below_list` says so). The
/// addresses are kept on the server, so a laptop that takes the row again later can fetch the result.
pub async fn succeeded((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, b): (Value, SucceededBody) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    match h.now {
        1 => {}
        6 | 7 => return Ok(Json(WorkAnswer { ok: true, files: Some(work::files_of(h.c.provider_detail.as_deref())), ..WorkAnswer::default() })),
        other => return Err(wrong_step(other)),
    }
    if b.files.is_empty() || b.files.len() > FILES_MAX {
        return Err(bad_request("`files` lists the provider's result files."));
    }
    let mut files = Vec::with_capacity(b.files.len());
    for f in &b.files {
        let kind = match f.kind.as_str() {
            "video" => OutKind::Video,
            "image" => OutKind::Image,
            "last_frame" => OutKind::LastFrame,
            _ => return Err(bad_request("A result file is a video, an image or a last_frame.")),
        };
        let url = f.url.trim();
        if url.is_empty() || url.len() > 4096 {
            return Err(bad_request("A result file needs its address."));
        }
        files.push(OutFile { kind, url: url.to_string() });
    }
    if !files.iter().any(|f| f.kind.is_result()) {
        return Err(bad_request("`files` has no result video or picture."));
    }
    let files = worker::results_of(&h.c, Some(is_picture_size(h.resolution)), files);
    // what the laptop says the provider charged is never settled below the price table's figure for what was asked
    let reported = b.cost_usd.filter(|c| c.is_finite() && *c >= 0.0);
    let list = match st.providers.by_account(&st.db, h.c.provider_account_id).await {
        Ok(route) => work::list_price(&st, &h.c, &route).await?,
        Err(_) => None,
    };
    let floor = match list {
        Some(list) => Some(list),
        // no price row any more: the hold, which started from it
        None => ledger::open_hold(&st.db, h.c.id).await?.map(|(_, usd)| usd),
    };
    let cost = match (reported, floor) {
        (Some(c), Some(f)) => Some(c.max(f)),
        (c, _) => c,
    };
    if !queue::succeeded_with(&st.db, &h.c.lease(), &files, cost, Some(st.cfg.lease)).await? {
        return Err(lease_lost());
    }
    if let (Some(c), Some(f)) = (reported, floor) {
        if c + worker::SAME_USD < f {
            tracing::warn!("generation {}: the reported charge is below the list price; the list price was settled", h.c.id);
            crate::auth::audit(&st.db, Some(h.c.user_id), "settle_below_list", &h.c.id.to_string(), json!({"reported": c, "list": f})).await;
        }
    }
    worker::clear_fault(&st, true, h.c.provider_account_id).await;
    if !crate::routing::is_flow(&st.db, h.c.provider_account_id).await? {
        through_the_guard(&st);
    }
    let files = files.into_iter().map(|f| takes_core::wire::WorkFile { kind: work::kind_name(f.kind).to_string(), url: f.url }).collect();
    Ok(Json(WorkAnswer { ok: true, files: Some(files), ..WorkAnswer::default() }))
}

/// `POST /v1/work/{id}/downloaded`: the full file is on the laptop -> `{"ok": true}`. The row is processing (state 7).
pub async fn downloaded((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, _): (Value, Value) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    match h.now {
        6 => {
            if !queue::downloaded_with(&st.db, &h.c.lease(), Some(st.cfg.lease)).await? {
                return Err(lease_lost());
            }
            worker::clear_fault(&st, true, h.c.provider_account_id).await;
            Ok(Json(ok()))
        }
        7 => Ok(Json(ok())),
        other => Err(wrong_step(other)),
    }
}

/// A small picture a laptop sent: a WebP by its first bytes, of at most `SMALL_PICTURE_MAX` bytes, whose size can be
/// read. Returns its width and height.
pub(crate) fn small_picture(bytes: &[u8]) -> Result<(u32, u32), ApiError> {
    let bad = || ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_picture", "That picture cannot be used: send a small WebP picture.");
    if bytes.len() > SMALL_PICTURE_MAX {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "That picture is too large. Send a small one, 512 KB at most."));
    }
    if picture_type(bytes).map(|(ext, _)| ext) != Some("webp") {
        return Err(bad());
    }
    image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|_| bad())?.into_dimensions().map_err(|_| bad())
}

/// `PUT /v1/work/{id}/poster` (the body is a WebP, its long side about 512 px): the small picture of the result ->
/// `{"ok": true, "hash": "<hex>"}`. It is put in the media folder under its own hash, where posters are kept;
/// `finished` names that hash. The lease is named in the header (or as `?lease=`).
pub async fn poster((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let h = held(&st, &auth, &headers, &q, &id, None).await?;
    if !matches!(h.now, 6 | 7) {
        return Err(wrong_step(h.now));
    }
    small_picture(&body)?;
    let hash = st.store.put_bytes(MediaKind::Poster, &body).map_err(|e| {
        tracing::error!("could not store a poster: {e}");
        ApiError::internal()
    })?;
    Ok(Json(WorkAnswer { ok: true, hash: Some(hash.to_hex()), ..WorkAnswer::default() }))
}

/// `POST /v1/work/{id}/finished` `{bytes, ext, width, height, duration_ms, has_audio, poster_hash, thumbhash?, extras?,
/// last_frame?, hash?}`: the take is done -> `{"ok": true}`. In one transaction (`queue::finished`) the row becomes
/// done (state 2) with the file's own size, length and sound, and its outputs are written: the poster (in the media
/// folder, as ever) and the original as an output that has no file on this server (`place` `laptop`, the maker's
/// device); the provider's extra files and last frame, when the laptop kept them, likewise. A picture row has no
/// length and no sound whatever is sent. 422 `no_poster` when the small picture was not sent first.
pub async fn finished((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, b): (Value, FinishedBody) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    if h.now != 7 {
        return Err(wrong_step(h.now));
    }
    let picture = is_picture_size(h.resolution);
    let ext = match (b.ext.trim().to_ascii_lowercase().as_str(), picture) {
        ("mp4", false) => "mp4",
        ("png", true) => "png",
        ("jpg" | "jpeg", true) => "jpg",
        ("webp", true) => "webp",
        _ => return Err(bad_request("`ext` is mp4 for a video, and png, jpg or webp for a picture.")),
    };
    const SIDE_MAX: u32 = 32_768;
    if b.bytes == 0 || b.width == 0 || b.height == 0 || b.width > SIDE_MAX || b.height > SIDE_MAX {
        return Err(bad_request("The file's size in bytes and its width and height are needed."));
    }
    let no_poster = || ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "no_poster", "Send the small picture first.");
    let poster = Hash128::from_hex(b.poster_hash.trim()).ok_or_else(no_poster)?;
    let stored = st.store.path(MediaKind::Poster, poster);
    let small = tokio::fs::read(&stored).await.map_err(|_| no_poster())?;
    let (poster_w, poster_h) = small_picture(&small).map_err(|_| no_poster())?;
    let thumbhash = match b.thumbhash.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        None => None,
        Some(t) => Some(base64::engine::general_purpose::STANDARD.decode(t).ok().filter(|t| t.len() <= 64).ok_or_else(|| bad_request("`thumbhash` is not a ThumbHash."))?),
    };
    let file_hash = b.hash.as_deref().and_then(|t| Hash128::from_hex(t.trim())).unwrap_or(Hash128([0; 16]));
    let duration_ms = if picture { 0 } else { b.duration_ms };
    let away = |kind: &'static str, ord: i32, hash: Hash128, bytes: u64, size: (u32, u32), duration_ms: u32| Output {
        kind,
        ord,
        hash,
        path: String::new(),
        bytes,
        width: size.0,
        height: size.1,
        duration_ms,
        thumbhash: None,
    };
    let mut outputs = vec![away("original", 0, file_hash, b.bytes, (b.width, b.height), duration_ms)];
    for n in 1..=b.extras.min(EXTRAS_MAX) {
        outputs.push(away("original", i32::try_from(n).unwrap_or(i32::MAX), Hash128([0; 16]), 0, (0, 0), 0));
    }
    if b.last_frame && !picture {
        outputs.push(away("last_frame", 0, Hash128([0; 16]), 0, (0, 0), 0));
    }
    let hex = poster.to_hex();
    outputs.push(Output {
        kind: "poster",
        ord: 0,
        hash: poster,
        path: format!("poster/{}/{hex}.webp", &hex[..2]),
        bytes: small.len() as u64,
        width: poster_w,
        height: poster_h,
        duration_ms: 0,
        thumbhash,
    });
    // Google Flow's own ids of the take's file, when the laptop sends them: kept with the take before it is marked
    // done, so the change that tells the other laptops "it is done" carries them. Only ids in Flow's own shape.
    let flow_id = |t: &Option<String>| t.as_deref().map(str::trim).filter(|t| !t.is_empty() && t.len() <= 64 && t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')).map(str::to_string);
    if let (Some(project), Some(media)) = (flow_id(&b.flow_project), flow_id(&b.flow_media)) {
        sqlx::query("UPDATE generations SET flow_project = $2, flow_media = $3 WHERE id = $1").bind(h.c.id).bind(project).bind(media).execute(&st.db).await?;
    }
    let done = Finished { width: b.width, height: b.height, duration_ms, has_audio: !picture && b.has_audio, outputs };
    if !queue::finished_at(&st.db, &h.c.lease(), &done, Some(OnLaptop { device: &h.device, ext })).await? {
        return Err(lease_lost());
    }
    Ok(Json(ok()))
}

/// `POST /v1/work/{id}/error` `{step, kind, status?, retry_after_s?, limit?, code?, reason?, sent?, message?}`:
/// something went wrong on the laptop; it reports what the provider said and the server decides what that means,
/// exactly as the old worker did (`work::on_report`): wait, note the key's fault, move to the next key, fail in
/// neutral words and close the hold. `kind` `guard` is the key guard's own trouble (it refused, or cannot be reached;
/// `code` is its word, `sent` whether the request may have gone on all the same): the take waits for the guard and
/// nothing is held against the key. The answer says what the laptop does next: `{"next": "wait", "seconds", "state", "attempt"}`,
/// `{"next": "drop", "seconds"}`, `{"next": "reroute", "route", "refs", "max_cost_usd", "state", "attempt"}` or
/// `{"next": "failed", "error_code", "error_reason"}`. `message` is kept on the server (the managers' history).
pub async fn error((State(st), auth, Path(id), headers, Query(q), body): Write) -> Result<Json<WorkAnswer>, ApiError> {
    let (v, b): (Value, WorkErrorBody) = read(&body)?;
    let h = held(&st, &auth, &headers, &q, &id, Some(&v)).await?;
    let step = Step::parse(b.step.trim()).ok_or_else(|| bad_request("`step` is upload, submit, poll, download or process."))?;
    if !step.fits(h.now) {
        return Err(wrong_step(h.now));
    }
    let message = work::detail_of(b.message.as_deref().unwrap_or("").trim());
    // the laptop's Google Flow helper could not make it: the take fails with the helper's own sentence (`reason`),
    // and is never offered to a key
    if matches!(b.kind.trim(), "failed" | "refused") && b.code.as_deref() == Some("flow") && crate::routing::is_flow(&st.db, h.c.provider_account_id).await? {
        let next = work::flow_failed(&st, &h.c, b.reason.as_deref().unwrap_or(""), &message).await;
        return decided(&st, &h, next).await;
    }
    let failure = || {
        let (code, reason) = (b.code.clone().unwrap_or_default(), b.reason.clone().unwrap_or_default());
        let detail = if message.is_empty() { format!("{code}: {reason}") } else { message.clone() };
        Failure { code, reason, detail }
    };
    let trouble = match b.kind.trim() {
        "busy" => Trouble::Provider(ProviderError::Busy {
            retry_after: b.retry_after_s.filter(|s| s.is_finite() && *s >= 0.0).map(|s| Duration::from_secs_f64(s.min(86_400.0))),
        }),
        "refused" => Trouble::Provider(ProviderError::Refused(failure())),
        "invalid" => Trouble::Provider(ProviderError::Invalid(message.clone())),
        "auth" => Trouble::Provider(ProviderError::Auth),
        "network" => Trouble::Provider(ProviderError::Network(message.clone())),
        "http" => Trouble::Provider(ProviderError::Http { status: b.status.unwrap_or(500), message: message.clone() }),
        "other" => Trouble::Provider(ProviderError::Other(message.clone())),
        "no_credit" => Trouble::Provider(ProviderError::NoCredit),
        "too_large" => Trouble::Provider(ProviderError::TooLarge { limit: b.limit.unwrap_or(0) }),
        "bad_url" => Trouble::Provider(ProviderError::BadUrl(message.clone())),
        "over_ceiling" => Trouble::Provider(ProviderError::OverCeiling),
        "failed" => Trouble::TaskFailed(failure()),
        "unreadable" => Trouble::Unreadable,
        "local" => Trouble::Local,
        "guard" => Trouble::Guard {
            code: b.code.as_deref().unwrap_or("").chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_').take(40).collect(),
            // not said: it may have gone on
            sent: b.sent.unwrap_or(true),
        },
        _ => return Err(bad_request("`kind` is not one this server knows.")),
    };
    let detail = if !message.is_empty() {
        message
    } else {
        match &trouble {
            Trouble::Provider(e) => e.to_string(),
            Trouble::TaskFailed(f) => f.detail.clone(),
            Trouble::Unreadable => "the result cannot be read".to_string(),
            Trouble::Local => "the app could not do this step on the laptop".to_string(),
            Trouble::Guard { code, .. } => format!("the key guard: {code}"),
        }
    };
    let next = work::on_report(&st, &h.c, step, trouble, &detail).await;
    decided(&st, &h, next).await
}
