//! Google Flow: what it can make, as data, and which of the team's models it can make instead of their API.
//!
//! Google Flow is not an API with a key. It is made on the person's own laptop, in their own Chrome (signed in to
//! the company's one Google account), by the Google Flow helper (`flow/helper`, `docs/v2/FLOW.md`). The team server can never ask a laptop's helper, so the table of
//! what Flow offers is kept here as data.
//!
//! **This table mirrors `flow/helper/tavio/models.py` and `flow/helper/app/engine/settings.py`** (the helper's own
//! `GET /api/models`). When one changes, change the other; `node tools/dev/flow-models-check.mjs` compares the two
//! (it prints this table with `takes-flow-models` and reads the helper's files).
//!
//! `Flow` is the adapter the server builds for the provider `flow`: it only answers what the server asks before a
//! request is taken in (what the form may ask for, which files Flow takes). It sends nothing: every call that would
//! reach a provider answers an error, because the laptop makes the take through its helper (`app-core/src/flow.rs`).

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde_json::{json, Value};
use takes_core::manifest::Manifest;

use crate::{Ask, FetchMax, Job, OutFile, Poll, Provider, ProviderError, RefLimits, RefUpload, Uploaded, MB};

/// The provider's name in the data (`provider_accounts.provider`, `generations.provider`, `WorkRoute.provider`).
pub const PROVIDER: &str = "flow";
/// What people read.
pub const NAME: &str = "Google Flow";
/// The mark a model's view carries for the app when it is made with Google Flow (`ModelView.caps`).
pub const CAP: &str = "google_flow";
/// The longest prompt the helper takes.
pub const PROMPT_MAX: usize = 4000;

/// One model of Google Flow, as the helper's `GET /api/models` describes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowModel {
    /// The helper's id (`slug` of the name).
    pub id: &'static str,
    /// Flow's own name: what a take names as `model`.
    pub name: &'static str,
    pub picture: bool,
    /// The model uses the credits of the Google account (`costs_credits`).
    pub costs_credits: bool,
    /// A take of it is refused by the helper without `allow_credits` (`needs_allow_credits`). False for a model that
    /// costs nothing, and for the one "routine" model that uses a few credits and runs without being asked: Veo 3.1 -
    /// Lite [Lower Priority].
    pub needs_allow_credits: bool,
    pub aspect_ratios: &'static [&'static str],
    /// Pictures: `1k`, `2k`, `4k` (2k and 4k are Flow's own upscaled download).
    pub sizes: &'static [&'static str],
    /// Videos: `360p`, `720p`.
    pub resolutions: &'static [&'static str],
    /// Videos: the lengths from a prompt or from frames.
    pub seconds: &'static [u32],
    /// Videos: the lengths with reference pictures (ingredients).
    pub seconds_ingredients: &'static [u32],
    /// The most reference pictures the engine itself allows (`None`: it has no limit of its own).
    pub max_ingredients: Option<u32>,
}

const IMAGE_RATIOS: &[&str] = &["16:9", "4:3", "1:1", "3:4", "9:16"];
const VIDEO_RATIOS: &[&str] = &["16:9", "9:16"];
const SIZES: &[&str] = &["1k", "2k", "4k"];
const RESOLUTIONS: &[&str] = &["360p", "720p"];
/// The helper's id of "Veo 3.1 - Lite [Lower Priority]": the ONE Veo tier the app ever uses on Google Flow (the
/// owner, 2026-11-25: "always uses the Veo 3.1 lower priority always"). It is the only Lower Priority tier Flow has.
pub const VEO: &str = "veo-3-1-lite-lower-priority";
/// What managers read beside each Veo model.
const VEO_NOTE: &str = "On Google Flow this is always made as Veo 3.1 - Lite [Lower Priority].";

const fn picture(id: &'static str, name: &'static str) -> FlowModel {
    FlowModel { id, name, picture: true, costs_credits: false, needs_allow_credits: false, aspect_ratios: IMAGE_RATIOS, sizes: SIZES, resolutions: &[], seconds: &[], seconds_ingredients: &[], max_ingredients: None }
}

const fn veo(id: &'static str, name: &'static str, needs_allow_credits: bool) -> FlowModel {
    FlowModel { id, name, picture: false, costs_credits: true, needs_allow_credits, aspect_ratios: VIDEO_RATIOS, sizes: &[], resolutions: RESOLUTIONS, seconds: &[4, 6, 8], seconds_ingredients: &[8], max_ingredients: Some(3) }
}

/// Every model the helper offers, in its own order.
pub const MODELS: &[FlowModel] = &[
    picture("nano-banana-pro", "Nano Banana Pro"),
    picture("nano-banana-2-1", "Nano Banana 2.1"),
    picture("nano-banana-2-lite", "Nano Banana 2 Lite"),
    // The helper's one Veo, and its one "routine" model: it runs without `allow_credits`, yet uses a few of the
    // account's credits for each video. Flow's other Veo tiers (Lite, Fast, Quality) are not offered by the helper.
    veo(VEO, "Veo 3.1 - Lite [Lower Priority]", false),
    FlowModel {
        id: "omni-1-1-flash",
        name: "Omni 1.1 Flash",
        picture: false,
        costs_credits: true,
        needs_allow_credits: true,
        aspect_ratios: VIDEO_RATIOS,
        sizes: &[],
        resolutions: RESOLUTIONS,
        seconds: &[4, 6, 8, 10],
        seconds_ingredients: &[4, 6, 8, 10],
        max_ingredients: None,
    },
];

/// One of the team's models that Google Flow can make instead of its API.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Twin {
    /// The team's model id (the API's own id of the model).
    pub model: &'static str,
    /// The helper's id of the Flow model that makes it.
    pub flow: &'static str,
    /// The managers' switch "Make Omni, Nano Banana and Veo 3.1 with Google Flow" sets this model too. False for
    /// Veo 3.1 Fast and Veo 3.1 Lite: each of those is set by hand.
    pub in_switch: bool,
    /// What a manager should know about the pair; empty when the two are the same model.
    pub note: &'static str,
}

/// The pairs. A model that is not here has no twin on Google Flow and is always made with its API (the plain Nano
/// Banana, the other Omni versions, Imagen).
pub const TWINS: &[Twin] = &[
    Twin { model: "gemini-omni-1.1-flash", flow: "omni-1-1-flash", in_switch: true, note: "" },
    Twin { model: "nano-banana-pro", flow: "nano-banana-pro", in_switch: true, note: "" },
    Twin { model: "nano-banana-2.1", flow: "nano-banana-2-1", in_switch: true, note: "" },
    Twin { model: "nano-banana-2-lite", flow: "nano-banana-2-lite", in_switch: true, note: "" },
    Twin { model: "nano-banana-2", flow: "nano-banana-2-1", in_switch: true, note: "Google Flow has no Nano Banana 2: it is made as Nano Banana 2.1 there." },
    // every Veo model of the team's list is made as Veo 3.1 - Lite [Lower Priority], and as no other tier
    Twin { model: "veo-3.1", flow: VEO, in_switch: true, note: VEO_NOTE },
    Twin { model: "veo-3.1-fast", flow: VEO, in_switch: false, note: VEO_NOTE },
    Twin { model: "veo-3.1-lite", flow: VEO, in_switch: false, note: VEO_NOTE },
];

/// The Flow model with the helper's id `id`.
pub fn model(id: &str) -> Option<&'static FlowModel> {
    MODELS.iter().find(|m| m.id == id)
}

/// The pair of the team's model `model`, with the Flow model that makes it; `None` when Flow cannot make it.
pub fn twin(model_id: &str) -> Option<(&'static Twin, &'static FlowModel)> {
    let t = TWINS.iter().find(|t| t.model == model_id)?;
    Some((t, model(t.flow)?))
}

/// The pair as managers read it: `{name, costs_credits, needs_allow_credits, in_switch, note}`.
pub fn twin_json(model_id: &str) -> Value {
    match twin(model_id) {
        Some((t, m)) => json!({"name": m.name, "costs_credits": m.costs_credits, "needs_allow_credits": m.needs_allow_credits, "in_switch": t.in_switch, "note": t.note}),
        None => Value::Null,
    }
}

/// The form of the team's model `model_id` when it is made with Google Flow: the settings FLOW offers (its shapes, its
/// sizes, its lengths for each way), not the API's. `name` is the managers' name of the model. A take is one file in
/// this app, so the form has no count.
pub fn manifest(model_id: &str, name: &str) -> Option<Manifest> {
    let (_, m) = twin(model_id)?;
    let ratios: Vec<&str> = m.aspect_ratios.to_vec();
    let default_ratio = if ratios.contains(&"9:16") { "9:16" } else { ratios.first().copied().unwrap_or("16:9") };
    let pictures = m.max_ingredients.unwrap_or(10);
    let v = if m.picture {
        let sizes: Vec<String> = m.sizes.iter().map(|s| s.to_uppercase()).collect();
        json!({
            "id": model_id, "name": name, "kind": "image", "prompt_max_chars": PROMPT_MAX,
            "modes": [
                {"id": "text", "tab": "create", "inputs": [], "required": []},
                {"id": "refs", "tab": "create", "inputs": ["image"], "required": []},
            ],
            "inputs": [
                {"role": "image", "kind": "image", "max": pictures, "label": "Image", "plural": "images", "hint": "Pictures to edit or to take from"},
            ],
            "params": [
                {"id": "aspect_ratio", "label": "Aspect ratio", "kind": "enum", "options": ratios, "default": default_ratio, "place": "cell"},
                {"id": "resolution", "label": "Size", "kind": "enum", "options": sizes, "default": sizes.first().cloned().unwrap_or_default(), "place": "cell",
                 "hint": "2K and 4K are made larger by Google Flow after the picture is made."},
            ],
        })
    } else {
        let seconds: Vec<u32> = m.seconds.to_vec();
        let default_s = if seconds.contains(&8) { 8 } else { seconds.first().copied().unwrap_or(8) };
        let mut duration = json!({
            "id": "duration", "label": "Duration", "kind": "int", "place": "cell", "default": default_s, "unit": "s",
            "min": seconds.iter().min(), "max": seconds.iter().max(), "values": seconds, "presets": seconds,
        });
        // with reference pictures some models make one length only
        if m.seconds_ingredients != m.seconds {
            if let [only] = m.seconds_ingredients {
                duration["lock"] = json!({"modes": ["refs"], "value": only, "hint": format!("With reference pictures the length is {only} seconds.")});
            }
        }
        let default_res = if m.resolutions.contains(&"720p") { "720p" } else { m.resolutions.first().copied().unwrap_or("720p") };
        json!({
            "id": model_id, "name": name, "kind": "video", "prompt_max_chars": PROMPT_MAX,
            "modes": [
                {"id": "text", "tab": "create", "inputs": [], "required": []},
                {"id": "refs", "tab": "create", "inputs": ["image"], "required": []},
                {"id": "frames", "tab": "create", "inputs": ["start", "end"], "required": ["start"]},
            ],
            "inputs": [
                {"role": "image", "kind": "image", "max": pictures, "label": "Image", "plural": "images"},
                {"role": "start", "kind": "image", "max": 1, "label": "Start frame", "plural": "start frame", "hint": "First image of the video"},
                {"role": "end", "kind": "image", "max": 1, "label": "End frame", "plural": "end frame", "hint": "Optional", "requires": "start"},
            ],
            "params": [
                duration,
                {"id": "aspect_ratio", "label": "Aspect ratio", "kind": "enum", "options": ratios, "default": default_ratio, "place": "cell"},
                {"id": "resolution", "label": "Quality", "kind": "enum", "options": m.resolutions, "default": default_res, "place": "cell"},
            ],
        })
    };
    serde_json::from_value(v).ok()
}

/// The file types Flow takes as a reference picture.
pub const PICTURE_TYPES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// The whole table as JSON, in the helper's own shape (`GET /api/models`): what the check tool compares.
pub fn table_json() -> Value {
    let models: Vec<Value> = MODELS
        .iter()
        .map(|m| {
            let refs = |max: Option<u32>| json!({"ingredient": {"min": 1, "max": max}});
            if m.picture {
                json!({"id": m.id, "name": m.name, "kind": "image", "costs_credits": m.costs_credits, "needs_allow_credits": m.needs_allow_credits, "aspect_ratios": m.aspect_ratios, "sizes": m.sizes,
                       "ways": {"text": {"references": {}}, "ingredients": {"references": refs(m.max_ingredients)}}})
            } else {
                json!({"id": m.id, "name": m.name, "kind": "video", "costs_credits": m.costs_credits, "needs_allow_credits": m.needs_allow_credits, "aspect_ratios": m.aspect_ratios, "resolutions": m.resolutions,
                       "ways": {"text": {"seconds": m.seconds, "references": {}},
                                "frames": {"seconds": m.seconds, "references": {"start": {"min": 1, "max": 1}, "end": {"min": 0, "max": 1}}},
                                "ingredients": {"seconds": m.seconds_ingredients, "references": refs(m.max_ingredients)}}})
            }
        })
        .collect();
    let twins: Vec<Value> = TWINS.iter().map(|t| json!({"model": t.model, "flow": t.flow, "in_switch": t.in_switch})).collect();
    json!({"models": models, "twins": twins})
}

/// The server's adapter of Google Flow: answers what can be asked, sends nothing.
#[derive(Debug, Default)]
pub struct Flow;

fn on_the_laptop<T>() -> Result<T, ProviderError> {
    Err(ProviderError::Other("Google Flow is made on the laptop, by its helper".to_string()))
}

#[async_trait]
impl Provider for Flow {
    fn id(&self) -> &'static str {
        PROVIDER
    }

    fn caps(&self, _model: &str) -> &'static [&'static str] {
        &[CAP]
    }

    /// The helper takes a take's id once: the same id again is the same take.
    fn idempotent_submit(&self) -> bool {
        true
    }

    fn ref_limits(&self) -> RefLimits {
        RefLimits { image_bytes: 30 * MB, video_bytes: 0, audio_bytes: 0 }
    }

    fn auto_seconds(&self, _model: &str) -> u32 {
        8
    }

    fn refuses(&self, ask: &Ask<'_>) -> Option<String> {
        let Some((_, m)) = twin(ask.model) else { return Some("Google Flow cannot make this model.".to_string()) };
        if ask.refs.iter().any(|r| r.kind != "image" || !PICTURE_TYPES.contains(&r.ext.as_str())) {
            return Some("Google Flow takes only pictures as references: PNG, JPEG, WebP or GIF.".to_string());
        }
        if ask.prompt.chars().count() > PROMPT_MAX {
            return Some(format!("The prompt is too long for Google Flow. The limit is {PROMPT_MAX} characters."));
        }
        let pictures = ask.refs.iter().filter(|r| r.role == "image").count();
        if let Some(max) = m.max_ingredients {
            if pictures > max as usize {
                return Some(format!("{} takes at most {max} reference pictures on Google Flow.", m.name));
            }
        }
        None
    }

    async fn upload_reference(&self, _file: &RefUpload<'_>) -> Result<Uploaded, ProviderError> {
        on_the_laptop()
    }

    async fn estimate(&self, _job: &Job) -> Result<f64, ProviderError> {
        on_the_laptop()
    }

    async fn submit(&self, _job: &Job, _idempotency_key: &str) -> Result<String, ProviderError> {
        on_the_laptop()
    }

    async fn poll(&self, _task_id: &str) -> Result<Poll, ProviderError> {
        on_the_laptop()
    }

    async fn fetch_outputs(&self, _task_id: &str, _files: &[OutFile], _dest_dir: &Path, _max: &FetchMax) -> Result<Vec<(OutFile, PathBuf)>, ProviderError> {
        on_the_laptop()
    }

    async fn balance(&self) -> Result<f64, ProviderError> {
        on_the_laptop()
    }
}

/// What a take sent to the helper says, from the team's request: the helper's `POST /api/takes` body without the
/// take's id, the project and the reference files (the laptop adds those). `allow_credits` is the managers' yes: it is
/// true only when the server said so in the route, and only for a model the helper asks it for (never for Veo 3.1 -
/// Lite [Lower Priority], which runs without it).
pub fn take_body(model_id: &str, mode: &str, prompt: &str, params: &serde_json::Map<String, Value>, pictures: usize, allow_credits: bool) -> Option<Value> {
    let (_, m) = twin(model_id)?;
    let text = |id: &str| params.get(id).and_then(Value::as_str).unwrap_or("");
    let way = match mode {
        "frames" => "frames",
        "refs" if pictures > 0 => "ingredients",
        _ => "text",
    };
    let mut body = json!({
        "kind": if m.picture { "image" } else { "video" },
        "model": m.name,
        "way": way,
        "prompt": prompt,
        "count": 1,
        "allow_credits": allow_credits && m.needs_allow_credits,
    });
    if m.aspect_ratios.contains(&text("aspect_ratio")) {
        body["aspect_ratio"] = json!(text("aspect_ratio"));
    }
    if m.picture {
        let size = text("resolution").to_lowercase();
        body["size"] = json!(if m.sizes.contains(&size.as_str()) { size } else { "1k".to_string() });
    } else {
        if let Some(s) = params.get("duration").and_then(Value::as_u64) {
            body["seconds"] = json!(s);
        }
        if m.resolutions.contains(&text("resolution")) {
            body["resolution"] = json!(text("resolution"));
        }
    }
    Some(body)
}
