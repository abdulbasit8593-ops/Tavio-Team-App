//! Reference files (pictures, clips and sounds an editor attaches to a request). Since making moved to the laptop
//! (docs/v2/LAPTOP.md) the file itself stays in the store of the laptop that added it: the server keeps what it is told
//! about it (its type, size, width, height and length, found by the file's content hash) and a small picture of it.
//! No route takes or gives a full reference file any more. A reference that was uploaded whole before that keeps its
//! row, its file on the disk and its pictures; nothing is removed.
//!
//! The facts are the laptop's own word (the server cannot look at a file it does not have). They decide what a request
//! is held at, so the first word about a file stays: only the person who first told of it can tell again.

use std::path::Path as FsPath;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use serde::Deserialize;
use takes_core::types::{picture_type, ref_ext, Hash128, MediaKind, RefKind};
use takes_core::wire::RefFactsBody;
use uuid::Uuid;

use crate::auth::{Auth, Role};
use crate::error::ApiError;
use crate::http::work::small_picture;
use crate::AppState;

/// The facts of a reference are a few hundred bytes; a body past this is a file, which the server does not take.
const FACTS_MAX: usize = 64 * 1024;
/// The largest file a provider takes is far below this; a claimed size above it is not believed.
const BYTES_MAX: i64 = 4 * 1024 * 1024 * 1024;
const SIDE_MAX: u32 = 32_768;
/// A day, in milliseconds: no reference clip is longer.
const DURATION_MAX: u32 = 24 * 60 * 60 * 1000;

fn bad_file() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_file", "That file cannot be used here.")
}

/// 422 `file_not_taken`: something sent a whole file (an older app, the command line).
fn file_not_taken() -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "file_not_taken",
        "Reference files stay on your laptop now; the server does not take them. Open Tavio Generator on your laptop and send it from there.",
    )
}

/// The hash in a path, which is only ever used as a file name once it is exactly 32 characters of 0-9a-f.
/// Anything else cannot name a stored file: 404.
fn parse_hash(text: &str) -> Result<Hash128, ApiError> {
    Hash128::from_hex(text).ok_or_else(ApiError::not_found)
}

/// Deletes what an upload or a download that was cut short by a crash left behind (from before making moved to the
/// laptop; nothing writes there any more). Called once, before the server listens.
pub fn sweep_tmp(media_dir: &FsPath) {
    let Ok(entries) = std::fs::read_dir(media_dir.join("tmp")) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Gives `user` the use of the reference the server knows under `hash`. `None` when it knows no such file.
async fn grant(st: &AppState, user: Uuid, hash: Hash128) -> Result<Option<Uuid>, ApiError> {
    let row: Option<(Uuid, String)> = sqlx::query_as("SELECT id, ext FROM ref_files WHERE hash = $1").bind(&hash.0[..]).fetch_optional(&st.db).await?;
    let Some((id, ext)) = row else { return Ok(None) };
    if ref_ext(&ext).is_none() {
        return Ok(None);
    }
    sqlx::query("INSERT INTO ref_uploads (ref_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING").bind(id).bind(user).execute(&st.db).await?;
    Ok(Some(id))
}

/// `POST /v1/refs/{hash}/claim`: the caller says they have this file, and the server already knows it (its facts
/// were told before, by this person or by someone else) -> 204. 404 when it does not: the app then tells the facts.
pub async fn claim(State(st): State<AppState>, auth: Auth, Path(hash): Path<String>) -> Result<StatusCode, ApiError> {
    let hash = parse_hash(&hash)?;
    grant(&st, auth.user_id, hash).await?.ok_or_else(ApiError::not_found)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PutQuery {
    ext: Option<String>,
}

/// The file's type: the body's `ext`, else the query's (as older apps sent it), else the end of the name. Lower case,
/// one of `ref_ext`.
fn ext_of(facts: &RefFactsBody, query: &PutQuery) -> Option<String> {
    let named = facts.name.rsplit_once('.').map(|(_, e)| e.to_string());
    [facts.ext.clone(), query.ext.clone(), named]
        .into_iter()
        .flatten()
        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
        .find(|e| ref_ext(e).is_some())
}

/// `PUT /v1/refs/{hash}` with the facts as JSON `{name, ext?, kind, bytes, width?, height?, duration_ms?}` -> 201 (the
/// server learned of the file) or 200 (it knew it already). The file itself stays on the laptop; `hash` is its
/// content hash, which the server takes on trust. `kind` (`image`, `video`, `audio`) must be the kind of the file's
/// type; a picture has no length and a sound no size. The first word about a file stays: when the server knows the
/// hash already, the caller is given the use of it (as `claim`), and the facts are written again only for the person
/// who first told of it. A body that is not these facts (a whole file, from an older app or the command line) is
/// 422 `file_not_taken` with a sentence that says where making happens now.
pub async fn put(State(st): State<AppState>, auth: Auth, Path(hash): Path<String>, Query(q): Query<PutQuery>, body: Body) -> Result<StatusCode, ApiError> {
    let hash = parse_hash(&hash)?;
    // read at most what the facts can be: a larger body is a file
    let mut bytes: Vec<u8> = Vec::new();
    let mut body = body;
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else { return Err(file_not_taken()) };
        let Ok(data) = frame.into_data() else { continue };
        if bytes.len() + data.len() > FACTS_MAX {
            return Err(file_not_taken());
        }
        bytes.extend_from_slice(&data);
    }
    let facts: RefFactsBody = serde_json::from_slice(&bytes).map_err(|_| file_not_taken())?;
    let ext = ext_of(&facts, &q).ok_or_else(bad_file)?;
    let (kind, _) = ref_ext(&ext).ok_or_else(bad_file)?;
    if facts.kind.trim() != kind.as_str() || facts.bytes <= 0 || facts.bytes > BYTES_MAX {
        return Err(bad_file());
    }
    let side = |n: Option<u32>| n.unwrap_or(0).min(SIDE_MAX) as i32;
    let (mut width, mut height, mut duration_ms) = (side(facts.width), side(facts.height), facts.duration_ms.unwrap_or(0).min(DURATION_MAX) as i32);
    match kind {
        RefKind::Image => duration_ms = 0,
        RefKind::Audio => (width, height) = (0, 0),
        RefKind::Video => {}
    }
    // a second word about the same file at the same moment lands on the same row; only its first teller changes it
    let (id, new): (Uuid, bool) = sqlx::query_as(
        "INSERT INTO ref_files (hash, kind, ext, bytes, width, height, duration_ms, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (hash) DO UPDATE SET
           kind = CASE WHEN ref_files.created_by = $8 THEN EXCLUDED.kind ELSE ref_files.kind END,
           ext = CASE WHEN ref_files.created_by = $8 THEN EXCLUDED.ext ELSE ref_files.ext END,
           bytes = CASE WHEN ref_files.created_by = $8 THEN EXCLUDED.bytes ELSE ref_files.bytes END,
           width = CASE WHEN ref_files.created_by = $8 THEN EXCLUDED.width ELSE ref_files.width END,
           height = CASE WHEN ref_files.created_by = $8 THEN EXCLUDED.height ELSE ref_files.height END,
           duration_ms = CASE WHEN ref_files.created_by = $8 THEN EXCLUDED.duration_ms ELSE ref_files.duration_ms END
         RETURNING id, (xmax = 0)",
    )
    .bind(&hash.0[..])
    .bind(kind.as_str())
    .bind(&ext)
    .bind(facts.bytes)
    .bind(width)
    .bind(height)
    .bind(duration_ms)
    .bind(auth.user_id)
    .fetch_one(&st.db)
    .await?;
    sqlx::query("INSERT INTO ref_uploads (ref_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING").bind(id).bind(auth.user_id).execute(&st.db).await?;
    Ok(if new { StatusCode::CREATED } else { StatusCode::OK })
}

/// `PUT /v1/refs/{hash}/preview` (the body is a small WebP: the thumbnail the app makes of a picture, or one frame of
/// a video; a sound has none) -> 204. For someone who told of the file or claimed it. The picture is kept in the media
/// folder where posters are, under its own content hash, and becomes the reference's thumbnail (`thumb` in a
/// generation's references, `GET /v1/media/poster/<hex>`) and its picture for managers and teammates
/// (`GET /v1/refs/{id}/preview`). A reference that already has a picture keeps it unless its first teller sends
/// another. 404 for a file the server does not know or the caller has no use of.
pub async fn put_preview(State(st): State<AppState>, auth: Auth, Path(hash): Path<String>, body: Bytes) -> Result<StatusCode, ApiError> {
    let hash = parse_hash(hash.trim())?;
    let row: Option<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT f.id, f.created_by, f.thumb_hash IS NOT NULL FROM ref_files f
          WHERE f.hash = $1 AND EXISTS (SELECT 1 FROM ref_uploads u WHERE u.ref_id = f.id AND u.user_id = $2)",
    )
    .bind(&hash.0[..])
    .bind(auth.user_id)
    .fetch_optional(&st.db)
    .await?;
    let (id, teller, has_one) = row.ok_or_else(ApiError::not_found)?;
    small_picture(&body)?;
    if has_one && teller != Some(auth.user_id) {
        return Ok(StatusCode::NO_CONTENT);
    }
    let thumb = st.store.put_bytes(MediaKind::Poster, &body).map_err(io_error)?;
    let hex = thumb.to_hex();
    sqlx::query("UPDATE ref_files SET thumb_hash = $2, preview_path = $3, preview_bytes = $4 WHERE id = $1")
        .bind(id)
        .bind(&thumb.0[..])
        .bind(format!("poster/{}/{hex}.webp", &hex[..2]))
        .bind(i32::try_from(body.len()).unwrap_or(i32::MAX))
        .execute(&st.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/refs/{id}/preview`: the reference's small picture. `{id}` is the reference's id, or its content hash (32
/// hex characters, as the app names files). For someone who told of the file or claimed it, or has a request of their
/// own that uses it, or is in a project with a request that uses it, and for managers and admins (any reference). It
/// is the picture the laptop sent (a WebP), or, for a reference from before making moved to the laptop, the picture
/// the server made then (a JPEG) or its thumbnail; `Content-Type` says which. Everyone else, a sound, and a
/// reference without a picture: the same 404. Nothing is made here any more.
pub async fn preview(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Response, ApiError> {
    let id = id.trim();
    let by_hash = Hash128::from_hex(id);
    let by_id: Option<Uuid> = if by_hash.is_some() { None } else { Some(id.parse().map_err(|_| ApiError::not_found())?) };
    let row: Option<(Vec<u8>, Option<String>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT f.hash, f.preview_path, f.thumb_hash FROM ref_files f
          WHERE (f.id = $1 OR f.hash = $2)
            AND ($4 OR EXISTS (SELECT 1 FROM ref_uploads u WHERE u.ref_id = f.id AND u.user_id = $3)
                    OR EXISTS (SELECT 1 FROM generation_refs r JOIN generations g ON g.id = r.generation_id
                                WHERE r.ref_id = f.id
                                  AND (g.user_id = $3
                                    OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = g.project_id AND m.user_id = $3))))",
    )
    .bind(by_id)
    .bind(by_hash.map(|h| h.0.to_vec()))
    .bind(auth.user_id)
    .bind(auth.role >= Role::Manager)
    .fetch_optional(&st.db)
    .await?;
    let (hash, known, thumb) = row.ok_or_else(ApiError::not_found)?;
    let hash = <[u8; 16]>::try_from(hash.as_slice()).map(Hash128).map_err(|_| ApiError::not_found())?;
    // the picture on record (the laptop's, or the one the server made of an uploaded file), else the old thumbnail
    let mut places = Vec::new();
    if let Some(place) = known.as_deref().filter(|p| stored_place(p)) {
        places.push(st.cfg.media_dir.join(place));
    }
    places.push(st.store.ref_preview_path(hash));
    if let Some(t) = thumb.as_deref().and_then(|t| <[u8; 16]>::try_from(t).ok()).map(Hash128) {
        places.push(st.store.path(MediaKind::Poster, t));
    }
    let mut found = None;
    for place in places {
        if let Ok(bytes) = tokio::fs::read(&place).await {
            found = Some(bytes);
            break;
        }
    }
    let bytes = found.ok_or_else(ApiError::not_found)?;
    let (_, content_type) = picture_type(&bytes).ok_or_else(ApiError::not_found)?;
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, bytes.len())
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "private, max-age=31536000, immutable")
        .body(Body::from(bytes))
        .map_err(|_| ApiError::internal())
}

/// A place the server itself wrote for a reference's picture: `refpreview/<2 hex>/<32 hex>.jpg` or
/// `poster/<2 hex>/<32 hex>.webp`, and nothing else (it becomes a path under the media folder).
fn stored_place(place: &str) -> bool {
    let mut parts = place.split('/');
    let (Some(dir), Some(shard), Some(file), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return false };
    let ext = match dir {
        "refpreview" => "jpg",
        "poster" => "webp",
        _ => return false,
    };
    let Some((hex, got)) = file.split_once('.') else { return false };
    got == ext && Hash128::from_hex(hex).is_some() && shard.len() == 2 && hex.starts_with(shard)
}

fn io_error(e: std::io::Error) -> ApiError {
    tracing::error!("file error: {e}");
    ApiError::internal()
}
