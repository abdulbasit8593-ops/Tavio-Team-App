//! The model manifest as data, and the rules the composer enforces on a request.
//! The TypeScript mirror in the web view runs the same fixture (`fixtures/composer_cases_v1.json`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    /// The type of generation the model makes: `video` or `image`.
    #[serde(default = "video_kind")]
    pub kind: String,
    pub prompt_max_chars: usize,
    /// The model can work without a prompt (an upscaler, a model that only moves a picture like a clip).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prompt_optional: bool,
    pub modes: Vec<ModeDef>,
    pub inputs: Vec<InputDef>,
    pub params: Vec<ParamDef>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModeDef {
    pub id: String,
    pub tab: String,
    pub inputs: Vec<String>,
    pub required: Vec<String>,
    /// The words on this way's button when the usual ones do not fit ("Upscale a video", "Picture and voice").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputDef {
    pub role: String,
    pub kind: String,
    pub max: u32,
    pub label: String,
    pub plural: String,
    #[serde(default)]
    pub mention: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub requires: Option<String>,
    #[serde(default)]
    pub max_total_ms: Option<u32>,
    /// Names the total in the `refs_too_long` sentence, e.g. "Reference videos".
    #[serde(default)]
    pub total_label: Option<String>,
    #[serde(default)]
    pub min_ms: Option<u32>,
    #[serde(default)]
    pub max_ms: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParamDef {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub place: String,
    pub default: Value,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub presets: Vec<Value>,
    /// A number that can only be one of these (a model that makes 5 or 10 seconds and nothing between). Empty: every
    /// number from `min` to `max`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub needs: Option<String>,
    #[serde(default)]
    pub lock: Option<Lock>,
    /// The only values the managers allow (set by the server in the list it gives editors); absent: every value the
    /// kind accepts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Vec<Value>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lock {
    pub modes: Vec<String>,
    pub value: Value,
    pub hint: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelView {
    pub manifest: Manifest,
    pub caps: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RefMeta {
    pub role: String,
    pub kind: String,
    pub duration_ms: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Request {
    pub mode: String,
    pub prompt: String,
    pub params: Map<String, Value>,
    pub refs: Vec<RefMeta>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Normalized {
    pub mode: String,
    pub params: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub code: String,
    pub message: String,
}

fn problem(code: &str, message: impl Into<String>) -> Problem {
    Problem { code: code.into(), message: message.into() }
}

/// A manifest that does not say what its model makes is a video model's.
fn video_kind() -> String {
    "video".to_string()
}

/// The embedded manifests, in the order the models are listed: the first one is the model a request gets when it
/// names none.
const BUILTIN: [&str; 4] = [
    include_str!("../manifests/seedance-2.5.json"),
    include_str!("../manifests/kling-4.0.json"),
    include_str!("../manifests/nano-banana-2.1.json"),
    include_str!("../manifests/seedream-5.5.json"),
];

/// The models this build knows: two video models (Seedance 2.5, Kling 4.0) and two picture models (Nano Banana 2.1,
/// Seedream 5.5). Panics only if an embedded file is broken (a build error).
pub fn builtin_models() -> Vec<Manifest> {
    BUILTIN.iter().map(|text| serde_json::from_str(text).expect("the embedded manifests are valid")).collect()
}

/// What a model of this kind makes, as a sentence names it: a picture for `image`, else a video.
fn thing(kind: &str) -> &'static str {
    if kind == "image" {
        "picture"
    } else {
        "video"
    }
}

/// Whole seconds for a sentence ("30 seconds", "4 to 30 seconds").
fn secs(ms: u32) -> u32 {
    ms / 1000
}

/// The digits of every `@<word><n>` mention of `word` in the prompt, in order, as written.
/// A mention with no digits after the word is plain text and is left out.
fn mentions(prompt: &str, word: &str) -> Vec<String> {
    let needle = format!("@{word}");
    let mut out = Vec::new();
    let mut rest = prompt;
    while let Some(at) = rest.find(&needle) {
        rest = &rest[at + needle.len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            out.push(digits);
        }
    }
    out
}

/// 20480 -> "20,480".
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Whether two setting values are the same: equal JSON, or the same number however it is written (10 and 10.0).
pub fn same_value(a: &Value, b: &Value) -> bool {
    a == b || matches!((a.as_f64(), b.as_f64()), (Some(x), Some(y)) if x == y)
}

/// Whether the parameter accepts `v`: right for its kind and, when the managers limited it, one of `only`.
pub fn check_value(p: &ParamDef, v: &Value) -> bool {
    if p.only.as_ref().is_some_and(|only| !only.iter().any(|o| same_value(o, v))) {
        return false;
    }
    match p.kind.as_str() {
        "int_or_auto" | "int" => match v {
            Value::String(s) => p.kind == "int_or_auto" && s == "auto",
            Value::Number(n) => {
                n.as_i64().map_or(false, |i| p.min.map_or(true, |m| i >= m) && p.max.map_or(true, |m| i <= m)) && (p.values.is_empty() || p.values.iter().any(|x| same_value(x, v)))
            }
            _ => false,
        },
        "enum" => v.as_str().map_or(false, |s| p.options.iter().any(|o| o == s)),
        "bool" => v.is_boolean(),
        _ => false,
    }
}

/// Checks a request against a manifest and returns the parameters to send, or the first problem.
pub fn normalize(m: &Manifest, caps: &[String], req: &Request) -> Result<Normalized, Problem> {
    let mode = m
        .modes
        .iter()
        .find(|d| d.id == req.mode)
        .ok_or_else(|| problem("bad_mode", format!("This model cannot make that kind of {}.", thing(&m.kind))))?;
    if req.prompt.trim().is_empty() && !m.prompt_optional {
        return Err(problem("prompt_empty", "Write a prompt first."));
    }
    if req.prompt.chars().count() > m.prompt_max_chars {
        return Err(problem("prompt_too_long", format!("The prompt is too long. The limit is {} characters.", thousands(m.prompt_max_chars))));
    }
    let input = |role: &str| m.inputs.iter().find(|i| i.role == role);
    let count = |role: &str| req.refs.iter().filter(|r| r.role == role).count();
    let defs: Vec<&InputDef> = mode.inputs.iter().filter_map(|r| input(r)).collect();

    for r in &req.refs {
        let allowed = mode.inputs.iter().any(|x| *x == r.role) && input(&r.role).map_or(false, |i| i.kind == r.kind);
        if !allowed {
            // A real frames + references mix: a create mode with inputs given a file that belongs to another create mode.
            let mix = mode.tab == "create"
                && !mode.inputs.is_empty()
                && m.modes.iter().any(|o| o.id != mode.id && o.tab == "create" && o.inputs.iter().any(|x| *x == r.role));
            return Err(if mix {
                problem("mixed_inputs", "Frames and references cannot be used together.")
            } else {
                problem("mixed_inputs", "That file cannot be used here.")
            });
        }
    }
    for role in &mode.required {
        if count(role) == 0 {
            return Err(match role.as_str() {
                "source" => problem("source_missing", "Add the video you want to edit."),
                "start" => problem("start_missing", "Add a start frame."),
                "image" => problem("image_missing", "Add a picture first."),
                "audio" => problem("audio_missing", "Add a sound file first."),
                other => problem(&format!("{other}_missing"), "A required input is missing."),
            });
        }
    }
    for def in &defs {
        if let Some(need) = &def.requires {
            if count(&def.role) > 0 && count(need) == 0 {
                return Err(problem("end_without_start", "Add a start frame before the end frame."));
            }
        }
    }
    for def in &defs {
        if count(&def.role) > def.max as usize {
            return Err(problem("too_many", format!("That is the limit: {} {} for one {}.", def.max, def.plural, thing(&m.kind))));
        }
    }
    for def in &defs {
        if let Some(limit) = def.max_total_ms {
            let total: u64 = req.refs.iter().filter(|r| r.role == def.role).map(|r| r.duration_ms as u64).sum();
            if total > limit as u64 {
                let name = def.total_label.clone().unwrap_or_else(|| def.plural.clone());
                return Err(problem("refs_too_long", format!("{name} can be {} seconds in total.", secs(limit))));
            }
        }
    }
    for def in &defs {
        if def.min_ms.is_none() && def.max_ms.is_none() {
            continue;
        }
        let (lo, hi) = (def.min_ms.unwrap_or(0), def.max_ms.unwrap_or(u32::MAX));
        let outside = req.refs.iter().filter(|r| r.role == def.role).any(|r| r.duration_ms != 0 && (r.duration_ms < lo || r.duration_ms > hi));
        if outside {
            return Err(problem(
                "source_length",
                format!("The {} must be {} to {} seconds long.", def.label.to_lowercase(), secs(lo), secs(hi)),
            ));
        }
    }
    // Every mention word is checked, in every mode: a role the mode does not allow has no references.
    for def in &m.inputs {
        let Some(word) = &def.mention else { continue };
        let have = count(&def.role) as u64;
        for digits in mentions(&req.prompt, word) {
            let n = digits.parse::<u64>().unwrap_or(u64::MAX);
            if n == 0 || n > have {
                return Err(problem("bad_mention", format!("The prompt mentions @{word}{digits}, but there is no such reference.")));
            }
        }
    }

    let mut params = Map::new();
    for p in &m.params {
        if p.needs.as_ref().map_or(false, |n| !caps.contains(n)) {
            continue;
        }
        if let Some(lock) = p.lock.as_ref().filter(|l| l.modes.contains(&mode.id)) {
            params.insert(p.id.clone(), lock.value.clone());
            continue;
        }
        match req.params.get(&p.id) {
            None => params.insert(p.id.clone(), p.default.clone()),
            Some(v) if check_value(p, v) => params.insert(p.id.clone(), v.clone()),
            Some(_) => return Err(problem("bad_value", format!("{} has a value this model does not accept.", p.label))),
        };
    }
    Ok(Normalized { mode: mode.id.clone(), params })
}

/// The params as stored with a request: the normalized params plus `v`, `model` and `mode`.
pub fn stored_params(model: &str, n: &Normalized) -> Map<String, Value> {
    let mut stored = n.params.clone();
    stored.insert("v".into(), Value::from(1));
    stored.insert("model".into(), Value::from(model));
    stored.insert("mode".into(), Value::from(n.mode.as_str()));
    stored
}

/// The params a request sends: the stored ones without `v`, `model` and `mode`.
pub fn request_params(stored: &Map<String, Value>) -> Map<String, Value> {
    let mut p = stored.clone();
    for k in ["v", "model", "mode"] {
        p.remove(k);
    }
    p
}

/// The byte a size is stored as (also in the tile index), by its name alone: a video's `480p` 0, `720p` 1, `1080p` 2;
/// a picture's `1K` 10, `1.5K` 11, `2K` 12, `4K` 13. `None` for a size this build does not know. A name both kinds
/// have (`2K`, `4K`) is read as a picture's here: `size_byte_for` knows the kind.
pub fn size_byte(size: &str) -> Option<u8> {
    Some(match size {
        "480p" => 0,
        "720p" => 1,
        "1080p" => 2,
        "1K" => 10,
        "1.5K" => 11,
        "2K" => 12,
        "4K" => 13,
        _ => return None,
    })
}

/// The byte a size is stored as when the kind of the model is known. A video: `480p` 0, `720p` 1, `1080p` 2, `360p`
/// 3, `540p` 4, `512p` 5, `768p` 6, `2K` 7, `4K` 8, and 9 for any other size or none. A picture: `1K` 10, `1.5K` 11,
/// `2K` 12, `4K` 13, `0.5K` 14, `3K` 15, `8K` 16, `1MP` to `4MP` 17 to 20, `768SQ` 21, and 29 for any other size or
/// none. So every row of a picture model has a picture's byte, whatever its model calls its sizes.
pub fn size_byte_for(picture: bool, size: &str) -> u8 {
    if picture {
        match size {
            "1K" => 10,
            "1.5K" => 11,
            "2K" => 12,
            "4K" => 13,
            "0.5K" => 14,
            "3K" => 15,
            "8K" => 16,
            "1MP" => 17,
            "2MP" => 18,
            "3MP" => 19,
            "4MP" => 20,
            "768SQ" => 21,
            _ => 29,
        }
    } else {
        match size {
            "480p" => 0,
            "720p" => 1,
            "1080p" => 2,
            "360p" => 3,
            "540p" => 4,
            "512p" => 5,
            "768p" => 6,
            "2K" => 7,
            "4K" => 8,
            _ => 9,
        }
    }
}

/// Whether a size byte is a picture's (10 to 29): a row with one is a picture, with no length and no sound.
pub fn is_picture_size(byte: u8) -> bool {
    (10..=29).contains(&byte)
}

/// Duration in milliseconds, the size byte (`size_byte_for`) and whether the result has sound, for a model of `kind`
/// (`image` makes pictures). A model without a size setting gets the byte of "no named size" (9, or 29 for a
/// picture). A picture has no length and no sound.
pub fn row_fields(kind: &str, n: &Normalized) -> Result<(u32, u8, bool), String> {
    let picture = kind == "image";
    let resolution = match n.params.get("resolution").and_then(Value::as_str) {
        None => size_byte_for(picture, ""),
        Some(size) => size_byte_for(picture, size),
    };
    if picture {
        return Ok((0, resolution, false));
    }
    let duration_ms = n.params.get("duration").and_then(Value::as_u64).map_or(0, |s| s as u32 * 1000);
    let has_audio = n.params.get("sound").and_then(Value::as_bool).unwrap_or(true);
    Ok((duration_ms, resolution, has_audio))
}

/// Size of the tile shown while the video or picture is made. Short side 480, 720 or 1080 for a video, 1024 to 4096
/// for a picture; the long side follows the ratio, rounded to an even number.
/// "auto" (or an unknown ratio) uses `fallback` when it is given and not zero, else 9:16.
pub fn placeholder_size(aspect_ratio: &str, resolution: &str, fallback: Option<(u32, u32)>) -> (u32, u32) {
    let short: f64 = match resolution {
        "8K" => 8192.0,
        "4K" | "4MP" => 4096.0,
        "3K" | "3MP" => 3072.0,
        "2K" | "2MP" => 2048.0,
        "1.5K" => 1536.0,
        "1K" | "1MP" => 1024.0,
        "768SQ" | "768p" => 768.0,
        "0.5K" | "512p" => 512.0,
        "1080p" => 1080.0,
        "720p" => 720.0,
        "540p" => 540.0,
        "360p" => 360.0,
        "480p" => 480.0,
        // a size with a name of its own ("hd"), or none: the usual middle size
        _ => 720.0,
    };
    let parsed = aspect_ratio.split_once(':').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
    let (rw, rh) = [parsed, fallback].into_iter().flatten().find(|&(w, h)| w > 0 && h > 0).unwrap_or((9, 16));
    let (lo, hi) = (rw.min(rh) as f64, rw.max(rh) as f64);
    let long = ((short * hi / lo) / 2.0).round() as u32 * 2;
    let short = short as u32;
    if rw < rh {
        (short, long)
    } else if rw > rh {
        (long, short)
    } else {
        (short, short)
    }
}
