//! A local stand-in for the video providers: it imitates Revana (real status codes, idempotency key, uploads,
//! a redirecting content route) and Kie (always HTTP 200, the body's `code` tells, no idempotency) on two
//! local listeners (API and file host). A development and test tool: never part of the installer or the server image.
//! It plays the four models under each shape's own names (Seedance 2.5, Kling 4.0, Nano Banana 2.1, Seedream 5.5),
//! refuses a field a model does not have, and answers a picture model with a picture (a sample's first picture).
//! Jobs live in memory and are steered by hashtags in the prompt (`#fail`, `#refuse`, `#error`, `#timeout`, `#busy`,
//! `#slow`, `#garbage`, `#late-busy`, `#inside`, `#nocredit`, `#dear` for a price above the list price, `#surprise`
//! for one the quote does not tell of, and `#down-revana` / `#down-kie` for one shape only).

mod jobs;
mod kie;
mod revana;
pub mod testutil;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Router;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use jobs::{Jobs, Phase, Steer};

pub struct Options {
    pub api: SocketAddr,
    pub files: SocketAddr,
    /// Result videos; each job returns the one whose width / height is nearest to the asked ratio.
    pub samples: Vec<PathBuf>,
    pub job_ms: u64,
    pub key: String,
}

/// What the stand-in has seen (for tests).
#[derive(Default)]
pub struct Stats {
    /// Create calls (a refused or replayed call counts).
    pub creates: AtomicU64,
    /// Distinct jobs made.
    pub jobs: AtomicU64,
    /// Creates answered 409 (Revana: the same idempotency key with another body).
    pub conflicts: AtomicU64,
    /// Uploads stored.
    pub uploads: AtomicU64,
    /// Upload tickets issued (Revana's first upload step).
    pub tickets: AtomicU64,
    /// Status polls.
    pub polls: AtomicU64,
    /// Requests that reached the file host with an `Authorization` header.
    pub key_on_file_host: AtomicU64,
}

pub struct Standin {
    /// `http://127.0.0.1:<port>`
    pub api: String,
    /// `http://127.0.0.1:<port>`
    pub files: String,
    pub stats: Arc<Stats>,
    tasks: Vec<JoinHandle<()>>,
}

impl Standin {
    pub async fn stop(self) {
        for t in &self.tasks {
            t.abort();
        }
        for t in self.tasks {
            let _ = t.await;
        }
    }
}

pub(crate) struct Sample {
    pub path: PathBuf,
    pub ratio: f64,
    pub width: u32,
    pub height: u32,
    /// The sample's first picture as a JPEG (Kie's last frame).
    pub jpeg: Vec<u8>,
}

/// The list of models the stand-in answers when it is given none: the four first models and a few others of every
/// kind of form, with made-up prices.
const SAMPLE_CATALOGUE: &str = include_str!("sample-catalogue.json");

/// Shared by every handler.
pub(crate) struct Ctx {
    /// What `GET /v1/models` answers: Revana's own list as a file gave it, or the small sample.
    pub catalogue: serde_json::Value,
    pub key: String,
    pub api: String,
    pub files: String,
    pub samples: Vec<Sample>,
    pub jobs: Jobs,
    pub stats: Arc<Stats>,
}

impl Ctx {
    /// Whether the request carries the right bearer key.
    pub fn authorized(&self, h: &HeaderMap) -> bool {
        h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) == Some(format!("Bearer {}", self.key).as_str())
    }

    pub fn file_url(&self, id: &str, name: &str) -> String {
        let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
        format!("{}/f/{id}/{name}", self.files)
    }

    /// The bytes and type of a succeeded job's result.
    fn result(&self, id: &str) -> Option<(&'static str, Vec<u8>)> {
        let v = self.jobs.view(id)?;
        if v.phase != Phase::Succeeded {
            return None;
        }
        if v.steer == Steer::Garbage {
            return Some(("text/html", b"<html>error</html>".to_vec()));
        }
        std::fs::read(&self.samples[v.sample].path).ok().map(|b| ("video/mp4", b))
    }

    /// The last frame of a succeeded job that asked for one.
    fn last_frame(&self, id: &str) -> Option<Vec<u8>> {
        let v = self.jobs.view(id)?;
        (v.phase == Phase::Succeeded && v.last_frame).then(|| self.samples[v.sample].jpeg.clone())
    }

    /// The picture a succeeded picture job made: the first picture of the sample nearest to the asked shape.
    fn picture(&self, id: &str) -> Option<(&'static str, Vec<u8>)> {
        let v = self.jobs.view(id)?;
        if v.phase != Phase::Succeeded || !v.picture {
            return None;
        }
        if v.steer == Steer::Garbage {
            return Some(("text/html", b"<html>error</html>".to_vec()));
        }
        Some(("image/jpeg", self.samples[v.sample].jpeg.clone()))
    }
}

/// The first picture of a video as JPEG bytes.
async fn first_frame_jpeg(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let out = tokio::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2", "-c:v", "mjpeg", "pipe:1"])
        .output()
        .await
        .map_err(|e| format!("could not run ffmpeg: {e}"))?;
    if !out.status.success() || !out.stdout.starts_with(&[0xff, 0xd8]) {
        return Err(format!("could not take the first picture of {}", path.display()));
    }
    Ok(out.stdout)
}

/// The width and height of a video's first picture stream.
async fn probe_size(path: &std::path::Path) -> Result<(u32, u32), String> {
    let out = tokio::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x"])
        .arg(path)
        .output()
        .await
        .map_err(|e| format!("could not run ffprobe: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (w, h) = text.trim().split_once('x').ok_or_else(|| format!("could not read the size of {}", path.display()))?;
    let (w, h): (u32, u32) = (w.trim().parse().map_err(|_| "bad width".to_string())?, h.trim().parse().map_err(|_| "bad height".to_string())?);
    if w == 0 || h == 0 {
        return Err(format!("{} has no picture", path.display()));
    }
    Ok((w, h))
}

static LOG: AtomicBool = AtomicBool::new(false);

/// From now on every request is one line on standard output: the time, the listener, the method, the path, whether
/// the key came with it (`ok`, `wrong` or `none`; never the key) and the answer's status. The stand-in program turns
/// it on, so a development stack can show that the key reached the API and never the file host.
pub fn log_requests() {
    LOG.store(true, Ordering::SeqCst);
}

async fn logged(State((ctx, listener)): State<(Arc<Ctx>, &'static str)>, req: Request, next: Next) -> Response {
    if !LOG.load(Ordering::Relaxed) {
        return next.run(req).await;
    }
    let key = match req.headers().get(header::AUTHORIZATION) {
        None => "none",
        Some(_) if ctx.authorized(req.headers()) => "ok",
        Some(_) => "wrong",
    };
    let (method, path) = (req.method().clone(), req.uri().path().to_string());
    let answer = next.run(req).await;
    println!("{} {listener} {method} {path} key={key} -> {}", jobs::rfc3339(jobs::now_ms()), answer.status().as_u16());
    answer
}

pub async fn serve(o: Options) -> Result<Standin, String> {
    serve_with(o, None).await
}

/// `serve`, answering `GET /v1/models` with `catalogue` (a saved answer of Revana's own list: `{data: [...]}`) and
/// making results for every video and picture model of it. `None`: the small built-in sample.
pub async fn serve_with(o: Options, catalogue: Option<serde_json::Value>) -> Result<Standin, String> {
    let catalogue = match catalogue {
        Some(c) if c["data"].is_array() => c,
        Some(_) => return Err("the list of models must be an object with a data list".to_string()),
        None => serde_json::from_str(SAMPLE_CATALOGUE).map_err(|e| format!("the built-in list of models is broken: {e}"))?,
    };
    if o.samples.is_empty() {
        return Err("the stand-in needs at least one sample video".to_string());
    }
    for (name, a) in [("api", o.api), ("files", o.files)] {
        if !a.ip().is_loopback() {
            return Err(format!("the stand-in only listens on a loopback address, not {a} ({name})"));
        }
    }
    let mut samples = Vec::new();
    for p in &o.samples {
        let (width, height) = probe_size(p).await?;
        let jpeg = first_frame_jpeg(p).await?;
        samples.push(Sample { ratio: f64::from(width) / f64::from(height), width, height, jpeg, path: p.clone() });
    }
    let api_l = TcpListener::bind(o.api).await.map_err(|e| format!("could not listen on {}: {e}", o.api))?;
    let files_l = TcpListener::bind(o.files).await.map_err(|e| format!("could not listen on {}: {e}", o.files))?;
    let api = format!("http://{}", api_l.local_addr().map_err(|e| e.to_string())?);
    let files = format!("http://{}", files_l.local_addr().map_err(|e| e.to_string())?);
    let stats = Arc::new(Stats::default());
    let jobs = Jobs::new(o.job_ms);
    jobs.set_catalogue(&catalogue);
    let ctx = Arc::new(Ctx { catalogue, key: o.key, api: api.clone(), files: files.clone(), samples, jobs, stats: stats.clone() });

    let api_app = Router::new().merge(revana::routes()).merge(kie::routes()).with_state(ctx.clone()).layer(axum::middleware::from_fn_with_state((ctx.clone(), "api"), logged));
    let files_app = Router::new().fallback(file_host).with_state(ctx.clone()).layer(axum::middleware::from_fn_with_state((ctx, "files"), logged));
    let t1 = tokio::spawn(async move {
        let _ = axum::serve(api_l, api_app).await;
    });
    let t2 = tokio::spawn(async move {
        let _ = axum::serve(files_l, files_app).await;
    });
    Ok(Standin { api, files, stats, tasks: vec![t1, t2] })
}

fn plain(status: StatusCode, content_type: &str, body: Vec<u8>) -> Response {
    (status, [(header::CONTENT_TYPE, content_type.to_string())], body).into_response()
}

/// The file host: `PUT /u/<id>` (an issued upload, needs `x-upload-token`), `GET /f/<id>/<name>` (an upload),
/// `GET /r/<job>.mp4` (a result video), `GET /r/<job>.jpg` (Kie's last frame), `GET /p/<job>.jpg` (a result picture).
/// It never takes the API key: a request with an `Authorization` header is refused.
async fn file_host(State(ctx): State<Arc<Ctx>>, req: Request) -> Response {
    if req.headers().contains_key(header::AUTHORIZATION) {
        ctx.stats.key_on_file_host.fetch_add(1, Ordering::SeqCst);
        return plain(StatusCode::BAD_REQUEST, "text/plain", b"the key does not belong here".to_vec());
    }
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let token = req.headers().get("x-upload-token").and_then(|v| v.to_str().ok()).map(str::to_string);
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (&method, parts.as_slice()) {
        (&Method::PUT, ["u", id]) => {
            let Ok(bytes) = axum::body::to_bytes(req.into_body(), 1 << 30).await else {
                return plain(StatusCode::BAD_REQUEST, "text/plain", b"bad body".to_vec());
            };
            if ctx.jobs.store_upload(id, token.as_deref(), true, bytes.to_vec()) {
                ctx.stats.uploads.fetch_add(1, Ordering::SeqCst);
                plain(StatusCode::OK, "text/plain", Vec::new())
            } else {
                plain(StatusCode::FORBIDDEN, "text/plain", b"unknown upload or wrong token".to_vec())
            }
        }
        (&Method::GET, ["f", id, _name]) => match ctx.jobs.upload(id) {
            Some((ct, data)) => plain(StatusCode::OK, &ct, data),
            None => plain(StatusCode::NOT_FOUND, "text/plain", Vec::new()),
        },
        (&Method::GET, ["p", file]) => match ctx.picture(file.trim_end_matches(".jpg")) {
            Some((ct, data)) => plain(StatusCode::OK, ct, data),
            None => plain(StatusCode::NOT_FOUND, "text/plain", Vec::new()),
        },
        (&Method::GET, ["r", file]) if file.ends_with(".jpg") => match ctx.last_frame(file.trim_end_matches(".jpg")) {
            Some(data) => plain(StatusCode::OK, "image/jpeg", data),
            None => plain(StatusCode::NOT_FOUND, "text/plain", Vec::new()),
        },
        (&Method::GET, ["r", file]) => {
            let id = file.strip_suffix(".mp4").unwrap_or(file);
            match ctx.result(id) {
                Some((ct, data)) => plain(StatusCode::OK, ct, data),
                None => plain(StatusCode::NOT_FOUND, "text/plain", Vec::new()),
            }
        }
        _ => plain(StatusCode::NOT_FOUND, "text/plain", Vec::new()),
    }
}
