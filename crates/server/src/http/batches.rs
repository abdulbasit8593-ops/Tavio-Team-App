//! Batches (phase 5): one manifest sent by the command line (`takes submit`), its counts by state, its rows in a compact
//! form, cancelling what has not started and sending failed rows again as a new batch.
//!
//! Every row goes through the same checks and the same write as `POST /v1/generations` (`generations::check` and
//! `generations::write`). A row's request key is made from the person, the project, the batch name and the row key, and
//! a batch is found again by (person, project, name): sending a manifest again never spends twice. Rows are marked with
//! the caller's actor (`agent` for an agent token). Editors never see an estimate or a spend; managers (and their agent
//! tokens) do.

use std::collections::{HashMap, HashSet};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgExecutor, PgPool};
use takes_core::manifest::{builtin_models, request_params};
use takes_core::types::original_type;
use takes_core::wire::{NewGenRef, NewGenerationBody};
use uuid::Uuid;

use crate::auth::{audit_by, Auth};
use crate::error::ApiError;
use crate::http::generations::{cancel_queued, check, existing, generation_view, generation_views, now_ms, write, BatchRowOf, Taken};
use crate::http::oversight::like;
use crate::http::projects::require_editor;
use crate::http::status::is_full;
use crate::{budgets, ledger, AppState};

/// Rows taken in one call; a longer manifest is sent in parts to the same batch name.
pub const MAX_ROWS: usize = 500;
/// The body of `POST /v1/batches` may be this large (500 rows with long prompts); every other JSON body stays at 1 MB.
pub const BODY_LIMIT: usize = 32 * 1024 * 1024;
const NAME_MAX: usize = 120;
const ROW_KEY_MAX: usize = 64;
/// A page of `GET /v1/generations`.
const LIST_DEFAULT: i64 = 50;
const LIST_MAX: i64 = 500;

fn unprocessable(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// The name of each generation state, as the command line shows it.
pub fn state_name(state: i16) -> &'static str {
    match state {
        0 => "queued",
        1 => "running",
        2 => "done",
        3 => "failed",
        4 => "cancelled",
        5 => "submitting",
        6 => "downloading",
        7 => "processing",
        _ => "unknown",
    }
}

/// `queued`, `running` (sent and not finished), `active` (both), `done`, `failed` (or `fail`), `cancelled`, or a comma list.
pub(crate) fn states_of(text: &str) -> Result<Vec<i16>, ApiError> {
    let mut out = Vec::new();
    for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let states: &[i16] = match word.to_ascii_lowercase().as_str() {
            "queued" => &[0],
            "running" => &[1, 5, 6, 7],
            "active" => &[0, 1, 5, 6, 7],
            "done" => &[2],
            "failed" | "fail" => &[3],
            "cancelled" | "canceled" => &[4],
            _ => return Err(unprocessable("bad_state", "The state must be queued, running, active, done, failed or cancelled.")),
        };
        out.extend_from_slice(states);
    }
    Ok(out)
}

/// A project named by its id or its short id (`p12`).
pub async fn resolve_project(db: impl PgExecutor<'_>, text: &str) -> Result<Uuid, ApiError> {
    let text = text.trim();
    if let Ok(id) = text.parse::<Uuid>() {
        return Ok(id);
    }
    let id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM projects WHERE short_id = lower($1)").bind(text).fetch_optional(db).await?;
    id.ok_or_else(ApiError::not_found)
}

/// One of the caller's generations by its id or short id (`g8k3`); anyone else's is the same 404 as none.
pub async fn resolve_generation(db: impl PgExecutor<'_>, user: Uuid, text: &str) -> Result<Uuid, ApiError> {
    let text = text.trim();
    let id: Option<Uuid> = match text.parse::<Uuid>() {
        Ok(id) => sqlx::query_scalar("SELECT id FROM generations WHERE id = $1 AND user_id = $2").bind(id).bind(user).fetch_optional(db).await?,
        Err(_) => {
            sqlx::query_scalar("SELECT id FROM generations WHERE short_id = lower($1) AND user_id = $2").bind(text).bind(user).fetch_optional(db).await?
        }
    };
    id.ok_or_else(ApiError::not_found)
}

#[derive(sqlx::FromRow, Clone, Debug)]
pub struct BatchRec {
    pub id: Uuid,
    pub short_id: String,
    pub name: String,
    pub project_id: Uuid,
    pub project_short: String,
    pub parent_short: Option<String>,
    pub actor: String,
    pub created_at: i64,
}

const BATCH_COLUMNS: &str = "b.id, b.short_id, b.name, b.project_id, p.short_id AS project_short,
       (SELECT q.short_id FROM batches q WHERE q.id = b.parent_id) AS parent_short, b.actor,
       (extract(epoch FROM b.created_at) * 1000)::bigint AS created_at";

/// One of the caller's batches by its id or short id (`b42`); anyone else's is the same 404 as none.
pub async fn resolve_batch(db: &PgPool, user: Uuid, text: &str) -> Result<BatchRec, ApiError> {
    let text = text.trim();
    let by_id = text.parse::<Uuid>().ok();
    let rec: Option<BatchRec> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLUMNS} FROM batches b JOIN projects p ON p.id = b.project_id
          WHERE b.user_id = $1 AND (($2::uuid IS NOT NULL AND b.id = $2) OR ($2::uuid IS NULL AND b.short_id = lower($3)))"
    )))
    .bind(user)
    .bind(by_id)
    .bind(text)
    .fetch_optional(db)
    .await?;
    rec.ok_or_else(ApiError::not_found)
}

/// The caller's batch of that name in that project, if there is one.
async fn find_batch(db: &PgPool, user: Uuid, project: Uuid, name: &str) -> Result<Option<BatchRec>, ApiError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLUMNS} FROM batches b JOIN projects p ON p.id = b.project_id
          WHERE b.user_id = $1 AND b.project_id = $2 AND b.name = $3"
    )))
    .bind(user)
    .bind(project)
    .bind(name)
    .fetch_optional(db)
    .await?)
}

/// The caller's batch of that name in that project, made when there is none yet (then audited as `batch_created`).
async fn get_or_make(st: &AppState, auth: &Auth, project: Uuid, name: &str, parent: Option<Uuid>) -> Result<BatchRec, ApiError> {
    let made: (Uuid, bool) = sqlx::query_as(
        "INSERT INTO batches (name, project_id, user_id, actor, parent_id) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (user_id, project_id, name) DO UPDATE SET name = EXCLUDED.name
         RETURNING id, (xmax = 0)",
    )
    .bind(name)
    .bind(project)
    .bind(auth.user_id)
    .bind(auth.actor())
    .bind(parent)
    .fetch_one(&st.db)
    .await?;
    let rec = find_batch(&st.db, auth.user_id, project, name).await?.ok_or_else(ApiError::internal)?;
    if made.1 {
        audit_by(&st.db, auth, "batch_created", &rec.short_id, json!({"name": name, "project": rec.project_short})).await;
    }
    Ok(rec)
}

/// A batch name: trimmed, 1 to 120 characters, no control characters.
fn clean_batch_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX || name.chars().any(char::is_control) {
        return Err(unprocessable("bad_name", "Give the batch a name of 1 to 120 characters."));
    }
    Ok(name.to_string())
}

/// The request key of a batch row: the same person, project, batch name and row key always give the same key, so a
/// manifest sent again finds its rows instead of making new ones.
pub fn row_client_key(user: Uuid, project: Uuid, batch_name: &str, row_key: &str) -> String {
    let mut h = Sha256::new();
    h.update(user.as_bytes());
    h.update(project.as_bytes());
    for part in [batch_name, row_key] {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part.as_bytes());
    }
    let digest = h.finalize();
    let hex: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("batch:{hex}")
}

/// One row of a manifest as the command line sends it.
#[derive(Clone, Debug, Deserialize)]
pub struct BatchRowBody {
    pub key: String,
    #[serde(default)]
    pub model: Option<String>,
    /// Left out: made from the references (a source video: edit; a start frame: frames; other files: refs; none: text).
    #[serde(default)]
    pub mode: Option<String>,
    pub prompt: String,
    #[serde(default)]
    pub params: Map<String, Value>,
    #[serde(default)]
    pub refs: Vec<NewGenRef>,
}

#[derive(Debug, Deserialize)]
pub struct NewBatchBody {
    /// The project's id or short id.
    pub project_id: String,
    pub name: String,
    /// The model of rows that name none (default: the first model this build knows).
    #[serde(default)]
    pub model: Option<String>,
    pub rows: Vec<BatchRowBody>,
    /// Check everything and write nothing.
    #[serde(default)]
    pub dry_run: bool,
}

fn mode_of(row: &BatchRowBody) -> String {
    if let Some(mode) = row.mode.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        return mode.to_string();
    }
    let has = |role: &str| row.refs.iter().any(|r| r.role == role);
    if has("source") {
        "edit".into()
    } else if has("start") || has("end") {
        "frames".into()
    } else if row.refs.is_empty() {
        "text".into()
    } else {
        "refs".into()
    }
}

/// What a batch call did with its rows.
#[derive(Default)]
struct Outcome {
    n: usize,
    /// Rows taken (new ones and ones taken by an earlier call with the same keys).
    ok: usize,
    /// Rows written by this call (or, for a dry run, that would be).
    new: usize,
    rejected: Vec<Value>,
    /// The holds of the new rows.
    est_usd: f64,
}

impl Outcome {
    fn reject(&mut self, key: &str, e: ApiError) {
        let mut row = Map::new();
        row.insert("key".into(), Value::from(key));
        row.insert("code".into(), Value::from(e.code));
        row.insert("message".into(), Value::from(e.message));
        for (k, v) in e.extra {
            row.entry(k).or_insert(v);
        }
        self.rejected.push(Value::Object(row));
    }

    fn answer(self, auth: &Auth, batch: Option<&BatchRec>, name: &str, project_short: &str, dry_run: bool) -> Value {
        let mut v = json!({
            "batch": batch.map(|b| b.short_id.clone()),
            "id": batch.map(|b| b.id.to_string()),
            "name": name,
            "project": project_short,
            "dry_run": dry_run,
            "n": self.n,
            "ok": self.ok,
            "new": self.new,
            "rejected": self.rejected,
        });
        if auth.sees_cost() {
            v["est_usd"] = json!(ledger::round_up_usd(self.est_usd));
        }
        v
    }
}

fn row_key_error(key: &str) -> Option<ApiError> {
    if key.is_empty() || key.chars().count() > ROW_KEY_MAX || key.chars().any(char::is_control) {
        return Some(unprocessable("bad_key", "Every row needs a key of 1 to 64 characters (no tabs or line breaks)."));
    }
    None
}

/// Takes `rows` into `batch` (none for a dry run of a batch not made yet) row by row, each through the checks and the
/// write of a single request. A refusal of one row (any 4xx) is reported with its key and never stops the others; a
/// server fault stops the call (sending the manifest again picks up where it stopped).
#[allow(clippy::too_many_arguments)]
async fn take_rows(
    st: &AppState,
    auth: &Auth,
    project: Uuid,
    name: &str,
    batch: Option<&BatchRec>,
    model: Option<&str>,
    rows: &[BatchRowBody],
    dry_run: bool,
    device: &str,
) -> Result<Outcome, ApiError> {
    let default_model = model.map(str::to_string).or_else(|| builtin_models().first().map(|m| m.id.clone())).unwrap_or_default();
    let mut out = Outcome::default();
    let mut keys = HashSet::new();
    // a dry run counts what the rows before this one would add, as the real run would see them
    let mut dry_active: Option<i64> = None;
    for row in rows {
        out.n += 1;
        let key = row.key.trim();
        if let Some(e) = row_key_error(key) {
            out.reject(key, e);
            continue;
        }
        if !keys.insert(key.to_string()) {
            out.reject(key, unprocessable("dup_key", "Another row of this manifest has the same key. Give every row its own key."));
            continue;
        }
        let client_key = row_client_key(auth.user_id, project, name, key);
        if existing(&st.db, auth.user_id, &client_key).await?.is_some() {
            out.ok += 1;
            continue;
        }
        let body = NewGenerationBody {
            client_key: client_key.clone(),
            project_id: project.to_string(),
            created_at: now_ms(),
            model: row.model.clone().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| default_model.clone()),
            mode: mode_of(row),
            prompt: row.prompt.clone(),
            params: row.params.clone(),
            refs: row.refs.clone(),
        };
        let checked = match check(st, auth.user_id, &body).await {
            Ok(c) => c,
            Err(e) if e.status.is_client_error() => {
                out.reject(key, e);
                continue;
            }
            Err(e) => return Err(e),
        };
        if dry_run {
            let active = match dry_active {
                Some(n) => n,
                None => {
                    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM generations WHERE user_id = $1 AND state IN (0, 1, 5, 6, 7)")
                        .bind(auth.user_id)
                        .fetch_one(&st.db)
                        .await?;
                    dry_active = Some(n);
                    n
                }
            };
            if active + out.new as i64 >= st.cfg.max_active_per_user {
                out.reject(key, ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too_many_active", "You have too many videos in the making. Wait for some to finish."));
                continue;
            }
            let mut tx = st.db.begin().await?;
            let over = budgets::would_pass(&mut tx, auth.user_id, out.est_usd + checked.hold_usd, &st.cfg.budget_tz).await?;
            tx.rollback().await?;
            if let Some(over) = over {
                out.reject(key, budgets::over_limit(over));
                continue;
            }
            out.ok += 1;
            out.new += 1;
            out.est_usd += checked.hold_usd;
            continue;
        }
        let Some(b) = batch else { return Err(ApiError::internal()) };
        match write(st, auth, &client_key, project, now_ms(), &checked, Some(BatchRowOf { batch: b.id, key }), device).await {
            Ok(Taken::New(_)) => {
                out.ok += 1;
                out.new += 1;
                out.est_usd += checked.hold_usd;
            }
            Ok(Taken::Existing(_)) => out.ok += 1,
            // switched off during the call: nothing more is written (not a refusal of this row)
            Err(e) if e.status == StatusCode::UNAUTHORIZED => return Err(e),
            Err(e) if e.status.is_client_error() => out.reject(key, e),
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// `POST /v1/batches`: `{project_id, name, model?, rows: [{key, model?, mode?, prompt, params, refs}], dry_run}` ->
/// `{batch, id, name, project, n, ok, new, rejected: [{key, code, message}], est_usd (managers only)}`. Like a single
/// request, a batch must name the device it comes from (`X-Takes-Device`): the app on that laptop makes its rows.
/// Without the header (the command line and an agent, until they send through the app): 422 `no_device`, a dry run too.
pub async fn create(State(st): State<AppState>, auth: Auth, headers: HeaderMap, Json(body): Json<NewBatchBody>) -> Result<(StatusCode, Json<Value>), ApiError> {
    let device = crate::http::work::device_of(&headers)?;
    let name = clean_batch_name(&body.name)?;
    if body.rows.is_empty() {
        return Err(unprocessable("no_rows", "The manifest has no rows."));
    }
    if body.rows.len() > MAX_ROWS {
        return Err(unprocessable("too_many_rows", format!("Send at most {MAX_ROWS} rows at a time (the command line splits a longer manifest).")));
    }
    let project = resolve_project(&st.db, &body.project_id).await?;
    require_editor(&st.db, project, auth.user_id).await?;
    let project_short: String = sqlx::query_scalar("SELECT short_id FROM projects WHERE id = $1").bind(project).fetch_one(&st.db).await?;
    let batch = if body.dry_run { find_batch(&st.db, auth.user_id, project, &name).await? } else { Some(get_or_make(&st, &auth, project, &name, None).await?) };
    let out = take_rows(&st, &auth, project, &name, batch.as_ref(), body.model.as_deref(), &body.rows, body.dry_run, &device).await?;
    let status = if !body.dry_run && out.new > 0 { StatusCode::CREATED } else { StatusCode::OK };
    Ok((status, Json(out.answer(&auth, batch.as_ref(), &name, &project_short, body.dry_run))))
}

/// The counts of a batch by state, the failure codes, and (for managers) what it spent and still holds.
async fn batch_view(st: &AppState, auth: &Auth, b: &BatchRec) -> Result<Value, ApiError> {
    let (n, queued, running, done, failed, cancelled): (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE state = 0), count(*) FILTER (WHERE state IN (1, 5, 6, 7)),
                count(*) FILTER (WHERE state = 2), count(*) FILTER (WHERE state = 3), count(*) FILTER (WHERE state = 4)
           FROM generations WHERE batch_id = $1",
    )
    .bind(b.id)
    .fetch_one(&st.db)
    .await?;
    let codes: Vec<(Option<String>, i64)> =
        sqlx::query_as("SELECT error_code, count(*) FROM generations WHERE batch_id = $1 AND state = 3 GROUP BY error_code ORDER BY count(*) DESC, error_code")
            .bind(b.id)
            .fetch_all(&st.db)
            .await?;
    // a list, not an object keyed by code: no key of an editor's answer names a provider (`provider_error` is a value)
    let failures: Vec<Value> = codes.into_iter().map(|(c, k)| json!({"code": c.unwrap_or_else(|| "error".into()), "n": k})).collect();
    let mut v = json!({
        "batch": b.short_id,
        "id": b.id.to_string(),
        "name": b.name,
        "project": b.project_short,
        "parent": b.parent_short,
        "actor": b.actor,
        "created_at": b.created_at,
        "n": n,
        "queued": queued,
        "running": running,
        "done": done,
        "failed": failed,
        "cancelled": cancelled,
        "failures": failures,
    });
    if auth.sees_cost() {
        let (spent, held): (f64, f64) = sqlx::query_as(
            "SELECT COALESCE((SELECT sum(l.amount_usd) FROM usage_ledger l JOIN generations g ON g.id = l.generation_id
                               WHERE g.batch_id = $1 AND l.kind = 'settle'), 0)::float8,
                    COALESCE((SELECT sum(held_usd) FROM generations WHERE batch_id = $1 AND held_usd IS NOT NULL), 0)::float8",
        )
        .bind(b.id)
        .fetch_one(&st.db)
        .await?;
        v["spent_usd"] = json!(spent);
        v["held_usd"] = json!(held);
    }
    Ok(v)
}

/// `GET /v1/batches/{id}` (id or short id): the counts by state.
pub async fn get(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let b = resolve_batch(&st.db, auth.user_id, &id).await?;
    Ok(Json(batch_view(&st, &auth, &b).await?))
}

/// `POST /v1/batches/{id}/cancel`: cancels the batch's queued rows (rows already sent to the provider run on and are
/// paid as usual) -> `{batch, cancelled, left}` (`left`: rows still in the making). Each row goes through the one
/// cancel of a single request (`generations::cancel_queued`): its own transaction, its hold released, its audit line;
/// a row a worker marks as being sent first is left to run.
pub async fn cancel(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let b = resolve_batch(&st.db, auth.user_id, &id).await?;
    let queued: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM generations WHERE batch_id = $1 AND user_id = $2 AND state = 0 ORDER BY length(short_id), short_id",
    )
    .bind(b.id)
    .bind(auth.user_id)
    .fetch_all(&st.db)
    .await?;
    let mut cancelled = 0u64;
    for g in queued {
        cancelled += u64::from(cancel_queued(&st, &auth, g).await?);
    }
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM generations WHERE batch_id = $1 AND state IN (0, 1, 5, 6, 7)").bind(b.id).fetch_one(&st.db).await?;
    if cancelled > 0 {
        audit_by(&st.db, &auth, "batch_cancelled", &b.short_id, json!({"cancelled": cancelled})).await;
    }
    Ok(Json(json!({"batch": b.short_id, "cancelled": cancelled, "left": left})))
}

#[derive(Debug, Deserialize)]
pub struct RetryBody {
    /// Send the failed rows again (the only choice so far; it must be said).
    #[serde(default)]
    pub failed: bool,
    /// Settings to change on every row (`{"duration": 6}`): the model's parameter ids.
    #[serde(default)]
    pub set: Map<String, Value>,
    #[serde(default)]
    pub dry_run: bool,
}

/// A short tag of the changed settings, the same for the same settings in any order.
fn set_tag(set: &Map<String, Value>) -> String {
    if set.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<String> = set.iter().map(|(k, v)| format!("{k}={v}")).collect();
    pairs.sort();
    let digest = Sha256::digest(pairs.join("\n").as_bytes());
    let hex: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!(" {hex}")
}

/// `POST /v1/batches/{id}/retry` `{failed: true, set: {...}}`: the failed rows again, with the settings in `set`, as a
/// new batch (`<parent> retry`) -> the same answer as `POST /v1/batches`. The same call again lands in the same batch
/// and sends nothing twice; rows that failed since are added to it. The new rows are made by the app on the device the
/// call names (`X-Takes-Device`); without it: 422 `no_device`.
pub async fn retry(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, headers: HeaderMap, Json(body): Json<RetryBody>) -> Result<(StatusCode, Json<Value>), ApiError> {
    let device = crate::http::work::device_of(&headers)?;
    if !body.failed {
        return Err(unprocessable("bad_request", "Say which rows to send again: failed."));
    }
    let parent = resolve_batch(&st.db, auth.user_id, &id).await?;
    // the settings of the first models, and the one more a model of the providers' lists can have
    let known: HashSet<String> = builtin_models().iter().flat_map(|m| m.params.iter().map(|p| p.id.clone())).chain(["quality".to_string()]).collect();
    if let Some(bad) = body.set.keys().find(|k| !known.contains(k.as_str())) {
        let mut ids: Vec<&String> = known.iter().collect();
        ids.sort();
        let list = ids.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
        return Err(unprocessable("bad_set", format!("{bad} is not a setting. Settings: {list}.")));
    }
    #[derive(sqlx::FromRow)]
    struct Failed {
        id: Uuid,
        short_id: String,
        row_key: Option<String>,
        model: String,
        mode: String,
        prompt: String,
        params: Value,
    }
    let failed: Vec<Failed> = sqlx::query_as(
        "SELECT id, short_id, row_key, model, mode, prompt, params FROM generations
          WHERE batch_id = $1 AND user_id = $2 AND state = 3 AND removed_at IS NULL ORDER BY length(short_id), short_id",
    )
    .bind(parent.id)
    .bind(auth.user_id)
    .fetch_all(&st.db)
    .await?;
    let name = format!("{} retry{}", parent.short_id, set_tag(&body.set));
    if failed.is_empty() {
        let out = Outcome::default();
        return Ok((StatusCode::OK, Json(out.answer(&auth, None, &name, &parent.project_short, body.dry_run))));
    }
    let ids: Vec<Uuid> = failed.iter().map(|f| f.id).collect();
    let ref_rows: Vec<(Uuid, String, Vec<u8>, String)> = sqlx::query_as(
        "SELECT r.generation_id, r.role, f.hash, r.name FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id
          WHERE r.generation_id = ANY($1) ORDER BY r.generation_id, r.role, r.ord",
    )
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let mut refs: HashMap<Uuid, Vec<NewGenRef>> = HashMap::new();
    for (g, role, hash, ref_name) in ref_rows {
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        refs.entry(g).or_default().push(NewGenRef { role, hash: hex, name: ref_name });
    }
    let rows: Vec<BatchRowBody> = failed
        .into_iter()
        .map(|f| {
            let stored = match f.params {
                Value::Object(m) => m,
                _ => Map::new(),
            };
            let mut params = request_params(&stored);
            for (k, v) in &body.set {
                params.insert(k.clone(), v.clone());
            }
            BatchRowBody {
                key: f.row_key.unwrap_or(f.short_id),
                model: Some(f.model),
                mode: Some(f.mode),
                prompt: f.prompt,
                params,
                refs: refs.remove(&f.id).unwrap_or_default(),
            }
        })
        .collect();
    let batch = if body.dry_run {
        find_batch(&st.db, auth.user_id, parent.project_id, &name).await?
    } else {
        Some(get_or_make(&st, &auth, parent.project_id, &name, Some(parent.id)).await?)
    };
    let out = take_rows(&st, &auth, parent.project_id, &name, batch.as_ref(), None, &rows, body.dry_run, &device).await?;
    let status = if !body.dry_run && out.new > 0 { StatusCode::CREATED } else { StatusCode::OK };
    Ok((status, Json(out.answer(&auth, batch.as_ref(), &name, &parent.project_short, body.dry_run))))
}

#[derive(Debug, Default, Deserialize)]
pub struct ListQuery {
    /// A batch's id or short id: its rows in the order they were sent. Without it, the caller's newest first.
    pub batch: Option<String>,
    pub project: Option<String>,
    pub state: Option<String>,
    pub key: Option<String>,
    pub limit: Option<String>,
    /// The short id of the last row of the previous page.
    pub after: Option<String>,
    /// Words in the prompt.
    pub q: Option<String>,
    /// `true`: each row also carries its whole prompt, its settings, its references and who sent it (human or agent).
    pub full: Option<String>,
    /// `true`: the rows the caller removed from their gallery instead of the ones that are in it.
    pub removed: Option<String>,
}

#[derive(sqlx::FromRow)]
struct CompactRow {
    id: Uuid,
    short_id: String,
    row_key: Option<String>,
    batch: Option<String>,
    project: String,
    state: i16,
    progress: i16,
    model: String,
    mode: String,
    duration_ms: i32,
    width: i32,
    height: i32,
    ratio: Option<String>,
    resolution: Option<String>,
    error_code: Option<String>,
    error_reason: Option<String>,
    proxy: Option<String>,
    poster: Option<String>,
    original: Option<String>,
    created_at: i64,
    removed: bool,
    waiting: bool,
    file_place: Option<String>,
    file_device: Option<String>,
    file_ext: Option<String>,
    file_bytes: Option<i64>,
}

/// The caller's own rows: the ones in their gallery (`$9` false), or the ones they removed from it (`$9` true; those
/// stay on the server, out of their lists, until they are put back).
const LIST_FILTER: &str = "g.user_id = $1 AND (g.removed_at IS NOT NULL) = $9
   AND ($2::uuid IS NULL OR g.batch_id = $2)
   AND ($3::uuid IS NULL OR g.project_id = $3)
   AND ($4::int2[] IS NULL OR g.state = ANY($4))
   AND ($5::text IS NULL OR g.row_key = $5)
   AND ($6::text IS NULL OR g.prompt ILIKE $6 ESCAPE '\\')";

const LIST_COLUMNS: &str = "g.id, g.short_id, g.row_key, b.short_id AS batch, p.short_id AS project, g.state, g.progress, g.model, g.mode,
       g.duration_ms, g.width, g.height, g.params->>'aspect_ratio' AS ratio, g.params->>'resolution' AS resolution,
       g.error_code, g.error_reason,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'proxy' AND o.ord = 0) AS proxy,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'poster' AND o.ord = 0) AS poster,
       (SELECT o.path FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0) AS original,
       (extract(epoch FROM g.created_at) * 1000)::bigint AS created_at, g.removed_at IS NOT NULL AS removed,
       (g.waiting_since IS NOT NULL AND g.state IN (0, 1, 5, 6, 7)) AS waiting,
       (SELECT o.place FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0) AS file_place,
       (SELECT o.device FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0) AS file_device,
       (SELECT o.ext FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0) AS file_ext,
       (SELECT o.bytes FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0) AS file_bytes";

/// The whole prompt, the settings, the references and who sent it (human or agent) of each of the caller's rows `ids`:
/// what `full=true` adds to a compact row. No provider, account or cost: the same view an editor's app gets.
async fn full_fields(st: &AppState, ids: &[Uuid]) -> Result<HashMap<Uuid, Map<String, Value>>, ApiError> {
    let actors: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, actor FROM generations WHERE id = ANY($1)").bind(ids).fetch_all(&st.db).await?;
    let mut actors: HashMap<Uuid, String> = actors.into_iter().collect();
    let mut out = HashMap::new();
    for view in generation_views(&st.db, ids).await? {
        let id: Uuid = view.id.parse().map_err(|_| ApiError::internal())?;
        let mut fields = Map::new();
        fields.insert("prompt".into(), json!(view.prompt));
        fields.insert("params".into(), json!(request_params(&view.params)));
        fields.insert("refs".into(), serde_json::to_value(&view.refs).map_err(|_| ApiError::internal())?);
        fields.insert("actor".into(), json!(actors.remove(&id)));
        out.insert(id, fields);
    }
    Ok(out)
}

/// `GET /v1/generations?batch=&project=&state=&key=&q=&limit=&after=&full=&removed=`: the caller's rows in a compact
/// form, a page at a time, with the total that match -> `{total, rows, next}` (`next`: pass it as `after` for the next
/// page). `q` keeps the rows whose prompt has those words; `full=true` adds `prompt`, `params`, `refs` and `actor` to
/// each row; `removed=true` lists the rows the caller removed from their gallery (each can be put back) instead of the
/// ones in it. Every row says `removed`.
pub async fn list(State(st): State<AppState>, auth: Auth, Query(q): Query<ListQuery>) -> Result<Json<Value>, ApiError> {
    let batch = match q.batch.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(b) => Some(resolve_batch(&st.db, auth.user_id, b).await?.id),
        None => None,
    };
    let project = match q.project.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(p) => Some(resolve_project(&st.db, p).await?),
        None => None,
    };
    let states = match q.state.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(s) => Some(states_of(s)?),
        None => None,
    };
    let limit = match q.limit.as_deref() {
        None => LIST_DEFAULT,
        Some(v) => v.trim().parse::<i64>().map_err(|_| unprocessable("bad_request", "`limit` must be a whole number."))?,
    }
    .clamp(1, LIST_MAX);
    let key = q.key.as_deref().map(str::trim).filter(|k| !k.is_empty());
    let after = q.after.as_deref().map(|a| a.trim().to_ascii_lowercase()).filter(|a| !a.is_empty());
    let words = q.q.as_deref().map(str::trim).filter(|w| !w.is_empty()).map(like);
    let removed = is_full(&q.removed);
    // the count binds the page's two parameters too (as nothing), so both statements number theirs alike
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM generations g WHERE {LIST_FILTER} AND $7::text IS NULL AND $8::bigint IS NULL"
    )))
    .bind(auth.user_id)
    .bind(batch)
    .bind(project)
    .bind(&states)
    .bind(key)
    .bind(&words)
    .bind(None::<String>)
    .bind(None::<i64>)
    .bind(removed)
    .fetch_one(&st.db)
    .await?;
    // a batch reads in the order it was sent; everything else newest first
    let (cmp, order) = if batch.is_some() { (">", "ASC") } else { ("<", "DESC") };
    let rows: Vec<CompactRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LIST_COLUMNS}
           FROM generations g LEFT JOIN batches b ON b.id = g.batch_id JOIN projects p ON p.id = g.project_id
          WHERE {LIST_FILTER}
            AND ($7::text IS NULL OR (length(g.short_id), g.short_id) {cmp} (length($7), $7))
          ORDER BY length(g.short_id) {order}, g.short_id {order}
          LIMIT $8"
    )))
    .bind(auth.user_id)
    .bind(batch)
    .bind(project)
    .bind(&states)
    .bind(key)
    .bind(&words)
    .bind(after)
    .bind(limit + 1)
    .bind(removed)
    .fetch_all(&st.db)
    .await?;
    let more = rows.len() as i64 > limit;
    let rows: Vec<CompactRow> = rows.into_iter().take(limit as usize).collect();
    let next = if more { rows.last().map(|r| r.short_id.clone()) } else { None };
    let mut full = if is_full(&q.full) { full_fields(&st, &rows.iter().map(|r| r.id).collect::<Vec<_>>()).await? } else { HashMap::new() };
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let more_fields = full.remove(&r.id);
            // where the full file is: on the maker's laptop, or (a take from before) on this server
            let file = r.original.as_deref().filter(|_| r.state == 2).map(|path| {
                crate::http::generations::file_at(r.file_place.clone(), r.file_device.clone(), r.file_ext.clone(), path, r.file_bytes.unwrap_or(0))
            });
            let here = file.as_ref().is_some_and(|f| f.place == "server");
            let mut row = json!({
                "waiting": r.waiting,
                "file": file,
                "id": r.id.to_string(),
                "short": r.short_id,
                "key": r.row_key,
                "batch": r.batch,
                "project": r.project,
                "state": state_name(r.state),
                "progress": r.progress,
                "model": r.model,
                "mode": r.mode,
                "duration_s": r.duration_ms.max(0) / 1000,
                "w": r.width,
                "h": r.height,
                "ratio": r.ratio,
                "resolution": r.resolution,
                "error_code": r.error_code,
                "error_reason": r.error_reason,
                "proxy": r.proxy,
                "poster": r.poster,
                // the server can hand the original over (`GET /v1/generations/{id}/original`): only a take from before
                // making moved to the laptop
                "original": here,
                // the original's file type: `mp4`, or a picture's `png`, `jpg` or `webp`
                "ext": match (&r.file_place, &r.file_ext) {
                    (Some(_), ext) => ext.clone(),
                    (None, _) => r.original.as_deref().map(|path| original_type(crate::worker::stored_ext(path)).0.to_string()),
                },
                "created_at": r.created_at,
                "removed": r.removed,
            });
            if let (Some(more_fields), Value::Object(fields)) = (more_fields, &mut row) {
                fields.extend(more_fields);
            }
            row
        })
        .collect();
    Ok(Json(json!({"total": total, "rows": rows, "next": next})))
}

/// `GET /v1/generations/{id}` (id or short id): one of the caller's generations in full, with its batch, row key and actor.
pub async fn show(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let gid = resolve_generation(&st.db, auth.user_id, &id).await?;
    let view = generation_view(&st.db, gid).await?;
    let (batch, key, actor, project, original): (Option<String>, Option<String>, String, String, bool) = sqlx::query_as(
        "SELECT b.short_id, g.row_key, g.actor, p.short_id,
                EXISTS (SELECT 1 FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0 AND o.place IS NULL)
           FROM generations g LEFT JOIN batches b ON b.id = g.batch_id JOIN projects p ON p.id = g.project_id
          WHERE g.id = $1",
    )
    .bind(gid)
    .fetch_one(&st.db)
    .await?;
    let mut v = serde_json::to_value(&view).map_err(|_| ApiError::internal())?;
    v["state_name"] = json!(state_name(i16::from(view.state)));
    v["batch"] = json!(batch);
    v["key"] = json!(key);
    v["actor"] = json!(actor);
    v["project"] = json!(project);
    v["original"] = json!(original);
    Ok(Json(v))
}
