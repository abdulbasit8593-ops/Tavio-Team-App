//! `GET /v1/admin/overview` (manager or admin only): what each person has in the queue and has spent, the team's
//! spend, and the provider accounts' health. The only route that carries a figure; editors get 403.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{Auth, Role};
use crate::budgets::{limits_of, spend_of};
use crate::error::ApiError;
use crate::AppState;

/// A figure rounded to four decimals.
fn usd(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn limit(v: Option<f64>) -> Value {
    v.map_or(Value::Null, |l| json!(usd(l)))
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    label: String,
    provider: String,
    enabled: bool,
    key_last4: String,
    in_flight: i64,
    last_fault: Option<String>,
    last_fault_at: Option<String>,
    drift_usd: Option<f64>,
    drift_at: Option<String>,
}

pub async fn overview(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let tz = st.cfg.budget_tz.as_str();
    let rows: Vec<(Uuid, String, bool, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT u.id, u.email, u.disabled,
                count(g.id) FILTER (WHERE g.state = 0),
                count(g.id) FILTER (WHERE g.state IN (1, 5, 6, 7)),
                count(g.id) FILTER (WHERE g.state = 2),
                count(g.id) FILTER (WHERE g.state IN (3, 4))
           FROM users u LEFT JOIN generations g ON g.user_id = u.id
          GROUP BY u.id, u.email, u.disabled
          ORDER BY u.email",
    )
    .fetch_all(&st.db)
    .await?;
    let mut users = Vec::with_capacity(rows.len());
    for (id, email, disabled, queued, active, done, failed) in rows {
        let spend = spend_of(&st.db, Some(id), tz).await?;
        let (day, month) = limits_of(&st.db, Some(id)).await?;
        users.push(json!({
            "email": email, "queued": queued, "active": active, "done": done, "failed": failed, "disabled": disabled,
            "spent_day_usd": usd(spend.day_usd), "spent_month_usd": usd(spend.month_usd), "held_usd": usd(spend.held_usd),
            "limit_day_usd": limit(day), "limit_month_usd": limit(month),
        }));
    }
    let team_spend = spend_of(&st.db, None, tz).await?;
    let (team_day, team_month) = limits_of(&st.db, None).await?;
    let team = json!({
        "spent_day_usd": usd(team_spend.day_usd), "spent_month_usd": usd(team_spend.month_usd), "held_usd": usd(team_spend.held_usd),
        "limit_day_usd": limit(team_day), "limit_month_usd": limit(team_month),
    });
    // key_last4 is all of a key anyone sees; in flight: rows being sent or made at the provider (states 1 and 5)
    let accounts: Vec<AccountRow> = sqlx::query_as(
        "SELECT a.label, a.provider, a.enabled, a.key_last4,
                (SELECT count(*) FROM generations g WHERE g.provider_account_id = a.id AND g.state IN (1, 5)) AS in_flight,
                a.last_fault,
                to_char(a.last_fault_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_fault_at,
                a.drift_usd::float8 AS drift_usd,
                to_char(a.drift_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS drift_at
           FROM provider_accounts a WHERE a.provider <> 'flow' AND a.removed_at IS NULL ORDER BY a.label",
    )
    .fetch_all(&st.db)
    .await?;
    let accounts: Vec<Value> = accounts
        .into_iter()
        .map(|a| {
            // the balance check's last mismatch: the balance fell this much more (or, negative, less) than the ledger says
            let warning = a.drift_usd.map(|d| format!("The provider balance does not match the ledger by {d:.2} USD."));
            json!({"label": a.label, "provider": a.provider, "enabled": a.enabled, "key_last4": a.key_last4, "in_flight": a.in_flight,
                   "last_fault": a.last_fault, "last_fault_at": a.last_fault_at,
                   "drift_usd": a.drift_usd.map(usd), "drift_at": a.drift_at, "warning": warning})
        })
        .collect();
    Ok(Json(json!({"users": users, "team": team, "accounts": accounts})))
}
