//! The generation queue: a Postgres table worked with `FOR UPDATE SKIP LOCKED`, leases with an owner token, and the
//! per-account submit throttle (in memory).
//!
//! Every write here touches one `generations` row, so the `seq` trigger's lock is always taken after that row's lock and
//! never the other way round. Most are one statement (its own transaction). The longer transactions update their row
//! first, with the lease check, and then only write rows that hang off that same row: `finished` its `outputs`, `fail`
//! and `succeeded` the ledger rows that close its hold (`ledger::release` / `ledger::settle`, which never take the
//! ledger lock). Every write a worker makes after its claim checks the lease token: when the lease ran out and another
//! worker claimed the row, the write changes nothing (no ledger row either) and answers `false`.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;
use sqlx::PgPool;
use takes_providers::{OutFile, OutKind};
use takes_core::types::Hash128;
use uuid::Uuid;

use crate::{ledger, Config};

/// Class id of the lock taken with `pg_advisory_xact_lock(int4, int4)` around a claim: claims run one at a time, so the
/// in-flight limit and the fairness order hold when several workers claim at once. A key space apart from the project
/// lock (6000001), the per-editor submit lock (6000002) and the one-number form the `seq` trigger uses (7461001).
/// Lock order: this lock first, then one row's lock; a claim's write never changes a column the `seq` trigger watches.
pub const CLAIM_LOCK_CLASS: i32 = 6_000_003;

/// The sliding window of the submit throttle.
pub const THROTTLE_WINDOW: Duration = Duration::from_secs(10);

/// A worker's hold on one row: the row and the token its claim wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub id: Uuid,
    pub token: Uuid,
}

/// A row a worker claimed, with what its steps need.
#[derive(Clone, Debug)]
pub struct Claimed {
    pub id: Uuid,
    pub state: u8,
    pub progress: u8,
    pub attempt: i32,
    pub provider_account_id: Uuid,
    pub provider_task_id: Option<String>,
    /// Server-only words about the provider's side: the saved result files (`{"files": [{"kind","url"}]}`) once it succeeded.
    pub provider_detail: Option<String>,
    pub client_key: String,
    pub model: String,
    pub mode: String,
    pub prompt: String,
    pub params: Value,
    pub has_audio: bool,
    /// How long ago the provider took it, by the database's clock (`None`: not sent yet). The time-out counts from here,
    /// so the server's own clock never mixes with `submitted_at`.
    pub since_submit: Option<Duration>,
    /// How long ago the server took the request in (`received_at`, the database's clock; ruling C5): the ops wait of
    /// an account with a refused key, no credit or switched off counts from here.
    pub since_created: Duration,
    /// Whose request it is and where it goes (a hold on another account needs them).
    pub user_id: Uuid,
    pub project_id: Uuid,
    pub actor: String,
    /// The lease token this claim wrote; every write of this worker checks it.
    pub token: Uuid,
}

impl Claimed {
    pub fn lease(&self) -> Lease {
        Lease { id: self.id, token: self.token }
    }
}

#[derive(sqlx::FromRow)]
struct ClaimRow {
    id: Uuid,
    state: i16,
    progress: i16,
    attempt: i32,
    provider_account_id: Uuid,
    provider_task_id: Option<String>,
    provider_detail: Option<String>,
    client_key: String,
    model: String,
    mode: String,
    prompt: String,
    params: Value,
    has_audio: bool,
    since_submit_s: Option<f64>,
    since_created_s: f64,
    user_id: Uuid,
    project_id: Uuid,
    actor: String,
}

/// Picks one row and leases it for `cfg.lease`.
///
/// Times are `clock_timestamp()`, not `now()`: `now()` is the start of the transaction, before the wait for the claim
/// lock, and would treat a lease that ran out during that wait as live.
///
/// Rows started at the provider come first (processing 7, downloading 6, running 1, submitting 5), then queued rows (0):
/// among those, the editor with the fewest rows in the making first, then the oldest. A queued row is skipped while its
/// provider account has `max_in_flight` rows submitting or running. A queued row another worker has just claimed counts
/// as in the making (for its editor) and in flight (for its account): it is about to be sent.
///
/// Who claims (making on the laptop, docs/v2/LAPTOP.md): `$3` and `$4` are a person and a device. With them the
/// claim sees only that person's rows that came from that device (a laptop takes its own rows); `$5`, when given,
/// lists the rows that laptop is working on now, and a row of the device that is still leased but not in the list
/// (left behind by an app that was closed) can be taken again at once. Without them (the server's own worker, which
/// is switched off) only rows without a device are seen. The claim also notes the state it found (`claim_state`).
const CLAIM: &str = "
WITH busy AS (
  SELECT user_id, count(*) AS n FROM generations
   WHERE state IN (1, 5, 6, 7) OR (state = 0 AND lease_until >= clock_timestamp())
   GROUP BY user_id
), loaded AS (
  SELECT provider_account_id AS account, count(*) AS n FROM generations
   WHERE state IN (1, 5) OR (state = 0 AND lease_until >= clock_timestamp())
   GROUP BY provider_account_id
), pick AS (
  SELECT g.id FROM generations g
    JOIN provider_accounts a ON a.id = g.provider_account_id
    LEFT JOIN busy b ON b.user_id = g.user_id
    LEFT JOIN loaded l ON l.account = g.provider_account_id
   WHERE g.state IN (0, 1, 5, 6, 7)
     AND g.run_after <= clock_timestamp()
     AND (($3::uuid IS NULL AND g.device IS NULL) OR (g.user_id = $3 AND g.device = $4))
     AND (g.lease_until IS NULL OR g.lease_until < clock_timestamp()
          OR ($3::uuid IS NOT NULL AND $5::uuid[] IS NOT NULL AND g.id <> ALL($5)))
     AND (g.state <> 0 OR COALESCE(l.n, 0) < a.max_in_flight)
   ORDER BY CASE g.state WHEN 7 THEN 0 WHEN 6 THEN 1 WHEN 1 THEN 2 WHEN 5 THEN 3 ELSE 4 END,
            CASE WHEN g.state = 0 THEN COALESCE(b.n, 0) ELSE 0 END,
            g.created_at, g.id
   LIMIT 1
   FOR UPDATE OF g SKIP LOCKED
)
UPDATE generations g
   SET lease_until = clock_timestamp() + make_interval(secs => $1), lease_token = $2, claim_state = g.state
  FROM pick WHERE g.id = pick.id
RETURNING g.id, g.state, g.progress, g.attempt, g.provider_account_id, g.provider_task_id, g.provider_detail, g.client_key,
          g.model, g.mode, g.prompt, g.params, g.has_audio,
          EXTRACT(EPOCH FROM clock_timestamp() - g.submitted_at)::float8 AS since_submit_s,
          EXTRACT(EPOCH FROM clock_timestamp() - g.received_at)::float8 AS since_created_s, g.user_id, g.project_id, g.actor";

/// One row to work on, leased to the caller, or `None` when nothing is due. The server's own worker: it sees only rows
/// that came without a device (rows from before making moved to the laptop).
pub async fn claim(db: &PgPool, cfg: &Config) -> Result<Option<Claimed>, sqlx::Error> {
    claim_as(db, cfg, None).await
}

/// How many rows one laptop works on at once.
pub const LAPTOP_SLOTS: i64 = 4;

/// A laptop's claim: one of the rows `user` sent from `device` that is due, leased to that laptop, or `None` when
/// nothing is due or the laptop already holds `LAPTOP_SLOTS` rows. `holding` is what the laptop says it is working on
/// now (see `CLAIM`); `None` when it did not say.
pub async fn claim_for(db: &PgPool, cfg: &Config, user: Uuid, device: &str, holding: Option<&[Uuid]>) -> Result<Option<Claimed>, sqlx::Error> {
    claim_as(db, cfg, Some((user, device, holding))).await
}

async fn claim_as(db: &PgPool, cfg: &Config, who: Option<(Uuid, &str, Option<&[Uuid]>)>) -> Result<Option<Claimed>, sqlx::Error> {
    let token = Uuid::new_v4();
    let mut tx = db.begin().await?;
    // claims one at a time; the claim below runs after the lock, so it sees every claim committed before it
    sqlx::query("SELECT pg_advisory_xact_lock($1, 0)").bind(CLAIM_LOCK_CLASS).execute(&mut *tx).await?;
    if let Some((user, device, holding)) = who {
        // the rows this laptop holds: every live lease of the device, or of those only the ones it says it works on
        let held: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM generations
              WHERE user_id = $1 AND device = $2 AND state IN (0, 1, 5, 6, 7) AND lease_until >= clock_timestamp()
                AND ($3::uuid[] IS NULL OR id = ANY($3))",
        )
        .bind(user)
        .bind(device)
        .bind(holding)
        .fetch_one(&mut *tx)
        .await?;
        if held >= LAPTOP_SLOTS {
            tx.rollback().await?;
            return Ok(None);
        }
    }
    let (user, device, holding) = match who {
        Some((user, device, holding)) => (Some(user), Some(device), holding),
        None => (None, None, None),
    };
    let row: Option<ClaimRow> =
        sqlx::query_as(CLAIM).bind(cfg.lease.as_secs_f64()).bind(token).bind(user).bind(device).bind(holding).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    Ok(row.map(|r| Claimed {
        id: r.id,
        state: r.state.clamp(0, 255) as u8,
        progress: r.progress.clamp(0, 100) as u8,
        attempt: r.attempt,
        provider_account_id: r.provider_account_id,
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
    }))
}

fn secs(d: Duration) -> f64 {
    d.as_secs_f64()
}

/// Runs one write on the leased row; `true` when the row was still leased to this worker (and was written).
async fn leased_write(db: &PgPool, lease: &Lease, sql: &'static str, bind: impl FnOnce(Q<'_>) -> Q<'_>) -> Result<bool, sqlx::Error> {
    let q = sqlx::query(sql).bind(lease.id).bind(lease.token);
    Ok(bind(q).execute(db).await?.rows_affected() == 1)
}

type Q<'a> = sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// Extends the lease to `lease` from now. `false` when the row is not leased to this worker any more.
pub async fn renew(db: &PgPool, lease: &Lease, length: Duration) -> Result<bool, sqlx::Error> {
    leased_write(db, lease, "UPDATE generations SET lease_until = now() + make_interval(secs => $3) WHERE id = $1 AND lease_token = $2", |q| {
        q.bind(secs(length))
    })
    .await
}

/// The token of whoever holds the row's lease now (`None`: nobody).
pub async fn holder(db: &PgPool, id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, Option<Uuid>>("SELECT lease_token FROM generations WHERE id = $1").bind(id).fetch_optional(db).await?.flatten())
}

/// Sets the state and progress; the lease stays.
pub async fn set_state(db: &PgPool, lease: &Lease, state: u8, progress: u8) -> Result<bool, sqlx::Error> {
    leased_write(db, lease, "UPDATE generations SET state = $3, progress = $4, updated_at = now() WHERE id = $1 AND lease_token = $2", |q| {
        q.bind(i16::from(state)).bind(i16::from(progress))
    })
    .await
}

/// What becomes of the lease after a write. `$n` is the lease's length in seconds when the row stays with whoever
/// holds it (a laptop keeps its row from the first upload to the last write), or NULL when the row is given back
/// (the server's own worker gave every row back after each step).
macro_rules! lease_after {
    ($n:literal) => {
        concat!(
            "lease_until = CASE WHEN $", $n, "::float8 IS NULL THEN NULL ELSE now() + make_interval(secs => $", $n, "::float8) END, ",
            "lease_token = CASE WHEN $", $n, "::float8 IS NULL THEN NULL ELSE lease_token END"
        )
    };
}

/// How a row is put back for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// The state stays; no attempt is spent (a throttle wait, a provider still working).
    Later,
    /// The state stays; an attempt is spent.
    RetryLater,
    /// Back to queued (state 0, progress 0); an attempt is spent.
    Requeue,
    /// Back to queued (state 0, progress 0); no attempt is spent.
    WaitQueued,
}

/// Puts the row back for `delay` as `how` says. `keep`: `None` gives the row back (the lease is cleared; it is due
/// again after `delay`); `Some(length)` leaves it with the laptop that holds it, leased until `delay` plus `length`
/// from now, and notes the state the next try starts from (`claim_state`), as a new claim would.
pub async fn put_back(db: &PgPool, lease: &Lease, how: Back, delay: Duration, keep: Option<Duration>) -> Result<bool, sqlx::Error> {
    const LATER: &str = concat!(
        "UPDATE generations SET run_after = now() + make_interval(secs => $3), updated_at = now(), ",
        "claim_state = CASE WHEN $4::float8 IS NULL THEN NULL ELSE state END, ",
        lease_after!("4"),
        " WHERE id = $1 AND lease_token = $2"
    );
    const RETRY_LATER: &str = concat!(
        "UPDATE generations SET attempt = attempt + 1, run_after = now() + make_interval(secs => $3), updated_at = now(), ",
        "claim_state = CASE WHEN $4::float8 IS NULL THEN NULL ELSE state END, ",
        lease_after!("4"),
        " WHERE id = $1 AND lease_token = $2"
    );
    const REQUEUE: &str = concat!(
        "UPDATE generations SET state = 0, progress = 0, attempt = attempt + 1, run_after = now() + make_interval(secs => $3), updated_at = now(), ",
        "claim_state = CASE WHEN $4::float8 IS NULL THEN NULL ELSE 0 END, ",
        lease_after!("4"),
        " WHERE id = $1 AND lease_token = $2"
    );
    const WAIT_QUEUED: &str = concat!(
        "UPDATE generations SET state = 0, progress = 0, run_after = now() + make_interval(secs => $3), updated_at = now(), ",
        "claim_state = CASE WHEN $4::float8 IS NULL THEN NULL ELSE 0 END, ",
        lease_after!("4"),
        " WHERE id = $1 AND lease_token = $2"
    );
    let sql = match how {
        Back::Later => LATER,
        Back::RetryLater => RETRY_LATER,
        Back::Requeue => REQUEUE,
        Back::WaitQueued => WAIT_QUEUED,
    };
    leased_write(db, lease, sql, |q| q.bind(secs(delay)).bind(keep.map(|length| secs(delay + length)))).await
}

/// Puts the row back for `delay` and spends an attempt; the state stays.
pub async fn retry_later(db: &PgPool, lease: &Lease, delay: Duration) -> Result<bool, sqlx::Error> {
    put_back(db, lease, Back::RetryLater, delay, None).await
}

/// Like `retry_later`, and back to queued (state 0, progress 0): for a row whose create the provider refused (busy), so
/// the next claim sends it as new. State 5 means the create may have reached the provider: a worker stopped in the
/// middle of sending it, or (on a provider with an idempotency key) the create was cut off or answered 5xx and is sent
/// again under the same key, never to another account. A claim of a state-5 row on a provider without an idempotency
/// key fails it as `submit_unknown` instead of sending it again.
pub async fn requeue(db: &PgPool, lease: &Lease, delay: Duration) -> Result<bool, sqlx::Error> {
    put_back(db, lease, Back::Requeue, delay, None).await
}

/// Puts the row back for `delay` without spending an attempt (a throttle wait, a provider still working).
pub async fn later(db: &PgPool, lease: &Lease, delay: Duration) -> Result<bool, sqlx::Error> {
    put_back(db, lease, Back::Later, delay, None).await
}

/// Back to queued (state 0, progress 0) for `delay` without spending an attempt: the account cannot take it now (a
/// refused key, no credit, switched off) and nothing was made at the provider (a definite refusal or nothing sent).
pub async fn wait_queued(db: &PgPool, lease: &Lease, delay: Duration) -> Result<bool, sqlx::Error> {
    put_back(db, lease, Back::WaitQueued, delay, None).await
}

/// State 4 for a row that is still queued: `cancelled` / `cancelled`, `finished_at` now, the lease cleared.
const CANCEL_SET: &str = "state = 4, progress = 0, error_code = 'cancelled', error_reason = 'cancelled', finished_at = now(),
                lease_until = NULL, lease_token = NULL, updated_at = now()";

/// Cancels a queued row with the extra condition `<condition> = value` (the owner, or the worker's lease token) and
/// releases its hold (`why` `cancelled`) in the same transaction. The row's lock comes before the ledger rows; the
/// ledger lock is never taken (ruling C2). `false` when the row is not queued any more or the condition does not hold
/// (nothing written).
async fn cancel_where(db: &PgPool, id: Uuid, condition: &'static str, value: Uuid) -> Result<bool, sqlx::Error> {
    cancel_in(db, id, "state = 0", condition, value).await
}

/// `cancel_where`, for the rows `states` names.
async fn cancel_in(db: &PgPool, id: Uuid, states: &'static str, condition: &'static str, value: Uuid) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let sql = format!("UPDATE generations SET {CANCEL_SET} WHERE id = $1 AND ({states}) AND {condition} = $2 RETURNING id");
    let done: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(id).bind(value).fetch_optional(&mut *tx).await?;
    if done.is_none() {
        tx.rollback().await?;
        return Ok(false);
    }
    ledger::release(&mut tx, id, "cancelled").await?;
    tx.commit().await?;
    Ok(true)
}

/// A worker cancels the queued row it holds (its person was switched off): nothing was sent.
pub async fn cancel(db: &PgPool, lease: &Lease) -> Result<bool, sqlx::Error> {
    cancel_where(db, lease.id, "lease_token", lease.token).await
}

/// The editor `owner` cancels their own request while it is still queued. A worker that holds the row loses its lease
/// with this write, so its next leased write (the one that marks the row as being sent) changes nothing and it never
/// sends the request. `false` when it is not queued any more or not theirs.
///
/// A take that is made with Google Flow can also be cancelled while its laptop's helper has it (being sent or being
/// made, states 5 and 1): it costs no money, and the laptop, whose next write is refused, cancels it in the helper.
pub async fn cancel_by_owner(db: &PgPool, id: Uuid, owner: Uuid) -> Result<bool, sqlx::Error> {
    cancel_in(db, id, "state = 0 OR (state IN (1, 5) AND provider = 'flow')", "user_id", owner).await
}

/// Cancels every queued request of `user` that no worker holds (`lease_until` NULL or past), one transaction per row;
/// rows being sent or made (states 1, 5, 6, 7) are left to finish. A queued row that came from a device is cancelled
/// also while a laptop holds it: only its own person's laptop could send it, and that laptop is signed out with the
/// person (its next write is refused), so nothing of it can leave any more. Returns how many were cancelled.
pub async fn cancel_unsent_of(db: &PgPool, user: Uuid) -> Result<u64, sqlx::Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM generations WHERE user_id = $1 AND state = 0
            AND (device IS NOT NULL OR lease_until IS NULL OR lease_until < clock_timestamp()) ORDER BY created_at",
    )
    .bind(user)
    .fetch_all(db)
    .await?;
    let mut n = 0;
    for id in ids {
        let mut tx = db.begin().await?;
        let sql = format!(
            "UPDATE generations SET {CANCEL_SET} WHERE id = $1 AND state = 0
                AND (device IS NOT NULL OR lease_until IS NULL OR lease_until < clock_timestamp()) RETURNING id"
        );
        let done: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(id).fetch_optional(&mut *tx).await?;
        if done.is_none() {
            tx.rollback().await?;
            continue;
        }
        ledger::release(&mut tx, id, "cancelled").await?;
        tx.commit().await?;
        n += 1;
    }
    Ok(n)
}

/// How a reroute ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rerouted {
    Done,
    /// The new hold would pass a spending limit: nothing was changed.
    OverLimit,
    /// The row is not leased to this worker any more: nothing was changed.
    Lost,
}

/// Moves a row to another account in one transaction: the ledger lock (ruling C2), the row (lease-checked, locked),
/// the old hold released (`rerouted`) before the limits are checked with the new amount (ruling C4), then the row goes
/// back to queued on the new account (no task id, no attempt spent, due now, the lease cleared) and the new hold is
/// placed. Lock order: ledger lock, the row, the `seq` trigger's lock.
pub async fn reroute(db: &PgPool, lease: &Lease, to: &ledger::HoldFor<'_>, amount_usd: f64, tz: &str) -> Result<Rerouted, sqlx::Error> {
    reroute_with(db, lease, to, amount_usd, tz, None).await
}

/// `reroute`, and what becomes of the lease: `keep` `None` clears it (the row is claimed again later), `Some(length)`
/// leaves the row with the laptop that holds it, which goes on at once with the new key.
pub async fn reroute_with(db: &PgPool, lease: &Lease, to: &ledger::HoldFor<'_>, amount_usd: f64, tz: &str, keep: Option<Duration>) -> Result<Rerouted, sqlx::Error> {
    let mut tx = db.begin().await?;
    ledger::lock(&mut tx).await?;
    let mine: Option<Uuid> = sqlx::query_scalar("SELECT id FROM generations WHERE id = $1 AND lease_token = $2 FOR UPDATE")
        .bind(lease.id)
        .bind(lease.token)
        .fetch_optional(&mut *tx)
        .await?;
    if mine.is_none() {
        tx.rollback().await?;
        return Ok(Rerouted::Lost);
    }
    ledger::release(&mut tx, lease.id, "rerouted").await?;
    if crate::budgets::would_pass(&mut tx, to.user, amount_usd, tz).await?.is_some() {
        // the rollback keeps the old hold open
        tx.rollback().await?;
        return Ok(Rerouted::OverLimit);
    }
    sqlx::query(concat!(
        "UPDATE generations SET provider_account_id = $3, provider = $4, provider_task_id = NULL, submitted_at = NULL, state = 0, progress = 0, ",
        "attempt = 0, run_after = now(), updated_at = now(), claim_state = CASE WHEN $5::float8 IS NULL THEN NULL ELSE 0 END, ",
        lease_after!("5"),
        " WHERE id = $1 AND lease_token = $2"
    ))
    .bind(lease.id)
    .bind(lease.token)
    .bind(to.account)
    .bind(to.provider)
    .bind(keep.map(secs))
    .execute(&mut *tx)
    .await?;
    ledger::hold(&mut tx, to, amount_usd).await?;
    tx.commit().await?;
    Ok(Rerouted::Done)
}

/// Raises the hold of a row that stays where it is, in one transaction: the provider's own quote for this very
/// request is above the list price it was held at. The ledger lock (ruling C2), the row (lease-checked, locked), the
/// old hold released (`requoted`) before the limits are checked with the new amount, then the new hold. The row
/// itself is not changed. `OverLimit`: the new amount would pass a spending limit and nothing was changed.
pub async fn rehold(db: &PgPool, lease: &Lease, to: &ledger::HoldFor<'_>, amount_usd: f64, tz: &str) -> Result<Rerouted, sqlx::Error> {
    let mut tx = db.begin().await?;
    ledger::lock(&mut tx).await?;
    let mine: Option<Uuid> = sqlx::query_scalar("SELECT id FROM generations WHERE id = $1 AND lease_token = $2 FOR UPDATE")
        .bind(lease.id)
        .bind(lease.token)
        .fetch_optional(&mut *tx)
        .await?;
    if mine.is_none() {
        tx.rollback().await?;
        return Ok(Rerouted::Lost);
    }
    ledger::release(&mut tx, lease.id, "requoted").await?;
    if crate::budgets::would_pass(&mut tx, to.user, amount_usd, tz).await?.is_some() {
        // the rollback keeps the old hold open
        tx.rollback().await?;
        return Ok(Rerouted::OverLimit);
    }
    ledger::hold(&mut tx, to, amount_usd).await?;
    tx.commit().await?;
    Ok(Rerouted::Done)
}

/// Failed (state 3) with a neutral `code` / `reason` the editor may see; `detail` (the provider's own words) stays on
/// the server in `provider_detail`. In the same transaction the request's hold is closed: released when the provider
/// charged nothing, settled at the recorded charge when it did (a paid video that cannot be read: the money was spent,
/// ruling Q5; a hold already settled at the success stays as it is). Nothing at all is written without the lease.
pub async fn fail(db: &PgPool, lease: &Lease, code: &str, reason: &str, detail: &str) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let charged: Option<Option<f64>> = sqlx::query_scalar(
        "UPDATE generations SET state = 3, error_code = $3, error_reason = $4, provider_detail = $5, finished_at = now(),
                lease_until = NULL, lease_token = NULL, updated_at = now()
          WHERE id = $1 AND lease_token = $2
          RETURNING provider_cost_usd::float8",
    )
    .bind(lease.id)
    .bind(lease.token)
    .bind(code)
    .bind(reason)
    .bind(detail)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(charged) = charged else {
        tx.rollback().await?;
        return Ok(false);
    };
    match charged {
        Some(cost) => {
            ledger::settle(&mut tx, lease.id, Some(cost)).await?;
        }
        None => {
            ledger::release(&mut tx, lease.id, "failed").await?;
        }
    }
    tx.commit().await?;
    Ok(true)
}

/// Since when the row `g` has been ready for its laptop with no laptop holding it: the moment it was due, or the moment
/// its last lease ran out, whichever is later. A laptop that works a row renews the lease every 40 seconds, so this is
/// (within two minutes) when the laptop was last heard from about the row.
pub const SILENT_SINCE: &str = "GREATEST(g.run_after, COALESCE(g.lease_until, g.run_after))";

/// SQL over `generations g`: the take is still in the making, it came from a laptop, and that laptop has been silent
/// about it for the seconds bound as `$n` (`Config::laptop_silent`: 12 hours). A live lease lies in the future, so a
/// row a laptop holds is never silent.
pub fn silent_sql(n: u8) -> String {
    format!("(g.state IN (0, 1, 5, 6, 7) AND g.device IS NOT NULL AND {SILENT_SINCE} < clock_timestamp() - make_interval(secs => ${n}::float8))")
}

/// The neutral words of a take a manager gave up on (`error_code` and `error_reason`): its maker's app says "The
/// laptop that was making it did not come back."
pub const LAPTOP_GONE: &str = "laptop_gone";

/// A take a manager gave up on, as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct GaveUp {
    pub short_id: String,
    pub user_id: Uuid,
    /// The state it was in (0 queued, 5 submitting, 1 running, 6 downloading, 7 processing).
    pub state: i16,
    /// A hold was released: nothing is charged for the take. False when the provider had already finished it (its
    /// charge was settled then, and stays).
    pub released: bool,
}

/// A manager gives up on a take whose laptop has been silent for `silent` (`silent_sql`): failed (state 3) as
/// `laptop_gone`, the lease cleared, no longer "waiting for its laptop". In the same transaction its hold is closed
/// as `fail` closes one: released when the provider charged nothing that the server knows of, settled at the recorded
/// charge when it did. The row gets a new `seq`, so its maker's app hears of it when it is back; a laptop that still
/// holds the row in memory has lost its lease with this write, so its next write answers 409 `lease_lost` and it
/// drops the row and the key. `None` (nothing written) when there is no such take or its laptop is not silent.
pub async fn give_up(db: &PgPool, id: Uuid, silent: Duration) -> Result<Option<GaveUp>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let sql = format!(
        "UPDATE generations g SET state = 3, error_code = $3, error_reason = $3, provider_detail = $4, finished_at = now(),
                lease_until = NULL, lease_token = NULL, claim_state = NULL, waiting_since = NULL, updated_at = now()
           FROM (SELECT id, state FROM generations WHERE id = $1 FOR UPDATE) old
          WHERE g.id = old.id AND {}
      RETURNING g.short_id, g.user_id, old.state, g.provider_cost_usd::float8",
        silent_sql(2)
    );
    let row: Option<(String, Uuid, i16, Option<f64>)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(secs(silent))
        .bind(LAPTOP_GONE)
        .bind("A manager gave up on this take: the laptop that was making it did not come back.")
        .fetch_optional(&mut *tx)
        .await?;
    let Some((short_id, user_id, state, charged)) = row else {
        tx.rollback().await?;
        return Ok(None);
    };
    let released = match charged {
        Some(cost) => {
            ledger::settle(&mut tx, id, Some(cost)).await?;
            false
        }
        None => ledger::release(&mut tx, id, "gave_up").await?,
    };
    tx.commit().await?;
    Ok(Some(GaveUp { short_id, user_id, state, released }))
}

/// The provider took it: running (state 1, progress 1) with its task id, first polled `poll_after` from now. Polling
/// starts with a fresh retry budget (`attempt = 0`).
pub async fn save_task(db: &PgPool, lease: &Lease, task_id: &str, poll_after: Duration) -> Result<bool, sqlx::Error> {
    save_task_with(db, lease, task_id, poll_after, None).await
}

/// `save_task`, and what becomes of the lease: `keep` `Some(length)` leaves the row with the laptop that holds it
/// (which polls the task itself); `None` gives it back.
pub async fn save_task_with(db: &PgPool, lease: &Lease, task_id: &str, poll_after: Duration, keep: Option<Duration>) -> Result<bool, sqlx::Error> {
    let task_id = task_id.to_string();
    leased_write(
        db,
        lease,
        concat!(
            "UPDATE generations SET state = 1, progress = 1, attempt = 0, provider_task_id = $3, submitted_at = now(), ",
            "run_after = now() + make_interval(secs => $4), updated_at = now(), claim_state = CASE WHEN $5::float8 IS NULL THEN NULL ELSE 1 END, ",
            lease_after!("5"),
            " WHERE id = $1 AND lease_token = $2"
        ),
        move |q| q.bind(task_id).bind(secs(poll_after)).bind(keep.map(secs)),
    )
    .await
}

/// Still running at the provider: the new `progress`, and polled again `delay` from now (no attempt spent).
pub async fn running(db: &PgPool, lease: &Lease, progress: u8, delay: Duration) -> Result<bool, sqlx::Error> {
    running_with(db, lease, progress, delay, None).await
}

/// `running`, and what becomes of the lease (`keep` as in `save_task_with`).
pub async fn running_with(db: &PgPool, lease: &Lease, progress: u8, delay: Duration, keep: Option<Duration>) -> Result<bool, sqlx::Error> {
    leased_write(
        db,
        lease,
        concat!(
            "UPDATE generations SET progress = $3, run_after = now() + make_interval(secs => $4), updated_at = now(), ",
            lease_after!("5"),
            " WHERE id = $1 AND lease_token = $2"
        ),
        |q| q.bind(i16::from(progress)).bind(secs(delay)).bind(keep.map(secs)),
    )
    .await
}

/// The provider finished it: downloading (state 6, progress 96, a fresh retry budget), with the provider's reported
/// cost and its result addresses saved in `provider_detail` (server only), due at once. In the same transaction the
/// hold is settled at the reported cost (at the hold's own amount, marked as an estimate, when there is none): the
/// money is spent from here on, whatever the download does. Nothing at all is written without the lease.
pub async fn succeeded(db: &PgPool, lease: &Lease, files: &[OutFile], cost_usd: Option<f64>) -> Result<bool, sqlx::Error> {
    succeeded_with(db, lease, files, cost_usd, None).await
}

/// `succeeded`, and what becomes of the lease (`keep` as in `save_task_with`: the laptop that holds the row goes on
/// to fetch the result).
pub async fn succeeded_with(db: &PgPool, lease: &Lease, files: &[OutFile], cost_usd: Option<f64>, keep: Option<Duration>) -> Result<bool, sqlx::Error> {
    let saved = serde_json::json!({ "files": files }).to_string();
    let mut tx = db.begin().await?;
    let done = sqlx::query(concat!(
        "UPDATE generations SET state = 6, progress = 96, attempt = 0, provider_cost_usd = $3::float8, provider_detail = $4, run_after = now(), ",
        "updated_at = now(), claim_state = CASE WHEN $5::float8 IS NULL THEN NULL ELSE 6 END, ",
        lease_after!("5"),
        " WHERE id = $1 AND lease_token = $2"
    ))
    .bind(lease.id)
    .bind(lease.token)
    .bind(cost_usd)
    .bind(saved)
    .bind(keep.map(secs))
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if done != 1 {
        tx.rollback().await?;
        return Ok(false);
    }
    ledger::settle(&mut tx, lease.id, cost_usd).await?;
    tx.commit().await?;
    Ok(true)
}

/// The result is in the media folder: processing (state 7, progress 98, a fresh retry budget), due at once.
pub async fn downloaded(db: &PgPool, lease: &Lease) -> Result<bool, sqlx::Error> {
    downloaded_with(db, lease, None).await
}

/// `downloaded`, and what becomes of the lease (`keep` as in `save_task_with`: the result is on the laptop that holds
/// the row, which goes on to make the small picture).
pub async fn downloaded_with(db: &PgPool, lease: &Lease, keep: Option<Duration>) -> Result<bool, sqlx::Error> {
    leased_write(
        db,
        lease,
        concat!(
            "UPDATE generations SET state = 7, progress = 98, attempt = 0, run_after = now(), updated_at = now(), ",
            "claim_state = CASE WHEN $3::float8 IS NULL THEN NULL ELSE 7 END, ",
            lease_after!("3"),
            " WHERE id = $1 AND lease_token = $2"
        ),
        |q| q.bind(keep.map(secs)),
    )
    .await
}

/// One `outputs` row the processing step writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// `original`, `poster`, `preview`, `proxy`, `last_frame`, or a picture's `picture` (the file to look at).
    pub kind: &'static str,
    /// 0, or n for the provider's n-th extra file (kind `original`).
    pub ord: i32,
    pub hash: Hash128,
    /// Relative to the media folder, with `/` between parts.
    pub path: String,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    /// The poster's ThumbHash (posters only).
    pub thumbhash: Option<Vec<u8>>,
}

/// What a processed generation is shown with: the proxy's size, length and sound, and its files. A picture: its own
/// size, no length (0) and no sound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub has_audio: bool,
    pub outputs: Vec<Output>,
}

fn int(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// Done (state 2, progress 100, `finished_at`) with the proxy's size, length and sound, and every `outputs` row, in one
/// transaction. The row is written first, with the lease check (so a worker that lost the lease writes nothing at all);
/// the transaction touches that one `generations` row only.
pub async fn finished(db: &PgPool, lease: &Lease, f: &Finished) -> Result<bool, sqlx::Error> {
    finished_at(db, lease, f, None).await
}

/// Where the files of a take are when the server has only its small picture: on the laptop of its maker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnLaptop<'a> {
    /// The device the files are on.
    pub device: &'a str,
    /// The type of the full file: `mp4`, or a picture's `png`, `jpg` or `webp`.
    pub ext: &'a str,
}

/// `finished` for a take whose files are not all in the media folder. With `laptop`, every output but the poster is
/// written as a file that is not on this server (`place` `laptop`, the device, no path): the provider's result, its
/// extra files and its last frame stayed on the laptop that fetched them. The poster is in the media folder, as ever.
pub async fn finished_at(db: &PgPool, lease: &Lease, f: &Finished, laptop: Option<OnLaptop<'_>>) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let done = sqlx::query(
        "UPDATE generations SET state = 2, progress = 100, width = $3, height = $4, duration_ms = $5, has_audio = $6,
                finished_at = now(), run_after = now(), lease_until = NULL, lease_token = NULL, updated_at = now()
          WHERE id = $1 AND lease_token = $2 AND state = 7",
    )
    .bind(lease.id)
    .bind(lease.token)
    .bind(int(f.width))
    .bind(int(f.height))
    .bind(int(f.duration_ms))
    .bind(f.has_audio)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if done != 1 {
        tx.rollback().await?;
        return Ok(false);
    }
    for o in &f.outputs {
        // of a take made on a laptop only the poster is here
        let away = laptop.filter(|_| o.kind != "poster");
        sqlx::query(
            "INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes, width, height, duration_ms, thumbhash, place, device, ext)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(lease.id)
        .bind(o.kind)
        .bind(o.ord)
        .bind(&o.hash.0[..])
        .bind(&o.path)
        .bind(i64::try_from(o.bytes).unwrap_or(i64::MAX))
        .bind(int(o.width))
        .bind(int(o.height))
        .bind(int(o.duration_ms))
        .bind(o.thumbhash.as_deref())
        .bind(away.map(|_| "laptop"))
        .bind(away.map(|l| l.device))
        .bind(away.filter(|_| o.kind == "original" && o.ord == 0).map(|l| l.ext))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// The result files `succeeded` saved in `provider_detail` (`{"files":[{"kind","url"}]}`; empty when there are none).
/// Phase 3a wrote `{"urls":[...]}`: those read back as videos.
pub fn saved_files(provider_detail: Option<&str>) -> Vec<OutFile> {
    let Some(v) = provider_detail.and_then(|d| serde_json::from_str::<Value>(d).ok()) else { return Vec::new() };
    if let Some(a) = v["files"].as_array() {
        return a.iter().filter_map(|f| serde_json::from_value::<OutFile>(f.clone()).ok()).collect();
    }
    v["urls"]
        .as_array()
        .map(|a| a.iter().filter_map(|u| u.as_str().map(|u| OutFile { kind: OutKind::Video, url: u.to_string() })).collect())
        .unwrap_or_default()
}

/// The wait before the next try after `attempt` failed tries: `min(60, 2^attempt * 2)` seconds.
pub fn backoff(attempt: i32) -> Duration {
    let n = attempt.clamp(0, 5) as u32;
    Duration::from_secs((2u64.pow(n) * 2).min(60))
}

/// How many submits each provider account has made in the last 10 s (one server process holds them all).
#[derive(Debug, Default)]
pub struct Throttle {
    sent: Mutex<HashMap<Uuid, VecDeque<Instant>>>,
}

impl Throttle {
    pub fn new() -> Throttle {
        Throttle::default()
    }

    /// Takes one submit for `account` when fewer than `per_10s` were taken in the last 10 s.
    pub fn take(&self, account: Uuid, per_10s: u32) -> bool {
        self.take_at(account, per_10s, Instant::now())
    }

    fn take_at(&self, account: Uuid, per_10s: u32, now: Instant) -> bool {
        let mut sent = self.sent.lock().unwrap_or_else(|e| e.into_inner());
        let times = sent.entry(account).or_default();
        while times.front().is_some_and(|t| now.saturating_duration_since(*t) >= THROTTLE_WINDOW) {
            times.pop_front();
        }
        if times.len() >= per_10s as usize {
            return false;
        }
        times.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_files_read_back_what_succeeded_wrote_and_the_old_shape() {
        let f = |kind, url: &str| OutFile { kind, url: url.to_string() };
        let files = vec![f(OutKind::Video, "https://a/1"), f(OutKind::LastFrame, "https://a/2")];
        let written = serde_json::json!({ "files": files }).to_string();
        assert!(written.contains(r#""kind":"last_frame""#), "{written}");
        assert_eq!(saved_files(Some(r#"{"files":[{"kind":"video","url":"https://a/1"},{"kind":"last_frame","url":"https://a/2"}]}"#)), files);
        assert_eq!(saved_files(Some(&written)), files);
        // 3a's shape: every address is a video
        assert_eq!(saved_files(Some(r#"{"urls":["http://a/1","http://a/2"]}"#)), vec![f(OutKind::Video, "http://a/1"), f(OutKind::Video, "http://a/2")]);
        for odd in [None, Some(""), Some("content_policy: real_person"), Some("{}"), Some(r#"{"files": "x"}"#), Some(r#"{"urls": "x"}"#)] {
            assert!(saved_files(odd).is_empty(), "{odd:?}");
        }
        // one unreadable entry does not hide the others
        assert_eq!(saved_files(Some(r#"{"files":[{"kind":"video","url":"u"},{"kind":"sound","url":"v"},7]}"#)), vec![f(OutKind::Video, "u")]);
    }

    #[test]
    fn the_backoff_doubles_up_to_a_minute() {
        let s: Vec<u64> = [0, 1, 2, 3, 4, 5, 6, 40, -1].iter().map(|a| backoff(*a).as_secs()).collect();
        assert_eq!(s, [2, 4, 8, 16, 32, 60, 60, 60, 2]);
    }

    #[test]
    fn the_throttle_is_a_sliding_window_per_account() {
        let t = Throttle::new();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let t0 = Instant::now();
        assert!(t.take_at(a, 2, t0));
        assert!(t.take_at(a, 2, t0 + Duration::from_secs(3)));
        assert!(!t.take_at(a, 2, t0 + Duration::from_secs(5)), "two in 10 s");
        assert!(t.take_at(b, 2, t0 + Duration::from_secs(5)), "another account has its own window");
        assert!(t.take_at(a, 2, t0 + Duration::from_secs(10)), "the first one left the window");
        assert!(!t.take_at(a, 2, t0 + Duration::from_millis(12_900)));
        assert!(t.take_at(a, 2, t0 + Duration::from_secs(13)));
    }
}
