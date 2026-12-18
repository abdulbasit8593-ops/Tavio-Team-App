//! The spend ledger: what a request is expected to cost, the hold placed when it is taken in, and how that hold is
//! closed — a `release` plus a `settle` at the provider's real charge, or a `release` alone when nothing was charged.
//!
//! Rows of `usage_ledger` are never changed (a trigger refuses it). `generations.held_usd` mirrors a generation's open
//! hold so that finding it is one indexed look; no laptop ever reads it. Money is USD as `f64` here and
//! `numeric(12,6)` in Postgres, always bound as `$n::float8::numeric`.
//!
//! Locks (Q15, ruling C2): only a submit and a reroute take the ledger lock ([`lock`]), before any generations row
//! and before the `seq` trigger's lock. [`hold`], [`release`] and [`settle`] never take it; they lock the one
//! generations row they close, inside the caller's transaction.

use std::collections::HashMap;

use serde_json::{json, Value};
use sqlx::{PgConnection, PgExecutor, PgPool};
use takes_providers::Provider;
use uuid::Uuid;

/// Class id of the ledger lock, taken as `pg_advisory_xact_lock(6000004, 0)`: one lock for the whole team, so two
/// submits at the edge of a limit are checked one after the other.
pub const LEDGER_LOCK_CLASS: i32 = 6_000_004;

/// Two amounts closer than this are the same amount: a product of prices that lands a binary hair off a figure of
/// four decimals is that figure (4 × 0.09 is 0.36, not 0.3601).
const SAME_USD: f64 = 1e-9;

/// A model's list price on one provider: USD per output second by resolution, and USD per second of input video by
/// resolution (empty: input video is charged at the output rate). For a picture model (`price_table.unit` is
/// `per_image`) the same two maps hold USD per picture made, by size, and USD per input picture, by size (empty:
/// input pictures cost nothing).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Price {
    pub per_second: HashMap<String, f64>,
    pub video_input: HashMap<String, f64>,
}

/// What a request's price depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JobFacts<'a> {
    pub mode: &'a str,
    pub resolution: &'a str,
    /// The asked length; `None` is auto (the provider picks).
    pub duration_s: Option<u32>,
    /// The length of all input video (reference videos and an edit's source), in milliseconds.
    pub input_video_ms: u64,
}

/// The seconds a provider bills: the output's length plus the input video's, each in whole seconds rounded up. The
/// output is the asked length, `auto_seconds` (the provider's own auto length) when none was asked, and in mode
/// `edit` the source's length whatever was asked.
pub fn billed_seconds(f: &JobFacts, auto_seconds: u32) -> u32 {
    let input = u32::try_from(f.input_video_ms.div_ceil(1000)).unwrap_or(u32::MAX);
    let output = if f.mode == "edit" && input > 0 { input } else { f.duration_s.unwrap_or(auto_seconds) };
    output.saturating_add(input)
}

/// `amount` rounded up to four decimals; an amount within 1e-9 of a four-decimal figure is that figure.
pub fn round_up_usd(amount: f64) -> f64 {
    let nearest = (amount * 1e4).round() / 1e4;
    if (amount - nearest).abs() <= SAME_USD {
        nearest
    } else {
        (amount * 1e4).ceil() / 1e4
    }
}

/// The hold for a request: billed seconds × the rate × `margin`, rounded up to four decimals (the margin enters once,
/// before rounding). The rate is the input-video rate of the resolution when there is input video (the output rate
/// when the price has none), else the output rate. `Err` when the resolution has no price or `margin` is not above 0.
pub fn estimate_usd(p: &Price, f: &JobFacts, auto_seconds: u32, margin: f64) -> Result<f64, String> {
    let output_rate = p.per_second.get(f.resolution);
    let rate = if f.input_video_ms > 0 { p.video_input.get(f.resolution).or(output_rate) } else { output_rate };
    let rate = *rate.ok_or_else(|| format!("no rate is set for {}", f.resolution))?;
    if !(rate.is_finite() && rate >= 0.0) {
        return Err(format!("the rate for {} is not a usable figure", f.resolution));
    }
    if !(margin.is_finite() && margin > 0.0) {
        return Err("the hold margin must be a figure above 0".to_string());
    }
    Ok(round_up_usd(f64::from(billed_seconds(f, auto_seconds)) * rate * margin))
}

/// The hold for one picture: the price of a picture of `size`, plus the price of each of its `input_images` when the
/// price names one, times `margin`, rounded up to four decimals. `Err` when the size has no price or `margin` is not
/// above 0.
pub fn estimate_image_usd(p: &Price, size: &str, input_images: u32, margin: f64) -> Result<f64, String> {
    let each = *p.per_second.get(size).ok_or_else(|| format!("no price is set for {size}"))?;
    let input = p.video_input.get(size).copied().unwrap_or(0.0);
    if !(each.is_finite() && each >= 0.0 && input.is_finite() && input >= 0.0) {
        return Err(format!("the price for {size} is not a usable figure"));
    }
    if !(margin.is_finite() && margin > 0.0) {
        return Err("the hold margin must be a figure above 0".to_string());
    }
    Ok(round_up_usd((each + input * f64::from(input_images)) * margin))
}

/// What decides a request's list price, as the server knows it (its own lengths and counts, never the editor's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Asked<'a> {
    pub model: &'a str,
    /// The model makes pictures (`models.kind` is `image`): priced per picture, not per second.
    pub picture: bool,
    pub mode: &'a str,
    /// The size asked for (`720p`, `1K`, ...); empty for a model without sizes.
    pub size: &'a str,
    /// Sound was asked for (some prices have a tier with sound).
    pub sound: bool,
    /// The quality tier asked for, on a model priced by one; else empty.
    pub quality: &'a str,
    /// The shape asked for (a few prices go by shape and quality); else empty.
    pub aspect: &'a str,
    /// The asked length; `None` is auto (the provider picks) and every picture.
    pub duration_s: Option<u32>,
    /// The length of all input video (reference videos and an edit's source), in milliseconds.
    pub input_video_ms: u64,
    /// The input pictures of a picture model.
    pub input_images: u32,
}

/// The hold for a request on one provider, from its list price. A picture: its size and its input pictures
/// (`estimate_image_usd`). A video: its billed seconds (`estimate_usd`), with the provider's own length for "auto" and
/// its own way of counting input video (`Provider::billed_input_seconds`: some bill a short reference clip as more
/// than its length).
pub fn list_hold(p: &Price, a: &Asked, provider: &dyn Provider, margin: f64) -> Result<f64, String> {
    // The price row may name its tiers otherwise than by the size alone (a provider's own list: a size with sound,
    // a quality, one price for everything): the request's tier is looked up there and priced as that size's rate.
    let listed = |rates: &HashMap<String, f64>| -> Option<f64> {
        let map: serde_json::Map<String, Value> = rates.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        takes_providers::catalogue::rate_for(&map, a.size, a.sound, a.quality, a.aspect)
    };
    let mut flat = Price::default();
    if let Some(rate) = listed(&p.per_second) {
        flat.per_second.insert(a.size.to_string(), rate);
    }
    if let Some(rate) = p.video_input.get(a.size) {
        flat.video_input.insert(a.size.to_string(), *rate);
    }
    let p = &flat;
    if a.picture {
        return estimate_image_usd(p, a.size, a.input_images, margin);
    }
    let auto_seconds = provider.auto_seconds(a.model);
    let input_s = u32::try_from(a.input_video_ms.div_ceil(1000)).unwrap_or(u32::MAX);
    let output_s = if a.mode == "edit" && input_s > 0 { input_s } else { a.duration_s.unwrap_or(auto_seconds) };
    let billed_input_s = provider.billed_input_seconds(a.model, output_s, input_s);
    let facts = JobFacts { mode: a.mode, resolution: a.size, duration_s: a.duration_s, input_video_ms: u64::from(billed_input_s) * 1000 };
    estimate_usd(p, &facts, auto_seconds, margin)
}

fn rates(v: &Value) -> HashMap<String, f64> {
    v.as_object().map(|o| o.iter().filter_map(|(k, v)| v.as_f64().map(|x| (k.clone(), x))).collect()).unwrap_or_default()
}

/// The price of `model` on `provider` (`Route.provider_name`, ruling C1); `None` when it has none.
pub async fn price(db: impl PgExecutor<'_>, provider: &str, model: &str) -> Result<Option<Price>, sqlx::Error> {
    let row: Option<(Value, Value)> = sqlx::query_as("SELECT usd_per_second, video_input FROM price_table WHERE provider = $1 AND model = $2")
        .bind(provider)
        .bind(model)
        .fetch_optional(db)
        .await?;
    Ok(row.map(|(per_second, video_input)| Price { per_second: rates(&per_second), video_input: rates(&video_input) }))
}

/// Who and what a hold is for; every row that closes it carries the same.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoldFor<'a> {
    pub generation: Uuid,
    pub user: Uuid,
    pub project: Uuid,
    pub account: Uuid,
    pub provider: &'a str,
    pub model: &'a str,
    pub actor: &'a str,
}

/// Takes the ledger lock until the transaction ends. Only a submit and a reroute call it (ruling C2), after the
/// per-editor submit lock and before touching any generations row.
pub async fn lock(tx: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1, 0)").bind(LEDGER_LOCK_CLASS).execute(&mut *tx).await?;
    Ok(())
}

/// Places a hold of `amount_usd` for `h.generation` and sets its `held_usd`; returns the hold's row id. Refused
/// (`InvalidArgument`, nothing written) when the amount is not a figure of 0 or more, or when the generation is missing
/// or still has an open hold (a resend elsewhere releases the old hold first).
pub async fn hold(tx: &mut PgConnection, h: &HoldFor<'_>, amount_usd: f64) -> Result<i64, sqlx::Error> {
    if !(amount_usd.is_finite() && amount_usd >= 0.0) {
        return Err(sqlx::Error::InvalidArgument("a hold must be a figure of 0 or more".to_string()));
    }
    let marked = sqlx::query("UPDATE generations SET held_usd = $2::float8::numeric(12,6) WHERE id = $1 AND held_usd IS NULL")
        .bind(h.generation)
        .bind(amount_usd)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if marked == 0 {
        return Err(sqlx::Error::InvalidArgument(format!("generation {} is missing or already has an open hold", h.generation)));
    }
    sqlx::query_scalar(
        "INSERT INTO usage_ledger (kind, generation_id, user_id, project_id, provider_account_id, provider, model, actor, amount_usd)
         VALUES ('hold', $1, $2, $3, $4, $5, $6, $7, $8::float8::numeric) RETURNING id",
    )
    .bind(h.generation)
    .bind(h.user)
    .bind(h.project)
    .bind(h.account)
    .bind(h.provider)
    .bind(h.model)
    .bind(h.actor)
    .bind(amount_usd)
    .fetch_one(&mut *tx)
    .await
}

/// The open hold of a generation: its row id and amount. A hold is open while `generations.held_usd` is set and no
/// release names it; with several holds (a resend), the newest.
pub async fn open_hold(db: impl PgExecutor<'_>, generation: Uuid) -> Result<Option<(i64, f64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT l.id, l.amount_usd::float8 FROM usage_ledger l JOIN generations g ON g.id = l.generation_id
          WHERE l.generation_id = $1 AND l.kind = 'hold' AND g.held_usd IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM usage_ledger r WHERE r.hold_id = l.id AND r.kind = 'release')
          ORDER BY l.id DESC LIMIT 1",
    )
    .bind(generation)
    .fetch_optional(db)
    .await
}

/// Locks the generations row and finds its open hold. A `held_usd` left without an open hold row is cleared.
async fn lock_open_hold(tx: &mut PgConnection, generation: Uuid) -> Result<Option<(i64, f64)>, sqlx::Error> {
    let held: Option<Option<f64>> =
        sqlx::query_scalar("SELECT held_usd::float8 FROM generations WHERE id = $1 FOR UPDATE").bind(generation).fetch_optional(&mut *tx).await?;
    if held.flatten().is_none() {
        return Ok(None);
    }
    let open = open_hold(&mut *tx, generation).await?;
    if open.is_none() {
        tracing::warn!("generation {generation} had a held amount without an open hold; cleared");
        clear_held(tx, generation).await?;
    }
    Ok(open)
}

async fn clear_held(tx: &mut PgConnection, generation: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE generations SET held_usd = NULL WHERE id = $1").bind(generation).execute(&mut *tx).await?;
    Ok(())
}

/// Writes the `kind` row that closes `hold` (the hold's own amount when `amount_usd` is `None`), copying who and what
/// from the hold; `None` when that hold already has one. Returns the amount as stored.
async fn close(tx: &mut PgConnection, hold: i64, kind: &str, amount_usd: Option<f64>, detail: Value) -> Result<Option<f64>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO usage_ledger (kind, hold_id, generation_id, user_id, project_id, provider_account_id, provider, model, actor, amount_usd, detail)
         SELECT $2, l.id, l.generation_id, l.user_id, l.project_id, l.provider_account_id, l.provider, l.model, l.actor,
                COALESCE($3::float8::numeric, l.amount_usd), $4
           FROM usage_ledger l WHERE l.id = $1
         ON CONFLICT (hold_id, kind) WHERE kind IN ('release','settle') DO NOTHING
         RETURNING amount_usd::float8",
    )
    .bind(hold)
    .bind(kind)
    .bind(amount_usd)
    .bind(detail)
    .fetch_optional(&mut *tx)
    .await
}

/// Releases the generation's open hold (nothing was charged: it failed, was cancelled or is sent elsewhere); `why`
/// goes in the row's detail. `false` when there was no open hold (nothing written). Safe to call twice.
pub async fn release(tx: &mut PgConnection, generation: Uuid, why: &str) -> Result<bool, sqlx::Error> {
    let Some((hold, _)) = lock_open_hold(tx, generation).await? else { return Ok(false) };
    let wrote = close(tx, hold, "release", None, json!({"why": why})).await?.is_some();
    clear_held(tx, generation).await?;
    Ok(wrote)
}

/// Closes the generation's open hold at the provider's charge: a release of the hold and a settle of `cost_usd`.
/// Without a charge (`None`, or a figure that is not 0 or more) the hold's own amount is settled with
/// `{"estimated": true}`; a charge above the hold is recorded as it is and writes the audit row `settle_over_hold`.
/// Returns the settled amount; `None` when there was no open hold (nothing written). Safe to call twice.
pub async fn settle(tx: &mut PgConnection, generation: Uuid, cost_usd: Option<f64>) -> Result<Option<f64>, sqlx::Error> {
    let Some((hold, held)) = lock_open_hold(tx, generation).await? else { return Ok(None) };
    let reported = cost_usd.filter(|c| c.is_finite() && *c >= 0.0);
    if cost_usd.is_some() && reported.is_none() {
        tracing::warn!("generation {generation}: the provider's charge is not a usable figure; the hold is settled as an estimate");
    }
    let detail = if reported.is_some() { json!({}) } else { json!({"estimated": true}) };
    close(tx, hold, "release", None, json!({"why": "settled"})).await?;
    let settled = close(tx, hold, "settle", Some(reported.unwrap_or(held)), detail).await?;
    clear_held(tx, generation).await?;
    let Some(charge) = settled else { return Ok(None) };
    if charge > held + SAME_USD {
        sqlx::query("INSERT INTO audit_log (action, subject, detail) VALUES ('settle_over_hold', $1, $2)")
            .bind(generation.to_string())
            .bind(json!({"hold": held, "charge": charge}))
            .execute(&mut *tx)
            .await?;
    }
    Ok(Some(charge))
}

/// Closes the open holds of rows that are already over: a done row is settled at its recorded charge (an estimate
/// when it has none), a failed or cancelled row is released — except a failed row that has a charge (paid, then
/// unreadable: the money was spent), which is settled. One transaction per row; the ledger lock is not taken. Runs
/// once at server start; returns how many holds it closed.
pub async fn sweep(db: &PgPool) -> Result<u64, sqlx::Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM generations WHERE held_usd IS NOT NULL AND state IN (2, 3, 4)").fetch_all(db).await?;
    let mut closed = 0;
    for id in ids {
        let mut tx = db.begin().await?;
        let row: Option<(i16, Option<f64>)> =
            sqlx::query_as("SELECT state, provider_cost_usd::float8 FROM generations WHERE id = $1 AND held_usd IS NOT NULL FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        let done = match row {
            Some((2, cost)) | Some((3, cost @ Some(_))) => settle(&mut tx, id, cost).await?.is_some(),
            Some((3, None)) => release(&mut tx, id, "failed").await?,
            Some((4, _)) => release(&mut tx, id, "cancelled").await?,
            _ => false,
        };
        tx.commit().await?;
        closed += u64::from(done);
    }
    Ok(closed)
}
