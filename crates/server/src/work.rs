//! Making on the laptop (docs/v2/LAPTOP.md): the server's half of the worker.
//!
//! The app on the maker's laptop does what `worker.rs` did (it uploads the references, asks for the price, sends the
//! request, polls, fetches the result and makes the small picture) and tells the server each step over the `work`
//! routes (`http/work.rs`). Everything that was decided here stays decided here: which key a row goes to, the
//! in-flight limits, holds and settlements, what an error means and what a failure is called. The decisions below are
//! `worker.rs`'s own (`on_error`, `ops_trouble`, `ops_wait`, `server_trouble`, the arms of `poll` and `download`), made
//! with the same `queue`, `ledger`, `routing` and `fallback` functions; what differs is that a laptop keeps its row
//! from the first upload to the last write, so a decision ends in an answer to the laptop (`Next`) and a short wait
//! leaves the row with it.
//!
//! The laptop is never handed a key. `hand_out` gives it a sealed key that only the key guard can open (`guard.rs`),
//! and a renewal of its lease a fresh one. Trouble with the guard itself is no trouble with the provider or its key
//! (`guard_trouble`).
//!
//! The row a decision reads is a `queue::Claimed` whose `state` is the state the try in hand began in
//! (`generations.claim_state`): what the old worker's claim read. So `worker::may_be_sent` means here what it meant
//! there: an earlier create may have reached the provider.

use std::time::Duration;

use serde_json::{json, Map, Value};
use takes_core::manifest::request_params;
use takes_core::wire::{FetchLimits, Work, WorkFile, WorkGuard, WorkRef, WorkRoute, WorkUpload};
use takes_providers::{Failure, OutKind, Provider, ProviderError, RefFacts};
use tokio::sync::watch;
use uuid::Uuid;

use crate::error::ApiError;
use crate::fallback;
use crate::ledger::{self, Asked, HoldFor};
use crate::queue::{self, Back, Claimed, Rerouted};
use crate::routing::Route;
use crate::worker::{self, Ops, Stop};
use crate::AppState;

/// A wait of up to this long leaves the row with its laptop (`wait`); a longer one gives it back (`drop`), so a key
/// that is refused or out of credit does not fill a laptop's places.
pub const KEEP_WAIT: Duration = Duration::from_secs(30);

/// The most characters of a laptop's own words that are kept in `provider_detail`.
const DETAIL_MAX: usize = 2000;

/// How long a take waits before its laptop tries the key guard again.
const GUARD_RETRY: Duration = Duration::from_secs(15);

/// Who has the row while a decision is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// A claim that has not handed the row out yet: whatever is decided, the row is given back.
    Claim,
    /// A laptop works on the row: a short wait keeps it there.
    Laptop,
}

/// What the server decided, as the laptop is told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// The row stays with the laptop, which goes on from the row's state after this long.
    Wait(Duration),
    /// The row was given back; it is not handed out again before this long has passed.
    Drop(Duration),
    /// The row is queued on another key, still leased to the laptop.
    Reroute,
    /// The row failed (state 3); its hold is closed.
    Failed,
}

/// The step of the laptop an error came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Upload,
    Submit,
    Poll,
    Download,
    Process,
}

impl Step {
    pub fn parse(text: &str) -> Option<Step> {
        Some(match text {
            "upload" => Step::Upload,
            "submit" => Step::Submit,
            "poll" => Step::Poll,
            "download" => Step::Download,
            "process" => Step::Process,
            _ => return None,
        })
    }

    /// The states of a row this step belongs to.
    pub fn fits(self, state: u8) -> bool {
        match self {
            Step::Upload | Step::Submit => matches!(state, 0 | 5),
            Step::Poll => state == 1,
            Step::Download => state == 6,
            Step::Process => state == 7,
        }
    }
}

/// What went wrong on the laptop.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// A call to the provider failed.
    Provider(ProviderError),
    /// A poll answered: the task is over, failed.
    TaskFailed(Failure),
    /// The result is empty, or no video or picture.
    Unreadable,
    /// The laptop could not do its own part (its disk, its folders, a file it cannot read).
    Local,
    /// The key guard refused, or could not be reached: the provider gave no answer, and its key is not to blame.
    /// `code` is the guard's own word (or the laptop's `guard_unreachable`); `sent`: the request may have been passed
    /// on to the provider all the same.
    Guard { code: String, sent: bool },
}

fn written(ok: bool) -> Result<(), Stop> {
    if ok {
        Ok(())
    } else {
        Err(Stop::Lost)
    }
}

/// The laptop's own words, cut to what is kept.
pub fn detail_of(words: &str) -> String {
    words.chars().take(DETAIL_MAX).collect()
}

/// Puts the row back for `delay`: with its laptop when the wait is short, given back when it is long (or when no
/// laptop has it yet).
async fn back(st: &AppState, c: &Claimed, hold: Hold, how: Back, delay: Duration) -> Result<Next, Stop> {
    let keep = (hold == Hold::Laptop && delay <= KEEP_WAIT).then_some(st.cfg.lease);
    written(queue::put_back(&st.db, &c.lease(), how, delay, keep).await?)?;
    Ok(if keep.is_some() { Next::Wait(delay) } else { Next::Drop(delay) })
}

async fn fail(st: &AppState, c: &Claimed, code: &str, reason: &str, detail: &str) -> Result<Next, Stop> {
    written(queue::fail(&st.db, &c.lease(), code, reason, detail).await?)?;
    Ok(Next::Failed)
}

/// Fails the row with the provider's refusal in neutral words (`worker::neutral_words`); the raw words stay in
/// `provider_detail`.
async fn refused(st: &AppState, c: &Claimed, f: &Failure) -> Result<Next, Stop> {
    let (code, reason) = worker::neutral_words(&f.code, &f.reason);
    fail(st, c, &code, &reason, &f.detail).await
}

/// Offers the row to the next key of its model's list (`fallback::try_next`). `true`: it is queued there now; a laptop
/// that has the row keeps it.
async fn try_next(st: &AppState, c: &Claimed, hold: Hold, why: &str) -> Result<bool, Stop> {
    let keep = (hold == Hold::Laptop).then_some(st.cfg.lease);
    Ok(matches!(fallback::try_next_with(st, c, why, keep).await?, fallback::Next::Moved { .. }))
}

/// What a move to the next key is called for whoever has the row.
fn moved(hold: Hold) -> Next {
    match hold {
        Hold::Laptop => Next::Reroute,
        // the row is queued on the new key and due at once: the claim takes it again
        Hold::Claim => Next::Drop(Duration::ZERO),
    }
}

/// `worker::ops_wait`: a row whose key cannot take it now waits, without spending an attempt, and is tried again
/// every `ops_retry` until `ops_wait` has passed since the server took the request in; then it fails.
async fn ops_wait(st: &AppState, c: &Claimed, hold: Hold, why: Ops, detail: &str) -> Result<Next, Stop> {
    if c.since_created >= st.cfg.ops_wait {
        let (code, reason) = if why == Ops::Auth { ("provider_error", "error") } else { ("provider_busy", "busy") };
        tracing::warn!("generation {}: {detail}; it waited {:?} for its account and fails", c.id, st.cfg.ops_wait);
        return fail(st, c, code, reason, detail).await;
    }
    tracing::info!("generation {}: {detail}; it waits for its account", c.id);
    if worker::may_be_sent(c) {
        return back(st, c, hold, Back::Later, st.cfg.ops_retry).await;
    }
    back(st, c, hold, Back::WaitQueued, st.cfg.ops_retry).await
}

/// `worker::ops_trouble`: the key's fault is noted; no credit and a switched-off key offer the row to the next key at
/// once, a refused key when the ops wait has run out; otherwise the row waits for its key.
async fn ops_trouble(st: &AppState, c: &Claimed, hold: Hold, why: Ops, detail: &str) -> Result<Next, Stop> {
    worker::note_fault(st, c.provider_account_id, why).await;
    if !worker::may_be_sent(c) && (why != Ops::Auth || c.since_created >= st.cfg.ops_wait) {
        let words = match why {
            Ops::Auth => "key refused",
            Ops::NoCredit => "no credit",
            Ops::Off => "switched off",
        };
        if try_next(st, c, hold, words).await? {
            return Ok(moved(hold));
        }
    }
    ops_wait(st, c, hold, why, detail).await
}

/// `worker::on_error`: what a provider error at an upload or at the create does to the row. `submitted_to` is the
/// provider when the error came from the create itself.
async fn on_error(st: &AppState, c: &Claimed, hold: Hold, submitted_to: Option<&dyn Provider>, e: ProviderError, detail: &str) -> Result<Next, Stop> {
    let last_try = i64::from(c.attempt) + 1 >= i64::from(st.cfg.max_attempts);
    let fallback_due = i64::from(c.attempt) + 1 >= i64::from(st.cfg.fallback_after);
    let no_idempotency = submitted_to.is_some_and(|p| !p.idempotent_submit());
    let sent = worker::may_be_sent(c);
    match e {
        // a create answered 409 (the key was used with another body): never sent again under a new key
        ProviderError::Http { status: 409, .. } if submitted_to.is_some() => fail(st, c, "submit_unknown", "unknown", detail).await,
        ProviderError::Refused(f) => refused(st, c, &f).await,
        ProviderError::Invalid(_) => fail(st, c, "invalid_input", "invalid", detail).await,
        ProviderError::BadUrl(_) | ProviderError::TooLarge { .. } => fail(st, c, "provider_error", "error", detail).await,
        ProviderError::Auth => ops_trouble(st, c, hold, Ops::Auth, detail).await,
        ProviderError::NoCredit => ops_trouble(st, c, hold, Ops::NoCredit, detail).await,
        ProviderError::Busy { retry_after } => {
            // a create answered busy `fallback_after` times on this key: the next key, when it can take it
            if submitted_to.is_some() && !sent && fallback_due && try_next(st, c, hold, "busy").await? {
                return Ok(moved(hold));
            }
            if last_try {
                return fail(st, c, "provider_busy", "busy", detail).await;
            }
            let wait = retry_after.map_or_else(|| queue::backoff(c.attempt), |d| d.min(worker::MAX_RETRY_AFTER));
            tracing::info!("generation {}: the provider is busy; next try in {wait:?}", c.id);
            // still submitting: an earlier create may have reached the provider, it is sent again under its key
            back(st, c, hold, if sent { Back::RetryLater } else { Back::Requeue }, wait).await
        }
        ProviderError::OverCeiling => {
            if !sent && fallback_due && try_next(st, c, hold, "over the ceiling").await? {
                return Ok(moved(hold));
            }
            if !sent && !last_try {
                // queued again, so the next try asks for the quote again and holds that
                return back(st, c, hold, Back::Requeue, queue::backoff(c.attempt)).await;
            }
            fail(st, c, "over_ceiling", "over_ceiling", detail).await
        }
        // without an idempotency key, a 4xx answer to the create is a definite refusal: no task was made
        ProviderError::Http { status, .. } if no_idempotency && status < 500 => fail(st, c, "provider_error", "error", detail).await,
        // without an idempotency key, a request that may have left could have made a task: never resend it
        ProviderError::Network(_) | ProviderError::Http { .. } | ProviderError::Other(_) if no_idempotency => fail(st, c, "submit_unknown", "unknown", detail).await,
        ProviderError::Network(_) | ProviderError::Http { .. } | ProviderError::Other(_) if last_try => fail(st, c, "provider_error", "error", detail).await,
        // the key guard's trouble comes from a laptop as `Trouble::Guard` and never gets here; should it, it is a
        // passing trouble like a lost connection
        ProviderError::Network(_) | ProviderError::Http { .. } | ProviderError::Other(_) | ProviderError::Guard { .. } => {
            let wait = queue::backoff(c.attempt);
            tracing::warn!("generation {}: {detail}; next try in {wait:?}", c.id);
            // the state stays: submitting when the create was sent, queued when only an upload failed
            back(st, c, hold, Back::RetryLater, wait).await
        }
    }
}

/// A laptop could not get a request through the key guard (it refused, or cannot be reached). Nothing is held
/// against the provider or its key: no fault is noted on the key, no attempt is spent and the row is not moved to
/// another key. The take waits with its laptop and is tried again every `GUARD_RETRY` until the guard is back;
/// managers read why on the Keys page (`guard::state`). One case ends the take: a create that may have been passed on
/// to a provider that takes no idempotency key is never sent again (`submit_unknown`), as with a lost connection.
async fn guard_trouble(st: &AppState, c: &Claimed, step: Step, code: &str, sent: bool, detail: &str) -> Result<Next, Stop> {
    if st.providers.guard.note(code) {
        tracing::warn!("generation {}: {detail}; takes wait for the key guard", c.id);
        crate::auth::audit(&st.db, Some(c.user_id), "guard_trouble", code, json!({"generation": c.id.to_string(), "step": format!("{step:?}").to_lowercase(), "said": detail})).await;
    }
    if step == Step::Submit && sent {
        let resend_is_safe = match st.providers.by_account(&st.db, c.provider_account_id).await {
            Ok(route) => route.provider.idempotent_submit(),
            Err(_) => false,
        };
        if !resend_is_safe {
            return fail(st, c, "submit_unknown", "unknown", detail).await;
        }
    }
    // nothing reached the provider in this try and no earlier create may have: the row is queued again, so the next
    // try starts with the quote. Otherwise the state stays (a create is sent again under its idempotency key, a
    // task is asked about again, a result is fetched again)
    let how = if matches!(step, Step::Upload | Step::Submit) && !sent && !worker::may_be_sent(c) { Back::WaitQueued } else { Back::Later };
    back(st, c, Hold::Laptop, how, GUARD_RETRY).await
}

/// `worker::server_trouble`: the step could not be done now; the row spends an attempt and waits, keeping its state,
/// and fails as `provider_error` at the last attempt.
async fn server_trouble(st: &AppState, c: &Claimed, hold: Hold, detail: &str, wait: Option<Duration>) -> Result<Next, Stop> {
    if i64::from(c.attempt) + 1 >= i64::from(st.cfg.max_attempts) {
        tracing::error!("generation {}: {detail}; no tries left", c.id);
        return fail(st, c, "provider_error", "error", detail).await;
    }
    let wait = wait.map_or_else(|| queue::backoff(c.attempt), |d| d.min(worker::MAX_RETRY_AFTER));
    tracing::warn!("generation {}: {detail}; next try in {wait:?}", c.id);
    back(st, c, hold, Back::RetryLater, wait).await
}

/// `worker::hold_the_quote`, with the quote the laptop got from the provider: the row's hold is raised to it when it
/// is above the list price the request was held at (the old hold released as `requoted`, the limits checked again).
/// The hold is the ceiling sent with the request, so the ceiling is never below the real price. A quote that is not
/// above the hold changes nothing: a hold is never lowered. `false`: the higher hold would pass a spending limit, and
/// the request failed as `over_limit`.
pub(crate) async fn hold_quote(st: &AppState, c: &Claimed, route: &Route, quote: f64) -> Result<bool, Stop> {
    let db = &st.db;
    let Some((_, held)) = ledger::open_hold(db, c.id).await? else { return Ok(true) };
    let wanted = ledger::round_up_usd(quote * route.hold_margin);
    if wanted <= held + worker::SAME_USD {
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
    match queue::rehold(db, &c.lease(), &hold, wanted, &st.cfg.budget_tz).await? {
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

/// A task still queued or running at the provider `job_timeout` after it was sent: the row fails as `timeout`.
pub(crate) async fn timed_out(st: &AppState, c: &Claimed) -> Result<Next, Stop> {
    fail(st, c, "timeout", "timeout", "").await
}

/// What a laptop's report of an error does to the row it works on.
pub(crate) async fn on_report(st: &AppState, c: &Claimed, step: Step, trouble: Trouble, detail: &str) -> Result<Next, Stop> {
    let hold = Hold::Laptop;
    let every = st.cfg.poll_every;
    let since_submit = c.since_submit.unwrap_or(Duration::ZERO);
    match (step, trouble) {
        // the key guard, not the provider: the take waits for it
        (step, Trouble::Guard { code, sent }) => guard_trouble(st, c, step, &code, sent, detail).await,
        // the laptop could not read its own copy of a reference: tried again like any passing trouble
        (Step::Upload | Step::Submit, Trouble::Local | Trouble::Unreadable) => on_error(st, c, hold, None, ProviderError::Other(detail.to_string()), detail).await,
        (Step::Upload, Trouble::Provider(e)) => on_error(st, c, hold, None, e, detail).await,
        (Step::Submit, Trouble::Provider(e)) => match st.providers.by_account(&st.db, c.provider_account_id).await {
            Ok(route) => on_error(st, c, hold, Some(route.provider.as_ref()), e, detail).await,
            // whether a resend is safe cannot be told without the key's provider: never send it again
            Err(_) => fail(st, c, "submit_unknown", "unknown", detail).await,
        },
        (Step::Upload | Step::Submit, Trouble::TaskFailed(f)) => refused(st, c, &f).await,

        // the task is over, failed for a busy reason (or because it would cost more than the ceiling) and was not
        // charged: the next key may take it
        (Step::Poll, Trouble::TaskFailed(f)) => {
            if matches!(worker::neutral_words(&f.code, &f.reason).0.as_str(), "provider_busy" | "over_ceiling") && try_next(st, c, hold, "failed busy").await? {
                return Ok(Next::Reroute);
            }
            refused(st, c, &f).await
        }
        // a refused key or no credit while the provider may still be making (and charging for) the video: asked again
        // every `ops_retry` without spending an attempt, until the time-out plus the ops wait
        (Step::Poll, Trouble::Provider(e @ (ProviderError::Auth | ProviderError::NoCredit))) => {
            worker::note_fault(st, c.provider_account_id, if e == ProviderError::Auth { Ops::Auth } else { Ops::NoCredit }).await;
            if since_submit >= st.cfg.job_timeout + st.cfg.ops_wait {
                return fail(st, c, "timeout", "timeout", detail).await;
            }
            tracing::warn!("generation {}: polling failed: {detail}; it waits for the account", c.id);
            back(st, c, hold, Back::Later, st.cfg.ops_retry).await
        }
        (Step::Poll, Trouble::Provider(ProviderError::Refused(f))) => refused(st, c, &f).await,
        // any other failed poll: asked again without spending an attempt; after the time-out each one spends an
        // attempt and the time-out comes at the last
        (Step::Poll, _) => {
            if since_submit >= st.cfg.job_timeout {
                if i64::from(c.attempt) + 1 >= i64::from(st.cfg.max_attempts) {
                    return fail(st, c, "timeout", "timeout", detail).await;
                }
                return back(st, c, hold, Back::RetryLater, every).await;
            }
            back(st, c, hold, Back::Later, every).await
        }

        // a refused key or no credit: the paid result is fetched once the key is fixed
        (Step::Download, Trouble::Provider(e @ (ProviderError::Auth | ProviderError::NoCredit))) => {
            worker::note_fault(st, c.provider_account_id, if e == ProviderError::Auth { Ops::Auth } else { Ops::NoCredit }).await;
            if since_submit >= st.cfg.job_timeout + st.cfg.ops_wait {
                return fail(st, c, "bad_output", "unreadable", detail).await;
            }
            tracing::warn!("generation {}: {detail}; the download waits for the account", c.id);
            back(st, c, hold, Back::Later, st.cfg.ops_retry).await
        }
        (Step::Download, Trouble::Provider(e)) => match worker::retry_download(&e) {
            Some(wait) => server_trouble(st, c, hold, detail, wait).await,
            None => fail(st, c, "bad_output", "unreadable", detail).await,
        },
        (Step::Download | Step::Process, Trouble::Unreadable | Trouble::TaskFailed(_)) => fail(st, c, "bad_output", "unreadable", detail).await,
        (Step::Download | Step::Process, _) => server_trouble(st, c, hold, detail, None).await,
    }
}

/// What a claim found before it hands the row out.
pub enum Start {
    /// Hand it out; the key it goes with.
    Go(Route),
    /// The row was ended or put back: look for another one.
    Again,
}

/// The checks the old worker made on a claimed row before anything left the server (`worker::submit`, and the first
/// lines of `poll` and `download`): the key can be opened and takes new work, a row that may have been sent is only
/// sent again where that is safe, and the key's submit throttle has room.
pub(crate) async fn start(st: &AppState, c: &Claimed) -> Result<Start, Stop> {
    let db = &st.db;
    let hold = Hold::Claim;
    let opened = st.providers.by_account(db, c.provider_account_id).await;
    match c.state {
        0 | 5 => {
            let route = match opened {
                Ok(r) => r,
                // a submit that was cut off stays submitting: without the key it cannot be told whether a resend is safe
                Err(_) if c.state == 5 => {
                    back(st, c, hold, Back::Later, queue::backoff(c.attempt)).await?;
                    return Ok(Start::Again);
                }
                Err(_) => {
                    let words = "the provider account could not be opened";
                    on_error(st, c, hold, None, ProviderError::Other(words.to_string()), words).await?;
                    return Ok(Start::Again);
                }
            };
            if c.state == 5 && !route.provider.idempotent_submit() {
                // a laptop stopped in the middle of sending it: the provider may have a task, and a resend could charge twice
                let detail = "the app stopped while sending this request; it may or may not have reached the provider";
                fail(st, c, "submit_unknown", "unknown", detail).await?;
                return Ok(Start::Again);
            }
            if c.state == 0 && !route.enabled {
                ops_trouble(st, c, hold, Ops::Off, "the provider account is switched off").await?;
                return Ok(Start::Again);
            }
            if !st.throttle.take(route.account_id, route.max_submits_per_10s) {
                back(st, c, hold, Back::Later, worker::THROTTLE_WAIT).await?;
                return Ok(Start::Again);
            }
            Ok(Start::Go(route))
        }
        1 | 6 | 7 => {
            if c.state == 1 && c.provider_task_id.is_none() {
                fail(st, c, "provider_error", "error", "running without a provider task id").await?;
                return Ok(Start::Again);
            }
            if c.state == 6 && (c.provider_task_id.is_none() || !queue::saved_files(c.provider_detail.as_deref()).iter().any(|f| f.kind.is_result())) {
                fail(st, c, "bad_output", "unreadable", "no result file was saved").await?;
                return Ok(Start::Again);
            }
            match opened {
                Ok(route) => Ok(Start::Go(route)),
                Err(_) => {
                    tracing::warn!("generation {}: the provider account could not be opened; it waits", c.id);
                    back(st, c, hold, Back::Later, st.cfg.poll_every).await?;
                    Ok(Start::Again)
                }
            }
        }
        other => Err(Stop::State(other)),
    }
}

/// Whether `base_url` is an address on this computer.
fn local_address(base_url: &str) -> bool {
    url::Url::parse(base_url).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).is_some_and(|host| {
        host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1" || host == "[::1]" || host == "::1"
    })
}

/// Seals the key of the row's account for the laptop `user` works on at `device` (only the key guard can open it;
/// the key itself is never handed out), and writes the audit row of the hand-out first (`key_handed_out`: who, which
/// key, which generation, why, and until when the sealed key is good; never the key or the sealed key). Called for
/// the answer of a claim (`why` `claim`) and of a reroute (`reroute`). A renewal of the lease brings a fresh sealed
/// key for the same hand-out and writes no further row (`fresh_guard`). 409 `guard_off` when the server has no key
/// guard. `local_ok` is true only when this server itself runs in development against a provider address on this
/// computer (the stand-in).
pub async fn hand_out(st: &AppState, user: Uuid, device: &str, generation: Uuid, account: Uuid, why: &str) -> Result<WorkRoute, ApiError> {
    if crate::routing::is_flow(&st.db, account).await? {
        return flow_route(st, generation, account).await;
    }
    let guard = st.cfg.guard.as_ref().ok_or_else(crate::guard::off)?;
    let mut route = st.providers.open_for_laptop(&st.db, account, guard, generation, user).await?;
    route.local_ok = route.local_ok && local_address(&route.base_url);
    // how this key's provider wants the row's model written (kept with the provider's price of the model)
    let spec: Option<Value> = sqlx::query_scalar("SELECT t.spec FROM price_table t JOIN generations g ON g.model = t.model WHERE g.id = $1 AND t.provider = $2")
        .bind(generation)
        .bind(&route.provider)
        .fetch_optional(&st.db)
        .await?
        .flatten();
    route.spec = spec.unwrap_or(Value::Null);
    let (short_id, label): (String, Option<String>) =
        sqlx::query_as("SELECT g.short_id, (SELECT a.label FROM provider_accounts a WHERE a.id = $2) FROM generations g WHERE g.id = $1")
            .bind(generation)
            .bind(account)
            .fetch_one(&st.db)
            .await?;
    // the row is written before the sealed key leaves: a hand-out without its audit row does not happen
    sqlx::query("INSERT INTO audit_log (user_id, actor, action, subject, detail) VALUES ($1, 'human', 'key_handed_out', $2, $3)")
        .bind(user)
        .bind(&short_id)
        .bind(json!({"generation": generation.to_string(), "key": account.to_string(), "label": label, "device": device, "why": why,
                     "sealed": true, "sealed_until": route.guard.expires_at}))
        .execute(&st.db)
        .await?;
    Ok(route)
}

/// The route of a take that is made with Google Flow: "this take is made with Google Flow", and nothing else. There
/// is no key, so no sealed key and no key guard (`guard` is empty), no address and no price. `options.flow_model` is
/// Flow's own name of the model; `options.allow_credits` is the managers' yes for a model that uses the credits of
/// the Google account signed in on the laptop: it is true only because a manager set this model to Google Flow
/// (without that there is no such route).
async fn flow_route(st: &AppState, generation: Uuid, account: Uuid) -> Result<WorkRoute, ApiError> {
    let model: String = sqlx::query_scalar("SELECT model FROM generations WHERE id = $1").bind(generation).fetch_one(&st.db).await?;
    let (_, flow) = takes_providers::flow::twin(&model).ok_or_else(crate::routing::no_route)?;
    Ok(WorkRoute {
        account: account.to_string(),
        provider: takes_providers::flow::PROVIDER.to_string(),
        base_url: String::new(),
        upload_base: None,
        guard: WorkGuard { url: String::new(), sealed: String::new(), expires_at: 0 },
        options: json!({"flow_model": flow.name, "allow_credits": flow.needs_allow_credits}),
        local_ok: false,
        spec: Value::Null,
    })
}

/// The longest sentence of the Google Flow helper that is kept as a take's reason.
const FLOW_SENTENCE_MAX: usize = 300;

/// A take the laptop's Google Flow helper could not make: it fails with the helper's own plain sentence as its
/// reason (`error_code` `flow`), which every app shows as it is. The sentence comes from the helper's own table
/// (`flow/helper/tavio/texts.py`); it is cut to one line of at most `FLOW_SENTENCE_MAX` characters. A Flow take is
/// never moved to a key: that would cost money nobody asked for.
pub(crate) async fn flow_failed(st: &AppState, c: &Claimed, sentence: &str, detail: &str) -> Result<Next, Stop> {
    let line: String = sentence.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).take(FLOW_SENTENCE_MAX).collect();
    let line = line.trim();
    fail(st, c, "flow", if line.is_empty() { "Google Flow could not make this." } else { line }, detail).await
}

/// A fresh sealed key for a row its laptop still works on: what a renewal of the lease answers, so the one the laptop
/// has is replaced long before it runs out. `None` when none can be made now (the server has no key guard, or the
/// account cannot be opened): the lease is renewed all the same and the laptop goes on with the sealed key it has.
/// A take made with Google Flow has no key: `None`.
pub async fn fresh_guard(st: &AppState, c: &Claimed) -> Option<WorkGuard> {
    if crate::routing::is_flow(&st.db, c.provider_account_id).await.unwrap_or(false) {
        return None;
    }
    let guard = st.cfg.guard.as_ref()?;
    match st.providers.seal_for_laptop(&st.db, c.provider_account_id, guard, c.id, c.user_id).await {
        Ok(sealed) => Some(sealed),
        Err(e) => {
            tracing::warn!("generation {}: no fresh sealed key at this renewal ({})", c.id, e.message);
            None
        }
    }
}

#[derive(sqlx::FromRow)]
struct RefRow {
    role: String,
    hash: String,
    ext: String,
    name: String,
    kind: String,
    bytes: i64,
    upload_id: Option<String>,
    valid_until: Option<i64>,
}

/// The references of a row for the laptop, each with this key's copy at the provider when it has one that lasts more
/// than `worker::REUSE_MARGIN_SECS` (an upload never crosses keys).
pub async fn refs_of(st: &AppState, generation: Uuid, account: Uuid) -> Result<Vec<WorkRef>, sqlx::Error> {
    let rows: Vec<RefRow> = sqlx::query_as(
        "SELECT r.role, encode(f.hash, 'hex') AS hash, f.ext, r.name, f.kind, f.bytes, u.url AS upload_id,
                extract(epoch FROM u.expires_at)::bigint AS valid_until
           FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id
           LEFT JOIN provider_uploads u ON u.provider_account_id = $2 AND u.ref_id = f.id AND u.expires_at > now() + make_interval(secs => $3)
          WHERE r.generation_id = $1 ORDER BY r.role, r.ord",
    )
    .bind(generation)
    .bind(account)
    .bind(worker::REUSE_MARGIN_SECS)
    .fetch_all(&st.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| WorkRef {
            role: r.role,
            hash: r.hash,
            ext: r.ext,
            name: r.name,
            kind: r.kind,
            bytes: r.bytes,
            upload: r.upload_id.map(|id| WorkUpload { id, valid_until: r.valid_until }),
        })
        .collect())
}

/// The name of a result file's kind on the wire.
pub fn kind_name(kind: OutKind) -> &'static str {
    match kind {
        OutKind::Video => "video",
        OutKind::LastFrame => "last_frame",
        OutKind::Image => "image",
    }
}

/// The result files `queue::succeeded` saved for the row, for the laptop.
pub fn files_of(provider_detail: Option<&str>) -> Vec<WorkFile> {
    queue::saved_files(provider_detail).into_iter().map(|f| WorkFile { kind: kind_name(f.kind).to_string(), url: f.url }).collect()
}

/// The row as the laptop is handed it, with the key it goes with.
pub async fn work_of(st: &AppState, c: &Claimed, route: WorkRoute) -> Result<Work, ApiError> {
    let params = match &c.params {
        Value::Object(m) => request_params(m),
        _ => Map::new(),
    };
    let picture: bool = sqlx::query_scalar("SELECT kind = 'image' FROM models WHERE id = $1").bind(&c.model).fetch_optional(&st.db).await?.unwrap_or(false);
    Ok(Work {
        picture,
        id: c.id.to_string(),
        lease: c.token.to_string(),
        lease_s: u32::try_from(st.cfg.lease.as_secs()).unwrap_or(u32::MAX),
        state: c.state,
        attempt: c.attempt,
        model: c.model.clone(),
        mode: c.mode.clone(),
        prompt: c.prompt.clone(),
        params,
        refs: refs_of(st, c.id, c.provider_account_id).await?,
        task_id: c.provider_task_id.clone(),
        files: if matches!(c.state, 6 | 7) { files_of(c.provider_detail.as_deref()) } else { Vec::new() },
        route,
        max_cost_usd: ledger::open_hold(&st.db, c.id).await?.map(|(_, usd)| usd),
        poll_s: st.cfg.poll_every.as_secs_f64(),
        fetch_max: FetchLimits { video_bytes: st.cfg.max_output_bytes, image_bytes: st.cfg.max_frame_bytes },
    })
}

/// The price table's figure for what the row asked for, on the key it is on: the list price a hold starts from,
/// without the key's margin (`ledger::list_hold`). `None` when it cannot be worked out (the price row is gone). A
/// figure a laptop reports is never settled below it.
pub async fn list_price(st: &AppState, c: &Claimed, route: &Route) -> Result<Option<f64>, sqlx::Error> {
    let db = &st.db;
    let Some(price) = ledger::price(db, &route.provider_name, &c.model).await? else { return Ok(None) };
    let rows: Vec<(String, String, String, i64, i32, i32, i32)> = sqlx::query_as(
        "SELECT r.role, f.kind, f.ext, f.bytes, f.width, f.height, f.duration_ms
           FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id WHERE r.generation_id = $1 ORDER BY r.role, r.ord",
    )
    .bind(c.id)
    .fetch_all(db)
    .await?;
    let side = |n: i32| u32::try_from(n).unwrap_or(0);
    let refs: Vec<RefFacts> = rows
        .into_iter()
        .map(|(role, kind, ext, bytes, width, height, ms)| RefFacts { role, kind, ext, bytes: u64::try_from(bytes).unwrap_or(0), width: side(width), height: side(height), duration_ms: side(ms) })
        .collect();
    let picture: bool = sqlx::query_scalar("SELECT kind = 'image' FROM models WHERE id = $1").bind(&c.model).fetch_optional(db).await?.unwrap_or(false);
    let asked = Asked {
        model: &c.model,
        picture,
        mode: &c.mode,
        size: c.params.get("resolution").and_then(Value::as_str).unwrap_or(""),
        sound: c.params.get("sound").and_then(Value::as_bool).unwrap_or(false),
        quality: c.params.get("quality").and_then(Value::as_str).unwrap_or(""),
        aspect: c.params.get("aspect_ratio").and_then(Value::as_str).unwrap_or(""),
        duration_s: c.params.get("duration").and_then(Value::as_u64).and_then(|d| u32::try_from(d).ok()),
        input_video_ms: refs.iter().filter(|r| r.role == "video" || r.role == "source").map(|r| u64::from(r.duration_ms)).sum(),
        input_images: u32::try_from(refs.iter().filter(|r| r.role == "image").count()).unwrap_or(u32::MAX),
    };
    Ok(ledger::list_hold(&price, &asked, route.provider.as_ref(), 1.0).ok())
}

/// Marks the rows that wait for their laptop: sent from a device, still to be worked on, held by no laptop, and ready
/// to be taken for `cfg.laptop_wait` (ten minutes). Each one gets `waiting_since`, which gives it a new `seq` and
/// wakes the streams of everyone who sees it. One row per statement: a row's lock always comes before the `seq`
/// trigger's lock (see `queue.rs`). Returns how many were marked.
pub async fn mark_waiting(st: &AppState) -> Result<u64, sqlx::Error> {
    const READY: &str = "state IN (0, 1, 5, 6, 7) AND device IS NOT NULL AND waiting_since IS NULL
        AND (lease_until IS NULL OR lease_until < clock_timestamp())
        AND GREATEST(run_after, COALESCE(lease_until, run_after)) < clock_timestamp() - make_interval(secs => $1)";
    // without a key guard no laptop is handed anything: the rows wait for the server's settings, not for a laptop
    if st.cfg.guard.is_none() {
        return Ok(0);
    }
    let wait = st.cfg.laptop_wait.as_secs_f64();
    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT id FROM generations WHERE {READY} ORDER BY created_at LIMIT 500")))
        .bind(wait)
        .fetch_all(&st.db)
        .await?;
    let mut marked = 0;
    for id in ids {
        marked += sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE generations SET waiting_since = now() WHERE id = $2 AND {READY}")))
            .bind(wait)
            .bind(id)
            .execute(&st.db)
            .await?
            .rows_affected();
    }
    Ok(marked)
}

/// A laptop took the row: it waits for nobody any more (a new `seq`, so every app that shows it hears).
pub async fn clear_waiting(st: &AppState, c: &Claimed) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE generations SET waiting_since = NULL WHERE id = $1 AND lease_token = $2 AND waiting_since IS NOT NULL")
        .bind(c.id)
        .bind(c.token)
        .execute(&st.db)
        .await?;
    Ok(())
}

/// Looks for rows that wait for their laptop until `stop` turns true: the one small loop the server still runs for
/// the queue (it calls nobody and makes nothing).
pub async fn watch(st: AppState, mut stop: watch::Receiver<bool>) {
    let every = (st.cfg.laptop_wait / 4).clamp(Duration::from_millis(250), Duration::from_secs(30));
    loop {
        tokio::select! {
            _ = tokio::time::sleep(every) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        match mark_waiting(&st).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("{n} requests wait for their laptop"),
            Err(e) => tracing::warn!("could not look for requests that wait for their laptop: {e}"),
        }
    }
}
