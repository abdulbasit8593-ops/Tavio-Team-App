//! Spending limits: per person and for the whole team, per day and per month, in USD, by the calendar of
//! `TAKES_BUDGET_TZ`. A limit is passed when what was settled since the period began, plus every open hold, plus the
//! new request's hold, is above it. Editors never see a figure: a refusal is HTTP 402 with a sentence and no number.
//!
//! A person's limit for a period is their own enabled row, else the enabled default row (`user_id` NULL), else none.

use std::fmt;
use std::str::FromStr;

use axum::http::StatusCode;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use crate::error::ApiError;

/// Two amounts closer than this are the same amount (a sum of list prices may land a binary hair above a limit).
const SAME_USD: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Team,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Day,
    Month,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Team => "team",
            Scope::User => "user",
        }
    }
}

impl Period {
    pub fn as_str(self) -> &'static str {
        match self {
            Period::Day => "day",
            Period::Month => "month",
        }
    }
}

impl FromStr for Scope {
    type Err = String;
    fn from_str(s: &str) -> Result<Scope, String> {
        match s.trim() {
            "team" => Ok(Scope::Team),
            "user" => Ok(Scope::User),
            _ => Err("the scope must be team or user".to_string()),
        }
    }
}

impl FromStr for Period {
    type Err = String;
    fn from_str(s: &str) -> Result<Period, String> {
        match s.trim() {
            "day" => Ok(Period::Day),
            "month" => Ok(Period::Month),
            _ => Err("the period must be day or month".to_string()),
        }
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The limit a request would pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Over {
    pub scope: Scope,
    pub period: Period,
}

/// Money of a person or of the team: settled since the day and since the month began, and every open hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spend {
    pub day_usd: f64,
    pub month_usd: f64,
    pub held_usd: f64,
}

/// What `user` (`None`: the whole team) has spent today and this month by the calendar of `tz`, and holds now.
pub async fn spend_of(db: impl PgExecutor<'_>, user: Option<Uuid>, tz: &str) -> Result<Spend, sqlx::Error> {
    // the day starts within the month, so the month's rows hold the day's
    let (day_usd, month_usd, held_usd): (f64, f64, f64) = sqlx::query_as(
        "WITH starts AS (
           SELECT date_trunc('day', now() AT TIME ZONE $2) AT TIME ZONE $2 AS day,
                  date_trunc('month', now() AT TIME ZONE $2) AT TIME ZONE $2 AS month
         )
         SELECT COALESCE((SELECT sum(l.amount_usd) FROM usage_ledger l, starts s
                           WHERE l.kind = 'settle' AND l.at >= s.day AND ($1::uuid IS NULL OR l.user_id = $1)), 0)::float8,
                COALESCE((SELECT sum(l.amount_usd) FROM usage_ledger l, starts s
                           WHERE l.kind = 'settle' AND l.at >= s.month AND ($1::uuid IS NULL OR l.user_id = $1)), 0)::float8,
                COALESCE((SELECT sum(g.held_usd) FROM generations g
                           WHERE g.held_usd IS NOT NULL AND ($1::uuid IS NULL OR g.user_id = $1)), 0)::float8",
    )
    .bind(user)
    .bind(tz)
    .fetch_one(db)
    .await?;
    Ok(Spend { day_usd, month_usd, held_usd })
}

/// The (day, month) limits of `user`, or of the team for `None`; `None` where no limit is set.
pub async fn limits_of(db: impl PgExecutor<'_>, user: Option<Uuid>) -> Result<(Option<f64>, Option<f64>), sqlx::Error> {
    let rows: Vec<(String, f64)> = match user {
        None => sqlx::query_as("SELECT period, limit_usd::float8 FROM budgets WHERE scope = 'team' AND enabled").fetch_all(db).await?,
        // the person's own row first, then the default
        Some(u) => {
            sqlx::query_as(
                "SELECT period, limit_usd::float8 FROM budgets
                  WHERE scope = 'user' AND enabled AND (user_id = $1 OR user_id IS NULL)
                  ORDER BY user_id NULLS LAST",
            )
            .bind(u)
            .fetch_all(db)
            .await?
        }
    };
    let first = |period: &str| rows.iter().find(|(p, _)| p == period).map(|(_, v)| *v);
    Ok((first("day"), first("month")))
}

/// Call with the ledger lock held. The first limit that `add_usd` would pass, checked in this order: person day,
/// person month, team day, team month.
pub async fn would_pass(tx: &mut PgConnection, user: Uuid, add_usd: f64, tz: &str) -> Result<Option<Over>, sqlx::Error> {
    for (scope, who) in [(Scope::User, Some(user)), (Scope::Team, None)] {
        let (day, month) = limits_of(&mut *tx, who).await?;
        if day.is_none() && month.is_none() {
            continue;
        }
        let spend = spend_of(&mut *tx, who, tz).await?;
        for (period, limit, settled) in [(Period::Day, day, spend.day_usd), (Period::Month, month, spend.month_usd)] {
            if let Some(limit) = limit {
                if settled + spend.held_usd + add_usd > limit + SAME_USD {
                    return Ok(Some(Over { scope, period }));
                }
            }
        }
    }
    Ok(None)
}

/// 402 `over_limit` with the sentence for the limit: no figure in it.
pub fn over_limit(o: Over) -> ApiError {
    let message = match (o.scope, o.period) {
        (Scope::User, Period::Day) => "You have reached your limit for today. Ask your manager.",
        (Scope::User, Period::Month) => "You have reached your limit for this month. Ask your manager.",
        (Scope::Team, Period::Day) => "Your team has reached its limit for today. Ask your manager.",
        (Scope::Team, Period::Month) => "Your team has reached its limit for this month. Ask your manager.",
    };
    ApiError::new(StatusCode::PAYMENT_REQUIRED, "over_limit", message)
}

/// `Err` with one line when Postgres does not know `tz` as a time zone.
pub async fn check_tz(db: impl PgExecutor<'_>, tz: &str) -> Result<(), String> {
    let known = !tz.trim().is_empty() && sqlx::query("SELECT now() AT TIME ZONE $1").bind(tz).execute(db).await.is_ok();
    if known {
        Ok(())
    } else {
        Err("TAKES_BUDGET_TZ is not a time zone Postgres knows".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_go_both_ways_and_every_sentence_is_without_a_figure() {
        for s in [Scope::Team, Scope::User] {
            assert_eq!(s.as_str().parse::<Scope>(), Ok(s));
            for p in [Period::Day, Period::Month] {
                assert_eq!(p.as_str().parse::<Period>(), Ok(p));
                let e = over_limit(Over { scope: s, period: p });
                assert_eq!((e.status, e.code), (StatusCode::PAYMENT_REQUIRED, "over_limit"));
                assert!(!e.message.chars().any(|c| c.is_ascii_digit() || c == '$'), "{}", e.message);
            }
        }
        assert!("Team".parse::<Scope>().is_err() && "week".parse::<Period>().is_err());
    }
}
