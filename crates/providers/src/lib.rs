//! The provider trait and the adapters. No Tauri and no Postgres types here. A provider key lives only inside an
//! adapter's HTTP client: it is never written to a log line, a `Debug` string or an error text. On a laptop there is
//! no key at all: the adapter is built with a sealed key and sends through the key guard (`guard.rs`).

pub mod catalogue;
pub mod flow;
mod guard;
mod kie;
pub mod net;
mod revana;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
pub use serde_json::{Map, Value};

pub use guard::{Auth, KeyUse, Sealed, GUARD_BODY_MAX, GUARD_EDGE, GUARD_EXPIRED, GUARD_HEADER, GUARD_UNREACHABLE, SEALED_AAD, SEALED_HEADER, TARGET_HEADER};
pub use kie::{kie_body, kie_code, kie_poll};
pub use revana::{revana_body, revana_error, revana_poll};

/// The models the adapters can send, by the app's own ids. A job that names another one is refused before anything
/// is sent.
pub const SEEDANCE: &str = "seedance-2.5";
pub const KLING: &str = "kling-4.0";
pub const NANO_BANANA: &str = "nano-banana-2.1";
pub const SEEDREAM: &str = "seedream-5.5";

/// Whether the adapters have a builder of their own for `model` (the first four models). Every other model is sent
/// from its provider's own description of it (`Job.spec`).
pub fn knows_model(model: &str) -> bool {
    matches!(model, SEEDANCE | KLING | NANO_BANANA | SEEDREAM)
}

/// Whether `model` makes pictures: its result files are pictures, not videos.
pub fn makes_pictures(model: &str) -> bool {
    matches!(model, NANO_BANANA | SEEDREAM)
}

/// A reference already uploaded to the provider (`url` comes from `upload_reference`).
#[derive(Clone, Debug, PartialEq)]
pub struct JobRef {
    /// image | video | audio | start | end | source
    pub role: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub model: String,
    pub mode: String,
    pub prompt: String,
    /// Normalized, neutral parameter ids (`duration`, `aspect_ratio`, `resolution`, `sound`, ...).
    pub params: Map<String, Value>,
    pub refs: Vec<JobRef>,
    pub max_cost_usd: Option<f64>,
    /// How this provider wants the model's request written (`catalogue::Mapped::spec`, kept with the provider's price
    /// of the model). `Null` for the first models, which have a builder of their own.
    pub spec: Value,
}

/// A reference at the provider: the address to put in a `JobRef`, and when the provider deletes it (`None`: it does
/// not say).
#[derive(Clone, Debug, PartialEq)]
pub struct Uploaded {
    pub url: String,
    pub expires_at: Option<SystemTime>,
}

pub struct RefUpload<'a> {
    pub path: &'a Path,
    pub filename: &'a str,
    pub content_type: &'a str,
    pub bytes: u64,
}

/// A refusal in the neutral words of the generation's `error_code` / `error_reason`; `detail` is the raw
/// `code: reason` for the server's own log.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: String,
    pub reason: String,
    pub detail: String,
}

/// What a result file is: the video, the picture a picture model made, or the last frame some providers return beside
/// a video.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutKind {
    Video,
    LastFrame,
    Image,
}

impl OutKind {
    /// The result itself (a video or a picture), not something that comes beside it.
    pub fn is_result(self) -> bool {
        matches!(self, OutKind::Video | OutKind::Image)
    }
}

/// One result file the provider gave: its kind and the address to fetch it from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutFile {
    pub kind: OutKind,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Poll {
    Queued,
    Running { progress: Option<u8> },
    Succeeded { files: Vec<OutFile>, cost_usd: Option<f64> },
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProviderError {
    Busy { retry_after: Option<Duration> },
    Refused(Failure),
    Invalid(String),
    Auth,
    Network(String),
    /// An answer code the adapter has no other word for (a 404, a 500, ...): `status` tells a definite refusal (4xx) from
    /// a passing server fault (5xx).
    Http { status: u16, message: String },
    Other(String),
    /// The account has no credit left.
    NoCredit,
    /// A download passed its byte limit (the size is not repeated: only the limit).
    TooLarge { limit: u64 },
    /// An address the provider gave that the server will not fetch; the words never repeat the address.
    BadUrl(String),
    /// The provider would charge more than the request may cost (`Job.max_cost_usd`): nothing was made. It is not
    /// busy: waiting changes nothing, a higher ceiling (its own quote) does.
    OverCeiling,
    /// The key guard's own trouble, on a laptop: it refused (`code` is its own, `guard_...`), its service answered by
    /// itself, or it cannot be reached. The provider gave no answer and its key is not to blame. `sent`: the request
    /// may have been passed on to the provider all the same (never true for a refusal of the guard before it called).
    Guard { code: String, sent: bool, message: String },
}

/// The largest reference file a provider takes, by kind (decimal MB: n x 1,000,000).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefLimits {
    pub image_bytes: u64,
    pub video_bytes: u64,
    pub audio_bytes: u64,
}

impl RefLimits {
    /// The smallest limits any provider has (Revana's): the default of an adapter that names none.
    pub const SMALLEST: RefLimits = RefLimits { image_bytes: 30_000_000, video_bytes: 50_000_000, audio_bytes: 15_000_000 };

    /// The limit for a file of this media type; a type that is no picture, video or sound gets the smallest limit.
    pub fn for_type(&self, content_type: &str) -> u64 {
        let t = content_type.trim().to_ascii_lowercase();
        if t.starts_with("image/") {
            self.image_bytes
        } else if t.starts_with("video/") {
            self.video_bytes
        } else if t.starts_with("audio/") {
            self.audio_bytes
        } else {
            self.image_bytes.min(self.video_bytes).min(self.audio_bytes)
        }
    }
}

/// An RFC 3339 time (`2026-11-26T10:00:00Z`, `...+05:00`, with or without fractions) as a `SystemTime`; `None` for
/// anything else.
pub fn rfc3339_time(text: &str) -> Option<SystemTime> {
    chrono::DateTime::parse_from_rfc3339(text.trim()).ok().map(SystemTime::from)
}

/// Refuses a reference above `limits` before anything is sent: the larger of the declared size and the file's own.
pub(crate) async fn check_ref_size(file: &RefUpload<'_>, limits: &RefLimits) -> Result<u64, ProviderError> {
    let on_disk = tokio::fs::metadata(file.path).await.map_err(|_| ProviderError::Other("the reference file could not be read".to_string()))?.len();
    let limit = limits.for_type(file.content_type);
    if on_disk.max(file.bytes) > limit {
        return Err(ProviderError::Invalid(format!("the reference file is larger than the provider takes ({} MB)", limit / 1_000_000)));
    }
    Ok(on_disk)
}

/// The byte limits of a download: a result video, and a picture (a result picture or a last frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FetchMax {
    pub video_bytes: u64,
    pub image_bytes: u64,
}

/// A reference as the server knows it before anything is uploaded (its own probe, never the editor's claim).
#[derive(Clone, Debug, PartialEq)]
pub struct RefFacts {
    /// image | video | audio | start | end | source
    pub role: String,
    /// image | video | audio
    pub kind: String,
    /// The file's extension, lower case (`png`, `mp4`, ...).
    pub ext: String,
    pub bytes: u64,
    /// 0 when not known.
    pub width: u32,
    pub height: u32,
    /// 0 when not known (and for a picture).
    pub duration_ms: u32,
}

/// A request before it is sent: what `Provider::refuses` judges.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    pub model: &'a str,
    pub mode: &'a str,
    pub prompt: &'a str,
    /// Normalized, neutral parameter ids, as in `Job.params`.
    pub params: &'a Map<String, Value>,
    pub refs: &'a [RefFacts],
}

impl Ask<'_> {
    /// The text value of a parameter ("" when it is missing or no text).
    pub fn text(&self, id: &str) -> &str {
        self.params.get(id).and_then(Value::as_str).unwrap_or("")
    }
}

/// A megabyte as the providers count it.
pub const MB: u64 = 1_000_000;

/// Why a reference picture is outside `min..=max` pixels a side, or outside the shapes a provider takes (width
/// divided by height from 0.4 to 2.5), as a sentence; `None` when it fits or its size is not known.
pub(crate) fn picture_shape_problem(r: &RefFacts, min: u32, max: u32) -> Option<String> {
    if r.width == 0 || r.height == 0 {
        return None;
    }
    let (short, long) = (r.width.min(r.height), r.width.max(r.height));
    if short < min || long > max {
        return Some(format!("A reference picture must be {min} to {max} pixels on each side. One of yours is {} x {}.", r.width, r.height));
    }
    let shape = f64::from(r.width) / f64::from(r.height);
    if !(0.4..=2.5).contains(&shape) {
        return Some(format!(
            "A reference picture cannot be more than 2.5 times as wide as it is high, or as high as it is wide. One of yours is {} x {}.",
            r.width, r.height
        ));
    }
    None
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Busy { .. } => write!(f, "the provider is busy"),
            ProviderError::Refused(x) => write!(f, "the provider refused: {}", x.detail),
            ProviderError::Invalid(m) => write!(f, "the provider rejected the input: {m}"),
            ProviderError::Auth => write!(f, "the provider did not accept the key"),
            ProviderError::Network(m) => write!(f, "network problem: {m}"),
            ProviderError::Http { message, .. } => write!(f, "{message}"),
            ProviderError::Other(m) => write!(f, "{m}"),
            ProviderError::NoCredit => write!(f, "the provider account has no credit"),
            ProviderError::TooLarge { .. } => write!(f, "the provider's file is larger than allowed"),
            ProviderError::BadUrl(why) => write!(f, "{why}"),
            ProviderError::OverCeiling => write!(f, "the provider would charge more than this request may cost"),
            ProviderError::Guard { message, .. } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for ProviderError {}

#[async_trait]
pub trait Provider: Send + Sync + std::fmt::Debug {
    /// "revana" | "kie" | "flow"
    fn id(&self) -> &'static str;
    /// The options `model` has on this provider only: "return_last_frame", "web_search". None for a model without any.
    fn caps(&self, model: &str) -> &'static [&'static str];
    fn idempotent_submit(&self) -> bool;
    /// The largest reference the provider's upload takes, by kind. What one model takes on top of that (file types,
    /// lengths, sizes in pixels) is `refuses`.
    fn ref_limits(&self) -> RefLimits {
        RefLimits::SMALLEST
    }
    /// The seconds an "auto" duration of `model` is held as (the provider's default or longest length for it).
    fn auto_seconds(&self, _model: &str) -> u32 {
        5
    }
    /// Why this provider cannot make the request: one plain sentence for the editor (it never names the provider), or
    /// `None` when it can. Asked before anything is uploaded or sent, so a file type, a length or a setting the
    /// provider does not take never costs an upload.
    fn refuses(&self, _ask: &Ask<'_>) -> Option<String> {
        None
    }
    /// The seconds of input video the provider bills for `model` when the output is `output_s` long and the input
    /// videos are `input_s` together: its own counting rule (their own length when it has none).
    fn billed_input_seconds(&self, _model: &str, _output_s: u32, input_s: u32) -> u32 {
        input_s
    }
    /// Uploads a file; returns the url to put in a `JobRef` and when the provider's copy goes away.
    async fn upload_reference(&self, file: &RefUpload<'_>) -> Result<Uploaded, ProviderError>;
    async fn estimate(&self, job: &Job) -> Result<f64, ProviderError>;
    /// Returns the provider's task id.
    async fn submit(&self, job: &Job, idempotency_key: &str) -> Result<String, ProviderError>;
    async fn poll(&self, task_id: &str) -> Result<Poll, ProviderError>;
    /// Downloads every output to `dest_dir/<n>.mp4` (a video, at most `max.video_bytes`), `dest_dir/<n>.img` (a result
    /// picture, at most `max.image_bytes`; its type is read from its first bytes later) or `dest_dir/<n>.jpg` (a last
    /// frame, at most `max.image_bytes`), n = the file's place in `files`.
    /// Returns every file that was fetched, each with its path, in order. A failed video or picture fails the call and
    /// leaves no file behind. A failed last frame (too large, refused address, 404, network) is only logged (never
    /// with the address) and skipped: its file is not in the answer and no partial file of it is left.
    async fn fetch_outputs(&self, task_id: &str, files: &[OutFile], dest_dir: &Path, max: &FetchMax) -> Result<Vec<(OutFile, PathBuf)>, ProviderError>;
    async fn balance(&self) -> Result<f64, ProviderError>;
    /// The provider's own list of models with their settings and this account's prices, as it answers it; an error
    /// for a provider that has no such list. A read: nothing is made and nothing is charged.
    async fn catalogue(&self) -> Result<Value, ProviderError> {
        Err(ProviderError::Other("this provider has no list of models".to_string()))
    }
}

/// `options` is the provider account's `options` JSON (`download_hosts`, upload host, credit rate, ...). `local_ok`
/// (development and the stand-in only) lets loopback addresses and `http` through the address checks of `net`.
/// The adapter has the key itself: for the team server's own calls only. A laptop builds with `build_with`.
pub fn build(provider: &str, base_url: &str, key: &str, options: &Value, local_ok: bool) -> Result<Arc<dyn Provider>, String> {
    build_with(provider, base_url, Auth::Key(key.to_string()), options, local_ok)
}

/// `build`, with what the adapter calls its provider with: the key itself (the team server), or a sealed key and the
/// key guard that opens it (a laptop, which never holds a key).
pub fn build_with(provider: &str, base_url: &str, auth: Auth, options: &Value, local_ok: bool) -> Result<Arc<dyn Provider>, String> {
    match provider {
        "revana" => Ok(Arc::new(revana::Revana::new(base_url, auth, options, local_ok)?)),
        "kie" => Ok(Arc::new(kie::Kie::new(base_url, auth, options, local_ok)?)),
        // Google Flow has no key and no address: the server's adapter only answers what may be asked (`flow.rs`)
        flow::PROVIDER => Ok(Arc::new(flow::Flow)),
        other => Err(format!("unknown provider {other}")),
    }
}

/// What the key guard must know to let `key` through for this provider account: the hosts the adapter calls with the
/// key (the API's, and the upload host when uploads carry the key) and the headers that carry it. The team server
/// seals this for a laptop; the adapters say it, so the two cannot drift apart.
pub fn key_use(provider: &str, base_url: &str, key: &str, options: &Value) -> Result<KeyUse, String> {
    match provider {
        "revana" => revana::key_use(base_url, key),
        "kie" => kie::key_use(base_url, key, options),
        other => Err(format!("unknown provider {other}")),
    }
}
