//! The generation workers: each one claims a row, works one step of it and claims the next.
//!
//! A worker never holds a database transaction or a row lock across a provider call, a file upload or a download:
//! every write is its own statement, checked against the worker's lease token. While a step runs, the lease is renewed
//! every third of its length; when another worker turns out to hold the row, the step is dropped where it is.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value};
use takes_core::manifest::{is_picture_size, request_params, size_byte};
use takes_core::types::{picture_type_of, ref_ext, Hash128, Hash128Hasher, MediaKind};
use takes_media::Store;
use takes_providers::{FetchMax, Failure, Job, JobRef, OutFile, OutKind, Poll, Provider, ProviderError, RefUpload, Uploaded};
use tokio::sync::watch;
use uuid::Uuid;

use crate::fallback::{self, Next};
use crate::ledger::{self, HoldFor};
use crate::mediaproc::{self, Processed, ProcessedPicture};
use crate::queue::{self, Claimed, Finished, Lease, Output, Rerouted};
use crate::routing::Route;
use crate::AppState;

/// How long a row waits when its account's submit throttle is used up.
pub const THROTTLE_WAIT: Duration = Duration::from_secs(1);

/// The longest wait a provider's `Retry-After` can ask for.
pub(crate) const MAX_RETRY_AFTER: Duration = Duration::from_secs(600);

/// Why a step ended early.
#[derive(Debug)]
pub(crate) enum Stop {
    /// The lease ran out and another worker has the row: this worker must not touch it.
    Lost,
    Db(sqlx::Error),
    /// A state no step works on.
    State(u8),
}

impl From<sqlx::Error> for Stop {
    fn from(e: sqlx::Error) -> Stop {
        Stop::Db(e)
    }
}

/// Why an account cannot take a request now (Task 11): its key is refused, it has no credit, or it is switched off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ops {
    Auth,
    NoCredit,
    Off,
}

impl Ops {
    /// The words noted on the account for the manager's overview (none for a switch a manager made).
    pub(crate) fn fault_words(self) -> Option<&'static str> {
        match self {
            Ops::Auth => Some("key refused"),
            Ops::NoCredit => Some("no credit"),
            Ops::Off => None,
        }
    }
}

/// A queued request whose account cannot take it now waits, back in the queue without spending an attempt, and is
/// tried again every `ops_retry` until `ops_wait` has passed since the server took it in (counted from `received_at`,
/// ruling C5); then it fails: `provider_error` / `error` for a refused key, `provider_busy` / `busy` otherwise. Only for
/// a request nothing was made for at the provider (nothing sent yet, or a create the provider refused). A row claimed
/// submitting (an earlier create may have reached the provider) waits submitting, to be sent again under its key.
async fn ops_wait(state: &AppState, c: &Claimed, why: Ops, detail: &str) -> Result<(), Stop> {
    let db = &state.db;
    let lease = c.lease();
    if c.since_created >= state.cfg.ops_wait {
        let (code, reason) = if why == Ops::Auth { ("provider_error", "error") } else { ("provider_busy", "busy") };
        tracing::warn!("generation {}: {detail}; it waited {:?} for its account and fails", c.id, state.cfg.ops_wait);
        return written(queue::fail(db, &lease, code, reason, detail).await?);
    }
    tracing::info!("generation {}: {detail}; it waits for its account", c.id);
    if may_be_sent(c) {
        return written(queue::later(db, &lease, state.cfg.ops_retry).await?);
    }
    written(queue::wait_queued(db, &lease, state.cfg.ops_retry).await?)
}

/// Notes what went wrong with the account (a log line when even that fails: the job's own handling goes on).
pub(crate) async fn note_fault(state: &AppState, account: Uuid, why: Ops) {
    if let Some(words) = why.fault_words() {
        if let Err(e) = state.providers.note_fault(&state.db, account, words).await {
            tracing::warn!("provider account {account}: could not note the fault: {e}");
        }
    }
}

/// Clears the account's fault after a call that worked, when one is noted.
pub(crate) async fn clear_fault(state: &AppState, route_fault: bool, account: Uuid) {
    if route_fault {
        if let Err(e) = state.providers.clear_fault(&state.db, account).await {
            tracing::warn!("provider account {account}: could not clear the fault: {e}");
        }
    }
}

/// `Lost` when a leased write found the row leased to someone else.
fn written(ok: bool) -> Result<(), Stop> {
    if ok {
        Ok(())
    } else {
        Err(Stop::Lost)
    }
}

/// Claims and works rows until `stop` turns true (or its sender is dropped). Sleeps `cfg.idle_every` when nothing was
/// due; a stop ends that sleep at once.
pub async fn run(state: AppState, mut stop: watch::Receiver<bool>) {
    loop {
        if *stop.borrow() || stop.has_changed().is_err() {
            return;
        }
        let idle = match queue::claim(&state.db, &state.cfg).await {
            Ok(Some(c)) => {
                let id = c.id;
                if let Err(e) = step(&state, c).await {
                    tracing::warn!("generation {id}: {e}");
                }
                false
            }
            Ok(None) => true,
            Err(e) => {
                tracing::error!("the queue could not be read: {e}");
                true
            }
        };
        if idle {
            tokio::select! {
                _ = tokio::time::sleep(state.cfg.idle_every) => {}
                _ = stop.wait_for(|s| *s) => return,
            }
        }
    }
}

/// Works one step of a claimed row, by its state: queued (0) and submitting (5) are sent to the provider, running (1)
/// is polled, downloading (6) fetches the results, processing (7) makes the proxy, preview and poster (for a picture:
/// the picture to look at and the poster) and finishes it.
pub async fn step(state: &AppState, c: Claimed) -> Result<(), String> {
    let lease = c.lease();
    let work = async {
        match c.state {
            0 | 5 => submit(state, &c).await,
            1 => poll(state, &c).await,
            6 => download(state, &c).await,
            7 => process(state, &c).await,
            other => Err(Stop::State(other)),
        }
    };
    match keep_lease(state, lease, work).await {
        Ok(()) => Ok(()),
        Err(Stop::Lost) => Err("the lease ran out and another worker has the row; this worker stopped".to_string()),
        Err(Stop::Db(e)) => Err(format!("the database failed: {e}")),
        Err(Stop::State(s)) => Err(format!("state {s} is not worked on")),
    }
}

/// Runs `work` while renewing the lease every third of its length. Ends with `Lost` (dropping `work` where it is) as soon
/// as another worker holds the row.
async fn keep_lease(state: &AppState, lease: Lease, work: impl Future<Output = Result<(), Stop>>) -> Result<(), Stop> {
    let length = state.cfg.lease;
    let every = (length / 3).max(Duration::from_millis(10));
    let renew = async {
        let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        loop {
            tick.tick().await;
            match queue::renew(&state.db, &lease, length).await {
                Ok(true) => {}
                Ok(false) => match queue::holder(&state.db, lease.id).await {
                    // the step's own last write released it: nothing more to renew
                    Ok(None) => return std::future::pending::<()>().await,
                    Ok(Some(_)) => return,
                    Err(e) => tracing::warn!("generation {}: could not read the lease: {e}", lease.id),
                },
                Err(e) => tracing::warn!("generation {}: could not renew the lease: {e}", lease.id),
            }
        }
    };
    tokio::pin!(work);
    tokio::select! {
        biased;
        r = &mut work => r,
        () = renew => Err(Stop::Lost),
    }
}

/// A reference of the row, as the server stored it.
#[derive(sqlx::FromRow)]
struct RefFile {
    role: String,
    ref_id: Uuid,
    hash: Vec<u8>,
    ext: String,
    bytes: i64,
    /// The account's copy at the provider, when it still has more than `REUSE_MARGIN_SECS` left.
    reuse_url: Option<String>,
}

/// An upload at the provider is put in a new request only while it has more than this left (decision 8).
pub(crate) const REUSE_MARGIN_SECS: f64 = 2.0 * 3600.0;
/// How long an upload is kept when the adapter names no end, and the most a Kie upload is kept (Kie deletes at 24 h).
const UPLOAD_KEPT_SECS: f64 = 20.0 * 3600.0;

/// Keeps the provider's copy of a reference for the account (one row per account and reference; a new upload
/// replaces the old row). It ends at the adapter's time, or 20 h from now when it named none; `cut` (Kie) keeps it
/// 20 h at most. An upload never crosses accounts: another account uploads its own copy.
pub(crate) async fn keep_upload(db: &sqlx::PgPool, account: Uuid, ref_id: Uuid, up: &Uploaded, cut: bool) -> Result<(), sqlx::Error> {
    let left = up.expires_at.map(|t| match t.duration_since(std::time::SystemTime::now()) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    });
    let left = match left {
        Some(l) if cut => l.min(UPLOAD_KEPT_SECS),
        Some(l) => l,
        None => UPLOAD_KEPT_SECS,
    };
    sqlx::query(
        "INSERT INTO provider_uploads (provider_account_id, ref_id, url, expires_at) VALUES ($1, $2, $3, now() + make_interval(secs => $4))
         ON CONFLICT (provider_account_id, ref_id) DO UPDATE SET url = EXCLUDED.url, expires_at = EXCLUDED.expires_at, created_at = now()",
    )
    .bind(account)
    .bind(ref_id)
    .bind(&up.url)
    .bind(left)
    .execute(db)
    .await?;
    Ok(())
}

/// Uploads the references from the server's store and sends the job; saves the provider's task id at once.
async fn submit(state: &AppState, c: &Claimed) -> Result<(), Stop> {
    let db = &state.db;
    let lease = c.lease();
    // a switched-off person never spends: their queued request is cancelled before anything is uploaded (ruling C7)
    if c.state == 0 {
        let disabled: bool = sqlx::query_scalar("SELECT disabled FROM users WHERE id = $1").bind(c.user_id).fetch_optional(db).await?.unwrap_or(true);
        if disabled {
            tracing::info!("generation {}: its person is switched off; cancelled", c.id);
            return written(queue::cancel(db, &lease).await?);
        }
    }
    let route = match state.providers.by_account(db, c.provider_account_id).await {
        Ok(r) => r,
        // a submit that was cut off stays submitting: without the account it cannot be told whether a resend is safe,
        // and going back to queued would send it as new (the reason is in the server log, where the adapter is built)
        Err(_) if c.state == 5 => return written(queue::later(db, &lease, queue::backoff(c.attempt)).await?),
        Err(_) => {
            // nothing was sent: try again later
            let e = ProviderError::Other("the provider account could not be opened".to_string());
            return on_error(state, c, None, e).await;
        }
    };
    let provider = route.provider.clone();
    if c.state == 5 && !provider.idempotent_submit() {
        // a worker stopped in the middle of sending it: the provider may have a task, and a resend could charge twice
        let detail = "the server stopped while sending this request; it may or may not have reached the provider";
        return written(queue::fail(db, &lease, "submit_unknown", "unknown", detail).await?);
    }
    // a queued request on a switched-off account: nothing was sent, so it may wait (or go elsewhere)
    if c.state == 0 && !route.enabled {
        return ops_trouble(state, c, Ops::Off, "the provider account is switched off").await;
    }
    if !state.throttle.take(route.account_id, route.max_submits_per_10s) {
        return written(queue::later(db, &lease, THROTTLE_WAIT).await?);
    }
    // an upload the account already has is used again (the same address, so a resend after a crash carries the same
    // body under the same key); one that ends within 2 h is uploaded again
    let files: Vec<RefFile> = sqlx::query_as(
        "SELECT r.role, f.id AS ref_id, f.hash, f.ext, f.bytes,
                (SELECT u.url FROM provider_uploads u
                  WHERE u.provider_account_id = $2 AND u.ref_id = f.id AND u.expires_at > now() + make_interval(secs => $3)) AS reuse_url
           FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id
          WHERE r.generation_id = $1 ORDER BY r.role, r.ord",
    )
    .bind(c.id)
    .bind(route.account_id)
    .bind(REUSE_MARGIN_SECS)
    .fetch_all(db)
    .await?;
    let mut refs = Vec::with_capacity(files.len());
    for f in files {
        if let Some(url) = f.reuse_url {
            refs.push(JobRef { role: f.role, url });
            continue;
        }
        let Ok(hash) = <[u8; 16]>::try_from(f.hash.as_slice()).map(Hash128) else {
            let detail = format!("a stored reference hash is {} bytes long", f.hash.len());
            return written(queue::fail(db, &lease, "provider_error", "error", &detail).await?);
        };
        let path = state.store.ref_path(hash, &f.ext);
        let filename = format!("{}.{}", hash.to_hex(), f.ext);
        let content_type = ref_ext(&f.ext).map_or("application/octet-stream", |(_, t)| t);
        let upload = RefUpload { path: &path, filename: &filename, content_type, bytes: f.bytes.max(0) as u64 };
        match provider.upload_reference(&upload).await {
            Ok(up) => {
                keep_upload(db, route.account_id, f.ref_id, &up, route.provider_name == "kie").await?;
                refs.push(JobRef { role: f.role, url: up.url });
            }
            Err(e) => return on_error(state, c, None, e).await,
        }
    }
    let params = match &c.params {
        Value::Object(m) => request_params(m),
        _ => Map::new(),
    };
    let mut job = Job { model: c.model.clone(), mode: c.mode.clone(), prompt: c.prompt.clone(), params, refs, max_cost_usd: None, spec: Value::Null };
    // a first send asks the provider what this very request costs, where it says so, and holds that. A row claimed
    // submitting keeps the hold it has: its resend must carry the same body under the same key
    if c.state == 0 && !hold_the_quote(state, c, &route, &job).await? {
        return Ok(());
    }
    // the open hold is the most the provider may charge (none for a row taken in before the ledger existed)
    job.max_cost_usd = ledger::open_hold(db, c.id).await?.map(|(_, usd)| usd);
    // submitting only now, with every reference up: a crash before this line leaves a row nothing was sent for
    if c.state == 0 {
        written(queue::set_state(db, &lease, 5, 0).await?)?;
    }
    // the provider's idempotency key is the generation id (unique on the server, the same for every retry and resend);
    // `client_key` is unique per editor only, so two editors' requests could share it
    match provider.submit(&job, &c.id.to_string()).await {
        Ok(task_id) => {
            // the task id is the only way back to a job the provider may charge for: if it cannot be saved, the log keeps it
            let saved = match queue::save_task(db, &lease, &task_id, state.cfg.poll_every).await {
                Ok(saved) => saved,
                Err(e) => {
                    tracing::error!("generation {}: the provider took it as task {task_id}, but saving that failed: {e}", c.id);
                    return Err(e.into());
                }
            };
            if !saved {
                tracing::warn!("generation {}: the provider took it as task {task_id}, but another worker holds the row now", c.id);
            }
            clear_fault(state, route.fault, route.account_id).await;
            written(saved)
        }
        Err(e) => on_error(state, c, Some(provider.as_ref()), e).await,
    }
}

/// Two amounts closer than this are the same amount.
pub(crate) const SAME_USD: f64 = 1e-9;

/// Asks the provider what this very request costs, where it gives a quote (Revana does, Kie does not), and raises the
/// row's hold to it when it is above the list price the request was held at: a first frame or a short reference clip
/// can cost more than the list rate. The hold is the ceiling sent with the request, so the ceiling is then never below
/// the real price and the request is not refused for it. Without a quote nothing changes: the list hold stays.
/// `false`: the higher hold would pass a spending limit, and the request failed as `over_limit`.
async fn hold_the_quote(state: &AppState, c: &Claimed, route: &Route, job: &Job) -> Result<bool, Stop> {
    let db = &state.db;
    let quote = match route.provider.estimate(job).await {
        Ok(q) if q.is_finite() && q >= 0.0 => q,
        Ok(_) => return Ok(true),
        Err(e) => {
            tracing::debug!("generation {}: no quote ({e}); the list price stays held", c.id);
            return Ok(true);
        }
    };
    let Some((_, held)) = ledger::open_hold(db, c.id).await? else { return Ok(true) };
    let wanted = ledger::round_up_usd(quote * route.hold_margin);
    if wanted <= held + SAME_USD {
        return Ok(true);
    }
    let hold = HoldFor {
        generation: c.id,
        user: c.user_id,
        project: c.project_id,
        account: route.account_id,
        provider: &route.provider_name,
        model: &c.model,
        actor: &c.actor,
    };
    match queue::rehold(db, &c.lease(), &hold, wanted, &state.cfg.budget_tz).await? {
        Rerouted::Done => {
            tracing::info!("generation {}: the provider's quote is above the list price; the hold was raised to it", c.id);
            Ok(true)
        }
        Rerouted::OverLimit => {
            let detail = "the provider's quote is above the list price, and holding it would pass a spending limit";
            written(queue::fail(db, &c.lease(), "over_limit", "over_limit", detail).await?)?;
            Ok(false)
        }
        Rerouted::Lost => Err(Stop::Lost),
    }
}

/// An account that cannot take the request now (Task 11). No credit and a switched-off account offer it to the next
/// account at once (ruling C3); a refused key does when the ops wait has run out (Task 12). Otherwise it waits. A row
/// claimed submitting is never offered elsewhere: an earlier create may have reached this provider (`may_be_sent`).
async fn ops_trouble(state: &AppState, c: &Claimed, why: Ops, detail: &str) -> Result<(), Stop> {
    note_fault(state, c.provider_account_id, why).await;
    if !may_be_sent(c) && (why != Ops::Auth || c.since_created >= state.cfg.ops_wait) {
        let words = match why {
            Ops::Auth => "key refused",
            Ops::NoCredit => "no credit",
            Ops::Off => "switched off",
        };
        if let Next::Moved { .. } = fallback::try_next(state, c, words).await? {
            return Ok(());
        }
    }
    ops_wait(state, c, why, detail).await
}

/// What a provider error does to the row. `submitted_to` is the provider when the error came from the submit call
/// itself (not from an upload). The editor sees only the neutral code and reason; the error's text goes to
/// `provider_detail`.
async fn on_error(state: &AppState, c: &Claimed, submitted_to: Option<&dyn Provider>, e: ProviderError) -> Result<(), Stop> {
    let db = &state.db;
    let lease = c.lease();
    let detail = e.to_string();
    let last_try = i64::from(c.attempt) + 1 >= i64::from(state.cfg.max_attempts);
    let (lease_ref, detail_ref) = (&lease, detail.as_str());
    let fail = move |code: &'static str, reason: &'static str| queue::fail(db, lease_ref, code, reason, detail_ref);
    let no_idempotency = submitted_to.is_some_and(|p| !p.idempotent_submit());
    let ok = match e {
        // a create answered 409 (the key was used with another body): what the provider holds under it is not known,
        // and the request is never sent again under a new key (decision 9), whatever the provider
        ProviderError::Http { status: 409, .. } if submitted_to.is_some() => fail("submit_unknown", "unknown").await?,
        ProviderError::Refused(f) => refused(state, &lease, &f).await?,
        ProviderError::Invalid(_) => fail("invalid_input", "invalid").await?,
        // an upload address the server will not use, or a file past its limit: trying again changes nothing
        ProviderError::BadUrl(_) | ProviderError::TooLarge { .. } => fail("provider_error", "error").await?,
        // a refused key or no credit, from an upload or from the create (a definite refusal: no task was made): the
        // request waits for the account instead of failing (Task 11)
        ProviderError::Auth => return ops_trouble(state, c, Ops::Auth, &detail).await,
        ProviderError::NoCredit => return ops_trouble(state, c, Ops::NoCredit, &detail).await,
        // a create answered busy `fallback_after` times on this account: the next account, when it can take it
        // (the create was refused, so no task was made here; never when an earlier create may have reached it)
        ProviderError::Busy { .. }
            if submitted_to.is_some()
                && !may_be_sent(c)
                && i64::from(c.attempt) + 1 >= i64::from(state.cfg.fallback_after)
                && matches!(fallback::try_next(state, c, "busy").await?, Next::Moved { .. }) =>
        {
            return Ok(())
        }
        // the provider would charge more than the hold lets it: nothing was made. After `fallback_after` such answers
        // the next account, when it can take it; else it is queued again, so the next try asks for the quote again
        // and holds that. At the last try it fails as `over_ceiling`: never as "busy".
        ProviderError::OverCeiling
            if !may_be_sent(c)
                && i64::from(c.attempt) + 1 >= i64::from(state.cfg.fallback_after)
                && matches!(fallback::try_next(state, c, "over the ceiling").await?, Next::Moved { .. }) =>
        {
            return Ok(())
        }
        ProviderError::OverCeiling if !may_be_sent(c) && !last_try => queue::requeue(db, &lease, queue::backoff(c.attempt)).await?,
        ProviderError::OverCeiling => fail("over_ceiling", "over_ceiling").await?,
        ProviderError::Busy { .. } if last_try => fail("provider_busy", "busy").await?,
        ProviderError::Busy { retry_after } => {
            let wait = retry_after.map_or_else(|| queue::backoff(c.attempt), |d| d.min(MAX_RETRY_AFTER));
            tracing::info!("generation {}: the provider is busy; next try in {wait:?}", c.id);
            if may_be_sent(c) {
                // still submitting: an earlier create may have reached the provider, it is sent again under its key
                queue::retry_later(db, &lease, wait).await?
            } else {
                queue::requeue(db, &lease, wait).await?
            }
        }
        // without an idempotency key, a 4xx answer to the create is a definite refusal: no task was made
        ProviderError::Http { status, .. } if no_idempotency && status < 500 => fail("provider_error", "error").await?,
        // without an idempotency key, a request that may have left (a network error, a 5xx, an answer that cannot be
        // read) could have made a task: never resend it
        // (the key guard's trouble is a laptop's: the server's own calls carry the key and never meet it; should one
        // come, it is a passing trouble like a lost connection)
        ProviderError::Network(_) | ProviderError::Http { .. } | ProviderError::Other(_) | ProviderError::Guard { .. } if no_idempotency => {
            fail("submit_unknown", "unknown").await?
        }
        ProviderError::Network(_) | ProviderError::Http { .. } | ProviderError::Other(_) | ProviderError::Guard { .. } if last_try => fail("provider_error", "error").await?,
        ProviderError::Network(_) | ProviderError::Http { .. } | ProviderError::Other(_) | ProviderError::Guard { .. } => {
            let wait = queue::backoff(c.attempt);
            tracing::warn!("generation {}: {detail}; next try in {wait:?}", c.id);
            // the state stays: submitting when the create was sent (with an idempotency key: it may have made a task,
            // so it is sent again under the same key and never to another account), queued when only an upload failed
            queue::retry_later(db, &lease, wait).await?
        }
    };
    written(ok)
}

/// Whether an earlier create of the claimed row may have reached its provider: it was claimed submitting (a stop in the
/// middle of a send, or a create that was cut off or answered 5xx on a provider with an idempotency key). Such a row is
/// only ever sent again under its key, on its own account: the provider may have a task for it (Global Constraints:
/// fallback only when the first provider definitely has none, never after a network error).
pub(crate) fn may_be_sent(c: &Claimed) -> bool {
    c.state == 5
}

/// Fails the row with the provider's refusal in neutral words; the raw words stay in `provider_detail`.
async fn refused(state: &AppState, lease: &Lease, f: &Failure) -> Result<bool, sqlx::Error> {
    let (code, reason) = neutral_words(&f.code, &f.reason);
    queue::fail(&state.db, lease, &code, &reason, &f.detail).await
}

/// Asks the provider how a running job is doing. A job still queued or running is polled again after `poll_every`
/// without spending an attempt; so is one whose poll failed (a network error, busy, a key that may yet be fixed). Only
/// a real queued or running answer after the time-out (counted from `submitted_at`) ends a job as timed out: a poll that
/// fails after it is tried again, each time spending an attempt, and the time-out comes at the last attempt.
async fn poll(state: &AppState, c: &Claimed) -> Result<(), Stop> {
    let db = &state.db;
    let lease = c.lease();
    let every = state.cfg.poll_every;
    let Some(task_id) = c.provider_task_id.as_deref() else {
        return written(queue::fail(db, &lease, "provider_error", "error", "running without a provider task id").await?);
    };
    let elapsed = c.since_submit.unwrap_or(Duration::ZERO);
    let answer = match state.providers.by_account(db, c.provider_account_id).await {
        Ok(route) => {
            let answer = route.provider.poll(task_id).await;
            if answer.is_ok() {
                clear_fault(state, route.fault, route.account_id).await;
            }
            answer
        }
        Err(_) => Err(ProviderError::Other("the provider account could not be opened".to_string())),
    };
    let ok = match answer {
        // a refused key or no credit while the provider may still be making (and charging for) the video: asked again
        // every `ops_retry` without spending an attempt, until the time-out plus the ops wait (ruling C14)
        Err(e @ (ProviderError::Auth | ProviderError::NoCredit)) => {
            note_fault(state, c.provider_account_id, if e == ProviderError::Auth { Ops::Auth } else { Ops::NoCredit }).await;
            if elapsed >= state.cfg.job_timeout + state.cfg.ops_wait {
                queue::fail(db, &lease, "timeout", "timeout", &e.to_string()).await?
            } else {
                tracing::warn!("generation {}: polling failed: {e}; it waits for the account", c.id);
                queue::later(db, &lease, state.cfg.ops_retry).await?
            }
        }
        // a finished answer counts even when it comes after the time-out
        Ok(Poll::Succeeded { files, cost_usd }) => queue::succeeded(db, &lease, &results_of(c, None, files), cost_usd).await?,
        // the provider says the task is over, failed for a busy reason (or because every way left to make it would cost
        // more than the ceiling) and was not charged: the next account may take it
        Ok(Poll::Failed(f)) if matches!(neutral_words(&f.code, &f.reason).0.as_str(), "provider_busy" | "over_ceiling") => match fallback::try_next(state, c, "failed busy").await? {
            Next::Moved { .. } => return Ok(()),
            Next::Stay(_) => refused(state, &lease, &f).await?,
        },
        Ok(Poll::Failed(f)) | Err(ProviderError::Refused(f)) => refused(state, &lease, &f).await?,
        Ok(Poll::Queued | Poll::Running { .. }) if elapsed >= state.cfg.job_timeout => queue::fail(db, &lease, "timeout", "timeout", "").await?,
        Err(e) if elapsed >= state.cfg.job_timeout => {
            if i64::from(c.attempt) + 1 >= i64::from(state.cfg.max_attempts) {
                queue::fail(db, &lease, "timeout", "timeout", &e.to_string()).await?
            } else {
                tracing::warn!("generation {}: polling failed after the time-out: {e}; next poll in {every:?}", c.id);
                queue::retry_later(db, &lease, every).await?
            }
        }
        Ok(Poll::Queued) => queue::later(db, &lease, every).await?,
        Ok(Poll::Running { progress }) => {
            let p = progress_of(progress, elapsed);
            if p == c.progress {
                queue::later(db, &lease, every).await?
            } else {
                queue::running(db, &lease, p, every).await?
            }
        }
        Err(e) => {
            tracing::warn!("generation {}: polling failed: {e}; next poll in {every:?}", c.id);
            queue::later(db, &lease, every).await?
        }
    };
    written(ok)
}

/// The result files under the kind the row itself says: a picture row's results are pictures and a video row's are
/// videos. `picture`: the row's model makes pictures (its size byte says so, whatever its sizes are called); the old
/// worker, which has no size byte at hand, reads the size's name. What the adapter read from the provider's answer
/// (its model name, its file names) is only a hint. A last frame stays a last frame.
pub(crate) fn results_of(c: &Claimed, picture: Option<bool>, mut files: Vec<OutFile>) -> Vec<OutFile> {
    let picture = picture.unwrap_or_else(|| c.params.get("resolution").and_then(Value::as_str).and_then(size_byte).is_some_and(is_picture_size));
    let kind = if picture { OutKind::Image } else { OutKind::Video };
    for f in files.iter_mut().filter(|f| f.kind.is_result()) {
        f.kind = kind;
    }
    files
}

/// The progress shown while the provider runs a job: the provider's own value kept within 1..=95, or, when it gives
/// none, a guess that climbs from 1 to 95 over the first 90 s after the submit.
pub(crate) fn progress_of(provider: Option<u8>, since_submit: Duration) -> u8 {
    match provider {
        Some(p) => p.clamp(1, 95),
        None => (1 + since_submit.as_secs().saturating_mul(94) / 90).min(95) as u8,
    }
}

/// Downloads the results into the media folder (`fetch_into_media`) and moves the row on: processing (7) when they are
/// in, failed as unreadable when the provider definitely cannot give them (an empty file, a 4xx answer), or
/// `server_trouble` when the download may work later (a network error, busy, a 5xx answer) or the server itself could
/// not write them. The work folder is gone before the row's state changes.
async fn download(state: &AppState, c: &Claimed) -> Result<(), Stop> {
    let db = &state.db;
    let lease = c.lease();
    let every = state.cfg.poll_every;
    let files = queue::saved_files(c.provider_detail.as_deref());
    let (Some(task_id), true) = (c.provider_task_id.as_deref(), files.iter().any(|f| f.kind.is_result())) else {
        return written(queue::fail(db, &lease, "bad_output", "unreadable", "no result file was saved").await?);
    };
    let route = match state.providers.by_account(db, c.provider_account_id).await {
        Ok(r) => r,
        Err(_) => {
            tracing::warn!("generation {}: the provider account could not be opened; the download waits", c.id);
            return written(queue::later(db, &lease, every).await?);
        }
    };
    let ok = match fetch_into_media(state, c, route.provider.as_ref(), task_id, &files).await? {
        Fetched::Kept => {
            clear_fault(state, route.fault, route.account_id).await;
            queue::downloaded(db, &lease).await?
        }
        Fetched::Unreadable(detail) => queue::fail(db, &lease, "bad_output", "unreadable", &detail).await?,
        Fetched::Wait(detail, wait) => server_trouble(state, c, &detail, wait).await?,
        // a refused key or no credit: the paid video is fetched once the account is fixed; no attempt is spent until
        // the time-out plus the ops wait, counted from the submit (Task 11)
        Fetched::OpsWait(detail, why) => {
            note_fault(state, route.account_id, why).await;
            if c.since_submit.unwrap_or(Duration::ZERO) >= state.cfg.job_timeout + state.cfg.ops_wait {
                queue::fail(db, &lease, "bad_output", "unreadable", &detail).await?
            } else {
                tracing::warn!("generation {}: {detail}; the download waits for the account", c.id);
                queue::later(db, &lease, state.cfg.ops_retry).await?
            }
        }
    };
    written(ok)
}

/// The step could not be done now (the server's disk or media folder, a download cut off, a busy provider): the row
/// spends an attempt and waits `wait` (the provider's `Retry-After`, at most `MAX_RETRY_AFTER`) or else
/// `backoff(attempt)`, keeping its state; at the last attempt it fails as `provider_error` / `error`. The words stay in
/// `provider_detail` and the server log.
async fn server_trouble(state: &AppState, c: &Claimed, detail: &str, wait: Option<Duration>) -> Result<bool, sqlx::Error> {
    let lease = c.lease();
    if i64::from(c.attempt) + 1 >= i64::from(state.cfg.max_attempts) {
        tracing::error!("generation {}: {detail}; no tries left", c.id);
        return queue::fail(&state.db, &lease, "provider_error", "error", detail).await;
    }
    let wait = wait.map_or_else(|| queue::backoff(c.attempt), |d| d.min(MAX_RETRY_AFTER));
    tracing::error!("generation {}: {detail}; next try in {wait:?}", c.id);
    queue::retry_later(&state.db, &lease, wait).await
}

/// How a download ended.
enum Fetched {
    /// The first video is at `original_path` (a picture at `picture_path`), the other non-empty videos at
    /// `extra_path`, each last frame that is a picture at `last_frame_path`.
    Kept,
    /// The provider definitely cannot give a usable result (an empty first file, a refusal, a 4xx answer); its words.
    Unreadable(String),
    /// The download may work later (cut off, busy, a 5xx answer), or the server could not write into its media folder:
    /// try again after the provider's `Retry-After` when it gave one, else after the backoff.
    Wait(String, Option<Duration>),
    /// The account's key was refused or it has no credit: wait for the account (Task 11).
    OpsWait(String, Ops),
}

/// Whether a failed download may work when tried again later: `Some(retry_after)` for a network error, a busy provider,
/// a 5xx answer or any other passing trouble; `None` for a definite no (a refusal, an input or key error, a 4xx answer).
pub(crate) fn retry_download(e: &ProviderError) -> Option<Option<Duration>> {
    match e {
        ProviderError::Busy { retry_after } => Some(*retry_after),
        ProviderError::Network(_) | ProviderError::Other(_) | ProviderError::NoCredit | ProviderError::Guard { .. } => Some(None),
        ProviderError::Http { status, .. } if !(400..500).contains(status) => Some(None),
        // an address the server will not fetch and a file past the limit stay that way however often they are tried
        ProviderError::Http { .. }
        | ProviderError::Refused(_)
        | ProviderError::Invalid(_)
        | ProviderError::Auth
        | ProviderError::TooLarge { .. }
        | ProviderError::BadUrl(_)
        | ProviderError::OverCeiling => None,
    }
}

/// Fetches the results into `<media>/tmp/<id>/<lease token>/` (one try per step: a try that may work later is another
/// step, after a backoff), then moves the first file to `original_path` and every other non-empty one to `extra_path`.
/// A picture model's result must be a PNG, JPEG or WebP by its first bytes (else it is unreadable) and is kept under
/// that type (`picture_path`). Only a worker that still holds the lease moves the files (`Lost` otherwise). The work
/// folder is removed however this ends, also when it is dropped mid-download.
async fn fetch_into_media(state: &AppState, c: &Claimed, provider: &dyn Provider, task_id: &str, wanted: &[OutFile]) -> Result<Fetched, Stop> {
    let work = WorkDir::new(&state.cfg.media_dir, c.id, c.token);
    if let Err(e) = work.fresh() {
        return Ok(Fetched::Wait(format!("could not make the download folder: {e}"), None));
    }
    let files = match provider.fetch_outputs(task_id, wanted, work.path(), &FetchMax { video_bytes: state.cfg.max_output_bytes, image_bytes: state.cfg.max_frame_bytes }).await {
        Ok(f) => f,
        Err(e @ (ProviderError::Auth | ProviderError::NoCredit)) => {
            let why = if e == ProviderError::Auth { Ops::Auth } else { Ops::NoCredit };
            return Ok(Fetched::OpsWait(e.to_string(), why));
        }
        Err(e) => {
            tracing::warn!("generation {}: the download failed: {e}", c.id);
            return Ok(match retry_download(&e) {
                Some(wait) => Fetched::Wait(e.to_string(), wait),
                None => Fetched::Unreadable(e.to_string()),
            });
        }
    };
    // a last frame the adapter could not fetch is simply not in the answer; a video that failed would have failed the call
    let kept: Vec<(OutKind, PathBuf)> = files.into_iter().map(|(w, p)| (w.kind, p)).collect();
    let first = kept.iter().find(|(k, _)| k.is_result());
    let first_len = match first {
        Some((_, f)) => tokio::fs::metadata(f).await.map_or(0, |m| m.len()),
        None => 0,
    };
    if first_len == 0 {
        return Ok(Fetched::Unreadable("the provider's result file is empty".to_string()));
    }
    // a picture is kept under the type its first bytes say; a file that is no picture is no result
    let picture_ext = match first {
        Some((OutKind::Image, f)) => match picture_type_of(f) {
            Some((ext, _)) => Some(ext),
            None => return Ok(Fetched::Unreadable("the provider's result is not a PNG, JPEG or WebP picture".to_string())),
        },
        _ => None,
    };
    // only the lease's holder may move the files: a worker whose lease ran out stops here
    written(queue::renew(&state.db, &c.lease(), state.cfg.lease).await?)?;
    if let Err(e) = keep_files(&state.cfg.media_dir, c.id, &kept, picture_ext).await {
        return Ok(Fetched::Wait(format!("could not move the result into the media folder: {e}"), None));
    }
    Ok(Fetched::Kept)
}

/// How a processing step ended.
enum Made {
    Done(Finished),
    /// The result is not a video ffmpeg can read; the tool's words.
    Unreadable(String),
    /// The server could not write its own files.
    Wait(String),
}

/// The processing step (state 7): makes the proxy, preview and poster from the original (`mediaproc::process`; for a
/// picture the picture to look at and the poster, `make_picture`), puts them in the store and finishes the row in one
/// transaction (`queue::finished`). A result that is not a readable video or picture fails as `bad_output` /
/// `unreadable`; a server that cannot write its files gets `server_trouble`. The original is kept either way, and the
/// work folder is gone before the row changes.
async fn process(state: &AppState, c: &Claimed) -> Result<(), Stop> {
    let db = &state.db;
    let lease = c.lease();
    let ok = match make_outputs(state, c).await? {
        Made::Done(f) => queue::finished(db, &lease, &f).await?,
        Made::Unreadable(detail) => {
            tracing::warn!("generation {}: the result cannot be read: {detail}", c.id);
            queue::fail(db, &lease, "bad_output", "unreadable", &detail).await?
        }
        Made::Wait(detail) => server_trouble(state, c, &detail, None).await?,
    };
    written(ok)
}

/// Runs ffmpeg in `<media>/tmp/<id>/<lease token>/` and puts the three files in the store. Only a worker that still holds
/// the lease stores anything (`Lost` otherwise). The work folder is removed however this ends: when the step is dropped
/// mid-ffmpeg the tool is killed and the folder removed; once the store writes have started, the blocking task that
/// owns the folder removes it when it ends.
async fn make_outputs(state: &AppState, c: &Claimed) -> Result<Made, Stop> {
    let saved = queue::saved_files(c.provider_detail.as_deref());
    // a picture model's result
    if saved.iter().any(|f| f.kind == OutKind::Image) {
        return make_picture(state, c).await;
    }
    let media = state.cfg.media_dir.clone();
    let original = original_path(&media, c.id);
    if !original.is_file() {
        return Ok(Made::Unreadable("the downloaded result is not in the media folder".to_string()));
    }
    let work = WorkDir::new(&media, c.id, c.token);
    if let Err(e) = work.fresh() {
        return Ok(Made::Wait(format!("could not make the processing folder: {e}")));
    }
    let processed = match mediaproc::process(&state.cfg, &original, work.path(), c.has_audio).await {
        Ok(p) => p,
        Err(mediaproc::ProcessError::Unreadable(e)) => return Ok(Made::Unreadable(e)),
        // ffmpeg or ffprobe would not start: the server's fault, retried with a backoff
        Err(mediaproc::ProcessError::Server(e)) => return Ok(Made::Wait(e)),
    };
    // only the lease's holder stores the files: a worker whose lease ran out stops here
    written(queue::renew(&state.db, &c.lease(), state.cfg.lease).await?)?;
    let store = state.store.clone();
    let extras = saved.iter().filter(|f| f.kind == OutKind::Video).count().saturating_sub(1);
    let last_frames = saved.iter().filter(|f| f.kind == OutKind::LastFrame).count();
    let id = c.id;
    let stored = tokio::task::spawn_blocking(move || {
        let made = store_outputs(&store, &media, id, &processed, extras, last_frames);
        drop(work);
        made
    })
    .await;
    Ok(match stored {
        Ok(Ok(f)) => Made::Done(f),
        Ok(Err(e)) => Made::Wait(format!("could not store the processed files: {e}")),
        Err(e) => Made::Wait(format!("storing the processed files stopped: {e}")),
    })
}

/// The processing step of a picture: makes the picture to look at and the poster from the downloaded original
/// (`mediaproc::process_picture`) in the work folder and puts them in the store, as `make_outputs` does for a video.
async fn make_picture(state: &AppState, c: &Claimed) -> Result<Made, Stop> {
    let media = state.cfg.media_dir.clone();
    let Some(original) = picture_original(&media, c.id) else {
        return Ok(Made::Unreadable("the downloaded result is not in the media folder".to_string()));
    };
    let work = WorkDir::new(&media, c.id, c.token);
    if let Err(e) = work.fresh() {
        return Ok(Made::Wait(format!("could not make the processing folder: {e}")));
    }
    let processed = match mediaproc::process_picture(&state.cfg, &original, work.path()).await {
        Ok(p) => p,
        Err(mediaproc::ProcessError::Unreadable(e)) => return Ok(Made::Unreadable(e)),
        Err(mediaproc::ProcessError::Server(e)) => return Ok(Made::Wait(e)),
    };
    // only the lease's holder stores the files: a worker whose lease ran out stops here
    written(queue::renew(&state.db, &c.lease(), state.cfg.lease).await?)?;
    let store = state.store.clone();
    let stored = tokio::task::spawn_blocking(move || {
        let made = store_picture(&store, &media, &original, &processed);
        drop(work);
        made
    })
    .await;
    Ok(match stored {
        Ok(Ok(f)) => Made::Done(f),
        Ok(Err(e)) => Made::Wait(format!("could not store the processed files: {e}")),
        Err(e) => Made::Wait(format!("storing the processed files stopped: {e}")),
    })
}

/// Puts one made file in the store (the write is atomic) and gives its `outputs` row.
fn stored_output(store: &Store, media: &Path, kind: MediaKind, made: &Path, size: (u32, u32), duration_ms: u32, thumbhash: Option<Vec<u8>>) -> std::io::Result<Output> {
    let hash = store.put_file(kind, made)?;
    let stored = store.path(kind, hash);
    let bytes = std::fs::metadata(&stored)?.len();
    Ok(Output { kind: kind.dir(), ord: 0, hash, path: relative(media, &stored), bytes, width: size.0, height: size.1, duration_ms, thumbhash })
}

/// Puts a picture's poster and its picture to look at in the store and lists the `outputs` rows: the original with its
/// own hash, place and size, and the two made files. The row is shown with the picture's size, no length and no sound.
fn store_picture(store: &Store, media: &Path, original: &Path, p: &ProcessedPicture) -> std::io::Result<Finished> {
    let (hash, bytes) = hash_file(original)?;
    let outputs = vec![
        Output { kind: "original", ord: 0, hash, path: relative(media, original), bytes, width: p.width, height: p.height, duration_ms: 0, thumbhash: None },
        stored_output(store, media, MediaKind::Poster, &p.poster, p.poster_size, 0, Some(p.thumbhash.clone()))?,
        stored_output(store, media, MediaKind::Picture, &p.picture, p.picture_size, 0, None)?,
    ];
    Ok(Finished { width: p.width, height: p.height, duration_ms: 0, has_audio: false, outputs })
}

/// Puts the proxy, preview and poster in the store (each write atomic) and lists the `outputs` rows: the original with
/// its own hash and place, each of the provider's `extras` extra files that was kept (kind `original`, ord n,
/// unprocessed), and the three made files.
fn store_outputs(store: &Store, media: &Path, id: Uuid, p: &Processed, extras: usize, last_frames: usize) -> std::io::Result<Finished> {
    let (w, h, ms) = (p.probe.width, p.probe.height, p.probe.duration_ms);
    let file = |kind: &'static str, ord: i32, path: &Path, size: (u32, u32), duration_ms: u32| -> std::io::Result<Output> {
        let (hash, bytes) = hash_file(path)?;
        Ok(Output { kind, ord, hash, path: relative(media, path), bytes, width: size.0, height: size.1, duration_ms, thumbhash: None })
    };
    let mut outputs = vec![file("original", 0, &original_path(media, id), (w, h), ms)?];
    for n in 1..=extras {
        let extra = extra_path(media, id, n);
        if extra.is_file() {
            outputs.push(file("original", i32::try_from(n).unwrap_or(i32::MAX), &extra, (0, 0), 0)?);
        }
    }
    for k in 0..last_frames {
        let path = last_frame_path(media, id, k);
        if !path.is_file() {
            continue;
        }
        match jpeg_size(&path) {
            Ok(size) => outputs.push(file("last_frame", i32::try_from(k).unwrap_or(i32::MAX), &path, size, 0)?),
            Err(e) => tracing::warn!("generation {id}: the last frame {k} is not a JPEG ({e}); it is not kept"),
        }
    }
    let made = [
        (MediaKind::Poster, &p.poster, p.poster_size, 0, Some(p.thumbhash.clone())),
        (MediaKind::Preview, &p.preview, mediaproc::preview_size(w, h), ms, None),
        (MediaKind::Proxy, &p.proxy, (w, h), ms, None),
    ];
    for (kind, path, size, duration_ms, thumbhash) in made {
        outputs.push(stored_output(store, media, kind, path, size, duration_ms, thumbhash)?);
    }
    Ok(Finished { width: w, height: h, duration_ms: ms, has_audio: p.probe.has_audio, outputs })
}

/// The content hash and length of the file at `path`, read in pieces.
fn hash_file(path: &Path) -> std::io::Result<(Hash128, u64)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Hash128Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok((hasher.finish(), total));
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
}

/// `path` relative to the media folder with `/` between the parts, as `outputs.path` holds it (the whole path when it
/// is somewhere else).
fn relative(media: &Path, path: &Path) -> String {
    match path.strip_prefix(media) {
        Ok(rel) => rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// Moves the first downloaded video to `original_path` and every other non-empty video to `extra_path` (numbered among
/// the videos from 1; an empty extra is left behind, and so removed with the work folder). A picture model's first
/// picture goes to `picture_path` under `picture_ext` (the type its first bytes said); only one picture is asked for,
/// so a further one is not kept. Each last frame that is a JPEG goes to `last_frame_path` (numbered among the last
/// frames from 0); one that is empty or not a JPEG is not kept (one warning) and never fails the video.
async fn keep_files(media_dir: &Path, id: Uuid, files: &[(OutKind, PathBuf)], picture_ext: Option<&str>) -> std::io::Result<()> {
    let original = original_path(media_dir, id);
    if let Some(dir) = original.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let (mut videos, mut frames) = (0usize, 0usize);
    for (kind, f) in files {
        match kind {
            OutKind::Image => {
                let n = videos;
                videos += 1;
                match picture_ext.filter(|_| n == 0) {
                    Some(ext) => tokio::fs::rename(f, picture_path(media_dir, id, ext)).await?,
                    None => tracing::warn!("generation {id}: the provider gave more than the one picture asked for; picture {n} is not kept"),
                }
            }
            OutKind::Video => {
                let n = videos;
                videos += 1;
                if n == 0 {
                    tokio::fs::rename(f, &original).await?;
                } else if tokio::fs::metadata(f).await.is_ok_and(|m| m.len() > 0) {
                    tokio::fs::rename(f, extra_path(media_dir, id, n)).await?;
                } else {
                    tracing::warn!("generation {id}: the provider's result file {n} is empty; it is not kept");
                }
            }
            OutKind::LastFrame => {
                let n = frames;
                frames += 1;
                let (src, ok) = (f.clone(), tokio::fs::metadata(f).await.is_ok_and(|m| m.len() > 0));
                let is_picture = ok && tokio::task::spawn_blocking(move || jpeg_size(&src).is_ok()).await.unwrap_or(false);
                if is_picture {
                    tokio::fs::rename(f, last_frame_path(media_dir, id, n)).await?;
                } else {
                    tracing::warn!("generation {id}: the provider's last frame {n} is empty or not a JPEG; it is not kept");
                }
            }
        }
    }
    Ok(())
}

/// A download's work folder `<media>/tmp/<id>/<lease token>/`, removed when this is dropped. Each lease has its own,
/// so a worker whose lease ran out never writes into the new holder's files.
struct WorkDir {
    /// `<media>/tmp/<id>`
    parent: PathBuf,
    /// `<media>/tmp/<id>/<lease token>`
    path: PathBuf,
}

impl WorkDir {
    /// Removes what an earlier, cut-off step of this row left under `<media>/tmp/<id>/`.
    fn new(media_dir: &Path, id: Uuid, token: Uuid) -> WorkDir {
        let parent = media_dir.join("tmp").join(id.to_string());
        remove_all(&parent);
        WorkDir { path: parent.join(token.to_string()), parent }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    /// An empty folder for the next try.
    fn fresh(&self) -> std::io::Result<()> {
        let _ = std::fs::remove_dir_all(&self.path);
        std::fs::create_dir_all(&self.path)
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        remove_all(&self.path);
        // only when no other lease's folder is left in it
        let _ = std::fs::remove_dir(&self.parent);
    }
}

/// Removes the folder `path` and everything in it. A tool that was just killed may still hold a file open for a
/// moment (Windows then refuses the delete), so a failed removal is tried again a few times, 20 ms apart.
fn remove_all(path: &Path) {
    for _ in 0..25 {
        match std::fs::remove_dir_all(path) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    tracing::warn!("could not remove the work folder {}", path.display());
}

/// Where a generation's downloaded result lives: `<media>/original/<first 2 hex of id>/<id>.mp4`.
pub fn original_path(media_dir: &Path, id: Uuid) -> PathBuf {
    let hex = id.simple().to_string();
    media_dir.join("original").join(&hex[..2]).join(format!("{id}.mp4"))
}

/// Where the provider's `n`-th extra result file (n from 1, for example a last frame) is kept beside the original:
/// `<media>/original/<first 2 hex of id>/<id>.<n>.mp4`. The processing step decides what each one is.
pub fn extra_path(media_dir: &Path, id: Uuid, n: usize) -> PathBuf {
    let hex = id.simple().to_string();
    media_dir.join("original").join(&hex[..2]).join(format!("{id}.{n}.mp4"))
}

/// Where a picture model's downloaded result lives: `<media>/original/<first 2 hex of id>/<id>.<ext>`, `ext` being
/// the picture's own type (`png`, `jpg` or `webp`). The `outputs` row of the original holds this place.
pub fn picture_path(media_dir: &Path, id: Uuid, ext: &str) -> PathBuf {
    let hex = id.simple().to_string();
    media_dir.join("original").join(&hex[..2]).join(format!("{id}.{ext}"))
}

/// The extension of an original's stored place (`outputs.path`, for example `original/ab/<id>.png`): `png`; "" when
/// it has none.
pub fn stored_ext(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, ext)| ext)
}

/// The downloaded picture of generation `id`, whichever of the three types it has; `None` when there is none.
fn picture_original(media_dir: &Path, id: Uuid) -> Option<PathBuf> {
    ["png", "jpg", "webp"].iter().map(|ext| picture_path(media_dir, id, ext)).find(|path| path.is_file())
}

/// The size of a file that really is a JPEG (the first bytes say what it is, not its name: a WebP or a page is refused).
fn jpeg_size(path: &Path) -> Result<(u32, u32), String> {
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?;
    match reader.format() {
        Some(image::ImageFormat::Jpeg) => reader.into_dimensions().map_err(|e| e.to_string()),
        other => Err(format!("it is {other:?}")),
    }
}

/// Where the provider's `n`-th last frame (n from 0, a JPEG) is kept: `<media>/original/<first 2 hex of id>/<id>.last<n>.jpg`.
pub fn last_frame_path(media_dir: &Path, id: Uuid, n: usize) -> PathBuf {
    let hex = id.simple().to_string();
    media_dir.join("original").join(&hex[..2]).join(format!("{id}.last{n}.jpg"))
}

/// The longest code or reason word written to `error_code` / `error_reason`.
const WORD_MAX: usize = 40;

/// A provider's refusal code and reason as the editor may see them: each a short word of `a-z`, `0-9` and `_`, after
/// capitals are lowered and `-` and spaces become `_`. A content refusal whose reason is not such a word stays a
/// content refusal with the reason `refused`; anything else that is not plain (markup, long text, other letters)
/// becomes `provider_error` / `error`. The raw words stay in `provider_detail`.
pub(crate) fn neutral_words(code: &str, reason: &str) -> (String, String) {
    let tidy = |w: &str| -> String { w.chars().map(|c| if c == '-' || c == ' ' { '_' } else { c.to_ascii_lowercase() }).collect() };
    let plain = |w: &str| !w.is_empty() && w.len() <= WORD_MAX && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    let (code, reason) = (tidy(code), tidy(reason));
    match (plain(&code), plain(&reason)) {
        (true, true) => (code, reason),
        (true, false) if code == "content_policy" => (code, "refused".to_string()),
        _ => ("provider_error".to_string(), "error".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(code: &str, reason: &str) -> (String, String) {
        (code.to_string(), reason.to_string())
    }

    #[test]
    fn only_short_plain_words_reach_the_editor() {
        assert_eq!(neutral_words("content_policy", "real_person"), words("content_policy", "real_person"));
        assert_eq!(neutral_words("content_policy", "copyright2"), words("content_policy", "copyright2"));
        // capitals, dashes and spaces are tidied first
        assert_eq!(neutral_words("Content-Policy", "Real Person"), words("content_policy", "real_person"));
        assert_eq!(neutral_words("CONTENT POLICY", "real-person"), words("content_policy", "real_person"));
        // a content refusal with an odd reason is still a refusal
        for odd in ["a face <b>", "", "é", &"a".repeat(41)[..]] {
            assert_eq!(neutral_words("content_policy", odd), words("content_policy", "refused"), "{odd:?}");
        }
        for (code, reason) in [("<b>", "x"), ("", "x"), ("x", ""), ("x", &"a".repeat(41)[..]), ("é", "x"), ("internal error!", "x")] {
            assert_eq!(neutral_words(code, reason), words("provider_error", "error"), "{code:?} {reason:?}");
        }
        assert_eq!(neutral_words("x", &"a".repeat(40)), words("x", &"a".repeat(40)));
    }

    #[test]
    fn progress_stays_within_1_and_95_while_running() {
        assert_eq!(progress_of(Some(0), Duration::ZERO), 1);
        assert_eq!(progress_of(Some(40), Duration::from_secs(500)), 40);
        assert_eq!(progress_of(Some(100), Duration::ZERO), 95);
        // without the provider's value: 1 + seconds * 94 / 90, at most 95
        assert_eq!(progress_of(None, Duration::ZERO), 1);
        assert_eq!(progress_of(None, Duration::from_millis(999)), 1);
        assert_eq!(progress_of(None, Duration::from_secs(45)), 48);
        assert_eq!(progress_of(None, Duration::from_secs(90)), 95);
        assert_eq!(progress_of(None, Duration::from_secs(10_000)), 95);
        assert_eq!(progress_of(None, Duration::MAX), 95);
    }

    #[test]
    fn results_live_under_the_first_two_hex_of_the_id() {
        let id: Uuid = "ab12cd34-0000-4000-8000-000000000001".parse().unwrap();
        let media = Path::new("D:/with space/media");
        assert_eq!(original_path(media, id), media.join("original").join("ab").join(format!("{id}.mp4")));
        assert_eq!(extra_path(media, id, 1), media.join("original").join("ab").join(format!("{id}.1.mp4")));
        assert_eq!(last_frame_path(media, id, 0), media.join("original").join("ab").join(format!("{id}.last0.jpg")));
        assert_eq!(last_frame_path(media, id, 2), media.join("original").join("ab").join(format!("{id}.last2.jpg")));
    }

    #[test]
    fn a_work_folder_is_removed_when_dropped() {
        let media = std::env::temp_dir().join(format!("takes worker test {}", Uuid::new_v4()));
        let (id, token) = (Uuid::new_v4(), Uuid::new_v4());
        let leftover = media.join("tmp").join(id.to_string()).join("an-earlier-lease");
        std::fs::create_dir_all(&leftover).unwrap();
        std::fs::write(leftover.join("0.mp4"), b"half").unwrap();
        let w = WorkDir::new(&media, id, token);
        assert!(!leftover.exists(), "an earlier cut-off download's files are removed");
        w.fresh().unwrap();
        std::fs::write(w.path().join("0.mp4"), b"bytes").unwrap();
        drop(w);
        assert!(!media.join("tmp").join(id.to_string()).exists());
        let _ = std::fs::remove_dir_all(&media);
    }
}
