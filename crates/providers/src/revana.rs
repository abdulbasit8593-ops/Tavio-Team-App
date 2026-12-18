//! The Revana-shape adapter: real status codes, `Authorization: Bearer`, an `Idempotency-Key` on create,
//! uploads in two steps (a ticket, then a PUT to the file host) and a `/content` route that redirects.
//!
//! With the key: the upload ticket, the quote, the create, the status, the first hop of a `/content` address and the
//! balance, all on the API's own host (on a laptop these go through the key guard: `guard.rs`). Without a key: the
//! PUT of an upload to its signed address and every result file on a plain link; those go straight to their host.
//!
//! Revana's model ids are the app's own (`seedance-2.5`, `kling-4.0`, `nano-banana-2.1`, `seedream-5.5`). Seedance 2.5
//! has its own input shape; every other model takes one generic shape, which refuses a field it does not have
//! (`docs/v2/providers.md`, sections 4 to 7, read 2026-11-23).

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_LENGTH, RETRY_AFTER};
use reqwest::{Client, Method, Response, Url};
use serde_json::{json, Value};

use crate::guard::{bearer, hosts_of, Keyed};
use crate::net::{self, UrlRule};
use crate::{
    check_ref_size, Ask, Auth, FetchMax, Failure, Job, KeyUse, OutFile, OutKind, Poll, Provider, ProviderError, RefLimits, RefUpload, Uploaded, KLING, NANO_BANANA,
    SEEDANCE, SEEDREAM,
};

/// Picture 30 MB, video 50 MB, sound 15 MB (R1, R2).
const LIMITS: RefLimits = RefLimits { image_bytes: 30_000_000, video_bytes: 50_000_000, audio_bytes: 15_000_000 };
/// The length Revana makes when `duration` is left out (R2).
const AUTO_SECONDS: u32 = 5;
/// The field of the generic shape that carries the pictures of a picture edit. Revana's pages do not say whether an
/// edit wants `image_urls` (its "reference pictures") or `image_url` (its "picture to edit"); a wrong field is
/// refused before anything is charged, so the first real run (or a free quote) settles it.
const EDIT_PICTURES_FIELD: &str = "image_urls";
/// A provider message kept in an error text: at most this many characters.
const MESSAGE_MAX: usize = 300;

/// Connect and headers.
const HEAD_LIMIT: Duration = Duration::from_secs(30);
/// The list of models: a larger answer than any other.
const CATALOGUE_LIMIT: Duration = Duration::from_secs(60);
/// A whole reference upload, answer included (a 200 MB reference on a slow line).
const UPLOAD_LIMIT: Duration = Duration::from_secs(600);

pub struct Revana {
    base: Url,
    /// Every request that needs the key: with the key itself (the team server), or through the key guard (a laptop).
    /// Never follows redirects.
    api: Keyed,
    /// Carries no credentials at all: uploads and downloads on other hosts. Its resolver drops non-public addresses.
    plain: Client,
    /// Where result files may come from (`download_hosts`).
    rule: UrlRule,
    /// Where an upload address may point: the same address checks, but not the download host list.
    upload_rule: UrlRule,
}

impl std::fmt::Debug for Revana {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Revana").field("base", &self.base.as_str()).finish_non_exhaustive()
    }
}

/// The API's address as the adapter and the key guard both read it.
fn base_of(base_url: &str) -> Result<Url, String> {
    Url::parse(base_url.trim_end_matches('/')).map_err(|_| "the provider address is not a valid URL".to_string())
}

/// What the key guard is told of a Revana key: it goes to the API's own host only, as a bearer key.
pub(crate) fn key_use(base_url: &str, key: &str) -> Result<KeyUse, String> {
    Ok(KeyUse { hosts: hosts_of(&[&base_of(base_url)?])?, set: bearer(key) })
}

impl Revana {
    pub fn new(base_url: &str, auth: Auth, options: &Value, local_ok: bool) -> Result<Revana, String> {
        let base = base_of(base_url)?;
        // the key must never travel in clear: plain http only in development (the stand-in)
        match base.scheme() {
            "https" => {}
            "http" if local_ok => {}
            _ => return Err("the provider address must start with https://".to_string()),
        }
        let api = Keyed::new(auth, bearer, local_ok)?;
        let rule = UrlRule::from_options(options, local_ok);
        let plain = net::plain_client(&rule)?;
        let upload_rule = UrlRule { local_ok, hosts: Vec::new() };
        Ok(Revana { base, api, plain, rule, upload_rule })
    }

    fn url(&self, path: &str) -> Url {
        let mut u = self.base.clone();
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

/// Seedance 2.5 (Revana's own shape): text, a first and last frame, references and the clip to edit.
fn seedance_input(job: &Job) -> serde_json::Map<String, Value> {
    let mut input = serde_json::Map::new();
    input.insert("prompt".into(), json!(job.prompt));
    let first = |role: &str| job.refs.iter().find(|r| r.role == role).map(|r| json!(r.url));
    if let Some(u) = first("start") {
        input.insert("image_url".into(), u);
    }
    if let Some(u) = first("end") {
        input.insert("end_image_url".into(), u);
    }
    for (role, field) in [("image", "image_urls"), ("video", "video_urls"), ("audio", "audio_urls")] {
        let list = urls_of(job, role);
        if !list.is_empty() {
            input.insert(field.into(), Value::Array(list));
        }
    }
    if let Some(u) = first("source") {
        input.insert("video_url".into(), u);
    }
    if let Some(r) = text_param(job, "resolution") {
        input.insert("resolution".into(), json!(r));
    }
    if let Some(a) = text_param(job, "aspect_ratio") {
        input.insert("aspect_ratio".into(), json!(if a == "auto" { "adaptive" } else { a }));
    }
    if job.mode != "edit" {
        if let Some(d) = job.params.get("duration").filter(|d| d.is_number()) {
            input.insert("duration".into(), d.clone());
        }
    }
    input.insert("audio".into(), json!(job.params.get("sound").and_then(Value::as_bool).unwrap_or(true)));
    input
}

/// Kling 4.0 in the generic shape: text, reference pictures, or a first and last frame. It always makes sound. The
/// shape has no list of reference videos and no "auto" ratio: "auto" is left out, and `refuses` keeps the rest away.
fn kling_input(job: &Job) -> serde_json::Map<String, Value> {
    let mut input = serde_json::Map::new();
    input.insert("prompt".into(), json!(job.prompt));
    if let Some(r) = text_param(job, "resolution") {
        input.insert("resolution".into(), json!(r));
    }
    if let Some(d) = job.params.get("duration").filter(|d| d.is_number()) {
        input.insert("duration".into(), d.clone());
    }
    if let Some(a) = text_param(job, "aspect_ratio").filter(|a| *a != "auto") {
        input.insert("aspect_ratio".into(), json!(a));
    }
    input.insert("audio".into(), json!(true));
    let first = |role: &str| job.refs.iter().find(|r| r.role == role).map(|r| json!(r.url));
    if let Some(u) = first("start") {
        input.insert("image_url".into(), u);
    }
    if let Some(u) = first("end") {
        input.insert("end_image_url".into(), u);
    }
    let pictures = urls_of(job, "image");
    if !pictures.is_empty() {
        input.insert("image_urls".into(), Value::Array(pictures));
    }
    input
}

/// A picture model in the generic shape: one picture, from text or from the job's pictures. No length and no sound.
fn picture_input(job: &Job) -> serde_json::Map<String, Value> {
    let mut input = serde_json::Map::new();
    input.insert("prompt".into(), json!(job.prompt));
    if let Some(r) = text_param(job, "resolution") {
        input.insert("resolution".into(), json!(r));
    }
    if let Some(a) = text_param(job, "aspect_ratio").filter(|a| *a != "auto") {
        input.insert("aspect_ratio".into(), json!(a));
    }
    input.insert("num_images".into(), json!(1));
    let pictures = urls_of(job, "image");
    if !pictures.is_empty() {
        input.insert(EDIT_PICTURES_FIELD.into(), Value::Array(pictures));
    }
    input
}

/// Whether the job carries Revana's own description of its model (`catalogue::Mapped::spec`).
fn has_spec(job: &Job) -> bool {
    job.spec["shape"].as_str() == Some("generic")
}

/// Any model of Revana's list in the generic shape, written from the model's `spec` and nothing else: the prompt (left
/// out when it is empty, and in a way of making that takes none: an upscaler refuses one), each file under the field
/// its way of making names (`image_url`, `end_image_url`, `image_urls`, `video_url`, `audio_url`), and each setting
/// the model has. "auto" for the shape is the model's own word for it, or no shape at all. An edit of a video keeps
/// the clip's length and sound, so it names neither.
fn generic_input(job: &Job) -> serde_json::Map<String, Value> {
    let mut input = serde_json::Map::new();
    let listed = |list: &str| job.spec[list].as_array().is_some_and(|l| l.iter().any(|m| m.as_str() == Some(job.mode.as_str())));
    if !job.prompt.trim().is_empty() && !listed("no_prompt") {
        input.insert("prompt".into(), json!(job.prompt));
    }
    if let Some(fields) = job.spec["fields"][&job.mode].as_object() {
        for (role, field) in fields.iter().filter_map(|(role, f)| f.as_str().map(|f| (role, f))) {
            let urls = urls_of(job, role);
            if urls.is_empty() {
                continue;
            }
            if field.ends_with("_urls") {
                input.insert(field.into(), Value::Array(urls));
            } else {
                input.insert(field.into(), urls[0].clone());
            }
        }
    }
    for id in ["resolution", "quality"] {
        if let Some(v) = text_param(job, id) {
            input.insert(id.into(), json!(v));
        }
    }
    match text_param(job, "aspect_ratio") {
        Some("auto") => {
            if let Some(word) = job.spec["auto_ratio"].as_str().filter(|_| !listed("no_auto_ratio")) {
                input.insert("aspect_ratio".into(), json!(word));
            }
        }
        Some(a) => {
            input.insert("aspect_ratio".into(), json!(a));
        }
        None => {}
    }
    if job.mode != "edit" {
        if let Some(d) = job.params.get("duration").filter(|d| d.is_number()) {
            input.insert("duration".into(), d.clone());
        }
    }
    if job.spec["audio"].as_bool() == Some(true) && job.mode != "edit" {
        input.insert("audio".into(), json!(job.params.get("sound").and_then(Value::as_bool).unwrap_or(true)));
    }
    if job.spec["one_picture"].as_bool() == Some(true) {
        input.insert("num_images".into(), json!(1));
    }
    input
}

/// The create body for a job, built for its model; `model` is the job's own id. The first four models have a builder
/// of their own; every other model is written from its `spec`. An edit of a video with Seedance 2.5 says so beside
/// the model (`task`). A model with neither gets the prompt only: `submit` refuses it before anything is sent.
pub fn revana_body(job: &Job) -> Value {
    let input = match job.model.as_str() {
        SEEDANCE => seedance_input(job),
        KLING => kling_input(job),
        NANO_BANANA | SEEDREAM => picture_input(job),
        _ if has_spec(job) => generic_input(job),
        _ => serde_json::Map::from_iter([("prompt".to_string(), json!(job.prompt))]),
    };
    let mut body = json!({"model": job.model, "input": Value::Object(input)});
    if job.model == SEEDANCE && job.mode == "edit" {
        body["task"] = json!("video_edit");
    }
    if let Some(m) = job.max_cost_usd {
        body["max_cost_usd"] = json!(m);
    }
    body
}

/// Why Revana cannot make the request, as `Provider::refuses` describes: its Kling 4.0 takes no reference videos and
/// four aspect ratios only (R7); nothing is stated for the other models.
fn revana_refuses(ask: &Ask<'_>) -> Option<String> {
    match ask.model {
        SEEDANCE | NANO_BANANA | SEEDREAM => None,
        KLING if ask.refs.iter().any(|r| r.kind == "video") => Some("Reference videos cannot be used with this model at the moment.".to_string()),
        KLING if matches!(ask.text("aspect_ratio"), "3:4" | "4:3") => {
            Some("This aspect ratio is not available for this model at the moment. Choose 9:16, 16:9, 1:1 or 21:9.".to_string())
        }
        // a model of the list: what it takes is in its form, and the provider's free quote says the rest
        _ => None,
    }
}

/// `Invalid` for a model this adapter cannot send.
fn known(job: &Job) -> Result<(), ProviderError> {
    if crate::knows_model(&job.model) || has_spec(job) {
        Ok(())
    } else {
        Err(ProviderError::Invalid("this model cannot be sent to this provider".to_string()))
    }
}

fn net(e: reqwest::Error) -> ProviderError {
    // Without the URL: nothing about the request is repeated in the text.
    ProviderError::Network(e.without_url().to_string())
}

fn timed_out() -> ProviderError {
    ProviderError::Network("the provider did not answer in time".to_string())
}

/// Sends a request that carries no key (an upload to its signed address).
async fn send_within(rb: reqwest::RequestBuilder, limit: Duration) -> Result<Response, ProviderError> {
    match tokio::time::timeout(limit, rb.send()).await {
        Ok(r) => r.map_err(net),
        Err(_) => Err(timed_out()),
    }
}

/// Turns a non-success answer into the neutral error.
async fn failure_of(r: Response) -> ProviderError {
    let status = r.status().as_u16();
    let retry_after = r.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<u64>().ok()).map(Duration::from_secs);
    let body: Value = match tokio::time::timeout(HEAD_LIMIT, r.bytes()).await {
        Ok(Ok(b)) => serde_json::from_slice(&b).unwrap_or(Value::Null),
        _ => Value::Null,
    };
    revana_error(status, retry_after, &body)
}

fn short(s: &str) -> String {
    s.chars().take(MESSAGE_MAX).collect()
}

/// A Revana error answer in the neutral words (R2): 429 and 503 busy; 402 no credit; 401 and 403 the key or the
/// account; 422 `max_cost_exceeded` over the ceiling (no route within what the request may cost: never "busy"); 422
/// `model_not_available` busy (the model is not there now, which may pass); 400, 413 and other 422 an input the
/// provider will never take; 409 (an idempotency key used with another body) and anything else keep the status.
pub fn revana_error(status: u16, retry_after: Option<Duration>, body: &Value) -> ProviderError {
    let code = body["error"]["code"].as_str().unwrap_or("");
    let message = body["error"]["message"].as_str().unwrap_or("");
    match status {
        429 | 503 => ProviderError::Busy { retry_after },
        402 => ProviderError::NoCredit,
        401 | 403 => ProviderError::Auth,
        422 if code == "max_cost_exceeded" => ProviderError::OverCeiling,
        422 if code == "model_not_available" => ProviderError::Busy { retry_after },
        400 | 413 | 422 => ProviderError::Invalid(short(if message.is_empty() { code } else { message })),
        n => ProviderError::Http { status: n, message: format!("the provider answered {n}{}", if code.is_empty() { String::new() } else { format!(" ({})", word(code)) }) },
    }
}

/// A Generation (R2) in the neutral words. Revana gives no progress; every `output.urls` entry is a video, or a
/// picture when the generation's model is a picture model. A generation that failed because every route left would
/// cost more than the ceiling is `over_ceiling`, not busy.
pub fn revana_poll(v: &Value) -> Result<Poll, ProviderError> {
    match v["status"].as_str().unwrap_or("") {
        "queued" => Ok(Poll::Queued),
        "running" => Ok(Poll::Running { progress: None }),
        "succeeded" => {
            let kind = if crate::makes_pictures(v["model"].as_str().unwrap_or("")) { OutKind::Image } else { OutKind::Video };
            let files: Vec<OutFile> =
                v["output"]["urls"].as_array().map(|a| a.iter().filter_map(|u| u.as_str().map(|u| OutFile { kind, url: u.to_string() })).collect()).unwrap_or_default();
            if files.is_empty() {
                return Err(ProviderError::Other("the provider said done but gave no output".to_string()));
            }
            Ok(Poll::Succeeded { files, cost_usd: v["cost_usd"].as_f64() })
        }
        "failed" => {
            let code = v["error"]["code"].as_str().unwrap_or("");
            let reason = v["error"]["reason"].as_str().unwrap_or("");
            let message = v["error"]["message"].as_str().unwrap_or("");
            let detail = format!("{code}: {}", short(if reason.is_empty() { message } else { reason }));
            let (code, reason) = match code {
                "content_policy" => {
                    let w = word(reason);
                    ("content_policy", if w.is_empty() { "refused".to_string() } else { w })
                }
                // assumption A3: a declined or held-for-review generation is a content refusal
                "model_declined" | "review_required" => ("content_policy", "refused".to_string()),
                "invalid_input" | "reference_changed" => ("invalid_input", "invalid".to_string()),
                "model_busy" | "model_unavailable" | "all_routes_failed" => ("provider_busy", "busy".to_string()),
                "max_cost_exceeded" => ("over_ceiling", "over_ceiling".to_string()),
                "timeout" => ("timeout", "timeout".to_string()),
                _ => ("provider_error", "error".to_string()),
            };
            Ok(Poll::Failed(Failure { code: code.to_string(), reason, detail }))
        }
        other => Err(ProviderError::Other(format!("the provider reported an unknown state \"{}\"", word(other)))),
    }
}

async fn json_of(r: Response) -> Result<Value, ProviderError> {
    if !r.status().is_success() {
        return Err(failure_of(r).await);
    }
    match tokio::time::timeout(HEAD_LIMIT, r.bytes()).await {
        Ok(Ok(b)) => serde_json::from_slice(&b).map_err(|_| ProviderError::Other("the provider's answer was not JSON".to_string())),
        Ok(Err(e)) => Err(net(e)),
        Err(_) => Err(timed_out()),
    }
}

/// A provider-side word kept short and plain (it ends up in `error_reason`); `-` and spaces become `_`.
fn word(s: &str) -> String {
    s.chars()
        .map(|c| if c == '-' || c == ' ' { '_' } else { c })
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(40)
        .collect()
}

#[async_trait]
impl Provider for Revana {
    fn id(&self) -> &'static str {
        "revana"
    }

    fn caps(&self, _model: &str) -> &'static [&'static str] {
        &[]
    }

    fn idempotent_submit(&self) -> bool {
        true
    }

    fn ref_limits(&self) -> RefLimits {
        LIMITS
    }

    fn auto_seconds(&self, _model: &str) -> u32 {
        AUTO_SECONDS
    }

    fn refuses(&self, ask: &Ask<'_>) -> Option<String> {
        revana_refuses(ask)
    }

    /// Seedance 2.5 with reference clips is billed for output plus input seconds, and the input counts as at least
    /// two thirds of the output (R5).
    fn billed_input_seconds(&self, model: &str, output_s: u32, input_s: u32) -> u32 {
        if model == SEEDANCE && input_s > 0 {
            input_s.max((output_s * 2).div_ceil(3))
        } else {
            input_s
        }
    }

    async fn upload_reference(&self, file: &RefUpload<'_>) -> Result<Uploaded, ProviderError> {
        // a file the provider would refuse is never sent (nor is a ticket asked for)
        check_ref_size(file, &LIMITS).await?;
        let ask = self.api.request(Method::POST, self.url("v1/uploads")).json(&json!({"filename": file.filename, "content_type": file.content_type, "bytes": file.bytes}));
        let ticket = json_of(self.api.send(ask, HEAD_LIMIT).await?).await?;
        // the upload address comes from the provider's answer: it gets the same address checks as a download
        let upload_url = net::check_url(ticket["upload_url"].as_str().unwrap_or(""), &self.upload_rule)?;
        let url = ticket["url"].as_str().ok_or_else(|| ProviderError::Other("the provider's upload answer had no url".to_string()))?.to_string();
        // exactly the headers the ticket names (R1), and a content type only when it names none
        let mut headers = HeaderMap::new();
        if let Some(h) = ticket["upload_headers"].as_object() {
            for (k, v) in h {
                if let (Ok(name), Some(Ok(mut val))) = (HeaderName::from_bytes(k.as_bytes()), v.as_str().map(HeaderValue::from_str)) {
                    val.set_sensitive(true);
                    headers.insert(name, val);
                }
            }
        }
        let f = tokio::fs::File::open(file.path).await.map_err(|_| ProviderError::Other("the reference file could not be read".to_string()))?;
        let len = f.metadata().await.map_err(|_| ProviderError::Other("the reference file could not be read".to_string()))?.len();
        let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(f));
        // The whole body goes out inside this call, so it has its own, longer limit than `send`.
        if !headers.contains_key(reqwest::header::CONTENT_TYPE) {
            if let Ok(ct) = HeaderValue::from_str(file.content_type) {
                headers.insert(reqwest::header::CONTENT_TYPE, ct);
            }
        }
        headers.insert(CONTENT_LENGTH, HeaderValue::from(len));
        let r = send_within(self.plain.put(upload_url).headers(headers).body(body), UPLOAD_LIMIT).await?;
        if !r.status().is_success() {
            return Err(failure_of(r).await);
        }
        // the ticket says how long the stored file stays (R2: 14 days); a time that cannot be read is no time
        let expires_at = ticket["expires_at"].as_str().and_then(crate::rfc3339_time);
        Ok(Uploaded { url, expires_at })
    }

    /// The free quote: what this very request costs, which can be more than the list price (a first frame, a short
    /// reference clip). The server holds it and sends it as the ceiling.
    async fn estimate(&self, job: &Job) -> Result<f64, ProviderError> {
        known(job)?;
        let v = json_of(self.api.send(self.api.request(Method::POST, self.url("v1/generations/quote")).json(&revana_body(job)), HEAD_LIMIT).await?).await?;
        v["quoted_usd"].as_f64().ok_or_else(|| ProviderError::Other("the provider's quote had no cost".to_string()))
    }

    async fn submit(&self, job: &Job, idempotency_key: &str) -> Result<String, ProviderError> {
        known(job)?;
        let key = HeaderValue::from_str(idempotency_key).map_err(|_| ProviderError::Invalid("bad idempotency key".to_string()))?;
        let create = self.api.request(Method::POST, self.url("v1/generations")).header("Idempotency-Key", key).json(&revana_body(job));
        let v = json_of(self.api.send(create, HEAD_LIMIT).await?).await?;
        v["id"].as_str().map(str::to_string).ok_or_else(|| ProviderError::Other("the provider's answer had no id".to_string()))
    }

    async fn poll(&self, task_id: &str) -> Result<Poll, ProviderError> {
        let v = json_of(self.api.send(self.api.request(Method::GET, self.url(&format!("v1/generations/{}", safe_id(task_id)?))), HEAD_LIMIT).await?).await?;
        revana_poll(&v)
    }

    async fn fetch_outputs(&self, _task_id: &str, files: &[OutFile], dest_dir: &Path, max: &FetchMax) -> Result<Vec<(OutFile, PathBuf)>, ProviderError> {
        // the key only goes to the provider's own origin, for the first hop (on a laptop through the key guard, which
        // hands the redirect back); every hop is checked
        net::fetch_files(&self.plain, Some((&self.api, &self.base)), files, dest_dir, &self.rule, max).await
    }

    async fn balance(&self) -> Result<f64, ProviderError> {
        let v = json_of(self.api.send(self.api.request(Method::GET, self.url("v1/balance")), HEAD_LIMIT).await?).await?;
        v["available_usd"].as_f64().ok_or_else(|| ProviderError::Other("the provider's balance answer had no number".to_string()))
    }

    /// `GET /v1/models` with the account's key: every model with its settings and this account's own prices.
    async fn catalogue(&self) -> Result<Value, ProviderError> {
        let v = json_of(self.api.send(self.api.request(Method::GET, self.url("v1/models")), CATALOGUE_LIMIT).await?).await?;
        if v["data"].is_array() {
            Ok(v)
        } else {
            Err(ProviderError::Other("the provider's list of models could not be read".to_string()))
        }
    }
}

/// A task id is one path segment of plain characters.
fn safe_id(id: &str) -> Result<&str, ProviderError> {
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) && id != "." && id != ".." {
        Ok(id)
    } else {
        Err(ProviderError::Invalid("bad task id".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_keep_dashes_and_spaces_as_underscores() {
        assert_eq!(word("real-person"), "real_person");
        assert_eq!(word("copyright claim"), "copyright_claim");
        assert_eq!(word("a.b/c;d"), "abcd");
        assert_eq!(word(&"x".repeat(60)).len(), 40);
    }

    #[test]
    fn an_upload_may_take_longer_than_an_api_call() {
        assert!(UPLOAD_LIMIT >= Duration::from_secs(600) && UPLOAD_LIMIT > HEAD_LIMIT);
    }
}
