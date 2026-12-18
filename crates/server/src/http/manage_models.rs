//! The managers' side of models (`/v1/manage/models`, managers and admins only): every model with its switch, the
//! limit on its settings, its prices and the provider accounts it may use (`GET`); switching a model on or off,
//! renaming it and limiting its settings (`PATCH .../{id}`); which accounts serve it, in order (`PUT
//! .../{id}/routes`); reading the providers' own lists again (`POST .../refresh`); switching several models at once
//! (`POST .../switch`); and "I have looked at the list" (`POST .../seen`), after which a model is no longer new. Every
//! change is an audit line naming who made it, marked `agent` when an agent token did. Editors get 403 before the
//! body is looked at.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Map, Value};
use takes_core::manifest::{check_value, Manifest};
use uuid::Uuid;

use crate::auth::{audit_by, Auth, Role};
use crate::error::ApiError;
use crate::http::object_body;
use crate::http::people::no_such_key;
use crate::models::{self, Model};
use crate::routing::IN_FLIGHT;
use crate::AppState;

/// The longest name a manager gives a model, in characters.
const LABEL_MAX: usize = 80;

fn no_model() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "unknown_model", "There is no such model.")
}

fn unprocessable(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// One entry of a model's list of accounts.
#[derive(sqlx::FromRow)]
struct RouteRow {
    model: String,
    account_id: Uuid,
    provider: String,
    label: String,
    enabled: bool,
    account_enabled: bool,
    in_flight: i64,
}

/// The lists of every model (or of the model `only`), each in the order requests are offered (ties of the load).
async fn routes(st: &AppState, only: Option<&str>) -> Result<Vec<RouteRow>, ApiError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.model, a.id AS account_id, a.provider, a.label, p.enabled, a.enabled AS account_enabled, {IN_FLIGHT} AS in_flight
           FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
          WHERE $1::text IS NULL OR p.model = $1
          ORDER BY p.model, p.priority"
    )))
    .bind(only)
    .fetch_all(&st.db)
    .await?)
}

/// A model as managers see it. A route's `enabled` is its switch in this model's list, `account_enabled` the key's own
/// switch (a route is used only when both are on), `priority` its place in the list (0 first), `in_flight` what the
/// account has in hand for every model.
fn model_json(m: &Model, routes: &[RouteRow], prices: &[PriceRow]) -> Value {
    let priced: Vec<Value> = prices
        .iter()
        .filter(|p| p.model == m.id)
        .map(|p| json!({"provider": p.provider, "unit": p.unit, "rates": p.usd_per_second, "input": p.video_input, "offered": p.offered, "from_list": p.from_list}))
        .collect();
    let list: Vec<Value> = routes
        .iter()
        .filter(|r| r.model == m.id)
        .enumerate()
        .map(|(place, r)| {
            json!({"account_id": r.account_id.to_string(), "provider": r.provider, "label": r.label, "enabled": r.enabled,
                   "account_enabled": r.account_enabled, "priority": place, "in_flight": r.in_flight})
        })
        .collect();
    // `made_with`: where the managers set it to be made (`api` or `flow`); `on_flow`: it is made with Google Flow now
    // (set so, and the team's Google Flow option is on); `flow`: its twin on Google Flow (`{name, costs_credits,
    // in_switch, note}`), null for a model Google Flow cannot make
    json!({"id": m.id, "label": m.label, "kind": m.kind, "enabled": m.enabled, "allowed": m.allowed, "manifest": m.manifest, "routes": list,
           "maker": m.maker, "source": m.source, "unusable": m.unusable, "left_out": m.left_out, "offered": m.offered, "arrived_at": m.arrived_at,
           "prices": priced, "made_with": if m.made_with == "flow" { "flow" } else { "api" }, "on_flow": m.on_flow,
           "flow": takes_providers::flow::twin_json(&m.id)})
}

/// A provider's price of a model, as managers read it.
#[derive(sqlx::FromRow)]
struct PriceRow {
    model: String,
    provider: String,
    unit: String,
    usd_per_second: Value,
    video_input: Value,
    offered: bool,
    from_list: bool,
}

/// The prices of every model (or of the model `only`).
async fn prices(st: &AppState, only: Option<&str>) -> Result<Vec<PriceRow>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT model, provider, unit, usd_per_second, video_input, offered, from_list FROM price_table WHERE $1::text IS NULL OR model = $1 ORDER BY model, provider",
    )
    .bind(only)
    .fetch_all(&st.db)
    .await?)
}

/// One model's view, after a change; 404 `unknown_model` when there is none.
async fn model_view(st: &AppState, id: &str) -> Result<Value, ApiError> {
    let model = models::find(&st.db, id).await?.ok_or_else(no_model)?;
    Ok(model_json(&model, &routes(st, Some(id)).await?, &prices(st, Some(id)).await?))
}

/// `GET /v1/manage/models` -> `{models: [{id, label, kind, enabled, allowed, manifest, routes, maker, source,
/// unusable, left_out, offered, arrived_at, prices}], refresh, seen_at}`: every model, switched on or not, with the
/// whole manifest (not cut down), its list of accounts and its price on each API. `refresh` is the newest reading of
/// the providers' lists (`{at, ok, summary}`, or null), `seen_at` when the caller last said they looked (null: never):
/// a model with a later `arrived_at` is new to them.
pub async fn list(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let routes = routes(&st, None).await?;
    let prices = prices(&st, None).await?;
    let models: Vec<Value> = models::all(&st.db).await?.iter().map(|m| model_json(m, &routes, &prices)).collect();
    let seen_at: Option<i64> = sqlx::query_scalar("SELECT extract(epoch FROM models_seen_at)::bigint FROM users WHERE id = $1").bind(auth.user_id).fetch_optional(&st.db).await?.flatten();
    let flow = json!({"on": crate::routing::flow_on(&st.db).await?});
    Ok(Json(json!({"models": models, "refresh": crate::catalogue::last(&st).await?, "seen_at": seen_at, "flow": flow})))
}

/// `POST /v1/manage/models/refresh` -> `{refresh: {at, ok, summary}}`: reads the providers' own lists of models now
/// (a read with the keys the server holds; nothing is made) and writes what changed (`catalogue::refresh`). The
/// summary says how many models are new, no longer offered, back, changed, and how many prices changed.
pub async fn refresh(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    crate::catalogue::refresh(&st, Some(&auth)).await?;
    Ok(Json(json!({"refresh": crate::catalogue::last(&st).await?})))
}

/// `POST /v1/manage/models/seen` -> `{seen_at}`: the caller has looked at the list; what arrived before now is no
/// longer new to them.
pub async fn seen(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let at: i64 = sqlx::query_scalar("UPDATE users SET models_seen_at = now() WHERE id = $1 RETURNING extract(epoch FROM models_seen_at)::bigint").bind(auth.user_id).fetch_one(&st.db).await?;
    Ok(Json(json!({"seen_at": at})))
}

/// The most models one `switch` names.
const SWITCH_MAX: usize = 500;

/// `POST /v1/manage/models/switch` `{ids: [..], enabled}` -> `{changed: [id], skipped: [{id, why}]}`: switches several
/// models on or off at once. A model that cannot be used yet, or that no API offers any more, is not switched on: it
/// is in `skipped` with the reason. Each change is the audit row `model_changed`, as a single switch writes it.
pub async fn switch(State(st): State<AppState>, auth: Auth, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let on = fields.get("enabled").and_then(Value::as_bool).ok_or_else(|| unprocessable("bad_request", "enabled must be true or false."))?;
    let ids: Vec<&str> = fields.get("ids").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if ids.is_empty() || ids.len() > SWITCH_MAX {
        return Err(unprocessable("bad_request", "Name the models to switch as ids."));
    }
    let (mut changed, mut skipped) = (Vec::new(), Vec::new());
    for id in ids {
        let Some(model) = models::find(&st.db, id.trim()).await? else {
            skipped.push(json!({"id": id, "why": "There is no such model."}));
            continue;
        };
        if on {
            if let Some(why) = cannot_switch_on(&model) {
                skipped.push(json!({"id": model.id, "why": why}));
                continue;
            }
        }
        if model.enabled == on {
            continue;
        }
        sqlx::query("UPDATE models SET enabled = $2, updated_by = $3, updated_at = now() WHERE id = $1").bind(&model.id).bind(on).bind(auth.user_id).execute(&st.db).await?;
        audit_by(&st.db, &auth, "model_changed", &model.id, json!({"enabled": on})).await;
        changed.push(model.id);
    }
    Ok(Json(json!({"changed": changed, "skipped": skipped})))
}

/// Why a model cannot be switched on, in plain words; `None` when it can.
fn cannot_switch_on(m: &Model) -> Option<String> {
    if let Some(why) = &m.unusable {
        return Some(format!("{} cannot be used yet. {why}", m.label));
    }
    if !m.offered {
        return Some(format!("{} is no longer offered.", m.label));
    }
    None
}

/// A setting value in a sentence: text as it is, anything else as JSON.
fn plain(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// The managers' limit as it is stored: every key a setting of the model, every list at least one value, every value
/// one the setting accepts. 422 `bad_allowed` with a sentence that names what is wrong.
fn clean_allowed(manifest: &Manifest, raw: &Map<String, Value>) -> Result<Map<String, Value>, ApiError> {
    let bad = |message: String| unprocessable("bad_allowed", message);
    let mut out = Map::new();
    for (id, values) in raw {
        let p = manifest.params.iter().find(|p| p.id == *id).ok_or_else(|| bad(format!("{id} is not a setting of this model.")))?;
        let list = values
            .as_array()
            .filter(|l| !l.is_empty())
            .ok_or_else(|| bad(format!("Allow at least one value for {}, or leave it out to allow everything.", p.label)))?;
        if let Some(wrong) = list.iter().find(|v| !check_value(p, v)) {
            return Err(bad(format!("{} is not a value {} can have.", plain(wrong), p.label)));
        }
        out.insert(id.clone(), Value::Array(list.clone()));
    }
    Ok(out)
}

/// 422 `flow_off`: a model is set to Google Flow only while the team's Google Flow option is switched on.
fn flow_off() -> ApiError {
    unprocessable("flow_off", "Google Flow is switched off for the team. Switch it on first, on the Keys page.")
}

/// `POST /v1/manage/models/made-with` `{flow: true|false}` -> `{changed: [id], switched_on: [id], flow_on}`: the
/// managers' one switch "Make Omni, Nano Banana and Veo 3.1 with Google Flow". `true` sets every model of the team's
/// list that Google Flow can make and that the switch covers (`flow::TWINS` with `in_switch`: Omni 1.1 Flash, the Nano
/// Banana models and Veo 3.1) to be made with Google Flow, **and switches each of them on** (a model from an API's
/// list arrives switched off, and one that is off is offered to nobody: `switched_on` names those). `false` sets them
/// back to their API and switches nothing off. 422 `flow_off` when the team's Google Flow option is not switched on.
/// Each change is the audit row `model_changed`.
pub async fn made_with_all(State(st): State<AppState>, auth: Auth, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let flow = fields.get("flow").and_then(Value::as_bool).ok_or_else(|| unprocessable("bad_request", "flow must be true or false."))?;
    let on = crate::routing::flow_on(&st.db).await?;
    if flow && !on {
        return Err(flow_off());
    }
    let to = if flow { "flow" } else { "" };
    let (mut changed, mut switched_on) = (Vec::new(), Vec::new());
    for twin in takes_providers::flow::TWINS.iter().filter(|t| t.in_switch) {
        let done = sqlx::query("UPDATE models SET made_with = $2, updated_by = $3, updated_at = now() WHERE id = $1 AND made_with <> $2")
            .bind(twin.model)
            .bind(to)
            .bind(auth.user_id)
            .execute(&st.db)
            .await?
            .rows_affected();
        // made with Google Flow, a model is of use only when it is switched on (Flow makes it whatever its API says)
        let woke = flow
            && sqlx::query("UPDATE models SET enabled = true, updated_by = $2, updated_at = now() WHERE id = $1 AND NOT enabled")
                .bind(twin.model)
                .bind(auth.user_id)
                .execute(&st.db)
                .await?
                .rows_affected()
                > 0;
        if done > 0 || woke {
            let mut detail = Map::new();
            if done > 0 {
                detail.insert("made_with".into(), json!(if flow { "flow" } else { "api" }));
            }
            if woke {
                detail.insert("enabled".into(), json!(true));
            }
            detail.insert("by".into(), json!("the switch for all"));
            audit_by(&st.db, &auth, "model_changed", twin.model, Value::Object(detail)).await;
        }
        if done > 0 {
            changed.push(twin.model);
        }
        if woke {
            switched_on.push(twin.model);
        }
    }
    Ok(Json(json!({"changed": changed, "switched_on": switched_on, "flow_on": on})))
}

/// What a `PATCH` asks for; `None` where the body says nothing.
struct Change {
    enabled: Option<bool>,
    label: Option<String>,
    allowed: Option<Map<String, Value>>,
    /// `Some("flow")` or `Some("")` (its API).
    made_with: Option<String>,
}

impl Change {
    fn read(fields: &Map<String, Value>, manifest: &Manifest) -> Result<Change, ApiError> {
        let enabled = match fields.get("enabled") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => return Err(unprocessable("bad_request", "enabled must be true or false.")),
        };
        let bad_label = || unprocessable("bad_label", "Give the model a name, 1 to 80 characters on one line.");
        let label = match fields.get("label") {
            None => None,
            Some(Value::String(s)) => {
                let s = s.trim();
                if s.is_empty() || s.chars().count() > LABEL_MAX || s.chars().any(char::is_control) {
                    return Err(bad_label());
                }
                Some(s.to_string())
            }
            Some(_) => return Err(bad_label()),
        };
        let allowed = match fields.get("allowed") {
            None => None,
            // no limit at all
            Some(Value::Null) => Some(Map::new()),
            Some(Value::Object(raw)) => Some(clean_allowed(manifest, raw)?),
            Some(_) => return Err(unprocessable("bad_allowed", "allowed must list the allowed values of each limited setting.")),
        };
        let made_with = match fields.get("made_with").map(|v| v.as_str().map(str::trim)) {
            None => None,
            Some(Some("flow")) => Some("flow".to_string()),
            Some(Some("api" | "")) => Some(String::new()),
            Some(_) => return Err(unprocessable("bad_request", "made_with is \"api\" or \"flow\".")),
        };
        Ok(Change { enabled, label, allowed, made_with })
    }
}

/// `PATCH /v1/manage/models/{id}` `{enabled?, allowed?, label?, made_with?}` -> the model. `made_with`: `flow` (the
/// model is made with Google Flow on each maker's laptop, with the settings Flow offers; 422 `no_flow_twin` for a
/// model Google Flow cannot make, 422 `flow_off` while the team's Google Flow option is off; a model that is switched
/// off is switched on with it) or `api` (with its API; nothing is switched off). `enabled: false` takes the model away
/// from everyone (new requests for it answer `no_route`; what is already being made finishes). `allowed` replaces the
/// whole limit: `{"<setting>": [values]}`, a setting left out allows everything, `null` or `{}` lifts every limit.
/// What already is so changes and writes nothing; every change is the audit row `model_changed`.
pub async fn patch(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let model = models::find(&st.db, id.trim()).await?.ok_or_else(no_model)?;
    let change = Change::read(&fields, &model.manifest)?;
    let enabled = change.enabled.filter(|e| *e != model.enabled);
    // a model that is, or is being, set to Google Flow can be switched on whatever its API says of it
    let to_flow = change.made_with.as_deref().map_or(model.made_with == "flow", |w| w == "flow") && takes_providers::flow::twin(&model.id).is_some();
    if enabled == Some(true) && !to_flow {
        if let Some(why) = cannot_switch_on(&model) {
            return Err(unprocessable("cannot_be_used", why));
        }
    }
    let label = change.label.filter(|l| *l != model.label);
    let allowed = change.allowed.filter(|a| *a != model.allowed);
    let made_with = change.made_with.filter(|w| *w != model.made_with);
    if made_with.as_deref() == Some("flow") {
        if takes_providers::flow::twin(&model.id).is_none() {
            return Err(unprocessable("no_flow_twin", format!("Google Flow cannot make {}. It stays on its API.", model.label)));
        }
        if !crate::routing::flow_on(&st.db).await? {
            return Err(flow_off());
        }
    }
    // set to Google Flow, a model that is off is switched on with it: off, nobody would be offered it (Google Flow
    // makes it whatever its API says, so nothing stands in the way)
    let enabled = if made_with.as_deref() == Some("flow") && !model.enabled && change.enabled.is_none() { Some(true) } else { enabled };
    if enabled.is_none() && label.is_none() && allowed.is_none() && made_with.is_none() {
        return Ok(Json(model_view(&st, &model.id).await?));
    }
    sqlx::query(
        "UPDATE models SET enabled = COALESCE($2, enabled), label = COALESCE($3, label), allowed = COALESCE($4, allowed),
                made_with = COALESCE($6, made_with), updated_by = $5, updated_at = now()
          WHERE id = $1",
    )
    .bind(&model.id)
    .bind(enabled)
    .bind(&label)
    .bind(allowed.clone().map(Value::Object))
    .bind(auth.user_id)
    .bind(&made_with)
    .execute(&st.db)
    .await?;
    let mut detail = Map::new();
    if let Some(to) = &made_with {
        detail.insert("made_with".into(), json!(if to == "flow" { "flow" } else { "api" }));
    }
    if let Some(on) = enabled {
        detail.insert("enabled".into(), json!(on));
    }
    if let Some(to) = &label {
        detail.insert("label".into(), json!({"from": model.label, "to": to}));
    }
    if let Some(to) = allowed {
        detail.insert("allowed".into(), json!({"from": model.allowed, "to": to}));
    }
    audit_by(&st.db, &auth, "model_changed", &model.id, Value::Object(detail)).await;
    Ok(Json(model_view(&st, &model.id).await?))
}

/// One entry of the list a `PUT .../routes` sends.
struct Wanted {
    account: Uuid,
    label: String,
    enabled: bool,
}

/// Reads `{routes: [{account_id, enabled}]}` (`enabled` left out is on) and looks every account up: 404 `no_such_key`
/// for one that does not exist, 422 `bad_request` for a list that names one twice, 422 `no_price` (in plain words) for
/// an account whose provider has no price for the model.
async fn wanted_routes(st: &AppState, model: &Model, fields: &Map<String, Value>) -> Result<Vec<Wanted>, ApiError> {
    let list = fields.get("routes").and_then(Value::as_array).ok_or_else(|| unprocessable("bad_request", "Send the list of keys as routes."))?;
    let mut out: Vec<Wanted> = Vec::with_capacity(list.len());
    for entry in list {
        let account: Uuid = entry.get("account_id").and_then(Value::as_str).and_then(|s| s.trim().parse().ok()).ok_or_else(no_such_key)?;
        let enabled = match entry.get("enabled") {
            None => true,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(unprocessable("bad_request", "enabled must be true or false.")),
        };
        if out.iter().any(|w| w.account == account) {
            return Err(unprocessable("bad_request", "A key is in the list twice."));
        }
        let row: Option<(String, String, bool)> = sqlx::query_as(
            "SELECT a.label, a.provider, EXISTS (SELECT 1 FROM price_table t WHERE t.provider = a.provider AND t.model = $2 AND t.offered)
               FROM provider_accounts a WHERE a.id = $1 AND a.removed_at IS NULL",
        )
        .bind(account)
        .bind(&model.id)
        .fetch_optional(&st.db)
        .await?;
        let (label, provider, priced) = row.ok_or_else(no_such_key)?;
        if !priced {
            return Err(unprocessable(
                "no_price",
                format!("{label} cannot be used for {}: its API ({provider}) does not offer this model.", model.label),
            ));
        }
        out.push(Wanted { account, label, enabled });
    }
    Ok(out)
}

/// Writes the model's list: the named accounts in order (priority = place), then the accounts the list no longer names,
/// switched off (their rows stay; nothing is erased). One change of a model's list at a time. `(model, priority)` is
/// unique, so every row is first moved past the end and then put in its place.
async fn write_routes(st: &AppState, model: &str, wanted: &[Wanted]) -> Result<(), ApiError> {
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT id FROM models WHERE id = $1 FOR UPDATE").bind(model).execute(&mut *tx).await?;
    let old: Vec<(Uuid, i32)> =
        sqlx::query_as("SELECT provider_account_id, priority FROM model_policy WHERE model = $1 ORDER BY priority").bind(model).fetch_all(&mut *tx).await?;
    let mut list: Vec<(Uuid, bool)> = wanted.iter().map(|w| (w.account, w.enabled)).collect();
    list.extend(old.iter().filter(|(account, _)| !wanted.iter().any(|w| w.account == *account)).map(|(account, _)| (*account, false)));
    let end = i32::try_from(list.len()).unwrap_or(i32::MAX);
    let past = old.iter().map(|(_, priority)| *priority).max().unwrap_or(0).max(end).saturating_add(1);
    for (n, (account, _)) in old.iter().enumerate() {
        sqlx::query("UPDATE model_policy SET priority = $3 WHERE model = $1 AND provider_account_id = $2")
            .bind(model)
            .bind(account)
            .bind(past.saturating_add(i32::try_from(n).unwrap_or(i32::MAX)))
            .execute(&mut *tx)
            .await?;
    }
    for (place, (account, enabled)) in list.iter().enumerate() {
        sqlx::query(
            "INSERT INTO model_policy (model, provider_account_id, priority, enabled) VALUES ($1, $2, $3, $4)
             ON CONFLICT (model, provider_account_id) DO UPDATE SET priority = EXCLUDED.priority, enabled = EXCLUDED.enabled, updated_at = now()",
        )
        .bind(model)
        .bind(account)
        .bind(i32::try_from(place).unwrap_or(i32::MAX))
        .bind(enabled)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// `PUT /v1/manage/models/{id}/routes` `{routes: [{account_id, enabled}]}` -> the model. The list, in order, becomes
/// the model's list of accounts (priority = place). An account the list no longer names stays in the model's list,
/// switched off, after the named ones: nothing is erased, and it serves nothing. An account of a provider with no
/// price for the model is refused (`no_price`). The audit row `model_routes_set` keeps the list.
pub async fn set_routes(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let fields = object_body(&body)?;
    let model = models::find(&st.db, id.trim()).await?.ok_or_else(no_model)?;
    let wanted = wanted_routes(&st, &model, &fields).await?;
    write_routes(&st, &model.id, &wanted).await?;
    let kept: Vec<Value> = wanted.iter().map(|w| json!({"account": w.account.to_string(), "label": w.label, "enabled": w.enabled})).collect();
    audit_by(&st.db, &auth, "model_routes_set", &model.id, json!({"routes": kept})).await;
    Ok(Json(model_view(&st, &model.id).await?))
}
