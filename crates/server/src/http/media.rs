//! Since making moved to the laptop (docs/v2/LAPTOP.md) the server has only the small picture (the poster) of a take:
//! its full file is on its maker's laptop. So of a take made that way `GET /v1/media/poster/<hex>` answers as ever, and
//! its original, a hover preview, a playable copy, a picture to look at and a last frame answer 404: the server never
//! had them (a view says where the full file is). A take from before that, whose files are in the media folder, is
//! served as it always was. Nothing here was removed from a disk.
//!
//! Serving results back to the editor they belong to: posters, hover previews, proxies and pictures by content hash,
//! and the original of a finished generation (a video's MP4, or a picture as the provider made it). Whatever the reason a file is not handed over (not theirs, no such hash, a
//! row whose file is gone from the disk) the answer is the same 404, so a hash's existence is never told. Managers and
//! admins see everyone's posters, previews and proxies (`GET /v1/media/...`). The people a project is shared with get
//! what its maker gets of every generation in it: those files, and the original (it is on this server, or in the
//! archive behind it). A manager who is not in the project still gets no original. A take that is in the team's library
//! (`library.rs`) is everyone's to look at and to use: its poster, preview, playable copy, picture and original are
//! handed to every signed-in person of the team for as long as it is in the library.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use takes_core::types::{original_type, Hash128, MediaKind};
use uuid::Uuid;

use crate::auth::{Auth, Role};
use crate::drive::archive::OriginalError;
use crate::error::ApiError;
use crate::{drive, worker, AppState};

/// A 200 with the headers every media answer carries.
fn headers(len: u64, content_type: &'static str) -> axum::http::response::Builder {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, len)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
}

/// The file streamed in chunks, never read into memory as a whole.
fn body(file: tokio::fs::File) -> Body {
    Body::from_stream(tokio_util::io::ReaderStream::new(file))
}

/// `GET /v1/media/{kind}/{hex}`. `kind` is looked up in the fixed list and `hex` must be exactly 32 lower-case hex
/// characters, so nothing from the path is ever used as a piece of a file path.
pub async fn get(State(st): State<AppState>, auth: Auth, Path((kind, hex)): Path<(String, String)>) -> Result<Response, ApiError> {
    let kind = MediaKind::parse(&kind).ok_or_else(ApiError::not_found)?;
    let hash = Hash128::from_hex(&hex).ok_or_else(ApiError::not_found)?;
    // The file is opened before the access is decided, so "not yours" costs the same as "yours" and a missing file
    // looks the same as both.
    let opened = tokio::fs::File::open(st.store.path(kind, hash)).await;
    // One query decides access: an output of that kind and hash of a generation of the caller's or of a project the
    // caller is in (a shared project), or, for a poster, the thumbnail of a reference the caller uploaded or claimed
    // or that such a generation uses. A manager or an admin sees everyone's work: any generation's output of that
    // kind and hash, and any reference's thumbnail. An output of a take that is in the team's library is everyone's.
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM outputs o JOIN generations g ON g.id = o.generation_id
                         WHERE o.kind = $1 AND o.hash = $2
                           AND (g.user_id = $3 OR $4
                             OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = g.project_id AND m.user_id = $3)
                             OR EXISTS (SELECT 1 FROM library l WHERE l.generation_id = g.id AND l.removed_at IS NULL)))
             OR ($1 = 'poster' AND EXISTS (
                  SELECT 1 FROM ref_files f
                   WHERE f.thumb_hash = $2
                     AND ($4 OR EXISTS (SELECT 1 FROM ref_uploads u WHERE u.ref_id = f.id AND u.user_id = $3)
                       OR EXISTS (SELECT 1 FROM generation_refs r JOIN generations g ON g.id = r.generation_id
                                   WHERE r.ref_id = f.id
                                     AND (g.user_id = $3
                                       OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = g.project_id AND m.user_id = $3))))))",
    )
    .bind(kind.dir())
    .bind(&hash.0[..])
    .bind(auth.user_id)
    .bind(auth.role >= Role::Manager)
    .fetch_one(&st.db)
    .await?;
    if !allowed {
        return Err(ApiError::not_found());
    }
    let file = opened.map_err(|e| {
        tracing::error!("{} {} has a row but no readable file: {e}", kind.dir(), hash.to_hex());
        ApiError::not_found()
    })?;
    let len = file.metadata().await.map_err(|_| ApiError::not_found())?.len();
    headers(len, kind.content_type())
        .header(header::CACHE_CONTROL, "private, max-age=31536000, immutable")
        .body(body(file))
        .map_err(|_| ApiError::internal())
}

/// `GET /v1/generations/{id}/original`: the provider's main result (`original`, ord 0; extra files sit beside it at
/// higher ords) for the generation's owner, and for the members of its project, once it is done: a video's MP4, or a picture as the provider made it (a
/// PNG, JPEG or WebP, told by `Content-Type`). The file name offered is the server-made short id with the file's own
/// extension. When the server's copy is gone (removed `archive_keep_days` after its verified Drive upload) the file
/// streams from Drive, with the same owner check and the same headers; the answer never names Drive's file or link. A
/// copy Drive says does not exist (deleted there) answers 410 `original_gone`; any other Drive failure 503
/// `archive_unavailable`.
pub async fn original(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Response, ApiError> {
    let id: Uuid = id.parse().map_err(|_| ApiError::not_found())?;
    // an original that is on its maker's laptop (`place`) is not an output this server can give: no row is joined
    let row: Option<(i16, String, Option<String>, Option<String>, i64)> = sqlx::query_as(
        "SELECT g.state, g.short_id, o.path, CASE WHEN o.archived_at IS NOT NULL THEN o.drive_id END, COALESCE(o.bytes, 0)
           FROM generations g
           LEFT JOIN outputs o ON o.generation_id = g.id AND o.kind = 'original' AND o.ord = 0 AND o.place IS NULL
          WHERE g.id = $1
            AND (g.user_id = $2 OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = g.project_id AND m.user_id = $2)
              OR EXISTS (SELECT 1 FROM library l WHERE l.generation_id = g.id AND l.removed_at IS NULL))",
    )
    .bind(id)
    .bind(auth.user_id)
    .fetch_optional(&st.db)
    .await?;
    let (state, short_id, stored, archived_copy, bytes) = row.ok_or_else(ApiError::not_found)?;
    if state != 2 {
        return Err(ApiError::new(StatusCode::CONFLICT, "not_ready", "This video is not finished yet."));
    }
    let stored = stored.ok_or_else(ApiError::not_found)?;
    // the place the processing step wrote: its extension is the file's type
    let (ext, media_type) = original_type(worker::stored_ext(&stored));
    let disposition = format!("attachment; filename=\"{short_id}.{ext}\"");
    let opened = tokio::fs::File::open(st.cfg.media_dir.join(&stored)).await;
    let file = match (opened, archived_copy) {
        (Ok(file), _) => file,
        (Err(e), Some(file_id)) if e.kind() == std::io::ErrorKind::NotFound => {
            let r = drive::archive::original_from_drive(&st, id, &file_id).await.map_err(|e| match e {
                OriginalError::Gone(words) => {
                    tracing::warn!("generation {id}: the original is gone from the server and its archive copy was deleted in Drive ({words})");
                    ApiError::new(StatusCode::GONE, "original_gone", "The original of this video was deleted from the archive.")
                }
                OriginalError::Unavailable(words) => {
                    tracing::error!("generation {id}: the original is only in Drive and could not be fetched: {words}");
                    ApiError::new(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "archive_unavailable",
                        "This video is kept in the archive, which cannot be reached right now. Try again in a few minutes.",
                    )
                }
            })?;
            let len = r.content_length().unwrap_or(u64::try_from(bytes).unwrap_or(0));
            return headers(len, media_type)
                .header(header::CONTENT_DISPOSITION, disposition)
                .body(Body::from_stream(r.bytes_stream()))
                .map_err(|_| ApiError::internal());
        }
        (Err(e), _) => {
            tracing::error!("generation {id} is done but its original cannot be read: {e}");
            return Err(ApiError::not_found());
        }
    };
    let len = file.metadata().await.map_err(|_| ApiError::not_found())?.len();
    headers(len, media_type)
        .header(header::CONTENT_DISPOSITION, disposition)
        .body(body(file))
        .map_err(|_| ApiError::internal())
}

/// `GET /v1/generations/{id}/last-frame`: the JPEG kept as the video's `last_frame` output (ord 0), for the owner and
/// the members of its project once the video is done. Anyone else's video, or one without a last frame, is a 404.
pub async fn last_frame(State(st): State<AppState>, auth: Auth, Path(id): Path<String>) -> Result<Response, ApiError> {
    let id: Uuid = id.parse().map_err(|_| ApiError::not_found())?;
    let row: Option<(i16, bool)> = sqlx::query_as(
        "SELECT g.state,
                EXISTS (SELECT 1 FROM outputs o WHERE o.generation_id = g.id AND o.kind = 'last_frame' AND o.ord = 0 AND o.place IS NULL)
           FROM generations g
          WHERE g.id = $1
            AND (g.user_id = $2 OR EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = g.project_id AND m.user_id = $2))",
    )
    .bind(id)
    .bind(auth.user_id)
    .fetch_optional(&st.db)
    .await?;
    let (state, has) = row.ok_or_else(ApiError::not_found)?;
    if state != 2 {
        return Err(ApiError::new(StatusCode::CONFLICT, "not_ready", "This video is not finished yet."));
    }
    if !has {
        return Err(ApiError::not_found());
    }
    let file = tokio::fs::File::open(worker::last_frame_path(&st.cfg.media_dir, id, 0)).await.map_err(|e| {
        tracing::error!("generation {id} is done but its last frame cannot be read: {e}");
        ApiError::not_found()
    })?;
    let len = file.metadata().await.map_err(|_| ApiError::not_found())?.len();
    headers(len, "image/jpeg").body(body(file)).map_err(|_| ApiError::internal())
}
