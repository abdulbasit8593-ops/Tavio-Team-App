//! The Kie adapter (sources K1 to K5 in the plan's provider facts, read 2026-11-12, and `docs/v2/providers.md`, read
//! 2026-11-23): every answer is HTTP 200 and the body's `code` tells; no idempotency key; a one-call multipart upload
//! on a separate host; a task record whose `resultJson` is a JSON string; the charge in credits (`creditsConsumed`),
//! turned into USD with the account's rate.
//!
//! Each model has its own request builder: Kie's models do not share field names, and a model refuses a field it
//! does not have. Seedance 2.5 is one name; Kling 4.0 and Seedream 5.5 are two each (by what the job brings).
//!
//! With the key: the create, the task record and the credit on the API's host, and the upload of a reference on the
//! upload host (the whole file is that request's body). On a laptop these go through the key guard (`guard.rs`).
//! Without a key: every result file; those go straight to their host.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use reqwest::multipart::{Form, Part};
use reqwest::{Client, Method, Response, Url};
use serde_json::{json, Value};

use crate::guard::{bearer, hosts_of, Keyed};
use crate::net::{self, UrlRule};
use crate::{
    check_ref_size, picture_shape_problem, Ask, Auth, FetchMax, Failure, Job, KeyUse, OutFile, OutKind, Poll, Provider, ProviderError, RefFacts, RefLimits,
    RefUpload, Uploaded, GUARD_BODY_MAX, KLING, MB, NANO_BANANA, SEEDANCE, SEEDREAM,
};

/// Connect and headers.
const HEAD_LIMIT: Duration = Duration::from_secs(30);
/// A whole reference upload, answer included (a 200 MB reference on a slow line).
const UPLOAD_LIMIT: Duration = Duration::from_secs(600);
/// Picture 30 MB, video 99 MB, sound 15 MB. Kie itself takes a video of 200 MB (K1), but a reference goes up through
/// the key guard, and its service takes at most 100 MB in one request (`GUARD_BODY_MAX`): with 99 MB a larger video is
/// refused in words when Generate is pressed, not in the middle of the take.
const LIMITS: RefLimits = RefLimits { image_bytes: 30_000_000, video_bytes: 99_000_000, audio_bytes: 15_000_000 };
/// Seedance 2.5's "auto" lets the model choose 4 to 30 s: the longest is held (K1).
const SEEDANCE_AUTO_SECONDS: u32 = 30;
/// The length Kling 4.0 makes when none is asked (it has no "auto").
const KLING_SECONDS: u32 = 5;
/// The real upload host (K3).
const UPLOAD_BASE: &str = "https://kieai.redpandaai.co";
/// Kie's name of Seedance 2.5.
const SEEDANCE_NAME: &str = "bytedance/seedance-2-5";
/// Kling 4.0 has two names at Kie: one takes text and references, the other a first and a last frame.
const KLING_REFS_NAME: &str = "kling-4.0/reference-to-video";
const KLING_FRAMES_NAME: &str = "kling-4.0/keyframe-to-video";
/// Kie's name of Nano Banana 2.1 (text to picture and edits alike).
const NANO_BANANA_NAME: &str = "nano-banana-2-1";
/// Seedream 5.5 has two names too: text to picture, and an edit of pictures.
const SEEDREAM_TEXT_NAME: &str = "seedream/5-5-text-to-image";
const SEEDREAM_EDIT_NAME: &str = "seedream/5-5-image-to-image";
/// The largest picture Kling 4.0 and Seedream 5.5 take (Seedream's page says so; for Kling it is the figure of Kie's
/// own form, the smallest one published).
const SMALL_PICTURE_BYTES: u64 = 10 * MB;
/// The folder uploads go to on Kie's file host.
const UPLOAD_PATH: &str = "takes";
/// How long Kie keeps an uploaded file (K3: deleted after 24 h).
const UPLOAD_KEPT: Duration = Duration::from_secs(24 * 3600);
/// A provider message kept in an error text: at most this many characters.
const MESSAGE_MAX: usize = 300;
/// Money is kept to the micro-dollar (numeric(12,6)).
const MICRO: f64 = 1_000_000.0;
/// The most bytes an upload's form adds around the file (its two text fields, the file's name and type, the
/// boundaries): a file that goes up through the key guard must fit into the guard's body limit with this.
const FORM_ROOM: u64 = 16 * 1024;

pub struct Kie {
    base: Url,
    /// Where uploads go (`upload_base`), already checked like any provider address.
    upload: Url,
    /// Every request that needs the key: with the key itself (the team server; its headers also go with an upload
    /// through `plain`, C23), or through the key guard (a laptop). Never follows redirects.
    api: Keyed,
    /// No credentials of its own and a resolver that drops non-public addresses: uploads and downloads.
    plain: Client,
    /// Where result files may come from (`download_hosts`).
    rule: UrlRule,
    /// Where an upload's address may point: the address checks without the download host list.
    upload_rule: UrlRule,
    usd_per_credit: f64,
}

impl std::fmt::Debug for Kie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kie").field("base", &self.base.as_str()).field("upload", &self.upload.as_str()).finish_non_exhaustive()
    }
}

/// The API's address as the adapter and the key guard both read it.
fn base_of(base_url: &str) -> Result<Url, String> {
    Url::parse(base_url.trim_end_matches('/')).map_err(|_| "the provider address is not a valid URL".to_string())
}

/// Where uploads go (`options.upload_base`, else the real upload host), as the adapter and the key guard both read it.
fn upload_base_of(options: &Value) -> &str {
    options["upload_base"].as_str().unwrap_or(UPLOAD_BASE).trim_end_matches('/')
}

/// What the key guard is told of a Kie key: it goes to the API's host and to the upload host, as a bearer key.
pub(crate) fn key_use(base_url: &str, key: &str, options: &Value) -> Result<KeyUse, String> {
    let upload = Url::parse(upload_base_of(options)).map_err(|_| "the upload address is not a valid URL".to_string())?;
    Ok(KeyUse { hosts: hosts_of(&[&base_of(base_url)?, &upload])?, set: bearer(key) })
}

impl Kie {
    /// `options`: `usd_per_credit` (required, above 0), `upload_base` (default the real upload host), `download_hosts`.
    pub fn new(base_url: &str, auth: Auth, options: &Value, local_ok: bool) -> Result<Kie, String> {
        let base = base_of(base_url)?;
        // the key must never travel in clear: plain http only in development (the stand-in)
        match base.scheme() {
            "https" => {}
            "http" if local_ok => {}
            _ => return Err("the provider address must start with https://".to_string()),
        }
        let usd_per_credit = options["usd_per_credit"].as_f64().filter(|r| r.is_finite() && *r > 0.0).ok_or_else(|| "a Kie account needs usd_per_credit".to_string())?;
        let upload_rule = UrlRule { local_ok, hosts: Vec::new() };
        let upload = net::check_url(upload_base_of(options), &upload_rule).map_err(|_| "the upload address must be an https address on a public host".to_string())?;
        let api = Keyed::new(auth, bearer, local_ok)?;
        let rule = UrlRule::from_options(options, local_ok);
        let plain = net::plain_client(&rule)?;
        Ok(Kie { base, upload, api, plain, rule, upload_rule, usd_per_credit })
    }

    fn url(base: &Url, path: &str) -> Url {
        let mut u = base.clone();
        let p = format!("{}/{}", u.path().trim_end_matches('/'), path.trim_start_matches('/'));
        u.set_path(&p);
        u
    }
}

/// The addresses of the job's references with this role, in their order.
fn urls_of(job: &Job, role: &str) -> Vec<Value> {
    job.refs.iter().filter(|r| r.role == role).map(|r| json!(r.url)).collect()
}

/// A text parameter of the job.
fn text_param<'a>(job: &'a Job, id: &str) -> Option<&'a str> {
    job.params.get(id).and_then(Value::as_str)
}

/// Seedance 2.5: text, a first and last frame, references (pictures, videos, sound) and the edit of a video.
fn seedance_input(job: &Job) -> serde_json::Map<String, Value> {
    let mut input = serde_json::Map::new();
    input.insert("prompt".into(), json!(job.prompt));
    let first = |role: &str| job.refs.iter().find(|r| r.role == role).map(|r| json!(r.url));
    let edit = job.mode == "edit";
    if let Some(u) = first("start") {
        input.insert("first_frame_url".into(), u);
    }
    if let Some(u) = first("end") {
        input.insert("last_frame_url".into(), u);
    }
    let mut videos = Vec::new();
    if edit {
        // the clip to edit goes first
        videos.extend(first("source"));
    }
    videos.extend(urls_of(job, "video"));
    for (field, list) in [("reference_image_urls", urls_of(job, "image")), ("reference_video_urls", videos), ("reference_audio_urls", urls_of(job, "audio"))] {
        if !list.is_empty() {
            input.insert(field.into(), Value::Array(list));
        }
    }
    if edit {
        input.insert("omni_reference_task_type".into(), json!("edit"));
    }
    if let Some(r) = text_param(job, "resolution") {
        input.insert("resolution".into(), json!(r));
    }
    if edit {
        input.insert("aspect_ratio".into(), json!("adaptive"));
        input.insert("duration".into(), json!(-1));
    } else {
        if let Some(a) = text_param(job, "aspect_ratio") {
            input.insert("aspect_ratio".into(), json!(if a == "auto" { "adaptive" } else { a }));
        }
        match job.params.get("duration") {
            Some(d) if d.is_number() => {
                input.insert("duration".into(), d.clone());
            }
            Some(Value::String(s)) if s == "auto" => {
                input.insert("duration".into(), json!(-1));
            }
            _ => {}
        }
    }
    input.insert("generate_audio".into(), json!(job.params.get("sound").and_then(Value::as_bool).unwrap_or(true)));
    for option in ["return_last_frame", "web_search"] {
        if job.params.get(option).and_then(Value::as_bool) == Some(true) {
            input.insert(option.into(), json!(true));
        }
    }
    input
}

/// Kling 4.0: with a start frame the keyframe model (it takes the frame's shape, so no aspect ratio is sent), else
/// the reference model, which is plain text to video when there is no reference. "auto" is left out: Kie then follows
/// the references, or makes 16:9 without any. Kling always makes sound and has no switch for it.
fn kling_input(job: &Job) -> (&'static str, serde_json::Map<String, Value>) {
    let mut input = serde_json::Map::new();
    input.insert("prompt".into(), json!(job.prompt));
    if let Some(d) = job.params.get("duration").filter(|d| d.is_number()) {
        input.insert("duration".into(), d.clone());
    }
    if let Some(r) = text_param(job, "resolution") {
        input.insert("resolution".into(), json!(r));
    }
    let first = |role: &str| job.refs.iter().find(|r| r.role == role).map(|r| json!(r.url));
    if let Some(start) = first("start") {
        input.insert("first_frame_url".into(), start);
        if let Some(end) = first("end") {
            input.insert("last_frame_url".into(), end);
        }
        return (KLING_FRAMES_NAME, input);
    }
    if let Some(a) = text_param(job, "aspect_ratio").filter(|a| *a != "auto") {
        input.insert("aspect_ratio".into(), json!(a));
    }
    for (field, list) in [("image_urls", urls_of(job, "image")), ("video_urls", urls_of(job, "video"))] {
        if !list.is_empty() {
            input.insert(field.into(), Value::Array(list));
        }
    }
    (KLING_REFS_NAME, input)
}

/// Nano Banana 2.1: one name for text to picture and for an edit (the pictures go in `image_input`).
fn nano_banana_input(job: &Job) -> serde_json::Map<String, Value> {
    let mut input = serde_json::Map::new();
    input.insert("prompt".into(), json!(job.prompt));
    let pictures = urls_of(job, "image");
    if !pictures.is_empty() {
        input.insert("image_input".into(), Value::Array(pictures));
    }
    for id in ["aspect_ratio", "resolution"] {
        if let Some(v) = text_param(job, id) {
            input.insert(id.into(), json!(v));
        }
    }
    input
}

/// Seedream 5.5: the edit model when the job brings pictures, else text to picture. The size is called `size` here,
/// and text to picture must name an aspect ratio (never "auto": 1:1 then).
fn seedream_input(job: &Job) -> (&'static str, serde_json::Map<String, Value>) {
    let mut input = serde_json::Map::new();
    input.insert("prompt".into(), json!(job.prompt));
    let pictures = urls_of(job, "image");
    let edit = !pictures.is_empty();
    if edit {
        input.insert("image_urls".into(), Value::Array(pictures));
    }
    match text_param(job, "aspect_ratio") {
        Some(a) if a != "auto" || edit => input.insert("aspect_ratio".into(), json!(a)),
        _ if edit => None,
        _ => input.insert("aspect_ratio".into(), json!("1:1")),
    };
    if let Some(size) = text_param(job, "resolution") {
        input.insert("size".into(), json!(size));
    }
    (if edit { SEEDREAM_EDIT_NAME } else { SEEDREAM_TEXT_NAME }, input)
}

/// The create body for a job, built for its model. No `callBackUrl`: the server polls. A model this adapter does not
/// know gets its own id and the prompt only: `submit` refuses it before anything is sent.
pub fn kie_body(job: &Job) -> Value {
    let (model, input) = match job.model.as_str() {
        SEEDANCE => (SEEDANCE_NAME, seedance_input(job)),
        KLING => kling_input(job),
        NANO_BANANA => (NANO_BANANA_NAME, nano_banana_input(job)),
        SEEDREAM => seedream_input(job),
        other => return json!({"model": other, "input": {"prompt": job.prompt}}),
    };
    json!({"model": model, "input": Value::Object(input)})
}

/// What Kie's Seedance 2.5 does not take of a reference (K10): videos as MP4 or MOV, 2 to 30 s each and about 480p to
/// 720p in size; sounds as MP3 or WAV, 2 to 30 s each; reference pictures 300 to 6000 pixels a side.
fn seedance_ref_problem(r: &RefFacts) -> Option<String> {
    let outside = |lo: u32, hi: u32| r.duration_ms != 0 && !(lo..=hi).contains(&r.duration_ms);
    match r.kind.as_str() {
        "video" if !matches!(r.ext.as_str(), "mp4" | "mov") => Some("A reference video must be an MP4 or MOV file for this model.".to_string()),
        // an edit's source has its own, narrower length in the model's rules
        "video" if r.role == "video" && outside(2_000, 30_000) => Some("Each reference video must be 2 to 30 seconds long.".to_string()),
        "video" if r.width != 0 && r.height != 0 && !(409_600..=927_408).contains(&(u64::from(r.width) * u64::from(r.height))) => Some(format!(
            "A reference video must be about 480p to 720p in size (for example 854 x 480 or 1280 x 720). One of yours is {} x {}.",
            r.width, r.height
        )),
        "audio" if !matches!(r.ext.as_str(), "mp3" | "wav") => Some("A reference sound must be an MP3 or WAV file for this model.".to_string()),
        "audio" if outside(2_000, 30_000) => Some("Each reference sound must be 2 to 30 seconds long.".to_string()),
        "image" if r.role == "image" => picture_shape_problem(r, 300, 6000),
        _ => None,
    }
}

/// What Kie's Kling 4.0 does not take of a reference (K13, K26): pictures up to 10 MB, reference pictures from 300
/// pixels a side.
fn kling_ref_problem(r: &RefFacts) -> Option<String> {
    match r.kind.as_str() {
        "image" if r.bytes > SMALL_PICTURE_BYTES => Some("A picture for this model can be up to 10 MB.".to_string()),
        "image" if r.role == "image" => picture_shape_problem(r, 300, 65_536),
        _ => None,
    }
}

/// Why Kie cannot make the request, as `Provider::refuses` describes; only what its pages state (K10, K13, K20, K21).
fn kie_refuses(ask: &Ask<'_>) -> Option<String> {
    match ask.model {
        SEEDANCE => ask.refs.iter().find_map(seedance_ref_problem),
        KLING => ask.refs.iter().find_map(kling_ref_problem),
        NANO_BANANA => None,
        SEEDREAM if ask.prompt.trim().chars().count() < 5 => Some("Write a prompt of at least 5 characters for this model.".to_string()),
        SEEDREAM => ask.refs.iter().find(|r| r.bytes > SMALL_PICTURE_BYTES).map(|_| "A picture for this model can be up to 10 MB.".to_string()),
        _ => Some("This model is not available.".to_string()),
    }
}

/// What a result address holds: a picture when Kie names a picture model for the task or the address ends like a
/// picture file; else a video. (The server goes by its own row in the end: this is for a caller without one.)
fn result_kind(model: &str, url: &str) -> OutKind {
    let picture_model = model.contains("nano-banana") || model.contains("seedream");
    let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    let picture_file = [".png", ".jpg", ".jpeg", ".webp"].iter().any(|ext| path.ends_with(ext));
    if picture_model || picture_file {
        OutKind::Image
    } else {
        OutKind::Video
    }
}

fn short(s: &str) -> String {
    s.chars().take(MESSAGE_MAX).collect()
}

/// A body `code` that is not 200, in the neutral words (K1, K2, K3): 401 the key; 402 no credit, and 433 a key over
/// its own usage limit (both wait for the key); 429 (rate), 455 (maintenance) and 408 (no result in time: a passing
/// fault) busy; 422 an input the provider will not take; anything else keeps the code as its status.
pub fn kie_code(code: i64, msg: &str) -> ProviderError {
    match code {
        401 => ProviderError::Auth,
        402 | 433 => ProviderError::NoCredit,
        408 | 429 | 455 => ProviderError::Busy { retry_after: None },
        422 => ProviderError::Invalid(short(msg)),
        c => {
            let status = u16::try_from(c).unwrap_or(500);
            ProviderError::Http { status, message: format!("the provider answered code {status}") }
        }
    }
}

/// The body's `code` and `msg`; `Err` when the body has no number `code`.
fn code_of(v: &Value) -> Result<(i64, &str), ProviderError> {
    let code = v["code"].as_i64().ok_or_else(|| ProviderError::Other("the provider's answer had no code".to_string()))?;
    Ok((code, v["msg"].as_str().unwrap_or("")))
}

/// Whether `text` (lower case) holds "real", at most one character, then "person" (phase 0's `real.?person`).
fn real_person(text: &str) -> bool {
    text.match_indices("real").any(|(i, _)| {
        let rest = &text[i + 4..];
        rest.starts_with("person") || rest.char_indices().nth(1).is_some_and(|(j, _)| rest[j..].starts_with("person"))
    })
}

/// A failed task's words (assumption A6): the face words mean `real_person`, the policy words a content refusal,
/// the busy words `provider_busy`; anything else is the provider's own error.
fn fail_words(msg: &str) -> (&'static str, &'static str) {
    let m = msg.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| m.contains(w));
    if real_person(&m) || any(&["human", "face", "portrait", "likeness", "privacy"]) {
        ("content_policy", "real_person")
    } else if any(&["policy", "sensitive", "violat", "nsfw", "copyright", "moderat"]) {
        ("content_policy", "refused")
    } else if any(&["busy", "overload", "capacity", "try again"]) {
        ("provider_busy", "busy")
    } else {
        ("provider_error", "error")
    }
}

/// One address or a list of them (assumption A7).
fn urls(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

/// A `recordInfo` answer (the whole body, K2) in the neutral words. A `code` 422 here is an unknown task (C6).
pub fn kie_poll(body: &Value, usd_per_credit: f64) -> Result<Poll, ProviderError> {
    match code_of(body)? {
        (200, _) => {}
        (422, msg) => return Err(ProviderError::Http { status: 422, message: format!("the provider answered code 422 ({})", short(msg)) }),
        (code, msg) => return Err(kie_code(code, msg)),
    }
    let d = &body["data"];
    match d["state"].as_str().unwrap_or("") {
        "waiting" | "queuing" => Ok(Poll::Queued),
        // assumption A8: a progress is a number from 0 to 100
        "generating" => Ok(Poll::Running { progress: d["progress"].as_f64().filter(|p| (0.0..=100.0).contains(p)).map(|p| p.round() as u8) }),
        "success" => {
            let result: Value = d["resultJson"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .ok_or_else(|| ProviderError::Other("the provider's result could not be read".to_string()))?;
            let model = d["model"].as_str().unwrap_or("");
            let mut files: Vec<OutFile> = urls(&result["resultUrls"]).into_iter().map(|url| OutFile { kind: result_kind(model, &url), url }).collect();
            if files.is_empty() {
                return Err(ProviderError::Other("the provider said done but gave no output".to_string()));
            }
            files.extend(urls(&result["lastFrameUrl"]).into_iter().map(|url| OutFile { kind: OutKind::LastFrame, url }));
            // a number, or a number given as text (Q6)
            let credits = d["creditsConsumed"].as_f64().or_else(|| d["creditsConsumed"].as_str().and_then(|t| t.trim().parse::<f64>().ok()));
            let cost_usd = credits.filter(|c| c.is_finite() && *c > 0.0).map(|c| (c * usd_per_credit * MICRO).round() / MICRO);
            Ok(Poll::Succeeded { files, cost_usd })
        }
        "fail" => {
            let msg = d["failMsg"].as_str().unwrap_or("");
            let fail_code = match &d["failCode"] {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            let (code, reason) = fail_words(msg);
            Ok(Poll::Failed(Failure { code: code.into(), reason: reason.into(), detail: format!("{}: {}", short(&fail_code), short(msg)) }))
        }
        other => {
            let w: String = other.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect();
            Err(ProviderError::Other(format!("the provider reported an unknown state \"{w}\"")))
        }
    }
}

fn net_err(e: reqwest::Error) -> ProviderError {
    // without the URL: nothing about the request is repeated in the text
    ProviderError::Network(e.without_url().to_string())
}

fn timed_out() -> ProviderError {
    ProviderError::Network("the provider did not answer in time".to_string())
}

/// Sends a request that goes straight to its host (the team server's upload, with the key in its own headers).
async fn send_within(rb: reqwest::RequestBuilder, limit: Duration) -> Result<Response, ProviderError> {
    match tokio::time::timeout(limit, rb.send()).await {
        Ok(r) => r.map_err(net_err),
        Err(_) => Err(timed_out()),
    }
}

/// Reads an answer: a non-200 HTTP status keeps its status (`Http`); a 200 that is not JSON or has no `code` is
/// `Other` (a create may have made a task, so it is never taken as a refusal). The body is returned whatever its
/// `code`: the caller judges it.
async fn body_of(r: Response) -> Result<Value, ProviderError> {
    let status = r.status().as_u16();
    let bytes = match tokio::time::timeout(HEAD_LIMIT, r.bytes()).await {
        Ok(Ok(b)) => b,
        Ok(Err(e)) => return Err(net_err(e)),
        Err(_) => return Err(timed_out()),
    };
    // a gateway in front of Kie may answer with a real status: the same words as Kie's own codes, so a refused key or
    // no credit waits instead of failing (Q6)
    match status {
        200 => {}
        401 => return Err(ProviderError::Auth),
        402 => return Err(ProviderError::NoCredit),
        429 => return Err(ProviderError::Busy { retry_after: None }),
        _ => return Err(ProviderError::Http { status, message: format!("the provider answered {status}") }),
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| ProviderError::Other("the provider's answer was not JSON".to_string()))?;
    code_of(&v)?;
    Ok(v)
}

/// `body_of`, and a `code` other than 200 judged by `kie_code`.
async fn ok_body(r: Response) -> Result<Value, ProviderError> {
    let v = body_of(r).await?;
    match code_of(&v)? {
        (200, _) => Ok(v),
        (code, msg) => Err(kie_code(code, msg)),
    }
}

/// A task id is one plain token.
fn safe_id(id: &str) -> Result<&str, ProviderError> {
    if !id.is_empty() && id.len() <= 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) {
        Ok(id)
    } else {
        Err(ProviderError::Invalid("bad task id".to_string()))
    }
}

#[async_trait]
impl Provider for Kie {
    fn id(&self) -> &'static str {
        "kie"
    }

    fn caps(&self, model: &str) -> &'static [&'static str] {
        // the last frame and the web search are Seedance 2.5's own (K10)
        if model == SEEDANCE {
            &["return_last_frame", "web_search"]
        } else {
            &[]
        }
    }

    fn idempotent_submit(&self) -> bool {
        false
    }

    fn ref_limits(&self) -> RefLimits {
        LIMITS
    }

    fn auto_seconds(&self, model: &str) -> u32 {
        if model == SEEDANCE {
            SEEDANCE_AUTO_SECONDS
        } else {
            KLING_SECONDS
        }
    }

    fn refuses(&self, ask: &Ask<'_>) -> Option<String> {
        kie_refuses(ask)
    }

    /// Kling 4.0 with input video is billed for twice the output, or for input plus output when the input is the
    /// longer (K26): the input counts as at least the output.
    fn billed_input_seconds(&self, model: &str, output_s: u32, input_s: u32) -> u32 {
        if model == KLING && input_s > 0 {
            input_s.max(output_s)
        } else {
            input_s
        }
    }

    async fn upload_reference(&self, file: &RefUpload<'_>) -> Result<Uploaded, ProviderError> {
        // a file the provider would refuse is never sent
        let len = check_ref_size(file, &LIMITS).await?;
        // on a laptop the whole file is the body of a request through the key guard, whose service takes no more
        if self.api.through_guard() && len + FORM_ROOM > GUARD_BODY_MAX {
            return Err(ProviderError::Invalid(format!("the reference file is larger than can be sent through the key guard ({} MB)", GUARD_BODY_MAX / 1_000_000)));
        }
        let f = tokio::fs::File::open(file.path).await.map_err(|_| ProviderError::Other("the reference file could not be read".to_string()))?;
        let stream = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(f));
        let part = Part::stream_with_length(stream, len)
            .file_name(file.filename.to_string())
            .mime_str(file.content_type)
            .map_err(|_| ProviderError::Invalid("the reference has a type that cannot be sent".to_string()))?;
        let form = Form::new().text("uploadPath", UPLOAD_PATH).text("fileName", file.filename.to_string()).part("file", part);
        let target = Kie::url(&self.upload, "api/file-stream-upload");
        let answer = match self.api.key_headers() {
            // the upload host gets the key (K3), through the client whose resolver only reaches public addresses (C23)
            Some(key) => send_within(self.plain.post(target).headers(key.clone()).multipart(form), UPLOAD_LIMIT).await?,
            // a laptop has no key: the key guard puts it on and passes the file on as it comes
            None => self.api.send(self.api.request(Method::POST, target).multipart(form), UPLOAD_LIMIT).await?,
        };
        let v = ok_body(answer).await?;
        let url = v["data"]["downloadUrl"].as_str().ok_or_else(|| ProviderError::Other("the provider's upload answer had no address".to_string()))?;
        // the address goes into the create body: it gets the same address checks as a download
        net::check_url(url, &self.upload_rule)?;
        // Kie names no expiry: it deletes uploads 24 h after they arrive (K3)
        Ok(Uploaded { url: url.to_string(), expires_at: Some(SystemTime::now() + UPLOAD_KEPT) })
    }

    async fn estimate(&self, _job: &Job) -> Result<f64, ProviderError> {
        // Kie has no quote route: the server prices Kie jobs from its own price table
        Err(ProviderError::Other("Kie has no quote".to_string()))
    }

    async fn submit(&self, job: &Job, _idempotency_key: &str) -> Result<String, ProviderError> {
        if !crate::knows_model(&job.model) {
            return Err(ProviderError::Invalid("this model cannot be sent to this provider".to_string()));
        }
        // Kie takes no idempotency key: the worker never resends a create that may have arrived
        let v = ok_body(self.api.send(self.api.request(Method::POST, Kie::url(&self.base, "api/v1/jobs/createTask")).json(&kie_body(job)), HEAD_LIMIT).await?).await?;
        v["data"]["taskId"].as_str().filter(|t| !t.is_empty()).map(str::to_string).ok_or_else(|| ProviderError::Other("the provider's answer had no task id".to_string()))
    }

    async fn poll(&self, task_id: &str) -> Result<Poll, ProviderError> {
        let mut u = Kie::url(&self.base, "api/v1/jobs/recordInfo");
        u.query_pairs_mut().append_pair("taskId", safe_id(task_id)?);
        let v = body_of(self.api.send(self.api.request(Method::GET, u), HEAD_LIMIT).await?).await?;
        kie_poll(&v, self.usd_per_credit)
    }

    async fn fetch_outputs(&self, _task_id: &str, files: &[OutFile], dest_dir: &Path, max: &FetchMax) -> Result<Vec<(OutFile, PathBuf)>, ProviderError> {
        // the result hosts are not Kie's API: the key never goes there
        net::fetch_files(&self.plain, None, files, dest_dir, &self.rule, max).await
    }

    async fn balance(&self) -> Result<f64, ProviderError> {
        let v = ok_body(self.api.send(self.api.request(Method::GET, Kie::url(&self.base, "api/v1/chat/credit")), HEAD_LIMIT).await?).await?;
        let credits = v["data"].as_f64().ok_or_else(|| ProviderError::Other("the provider's credit answer had no number".to_string()))?;
        Ok((credits * self.usd_per_credit * MICRO).round() / MICRO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_person_allows_one_character_between() {
        for yes in ["real person", "real-person", "realperson", "a real_person here"] {
            assert!(real_person(yes), "{yes}");
        }
        for no in ["real  person", "really a person", "realm", "person"] {
            assert!(!real_person(no), "{no}");
        }
    }

    #[test]
    fn an_upload_may_take_longer_than_an_api_call() {
        assert!(UPLOAD_LIMIT >= Duration::from_secs(600) && UPLOAD_LIMIT > HEAD_LIMIT);
    }
}
