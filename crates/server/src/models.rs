//! Models as data (migration 0018): one row per model with its manifest, whether managers have it switched on, and
//! their limit on its settings. The built-in models are put in at start when they are missing; a row is never
//! overwritten. Every other model comes from a provider's own list (`catalogue.rs`, migration 0030), switched off
//! until a manager switches it on. Editors get each model cut down to what the managers allow (`Model::view`), and every request is
//! checked against the same limit (`Model::check_allowed`).

use axum::http::StatusCode;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use takes_core::manifest::{builtin_models, same_value, Manifest, ParamDef};

use crate::error::ApiError;
use crate::http::keys::LIST_PRICES;

/// One row of `models`.
#[derive(Clone, Debug)]
pub struct Model {
    pub id: String,
    /// The name managers gave it (the manifest's own name at first).
    pub label: String,
    /// `video` or `image`.
    pub kind: String,
    pub manifest: Manifest,
    pub enabled: bool,
    /// `{"<parameter id>": [allowed values]}`; a parameter that is absent allows everything.
    pub allowed: Map<String, Value>,
    /// Who made the model ("Google"); empty when not known. For managers only.
    pub maker: String,
    /// `builtin` (this build describes it) or `catalogue` (made from a provider's list).
    pub source: String,
    /// Why the model cannot be used yet, for managers; `None` when it can.
    pub unusable: Option<String>,
    /// The ways of making the form leaves out, each with its reason (for managers).
    pub left_out: Value,
    /// A provider still offers the model.
    pub offered: bool,
    /// When the model arrived in the team's list (seconds since 1970).
    pub arrived_at: i64,
    /// Where the managers set the model to be made: `` (its API) or `flow` (Google Flow).
    pub made_with: String,
    /// The model is made with Google Flow now: it is set so, Google Flow can make it, and the team's Google Flow
    /// option is switched on. Editors then get the settings Flow offers, and its requests go to no key.
    pub on_flow: bool,
}

pub fn setting_not_allowed() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "setting_not_allowed", "This setting is not available.")
}

type Row = (String, String, String, Value, bool, Value, String, String, Option<String>, Value, bool, i64, String, bool);

const COLUMNS: &str = "id, label, kind, manifest, enabled, allowed, maker, source, unusable, left_out, offered, extract(epoch FROM arrived_at)::bigint, made_with,
    (made_with = 'flow' AND EXISTS (SELECT 1 FROM provider_accounts fa WHERE fa.provider = 'flow' AND fa.enabled)) AS on_flow";

/// A row as a `Model`; `None` (with a log line) when its stored manifest cannot be read.
fn model_of((id, label, kind, manifest, enabled, allowed, maker, source, unusable, left_out, offered, arrived_at, made_with, on_flow): Row) -> Option<Model> {
    let manifest = match serde_json::from_value::<Manifest>(manifest) {
        Ok(m) => m,
        Err(e) => {
            tracing::error!("model {id}: its stored manifest cannot be read: {e}");
            return None;
        }
    };
    let allowed = match allowed {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    // a model Google Flow cannot make is never on Flow, whatever its row says
    let on_flow = on_flow && takes_providers::flow::twin(&id).is_some();
    Some(Model { id, label, kind, manifest, enabled, allowed, maker, source, unusable, left_out, offered, arrived_at, made_with, on_flow })
}

/// Puts every built-in model in that has no row yet. A row that is there is left as it is.
pub async fn seed_builtin(db: &PgPool) -> Result<(), sqlx::Error> {
    for m in builtin_models() {
        sqlx::query("INSERT INTO models (id, label, kind, manifest) VALUES ($1, $2, $3, $4) ON CONFLICT (id) DO NOTHING")
            .bind(&m.id)
            .bind(&m.name)
            .bind(&m.kind)
            .bind(serde_json::to_value(&m).unwrap_or_default())
            .execute(db)
            .await?;
    }
    Ok(())
}

/// Brings a database that was made before a built-in model existed up to date, once per model, at start. A provider
/// that already has a price for some model gets the list price of every built-in model it has none for
/// (`LIST_PRICES`). A built-in model that has no list of accounts at all gets the list of the first built-in model:
/// the same accounts in the same order, each one whose provider has a price for it. A price or a list that is there is
/// never changed, so what a manager set stays. Each thing added is one audit row.
pub async fn seed_new_models(db: &PgPool) -> Result<(), sqlx::Error> {
    let models = builtin_models();
    let rates = |prices: &[(&str, f64)]| -> Value { Value::Object(prices.iter().map(|(size, usd)| (size.to_string(), json!(usd))).collect()) };
    for (provider, model, prices, input) in LIST_PRICES {
        let Some(manifest) = models.iter().find(|m| m.id == model) else { continue };
        let unit = crate::admin::price_unit(&manifest.kind);
        let added = sqlx::query(
            "INSERT INTO price_table (provider, model, usd_per_second, video_input, unit)
             SELECT $1, $2, $3, $4, $5 WHERE EXISTS (SELECT 1 FROM price_table WHERE provider = $1)
             ON CONFLICT (provider, model) DO NOTHING",
        )
        .bind(provider)
        .bind(model)
        .bind(rates(prices))
        .bind(rates(input))
        .bind(unit)
        .execute(db)
        .await?
        .rows_affected();
        if added > 0 {
            let detail = json!({"usd_per_second": rates(prices), "video_input": rates(input), "unit": unit, "why": "list price of a new model"});
            crate::auth::audit(db, None, "price_set", &format!("{provider}/{model}"), detail).await;
        }
    }
    let Some(first) = models.first() else { return Ok(()) };
    for m in models.iter().skip(1) {
        let added = sqlx::query(
            "INSERT INTO model_policy (model, provider_account_id, priority, enabled)
             SELECT $1, p.provider_account_id, p.priority, p.enabled
               FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
              WHERE p.model = $2
                AND NOT EXISTS (SELECT 1 FROM model_policy x WHERE x.model = $1)
                AND EXISTS (SELECT 1 FROM price_table t WHERE t.provider = a.provider AND t.model = $1)",
        )
        .bind(&m.id)
        .bind(&first.id)
        .execute(db)
        .await?
        .rows_affected();
        if added > 0 {
            crate::auth::audit(db, None, "model_routes_set", &m.id, json!({"why": "a new model takes the list of the first model", "like": first.id, "accounts": added})).await;
        }
    }
    Ok(())
}

/// Every model: the built-in ones in their own order (the first is the model a request gets when it names none), then
/// every other by its name.
pub async fn all(db: &PgPool) -> Result<Vec<Model>, ApiError> {
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM models ORDER BY id"))).fetch_all(db).await?;
    let builtin: Vec<String> = builtin_models().into_iter().map(|m| m.id).collect();
    let mut models: Vec<Model> = rows.into_iter().filter_map(model_of).collect();
    models.sort_by_key(|m| (builtin.iter().position(|id| *id == m.id).unwrap_or(usize::MAX), m.label.to_lowercase()));
    Ok(models)
}

/// The model `id`, switched on or not; `None` when there is none.
pub async fn find(db: &PgPool, id: &str) -> Result<Option<Model>, ApiError> {
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM models WHERE id = $1"))).bind(id).fetch_optional(db).await?;
    Ok(row.and_then(model_of))
}

/// Cuts one parameter down to the managers' values: an enum keeps only those options, a number offers them as its
/// presets (and its range shrinks to them), `only` lists them for every kind, and a default that is not among them
/// becomes the first of them.
fn limit(p: &mut ParamDef, allowed: &[Value]) {
    let Some(first) = allowed.first() else { return };
    match p.kind.as_str() {
        "enum" => p.options.retain(|o| allowed.iter().any(|v| v.as_str() == Some(o.as_str()))),
        "int" | "int_or_auto" => {
            p.presets = allowed.to_vec();
            let numbers = || allowed.iter().filter_map(Value::as_i64);
            if let (Some(lo), Some(hi)) = (numbers().min(), numbers().max()) {
                (p.min, p.max) = (Some(lo), Some(hi));
            }
        }
        _ => {}
    }
    if !allowed.iter().any(|v| same_value(v, &p.default)) {
        p.default = first.clone();
    }
    p.only = Some(allowed.to_vec());
}

impl Model {
    /// Whether editors may be offered the model at all: switched on, usable, and still offered by a provider. (It
    /// also needs a key: routing says that.)
    pub fn offered_to_editors(&self) -> bool {
        // made with Google Flow, the model needs no API that still offers it
        self.enabled && (self.on_flow || (self.unusable.is_none() && self.offered))
    }

    /// The model as editors get it: the managers' name for it, its kind, and every limited parameter cut down
    /// (`limit`). No provider, account or price is in a manifest.
    pub fn view(&self) -> Manifest {
        // made with Google Flow: the settings Flow offers, whole (the managers' limits belong to the API's settings)
        if self.on_flow {
            if let Some(m) = takes_providers::flow::manifest(&self.id, &self.label) {
                return m;
            }
        }
        let mut m = self.manifest.clone();
        m.name = self.label.clone();
        m.kind = self.kind.clone();
        for p in &mut m.params {
            if let Some(allowed) = self.allowed.get(&p.id).and_then(Value::as_array) {
                limit(p, allowed);
            }
        }
        m
    }

    /// 422 `setting_not_allowed` when the request sets a parameter to a value outside the managers' limit. A
    /// parameter the mode fixes (the aspect ratio of a start frame) is not looked at: the mode's own value is used.
    pub fn check_allowed(&self, mode: &str, params: &Map<String, Value>) -> Result<(), ApiError> {
        if self.on_flow {
            return Ok(());
        }
        for p in &self.manifest.params {
            let Some(allowed) = self.allowed.get(&p.id).and_then(Value::as_array) else { continue };
            if p.lock.as_ref().is_some_and(|l| l.modes.iter().any(|m| m == mode)) {
                continue;
            }
            if params.get(&p.id).is_some_and(|v| !allowed.iter().any(|a| same_value(a, v))) {
                return Err(setting_not_allowed());
            }
        }
        Ok(())
    }
}
