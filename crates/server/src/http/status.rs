//! What the command line asks besides batches (phase 5): who is calling and what they have in the making
//! (`GET /v1/status`), the caller's projects with their short ids (`GET /v1/projects`), and spending for managers
//! (`GET /v1/admin/cost`). Figures of money appear only for managers and admins (and their agent tokens).

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{Auth, Role};
use crate::budgets;
use crate::error::ApiError;
use crate::http::oversight::members_of;
use crate::AppState;

/// `GET /v1/status` -> `{user, email, role, actor, token?, queued, running}`, plus the team's `today_usd`, `month_usd`
/// and `held_usd` for a manager.
pub async fn status(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    let (email, name): (String, String) = sqlx::query_as("SELECT email, name FROM users WHERE id = $1").bind(auth.user_id).fetch_one(&st.db).await?;
    let (queued, running): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE state = 0), count(*) FILTER (WHERE state IN (1, 5, 6, 7)) FROM generations WHERE user_id = $1",
    )
    .bind(auth.user_id)
    .fetch_one(&st.db)
    .await?;
    let mut v = json!({
        "user": name,
        "email": email,
        "role": auth.role.as_str(),
        "actor": auth.actor(),
        "queued": queued,
        "running": running,
    });
    if let Some(token) = &auth.agent {
        v["token"] = json!(token.short_id);
    }
    if auth.sees_cost() {
        let team = budgets::spend_of(&st.db, None, &st.cfg.budget_tz).await?;
        v["today_usd"] = json!(team.day_usd);
        v["month_usd"] = json!(team.month_usd);
        v["held_usd"] = json!(team.held_usd);
    }
    Ok(Json(v))
}

#[derive(Debug, Default, Deserialize)]
pub struct ProjectsQuery {
    /// `true`: each project also says when it was made, who made it, its members and the caller's videos by state.
    pub full: Option<String>,
}

/// One of the caller's projects, with who made it.
#[derive(sqlx::FromRow)]
struct ProjectRow {
    id: Uuid,
    short_id: String,
    name: String,
    archived: bool,
    /// The caller's own videos in it, without the removed ones.
    videos: i64,
    last_at: Option<i64>,
    created_at: i64,
    owner_id: Uuid,
    owner_name: String,
    /// What the caller may do in it: `edit` or `view`.
    access: String,
}

/// Whether a `full` flag of a query is set (`true` or `1`).
pub(crate) fn is_full(flag: &Option<String>) -> bool {
    matches!(flag.as_deref().map(str::trim), Some("true" | "1"))
}

/// How many of the caller's own generations (not the removed ones) each of the projects `ids` holds by state, as
/// `{queued, running, done, failed, cancelled, total}`. A project without any is not in the answer.
async fn own_counts(st: &AppState, user: Uuid, ids: &[Uuid]) -> Result<HashMap<Uuid, Value>, ApiError> {
    let rows: Vec<(Uuid, i64, i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT project_id, count(*) FILTER (WHERE state = 0), count(*) FILTER (WHERE state IN (1, 5, 6, 7)),
                count(*) FILTER (WHERE state = 2), count(*) FILTER (WHERE state = 3), count(*) FILTER (WHERE state = 4), count(*)
           FROM generations WHERE user_id = $1 AND removed_at IS NULL AND project_id = ANY($2) GROUP BY project_id",
    )
    .bind(user)
    .bind(ids)
    .fetch_all(&st.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(p, queued, running, done, failed, cancelled, total)| {
            (p, json!({"queued": queued, "running": running, "done": done, "failed": failed, "cancelled": cancelled, "total": total}))
        })
        .collect())
}

/// `GET /v1/projects`: the caller's projects, the most recently used first, each with its short id and the caller's own
/// video count -> `{total, projects: [{id, short, name, archived, videos, last_at}]}`. With `?full=true` each project
/// also carries `created_at`, `mine` (the caller made it), `access` (the caller's own: `edit` or `view`), `owner: {id,
/// name}`, `members: [{id, name, access}]` and `counts`
/// (the caller's own videos by state: `{queued, running, done, failed, cancelled, total}`).
pub async fn projects(State(st): State<AppState>, auth: Auth, Query(q): Query<ProjectsQuery>) -> Result<Json<Value>, ApiError> {
    let rows: Vec<ProjectRow> = sqlx::query_as(
        "SELECT p.id, p.short_id, p.name, m.archived,
                (SELECT count(*) FROM generations g WHERE g.project_id = p.id AND g.user_id = $1 AND g.removed_at IS NULL) AS videos,
                (SELECT (extract(epoch FROM max(g.created_at)) * 1000)::bigint FROM generations g
                  WHERE g.project_id = p.id AND g.user_id = $1 AND g.removed_at IS NULL) AS last_at,
                (extract(epoch FROM p.created_at) * 1000)::bigint AS created_at, u.id AS owner_id, u.name AS owner_name, m.access
           FROM projects p JOIN project_members m ON m.project_id = p.id AND m.user_id = $1
           JOIN users u ON u.id = p.created_by
          ORDER BY last_at DESC NULLS LAST, p.created_at DESC",
    )
    .bind(auth.user_id)
    .fetch_all(&st.db)
    .await?;
    let full = is_full(&q.full);
    let ids: Vec<Uuid> = rows.iter().map(|p| p.id).collect();
    let (mut members, mut counts) = if full { (members_of(&st, &ids).await?, own_counts(&st, auth.user_id, &ids).await?) } else { Default::default() };
    let projects: Vec<Value> = rows
        .into_iter()
        .map(|p| {
            let mut v = json!({"id": p.id.to_string(), "short": p.short_id, "name": p.name, "archived": p.archived, "videos": p.videos, "last_at": p.last_at});
            if full {
                v["created_at"] = json!(p.created_at);
                v["mine"] = json!(p.owner_id == auth.user_id);
                v["access"] = json!(p.access);
                v["owner"] = json!({"id": p.owner_id.to_string(), "name": p.owner_name});
                v["members"] = json!(members.remove(&p.id).unwrap_or_default());
                v["counts"] = counts.remove(&p.id).unwrap_or_else(|| json!({"queued": 0, "running": 0, "done": 0, "failed": 0, "cancelled": 0, "total": 0}));
            }
            v
        })
        .collect();
    Ok(Json(json!({"total": projects.len(), "projects": projects})))
}

#[derive(Debug, Default, Deserialize)]
pub struct CostQuery {
    /// user (default), project, model, provider or actor
    pub by: Option<String>,
    /// 7d (default), 24h, 4w, today, month, or a date (2026-11-01) in the budget time zone
    pub since: Option<String>,
}

fn bad(code: &'static str, message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code, message.to_string())
}

/// (kind, hours, date) for the start query.
fn since_of(text: &str) -> Result<(&'static str, i32, String), ApiError> {
    let t = text.trim().to_ascii_lowercase();
    let wrong = || bad("bad_since", "Use --since 7d, 24h, 4w, today, month or a date such as 2026-11-01.");
    if t.is_empty() || !t.is_ascii() {
        return Err(wrong());
    }
    match t.as_str() {
        "today" | "day" => return Ok(("day", 0, "1970-01-01".into())),
        "month" => return Ok(("month", 0, "1970-01-01".into())),
        _ => {}
    }
    let is_date = t.len() == 10 && t.chars().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
    if is_date {
        return Ok(("date", 0, t));
    }
    let (number, unit) = t.split_at(t.len().saturating_sub(1));
    let n: i32 = number.parse().map_err(|_| wrong())?;
    let hours = match unit {
        "h" => n,
        "d" => n.checked_mul(24).ok_or_else(wrong)?,
        "w" => n.checked_mul(24 * 7).ok_or_else(wrong)?,
        _ => return Err(wrong()),
    };
    if hours <= 0 {
        return Err(wrong());
    }
    Ok(("hours", hours, "1970-01-01".into()))
}

/// `GET /v1/admin/cost?by=user|project|model|provider|actor&since=7d` (managers): what was settled since then, grouped
/// -> `{by, since_at, rows: [{key, name, videos, spent_usd}], total_usd, videos, held_usd}`.
pub async fn cost(State(st): State<AppState>, auth: Auth, Query(q): Query<CostQuery>) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let by = q.by.as_deref().map(|b| b.trim().to_ascii_lowercase()).unwrap_or_else(|| "user".into());
    let (key, label) = match by.as_str() {
        "user" => ("COALESCE(u.email, '?')", "COALESCE(u.name, '')"),
        "project" => ("COALESCE(p.short_id, '?')", "COALESCE(p.name, '')"),
        "model" => ("COALESCE(l.model, '?')", "''"),
        "provider" => ("COALESCE(l.provider, '?')", "''"),
        "actor" => ("l.actor", "''"),
        _ => return Err(bad("bad_by", "Use --by user, project, model, provider or actor.")),
    };
    let (kind, hours, date) = since_of(q.since.as_deref().unwrap_or("7d"))?;
    let since_ms: i64 = sqlx::query_scalar(
        "SELECT (extract(epoch FROM CASE $1
                   WHEN 'hours' THEN now() - make_interval(hours => $2)
                   WHEN 'date' THEN ($3::date)::timestamp AT TIME ZONE $4
                   WHEN 'day' THEN date_trunc('day', now() AT TIME ZONE $4) AT TIME ZONE $4
                   ELSE date_trunc('month', now() AT TIME ZONE $4) AT TIME ZONE $4 END) * 1000)::bigint",
    )
    .bind(kind)
    .bind(hours)
    .bind(&date)
    .bind(&st.cfg.budget_tz)
    .fetch_one(&st.db)
    .await
    .map_err(|_| bad("bad_since", "That date cannot be read. Use a date such as 2026-11-01."))?;
    let rows: Vec<(String, String, i64, f64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {key}, {label}, count(DISTINCT l.generation_id)::bigint, COALESCE(sum(l.amount_usd), 0)::float8
           FROM usage_ledger l LEFT JOIN users u ON u.id = l.user_id LEFT JOIN projects p ON p.id = l.project_id
          WHERE l.kind = 'settle' AND l.at >= to_timestamp($1::float8 / 1000.0)
          GROUP BY 1, 2
          ORDER BY 4 DESC, 1"
    )))
    .bind(since_ms as f64)
    .fetch_all(&st.db)
    .await?;
    let total: f64 = rows.iter().map(|r| r.3).sum();
    let videos: i64 = rows.iter().map(|r| r.2).sum();
    let held: f64 = sqlx::query_scalar("SELECT COALESCE(sum(held_usd), 0)::float8 FROM generations WHERE held_usd IS NOT NULL").fetch_one(&st.db).await?;
    let rows: Vec<Value> = rows.into_iter().map(|(k, name, n, spent)| json!({"key": k, "name": name, "videos": n, "spent_usd": spent})).collect();
    Ok(Json(json!({"by": by, "since_at": since_ms, "rows": rows, "total_usd": total, "videos": videos, "held_usd": held})))
}
