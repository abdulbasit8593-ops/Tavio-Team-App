//! The in-memory jobs and the rules both provider shapes share.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::Sample;

/// How a prompt's hashtags steer a job.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Steer {
    Normal,
    Fail,
    Refuse,
    Error,
    Timeout,
    Garbage,
    /// Taken, then fails as busy at 40 %.
    LateBusy,
    /// Succeeds, but the result address is inside a private network.
    Inside,
}

impl Steer {
    fn of(prompt: &str) -> Steer {
        for (tag, s) in [
            ("#fail", Steer::Fail),
            ("#refuse", Steer::Refuse),
            ("#error", Steer::Error),
            ("#timeout", Steer::Timeout),
            ("#garbage", Steer::Garbage),
            ("#late-busy", Steer::LateBusy),
            ("#inside", Steer::Inside),
        ] {
            if prompt.contains(tag) {
                return s;
            }
        }
        Steer::Normal
    }

    /// The share of the job's time at which it fails; `None` when it never fails.
    fn fails_at(self) -> Option<f64> {
        match self {
            Steer::Fail | Steer::Refuse | Steer::LateBusy => Some(0.4),
            Steer::Error => Some(0.6),
            _ => None,
        }
    }
}

/// Whether the create body's prompt carries `tag` (the tags checked before a job is made: `#down-revana`,
/// `#down-kie`, `#nocredit`).
pub fn tagged(body: &Value, tag: &str) -> bool {
    body["input"]["prompt"].as_str().is_some_and(|p| p.contains(tag))
}

/// The model a create call asks for, whichever name the provider shape gives it: Seedance 2.5, Kling 4.0, or one of
/// the two picture models.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Family {
    Seedance,
    Kling,
    NanoBanana,
    Seedream,
}

impl Family {
    /// By the model name of either shape (`bytedance/seedance-2-5`, `kling-4.0/keyframe-to-video`, `nano-banana-2.1`,
    /// `seedream/5-5-text-to-image`, ...); `None` for a name that is none of the four.
    pub fn of(model: &str) -> Option<Family> {
        let m = model.to_ascii_lowercase();
        if m.contains("seedance") {
            Some(Family::Seedance)
        } else if m.contains("kling") {
            Some(Family::Kling)
        } else if m.contains("nano-banana") {
            Some(Family::NanoBanana)
        } else if m.contains("seedream") {
            Some(Family::Seedream)
        } else {
            None
        }
    }

    /// Whether the model makes a picture, not a video.
    pub fn picture(self) -> bool {
        matches!(self, Family::NanoBanana | Family::Seedream)
    }
}

/// The first field of `input` that is not one of `allowed` (both real providers refuse a field a model does not
/// have, so a wrong request builder shows here and not at the first paid call).
pub fn unknown_field(input: &Value, allowed: &[&str]) -> Option<String> {
    input.as_object()?.keys().find(|k| !allowed.contains(&k.as_str())).cloned()
}

/// The private-network address a `#inside` job returns.
pub const INSIDE_URL: &str = "http://10.1.2.3/r.mp4";

/// Where a job is at a moment.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// Queued; `true` in the second half of the queue time.
    Queued(bool),
    Running(u8),
    Succeeded,
    Failed(Steer),
}

pub struct Job {
    pub created: Instant,
    /// Milliseconds since 1970 at the create call.
    pub created_ms: u64,
    pub steer: Steer,
    pub total_ms: u64,
    pub sample: usize,
    pub cost: f64,
    pub seconds: f64,
    pub audio: bool,
    pub model: String,
    /// The create body as it came (Revana's idempotency check; Kie's `param`).
    pub body: Value,
    /// Kie's `return_last_frame`.
    pub last_frame: bool,
    /// The result is a picture (a picture model): the sample's first picture instead of the sample video.
    pub picture: bool,
}

impl Job {
    pub fn phase(&self) -> Phase {
        let e = self.created.elapsed().as_millis() as f64;
        let t = self.total_ms as f64;
        let queued = t / 6.0;
        if let Some(at) = self.steer.fails_at() {
            if e >= t * at {
                return Phase::Failed(self.steer);
            }
        }
        if e < queued {
            return Phase::Queued(e >= queued / 2.0);
        }
        if self.steer == Steer::Timeout {
            return Phase::Running(50);
        }
        if e >= t {
            return Phase::Succeeded;
        }
        Phase::Running((((e - queued) / (t - queued)) * 100.0).clamp(0.0, 99.0) as u8)
    }

    /// Milliseconds since 1970 at which the job ended (succeeded or failed); `None` while it runs.
    pub fn completed_ms(&self) -> Option<u64> {
        let t = self.total_ms as f64;
        match self.phase() {
            Phase::Succeeded => Some(self.created_ms + self.total_ms),
            Phase::Failed(s) => Some(self.created_ms + (t * s.fails_at().unwrap_or(1.0)) as u64),
            _ => None,
        }
    }
}

/// A copy of what a handler needs to answer about a job.
pub struct View {
    pub phase: Phase,
    pub cost: f64,
    pub sample: usize,
    pub steer: Steer,
    pub seconds: f64,
    pub audio: bool,
    pub model: String,
    pub body: Value,
    pub last_frame: bool,
    pub picture: bool,
    pub created_ms: u64,
    pub completed_ms: Option<u64>,
}

/// What the input of a create call asks for.
pub struct Parsed {
    pub prompt: String,
    pub ratio: f64,
    pub seconds: f64,
    pub hd: bool,
    /// The size as it was asked for (`720p`, `2K`, ...; Kie's Seedream calls it `size`); empty when none was.
    pub size: String,
    /// How many input pictures a picture edit brings (`image_urls` or Kie's `image_input`).
    pub pictures: usize,
    pub has_video: bool,
    pub audio: bool,
    pub urls: Vec<String>,
}

fn collect_urls(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) if s.starts_with("http://") || s.starts_with("https://") => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| collect_urls(x, out)),
        Value::Object(o) => o.values().for_each(|x| collect_urls(x, out)),
        _ => {}
    }
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim_end_matches('s').trim().parse().ok()))
}

/// Reads `prompt`, `aspect_ratio` ("9:16"; `adaptive` or missing: 9:16), `duration` (seconds; missing or not above
/// zero, as Kie's -1: 5), the size (`resolution`, or `size`), sound (`audio` or `generate_audio`) and any video input
/// (a non-empty field whose name has "video").
pub fn parse_input(input: &Value) -> Parsed {
    let prompt = input.get("prompt").and_then(Value::as_str).unwrap_or("").to_string();
    let ratio = input
        .get("aspect_ratio")
        .and_then(Value::as_str)
        .and_then(|s| s.split_once(':'))
        .and_then(|(w, h)| Some(w.trim().parse::<f64>().ok()? / h.trim().parse::<f64>().ok()?))
        .filter(|r| *r > 0.0 && r.is_finite())
        .unwrap_or(9.0 / 16.0);
    let seconds = input.get("duration").and_then(number).filter(|s| *s > 0.0).unwrap_or(5.0);
    let size = input.get("resolution").or_else(|| input.get("size")).and_then(Value::as_str).unwrap_or("").to_string();
    let hd = size.starts_with("720");
    let audio = input.get("audio").or_else(|| input.get("generate_audio")).and_then(Value::as_bool).unwrap_or(false);
    let has_video = input.as_object().is_some_and(|o| {
        o.iter().any(|(k, v)| {
            k.contains("video")
                && match v {
                    Value::Null => false,
                    Value::String(s) => !s.is_empty(),
                    Value::Array(a) => !a.is_empty(),
                    _ => true,
                }
        })
    });
    let pictures = ["image_urls", "image_input"].iter().filter_map(|field| input.get(*field).and_then(Value::as_array)).map(Vec::len).sum();
    let mut urls = Vec::new();
    collect_urls(input, &mut urls);
    Parsed { prompt, ratio, seconds, hd, size, pictures, has_video, audio, urls }
}

/// Seedance 2.5: seconds x 0.09 (480p) or 0.21 (720p); with a video input 0.06 or 0.15.
pub fn cost_of(p: &Parsed) -> f64 {
    let rate = match (p.hd, p.has_video) {
        (false, false) => 0.09,
        (true, false) => 0.21,
        (false, true) => 0.06,
        (true, true) => 0.15,
    };
    (p.seconds * rate * 10_000.0).round() / 10_000.0
}

/// One of four rates, by whether the bigger size was asked for and whether the job brings input video.
fn rate(big: bool, has_video: bool, plain: (f64, f64), with_video: (f64, f64)) -> f64 {
    let (small_size, big_size) = if has_video { with_video } else { plain };
    if big {
        big_size
    } else {
        small_size
    }
}

/// What a job costs at Kie's list prices, when `model` is one of Kie's own names of Kling 4.0, Nano Banana 2.1 or
/// Seedream 5.5 (`docs/v2/providers.md`, sections 6.3 and 7): Kling seconds x 0.1425 (720p) or 0.2125 (1080p), and
/// with input video twice the output seconds x 0.085 or 0.1275; a Nano Banana picture 0.02, 0.03 (2K) or 0.045 (4K);
/// a Seedream picture 0.018 or 0.0315 (2K), plus 0.0072 for each input picture. `None` for any other name.
fn kie_list(model: &str, p: &Parsed) -> Option<f64> {
    Some(match model {
        "kling-4.0/reference-to-video" | "kling-4.0/keyframe-to-video" => {
            let billed = if p.has_video { p.seconds * 2.0 } else { p.seconds };
            billed * rate(p.size.starts_with("1080"), p.has_video, (0.1425, 0.2125), (0.085, 0.1275))
        }
        "nano-banana-2-1" => match p.size.as_str() {
            "4K" => 0.045,
            "2K" => 0.03,
            _ => 0.02,
        },
        "seedream/5-5-text-to-image" | "seedream/5-5-image-to-image" => (if p.size == "2K" { 0.0315 } else { 0.018 }) + 0.0072 * p.pictures as f64,
        _ => return None,
    })
}

/// What a job of `model` costs. Under Kie's own names of the three newer models: Kie's list price (`kie_list`).
/// Else Revana's list prices: Seedance 2.5 as `cost_of` (under Kie's name of it too, as ever); Kling 4.0 seconds x
/// 0.135 (720p) or 0.20 (1080p), with a video input 0.08 or 0.12; a Nano Banana 2.1 picture 0.03 (4K: 0.04); a
/// Seedream 5.5 picture 0.02 (2K: 0.055). A prompt with `#dear` costs half as much again, as an input the real
/// provider charges more than its list price for (its free quote says so). With `#surprise` only the create does
/// (`at_create`): the quote still says the list price, as when the cheapest way to make it is gone meanwhile.
pub fn price_of(model: &str, p: &Parsed, at_create: bool) -> f64 {
    let list = kie_list(model, p).unwrap_or_else(|| match Family::of(model).unwrap_or(Family::Seedance) {
        Family::Seedance => cost_of(p),
        Family::Kling => p.seconds * rate(p.size.starts_with("1080"), p.has_video, (0.135, 0.20), (0.08, 0.12)),
        Family::NanoBanana => {
            if p.size == "4K" {
                0.04
            } else {
                0.03
            }
        }
        Family::Seedream => {
            if p.size == "2K" {
                0.055
            } else {
                0.02
            }
        }
    });
    let dear = if p.prompt.contains("#dear") || (at_create && p.prompt.contains("#surprise")) { 1.5 } else { 1.0 };
    (list * dear * 10_000.0).round() / 10_000.0
}

/// The sample whose width / height is nearest to the asked ratio.
pub fn nearest(samples: &[Sample], ratio: f64) -> usize {
    let mut best = 0;
    let mut dist = f64::MAX;
    for (i, s) in samples.iter().enumerate() {
        let d = (s.ratio.ln() - ratio.ln()).abs();
        if d < dist {
            dist = d;
            best = i;
        }
    }
    best
}

pub enum Created {
    New(String),
    /// The same idempotency key with the same body.
    Replayed(String),
    /// The same idempotency key with another body.
    Conflict,
    Busy,
    UnknownUrl,
    TooCostly,
}

struct Upload {
    token: String,
    content_type: String,
    data: Option<Vec<u8>>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    jobs: HashMap<String, Job>,
    keys: HashMap<String, String>,
    busy: HashMap<String, u32>,
    uploads: HashMap<String, Upload>,
    issued: HashSet<String>,
    /// The video and picture models of the list the stand-in was given, by id.
    listed: HashMap<String, Listed>,
}

pub struct Jobs {
    inner: Mutex<Inner>,
    job_ms: u64,
}

/// Milliseconds since 1970 now.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `2026-11-12T10:00:00Z` for milliseconds since 1970 (UTC, whole seconds).
pub fn rfc3339(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // days since 1970-01-01 to a civil date (Howard Hinnant's algorithm)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rest / 3600, (rest % 3600) / 60, rest % 60)
}

/// A model of the list the stand-in was given: whether it makes pictures, and its price.
#[derive(Clone, Debug)]
pub struct Listed {
    pub picture: bool,
    /// `price.usd` of the list: one figure, or a figure for each tier.
    pub usd: Value,
}

/// The four first models by their own ids: the stand-in plays them as it always did (their own checks and prices).
pub fn first_model(model: &str) -> bool {
    matches!(model, "seedance-2.5" | "kling-4.0" | "nano-banana-2.1" | "seedream-5.5")
}

/// What a request for a model of the list costs, from the list's own price: the tier of its size with sound, of its
/// size, `standard`, the one figure, else the lowest tier; times the seconds for a video.
fn listed_price(l: &Listed, input: &Value, p: &Parsed) -> f64 {
    let size = input.get("resolution").and_then(Value::as_str).unwrap_or("");
    let quality = input.get("quality").and_then(Value::as_str).unwrap_or("");
    let rate = match &l.usd {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::Object(tiers) => {
            let get = |tier: &str| tiers.get(tier).and_then(Value::as_f64);
            let with_sound = if p.audio { get(&format!("{size}+audio")) } else { None };
            with_sound
                .or_else(|| get(size))
                .or_else(|| get(quality))
                .or_else(|| get("standard"))
                .or_else(|| tiers.values().filter_map(Value::as_f64).reduce(f64::min))
                .unwrap_or(0.0)
        }
        _ => 0.0,
    };
    let list = if l.picture { rate } else { rate * p.seconds };
    let dear = if p.prompt.contains("#dear") { 1.5 } else { 1.0 };
    (list * dear * 10_000.0).round() / 10_000.0
}

impl Jobs {
    pub fn new(job_ms: u64) -> Jobs {
        Jobs { inner: Mutex::new(Inner::default()), job_ms }
    }

    /// Takes the video and picture models of a list of models in (`{data: [{id, kind, price}]}`).
    pub fn set_catalogue(&self, catalogue: &Value) {
        let mut g = self.lock();
        for entry in catalogue["data"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let (Some(id), Some(kind)) = (entry["id"].as_str(), entry["kind"].as_str()) else { continue };
            if kind == "video" || kind == "image" {
                g.listed.insert(id.to_string(), Listed { picture: kind == "image", usd: entry["price"]["usd"].clone() });
            }
        }
    }

    /// The model of the list with this id (a video or picture model), when the list has it.
    pub fn listed(&self, model: &str) -> Option<Listed> {
        self.lock().listed.get(model).cloned()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A fresh request id: `req_` and 20 hex digits.
    pub fn request_id(&self) -> String {
        let mut g = self.lock();
        g.next += 1;
        let mix = (now_ms() as u128) << 16 ^ u128::from(g.next).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        format!("req_{:020x}", mix & ((1u128 << 80) - 1))
    }

    /// Makes (or finds again) a job from a create `body` (`model`, `input`, `max_cost_usd`). `prefix` starts the id;
    /// `key` is the idempotency key (Revana only): the same body finds the job again, another body is a conflict.
    /// A `max_cost_usd` below the price refuses the job.
    pub fn create(&self, prefix: &str, body: &Value, key: Option<&str>, samples: &[Sample]) -> Created {
        let mut g = self.lock();
        if let Some(k) = key {
            if let Some(id) = g.keys.get(k) {
                return match g.jobs.get(id) {
                    Some(j) if j.body == *body => Created::Replayed(id.clone()),
                    _ => Created::Conflict,
                };
            }
        }
        let input = body.get("input").unwrap_or(&Value::Null);
        let p = parse_input(input);
        if p.urls.iter().any(|u| !g.issued.contains(u)) {
            return Created::UnknownUrl;
        }
        if p.prompt.contains("#busy") {
            let n = g.busy.entry(p.prompt.clone()).or_insert(0);
            if *n < 2 {
                *n += 1;
                return Created::Busy;
            }
        }
        let model = body.get("model").and_then(Value::as_str).unwrap_or("").to_string();
        let family = Family::of(&model).unwrap_or(Family::Seedance);
        // a model of the list that is not one of the first four: its kind and its price come from the list
        let listed = if first_model(&model) { None } else { g.listed.get(&model).cloned() };
        let cost = match &listed {
            Some(l) => listed_price(l, input, &p),
            None => price_of(&model, &p, true),
        };
        let max_cost = body.get("max_cost_usd").and_then(Value::as_f64);
        if max_cost.is_some_and(|m| cost > m) {
            return Created::TooCostly;
        }
        g.next += 1;
        let id = format!("{prefix}_{:06}", g.next);
        let steer = Steer::of(&p.prompt);
        let total_ms = if p.prompt.contains("#slow") { self.job_ms * 10 } else { self.job_ms };
        let last_frame = input.get("return_last_frame").and_then(Value::as_bool).unwrap_or(false);
        g.jobs.insert(
            id.clone(),
            Job {
                created: Instant::now(),
                created_ms: now_ms(),
                steer,
                total_ms,
                sample: nearest(samples, p.ratio),
                cost,
                seconds: p.seconds,
                audio: p.audio,
                model,
                body: body.clone(),
                last_frame,
                picture: listed.as_ref().map_or(family.picture(), |l| l.picture),
            },
        );
        if let Some(k) = key {
            g.keys.insert(k.to_string(), id.clone());
        }
        Created::New(id)
    }

    /// Checks an input without making a job: its cost for `model`, or `Err` when it names a url the stand-in did not
    /// issue.
    pub fn quote(&self, model: &str, input: &Value) -> Result<f64, ()> {
        let g = self.lock();
        let p = parse_input(input);
        if p.urls.iter().any(|u| !g.issued.contains(u)) {
            return Err(());
        }
        match g.listed.get(model).filter(|_| !first_model(model)) {
            Some(l) => Ok(listed_price(l, input, &p)),
            None => Ok(price_of(model, &p, false)),
        }
    }

    /// Everything about a job.
    pub fn view(&self, id: &str) -> Option<View> {
        let g = self.lock();
        g.jobs.get(id).map(|j| View {
            phase: j.phase(),
            cost: j.cost,
            sample: j.sample,
            steer: j.steer,
            seconds: j.seconds,
            audio: j.audio,
            model: j.model.clone(),
            body: j.body.clone(),
            last_frame: j.last_frame,
            picture: j.picture,
            created_ms: j.created_ms,
            completed_ms: j.completed_ms(),
        })
    }

    /// Issues an upload; returns (id, token, url). `url_of` makes the public url from the id.
    pub fn new_upload(&self, content_type: &str, url_of: impl Fn(&str) -> String) -> (String, String, String) {
        let mut g = self.lock();
        g.next += 1;
        let id = format!("u{:06}", g.next);
        let token = format!("tok-{id}");
        g.uploads.insert(id.clone(), Upload { token: token.clone(), content_type: content_type.to_string(), data: None });
        let url = url_of(&id);
        g.issued.insert(url.clone());
        (id, token, url)
    }

    /// Stores the bytes of an issued upload; `false` when the id is unknown or the token is wrong
    /// (`None` skips the token check: Kie's upload is one call).
    pub fn store_upload(&self, id: &str, token: Option<&str>, check_token: bool, data: Vec<u8>) -> bool {
        let mut g = self.lock();
        match g.uploads.get_mut(id) {
            Some(u) if !check_token || token == Some(u.token.as_str()) => {
                u.data = Some(data);
                true
            }
            _ => false,
        }
    }

    pub fn upload(&self, id: &str) -> Option<(String, Vec<u8>)> {
        let g = self.lock();
        g.uploads.get(id).and_then(|u| u.data.clone().map(|d| (u.content_type.clone(), d)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_as_rfc3339() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_794_477_600_000), "2026-11-12T10:00:00Z");
        assert_eq!(rfc3339(951_782_400_000 + 1_999), "2000-02-29T00:00:01Z");
    }

    #[test]
    fn request_ids_are_req_and_20_hex_digits() {
        let jobs = Jobs::new(10);
        let (a, b) = (jobs.request_id(), jobs.request_id());
        assert_ne!(a, b);
        for id in [a, b] {
            let hex = id.strip_prefix("req_").unwrap();
            assert!(hex.len() == 20 && hex.chars().all(|c| c.is_ascii_hexdigit()), "{id}");
        }
    }
}
