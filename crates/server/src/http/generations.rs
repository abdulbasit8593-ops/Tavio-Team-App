//! Taking a request (`POST /v1/generations`) and the one view of a generation every answer uses.
//! A view never carries the provider, its account, a cost or a price: those columns are not read here.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use takes_core::manifest::{normalize, placeholder_size, row_fields, stored_params, Manifest, RefMeta, Request};
use takes_core::types::Hash128;
use takes_core::wire::{FileAt, GenerationView, NewGenerationBody, RefView};
use takes_providers::{Ask, RefFacts};
use uuid::Uuid;

use crate::auth::{audit_by, unauthorized, Auth};
use crate::budgets;
use crate::error::ApiError;
use crate::http::projects::require_editor;
use crate::ledger::{self, Asked, HoldFor};
use crate::routing::{no_route, Route};
use crate::{models, AppState};

/// Class id of the per-editor lock taken with `pg_advisory_xact_lock(int4, int4)`: a key space of its own, apart from the
/// project lock (6000001) and from the one-number form the `seq` trigger (7461001) and the sign-in count use.
/// Lock order: this lock first, the `seq` trigger's lock last (at the insert); nothing takes them the other way round.
pub const SUBMIT_LOCK_CLASS: i32 = 6_000_002;

/// States 0, 1, 5, 6, 7.
const ACTIVE: &str = "state IN (0, 1, 5, 6, 7)";

/// A request made more than this far from the server's clock gets the server's time.
const CLOCK_SLACK_MS: i64 = 24 * 60 * 60 * 1000;

const KEY_MAX: usize = 128;
const REF_NAME_MAX: usize = 120;

fn too_many_active() -> ApiError {
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too_many_active", "You have too many videos in the making. Wait for some to finish.")
}

/// 422 `ref_too_large` with the provider's own three limits in whole (decimal) MB.
fn ref_too_large(l: &takes_providers::RefLimits) -> ApiError {
    let mb = |b: u64| b / 1_000_000;
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "ref_too_large",
        format!(
            "A reference file is too large. Pictures up to {} MB, videos up to {} MB and sound up to {} MB.",
            mb(l.image_bytes),
            mb(l.video_bytes),
            mb(l.audio_bytes)
        ),
    )
}

/// The largest file of `kind` (`image`, `video`, `audio`) the provider takes; another kind gets the smallest limit.
fn limit_for_kind(l: &takes_providers::RefLimits, kind: &str) -> u64 {
    match kind {
        "image" => l.image_bytes,
        "video" => l.video_bytes,
        "audio" => l.audio_bytes,
        _ => l.image_bytes.min(l.video_bytes).min(l.audio_bytes),
    }
}

fn bad_request(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

/// `normalize` answers with owned code strings from a small fixed set; the error type wants `&'static str`.
/// Each distinct code is kept once, so nothing grows with the number of requests.
fn static_code(code: &str) -> &'static str {
    static CODES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut set = CODES.get_or_init(|| Mutex::new(HashSet::new())).lock().expect("the code table");
    if let Some(known) = set.get(code) {
        return known;
    }
    let kept: &'static str = Box::leak(code.to_string().into_boxed_str());
    set.insert(kept);
    kept
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn base36(mut n: i64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n <= 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

fn hex_of(bytes: &[u8]) -> Result<String, ApiError> {
    let arr: [u8; 16] = bytes.try_into().map_err(|_| {
        tracing::error!("a stored hash is {} bytes long", bytes.len());
        ApiError::internal()
    })?;
    Ok(Hash128(arr).to_hex())
}

/// 422 `not_accepted`: the model's provider cannot make this request (a file type, a length, a setting); `sentence`
/// is the adapter's plain sentence, which never names the provider.
fn not_accepted(sentence: String) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "not_accepted", sentence)
}

/// A reference the caller may use, as the server's own probe recorded it.
struct RefRow {
    id: Uuid,
    kind: String,
    ext: String,
    duration_ms: i32,
    width: i32,
    height: i32,
    bytes: i64,
}

/// One reference of a request: the stored file, its role and the name the caller gave it.
struct Picked<'a> {
    row: &'a RefRow,
    role: &'a str,
    name: &'a str,
}

impl Picked<'_> {
    /// The reference as a provider judges it (`Provider::refuses`).
    fn facts(&self) -> RefFacts {
        let side = |n: i32| u32::try_from(n).unwrap_or(0);
        RefFacts {
            role: self.role.to_string(),
            kind: self.row.kind.clone(),
            ext: self.row.ext.clone(),
            bytes: u64::try_from(self.row.bytes).unwrap_or(0),
            width: side(self.row.width),
            height: side(self.row.height),
            duration_ms: side(self.row.duration_ms),
        }
    }
}

/// The id of the caller's row with this key, if any.
pub(crate) async fn existing(db: impl sqlx::PgExecutor<'_>, user: Uuid, key: &str) -> Result<Option<Uuid>, ApiError> {
    Ok(sqlx::query_scalar("SELECT id FROM generations WHERE user_id = $1 AND client_key = $2").bind(user).bind(key).fetch_optional(db).await?)
}

/// 422 `bad_request` when a request key is empty or longer than 128 characters.
pub(crate) fn check_key(key: &str) -> Result<(), ApiError> {
    if key.is_empty() || key.chars().count() > KEY_MAX {
        return Err(bad_request("The request has no valid key."));
    }
    Ok(())
}

/// A reference of a checked request: the stored file, its role and the name the caller gave it.
pub(crate) struct CheckedRef {
    id: Uuid,
    role: String,
    name: String,
}

/// A request that passed every rule (steps 3 to 5b of `submit`), ready to be written. It carries the provider, the
/// account and the hold: it never leaves the server.
pub(crate) struct Checked {
    account_id: Uuid,
    provider_name: String,
    model: String,
    mode: String,
    prompt: String,
    params: Map<String, Value>,
    width: u32,
    height: u32,
    duration_ms: u32,
    resolution: u8,
    has_audio: bool,
    /// What the request may cost (the hold placed when it is written), in USD.
    pub hold_usd: f64,
    refs: Vec<CheckedRef>,
}

/// Steps 3 to 5b of `submit`: the model is switched on and has a route and a price, every reference is a file `user`
/// put on (or claimed from) the server, no setting is outside what the managers allow, the composer's rules pass with
/// the server's own kinds and lengths, the files and settings are ones the provider takes, and the hold is worked out.
/// The request goes to the first account of the model's list, in the person's order, whose provider can make it
/// (`check_on`): when none can, the answer is the first refusal that says why (`no_route` only when none does). Nothing
/// is written. A batch row goes through exactly this too, so the app, a batch and the command line meet the same
/// refusals.
pub(crate) async fn check(st: &AppState, user: Uuid, body: &NewGenerationBody) -> Result<Checked, ApiError> {
    // 3. the model is switched on and has a route (the person's own key first, when they are put on one)
    let model = models::find(&st.db, &body.model).await?.filter(models::Model::offered_to_editors).ok_or_else(no_route)?;
    let routes = st.providers.routes_for(&st.db, &body.model, user).await?;
    // 4. every reference is a file this caller has put on (or claimed from) the server
    let mut hashes: Vec<Vec<u8>> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for r in &body.refs {
        match Hash128::from_hex(&r.hash) {
            Some(h) => hashes.push(h.0.to_vec()),
            None => missing.push(r.hash.clone()),
        }
    }
    let rows: Vec<(Vec<u8>, Uuid, String, String, i32, i32, i32, i64)> = sqlx::query_as(
        "SELECT f.hash, f.id, f.kind, f.ext, f.duration_ms, f.width, f.height, f.bytes
           FROM ref_files f JOIN ref_uploads u ON u.ref_id = f.id AND u.user_id = $2
          WHERE f.hash = ANY($1)",
    )
    .bind(&hashes)
    .bind(user)
    .fetch_all(&st.db)
    .await?;
    let found: HashMap<Vec<u8>, RefRow> = rows
        .into_iter()
        .map(|(hash, id, kind, ext, duration_ms, width, height, bytes)| (hash, RefRow { id, kind, ext, duration_ms, width, height, bytes }))
        .collect();
    let mut seen = HashSet::new();
    for h in &hashes {
        if !found.contains_key(h) && seen.insert(h.clone()) {
            missing.push(hex_of(h)?);
        }
    }
    if !missing.is_empty() {
        return Err(ApiError::new(StatusCode::CONFLICT, "refs_missing", "Some files are not on the server yet.").with("hashes", json!(missing)));
    }
    // 5. only settings the managers allow (422 `setting_not_allowed`), then the same rules the composer runs, on the
    //    model as editors get it (their defaults are allowed ones), with the server's own kinds and lengths (never
    //    the client's claims)
    model.check_allowed(&body.mode, &body.params)?;
    let manifest = model.view();
    let mut metas = Vec::new();
    let mut files: Vec<Picked> = Vec::new();
    for r in &body.refs {
        let hash = Hash128::from_hex(&r.hash).ok_or_else(ApiError::internal)?;
        let row = found.get(&hash.0.to_vec()).ok_or_else(ApiError::internal)?;
        metas.push(RefMeta { role: r.role.clone(), kind: row.kind.clone(), duration_ms: row.duration_ms.max(0) as u32 });
        files.push(Picked { row, role: r.role.as_str(), name: r.name.as_str() });
    }
    let request = Request { mode: body.mode.clone(), prompt: body.prompt.clone(), params: body.params.clone(), refs: metas };
    // 5b. on the first account whose provider can make it
    let mut refusal: Option<ApiError> = None;
    for route in &routes {
        match check_on(st, route, &body.model, &manifest, &request, &files).await {
            Ok(checked) => return Ok(checked),
            Err(e) if e.status.is_server_error() => return Err(e),
            // the first refusal that says why is the answer; an account without a price says nothing
            Err(e) if refusal.as_ref().is_none_or(|first| first.code == "no_route") => refusal = Some(e),
            Err(_) => {}
        }
    }
    Err(refusal.unwrap_or_else(no_route))
}

/// Step 5b of `submit` for one account: the composer's rules with the options the model has on this provider, what
/// the provider can take (the size of each file, then its own refusals: 422 `not_accepted` with its sentence), and
/// what the request may cost there, from the server's own sizes, lengths and counts.
async fn check_on(st: &AppState, route: &Route, model: &str, manifest: &Manifest, request: &Request, files: &[Picked<'_>]) -> Result<Checked, ApiError> {
    let caps: Vec<String> = route.provider.caps(model).iter().map(|c| c.to_string()).collect();
    let normalized = normalize(manifest, &caps, request).map_err(|p| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, static_code(&p.code), p.message))?;
    let (duration_ms, resolution, has_audio) =
        row_fields(&manifest.kind, &normalized).map_err(|m| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_value", m))?;
    let picture = manifest.kind == "image";
    // the frame or the source the result follows for an "auto" shape; a picture follows its first picture
    let fallback = files
        .iter()
        .find(|f| f.role == "start" || f.role == "source" || (picture && f.role == "image"))
        .map(|f| (f.row.width.max(0) as u32, f.row.height.max(0) as u32));
    let text = |id: &str| normalized.params.get(id).and_then(Value::as_str).unwrap_or("").to_string();
    let (width, height) = placeholder_size(&text("aspect_ratio"), &text("resolution"), fallback);
    let limits = route.provider.ref_limits();
    if files.iter().any(|f| u64::try_from(f.row.bytes).unwrap_or(0) > limit_for_kind(&limits, &f.row.kind)) {
        return Err(ref_too_large(&limits));
    }
    let facts: Vec<RefFacts> = files.iter().map(Picked::facts).collect();
    let ask = Ask { model, mode: &normalized.mode, prompt: &request.prompt, params: &normalized.params, refs: &facts };
    if let Some(sentence) = route.provider.refuses(&ask) {
        return Err(not_accepted(sentence));
    }
    let input_video_ms: u64 =
        files.iter().filter(|f| f.role == "video" || f.role == "source").map(|f| u64::try_from(f.row.duration_ms).unwrap_or(0)).sum();
    // made with Google Flow: no key and no price in dollars (Flow uses the credits of the Google account signed in on
    // the laptop), so the hold is 0 and the cost recorded is 0
    let on_flow = route.provider_name == takes_providers::flow::PROVIDER;
    let price = match ledger::price(&st.db, &route.provider_name, model).await? {
        Some(price) => price,
        None if on_flow => ledger::Price::default(),
        None => {
            tracing::warn!("{model} on {} has no price; it is not offered", route.provider_name);
            return Err(no_route());
        }
    };
    let (size, quality, aspect) = (text("resolution"), text("quality"), text("aspect_ratio"));
    let asked = Asked {
        model,
        picture,
        mode: &normalized.mode,
        size: &size,
        sound: normalized.params.get("sound").and_then(Value::as_bool).unwrap_or(false),
        quality: &quality,
        aspect: &aspect,
        duration_s: (duration_ms > 0).then_some(duration_ms / 1000),
        input_video_ms,
        input_images: u32::try_from(files.iter().filter(|f| f.role == "image").count()).unwrap_or(u32::MAX),
    };
    let hold_usd = if on_flow {
        0.0
    } else {
        ledger::list_hold(&price, &asked, route.provider.as_ref(), route.hold_margin).map_err(|e| {
            tracing::warn!("{model} on {}: {e}; it is not offered", route.provider_name);
            no_route()
        })?
    };
    let refs = files.iter().map(|f| CheckedRef { id: f.row.id, role: f.role.to_string(), name: f.name.chars().take(REF_NAME_MAX).collect() }).collect();
    Ok(Checked {
        account_id: route.account_id,
        provider_name: route.provider_name.clone(),
        model: model.to_string(),
        mode: normalized.mode.clone(),
        prompt: request.prompt.clone(),
        params: stored_params(model, &normalized),
        width,
        height,
        duration_ms,
        resolution,
        has_audio,
        hold_usd,
        refs,
    })
}

/// Where a written request came from: a batch row carries its batch and the caller's row key.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BatchRowOf<'a> {
    pub batch: Uuid,
    pub key: &'a str,
}

/// What `write` did: a new row, or the row already stored under the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Taken {
    New(Uuid),
    Existing(Uuid),
}

/// The client's time when it is within a day of the server's, else the server's.
pub(crate) fn created_ms(client_ms: i64) -> i64 {
    if (client_ms - now_ms()).abs() <= CLOCK_SLACK_MS {
        client_ms
    } else {
        now_ms()
    }
}

/// Steps 6 and 7 of `submit`: writes a checked request for `auth` under `key`, with its hold, its references and the
/// audit line, marked with the caller's actor (and its batch row, if any) and with the `device` it came from (the
/// laptop whose app will make it; docs/v2/LAPTOP.md). One editor at a time: the key check, the
/// active count, the limits and the insert cannot interleave with another submit of the same editor. Lock order (ruling
/// C2): the editor's lock, then `ledger::lock` (the budget check and the hold), then the `seq` trigger's lock at the
/// insert. 401 when the person was switched off meanwhile.
pub(crate) async fn write(
    st: &AppState,
    auth: &Auth,
    key: &str,
    project: Uuid,
    created_ms: i64,
    c: &Checked,
    row: Option<BatchRowOf<'_>>,
    device: &str,
) -> Result<Taken, ApiError> {
    let short_n: i64 = sqlx::query_scalar("SELECT nextval('gen_short_seq')").fetch_one(&st.db).await?;
    // This transaction uses its own connection only, so waiting here never needs a second one.
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2))").bind(SUBMIT_LOCK_CLASS).bind(auth.user_id.to_string()).execute(&mut *tx).await?;
    // a person switched off since the call was let in (during a long batch, say) writes nothing more; a row written
    // just before the switch is cancelled by `disable_user` or by the worker before it is sent (ruling C7)
    let disabled: bool =
        sqlx::query_scalar("SELECT disabled FROM users WHERE id = $1").bind(auth.user_id).fetch_optional(&mut *tx).await?.unwrap_or(true);
    if disabled {
        tx.rollback().await?;
        return Err(unauthorized());
    }
    if let Some(id) = existing(&mut *tx, auth.user_id, key).await? {
        tx.rollback().await?;
        return Ok(Taken::Existing(id));
    }
    let active: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM generations WHERE user_id = $1 AND {ACTIVE}")))
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await?;
    if active >= st.cfg.max_active_per_user {
        return Err(too_many_active());
    }
    // the ledger lock (after the editor's lock, before any generations row): limits are checked one submit at a time
    ledger::lock(&mut tx).await?;
    if let Some(over) = budgets::would_pass(&mut tx, auth.user_id, c.hold_usd, &st.cfg.budget_tz).await? {
        tx.rollback().await?;
        return Err(budgets::over_limit(over));
    }
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO generations
           (short_id, client_key, user_id, project_id, provider_account_id, provider, model, mode, prompt, params,
            width, height, duration_ms, resolution, has_audio, created_at, actor, batch_id, row_key, device)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, to_timestamp($16::double precision / 1000.0),
                 $17, $18, $19, $20)
         ON CONFLICT (user_id, client_key) DO NOTHING
         RETURNING id",
    )
    .bind(format!("g{}", base36(short_n)))
    .bind(key)
    .bind(auth.user_id)
    .bind(project)
    .bind(c.account_id)
    .bind(&c.provider_name)
    .bind(&c.model)
    .bind(&c.mode)
    .bind(&c.prompt)
    .bind(Value::Object(c.params.clone()))
    .bind(c.width as i32)
    .bind(c.height as i32)
    .bind(c.duration_ms as i32)
    .bind(i16::from(c.resolution))
    .bind(c.has_audio)
    .bind(created_ms as f64)
    .bind(auth.actor())
    .bind(row.map(|r| r.batch))
    .bind(row.map(|r| r.key))
    .bind(device)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = inserted else {
        // lost a race the lock should have prevented: answer with the winner's row
        tx.rollback().await?;
        let id = existing(&st.db, auth.user_id, key).await?.ok_or_else(ApiError::internal)?;
        return Ok(Taken::Existing(id));
    };
    let hold = HoldFor {
        generation: id,
        user: auth.user_id,
        project,
        account: c.account_id,
        provider: &c.provider_name,
        model: &c.model,
        actor: auth.actor(),
    };
    ledger::hold(&mut tx, &hold, c.hold_usd).await?;
    let mut ord_of: HashMap<&str, i32> = HashMap::new();
    for r in &c.refs {
        let ord = ord_of.entry(r.role.as_str()).or_insert(0);
        sqlx::query("INSERT INTO generation_refs (generation_id, role, ord, ref_id, name) VALUES ($1, $2, $3, $4, $5)")
            .bind(id)
            .bind(&r.role)
            .bind(*ord)
            .bind(r.id)
            .bind(&r.name)
            .execute(&mut *tx)
            .await?;
        *ord += 1;
    }
    let mut detail = json!({"model": c.model, "mode": c.mode, "refs": c.refs.len()});
    if let Some(token) = &auth.agent {
        detail["agent_token"] = json!(token.short_id);
    }
    if auth.for_agent {
        // the app sent it for the person's agent (it came in through the app's door)
        detail["through_app"] = json!(true);
    }
    sqlx::query("INSERT INTO audit_log (user_id, actor, action, subject, detail) VALUES ($1, $2, 'generation_submitted', $3, $4)")
        .bind(auth.user_id)
        .bind(auth.actor())
        .bind(id.to_string())
        .bind(detail)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Taken::New(id))
}

/// `POST /v1/generations`: takes a request in. It must name the device it comes from (`X-Takes-Device`): the app on
/// that laptop is the one that will make it. Without the header: 422 `no_device`.
pub async fn submit(State(st): State<AppState>, auth: Auth, headers: HeaderMap, Json(body): Json<NewGenerationBody>) -> Result<(StatusCode, Json<GenerationView>), ApiError> {
    // 0. the laptop that will make it
    let device = crate::http::work::device_of(&headers)?;
    let key = body.client_key.as_str();
    check_key(key)?;
    let project: Uuid = body.project_id.parse().map_err(|_| ApiError::not_found())?;
    // 1. the caller belongs to the project and may make things in it (a project shared "can view" is refused)
    require_editor(&st.db, project, auth.user_id).await?;
    // 2. a request seen before is answered with what was stored, and nothing else happens
    if let Some(id) = existing(&st.db, auth.user_id, key).await? {
        return Ok((StatusCode::OK, Json(generation_view(&st.db, id).await?)));
    }
    // 3. to 5b.
    let checked = check(&st, auth.user_id, &body).await?;
    // 6. and 7.
    match write(&st, &auth, key, project, created_ms(body.created_at), &checked, None, &device).await? {
        Taken::New(id) => Ok((StatusCode::CREATED, Json(generation_view(&st.db, id).await?))),
        Taken::Existing(id) => Ok((StatusCode::OK, Json(generation_view(&st.db, id).await?))),
    }
}

/// 409 `not_cancellable`, with the request's state name (`running`, `done`, ...) for the command line's own line.
fn not_cancellable(state: Option<i16>) -> ApiError {
    let e = ApiError::new(StatusCode::CONFLICT, "not_cancellable", "This video is already being made.");
    match state {
        Some(s) => e.with("state", crate::http::batches::state_name(s)),
        None => e,
    }
}

/// The one cancel of a request: `auth`'s own request `id`, while it is still queued (state 0), becomes cancelled
/// (state 4) and its hold is released, in one transaction (`queue::cancel_by_owner`; the ledger lock is never taken,
/// ruling C2); a worker that had just claimed it loses its lease and never sends it. Audit `generation_cancelled`
/// (marked `actor = agent` for an agent token). `false` (nothing written) once it is past the queue or not theirs.
/// `POST /v1/generations/{id}/cancel` and every queued row of `POST /v1/batches/{id}/cancel` go through it.
pub(crate) async fn cancel_queued(st: &AppState, auth: &Auth, id: Uuid) -> Result<bool, ApiError> {
    if !crate::queue::cancel_by_owner(&st.db, id, auth.user_id).await? {
        return Ok(false);
    }
    audit_by(&st.db, auth, "generation_cancelled", &id.to_string(), json!({})).await;
    Ok(true)
}

/// `POST /v1/generations/{id}/cancel` (the id or the short id): the owner cancels their own request while it is still
/// queued (`cancel_queued`) and gets the row back. 409 `not_cancellable` once it is past the queue; 404 for a request
/// that is not the caller's or does not exist.
pub async fn cancel(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<GenerationView>, ApiError> {
    // anyone else's request is the same 404 as none
    let id = crate::http::batches::resolve_generation(&st.db, auth.user_id, &id).await?;
    if !cancel_queued(&st, &auth, id).await? {
        let state: Option<i16> = sqlx::query_scalar("SELECT state FROM generations WHERE id = $1").bind(id).fetch_optional(&st.db).await?;
        return Err(not_cancellable(state));
    }
    Ok(Json(generation_view(&st.db, id).await?))
}

/// `POST /v1/generations/{id}/remove` (the id or the short id): the owner takes their own request out of their own
/// gallery -> `{id, short, removed_at, seq}`. Only a mark is set (`removed_at`, `removed_by`): the row, its files, its
/// cost and its place in the managers' history stay, and a request still in the making is made all the same. The row
/// gets a new `seq` (migration 0026), so the change feed tells every app: the maker's other computers list it under
/// "Removed by me", and it leaves the lists of the other members of a shared project. Removing a removed one answers
/// the same and writes nothing. Audit `generation_removed` (marked `actor = agent` for an agent token). 404 for a
/// request that is not the caller's or does not exist.
pub async fn remove(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let id = crate::http::batches::resolve_generation(&st.db, auth.user_id, &id).await?;
    let newly: Option<Uuid> =
        sqlx::query_scalar("UPDATE generations SET removed_at = now(), removed_by = $2 WHERE id = $1 AND removed_at IS NULL RETURNING id")
            .bind(id)
            .bind(auth.user_id)
            .fetch_optional(&st.db)
            .await?;
    if newly.is_some() {
        audit_by(&st.db, &auth, "generation_removed", &id.to_string(), json!({})).await;
    }
    removal_answer(&st, id).await
}

/// `POST /v1/generations/{id}/restore` (the id or the short id): the owner puts a request they removed back into
/// their gallery -> `{id, short, removed_at: null, seq}`. The mark is cleared and the row gets a new `seq`, so it is
/// an ordinary item again in every window of its maker and for the other members of a shared project. Putting back
/// one that is not removed answers the same and writes nothing. Audit `generation_restored`, naming who did it (marked
/// `actor = agent` for an agent token), with who had removed it and when. 404 for a request that is not the caller's
/// or does not exist.
pub async fn restore(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let id = crate::http::batches::resolve_generation(&st.db, auth.user_id, &id).await?;
    // the row as it was, then the change: one statement, so two presses at once write one audit row
    let was: Option<(Option<i64>, Option<Uuid>)> = sqlx::query_as(
        "UPDATE generations g SET removed_at = NULL, removed_by = NULL
           FROM (SELECT id, removed_at, removed_by FROM generations WHERE id = $1 AND removed_at IS NOT NULL FOR UPDATE) old
          WHERE g.id = old.id
      RETURNING (extract(epoch FROM old.removed_at) * 1000)::bigint, old.removed_by",
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    if let Some((removed_at, removed_by)) = was {
        audit_by(&st.db, &auth, "generation_restored", &id.to_string(), json!({"removed_at": removed_at, "removed_by": removed_by.map(|u| u.to_string())})).await;
    }
    removal_answer(&st, id).await
}

/// What `remove` and `restore` answer: the row's id and short id, when it was removed (null: it is in the gallery) and
/// its `seq` now (the app stores it, so an older page of the change feed cannot undo what the person just did).
async fn removal_answer(st: &AppState, id: Uuid) -> Result<Json<Value>, ApiError> {
    let (short_id, removed_at, seq): (String, Option<i64>, i64) =
        sqlx::query_as("SELECT short_id, (extract(epoch FROM removed_at) * 1000)::bigint, seq FROM generations WHERE id = $1").bind(id).fetch_one(&st.db).await?;
    Ok(Json(json!({"id": id.to_string(), "short": short_id, "removed_at": removed_at, "seq": seq})))
}

#[derive(sqlx::FromRow)]
struct GenRow {
    id: Uuid,
    short_id: String,
    client_key: String,
    project_id: Uuid,
    created_at: i64,
    state: i16,
    progress: i16,
    model: String,
    mode: String,
    prompt: String,
    params: Value,
    width: i32,
    height: i32,
    duration_ms: i32,
    resolution: i16,
    has_audio: bool,
    error_code: Option<String>,
    error_reason: Option<String>,
    seq: i64,
    archived: bool,
    user_id: Uuid,
    user_name: String,
    waiting: bool,
    flow_project: Option<String>,
    flow_media: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RefRowFull {
    generation_id: Uuid,
    role: String,
    ord: i32,
    hash: Vec<u8>,
    ext: String,
    kind: String,
    name: String,
    bytes: i64,
    width: i32,
    height: i32,
    duration_ms: i32,
    thumb_hash: Option<Vec<u8>>,
}

/// Where the full file of each finished take of `ids` is: on the laptop of its maker (with the device), or, for a
/// take from before making moved to the laptop, on this server. A take without an original is not in the answer.
pub(crate) async fn files_at(db: &PgPool, ids: &[Uuid]) -> Result<HashMap<Uuid, FileAt>, ApiError> {
    let rows: Vec<(Uuid, Option<String>, Option<String>, Option<String>, String, i64, Option<String>, bool)> = sqlx::query_as(
        "SELECT o.generation_id, o.place, o.device, o.ext, o.path, o.bytes, o.own_drive_link,
                (o.drive_account IS NULL OR COALESCE((SELECT d.anyone FROM drive_projects d WHERE d.account_id = o.drive_account AND d.project_id = g.project_id), false))
           FROM outputs o JOIN generations g ON g.id = o.generation_id
          WHERE o.generation_id = ANY($1) AND o.kind = 'original' AND o.ord = 0 AND g.state = 2",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(id, place, device, ext, path, bytes, drive, open)| (id, in_drive(file_at(place, device, ext, &path, bytes), drive, open))).collect())
}

/// The same with the link of the file's copy in the team's Google Drive, when its maker sent it there. `open`:
/// anyone who has the link can view it (a manager opened the project's folder to anyone with the link; a link from
/// the first design, into a person's own Drive, counts as open, as it was).
pub(crate) fn in_drive(mut file: FileAt, link: Option<String>, open: bool) -> FileAt {
    file.drive = link.filter(|l| !l.is_empty());
    file.drive_open = open;
    file
}

/// One original's `outputs` row as an app is told of it.
pub(crate) fn file_at(place: Option<String>, device: Option<String>, ext: Option<String>, path: &str, bytes: i64) -> FileAt {
    match place {
        Some(place) => FileAt { place, device: device.unwrap_or_default(), ext: ext.unwrap_or_default(), bytes, drive: None, drive_open: true },
        // in the media folder: its extension is the file's type
        None => FileAt { place: "server".to_string(), device: String::new(), ext: takes_core::types::original_type(crate::worker::stored_ext(path)).0.to_string(), bytes, drive: None, drive_open: true },
    }
}

pub async fn generation_view(db: &PgPool, id: Uuid) -> Result<GenerationView, ApiError> {
    generation_views(db, &[id]).await?.into_iter().next().ok_or_else(ApiError::not_found)
}

/// The views of `ids`, in that order; an id with no row is left out.
pub async fn generation_views(db: &PgPool, ids: &[Uuid]) -> Result<Vec<GenerationView>, ApiError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<GenRow> = sqlx::query_as(
        "SELECT g.id, g.short_id, g.client_key, g.project_id, (extract(epoch FROM g.created_at) * 1000)::bigint AS created_at, g.state, g.progress,
                g.model, g.mode, g.prompt, g.params, g.width, g.height, g.duration_ms, g.resolution, g.has_audio, g.error_code, g.error_reason,
                g.seq, g.archived_at IS NOT NULL AS archived, g.user_id, u.name AS user_name,
                (g.waiting_since IS NOT NULL AND g.state IN (0, 1, 5, 6, 7)) AS waiting, g.flow_project, g.flow_media
           FROM generations g JOIN users u ON u.id = g.user_id WHERE g.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    // only the first file of a kind (ord 0) is shown
    let outs: Vec<(Uuid, String, Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT generation_id, kind, hash, thumbhash FROM outputs
          WHERE generation_id = ANY($1) AND ord = 0 AND kind IN ('poster','preview','proxy','picture')",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let mut outputs: HashMap<(Uuid, String), (Vec<u8>, Option<Vec<u8>>)> = HashMap::new();
    for (g, kind, hash, th) in outs {
        outputs.insert((g, kind), (hash, th));
    }
    let mut files = files_at(db, ids).await?;
    let ref_rows: Vec<RefRowFull> = sqlx::query_as(
        "SELECT r.generation_id, r.role, r.ord, f.hash, f.ext, f.kind, r.name, f.bytes, f.width, f.height, f.duration_ms, f.thumb_hash
           FROM generation_refs r JOIN ref_files f ON f.id = r.ref_id
          WHERE r.generation_id = ANY($1) ORDER BY r.generation_id, r.role, r.ord",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let mut refs: HashMap<Uuid, Vec<RefView>> = HashMap::new();
    for r in ref_rows {
        refs.entry(r.generation_id).or_default().push(RefView {
            role: r.role,
            ord: r.ord.max(0) as u32,
            hash: hex_of(&r.hash)?,
            ext: r.ext,
            kind: r.kind,
            name: r.name,
            bytes: r.bytes,
            width: r.width.max(0) as u32,
            height: r.height.max(0) as u32,
            duration_ms: r.duration_ms.max(0) as u32,
            // a file hash, used in /v1/media/poster/<hex>: 32 hex like poster, preview and proxy
            thumb: r.thumb_hash.as_deref().map(hex_of).transpose()?,
        });
    }
    let mut by_id: HashMap<Uuid, GenerationView> = HashMap::new();
    for g in rows {
        let id = g.id;
        let hex_out = |kind: &str| -> Result<Option<String>, ApiError> { outputs.get(&(id, kind.to_string())).map(|(h, _)| hex_of(h)).transpose() };
        let params: Map<String, Value> = match g.params {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        let view = GenerationView {
            id: id.to_string(),
            short_id: g.short_id,
            client_key: g.client_key,
            project_id: g.project_id.to_string(),
            created_at: g.created_at,
            state: g.state as u8,
            progress: g.progress as u8,
            model: g.model,
            mode: g.mode,
            prompt: g.prompt,
            params,
            width: g.width.max(0) as u32,
            height: g.height.max(0) as u32,
            duration_ms: g.duration_ms.max(0) as u32,
            resolution: g.resolution as u8,
            has_audio: g.has_audio,
            error_code: g.error_code,
            error_reason: g.error_reason,
            poster: hex_out("poster")?,
            // a video's hover preview (`/v1/media/preview/<hex>`), or a picture's file to look at
            // (`/v1/media/picture/<hex>`): a row has one or the other
            preview: match hex_out("preview")? {
                Some(hex) => Some(hex),
                None => hex_out("picture")?,
            },
            proxy: hex_out("proxy")?,
            thumbhash: outputs.get(&(id, "poster".to_string())).and_then(|(_, t)| t.as_ref()).map(|t| BASE64.encode(t)),
            refs: refs.remove(&id).unwrap_or_default(),
            seq: g.seq,
            archived: g.archived,
            made_by: g.user_id.to_string(),
            made_by_name: g.user_name,
            waiting: g.waiting,
            file: files.remove(&id),
            // only a finished take has a file at Google Flow to fetch
            flow_project: g.flow_project.filter(|_| g.state == 2),
            flow_media: g.flow_media.filter(|_| g.state == 2),
        };
        by_id.insert(id, view);
    }
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}
