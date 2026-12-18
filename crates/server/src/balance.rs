//! The balance check (every `Config.balance_every`, one hour): each enabled provider account is asked for its balance,
//! which is kept as a `provider_balance_snapshots` row with the account's open holds at that moment. How far the
//! balance fell since the previous snapshot is compared with what the ledger settled on the account in the same
//! window (for Revana, which reserves money when a job is created, plus the change in open holds). A difference above
//! the account's `drift_tolerance_usd` (default 1.00 USD) writes the audit row `provider_drift` and is kept on the
//! account (`drift_usd`, `drift_at`) for the manager's overview; a later check that matches clears it. A balance that
//! rose (a top-up) is not compared. Nothing of this reaches an editor.

use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::watch;
use uuid::Uuid;

use crate::AppState;

/// The tolerance when an account names none.
pub const DEFAULT_TOLERANCE_USD: f64 = 1.0;

/// Keeps `balance_usd` as a snapshot of the account, with its open holds now.
pub async fn snapshot(db: &PgPool, account: Uuid, balance_usd: f64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO provider_balance_snapshots (provider_account_id, balance_usd, open_holds_usd)
         VALUES ($1, $2::float8::numeric,
                 (SELECT COALESCE(sum(held_usd), 0) FROM generations WHERE provider_account_id = $1 AND held_usd IS NOT NULL))",
    )
    .bind(account)
    .bind(balance_usd)
    .execute(db)
    .await?;
    Ok(())
}

/// Checks every enabled account once per `balance_every` (the first check one interval after the start) until `stop`.
pub async fn run(state: AppState, mut stop: watch::Receiver<bool>) {
    let every = state.cfg.balance_every;
    loop {
        tokio::select! {
            _ = tokio::time::sleep(every) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        if *stop.borrow() {
            return;
        }
        if let Err(e) = check_all(&state).await {
            tracing::warn!("the balance check could not run: {e}");
        }
    }
}

/// One round over the enabled accounts.
pub async fn check_all(state: &AppState) -> Result<(), sqlx::Error> {
    let accounts: Vec<(Uuid, String, String, Value)> =
        sqlx::query_as("SELECT id, label, provider, options FROM provider_accounts WHERE enabled AND provider <> 'flow' ORDER BY label").fetch_all(&state.db).await?;
    for (id, label, provider, options) in accounts {
        if let Err(e) = check_account(state, id, &label, &provider, &options).await {
            tracing::warn!("provider account {label}: the balance check failed: {e}");
        }
    }
    Ok(())
}

/// The previous snapshot of an account: its balance, its open holds then, and when.
type Previous = (f64, Option<f64>, chrono::DateTime<chrono::Utc>);

/// Asks one account for its balance, keeps the snapshot and compares the fall with the ledger.
async fn check_account(state: &AppState, id: Uuid, label: &str, provider: &str, options: &Value) -> Result<(), String> {
    let db = &state.db;
    let route = state.providers.by_account(db, id).await.map_err(|e| e.message)?;
    // the adapter's error words never hold the key
    let balance = route.provider.balance().await.map_err(|e| e.to_string())?;
    if !balance.is_finite() {
        return Err("the provider's balance is not a number".to_string());
    }
    let prev: Option<Previous> = sqlx::query_as(
        "SELECT balance_usd::float8, open_holds_usd::float8, at FROM provider_balance_snapshots WHERE provider_account_id = $1 ORDER BY at DESC, id DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(|e| e.to_string())?;
    snapshot(db, id, balance).await.map_err(|e| e.to_string())?;
    let Some((prev_balance, prev_holds, prev_at)) = prev else { return Ok(()) };
    let (settled, holds_now): (f64, f64) = sqlx::query_as(
        "SELECT COALESCE((SELECT sum(amount_usd) FROM usage_ledger WHERE kind = 'settle' AND provider_account_id = $1 AND at > $2), 0)::float8,
                COALESCE((SELECT sum(held_usd) FROM generations WHERE provider_account_id = $1 AND held_usd IS NOT NULL), 0)::float8",
    )
    .bind(id)
    .bind(prev_at)
    .fetch_one(db)
    .await
    .map_err(|e| e.to_string())?;
    let tolerance = options.get("drift_tolerance_usd").and_then(Value::as_f64).filter(|t| t.is_finite() && *t >= 0.0).unwrap_or(DEFAULT_TOLERANCE_USD);
    let fell = prev_balance - balance;
    if fell < -tolerance {
        tracing::info!("provider account {label}: the balance rose since the last check (a top-up); not compared");
        return Ok(());
    }
    // Revana reserves a job's money when it is created: its available balance follows the open holds too
    let holds_change = if provider == "revana" { holds_now - prev_holds.unwrap_or(holds_now) } else { 0.0 };
    let expected = settled + holds_change;
    let diff = fell - expected;
    let round = |v: f64| (v * 1e4).round() / 1e4;
    if diff.abs() > tolerance {
        sqlx::query("UPDATE provider_accounts SET drift_usd = $2::float8::numeric, drift_at = now() WHERE id = $1")
            .bind(id)
            .bind(diff)
            .execute(db)
            .await
            .map_err(|e| e.to_string())?;
        crate::auth::audit(
            db,
            None,
            "provider_drift",
            label,
            json!({"account": id.to_string(), "balance_before": round(prev_balance), "balance_now": round(balance), "fell": round(fell),
                   "settled": round(settled), "holds_change": round(holds_change), "difference": round(diff), "tolerance": tolerance}),
        )
        .await;
        tracing::warn!("provider account {label}: the balance fell {fell:.4} USD but the ledger expected {expected:.4} USD");
    } else {
        sqlx::query("UPDATE provider_accounts SET drift_usd = NULL, drift_at = NULL WHERE id = $1 AND drift_usd IS NOT NULL")
            .bind(id)
            .execute(db)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
