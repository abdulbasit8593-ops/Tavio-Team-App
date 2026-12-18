//! The team's library: finished takes that someone saved for everyone on the team to find and use again. Saving adds
//! a `library` row that points at the take; it never copies or moves it. Taking a clip out marks that row: nothing is
//! erased, and the take stays in its project and in the managers' history.
//!
//! Everyone on the team reads the library: it is the one place where an editor sees another person's take without
//! its project being shared. What they get of a clip is its name, its prompt, its model and settings, who made it and
//! who saved it, and (through `media.rs`) its small picture, hover preview, playable copy, picture and original.
//! Nothing here answers a cost, a price, a provider, an account or a key, nor the project a clip came from or the
//! references it was made with.
//!
//! Only the take's maker, a manager or an admin saves it or takes it out. Each save, new name and take-out is an audit
//! line that names who did it.

use std::collections::HashMap;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{audit_by, Auth, Role};
use crate::error::ApiError;
use crate::http::object_body;
use crate::http::oversight::like;
use crate::http::projects::SEQ_LOCK;
use crate::AppState;

/// A page of the Library.
const PAGE_DEFAULT: i64 = 120;
const PAGE_MAX: i64 = 500;
/// The longest name a clip takes (characters).
const NAME_MAX: usize = 120;
/// The most words of a search that are looked for.
const WORDS_MAX: usize = 8;

fn bad_request(message: &str) -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", message.to_string())
}

#[derive(sqlx::FromRow)]
struct ClipRow {
    n: i64,
    id: Uuid,
    short_id: String,
    name: String,
    prompt: String,
    model: String,
    model_name: String,
    mode: String,
    params: Value,
    width: i32,
    height: i32,
    duration_ms: i32,
    resolution: i16,
    has_audio: bool,
    maker_id: Uuid,
    maker_name: String,
    made_at: i64,
    saver_id: Uuid,
    saver_name: String,
    saved_at: i64,
    poster: Option<String>,
    thumbhash: Option<Vec<u8>>,
    preview: Option<String>,
    proxy: Option<String>,
    file_place: Option<String>,
    file_device: Option<String>,
    file_ext: Option<String>,
    file_path: Option<String>,
    file_bytes: Option<i64>,
    file_drive: Option<String>,
    file_drive_open: bool,
}

/// One clip of the library, over `library l`, its take `g`, the take's maker `u`, who saved it `s` and the model `m`.
const CLIP_COLUMNS: &str = "l.id AS n, g.id, g.short_id, l.name, g.prompt, g.model, COALESCE(m.label, g.model) AS model_name, g.mode, g.params,
       g.width, g.height, g.duration_ms, g.resolution, g.has_audio,
       g.user_id AS maker_id, u.name AS maker_name, (extract(epoch FROM g.created_at) * 1000)::bigint AS made_at,
       l.saved_by AS saver_id, s.name AS saver_name, (extract(epoch FROM l.saved_at) * 1000)::bigint AS saved_at,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'poster' AND o.ord = 0) AS poster,
       (SELECT o.thumbhash FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'poster' AND o.ord = 0) AS thumbhash,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind IN ('preview', 'picture') AND o.ord = 0) AS preview,
       (SELECT encode(o.hash, 'hex') FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'proxy' AND o.ord = 0) AS proxy,
       fo.place AS file_place, fo.device AS file_device, fo.ext AS file_ext, fo.path AS file_path, fo.bytes AS file_bytes,
       fo.own_drive_link AS file_drive,
       (fo.drive_account IS NULL OR COALESCE((SELECT d.anyone FROM drive_projects d WHERE d.account_id = fo.drive_account AND d.project_id = g.project_id), false)) AS file_drive_open";

const CLIP_FROM: &str = "library l JOIN generations g ON g.id = l.generation_id JOIN users u ON u.id = g.user_id
       JOIN users s ON s.id = l.saved_by LEFT JOIN models m ON m.id = g.model
       LEFT JOIN outputs fo ON fo.generation_id = g.id AND fo.kind = 'original' AND fo.ord = 0";

/// The filters of the Library: every word of the search is in the clip's name, its prompt or its maker's name; videos
/// or pictures (a picture is told by its size, 1K to 4K); the model by its id or its name.
const CLIP_FILTER: &str = "l.removed_at IS NULL
        AND ($1::text[] IS NULL OR NOT EXISTS (
              SELECT 1 FROM unnest($1::text[]) AS w(p)
               WHERE NOT (l.name ILIKE w.p ESCAPE '\\' OR g.prompt ILIKE w.p ESCAPE '\\' OR u.name ILIKE w.p ESCAPE '\\')))
        AND ($2::bool IS NULL OR (g.resolution BETWEEN 10 AND 13) = $2)
        AND ($3::text IS NULL OR g.model = $3 OR lower(m.label) = lower($3))";

/// A clip as everyone on the team gets it. `mine`: the caller made the take; `can_remove`: the caller may take it out
/// (its maker, a manager or an admin). `preview` is a video's hover clip, or a picture's own picture to look at (both
/// null for a take made on a laptop: the server has its small picture only). `file` says where the full file is:
/// `{where: laptop | server, device, ext, bytes, drive?, drive_open}` ("On <made_by.name>'s laptop"; `drive` is the
/// link of its copy in the team's Google Drive, once its maker sent it there: "In Drive"; `drive_open`: anyone with
/// the link can view it, so "Open in Drive" is offered).
fn clip_json(r: ClipRow, auth: &Auth) -> Value {
    let mine = r.maker_id == auth.user_id;
    let file = r.file_path.as_deref().map(|path| {
        crate::http::generations::in_drive(crate::http::generations::file_at(r.file_place.clone(), r.file_device.clone(), r.file_ext.clone(), path, r.file_bytes.unwrap_or(0)), r.file_drive.clone(), r.file_drive_open)
    });
    json!({
        "file": file,
        "id": r.id.to_string(), "n": r.n, "short": r.short_id, "name": r.name, "prompt": r.prompt,
        "kind": if (10..=13).contains(&r.resolution) { "picture" } else { "video" },
        "model": r.model, "model_name": r.model_name, "mode": r.mode, "params": r.params,
        "width": r.width, "height": r.height, "duration_ms": r.duration_ms, "resolution": r.resolution, "has_audio": r.has_audio,
        "made_by": {"id": r.maker_id.to_string(), "name": r.maker_name}, "made_at": r.made_at,
        "saved_by": {"id": r.saver_id.to_string(), "name": r.saver_name}, "saved_at": r.saved_at,
        "poster": r.poster, "preview": r.preview, "proxy": r.proxy,
        "thumbhash": r.thumbhash.map(|t| BASE64.encode(t)),
        "mine": mine, "can_remove": mine || auth.role >= Role::Manager,
    })
}

/// The words of a search as ILIKE patterns (at most `WORDS_MAX`); `None` when there are none.
fn patterns(words: Option<&String>) -> Option<Vec<String>> {
    let list: Vec<String> = words.map(String::as_str).unwrap_or("").split_whitespace().take(WORDS_MAX).map(like).collect();
    (!list.is_empty()).then_some(list)
}

/// `GET /v1/library?q=&kind=&model=&before=&limit=` (everyone) -> `{total, rows, next, models}`: the team's library,
/// the newest save first, a page of 120 (`limit` up to 500). `q`: words, each found in a clip's name, its prompt or its
/// maker's name; `kind`: `video` or `picture`; `model`: a model's id or name. `total` counts every clip that matches;
/// `next` goes back as `before` for the page after (null on the last page). `models` lists the models that have a clip
/// in the library, `{id, name, kind}`, for the page's filter. Each row: see `clip_json`.
pub async fn list(State(st): State<AppState>, auth: Auth, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let filled = |key: &str| q.get(key).map(|v| v.trim()).filter(|v| !v.is_empty());
    let words = patterns(q.get("q"));
    let picture = match filled("kind").map(str::to_ascii_lowercase).as_deref() {
        None | Some("all") => None,
        Some("video" | "videos") => Some(false),
        Some("picture" | "pictures" | "image" | "images") => Some(true),
        Some(_) => return Err(bad_request("`kind` is video or picture.")),
    };
    let model = filled("model");
    let before: Option<i64> = match filled("before") {
        Some(b) => Some(b.parse().map_err(|_| bad_request("`before` must be the `next` of the page before."))?),
        None => None,
    };
    let limit = match filled("limit") {
        None => PAGE_DEFAULT,
        Some(v) => v.parse::<i64>().map_err(|_| bad_request("`limit` must be a whole number."))?,
    }
    .clamp(1, PAGE_MAX);
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {CLIP_FROM} WHERE {CLIP_FILTER}")))
        .bind(&words)
        .bind(picture)
        .bind(model)
        .fetch_one(&st.db)
        .await?;
    let rows: Vec<ClipRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CLIP_COLUMNS} FROM {CLIP_FROM} WHERE {CLIP_FILTER} AND ($4::bigint IS NULL OR l.id < $4) ORDER BY l.id DESC LIMIT $5"
    )))
    .bind(&words)
    .bind(picture)
    .bind(model)
    .bind(before)
    .bind(limit + 1)
    .fetch_all(&st.db)
    .await?;
    let more = rows.len() as i64 > limit;
    let rows: Vec<ClipRow> = rows.into_iter().take(limit as usize).collect();
    let next = if more { rows.last().map(|r| r.n.to_string()) } else { None };
    let models: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT DISTINCT g.model, COALESCE(m.label, g.model), m.kind
           FROM library l JOIN generations g ON g.id = l.generation_id LEFT JOIN models m ON m.id = g.model
          WHERE l.removed_at IS NULL ORDER BY 2",
    )
    .fetch_all(&st.db)
    .await?;
    let models: Vec<Value> = models.into_iter().map(|(id, name, kind)| json!({"id": id, "name": name, "kind": kind})).collect();
    let rows: Vec<Value> = rows.into_iter().map(|r| clip_json(r, &auth)).collect();
    Ok(Json(json!({"total": total, "rows": rows, "next": next, "models": models})))
}

/// `GET /v1/library/rev` (everyone) -> `{rev}`: the library's change number. It moves with every save, new name and
/// take-out; an app that sees another number than last time reads the Library again.
pub async fn rev(State(st): State<AppState>, _auth: Auth) -> Result<Json<Value>, ApiError> {
    let rev: i64 = sqlx::query_scalar("SELECT COALESCE(max(seq), 0) FROM library").fetch_one(&st.db).await?;
    Ok(Json(json!({"rev": rev})))
}

/// `GET /v1/library/marks` (everyone) -> `{marks: [{id, name}]}`: which of the takes the caller can open in a project
/// (their own, and those of the projects they are in) are in the library now, with the clip's name. The app marks
/// those takes "in the library".
pub async fn marks(State(st): State<AppState>, auth: Auth) -> Result<Json<Value>, ApiError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT g.id, l.name FROM library l JOIN generations g ON g.id = l.generation_id
          WHERE l.removed_at IS NULL
            AND (g.user_id = $1 OR EXISTS (SELECT 1 FROM project_members pm WHERE pm.project_id = g.project_id AND pm.user_id = $1))
          ORDER BY l.id DESC",
    )
    .bind(auth.user_id)
    .fetch_all(&st.db)
    .await?;
    let marks: Vec<Value> = rows.into_iter().map(|(id, name)| json!({"id": id.to_string(), "name": name})).collect();
    Ok(Json(json!({"marks": marks})))
}

/// The take a save or a take-out names.
struct Take {
    id: Uuid,
    short: String,
    state: i16,
    maker: Uuid,
    maker_name: String,
}

/// The take with the id or the short id `text`, for someone who may save it or take it out: its maker, a manager or
/// an admin. Someone who can see the take but may not (a member of its project, or anyone once it is in the library)
/// gets 403 `not_yours` with `sentence`; for anyone else it is the same 404 as no take at all.
async fn take_for(db: impl sqlx::PgExecutor<'_>, text: &str, auth: &Auth, doing: &str) -> Result<Take, ApiError> {
    let row: Option<(Uuid, String, i16, Uuid, String, bool)> = sqlx::query_as(
        "SELECT g.id, g.short_id, g.state, g.user_id, u.name,
                EXISTS (SELECT 1 FROM project_members pm WHERE pm.project_id = g.project_id AND pm.user_id = $2)
                 OR EXISTS (SELECT 1 FROM library l WHERE l.generation_id = g.id AND l.removed_at IS NULL)
           FROM generations g JOIN users u ON u.id = g.user_id
          WHERE g.id::text = lower($1) OR g.short_id = lower($1)",
    )
    .bind(text.trim())
    .bind(auth.user_id)
    .fetch_optional(db)
    .await?;
    let (id, short, state, maker, maker_name, visible) = row.ok_or_else(ApiError::not_found)?;
    if maker == auth.user_id || auth.role >= Role::Manager {
        return Ok(Take { id, short, state, maker, maker_name });
    }
    if visible {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "not_yours", format!("Only {maker_name}, who made it, or a manager can {doing}.")));
    }
    Err(ApiError::not_found())
}

/// The clip of the take `id` as `list` gives it; `None` when the take is not in the library.
async fn clip_of(st: &AppState, id: Uuid, auth: &Auth) -> Result<Option<Value>, ApiError> {
    let row: Option<ClipRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CLIP_COLUMNS} FROM {CLIP_FROM} WHERE l.generation_id = $1 AND l.removed_at IS NULL"
    )))
    .bind(id)
    .fetch_optional(&st.db)
    .await?;
    Ok(row.map(|r| clip_json(r, auth)))
}

/// `PUT /v1/library/{id}` with `{name}` (the take's maker, a manager or an admin; the take's id or short id): saves a
/// finished take to the library, or gives a clip that is already there a new name -> `{clip}`. The name is optional,
/// at most 120 characters. Saving the same take with the same name again changes nothing. Audit `library_saved` or
/// `library_renamed`, naming who did it.
pub async fn save(State(st): State<AppState>, auth: Auth, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let fields = object_body(&body)?;
    let name: String = fields.get("name").and_then(Value::as_str).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > NAME_MAX {
        return Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "name_too_long", format!("A name can be {NAME_MAX} characters at most.")));
    }
    let mut tx = st.db.begin().await?;
    // a library row gets its `seq` from the trigger: the seq lock first, as every writer of a `seq` takes it
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    let take = take_for(&mut *tx, &id, &auth, "save this to the library").await?;
    if take.state != 2 {
        return Err(ApiError::new(StatusCode::CONFLICT, "not_ready", "Only a finished take can be saved to the library."));
    }
    let there: Option<(i64, String)> = sqlx::query_as("SELECT id, name FROM library WHERE generation_id = $1 AND removed_at IS NULL FOR UPDATE")
        .bind(take.id)
        .fetch_optional(&mut *tx)
        .await?;
    let done: Option<(&str, Value)> = match there {
        Some((_, old)) if old == name => None,
        Some((n, old)) => {
            sqlx::query("UPDATE library SET name = $2 WHERE id = $1").bind(n).bind(&name).execute(&mut *tx).await?;
            Some(("library_renamed", json!({"clip": n, "short": take.short, "from": old, "name": name})))
        }
        None => {
            let n: i64 = sqlx::query_scalar("INSERT INTO library (generation_id, name, saved_by) VALUES ($1, $2, $3) RETURNING id")
                .bind(take.id)
                .bind(&name)
                .bind(auth.user_id)
                .fetch_one(&mut *tx)
                .await?;
            Some(("library_saved", json!({"clip": n, "short": take.short, "name": name, "made_by": take.maker.to_string(), "maker": take.maker_name})))
        }
    };
    tx.commit().await?;
    if let Some((action, detail)) = done {
        audit_by(&st.db, &auth, action, &take.id.to_string(), detail).await;
    }
    Ok(Json(json!({"clip": clip_of(&st, take.id, &auth).await?})))
}

/// `DELETE /v1/library/{id}` (the take's maker, a manager or an admin; the take's id or short id): takes the clip out
/// of the library -> `{id, short, in_library: false}`. It leaves everyone's Library; nothing is erased, the take stays
/// in its project and in the managers' history, and the library row stays, marked with who took it out and when.
/// Taking out a take that is not in the library changes nothing. Audit `library_removed`, naming who did it.
pub async fn remove(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let mut tx = st.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(SEQ_LOCK).execute(&mut *tx).await?;
    let take = take_for(&mut *tx, &id, &auth, "take this out of the library").await?;
    let was: Option<(i64, String)> = sqlx::query_as(
        "UPDATE library SET removed_at = now(), removed_by = $2 WHERE generation_id = $1 AND removed_at IS NULL RETURNING id, name",
    )
    .bind(take.id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Some((n, name)) = was {
        audit_by(
            &st.db,
            &auth,
            "library_removed",
            &take.id.to_string(),
            json!({"clip": n, "short": take.short, "name": name, "made_by": take.maker.to_string(), "maker": take.maker_name}),
        )
        .await;
    }
    Ok(Json(json!({"id": take.id.to_string(), "short": take.short, "in_library": false})))
}
