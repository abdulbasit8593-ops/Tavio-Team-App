//! A provider's own list of models becomes the team's list of models (migration 0030). The server reads the list of
//! every Revana key (`Provider::catalogue`: a read with the key the server holds; nothing is made) at start, once a
//! day and when a manager asks, and writes what it finds:
//!
//! - A model the team does not have yet gets a row, switched OFF, with a manifest made from the list
//!   (`takes_providers::catalogue::map_entry`).
//! - A model that came from a list before is brought up to date: its manifest, who made it, whether it can be used.
//!   Its switch, the managers' limits (cut down to values the model still has) and a name a manager gave it stay.
//! - One of the models this build describes itself (`source = builtin`) keeps its manifest: the list only refreshes
//!   its price and whether it is offered.
//! - The price of every listed model becomes the provider's price row (`from_list`), with how its request is written
//!   (`spec`). Nobody types a price for a provider that has a list.
//! - Every key of the provider joins the list of keys of every model it lists, unless the model runs on another API.
//! - A model the list no longer has stays: its price row is marked not offered, and a model no list offers any more is
//!   marked "no longer offered". Nothing is erased.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use serde_json::{json, Map, Value};
use takes_core::manifest::{check_value, Manifest};
use takes_providers::catalogue::{counts, map_entry, Mapped};
use tokio::sync::watch;
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::ApiError;
use crate::AppState;

/// The provider whose keys have a list of models.
pub const LISTED_PROVIDER: &str = "revana";
/// How often the server reads the lists by itself.
const EVERY: Duration = Duration::from_secs(24 * 3600);
/// How long after the start the first reading happens (the server answers requests first).
const FIRST_AFTER: Duration = Duration::from_secs(3);
/// How long one key's list may take.
const WAIT: Duration = Duration::from_secs(90);
/// Class id of the lock that lets one reading run at a time (`pg_advisory_xact_lock(6000030, 0)`).
const LOCK_CLASS: i32 = 6_000_030;

/// Reads the lists at start and then once a day, until `stop`.
pub async fn run(state: AppState, mut stop: watch::Receiver<bool>) {
    let mut wait = FIRST_AFTER;
    loop {
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        if *stop.borrow() {
            return;
        }
        match refresh(&state, None).await {
            Ok(summary) => tracing::info!("the list of models was read: {summary}"),
            Err(e) => tracing::warn!("the list of models could not be read: {}", e.message),
        }
        wait = EVERY;
    }
}

/// The newest reading: `{at, ok, summary}`, or `null` when the lists were never read.
pub async fn last(st: &AppState) -> Result<Value, ApiError> {
    let row: Option<(i64, bool, Value)> =
        sqlx::query_as("SELECT extract(epoch FROM at)::bigint, ok, summary FROM catalogue_refreshes ORDER BY id DESC LIMIT 1").fetch_optional(&st.db).await?;
    Ok(row.map_or(Value::Null, |(at, ok, summary)| json!({"at": at, "ok": ok, "summary": summary})))
}

/// What the managers allow of a model, cut down to what its manifest still has: a setting that is gone is dropped, a
/// value the setting no longer takes is dropped, and a setting with no value left is dropped (it allows everything
/// again, which is safer than allowing nothing).
fn kept_allowed(manifest: &Manifest, allowed: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (id, values) in allowed {
        let Some(p) = manifest.params.iter().find(|p| p.id == *id) else { continue };
        let kept: Vec<Value> = values.as_array().map(|l| l.iter().filter(|v| check_value(p, v)).cloned().collect()).unwrap_or_default();
        if !kept.is_empty() {
            out.insert(id.clone(), Value::Array(kept));
        }
    }
    out
}

/// The larger of two price maps, tier by tier: with several keys whose prices differ, the hold must cover the dearest.
fn dearest(a: &mut Map<String, Value>, b: &Map<String, Value>) {
    for (tier, usd) in b {
        let old = a.get(tier).and_then(Value::as_f64);
        if usd.as_f64().is_some_and(|new| old.is_none_or(|o| new > o)) {
            a.insert(tier.clone(), usd.clone());
        }
    }
}

/// Reads the list of every key of the listed provider and writes what changed (the rules are at the top of this file).
/// `by`: the manager who asked (`None`: the server itself). The answer is the summary that is also kept:
/// `{keys, read, failed: [label], total, added, gone, back, changed, prices, cannot, other_kinds, error?}`. An
/// error only when the database fails; a list that cannot be read is told in the summary (`ok: false` in the kept
/// row when no list could be read at all) and nothing is changed then.
pub async fn refresh(st: &AppState, by: Option<&Auth>) -> Result<Value, ApiError> {
    let accounts: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, label FROM provider_accounts WHERE provider = $1 AND enabled ORDER BY label").bind(LISTED_PROVIDER).fetch_all(&st.db).await?;
    let mut merged: BTreeMap<String, Mapped> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    let (mut read, mut other_kinds) = (0usize, 0usize);
    for (id, label) in &accounts {
        let list = match st.providers.by_account(&st.db, *id).await {
            Ok(route) => match tokio::time::timeout(WAIT, route.provider.catalogue()).await {
                Ok(Ok(list)) => Some(list),
                Ok(Err(e)) => {
                    tracing::warn!("provider account {label}: its list of models could not be read: {e}");
                    None
                }
                Err(_) => {
                    tracing::warn!("provider account {label}: its list of models did not arrive in time");
                    None
                }
            },
            Err(_) => None,
        };
        let Some(list) = list else {
            failed.push(label.clone());
            continue;
        };
        read += 1;
        other_kinds = other_kinds.max(counts(&list).1);
        for entry in list["data"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let Some(m) = map_entry(entry) else { continue };
            match merged.get_mut(&m.id) {
                Some(have) => {
                    dearest(&mut have.price.rates, &m.price.rates);
                    dearest(&mut have.price.input, &m.price.input);
                }
                None => {
                    order.push(m.id.clone());
                    merged.insert(m.id.clone(), m);
                }
            }
        }
    }
    let mut summary = json!({"keys": accounts.len(), "read": read, "failed": failed, "other_kinds": other_kinds});
    if read == 0 {
        summary["error"] = json!(if accounts.is_empty() { "There is no Revana key yet. Add one under Keys, then the list is read." } else { "The list could not be read. Try again in a moment." });
        note(st, by, false, &summary).await?;
        return Ok(summary);
    }

    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1, 0)").bind(LOCK_CLASS).execute(&mut *tx).await?;
    let rows: Vec<(String, String, String, Value, Value, bool, Option<String>)> =
        sqlx::query_as("SELECT id, source, label, manifest, allowed, offered, unusable FROM models").fetch_all(&mut *tx).await?;
    let mut have: HashMap<String, (String, String, Value, Value, bool, Option<String>)> =
        rows.into_iter().map(|(id, source, label, manifest, allowed, offered, unusable)| (id, (source, label, manifest, allowed, offered, unusable))).collect();
    let old_prices: Vec<(String, Value, Value, bool)> =
        sqlx::query_as("SELECT model, usd_per_second, video_input, offered FROM price_table WHERE provider = $1").bind(LISTED_PROVIDER).fetch_all(&mut *tx).await?;
    let old_prices: HashMap<String, (Value, Value, bool)> = old_prices.into_iter().map(|(model, rates, input, offered)| (model, (rates, input, offered))).collect();
    let account_ids: Vec<Uuid> = accounts.iter().map(|(id, _)| *id).collect();

    let (mut added, mut back, mut changed, mut prices, mut cannot) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut new_ids: Vec<String> = Vec::new();
    for id in &order {
        let m = &merged[id];
        let manifest = serde_json::to_value(&m.manifest).unwrap_or_default();
        if m.unusable.is_some() {
            cannot += 1;
        }
        match have.remove(id) {
            None => {
                sqlx::query(
                    "INSERT INTO models (id, label, kind, manifest, enabled, maker, source, unusable, left_out, offered)
                     VALUES ($1, $2, $3, $4, false, $5, 'catalogue', $6, $7, true)",
                )
                .bind(&m.id)
                .bind(&m.name)
                .bind(&m.kind)
                .bind(&manifest)
                .bind(&m.maker)
                .bind(&m.unusable)
                .bind(json!(m.left_out))
                .execute(&mut *tx)
                .await?;
                added += 1;
                new_ids.push(m.id.clone());
            }
            Some((source, _, _, _, offered, _)) if source == "builtin" => {
                // this build's own description of the model stays the truth; the list says who made it and that it is offered
                sqlx::query("UPDATE models SET maker = $2, offered = true WHERE id = $1 AND (maker <> $2 OR NOT offered)").bind(&m.id).bind(&m.maker).execute(&mut *tx).await?;
                if !offered {
                    back += 1;
                }
            }
            Some((_, label, old_manifest, allowed, offered, unusable)) => {
                let old_name = old_manifest["name"].as_str().unwrap_or("").to_string();
                // a name a manager gave stays; a name that was the list's own follows the list
                let label = if label == old_name { m.name.clone() } else { label };
                let allowed_now = kept_allowed(&m.manifest, allowed.as_object().unwrap_or(&Map::new()));
                let differs = old_manifest != manifest || unusable != m.unusable;
                sqlx::query(
                    "UPDATE models SET label = $2, kind = $3, manifest = $4, maker = $5, unusable = $6, left_out = $7, offered = true, allowed = $8,
                            updated_at = CASE WHEN $9 THEN now() ELSE updated_at END
                      WHERE id = $1",
                )
                .bind(&m.id)
                .bind(&label)
                .bind(&m.kind)
                .bind(&manifest)
                .bind(&m.maker)
                .bind(&m.unusable)
                .bind(json!(m.left_out))
                .bind(Value::Object(allowed_now))
                .bind(differs)
                .execute(&mut *tx)
                .await?;
                if differs {
                    changed += 1;
                }
                if !offered {
                    back += 1;
                }
            }
        }
        // the price row of the listed provider, with how the model's request is written
        let (rates, input) = (Value::Object(m.price.rates.clone()), Value::Object(m.price.input.clone()));
        if let Some((old_rates, old_input, _)) = old_prices.get(id) {
            if *old_rates != rates || *old_input != input {
                prices += 1;
            }
        }
        sqlx::query(
            "INSERT INTO price_table (provider, model, usd_per_second, video_input, unit, spec, offered, from_list)
             VALUES ($1, $2, $3, $4, $5, $6, true, true)
             ON CONFLICT (provider, model) DO UPDATE SET usd_per_second = EXCLUDED.usd_per_second, video_input = EXCLUDED.video_input, unit = EXCLUDED.unit,
                   spec = EXCLUDED.spec, offered = true, from_list = true, updated_at = now()",
        )
        .bind(LISTED_PROVIDER)
        .bind(&m.id)
        .bind(&rates)
        .bind(&input)
        .bind(&m.price.unit)
        .bind(&m.spec)
        .execute(&mut *tx)
        .await?;
    }
    // every key of the provider serves every model it lists, unless the model runs on another API (the owner's rule:
    // a model runs on one API). A key that is in a model's list already keeps its place and its switch.
    sqlx::query(
        "INSERT INTO model_policy (model, provider_account_id, priority, enabled)
         SELECT t.model, a.id,
                COALESCE((SELECT max(p.priority) FROM model_policy p WHERE p.model = t.model), -1) + row_number() OVER (PARTITION BY t.model ORDER BY a.label),
                true
           FROM price_table t JOIN provider_accounts a ON a.provider = t.provider AND a.id = ANY($2)
          WHERE t.provider = $1 AND t.offered AND t.from_list
            AND NOT EXISTS (SELECT 1 FROM model_policy p WHERE p.model = t.model AND p.provider_account_id = a.id)
            AND NOT EXISTS (SELECT 1 FROM model_policy p JOIN provider_accounts o ON o.id = p.provider_account_id
                             WHERE p.model = t.model AND p.enabled AND o.provider <> t.provider)",
    )
    .bind(LISTED_PROVIDER)
    .bind(&account_ids)
    .execute(&mut *tx)
    .await?;
    // what the lists no longer have: the price row stays, marked; a model that came from a list and that no list
    // offers any more is marked too
    let listed: HashSet<&String> = order.iter().collect();
    let mut gone: Vec<String> = Vec::new();
    for (model, (_, _, offered)) in &old_prices {
        if *offered && !listed.contains(model) {
            let from_list: bool = sqlx::query_scalar("UPDATE price_table SET offered = false, updated_at = now() WHERE provider = $1 AND model = $2 AND from_list RETURNING true")
                .bind(LISTED_PROVIDER)
                .bind(model)
                .fetch_optional(&mut *tx)
                .await?
                .unwrap_or(false);
            if from_list {
                gone.push(model.clone());
            }
        }
    }
    sqlx::query(
        "UPDATE models m SET offered = false, updated_at = now()
          WHERE m.source = 'catalogue' AND m.offered AND NOT EXISTS (SELECT 1 FROM price_table t WHERE t.model = m.id AND t.offered)",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    gone.sort();
    for (key, value) in [("total", order.len()), ("added", added), ("gone", gone.len()), ("back", back), ("changed", changed), ("prices", prices), ("cannot", cannot)] {
        summary[key] = json!(value);
    }
    summary["added_ids"] = json!(new_ids.iter().take(50).collect::<Vec<_>>());
    summary["gone_ids"] = json!(gone.iter().take(50).collect::<Vec<_>>());
    note(st, by, true, &summary).await?;
    Ok(summary)
}

/// Keeps a reading (`catalogue_refreshes`) and, when a manager asked or something changed, an audit row.
async fn note(st: &AppState, by: Option<&Auth>, ok: bool, summary: &Value) -> Result<(), ApiError> {
    sqlx::query("INSERT INTO catalogue_refreshes (by_user, ok, summary) VALUES ($1, $2, $3)").bind(by.map(|a| a.user_id)).bind(ok).bind(summary).execute(&st.db).await?;
    let moved = ["added", "gone", "back", "changed", "prices"].iter().any(|k| summary[*k].as_u64().unwrap_or(0) > 0);
    match by {
        Some(auth) => crate::auth::audit_by(&st.db, auth, "models_list_read", LISTED_PROVIDER, summary.clone()).await,
        None if moved => crate::auth::audit(&st.db, None, "models_list_read", LISTED_PROVIDER, summary.clone()).await,
        None => {}
    }
    Ok(())
}
