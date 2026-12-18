//! The Revana shape, as its documents describe it (https://revana.si/openapi.json, read 2026-11-12): real status
//! codes, `Authorization: Bearer`, an `Idempotency-Key` on create (202 new, 200 a replay, 409 another body), error
//! bodies `{"error": {"code", "message", "request_id"}}`, Generation objects without a progress, uploads in two steps
//! (a ticket, then a PUT to the file host), a content route that redirects, the quote and the balance.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::jobs::{first_model, now_ms, rfc3339, tagged, unknown_field, Created, Family, Phase, Steer, View, INSIDE_URL};
use crate::Ctx;

/// Upload limits (R1): picture 30 MB, video 50 MB, sound 15 MB.
const IMAGE_MAX: u64 = 30_000_000;
const VIDEO_MAX: u64 = 50_000_000;
const AUDIO_MAX: u64 = 15_000_000;
/// The stand-in account's money: 100 USD (100 credits = 1 USD).
const BALANCE_USD: f64 = 100.0;

pub(crate) fn routes() -> Router<Arc<Ctx>> {
    Router::new()
        .route("/v1/uploads", post(upload_ticket))
        .route("/v1/generations", post(create))
        .route("/v1/generations/quote", post(quote))
        .route("/v1/generations/{id}", get(status))
        .route("/v1/generations/{id}/content", get(content))
        .route("/v1/balance", get(balance))
        .route("/v1/models", get(models))
}

fn error(ctx: &Ctx, status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": {"code": code, "message": message, "request_id": ctx.jobs.request_id()}}))).into_response()
}

fn with_retry_after(mut r: Response) -> Response {
    r.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    r
}

fn unauthorized(ctx: &Ctx) -> Response {
    error(ctx, StatusCode::UNAUTHORIZED, "unauthorized", "Missing or invalid API key.")
}

fn parse(ctx: &Ctx, body: &[u8]) -> Result<Value, Response> {
    serde_json::from_slice(body).map_err(|_| error(ctx, StatusCode::BAD_REQUEST, "invalid_request", "The body is not JSON."))
}

/// The fields beside `input` a create or quote body may have.
const BODY_FIELDS: [&str; 5] = ["model", "input", "task", "max_cost_usd", "max_wait_s"];
/// Seedance 2.5's own input shape.
const SEEDANCE_FIELDS: [&str; 11] =
    ["prompt", "resolution", "duration", "aspect_ratio", "audio", "image_url", "end_image_url", "image_urls", "video_url", "video_urls", "audio_urls"];
/// The one generic input shape every other model takes: no list of reference videos and no reference sounds.
const GENERIC_FIELDS: [&str; 12] =
    ["prompt", "resolution", "duration", "aspect_ratio", "audio", "image_url", "end_image_url", "image_urls", "video_url", "negative_prompt", "seed", "num_images"];
/// The generic shape as a model of the list takes it (Revana's `ModelInput`): also one sound and a quality.
const LISTED_FIELDS: [&str; 15] = [
    "prompt", "resolution", "duration", "aspect_ratio", "audio", "image_url", "end_image_url", "image_urls", "video_url", "negative_prompt", "seed", "num_images", "n",
    "audio_url", "quality",
];

/// Why Revana would refuse the body before making a generation (`docs/v2/providers.md`, sections 4 to 7): a model it
/// does not have (422 `model_not_available`), a field the model's shape does not have, or a value its model data does
/// not list (422 `invalid_input`). `None` when the body is fine. A body that names no model is read as Seedance 2.5,
/// the one model the stand-in played at first.
fn body_problem(ctx: &Ctx, v: &Value) -> Option<(&'static str, String)> {
    let model = v["model"].as_str().unwrap_or("");
    let input = &v["input"];
    let family = match model {
        "" => Family::Seedance,
        m if first_model(m) => Family::of(model)?,
        // any other video or picture model of the list: the generic shape, and the values the list names
        _ => return listed_problem(ctx, model, v),
    };
    if let Some(field) = unknown_field(v, &BODY_FIELDS) {
        return Some(("invalid_input", format!("Unknown field {field}.")));
    }
    let fields: &[&str] = if family == Family::Seedance { &SEEDANCE_FIELDS } else { &GENERIC_FIELDS };
    if let Some(field) = unknown_field(input, fields) {
        return Some(("invalid_input", format!("Unknown input field {field}.")));
    }
    let ratio = input["aspect_ratio"].as_str().unwrap_or("");
    let size = input["resolution"].as_str().unwrap_or("");
    let bad = match family {
        Family::Kling => !matches!(ratio, "" | "16:9" | "9:16" | "1:1" | "21:9") || !matches!(size, "" | "720p" | "1080p" | "4K"),
        Family::NanoBanana => ratio == "auto" || !matches!(size, "" | "1K" | "2K" | "4K"),
        Family::Seedream => ratio == "auto" || !matches!(size, "" | "1K" | "1.5K" | "2K"),
        Family::Seedance => false,
    };
    bad.then(|| ("invalid_input", "A value is not one this model takes.".to_string()))
}

/// `body_problem` for a model of the list that is not one of the first four: 422 `model_not_available` when the list
/// has no such video or picture model; else a field the generic shape does not have, a prompt an upscaler does not
/// take, or a size, shape or length the model's entry does not list (422 `invalid_input`, as Revana answers them).
fn listed_problem(ctx: &Ctx, model: &str, v: &Value) -> Option<(&'static str, String)> {
    if ctx.jobs.listed(model).is_none() {
        return Some(("model_not_available", format!("The model {model} is not available.")));
    }
    let input = &v["input"];
    if let Some(field) = unknown_field(v, &BODY_FIELDS) {
        return Some(("invalid_input", format!("Unknown field {field}.")));
    }
    if let Some(field) = unknown_field(input, &LISTED_FIELDS) {
        return Some(("invalid_input", format!("Unknown input field {field}.")));
    }
    let entry = ctx.catalogue["data"].as_array().and_then(|l| l.iter().find(|e| e["id"].as_str() == Some(model)))?;
    let options = &entry["options"];
    let one_of = |field: &str, list: &str| -> bool {
        match (input[field].as_str(), options[list].as_array()) {
            (Some(asked), Some(listed)) => listed.iter().any(|x| x.as_str() == Some(asked)),
            (Some(_), None) => false,
            (None, _) => true,
        }
    };
    if !one_of("resolution", "resolutions") || !one_of("aspect_ratio", "aspect_ratios") || !one_of("quality", "qualities") {
        return Some(("invalid_input", "A value is not one this model takes.".to_string()));
    }
    if let Some(seconds) = input["duration"].as_i64() {
        let fits = match &options["durations"] {
            Value::Array(list) => list.iter().any(|x| x.as_i64() == Some(seconds)),
            Value::Object(range) => range.get("min").and_then(Value::as_i64).is_none_or(|lo| seconds >= lo) && range.get("max").and_then(Value::as_i64).is_none_or(|hi| seconds <= hi),
            _ => false,
        };
        if !fits {
            return Some(("invalid_input", format!("No route for {model} can take this input (duration {seconds} unsupported).")));
        }
    }
    let upscaler = entry["tasks"].as_array().is_some_and(|t| t.len() == 1 && t[0].as_str() == Some("upscale"));
    if upscaler && input.get("prompt").is_some() {
        return Some(("invalid_input", format!("No route for {model} can take this input (cannot take prompt).")));
    }
    None
}

/// `GET /v1/models`: the list of models (Revana answers it with or without a key).
async fn models(State(ctx): State<Arc<Ctx>>) -> Response {
    Json(ctx.catalogue.clone()).into_response()
}

/// A Generation object as R2 describes it. No `progress`: Revana has none.
fn generation(ctx: &Ctx, id: &str, v: &View) -> Value {
    let (status, output, cost, err) = match v.phase {
        Phase::Queued(_) => ("queued", Value::Null, Value::Null, Value::Null),
        Phase::Running(_) => ("running", Value::Null, Value::Null, Value::Null),
        Phase::Succeeded => {
            let url = if v.steer == Steer::Inside { INSIDE_URL.to_string() } else { format!("{}/v1/generations/{id}/content", ctx.api) };
            let s = &ctx.samples[v.sample];
            // a picture has a size and nothing else
            let output = if v.picture {
                json!({"urls": [url], "width": s.width, "height": s.height})
            } else {
                json!({"urls": [url], "duration_s": v.seconds, "width": s.width, "height": s.height, "has_audio": v.audio})
            };
            ("succeeded", output, json!(v.cost), Value::Null)
        }
        Phase::Failed(steer) => {
            let err = match steer {
                Steer::Fail => json!({"code": "content_policy", "message": "The input may show a real person.", "retryable": false, "reason": "real_person"}),
                Steer::Refuse => json!({"code": "content_policy", "message": "The input may be under copyright.", "retryable": false, "reason": "copyright"}),
                Steer::LateBusy => json!({"code": "model_busy", "message": "The model is busy. Try again later.", "retryable": true}),
                _ => json!({"code": "processing_failed", "message": "The generation could not be processed.", "retryable": false}),
            };
            // failed generations are not charged (R1)
            ("failed", Value::Null, json!(0.0), err)
        }
    };
    json!({
        "id": id,
        "object": "generation",
        "model": v.model,
        "status": status,
        "output": output,
        "quoted_usd": v.cost,
        // one route only: what is held is what is quoted
        "reserved_usd": v.cost,
        "cost_usd": cost,
        "attempts": if matches!(v.phase, Phase::Queued(_)) { 0 } else { 1 },
        "error": err,
        "created_at": rfc3339(v.created_ms),
        "completed_at": v.completed_ms.map_or(Value::Null, |ms| json!(rfc3339(ms))),
    })
}

async fn upload_ticket(State(ctx): State<Arc<Ctx>>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized(&ctx);
    }
    let v = match parse(&ctx, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(content_type) = v.get("content_type").and_then(Value::as_str).map(str::to_string) else {
        return error(&ctx, StatusCode::BAD_REQUEST, "invalid_request", "content_type is required.");
    };
    let Some(bytes) = v.get("bytes").and_then(Value::as_u64).filter(|b| *b >= 1) else {
        return error(&ctx, StatusCode::BAD_REQUEST, "invalid_request", "bytes must be at least 1.");
    };
    let limit = match content_type.split('/').next().unwrap_or("") {
        "image" => IMAGE_MAX,
        "video" => VIDEO_MAX,
        "audio" => AUDIO_MAX,
        _ => return error(&ctx, StatusCode::BAD_REQUEST, "invalid_request", "content_type must be a picture, a video or a sound."),
    };
    if bytes > limit {
        return error(&ctx, StatusCode::PAYLOAD_TOO_LARGE, "too_large", "The file is larger than allowed for its type.");
    }
    let filename = v.get("filename").and_then(Value::as_str).unwrap_or("file").chars().take(200).collect::<String>();
    let (id, token, url) = ctx.jobs.new_upload(&content_type, |id| ctx.file_url(id, &filename));
    ctx.stats.tickets.fetch_add(1, Ordering::SeqCst);
    let now = now_ms();
    let ticket = json!({
        "id": format!("upl_{id}"),
        "object": "upload",
        "url": url,
        "expires_at": rfc3339(now + 14 * 24 * 3600 * 1000),
        "upload_url": format!("{}/u/{id}", ctx.files),
        "upload_method": "PUT",
        "upload_headers": {"content-type": content_type, "x-upload-token": token},
        "upload_expires_at": rfc3339(now + 3600 * 1000),
        "content_type": content_type,
        "bytes": bytes,
        "filename": filename,
    });
    (StatusCode::CREATED, Json(ticket)).into_response()
}

async fn create(State(ctx): State<Arc<Ctx>>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized(&ctx);
    }
    ctx.stats.creates.fetch_add(1, Ordering::SeqCst);
    let v = match parse(&ctx, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if tagged(&v, "#down-revana") {
        return with_retry_after(error(&ctx, StatusCode::SERVICE_UNAVAILABLE, "busy", "The service is busy. Try again later."));
    }
    if tagged(&v, "#nocredit") {
        return error(&ctx, StatusCode::PAYMENT_REQUIRED, "insufficient_credits", "Not enough credits for this generation.");
    }
    if let Some((code, message)) = body_problem(&ctx, &v) {
        return error(&ctx, StatusCode::UNPROCESSABLE_ENTITY, code, &message);
    }
    let key = h.get("idempotency-key").and_then(|v| v.to_str().ok());
    match ctx.jobs.create("gen", &v, key, &ctx.samples) {
        Created::New(id) => {
            ctx.stats.jobs.fetch_add(1, Ordering::SeqCst);
            match ctx.jobs.view(&id) {
                Some(view) => (StatusCode::ACCEPTED, Json(generation(&ctx, &id, &view))).into_response(),
                None => error(&ctx, StatusCode::INTERNAL_SERVER_ERROR, "server_error", "The generation was lost."),
            }
        }
        Created::Replayed(id) => match ctx.jobs.view(&id) {
            Some(view) => (StatusCode::OK, Json(generation(&ctx, &id, &view))).into_response(),
            None => error(&ctx, StatusCode::INTERNAL_SERVER_ERROR, "server_error", "The generation was lost."),
        },
        Created::Conflict => {
            ctx.stats.conflicts.fetch_add(1, Ordering::SeqCst);
            error(&ctx, StatusCode::CONFLICT, "idempotency_conflict", "This Idempotency-Key was used with a different body.")
        }
        Created::Busy => with_retry_after(error(&ctx, StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many requests. Try again later.")),
        Created::UnknownUrl => error(&ctx, StatusCode::UNPROCESSABLE_ENTITY, "invalid_input", "unknown url"),
        Created::TooCostly => error(&ctx, StatusCode::UNPROCESSABLE_ENTITY, "max_cost_exceeded", "No route can make this within max_cost_usd."),
    }
}

async fn status(State(ctx): State<Arc<Ctx>>, h: HeaderMap, Path(id): Path<String>) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized(&ctx);
    }
    ctx.stats.polls.fetch_add(1, Ordering::SeqCst);
    match ctx.jobs.view(&id) {
        Some(view) => Json(generation(&ctx, &id, &view)).into_response(),
        None => error(&ctx, StatusCode::NOT_FOUND, "not_found", "No such generation."),
    }
}

/// A succeeded job's file lives on the file host: this route only redirects there.
async fn content(State(ctx): State<Arc<Ctx>>, h: HeaderMap, Path(id): Path<String>) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized(&ctx);
    }
    match ctx.jobs.view(&id).map(|v| (v.phase, v.picture)) {
        None => error(&ctx, StatusCode::NOT_FOUND, "not_found", "No such generation."),
        Some((Phase::Succeeded, picture)) => {
            let to = if picture { format!("{}/p/{id}.jpg", ctx.files) } else { format!("{}/r/{id}.mp4", ctx.files) };
            (StatusCode::FOUND, [(header::LOCATION, to)]).into_response()
        }
        Some(_) => error(&ctx, StatusCode::CONFLICT, "not_ready", "The generation has no output yet."),
    }
}

async fn quote(State(ctx): State<Arc<Ctx>>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized(&ctx);
    }
    let v = match parse(&ctx, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if let Some((code, message)) = body_problem(&ctx, &v) {
        return error(&ctx, StatusCode::UNPROCESSABLE_ENTITY, code, &message);
    }
    match ctx.jobs.quote(v.get("model").and_then(Value::as_str).unwrap_or(""), v.get("input").unwrap_or(&Value::Null)) {
        Ok(c) => Json(json!({
            "object": "quote",
            "model": v.get("model").and_then(Value::as_str).unwrap_or(""),
            "currency": "usd",
            "quoted_usd": c,
            "reserved_usd": c,
            "estimated_seconds": 90,
            "available_usd": BALANCE_USD,
            "enough_credit": c <= BALANCE_USD,
        }))
        .into_response(),
        Err(()) => error(&ctx, StatusCode::UNPROCESSABLE_ENTITY, "invalid_input", "unknown url"),
    }
}

async fn balance(State(ctx): State<Arc<Ctx>>, h: HeaderMap) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized(&ctx);
    }
    let credits = (BALANCE_USD * 100.0).round() as u64;
    Json(json!({
        "object": "balance",
        "currency": "usd",
        "available_usd": BALANCE_USD,
        "held_usd": 0.0,
        "balance_usd": BALANCE_USD,
        "available_credits": credits,
        "held_credits": 0,
        "balance_credits": credits,
        "spent_usd": 0.0,
    }))
    .into_response()
}
