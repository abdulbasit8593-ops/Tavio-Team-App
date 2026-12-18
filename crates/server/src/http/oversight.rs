//! What managers see of everyone's work (managers and admins only): every project of the team with who made it and
//! what is in it (`GET /v1/manage/projects`), and everyone's generations, newest first, with who asked, through which
//! provider account, the prompt, the settings, the references, the state and the cost (`GET /v1/manage/history`).
//! Failed and removed rows are part of the history: nothing is ever erased. Editors get 403, and nothing of these
//! answers ever reaches an editor's app.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{audit_by, Auth, Role};
use crate::error::ApiError;
use crate::http::batches::{resolve_project, state_name, states_of};
use crate::queue;
use crate::AppState;

/// A page of the history.
const HISTORY_DEFAULT: i64 = 100;
const HISTORY_MAX: i64 = 200;

fn bad_request(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

/// A filter's text, trimmed; `None` when it is missing or empty.
fn filled(text: &Option<String>) -> Option<&str> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// The words as an ILIKE pattern that finds them anywhere, with `%`, `_` and `\` standing for themselves.
pub(crate) fn like(words: &str) -> String {
    let mut pattern = String::with_capacity(words.len() + 2);
    pattern.push('%');
    for c in words.chars() {
        if matches!(c, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// An amount of money in USD, rounded to four decimals.
fn usd(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

#[derive(Debug, Default, Deserialize)]
pub struct ProjectsQuery {
    /// The person who made the project: their id or email.
    pub owner: Option<String>,
    /// Words in the project's name.
    pub q: Option<String>,
}

#[derive(sqlx::FromRow)]
struct ProjectRow {
    id: Uuid,
    short_id: String,
    name: String,
    owner_id: Uuid,
    owner_name: String,
    created_at: i64,
}

/// (queued, running, done, failed, cancelled, removed, all, last activity in ms) of one project, over everyone's rows.
type Counts = (i64, i64, i64, i64, i64, i64, i64, Option<i64>);

/// The members of each of the projects `ids`, in the order they joined: `{id, name, access}` (`access`: `edit` or
/// `view`; the project's maker is the first one and always `edit`).
pub(crate) async fn members_of(st: &AppState, ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<Value>>, ApiError> {
    let rows: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
        "SELECT m.project_id, u.id, u.name, m.access FROM project_members m JOIN users u ON u.id = m.user_id
          WHERE m.project_id = ANY($1) ORDER BY m.added_at, u.name",
    )
    .bind(ids)
    .fetch_all(&st.db)
    .await?;
    let mut out: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for (project, id, name, access) in rows {
        out.entry(project).or_default().push(json!({"id": id.to_string(), "name": name, "access": access}));
    }
    Ok(out)
}

/// How many generations each of the projects `ids` holds by state, and its last activity (the newest generation made
/// or finished). A project without any is not in the answer.
async fn counts_of(st: &AppState, ids: &[Uuid]) -> Result<HashMap<Uuid, Counts>, ApiError> {
    let rows: Vec<(Uuid, i64, i64, i64, i64, i64, i64, i64, Option<i64>)> = sqlx::query_as(
        "SELECT project_id, count(*) FILTER (WHERE state = 0), count(*) FILTER (WHERE state IN (1, 5, 6, 7)),
                count(*) FILTER (WHERE state = 2), count(*) FILTER (WHERE state = 3), count(*) FILTER (WHERE state = 4),
                count(*) FILTER (WHERE removed_at IS NOT NULL), count(*),
                (extract(epoch FROM max(GREATEST(created_at, COALESCE(finished_at, created_at)))) * 1000)::bigint
           FROM generations WHERE project_id = ANY($1) GROUP BY project_id",
    )
    .bind(ids)
    .fetch_all(&st.db)
    .await?;
    Ok(rows.into_iter().map(|(p, a, b, c, d, e, f, g, h)| (p, (a, b, c, d, e, f, g, h))).collect())
}

/// The posters (hashes as hex) of the four newest finished videos of each of the projects `ids`, the newest first.
async fn covers_of(st: &AppState, ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<String>>, ApiError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT p.id, c.hex FROM unnest($1::uuid[]) AS p(id) CROSS JOIN LATERAL (
            SELECT encode(o.hash, 'hex') AS hex, g.created_at AS at, g.id AS gid
              FROM generations g JOIN outputs o ON o.generation_id = g.id AND o.kind = 'poster' AND o.ord = 0
             WHERE g.project_id = p.id AND g.state = 2 ORDER BY g.created_at DESC, g.id DESC LIMIT 4) c
          ORDER BY p.id, c.at DESC, c.gid DESC",
    )
    .bind(ids)
    .fetch_all(&st.db)
    .await?;
    let mut out: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (project, hex) in rows {
        out.entry(project).or_default().push(hex);
    }
    Ok(out)
}

/// `GET /v1/manage/projects?owner=&q=` -> `{total, projects: [{id, short, name, owner: {id, name}, members: [{id, name}],
/// created_at, counts: {queued, running, done, failed, cancelled, removed, total}, last_at, covers}]}`: every project of
/// the team, the newest first. The counts and the last activity are over everyone's generations in the project,
/// removed ones included; `covers` are the posters of its four newest finished videos.
pub async fn projects(State(st): State<AppState>, auth: Auth, Query(q): Query<ProjectsQuery>) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let rows: Vec<ProjectRow> = sqlx::query_as(
        "SELECT p.id, p.short_id, p.name, u.id AS owner_id, u.name AS owner_name, (extract(epoch FROM p.created_at) * 1000)::bigint AS created_at
           FROM projects p JOIN users u ON u.id = p.created_by
          WHERE ($1::text IS NULL OR u.id::text = lower($1) OR lower(u.email) = lower($1))
            AND ($2::text IS NULL OR p.name ILIKE $2 ESCAPE '\\')
          ORDER BY p.created_at DESC, p.id",
    )
    .bind(filled(&q.owner))
    .bind(filled(&q.q).map(like))
    .fetch_all(&st.db)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|p| p.id).collect();
    let mut members = members_of(&st, &ids).await?;
    let counts = counts_of(&st, &ids).await?;
    let mut covers = covers_of(&st, &ids).await?;
    // the project's folder in the team's Google Drive (`[{by, by_name, link, anyone}]`, one entry at most)
    let mut drive = crate::drive::company::folders_of(&st.db, &ids).await?;
    let projects: Vec<Value> = rows
        .into_iter()
        .map(|p| {
            let (queued, running, done, failed, cancelled, removed, total, last_at) = counts.get(&p.id).copied().unwrap_or_default();
            json!({
                "id": p.id.to_string(), "short": p.short_id, "name": p.name,
                "owner": {"id": p.owner_id.to_string(), "name": p.owner_name},
                "members": members.remove(&p.id).unwrap_or_default(),
                "created_at": p.created_at,
                "counts": {"queued": queued, "running": running, "done": done, "failed": failed, "cancelled": cancelled, "removed": removed, "total": total},
                "last_at": last_at,
                "covers": covers.remove(&p.id).unwrap_or_default(),
                "drive": drive.remove(&p.id).unwrap_or_default(),
            })
        })
        .collect();
    Ok(Json(json!({"total": projects.len(), "projects": projects})))
}

#[derive(Debug, Default, Deserialize)]
pub struct HistoryQuery {
    /// A project's id or short id.
    pub project: Option<String>,
    /// A person's id or email.
    pub user: Option<String>,
    pub model: Option<String>,
    /// queued, running, active, done, failed or cancelled; a comma list is fine.
    pub state: Option<String>,
    /// `true`: only removed rows; `false`: none of them; left out: both.
    pub removed: Option<String>,
    /// Words in the prompt.
    pub q: Option<String>,
    /// `true`: only takes whose laptop went silent (`stuck` in a row); `false`: none of them; left out: both.
    pub stuck: Option<String>,
    /// The `next` of the page before.
    pub before: Option<String>,
    pub limit: Option<String>,
}

#[derive(sqlx::FromRow)]
struct HistoryRow {
    id: Uuid,
    short_id: String,
    user_id: Uuid,
    user_name: String,
    actor: String,
    project_id: Uuid,
    project_short: String,
    project_name: String,
    model: String,
    mode: String,
    provider: Option<String>,
    account: Option<String>,
    prompt: String,
    params: Value,
    state: i16,
    progress: i16,
    error_code: Option<String>,
    error_reason: Option<String>,
    error_detail: Option<String>,
    cost_usd: Option<f64>,
    created_at: i64,
    finished_at: Option<i64>,
    removed_at: Option<i64>,
    width: i32,
    height: i32,
    duration_ms: i32,
    poster: Option<String>,
    preview: Option<String>,
    proxy: Option<String>,
    device: Option<String>,
    waiting: bool,
    stuck: bool,
    silent_since: Option<i64>,
    file_place: Option<String>,
    file_device: Option<String>,
    file_ext: Option<String>,
    file_path: Option<String>,
    file_bytes: Option<i64>,
    file_drive: Option<String>,
    file_drive_open: bool,
}

/// The columns of one row of the history, with the two that say whether its laptop went silent (`$7` is
/// `Config::laptop_silent` in seconds): `stuck`, and `silent_since` (since when no laptop holds a take that is still
/// in the making; null for a take a laptop holds, and for one that is over).
fn history_columns() -> String {
    format!(
        "{HISTORY_COLUMNS}, {} AS stuck,
       CASE WHEN g.state IN (0, 1, 5, 6, 7) AND g.device IS NOT NULL AND (g.lease_until IS NULL OR g.lease_until < clock_timestamp())
            THEN (extract(epoch FROM {}) * 1000)::bigint END AS silent_since",
        queue::silent_sql(7),
        queue::SILENT_SINCE
    )
}

/// One row of the history. `cost_usd` is what the ledger settled for it (null while nothing is settled);
/// `error_detail` the provider's own words of a failure.
const HISTORY_COLUMNS: &str = "g.id, g.short_id, g.user_id, u.name AS user_name, g.actor, g.project_id, p.short_id AS project_short,
       p.name AS project_name, g.model, g.mode, g.provider, a.label AS account, g.prompt, g.params, g.state, g.progress,
       g.error_code, g.error_reason, CASE WHEN g.state = 3 THEN g.provider_detail END AS error_detail,
       (SELECT sum(l.amount_usd)::float8 FROM usage_ledger l WHERE l.generation_id = g.id AND l.kind = 'settle') AS cost_usd,
       (extract(epoch FROM g.created_at) * 1000)::bigint AS created_at,
       (extract(epoch FROM g.finished_at) * 1000)::bigint AS finished_at,
       (extract(epoch FROM g.removed_at) * 1000)::bigint AS removed_at,
       g.width, g.height, g.duration_ms,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'poster' AND o.ord = 0) AS poster,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind IN ('preview', 'picture') AND o.ord = 0) AS preview,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'proxy' AND o.ord = 0) AS proxy,
       g.device, (g.waiting_since IS NOT NULL AND g.state IN (0, 1, 5, 6, 7)) AS waiting,
       fo.place AS file_place, fo.device AS file_device, fo.ext AS file_ext, fo.path AS file_path, fo.bytes AS file_bytes,
       fo.own_drive_link AS file_drive,
       (fo.drive_account IS NULL OR COALESCE((SELECT d.anyone FROM drive_projects d WHERE d.account_id = fo.drive_account AND d.project_id = g.project_id), false)) AS file_drive_open";

/// The filters of the history, over `generations g` and its person `u`: the project, the person (id or email), the
/// model, the states, removed or not, words in the prompt, and (`$8`, with `$7` the seconds of `Config::laptop_silent`)
/// whether its laptop went silent.
fn history_filter() -> String {
    format!(
        "($1::uuid IS NULL OR g.project_id = $1)
            AND ($2::text IS NULL OR g.user_id::text = lower($2) OR lower(u.email) = lower($2))
            AND ($3::text IS NULL OR g.model = $3)
            AND ($4::int2[] IS NULL OR g.state = ANY($4))
            AND ($5::bool IS NULL OR (g.removed_at IS NOT NULL) = $5)
            AND ($6::text IS NULL OR g.prompt ILIKE $6 ESCAPE '\\')
            AND ($8::bool IS NULL OR {} = $8)",
        queue::silent_sql(7)
    )
}

/// `true` / `false` (also 1, 0, yes, no, only) of the `removed` and the `stuck` filter.
fn flag_of(name: &str, text: &str) -> Result<bool, ApiError> {
    match text.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "only" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(bad_request(&format!("`{name}` must be true or false."))),
    }
}

/// The references of the rows `ids`, per row in their own order: `{role, name, ref_id, hash, kind}`. `ref_id` (or
/// `hash`) names the reference's compressed picture (`GET /v1/refs/{id}/preview`).
async fn refs_of(st: &AppState, ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<Value>>, ApiError> {
    let rows: Vec<(Uuid, String, String, Uuid, String, String)> = sqlx::query_as(
        "SELECT r.generation_id, r.role, r.name, r.ref_id, encode(f.hash, 'hex'), f.kind
           FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id
          WHERE r.generation_id = ANY($1) ORDER BY r.generation_id, r.role, r.ord",
    )
    .bind(ids)
    .fetch_all(&st.db)
    .await?;
    let mut out: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for (generation, role, name, ref_id, hash, kind) in rows {
        out.entry(generation).or_default().push(json!({"role": role, "name": name, "ref_id": ref_id.to_string(), "hash": hash, "kind": kind}));
    }
    Ok(out)
}

/// `GET /v1/manage/history?project=&user=&model=&state=&removed=&q=&stuck=&before=&limit=` -> `{total, rows, next}`:
/// everyone's generations, the newest first, a page of 100 (`limit` up to 200). `total` is how many match the filters
/// on every page together; `next` goes back as `before` for the page after (null on the last page). Failed and
/// removed rows are in it unless a filter leaves them out. Each row: `id`, `short`,
/// `user: {id, name}`, `actor` (human or agent), `project: {id, short, name}`, `model`, `mode`, `provider`, `account`
/// (the key's label), `prompt`, `params`, `refs`, `state`, `progress`, `error_code`, `error_reason`, `error_detail`,
/// `cost_usd`, `created_at`, `finished_at`, `removed_at`, `width`, `height`, `duration_ms`, `poster`, `preview`, `proxy`,
/// `device` (the laptop the request came from, and that makes it), `waiting` (it waits for that laptop), `silent_since`
/// (since when no laptop holds a take that is still in the making; null otherwise), `stuck` (that has lasted
/// `TAKES_LAPTOP_SILENT_S`, 12 hours: a manager may give up on it, `give_up`) and `file` (where the full file of a
/// finished take is: `{where: laptop | server, device, ext, bytes}`; null when there is none).
pub async fn history(State(st): State<AppState>, auth: Auth, Query(q): Query<HistoryQuery>) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let project = match filled(&q.project) {
        Some(p) => Some(resolve_project(&st.db, p).await?),
        None => None,
    };
    let states = filled(&q.state).map(states_of).transpose()?;
    let removed = filled(&q.removed).map(|t| flag_of("removed", t)).transpose()?;
    let stuck = filled(&q.stuck).map(|t| flag_of("stuck", t)).transpose()?;
    let silent = st.cfg.laptop_silent.as_secs_f64();
    let before: Option<Uuid> = match filled(&q.before) {
        Some(b) => Some(b.parse().map_err(|_| bad_request("`before` must be the `next` of the page before."))?),
        None => None,
    };
    let limit = match filled(&q.limit) {
        None => HISTORY_DEFAULT,
        Some(v) => v.parse::<i64>().map_err(|_| bad_request("`limit` must be a whole number."))?,
    }
    .clamp(1, HISTORY_MAX);
    let words = filled(&q.q).map(like);
    let (filter, columns) = (history_filter(), history_columns());
    // the count has no `$7` outside the filter: the seconds are bound for the filter alone
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM generations g JOIN users u ON u.id = g.user_id WHERE {filter}"
    )))
    .bind(project)
    .bind(filled(&q.user))
    .bind(filled(&q.model))
    .bind(&states)
    .bind(removed)
    .bind(&words)
    .bind(silent)
    .bind(stuck)
    .fetch_one(&st.db)
    .await?;
    let rows: Vec<HistoryRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {columns}
           FROM generations g JOIN users u ON u.id = g.user_id JOIN projects p ON p.id = g.project_id
           LEFT JOIN provider_accounts a ON a.id = g.provider_account_id
           LEFT JOIN outputs fo ON fo.generation_id = g.id AND fo.kind = 'original' AND fo.ord = 0 AND g.state = 2
          WHERE {filter}
            AND ($9::uuid IS NULL OR (g.created_at, g.id) < (SELECT c.created_at, c.id FROM generations c WHERE c.id = $9))
          ORDER BY g.created_at DESC, g.id DESC
          LIMIT $10"
    )))
    .bind(project)
    .bind(filled(&q.user))
    .bind(filled(&q.model))
    .bind(&states)
    .bind(removed)
    .bind(&words)
    .bind(silent)
    .bind(stuck)
    .bind(before)
    .bind(limit + 1)
    .fetch_all(&st.db)
    .await?;
    let more = rows.len() as i64 > limit;
    let rows: Vec<HistoryRow> = rows.into_iter().take(limit as usize).collect();
    let next = if more { rows.last().map(|r| r.id.to_string()) } else { None };
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let mut refs = refs_of(&st, &ids).await?;
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let refs = refs.remove(&r.id).unwrap_or_default();
            history_json(r, refs)
        })
        .collect();
    Ok(Json(json!({"total": total, "rows": rows, "next": next})))
}

/// One row of the history as managers get it, with its references.
fn history_json(r: HistoryRow, refs: Vec<Value>) -> Value {
    let file = r.file_path.as_deref().map(|path| {
        crate::http::generations::in_drive(crate::http::generations::file_at(r.file_place.clone(), r.file_device.clone(), r.file_ext.clone(), path, r.file_bytes.unwrap_or(0)), r.file_drive.clone(), r.file_drive_open)
    });
    json!({
        "device": r.device, "waiting": r.waiting, "stuck": r.stuck, "silent_since": r.silent_since, "file": file,
        "id": r.id.to_string(), "short": r.short_id,
        "user": {"id": r.user_id.to_string(), "name": r.user_name},
        "actor": r.actor,
        "project": {"id": r.project_id.to_string(), "short": r.project_short, "name": r.project_name},
        "model": r.model, "mode": r.mode, "provider": r.provider, "account": r.account,
        "prompt": r.prompt, "params": r.params, "refs": refs,
        "state": state_name(r.state), "progress": r.progress,
        "error_code": r.error_code, "error_reason": r.error_reason, "error_detail": r.error_detail,
        "cost_usd": r.cost_usd.map(usd),
        "created_at": r.created_at, "finished_at": r.finished_at, "removed_at": r.removed_at,
        "width": r.width, "height": r.height, "duration_ms": r.duration_ms,
        "poster": r.poster, "preview": r.preview, "proxy": r.proxy,
    })
}

/// `POST /v1/manage/generations/{id}/give-up` (managers and the owner; the id or the short id): gives up on a take
/// whose laptop went silent (`stuck` in the history: still in the making, and no laptop has held it for
/// `TAKES_LAPTOP_SILENT_S`, 12 hours) -> `{id, short, state: "failed", released}`. The take is marked failed
/// (`laptop_gone`: "The laptop that was making it did not come back"), the money held for it is released (`released`
/// is false when the API had already made it: that charge stays), and the laptop is told to drop it: the row is no
/// longer handed out, its lease is gone (a write of that laptop answers 409 `lease_lost`), and its maker's app reads
/// the failed take in the change feed. Audit `generation_given_up`, naming the manager. 409 `not_stuck` (nothing
/// written) when the take is over, or its laptop is still there; 404 for a take that does not exist.
pub async fn give_up(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    auth.require(Role::Manager)?;
    let text = id.trim();
    let found: Option<Uuid> = match text.parse::<Uuid>() {
        Ok(id) => sqlx::query_scalar("SELECT id FROM generations WHERE id = $1").bind(id).fetch_optional(&st.db).await?,
        Err(_) => sqlx::query_scalar("SELECT id FROM generations WHERE short_id = lower($1)").bind(text).fetch_optional(&st.db).await?,
    };
    let id = found.ok_or_else(ApiError::not_found)?;
    let Some(gone) = queue::give_up(&st.db, id, st.cfg.laptop_silent).await? else {
        return Err(ApiError::new(StatusCode::CONFLICT, "not_stuck", "This take is not waiting for a laptop that went silent any more. Read the list again."));
    };
    audit_by(
        &st.db,
        &auth,
        "generation_given_up",
        &gone.short_id,
        json!({"generation": id.to_string(), "maker": gone.user_id.to_string(), "was": state_name(gone.state), "released": gone.released}),
    )
    .await;
    Ok(Json(json!({"id": id.to_string(), "short": gone.short_id, "state": "failed", "released": gone.released})))
}
