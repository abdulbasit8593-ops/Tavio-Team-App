//! The Kie shape, as its documents describe it (docs.kie.ai, read 2026-11-12): always HTTP 200, the body's `code`
//! tells, no idempotency, a one-call multipart upload, task records with `resultJson` as a JSON string (and a last frame
//! when asked for), an unknown task as `code` 422 "recordInfo is null", and the credit route.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Multipart, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::jobs::{now_ms, rfc3339, tagged, unknown_field, Created, Phase, Steer, INSIDE_URL};
use crate::Ctx;

/// Real references are up to 200 MB; axum's default of 2 MB would refuse them.
const UPLOAD_LIMIT: usize = 256 * 1024 * 1024;
/// The stand-in account's credits (100 USD at 0.005 USD a credit).
const CREDITS: u64 = 20_000;
/// The credit price the stand-in charges in (1 credit = 0.005 USD).
const USD_PER_CREDIT: f64 = 0.005;

pub(crate) fn routes() -> Router<Arc<Ctx>> {
    Router::new()
        .route("/api/file-stream-upload", post(upload).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)))
        .route("/api/v1/jobs/createTask", post(create))
        .route("/api/v1/jobs/recordInfo", get(record_info))
        .route("/api/v1/chat/credit", get(credit))
}

fn said(code: u16, msg: &str) -> Response {
    Json(json!({"code": code, "msg": msg})).into_response()
}

/// The `input` fields each of Kie's model names has (`docs/v2/providers.md`, sections 5 to 7); `None` for a name Kie
/// does not have.
fn fields_of(model: &str) -> Option<&'static [&'static str]> {
    Some(match model {
        "bytedance/seedance-2-5" => &[
            "prompt", "first_frame_url", "last_frame_url", "reference_image_urls", "reference_video_urls", "reference_audio_urls",
            "omni_reference_task_type", "resolution", "aspect_ratio", "duration", "generate_audio", "return_last_frame", "output_format", "web_search",
            "draft", "nsfw_checker",
        ],
        "kling-4.0/reference-to-video" => {
            &["prompt", "duration", "resolution", "dynamic_range", "aspect_ratio", "image_urls", "video_urls", "keep_original_sound", "elements", "voices"]
        }
        "kling-4.0/keyframe-to-video" => &["prompt", "duration", "resolution", "dynamic_range", "aspect_ratio", "first_frame_url", "keyframe_urls", "last_frame_url"],
        "nano-banana-2-1" => &["prompt", "image_input", "aspect_ratio", "resolution", "output_format"],
        "seedream/5-5-text-to-image" => &["prompt", "aspect_ratio", "size", "output_format", "background", "nsfw_checker"],
        "seedream/5-5-image-to-image" => &["prompt", "image_urls", "aspect_ratio", "size", "output_format", "background", "nsfw_checker"],
        _ => return None,
    })
}

/// Why Kie would refuse the create body before making a task: a model name it does not have, a field the model does
/// not have, or one of the few musts its pages state. `None` when the body is fine.
fn body_problem(v: &Value) -> Option<String> {
    let model = v["model"].as_str().unwrap_or("");
    let input = &v["input"];
    let Some(fields) = fields_of(model) else { return Some(format!("model {model} is not supported")) };
    if let Some(field) = unknown_field(input, fields) {
        return Some(format!("input.{field} is not a field of {model}"));
    }
    let text = |name: &str| input[name].as_str().unwrap_or("");
    match model {
        "kling-4.0/keyframe-to-video" if text("first_frame_url").is_empty() => Some("a missing first_frame_url".to_string()),
        "kling-4.0/reference-to-video" | "kling-4.0/keyframe-to-video" if !matches!(text("resolution"), "" | "720p" | "1080p" | "4k") => {
            Some("resolution must be 720p, 1080p or 4k".to_string())
        }
        "seedream/5-5-text-to-image" if matches!(text("aspect_ratio"), "" | "auto") => Some("aspect_ratio is required".to_string()),
        "seedream/5-5-image-to-image" if input["image_urls"].as_array().is_none_or(|a| a.is_empty()) => Some("image_urls is required".to_string()),
        _ => None,
    }
}

fn unauthorized() -> Response {
    said(401, "Unauthorized")
}

async fn upload(State(ctx): State<Arc<Ctx>>, h: HeaderMap, mut form: Multipart) -> Response {
    // the body is read first, also with a wrong key: an answer before the body is in would cut the connection off and
    // the client would see a network error instead of the refusal
    let authorized = ctx.authorized(&h);
    let mut data: Option<Vec<u8>> = None;
    let mut file_name = None;
    let mut upload_path = String::new();
    let mut content_type = "application/octet-stream".to_string();
    while let Ok(Some(field)) = form.next_field().await {
        match field.name().unwrap_or("") {
            "file" => {
                if let Some(ct) = field.content_type() {
                    content_type = ct.to_string();
                }
                if file_name.is_none() {
                    file_name = field.file_name().map(str::to_string);
                }
                match field.bytes().await {
                    Ok(b) => data = Some(b.to_vec()),
                    Err(_) => return said(400, "the file did not arrive"),
                }
            }
            "fileName" => file_name = field.text().await.ok().filter(|s| !s.is_empty()),
            "uploadPath" => upload_path = field.text().await.unwrap_or_default(),
            _ => {}
        }
    }
    if !authorized {
        return unauthorized();
    }
    let Some(data) = data else {
        return said(400, "no file");
    };
    let name = file_name.unwrap_or_else(|| "file".to_string());
    let size = data.len();
    let (id, _, url) = ctx.jobs.new_upload(&content_type, |id| ctx.file_url(id, &name));
    ctx.jobs.store_upload(&id, None, false, data);
    ctx.stats.uploads.fetch_add(1, Ordering::SeqCst);
    let file_path = if upload_path.is_empty() { name.clone() } else { format!("{}/{name}", upload_path.trim_matches('/')) };
    Json(json!({
        "success": true,
        "code": 200,
        "msg": "File uploaded successfully",
        "data": {
            "fileName": name,
            "filePath": file_path,
            "downloadUrl": url,
            "fileSize": size,
            "mimeType": content_type,
            "uploadedAt": rfc3339(now_ms()),
        },
    }))
    .into_response()
}

async fn create(State(ctx): State<Arc<Ctx>>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized();
    }
    ctx.stats.creates.fetch_add(1, Ordering::SeqCst);
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return said(422, "the body is not JSON");
    };
    if tagged(&v, "#down-kie") {
        return said(455, "Service maintenance");
    }
    if tagged(&v, "#nocredit") {
        return said(402, "Credits insufficient");
    }
    if let Some(problem) = body_problem(&v) {
        return said(422, &problem);
    }
    match ctx.jobs.create("task", &v, None, &ctx.samples) {
        Created::New(id) => {
            ctx.stats.jobs.fetch_add(1, Ordering::SeqCst);
            Json(json!({"code": 200, "msg": "success", "data": {"taskId": id}})).into_response()
        }
        Created::Busy => said(429, "Too many requests"),
        Created::UnknownUrl => said(422, "unknown url"),
        Created::Replayed(_) | Created::Conflict | Created::TooCostly => said(500, "internal error"),
    }
}

async fn record_info(State(ctx): State<Arc<Ctx>>, h: HeaderMap, Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized();
    }
    ctx.stats.polls.fetch_add(1, Ordering::SeqCst);
    let Some(id) = q.get("taskId") else {
        return said(422, "taskId is required");
    };
    let Some(view) = ctx.jobs.view(id) else {
        return Json(json!({"code": 422, "msg": "recordInfo is null", "data": null})).into_response();
    };
    let mut data = json!({
        "taskId": id,
        "model": view.model,
        "param": view.body.to_string(),
        "failCode": "",
        "failMsg": "",
        "resultJson": "",
        "creditsConsumed": 0,
        "createTime": view.created_ms,
        "completeTime": view.completed_ms,
        "costTime": view.completed_ms.map_or(0, |done| done.saturating_sub(view.created_ms)),
    });
    match view.phase {
        Phase::Queued(late) => {
            data["state"] = json!(if late { "queuing" } else { "waiting" });
            data["progress"] = json!(0);
        }
        Phase::Running(p) => {
            data["state"] = json!("generating");
            data["progress"] = json!(p);
        }
        Phase::Succeeded => {
            data["state"] = json!("success");
            data["progress"] = json!(100);
            let made = if view.picture { format!("{}/p/{id}.jpg", ctx.files) } else { format!("{}/r/{id}.mp4", ctx.files) };
            let url = if view.steer == Steer::Inside { INSIDE_URL.to_string() } else { made };
            let mut result = json!({"resultUrls": [url]});
            if view.last_frame {
                result["lastFrameUrl"] = json!([format!("{}/r/{id}.jpg", ctx.files)]);
            }
            data["resultJson"] = json!(result.to_string());
            // whole credits as a whole number; a picture can be a few credits with decimals (3.6)
            let credits = (view.cost / USD_PER_CREDIT * 100.0).round() / 100.0;
            data["creditsConsumed"] = if credits.fract() == 0.0 { json!(credits as u64) } else { json!(credits) };
        }
        Phase::Failed(steer) => {
            data["state"] = json!("fail");
            let (code, msg) = match steer {
                Steer::Fail => ("501", "The input image may contain a real person"),
                Steer::Refuse => ("501", "Content policy violation"),
                Steer::LateBusy => ("500", "Service busy, please try again later"),
                _ => ("500", "internal error"),
            };
            data["failCode"] = json!(code);
            data["failMsg"] = json!(msg);
        }
    }
    Json(json!({"code": 200, "msg": "success", "data": data})).into_response()
}

async fn credit(State(ctx): State<Arc<Ctx>>, h: HeaderMap) -> Response {
    if !ctx.authorized(&h) {
        return unauthorized();
    }
    Json(json!({"code": 200, "msg": "success", "data": CREDITS})).into_response()
}
