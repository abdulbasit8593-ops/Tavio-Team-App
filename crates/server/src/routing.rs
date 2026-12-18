//! Which provider account serves a model. Adapters are built once per account and kept until the account's `rev`
//! changes (a rotated key, new options, a switch); the account's key is decrypted only there, and nothing here prints it.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use sqlx::PgPool;
use takes_providers::Provider;
use uuid::Uuid;

use crate::crypto;
use crate::error::ApiError;
use crate::guard::{Guard, Watch};

/// An adapter and the limits of the account behind it.
#[derive(Clone, Debug)]
pub struct Route {
    pub account_id: Uuid,
    /// The account's provider (`provider_accounts.provider`, e.g. `revana`): prices, `generations.provider` and the
    /// ledger name the provider by this. The adapter's own `id()` is for logs only (ruling C1).
    pub provider_name: String,
    pub provider: Arc<dyn Provider>,
    /// The account's `options.hold_margin` (default 1.0, never below 1.0): a hold is the list price times this.
    pub hold_margin: f64,
    pub max_submits_per_10s: u32,
    pub max_in_flight: i64,
    /// Whether the account takes new requests (a switched-off account still finishes what it was sent).
    pub enabled: bool,
    /// Whether a fault (a refused key, no credit) is noted on the account: a call that works clears it.
    pub fault: bool,
}

/// A built adapter and the account `rev` it was built at.
struct Built {
    rev: i32,
    provider: Arc<dyn Provider>,
    /// Put in by a test (`set_adapter`): never rebuilt by a rev change (ruling C12).
    pinned: bool,
}

pub struct Providers {
    master_key: [u8; 32],
    /// Adapters may reach loopback addresses (development only).
    local_ok: bool,
    built: Mutex<HashMap<Uuid, Built>>,
    /// What the laptops last said of the key guard their requests go through.
    pub guard: Watch,
}

impl fmt::Debug for Providers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Providers").finish_non_exhaustive()
    }
}

pub fn no_route() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "no_route", "This model is not available.")
}

/// One account row as routing reads it.
#[derive(sqlx::FromRow)]
struct AccountRow {
    id: Uuid,
    max_submits_per_10s: i32,
    max_in_flight: i32,
    provider: String,
    options: serde_json::Value,
    rev: i32,
    enabled: bool,
    fault: bool,
}

const ACCOUNT_COLUMNS: &str = "a.id, a.max_submits_per_10s, a.max_in_flight, a.provider, a.options, a.rev, a.enabled, a.last_fault IS NOT NULL AS fault";

/// A person's order of a model's list is their own account (their key) first, then the account with the fewest
/// requests in hand (`IN_FLIGHT`), ties by priority: sorting by this rank of the account column `account` (0 for the
/// key of the user in parameter `$n`, else 1), then by `IN_FLIGHT`, then by `priority` gives it. `route_for` takes the
/// first of that order; `fallback::try_next` walks on along it.
pub(crate) fn person_rank(account: &str, user_param: u8) -> String {
    format!("CASE WHEN {account} = (SELECT u.provider_account_id FROM users u WHERE u.id = ${user_param}) THEN 0 ELSE 1 END")
}

/// How many requests an account (the alias `a`) has in hand: queued for it, being sent and being made (states 0, 1
/// and 5). A new request goes to the account of the model's list with the fewest, so the load spreads over its keys.
pub(crate) const IN_FLIGHT: &str = "(SELECT count(*) FROM generations f WHERE f.provider_account_id = a.id AND f.state IN (0, 1, 5))";

/// `options.hold_margin` as a figure of at least 1.0 (1.0 when it is missing or not a usable number).
pub fn hold_margin(options: &serde_json::Value) -> f64 {
    options.get("hold_margin").and_then(serde_json::Value::as_f64).filter(|m| m.is_finite()).map_or(1.0, |m| m.max(1.0))
}

/// The provider of the account `id` (`revana`, `kie`, `flow`); empty when there is no such account.
pub async fn provider_of(db: &PgPool, id: Uuid) -> Result<String, sqlx::Error> {
    Ok(sqlx::query_scalar("SELECT provider FROM provider_accounts WHERE id = $1").bind(id).fetch_optional(db).await?.unwrap_or_default())
}

/// Whether the account `id` is the team's Google Flow option (a take of it is made by the laptop's helper: no key, no
/// key guard, no price).
pub async fn is_flow(db: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(provider_of(db, id).await? == takes_providers::flow::PROVIDER)
}

/// Whether the team's Google Flow option is switched on.
pub async fn flow_on(db: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM provider_accounts WHERE provider = 'flow' AND enabled)").fetch_one(db).await
}

impl Providers {
    /// The Google Flow option as a route, when `model` is made with Google Flow now: the managers set it so, Google
    /// Flow can make it, and the option is switched on. Such a model goes to no key, whatever its list of keys says.
    async fn flow_route(&self, db: &PgPool, model: &str) -> Result<Option<Route>, ApiError> {
        if takes_providers::flow::twin(model).is_none() {
            return Ok(None);
        }
        let row: Option<AccountRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {ACCOUNT_COLUMNS} FROM provider_accounts a JOIN models m ON m.id = $1
              WHERE a.provider = 'flow' AND a.enabled AND m.made_with = 'flow' LIMIT 1"
        )))
        .bind(model)
        .fetch_optional(db)
        .await?;
        match row {
            Some(row) => Ok(Some(self.route_of(db, row).await?)),
            None => Ok(None),
        }
    }

    /// `local_ok`: development, where an adapter may reach loopback addresses (the stand-in); never in production.
    pub fn new(master_key: [u8; 32], local_ok: bool) -> Providers {
        Providers { master_key, local_ok, built: Mutex::new(HashMap::new()), guard: Watch::default() }
    }

    /// Of the model's list, the account with the fewest requests in hand (ties: the lowest priority number), among the
    /// entries that are switched on, whose account is switched on and whose provider has a price row for the model (a
    /// pair without a price would escape budgets). 422 `no_route` when there is none.
    pub async fn route(&self, db: &PgPool, model: &str) -> Result<Route, ApiError> {
        if let Some(flow) = self.flow_route(db, model).await? {
            return Ok(flow);
        }
        let row: Option<AccountRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {ACCOUNT_COLUMNS}
               FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
              WHERE p.model = $1 AND p.enabled AND a.enabled
                AND EXISTS (SELECT 1 FROM price_table t WHERE t.provider = a.provider AND t.model = p.model AND t.offered)
              ORDER BY {IN_FLIGHT}, p.priority LIMIT 1"
        )))
        .bind(model)
        .fetch_optional(db)
        .await?;
        self.route_of(db, row.ok_or_else(no_route)?).await
    }

    /// Like `route`, for `user`'s videos: the account the person is put on (`users.provider_account_id`, their key)
    /// first when it is one `route` could pick (switched on, in the model's list and switched on there, priced for the
    /// model); else the account of the list with the fewest requests in hand, ties by priority. 422 `no_route` when
    /// there is none.
    pub async fn route_for(&self, db: &PgPool, model: &str, user: Uuid) -> Result<Route, ApiError> {
        if let Some(flow) = self.flow_route(db, model).await? {
            return Ok(flow);
        }
        let row: Option<AccountRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {ACCOUNT_COLUMNS}
               FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
              WHERE p.model = $1 AND p.enabled AND a.enabled
                AND EXISTS (SELECT 1 FROM price_table t WHERE t.provider = a.provider AND t.model = p.model AND t.offered)
              ORDER BY {}, {IN_FLIGHT}, p.priority LIMIT 1",
            person_rank("a.id", 2)
        )))
        .bind(model)
        .bind(user)
        .fetch_optional(db)
        .await?;
        self.route_of(db, row.ok_or_else(no_route)?).await
    }

    /// Every account `route_for` could pick for `user`'s requests, in its order (their own key first, then the fewest
    /// requests in hand, ties by priority). A request goes to the first of them whose provider can make it: the
    /// providers do not all take the same references and settings of a model. An account whose adapter cannot be
    /// opened is left out (its reason is in the server log) unless it is the only one. 422 `no_route` when there is
    /// none.
    pub async fn routes_for(&self, db: &PgPool, model: &str, user: Uuid) -> Result<Vec<Route>, ApiError> {
        if let Some(flow) = self.flow_route(db, model).await? {
            return Ok(vec![flow]);
        }
        let rows: Vec<AccountRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {ACCOUNT_COLUMNS}
               FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
              WHERE p.model = $1 AND p.enabled AND a.enabled
                AND EXISTS (SELECT 1 FROM price_table t WHERE t.provider = a.provider AND t.model = p.model AND t.offered)
              ORDER BY {}, {IN_FLIGHT}, p.priority",
            person_rank("a.id", 2)
        )))
        .bind(model)
        .bind(user)
        .fetch_all(db)
        .await?;
        if rows.is_empty() {
            return Err(no_route());
        }
        let mut routes = Vec::with_capacity(rows.len());
        let mut unopened = None;
        for row in rows {
            match self.route_of(db, row).await {
                Ok(route) => routes.push(route),
                Err(e) => unopened = Some(e),
            }
        }
        match unopened {
            Some(e) if routes.is_empty() => Err(e),
            _ => Ok(routes),
        }
    }

    /// The route of one account, enabled or not: a job already sent keeps being polled where it was sent.
    /// 422 `no_route` for an account that does not exist.
    pub async fn by_account(&self, db: &PgPool, account_id: Uuid) -> Result<Route, ApiError> {
        let row: Option<AccountRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {ACCOUNT_COLUMNS} FROM provider_accounts a WHERE a.id = $1")))
            .bind(account_id)
            .fetch_optional(db)
            .await?;
        self.route_of(db, row.ok_or_else(no_route)?).await
    }

    async fn route_of(&self, db: &PgPool, a: AccountRow) -> Result<Route, ApiError> {
        let cached = self.built.lock().expect("the adapter cache").get(&a.id).filter(|b| b.pinned || b.rev == a.rev).map(|b| b.provider.clone());
        let provider = match cached {
            Some(p) => p,
            None => {
                // built from the row as it is now; its rev is read with the key, so a change made meanwhile shows as a
                // newer rev on the next call and is built then
                let (rev, built) = self.build(db, a.id).await?;
                let mut cache = self.built.lock().expect("the adapter cache");
                match cache.get(&a.id) {
                    // a test's adapter, or one built at a newer rev by another caller meanwhile: keep it
                    Some(b) if b.pinned || b.rev > rev => b.provider.clone(),
                    _ => {
                        cache.insert(a.id, Built { rev, provider: built.clone(), pinned: false });
                        built
                    }
                }
            }
        };
        Ok(Route {
            account_id: a.id,
            provider_name: a.provider,
            provider,
            hold_margin: hold_margin(&a.options),
            max_submits_per_10s: a.max_submits_per_10s.max(1) as u32,
            max_in_flight: i64::from(a.max_in_flight),
            enabled: a.enabled,
            fault: a.fault,
        })
    }

    /// Puts `provider` in place of the adapter of `account_id` (tests route a model to a fake provider this way). It
    /// stays in place whatever happens to the account's `rev` (ruling C12).
    #[cfg(feature = "test-util")]
    pub fn set_adapter(&self, account_id: Uuid, provider: Arc<dyn Provider>) {
        self.built.lock().expect("the adapter cache").insert(account_id, Built { rev: i32::MAX, provider, pinned: true });
    }

    /// The only place a provider key is decrypted. Returns the adapter and the account `rev` it was built at.
    async fn build(&self, db: &PgPool, id: Uuid) -> Result<(i32, Arc<dyn Provider>), ApiError> {
        let (provider, base_url, enc, options, rev): (String, String, Vec<u8>, serde_json::Value, i32) =
            sqlx::query_as("SELECT provider, base_url, key_enc, options, rev FROM provider_accounts WHERE id = $1").bind(id).fetch_one(db).await?;
        // Google Flow has no key: nothing is opened
        let key = if provider == takes_providers::flow::PROVIDER { String::new() } else { open_key(&self.master_key, id, &enc)? };
        let built = takes_providers::build(&provider, &base_url, &key, &options, self.local_ok).map_err(|e| {
            tracing::error!("provider account {id}: {e}");
            ApiError::internal()
        })?;
        Ok((rev, built))
    }

    /// What the app core of a laptop needs to send a request itself on the key of `account_id` (making on the laptop,
    /// docs/v2/LAPTOP.md): the provider, its addresses, the account's options and a sealed key for the key guard.
    /// The key itself never leaves this function: it is opened here, sealed for the guard with the hosts and the
    /// headers its own adapter names (`takes_providers::key_use`), and dropped. Besides `build` this is the only place
    /// a key is opened. Its callers are the claim's answer and a reroute's answer (`work::hand_out`, which writes the
    /// audit row) and a renewal of the lease (`seal_for_laptop`). No error or log line here holds a key or a sealed
    /// key, and the answer's `Debug` prints neither.
    pub async fn open_for_laptop(&self, db: &PgPool, account_id: Uuid, guard: &Guard, generation: Uuid, user: Uuid) -> Result<takes_core::wire::WorkRoute, ApiError> {
        let row: Option<(String, String, Vec<u8>, serde_json::Value)> =
            sqlx::query_as("SELECT provider, base_url, key_enc, options FROM provider_accounts WHERE id = $1").bind(account_id).fetch_optional(db).await?;
        let (provider, base_url, enc, options) = row.ok_or_else(no_route)?;
        let sealed = {
            let key = open_key(&self.master_key, account_id, &enc)?;
            let sealing = takes_providers::key_use(&provider, &base_url, &key, &options).and_then(|key_use| guard.seal(&key_use, generation, user));
            sealing.map_err(|e| {
                tracing::error!("provider account {account_id}: {e}");
                ApiError::internal()
            })?
        };
        let upload_base = options.get("upload_base").and_then(serde_json::Value::as_str).map(str::to_string);
        Ok(takes_core::wire::WorkRoute { account: account_id.to_string(), provider, base_url, upload_base, guard: sealed, options, local_ok: self.local_ok, spec: serde_json::Value::Null })
    }

    /// A fresh sealed key for a row a laptop already works on the key of `account_id`: the answer of a renewal of its
    /// lease. The key is opened and sealed as in `open_for_laptop`.
    pub async fn seal_for_laptop(&self, db: &PgPool, account_id: Uuid, guard: &Guard, generation: Uuid, user: Uuid) -> Result<takes_core::wire::WorkGuard, ApiError> {
        Ok(self.open_for_laptop(db, account_id, guard, generation, user).await?.guard)
    }

    /// Writes what went wrong with the account (`key refused`, `no credit`) for the manager's overview; the time is
    /// the database's. Only a change is written.
    pub async fn note_fault(&self, db: &PgPool, account: Uuid, words: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE provider_accounts SET last_fault = $2, last_fault_at = now() WHERE id = $1 AND last_fault IS DISTINCT FROM $2 AND removed_at IS NULL",
        )
        .bind(account)
        .bind(words)
        .execute(db)
        .await?;
        Ok(())
    }

    /// Clears the account's fault after a provider call that worked (nothing is written when none is set).
    pub async fn clear_fault(&self, db: &PgPool, account: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE provider_accounts SET last_fault = NULL, last_fault_at = NULL WHERE id = $1 AND last_fault IS NOT NULL")
            .bind(account)
            .execute(db)
            .await?;
        Ok(())
    }
}

/// Opens a sealed provider key; the error names the account, never the key.
pub(crate) fn open_key(master_key: &[u8; 32], id: Uuid, enc: &[u8]) -> Result<String, ApiError> {
    let key = crypto::open(master_key, enc).map_err(|e| {
        tracing::error!("provider account {id}: {e}");
        ApiError::internal()
    })?;
    String::from_utf8(key).map_err(|_| {
        tracing::error!("provider account {id}: the stored key is not text");
        ApiError::internal()
    })
}
