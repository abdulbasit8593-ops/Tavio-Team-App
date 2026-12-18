//! Sending a request to the next provider account in the model's list (in its person's order: their own key first, when
//! they are put on one, then the account with the fewest requests in hand), only when the first one definitely has no task
//! for it: a busy or no-credit answer to the create, a task the provider says failed for a busy reason, or an account
//! that cannot take queued work (switched off, or its ops wait ran out). Never after a time-out, a network error or
//! `submit_unknown` (two charges), never for a content or input refusal, and never when a provider-only option is set
//! (ruling C19).

use serde_json::{json, Map, Value};
use takes_providers::{Ask, RefFacts};
use uuid::Uuid;

use crate::ledger::{self, Asked, HoldFor};
use crate::queue::{self, Claimed, Rerouted};
use crate::routing::{person_rank, IN_FLIGHT};
use crate::worker::Stop;
use crate::AppState;

/// Options only some providers have; a request with one of them switched on stays where it is.
const PROVIDER_ONLY: &[&str] = &["return_last_frame", "web_search"];

/// What `try_next` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// The row is queued on `account` now, with its new hold.
    Moved { account: Uuid },
    /// It stays where it is, and why: `none` (no next account with a price), `option`, `reference` (a file or a
    /// setting the next provider does not take), `ceiling` or `limit`.
    Stay(&'static str),
}

/// Two amounts closer than this are the same amount.
const SAME_USD: f64 = 1e-9;

/// Whether a provider-only option is switched on in the stored params.
fn provider_only_option(params: &Value) -> bool {
    PROVIDER_ONLY.iter().any(|o| params.get(*o).and_then(Value::as_bool) == Some(true))
}

/// Offers the claimed row to the next account of the model's list in its person's order (their own key first, then
/// the account with the fewest requests in hand, ties by `model_policy.priority`: the order `routing::route_for`
/// starts with). The account must be enabled, switched on in the list, have a price row for its provider, and be one
/// the request has not been on yet (its own account, and every account a hold was placed on for it), so a request is
/// never sent back to an account it has left. Within the per-job ceiling (`fallback_factor` × the row's open hold)
/// and every spending limit. `why` goes in the audit row.
pub(crate) async fn try_next(state: &AppState, c: &Claimed, why: &str) -> Result<Next, Stop> {
    try_next_with(state, c, why, None).await
}

/// `try_next`, and what becomes of the lease when the row moves: `keep` `None` clears it (the row is claimed again
/// later), `Some(length)` leaves the row with the laptop that holds it (`queue::reroute_with`).
pub(crate) async fn try_next_with(state: &AppState, c: &Claimed, why: &str, keep: Option<std::time::Duration>) -> Result<Next, Stop> {
    let db = &state.db;
    if provider_only_option(&c.params) {
        return Ok(Next::Stay("option"));
    }
    // a take that is made with Google Flow never moves to a key: that would spend money nobody asked for
    if crate::routing::is_flow(db, c.provider_account_id).await? {
        return Ok(Next::Stay("none"));
    }
    let next: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT a.id FROM model_policy p JOIN provider_accounts a ON a.id = p.provider_account_id
          WHERE p.model = $1 AND p.enabled AND a.enabled AND a.id <> $2
            AND NOT EXISTS (SELECT 1 FROM usage_ledger l WHERE l.generation_id = $4 AND l.kind = 'hold' AND l.provider_account_id = a.id)
            AND EXISTS (SELECT 1 FROM price_table t WHERE t.provider = a.provider AND t.model = p.model AND t.offered)
          ORDER BY {}, {IN_FLIGHT}, p.priority LIMIT 1",
        person_rank("a.id", 3),
    )))
    .bind(&c.model)
    .bind(c.provider_account_id)
    .bind(c.user_id)
    .bind(c.id)
    .fetch_optional(db)
    .await?;
    let Some(next) = next else { return Ok(Next::Stay("none")) };
    let route = match state.providers.by_account(db, next).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("generation {}: the next provider account could not be opened ({}); it stays", c.id, e.message);
            return Ok(Next::Stay("none"));
        }
    };
    // every reference must fit the next provider's limits, and the request be one it can make (the server's own
    // sizes, kinds and lengths)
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
        .map(|(role, kind, ext, bytes, width, height, ms)| RefFacts {
            role,
            kind,
            ext,
            bytes: u64::try_from(bytes).unwrap_or(0),
            width: side(width),
            height: side(height),
            duration_ms: side(ms),
        })
        .collect();
    let limits = route.provider.ref_limits();
    let limit_of = |kind: &str| match kind {
        "image" => limits.image_bytes,
        "video" => limits.video_bytes,
        "audio" => limits.audio_bytes,
        _ => limits.image_bytes.min(limits.video_bytes).min(limits.audio_bytes),
    };
    let params: Map<String, Value> = c.params.as_object().cloned().unwrap_or_default();
    let ask = Ask { model: &c.model, mode: &c.mode, prompt: &c.prompt, params: &params, refs: &refs };
    if refs.iter().any(|r| r.bytes > limit_of(&r.kind)) || route.provider.refuses(&ask).is_some() {
        return Ok(Next::Stay("reference"));
    }
    // the new hold, priced as a submit prices it
    let Some(price) = ledger::price(db, &route.provider_name, &c.model).await? else { return Ok(Next::Stay("none")) };
    let picture: bool = sqlx::query_scalar("SELECT kind = 'image' FROM models WHERE id = $1").bind(&c.model).fetch_optional(db).await?.unwrap_or(false);
    let asked = Asked {
        model: &c.model,
        picture,
        mode: &c.mode,
        size: params.get("resolution").and_then(Value::as_str).unwrap_or(""),
        sound: params.get("sound").and_then(Value::as_bool).unwrap_or(false),
        quality: params.get("quality").and_then(Value::as_str).unwrap_or(""),
        aspect: params.get("aspect_ratio").and_then(Value::as_str).unwrap_or(""),
        duration_s: params.get("duration").and_then(Value::as_u64).and_then(|d| u32::try_from(d).ok()),
        input_video_ms: refs.iter().filter(|r| r.role == "video" || r.role == "source").map(|r| u64::from(r.duration_ms)).sum(),
        input_images: u32::try_from(refs.iter().filter(|r| r.role == "image").count()).unwrap_or(u32::MAX),
    };
    let amount = match ledger::list_hold(&price, &asked, route.provider.as_ref(), route.hold_margin) {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!("generation {}: the next provider cannot price it ({e}); it stays", c.id);
            return Ok(Next::Stay("none"));
        }
    };
    let old = ledger::open_hold(db, c.id).await?.map(|(_, usd)| usd);
    if let Some(old) = old {
        if amount > state.cfg.fallback_factor * old + SAME_USD {
            return Ok(Next::Stay("ceiling"));
        }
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
    match queue::reroute_with(db, &c.lease(), &hold, amount, &state.cfg.budget_tz, keep).await? {
        Rerouted::Done => {}
        Rerouted::OverLimit => return Ok(Next::Stay("limit")),
        Rerouted::Lost => return Err(Stop::Lost),
    }
    let (short_id, from, to): (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT g.short_id, (SELECT label FROM provider_accounts WHERE id = $2), (SELECT label FROM provider_accounts WHERE id = $3)
           FROM generations g WHERE g.id = $1",
    )
    .bind(c.id)
    .bind(c.provider_account_id)
    .bind(route.account_id)
    .fetch_one(db)
    .await?;
    crate::auth::audit(db, None, "rerouted", &short_id, json!({"generation": c.id.to_string(), "from": from, "to": to, "why": why, "hold_usd": amount})).await;
    tracing::info!("generation {}: sent on to the next provider account ({why})", c.id);
    Ok(Next::Moved { account: route.account_id })
}
