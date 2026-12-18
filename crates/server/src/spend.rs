//! What was spent, for managers: the ledger's settle rows (the providers' real charges) today, this week (from Monday)
//! and this month by the calendar of `TAKES_BUDGET_TZ`, and in all; per person, per provider account and for the team.
//! No editor's answer carries any of it.

use std::collections::HashMap;

use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// Spent money in USD, and how many videos it paid for (generations with a settle row) today and in all.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent {
    pub today_usd: f64,
    pub week_usd: f64,
    pub month_usd: f64,
    pub total_usd: f64,
    pub videos_today: i64,
    pub videos_total: i64,
}

/// An amount of money as managers see it: rounded to cents.
pub fn cents(usd: f64) -> f64 {
    (usd * 100.0).round() / 100.0
}

impl Spent {
    /// The four figures as `spent_today_usd`, `spent_week_usd`, `spent_month_usd` and `spent_total_usd`, in cents.
    pub fn money(&self) -> Value {
        json!({
            "spent_today_usd": cents(self.today_usd),
            "spent_week_usd": cents(self.week_usd),
            "spent_month_usd": cents(self.month_usd),
            "spent_total_usd": cents(self.total_usd),
        })
    }
}

/// Which column the settle rows are counted under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Person,
    Account,
}

/// Where today, this week and this month begin in the zone `$1`: its local midnight, its local Monday's midnight (ISO
/// weeks) and its local first of the month, as moments.
const STARTS: &str = "WITH starts AS (
    SELECT date_trunc('day', now() AT TIME ZONE $1) AT TIME ZONE $1 AS day,
           date_trunc('week', now() AT TIME ZONE $1) AT TIME ZONE $1 AS week,
           date_trunc('month', now() AT TIME ZONE $1) AT TIME ZONE $1 AS month)";

/// The figures, in the column order of `Row`.
const FIGURES: &str = "COALESCE(sum(l.amount_usd) FILTER (WHERE l.at >= s.day), 0)::float8,
           COALESCE(sum(l.amount_usd) FILTER (WHERE l.at >= s.week), 0)::float8,
           COALESCE(sum(l.amount_usd) FILTER (WHERE l.at >= s.month), 0)::float8,
           COALESCE(sum(l.amount_usd), 0)::float8,
           count(DISTINCT l.generation_id) FILTER (WHERE l.at >= s.day),
           count(DISTINCT l.generation_id)";

type Row = (f64, f64, f64, f64, i64, i64);

fn spent((today_usd, week_usd, month_usd, total_usd, videos_today, videos_total): Row) -> Spent {
    Spent { today_usd, week_usd, month_usd, total_usd, videos_today, videos_total }
}

/// What each person (or each provider account) spent, by the calendar of `tz`; one that spent nothing is not in the map.
pub async fn by(db: &PgPool, tz: &str, by: By) -> Result<HashMap<Uuid, Spent>, sqlx::Error> {
    let column = match by {
        By::Person => "l.user_id",
        By::Account => "l.provider_account_id",
    };
    let rows: Vec<(Uuid, f64, f64, f64, f64, i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{STARTS}
         SELECT {column}, {FIGURES}
           FROM usage_ledger l CROSS JOIN starts s
          WHERE l.kind = 'settle' AND {column} IS NOT NULL
          GROUP BY {column}"
    )))
    .bind(tz)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(id, a, b, c, d, e, f)| (id, spent((a, b, c, d, e, f)))).collect())
}

/// What the whole team spent, by the calendar of `tz`.
pub async fn team(db: &PgPool, tz: &str) -> Result<Spent, sqlx::Error> {
    let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{STARTS}
         SELECT {FIGURES}
           FROM usage_ledger l CROSS JOIN starts s
          WHERE l.kind = 'settle'"
    )))
    .bind(tz)
    .fetch_one(db)
    .await?;
    Ok(spent(row))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_is_rounded_to_cents() {
        assert_eq!(cents(1.234_9), 1.23);
        assert_eq!(cents(1.235_1), 1.24);
        assert_eq!(cents(0.0), 0.0);
        assert_eq!(cents(40.05), 40.05);
        let s = Spent { today_usd: 1.351, week_usd: 4.2, month_usd: 12.6, total_usd: 40.049, videos_today: 3, videos_total: 88 };
        assert_eq!(s.money(), json!({"spent_today_usd": 1.35, "spent_week_usd": 4.2, "spent_month_usd": 12.6, "spent_total_usd": 40.05}));
    }
}
