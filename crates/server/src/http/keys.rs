//! Keys (managers and admins only): each key is a provider account (Revana or Kie) at the provider's standard address,
//! its key sealed with the master key. A manager adds one (`POST /v1/admin/keys`), sees its balance, its people, what it
//! has in flight and what it spent (`GET /v1/admin/keys`), replaces it (`POST .../key`), renames it, switches it off or
//! makes it the team default (`PATCH`), and asks for its balance again (`POST .../balance`). The key text is never in an
//! answer, an audit row, a log line, an error or a `Debug` output; only its last four characters are shown.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::admin::{self, Balance};
use crate::auth::{Auth, Role};
use crate::error::ApiError;
use crate::http::object_body;
use crate::http::people::no_such_key;
use crate::spend::{self, cents, By, Spent};
use crate::AppState;

/// The model whose list of keys tells the team default: the first key in it. A new key joins the list of every model
/// this build knows that has no key yet or already runs on the key's API (`join_model`).
pub const KEY_MODEL: &str = "seedance-2.5";

/// The providers a manager can add a key for.
pub const PROVIDERS: [&str; 2] = ["revana", "kie"];

/// One list price: the provider, the model, the price by size and the input price by size. For a video model the
/// prices are USD per second of output and USD per second of input video; for a picture model USD per picture made
/// and USD per input picture (none: input pictures cost nothing).
pub type ListPrice = (&'static str, &'static str, &'static [(&'static str, f64)], &'static [(&'static str, f64)]);

/// The list prices a provider starts with for every model this build knows, when it has none yet for that model
/// (`docs/v2/providers.md`, section 10.3: the providers' price pages as read on 2026-11-23). `takes-server price set`
/// changes them; a price already set is kept. They only size the hold: the real charge is what the provider reports.
/// Kie bills each input picture of a Seedream 5.5 edit on top; its rate is not published, 0.0072 is worked out from
/// two figures on its pages (unconfirmed).
pub const LIST_PRICES: [ListPrice; 8] = [
    ("revana", "seedance-2.5", &[("480p", 0.09), ("720p", 0.21)], &[("480p", 0.059), ("720p", 0.15)]),
    ("kie", "seedance-2.5", &[("480p", 0.14), ("720p", 0.315)], &[("480p", 0.085), ("720p", 0.19)]),
    ("revana", "kling-4.0", &[("720p", 0.135), ("1080p", 0.20)], &[("720p", 0.08), ("1080p", 0.12)]),
    ("kie", "kling-4.0", &[("720p", 0.1425), ("1080p", 0.2125)], &[("720p", 0.085), ("1080p", 0.1275)]),
    ("revana", "nano-banana-2.1", &[("1K", 0.03), ("2K", 0.03), ("4K", 0.04)], &[]),
    ("kie", "nano-banana-2.1", &[("1K", 0.02), ("2K", 0.03), ("4K", 0.045)], &[]),
    ("revana", "seedream-5.5", &[("1K", 0.02), ("1.5K", 0.02), ("2K", 0.055)], &[]),
    ("kie", "seedream-5.5", &[("1K", 0.018), ("1.5K", 0.018), ("2K", 0.0315)], &[("1K", 0.0072), ("1.5K", 0.0072), ("2K", 0.0072)]),
];

/// The longest label, in characters.
const LABEL_MAX: usize = 80;

fn bad_label() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_label", "Give the key a label, 1 to 80 characters on one line.")
}

fn bad_request(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

fn clean_label(label: &str) -> Result<String, ApiError> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > LABEL_MAX || label.chars().any(char::is_control) {
        return Err(bad_label());
    }
    Ok(label.to_string())
}

/// The body of `POST /v1/admin/keys`. `Debug` never prints the key.
pub struct NewKeyBody {
    pub provider: String,
    pub label: String,
    pub key: String,
    /// Kie's dollars per credit (required for Kie, ignored for Revana).
    pub usd_per_credit: Option<f64>,
}

impl std::fmt::Debug for NewKeyBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewKeyBody")
            .field("provider", &self.provider)
            .field("label", &self.label)
            .field("key", &"<hidden>")
            .field("usd_per_credit", &self.usd_per_credit)
            .finish()
    }
}

impl NewKeyBody {
    /// Reads `{provider, label, key, usd_per_credit}`: provider `revana` or `kie` (422 `bad_provider`), a label of 1 to
    /// 80 characters (`bad_label`), a key long enough that its last four characters say nothing of it (`bad_key`), and
    /// for Kie a credit rate above 0 (`bad_provider_options`). 422 `bad_request` for a body that is no JSON object.
    pub fn parse(bytes: &[u8]) -> Result<NewKeyBody, ApiError> {
        let fields = object_body(bytes)?;
        let provider = fields.get("provider").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if !PROVIDERS.contains(&provider) {
            return Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_provider", "Choose Revana or Kie."));
        }
        let label = clean_label(fields.get("label").and_then(Value::as_str).unwrap_or(""))?;
        let key = fields.get("key").and_then(Value::as_str).unwrap_or("").to_string();
        admin::check_key(&key)?;
        let usd_per_credit = if provider == "kie" {
            let rate = fields.get("usd_per_credit").and_then(Value::as_f64).filter(|r| r.is_finite() && *r > 0.0);
            Some(rate.ok_or_else(|| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_provider_options", "Give the dollars per Kie credit, for example 0.005."))?)
        } else {
            None
        };
        Ok(NewKeyBody { provider: provider.to_string(), label, key, usd_per_credit })
    }
}

#[derive(sqlx::FromRow)]
struct KeyRow {
    id: Uuid,
    provider: String,
    label: String,
    key_last4: String,
    enabled: bool,
    last_fault: Option<String>,
    people: i64,
    in_flight: i64,
    balance_usd: Option<f64>,
    balance_at: Option<i64>,
    is_default: bool,
}

/// Every key (or the one key `only`): the default first, then by label. The default is the first key of the list
/// that is on in the list and switched on itself: a key that is switched off takes no work, so it is not shown as
/// the default. `people`: those put on it; in flight: its
/// rows being sent or made (states 1 and 5); the balance: its newest snapshot (the hourly check or a manager's read).
async fn rows(st: &AppState, only: Option<Uuid>) -> Result<Vec<KeyRow>, ApiError> {
    Ok(sqlx::query_as(
        "WITH dflt AS (SELECT p.provider_account_id AS id FROM model_policy p JOIN provider_accounts pa ON pa.id = p.provider_account_id
                        WHERE p.model = $1 AND p.enabled AND pa.enabled ORDER BY p.priority LIMIT 1)
         SELECT a.id, a.provider, a.label, a.key_last4, a.enabled, a.last_fault,
                (SELECT count(*) FROM users u WHERE u.provider_account_id = a.id) AS people,
                (SELECT count(*) FROM generations g WHERE g.provider_account_id = a.id AND g.state IN (1, 5)) AS in_flight,
                s.balance_usd::float8 AS balance_usd, (extract(epoch FROM s.at) * 1000)::bigint AS balance_at,
                EXISTS (SELECT 1 FROM dflt WHERE dflt.id = a.id) AS is_default
           FROM provider_accounts a
           LEFT JOIN LATERAL (SELECT b.balance_usd, b.at FROM provider_balance_snapshots b
                               WHERE b.provider_account_id = a.id ORDER BY b.at DESC, b.id DESC LIMIT 1) s ON true
          WHERE ($2::uuid IS NULL OR a.id = $2) AND a.provider <> 'flow' AND a.removed_at IS NULL
          ORDER BY is_default DESC, lower(a.label), a.label",
    )
    .bind(KEY_MODEL)
    .bind(only)
    .fetch_all(&st.db)
    .await?)
}

fn key_json(k: &KeyRow, spent: Spent) -> Value {
    let mut v = json!({
        "id": k.id.to_string(), "provider": k.provider, "label": k.label, "key_last4": k.key_last4, "enabled": k.enabled,
        "is_default": k.is_default, "people": k.people, "in_flight": k.in_flight, "last_fault": k.last_fault,
        "balance_usd": k.balance_usd.map(cents), "balance_at": k.balance_at,
    });
    if let (Value::Object(out), Value::Object(money)) = (&mut v, spent.money()) {
        out.extend(money);
    }
    v
}

/// One key's view, after a change; 404 `no_such_key` when there is none.
async fn key_view(st: &AppState, id: Uuid) -> Result<Value, ApiError> {
    let row = rows(st, Some(id)).await?.into_iter().next().ok_or_else(no_such_key)?;
    let spent = spend::by(&st.db, &st.cfg.budget_tz, By::Account).await?.remove(&id).unwrap_or_default();
    Ok(key_json(&row, spent))
}

/// The key `id` (as text from the path): its id and label; 404 `no_such_key` when there is none.
async fn find(st: &AppState, id: &str) -> Result<(Uuid, String), ApiError> {
    let id: Uuid = id.trim().parse().map_err(|_| no_such_key())?;
    let label: Option<String> = sqlx::query_scalar("SELECT label FROM provider_accounts WHERE id = $1 AND removed_at IS NULL").bind(id).fetch_optional(&st.db).await?;
    Ok((id, label.ok_or_else(no_such_key)?))
}

/// Whether the key is the first in the model's route that is switched on (as `rows` tells the default).
async fn is_default(st: &AppState, id: Uuid) -> Result<bool, ApiError> {
    let first: Option<Uuid> = sqlx::query_scalar(
        "SELECT p.provider_account_id FROM model_policy p JOIN provider_accounts pa ON pa.id = p.provider_account_id
          WHERE p.model = $1 AND p.enabled AND pa.enabled ORDER BY p.priority LIMIT 1",
    )
    .bind(KEY_MODEL)
    .fetch_optional(&st.db)
    .await?;
    Ok(first == Some(id))
}

/// Lets the new key called `label` serve `model`: the provider gets the model's list price when it has none, and the
/// key joins the model's list (first when the list has no key switched on, else last).
async fn join_model(st: &AppState, auth: &Auth, provider: &str, model: &str, label: &str, prices: &[(&str, f64)], input: &[(&str, f64)]) -> Result<(), ApiError> {
    let priced: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM price_table WHERE provider = $1 AND model = $2)").bind(provider).bind(model).fetch_one(&st.db).await?;
    if !priced {
        admin::set_price_as(&st.db, provider, model, prices, input, Some(auth)).await?;
    }
    // A model runs on one API (the owner's rule): the key joins a model that has no key yet, or one that already runs
    // on this key's API. A model on another API keeps it until a manager changes that on the Models page.
    let on_another_api: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
          WHERE p.model = $1 AND p.enabled AND a.provider <> $2)",
    )
    .bind(model)
    .bind(provider)
    .fetch_one(&st.db)
    .await?;
    if on_another_api {
        return Ok(());
    }
    let routed: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM model_policy WHERE model = $1 AND enabled)").bind(model).fetch_one(&st.db).await?;
    if routed {
        admin::add_route_as(&st.db, model, label, Some(auth)).await
    } else {
        admin::set_route_as(&st.db, model, label, Some(auth)).await
    }
}

/// After a key was put in (added or replaced): its balance is asked for once, so the manager sees at once whether the
/// provider takes it. A refused key is noted on the account as `key refused`; any other trouble only goes to the log.
async fn first_balance(st: &AppState, id: Uuid, label: &str) -> Result<(), ApiError> {
    match admin::read_balance(&st.db, &st.providers, id, st.cfg.balance_wait).await? {
        Balance::Read(_) => {}
        Balance::Failed { refused: true, .. } => st.providers.note_fault(&st.db, id, "key refused").await?,
        Balance::Failed { words, .. } => tracing::warn!("provider account {label}: no balance after its key was put in: {words}"),
    }
    Ok(())
}

/// `GET /v1/admin/keys` -> `{keys, providers, guard}`: every key, the default first, then by label; the providers a
/// key can be added for; and the key guard as it stands (`{set_up, problem, since}`: `guard::state`), so a manager
/// reads why takes wait when it is not set up or laptops cannot get through it.
pub async fn list(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let mut spent = spend::by(&st.db, &st.cfg.budget_tz, By::Account).await?;
    let keys: Vec<Value> = rows(&st, None).await?.iter().map(|k| key_json(k, spent.remove(&k.id).unwrap_or_default())).collect();
    // the APIs that had a key once and have none switched on now: nothing can be made with them (the page says so)
    let without_key: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT a.provider FROM provider_accounts a
          WHERE a.provider <> 'flow'
            AND NOT EXISTS (SELECT 1 FROM provider_accounts o WHERE o.provider = a.provider AND o.enabled AND o.removed_at IS NULL)
          ORDER BY a.provider",
    )
    .fetch_all(&st.db)
    .await?;
    Ok(Json(json!({"keys": keys, "providers": PROVIDERS, "without_key": without_key, "guard": crate::guard::state(st.cfg.guard.as_ref(), &st.providers.guard), "flow": flow_view(&st).await?})))
}

/// The team's Google Flow option as managers read it: `{exists, enabled, models, in_hand}`. `models`: how many models
/// are set to be made with Google Flow; `in_hand`: its takes that are not finished. It is no key: it has no secret, no
/// balance and no price (Google Flow uses the credits of the company's Google account, which every laptop signs in to).
pub(crate) async fn flow_view(st: &AppState) -> Result<Value, ApiError> {
    let row: Option<(Uuid, bool)> = sqlx::query_as("SELECT id, enabled FROM provider_accounts WHERE provider = 'flow'").fetch_optional(&st.db).await?;
    let models: i64 = sqlx::query_scalar("SELECT count(*) FROM models WHERE made_with = 'flow'").fetch_one(&st.db).await?;
    let in_hand: i64 = match row {
        Some((id, _)) => sqlx::query_scalar("SELECT count(*) FROM generations WHERE provider_account_id = $1 AND state IN (0, 1, 5, 6, 7)").bind(id).fetch_one(&st.db).await?,
        None => 0,
    };
    Ok(json!({"exists": row.is_some(), "enabled": row.is_some_and(|(_, on)| on), "models": models, "in_hand": in_hand}))
}

/// `PUT /v1/admin/flow` `{enabled}` -> `{exists, enabled, models, in_hand}`: switches the team's Google Flow option on
/// or off (managers and the owner). The first switch-on makes its row: provider `flow`, no key (an empty text, sealed
/// like a key so the column is never plain), no address. Switched off, every model that is set to Google Flow is made
/// with its API again (nothing is erased: their setting stays and counts again when the option is back on); takes
/// that are already with a laptop's helper finish. The audit row is `flow_switched`.
pub async fn flow_switch(State(st): State<AppState>, auth: Auth, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let on = fields.get("enabled").and_then(Value::as_bool).ok_or_else(|| bad_request("enabled must be true or false."))?;
    let now: Option<bool> = sqlx::query_scalar("SELECT enabled FROM provider_accounts WHERE provider = 'flow'").fetch_optional(&st.db).await?;
    match now {
        Some(was) if was == on => {}
        Some(_) => {
            sqlx::query("UPDATE provider_accounts SET enabled = $1, rev = rev + 1 WHERE provider = 'flow'").bind(on).execute(&st.db).await?;
            crate::auth::audit_by(&st.db, &auth, "flow_switched", takes_providers::flow::NAME, json!({"enabled": on})).await;
        }
        None if !on => {}
        None => {
            let sealed = crate::crypto::seal(&st.cfg.master_key, b"");
            // no limit of its own: every laptop's helper paces its own Google account
            let made = sqlx::query(
                "INSERT INTO provider_accounts (provider, label, base_url, key_enc, key_last4, options, max_submits_per_10s, max_in_flight)
                 VALUES ('flow', $1, '', $2, '', '{}', 100000, 1000000) ON CONFLICT DO NOTHING",
            )
            .bind(takes_providers::flow::NAME)
            .bind(&sealed)
            .execute(&st.db)
            .await?
            .rows_affected();
            if made == 0 && sqlx::query_scalar::<_, i64>("SELECT count(*) FROM provider_accounts WHERE provider = 'flow'").fetch_one(&st.db).await? == 0 {
                return Err(ApiError::new(StatusCode::CONFLICT, "label_taken", "A key is called \"Google Flow\". Give that key another name first, then switch Google Flow on."));
            }
            crate::auth::audit_by(&st.db, &auth, "flow_switched", takes_providers::flow::NAME, json!({"enabled": true, "first": true})).await;
        }
    }
    Ok(Json(flow_view(&st).await?))
}

/// `POST /v1/admin/keys` `{provider, label, key, usd_per_credit}` -> 201 the key. The account is made at the provider's
/// standard address (Kie's with its upload host), the key sealed; for every model this build knows the provider gets
/// its list price when it has none (`LIST_PRICES`) and the key joins the model's list (the first key of a list
/// becomes its first, later ones go last), unless the model runs on another API. Then the balance is asked for once:
/// a refused key is still kept, with `last_fault` "key refused". 409 `label_taken` for a label in use. Every step is an audit row naming the manager.
pub async fn create(State(st): State<AppState>, auth: Auth, body: Bytes) -> Result<(StatusCode, Json<Value>), ApiError> {
    auth.require(Role::Manager)?;
    let new = NewKeyBody::parse(&body)?;
    let cfg = &st.cfg;
    let (base_url, options) = match new.provider.as_str() {
        "kie" => (cfg.kie_url.as_str(), json!({"usd_per_credit": new.usd_per_credit, "upload_base": cfg.kie_upload_url})),
        _ => (cfg.revana_url.as_str(), json!({})),
    };
    let id = admin::add_provider_as(&st.db, cfg, &new.provider, &new.label, base_url, &new.key, &options, Some(&auth)).await?;
    let NewKeyBody { provider, label, .. } = new;
    for (_, model, prices, input) in LIST_PRICES.iter().filter(|p| p.0 == provider) {
        join_model(&st, &auth, &provider, model, &label, prices, input).await?;
    }
    first_balance(&st, id, &label).await?;
    // a key of an API that has a list of models: the list is read at once, so its models, prices and this key in
    // their lists are there when the manager looks (a list that cannot be read now is read again within a day)
    if provider == crate::catalogue::LISTED_PROVIDER {
        if let Err(e) = crate::catalogue::refresh(&st, Some(&auth)).await {
            tracing::warn!("the list of models could not be read after a key was added: {}", e.message);
        }
    }
    Ok((StatusCode::CREATED, Json(key_view(&st, id).await?)))
}

/// `POST /v1/admin/keys/{id}/key` `{key}` -> the key: the existing rotate (sealed, `rev` up, every worker builds its
/// adapter again without a restart), then one balance read as after an add.
pub async fn rotate(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let (id, label) = find(&st, &id).await?;
    let key = fields.get("key").and_then(Value::as_str).unwrap_or("");
    admin::rotate_key_as(&st.db, &st.cfg, &label, key, Some(&auth)).await?;
    first_balance(&st, id, &label).await?;
    Ok(Json(key_view(&st, id).await?))
}

/// `PATCH /v1/admin/keys/{id}` `{label?, enabled?, default?}` -> the key. A new label (409 `label_taken`); switched off
/// (no new requests; what it was sent still finishes) or on; `default: true` puts it first in the route (`false` asks
/// for nothing: another key is made the default instead). What already is changes and writes nothing.
pub async fn patch(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let (id, mut label) = find(&st, &id).await?;
    let new_label = match fields.get("label") {
        None => None,
        Some(Value::String(s)) => Some(clean_label(s)?),
        Some(_) => return Err(bad_label()),
    };
    let enabled = match fields.get("enabled") {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err(bad_request("enabled must be true or false.")),
    };
    let make_default = match fields.get("default") {
        None | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return Err(bad_request("default must be true or false.")),
    };
    if let Some(new) = new_label.filter(|l| *l != label) {
        admin::rename_account_as(&st.db, id, &new, Some(&auth)).await?;
        label = new;
    }
    if let Some(on) = enabled {
        let now: bool = sqlx::query_scalar("SELECT enabled FROM provider_accounts WHERE id = $1").bind(id).fetch_one(&st.db).await?;
        if now != on {
            admin::enable_account_as(&st.db, &label, on, Some(&auth)).await?;
        }
    }
    if make_default && !is_default(&st, id).await? {
        admin::set_route_as(&st.db, KEY_MODEL, &label, Some(&auth)).await?;
    }
    Ok(Json(key_view(&st, id).await?))
}

/// `DELETE /v1/admin/keys/{id}` -> `{removed, label}`: the key is removed for good (managers and the owner). Its
/// secret is erased from the server and it is shown nowhere any more; its costs and its history stay
/// (`admin::remove_account_as`). The last key that is on can be removed too: nothing is made with that API then. 404
/// `no_such_key` for a key that is not there.
pub async fn remove(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let (id, _) = find(&st, &id).await?;
    let label = admin::remove_account_as(&st.db, &st.cfg, id, Some(&auth)).await.map_err(|e| if e.status == StatusCode::NOT_FOUND { no_such_key() } else { e })?;
    Ok(Json(json!({"removed": true, "label": label})))
}

/// `POST /v1/admin/keys/{id}/balance` -> the key, with its balance read now (kept as a snapshot). A provider that gives
/// none: 502 `provider_error` with a sentence, and the key's row stays as it was.
pub async fn balance(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let (id, _) = find(&st, &id).await?;
    match admin::read_balance(&st.db, &st.providers, id, st.cfg.balance_wait).await? {
        Balance::Read(_) => Ok(Json(key_view(&st, id).await?)),
        Balance::Failed { words, .. } => Err(ApiError::new(StatusCode::BAD_GATEWAY, "provider_error", format!("The provider did not give a balance: {words}."))),
    }
}
