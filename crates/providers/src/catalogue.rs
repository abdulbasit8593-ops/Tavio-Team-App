//! Revana's own list of models (`GET /v1/models`) turned into what the app needs of each video and picture model: a
//! manifest (the Make form is drawn from it), the list price by size, and a `spec` that says how its request is
//! written (`revana::revana_body` reads it). One general function does it for every model: nothing here names a
//! model. What the list itself does not say, and the free quote showed, is kept as data in
//! `data/revana-findings.json` (a way of a model that Revana refuses as the form would send it, with the reason).
//!
//! Text and sound models are left out: the app makes videos and pictures.

use serde_json::{json, Map, Value};
use takes_core::manifest::{InputDef, Lock, Manifest, ModeDef, ParamDef};

use crate::{Job, JobRef};

/// What the free quote showed and the list does not say (`tools/dev/revana-quote-check.mjs`), by model id:
/// - `"<mode id>": "<reason>"`: Revana refuses this way of making as the form would send it: it is left out.
/// - `"*": "<reason>"`: the whole model is left out, with the reason shown to managers.
/// - `"no_end": "<reason>"`: the model lists a last frame but takes none: the form has no end frame.
/// - `"no_auto_ratio": ["<mode id>"]`: in these ways the model's own word for "follow the input" is refused: no shape
///   is sent there (the model then follows the input by itself).
/// - `"fixed": {"<mode id>": {"<setting>": <value>}}`: in this way the setting takes this one value only.
const FINDINGS: &str = include_str!("../data/revana-findings.json");

/// The longest prompt of the generic input (Revana's schema allows 30,000 characters; the form keeps to 20,000 as for
/// the first models).
const PROMPT_MAX: usize = 20_000;

/// A model's list price as the price table keeps it. `rates`: USD per second of output (a video) or per picture, by
/// the provider's own tier names (`720p`, `720p+audio`, `standard`, `high`, `1:1-high`; `*` when one price covers
/// every setting). `input`: USD per second with input video, by size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListPrice {
    /// `per_second` or `per_image`.
    pub unit: String,
    pub rates: Map<String, Value>,
    pub input: Map<String, Value>,
}

/// One model of the catalogue as the app takes it in.
#[derive(Clone, Debug)]
pub struct Mapped {
    pub id: String,
    pub name: String,
    /// Who made the model ("Google", "Kuaishou"); for managers only.
    pub maker: String,
    /// `video` or `image`.
    pub kind: String,
    pub manifest: Manifest,
    /// Why the model cannot be used yet, in plain words for managers; `None` when it can.
    pub unusable: Option<String>,
    /// Ways of making the model has that the form leaves out, each with its reason (for managers).
    pub left_out: Vec<String>,
    pub price: ListPrice,
    /// How a request for the model is written (`revana_body`).
    pub spec: Value,
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// The provider's word for "the shape follows the input" among a model's aspect ratios, when it has one.
fn auto_word(ratios: &[String]) -> Option<String> {
    ratios.iter().find(|r| matches!(r.to_ascii_lowercase().as_str(), "auto" | "adaptive")).cloned()
}

fn mode(id: &str, tab: &str, inputs: &[&str], required: &[&str], label: Option<&str>) -> ModeDef {
    ModeDef {
        id: id.to_string(),
        tab: tab.to_string(),
        inputs: inputs.iter().map(|s| s.to_string()).collect(),
        required: required.iter().map(|s| s.to_string()).collect(),
        label: label.map(str::to_string),
    }
}

fn input(role: &str, kind: &str, max: u32, label: &str, plural: &str, hint: Option<&str>) -> InputDef {
    InputDef {
        role: role.to_string(),
        kind: kind.to_string(),
        max,
        label: label.to_string(),
        plural: plural.to_string(),
        mention: None,
        hint: hint.map(str::to_string),
        requires: None,
        max_total_ms: None,
        total_label: None,
        min_ms: None,
        max_ms: None,
    }
}

fn param(id: &str, label: &str, kind: &str, place: &str, default: Value) -> ParamDef {
    ParamDef {
        id: id.to_string(),
        label: label.to_string(),
        kind: kind.to_string(),
        place: place.to_string(),
        default,
        min: None,
        max: None,
        options: Vec::new(),
        presets: Vec::new(),
        values: Vec::new(),
        unit: None,
        hint: None,
        needs: None,
        lock: None,
        only: None,
    }
}

/// The price of a catalogue entry: one figure (`*`), or a figure for each tier. A tier `<size>+video_input` is the
/// rate with input video for that size.
fn price_of(entry: &Value) -> ListPrice {
    let unit = if entry["price"]["unit"].as_str() == Some("per_image") { "per_image" } else { "per_second" }.to_string();
    let (mut rates, mut input) = (Map::new(), Map::new());
    match &entry["price"]["usd"] {
        Value::Number(n) => {
            rates.insert("*".to_string(), Value::Number(n.clone()));
        }
        Value::Object(tiers) => {
            for (tier, usd) in tiers.iter().filter(|(_, v)| v.is_number()) {
                match tier.strip_suffix("+video_input") {
                    Some(size) => input.insert(size.to_string(), usd.clone()),
                    None => rates.insert(tier.clone(), usd.clone()),
                };
            }
        }
        _ => {}
    }
    ListPrice { unit, rates, input }
}

/// The rate of a request among a price's tiers, by what the request asks for: the size with sound, the size, the
/// shape with the quality, the quality, the one price for everything; when none of these is listed, the lowest rate
/// (the provider's own quote raises a hold that was too low; nothing brings one down that was too high).
pub fn rate_for(rates: &Map<String, Value>, size: &str, sound: bool, quality: &str, aspect: &str) -> Option<f64> {
    let get = |tier: &str| rates.get(tier).and_then(Value::as_f64);
    let with_sound = if sound && !size.is_empty() { get(&format!("{size}+audio")) } else { None };
    with_sound
        .or_else(|| if size.is_empty() { None } else { get(size) })
        .or_else(|| if quality.is_empty() { None } else { get(&format!("{aspect}-{quality}")).or_else(|| get(quality)) })
        .or_else(|| get("standard"))
        .or_else(|| get("*"))
        .or_else(|| rates.values().filter_map(Value::as_f64).reduce(f64::min))
}

/// The seconds a duration setting offers as quick picks, inside `lo..=hi`.
fn presets(lo: i64, hi: i64) -> Vec<Value> {
    [4, 5, 6, 8, 10, 15, 20, 30, 60].into_iter().filter(|s| (lo..=hi).contains(s)).map(Value::from).collect()
}

/// One catalogue entry as the app takes it in; `None` for a model that makes neither videos nor pictures (text,
/// sound).
pub fn map_entry(entry: &Value) -> Option<Mapped> {
    let findings: Value = serde_json::from_str(FINDINGS).unwrap_or(Value::Null);
    map_entry_with(entry, &findings)
}

/// `map_entry` with the findings of the free quote given (the quote check itself maps with none, to see everything).
pub fn map_entry_with(entry: &Value, findings: &Value) -> Option<Mapped> {
    let id = entry["id"].as_str()?.to_string();
    let kind = match entry["kind"].as_str()? {
        "video" => "video",
        "image" => "image",
        _ => return None,
    };
    let picture = kind == "image";
    let name = entry["name"].as_str().unwrap_or(&id).to_string();
    let maker = entry["maker"].as_str().unwrap_or("").to_string();
    let tasks = texts(&entry["tasks"]);
    let has = |task: &str| tasks.iter().any(|t| t == task);
    let options = &entry["options"];
    let caps = &entry["capabilities"];
    let max_pictures = options["max_input_images"].as_u64().map(|n| n.clamp(1, 30) as u32);
    let ratios = texts(&options["aspect_ratios"]);
    let auto = auto_word(&ratios);
    let offers_sound = options["audio"].as_bool() == Some(true);
    let always_sound = texts(&options["audio_always"]);

    let mut modes: Vec<ModeDef> = Vec::new();
    let mut inputs: Vec<InputDef> = Vec::new();
    let mut fields = Map::new();
    let mut left_out: Vec<String> = Vec::new();
    let mut prompt_optional = false;
    // the ways of making that take no prompt at all (an upscaler refuses one)
    let mut no_prompt: Vec<&str> = Vec::new();
    // why the whole model cannot be used, when the list itself shows it
    let mut blocked: Option<String> = None;
    // the tasks behind each mode, to know where the model always makes sound
    let mut tasks_of: Vec<(&str, Vec<&str>)> = Vec::new();

    if picture {
        let text = has("text_to_image");
        if text {
            modes.push(mode("text", "create", &[], &[], None));
            tasks_of.push(("text", vec!["text_to_image"]));
        }
        if has("image_to_image") {
            modes.push(mode("refs", "create", &["image"], if text { &[] } else { &["image"] }, if text { None } else { Some("Edit a picture") }));
            inputs.push(input("image", "image", max_pictures.unwrap_or(1), "Image", "images", Some("Pictures to edit or to take from")));
            fields.insert("refs".into(), json!({"image": if max_pictures.is_some() { "image_urls" } else { "image_url" }}));
            tasks_of.push(("refs", vec!["image_to_image"]));
        } else if has("upscale") {
            modes.push(mode("refs", "create", &["image"], &["image"], Some("Upscale a picture")));
            inputs.push(input("image", "image", 1, "Image", "images", Some("The picture to make larger")));
            fields.insert("refs".into(), json!({"image": "image_url"}));
            prompt_optional = !text;
            no_prompt.push("refs");
            tasks_of.push(("refs", vec!["upscale"]));
        }
    } else {
        let text = has("text_to_video");
        let (first, last) = (has("image_to_video"), has("first_last_frame"));
        let refs = has("reference_to_video");
        let (edit, upscale) = (has("video_to_video"), has("upscale"));
        // a picture that is made to speak: one picture and one sound file, nothing else
        let talking = first && !text && !last && !refs && !edit && caps["audio_input"].as_bool() == Some(true);
        if text {
            modes.push(mode("text", "create", &[], &[], None));
            tasks_of.push(("text", vec!["text_to_video"]));
        }
        if talking {
            modes.push(mode("refs", "create", &["image", "audio"], &["image", "audio"], Some("Picture and voice")));
            inputs.push(input("image", "image", 1, "Image", "images", Some("The person who speaks")));
            inputs.push(input("audio", "audio", 1, "Audio", "audio clips", Some("The voice")));
            fields.insert("refs".into(), json!({"image": "image_url", "audio": "audio_url"}));
            tasks_of.push(("refs", vec!["image_to_video"]));
        } else {
            if refs {
                modes.push(mode("refs", "create", &["image"], if text { &[] } else { &["image"] }, if text { None } else { Some("References") }));
                inputs.push(input("image", "image", max_pictures.unwrap_or(1), "Image", "images", None));
                fields.insert("refs".into(), json!({"image": "image_urls"}));
                tasks_of.push(("refs", vec!["reference_to_video"]));
            }
            if first || last {
                modes.push(mode("frames", "create", if last { &["start", "end"] } else { &["start"] }, &["start"], None));
                inputs.push(input("start", "image", 1, "Start frame", "start frame", Some("First image of the video")));
                if last {
                    let mut end = input("end", "image", 1, "End frame", "end frame", Some("Optional"));
                    end.requires = Some("start".to_string());
                    inputs.push(end);
                }
                fields.insert("frames".into(), json!({"start": "image_url", "end": "end_image_url"}));
                tasks_of.push(("frames", if last { vec!["image_to_video", "first_last_frame"] } else { vec!["image_to_video"] }));
            }
        }
        if edit || upscale {
            // a model that only changes a clip (no way of making a new video)
            let only = modes.is_empty();
            let source_hint = if edit { "The video you want to change" } else { "The video to make larger" };
            let mut source = input("source", "video", 1, "Source video", "source video", Some(source_hint));
            // such a model lists the lengths of the clip it takes
            if only {
                if let (Some(lo), Some(hi)) = (options["durations"]["min"].as_u64(), options["durations"]["max"].as_u64()) {
                    source.min_ms = Some(lo as u32 * 1000);
                    source.max_ms = Some(hi as u32 * 1000);
                }
            }
            if !edit {
                modes.push(mode("edit", "edit", &["source"], &["source"], Some("Upscale a video")));
                inputs.push(source);
                fields.insert("edit".into(), json!({"source": "video_url"}));
                prompt_optional = only;
                no_prompt.push("edit");
                tasks_of.push(("edit", vec!["upscale"]));
            } else if only && max_pictures.is_none() && caps["audio_input"].as_bool() == Some(true) {
                // a clip that is made to say a sound: the form has no place for a sound beside a video
                blocked = Some("It needs a sound file together with the video. The form cannot send that yet.".to_string());
            } else {
                // the pictures that go with the clip: the model's reference pictures (required when each has a role),
                // or, for a model that only changes a clip and lists none, the one picture it moves like the clip
                let one_picture = only && max_pictures.is_none();
                let with_pictures = max_pictures.is_some() || one_picture;
                let pictures_needed = one_picture || options["roles"].as_array().is_some_and(|r| !r.is_empty());
                let label = if one_picture { Some("Move a picture like a video") } else { None };
                let ins: &[&str] = if with_pictures { &["source", "image"] } else { &["source"] };
                modes.push(mode("edit", "edit", ins, if pictures_needed { &["source", "image"] } else { &["source"] }, label));
                inputs.push(source);
                if with_pictures && !inputs.iter().any(|i| i.role == "image") {
                    inputs.push(input("image", "image", max_pictures.unwrap_or(1), "Image", "images", if one_picture { Some("The picture that moves like the video") } else { None }));
                }
                fields.insert("edit".into(), json!({"source": "video_url", "image": if one_picture { "image_url" } else { "image_urls" }}));
                prompt_optional = one_picture;
                tasks_of.push(("edit", vec!["video_to_video"]));
            }
        }
    }

    // what the quote showed Revana refuses as the form would send it
    let found = &findings[&id];
    let whole = found["*"].as_str().map(str::to_string).or(blocked);
    if let Some(reason) = found["no_end"].as_str() {
        for m in modes.iter_mut() {
            m.inputs.retain(|role| role != "end");
        }
        for (_, list) in tasks_of.iter_mut() {
            list.retain(|t| *t != "first_last_frame");
        }
        left_out.push(reason.to_string());
    }
    modes.retain(|m| match found[&m.id].as_str() {
        Some(reason) => {
            left_out.push(reason.to_string());
            false
        }
        None => true,
    });
    for task in tasks.iter().filter(|t| !tasks_of.iter().any(|(_, list)| list.contains(&t.as_str())) && !(*t == "first_last_frame" && found["no_end"].is_string())) {
        left_out.push(format!("The app cannot use \"{}\" of this model yet.", task.replace('_', " ")));
    }
    let used: Vec<&str> = modes.iter().flat_map(|m| m.inputs.iter().map(String::as_str)).collect();
    inputs.retain(|i| used.contains(&i.role.as_str()));
    let mode_ids: Vec<String> = modes.iter().map(|m| m.id.clone()).collect();
    let creates = modes.iter().any(|m| m.tab == "create");

    // ---- the settings
    let mut params: Vec<ParamDef> = Vec::new();
    if !picture && creates {
        match &options["durations"] {
            Value::Array(list) if !list.is_empty() => {
                let seconds: Vec<i64> = list.iter().filter_map(Value::as_i64).collect();
                if let (Some(lo), Some(hi)) = (seconds.iter().min(), seconds.iter().max()) {
                    let default = if seconds.contains(&5) { 5 } else { seconds[0] };
                    let mut p = param("duration", "Duration", "int", "cell", json!(default));
                    (p.min, p.max) = (Some(*lo), Some(*hi));
                    p.values = seconds.iter().map(|s| json!(s)).collect();
                    p.presets = p.values.clone();
                    p.unit = Some("s".to_string());
                    params.push(p);
                }
            }
            Value::Object(range) => {
                if let (Some(lo), Some(hi)) = (range.get("min").and_then(Value::as_i64), range.get("max").and_then(Value::as_i64)) {
                    let mut p = param("duration", "Duration", "int", "cell", json!(5.clamp(lo, hi)));
                    (p.min, p.max) = (Some(lo), Some(hi));
                    p.presets = presets(lo, hi);
                    p.unit = Some("s".to_string());
                    p.hint = Some(format!("{lo} to {hi} seconds."));
                    params.push(p);
                }
            }
            _ => {}
        }
        if let Some(p) = params.last_mut().filter(|p| p.id == "duration" && mode_ids.iter().any(|m| m == "edit")) {
            p.lock = Some(Lock { modes: vec!["edit".to_string()], value: json!("auto"), hint: "Follows the source video".to_string() });
        }
    }
    if !ratios.is_empty() {
        // the form says "auto"; the request says the provider's own word for it
        let listed: Vec<String> = ratios.iter().map(|r| if Some(r) == auto.as_ref() { "auto".to_string() } else { r.clone() }).collect();
        let default = ["9:16", "1:1"].iter().find(|d| listed.iter().any(|r| r == *d)).map(|d| d.to_string()).unwrap_or_else(|| listed[0].clone());
        let mut p = param("aspect_ratio", "Aspect ratio", "enum", "cell", json!(default));
        p.options = listed;
        let follow: Vec<String> = mode_ids.iter().filter(|m| *m == "frames" || *m == "edit").cloned().collect();
        if !picture && !follow.is_empty() {
            p.lock = Some(Lock { modes: follow, value: json!("auto"), hint: "Follows the frame or the source video".to_string() });
        }
        if picture && auto.is_some() {
            p.hint = Some("Auto follows the first picture.".to_string());
        }
        params.push(p);
    }
    let sizes = texts(&options["resolutions"]);
    if !sizes.is_empty() {
        let default = options["default_resolution"].as_str().filter(|d| sizes.iter().any(|s| s == d)).unwrap_or(&sizes[0]).to_string();
        let mut p = param("resolution", if picture { "Size" } else { "Quality" }, "enum", "cell", json!(default));
        p.options = sizes.clone();
        params.push(p);
    }
    let qualities = texts(&options["qualities"]);
    if !qualities.is_empty() {
        let default = options["default_quality"].as_str().filter(|d| qualities.iter().any(|s| s == d)).unwrap_or(&qualities[0]).to_string();
        let mut p = param("quality", if sizes.is_empty() { "Quality" } else { "Detail" }, "enum", "cell", json!(default));
        p.options = qualities;
        params.push(p);
    }
    if !picture {
        // every video model says whether its result has sound: a switch where the model lets the person choose, a
        // fixed word where it does not
        // an edit keeps what the clip has: no sound switch there, and none is sent
        let always: Vec<String> = tasks_of
            .iter()
            .filter(|(m, list)| mode_ids.iter().any(|id| id == m) && (*m == "edit" || list.iter().all(|t| always_sound.iter().any(|a| a == t))))
            .map(|(m, _)| m.to_string())
            .collect();
        let mut p = param("sound", "Sound", "bool", "prompt", json!(offers_sound));
        if !offers_sound {
            p.lock = Some(Lock { modes: mode_ids.clone(), value: json!(false), hint: "This model makes no sound".to_string() });
        } else if !always.is_empty() {
            p.lock = Some(Lock { modes: always, value: json!(true), hint: "This way of making sets the sound".to_string() });
        }
        params.push(p);
    }

    // a setting that takes one value only in one way of making (the quote showed it)
    if let Some(fixed) = found["fixed"].as_object() {
        for (mode_id, settings) in fixed.iter().filter(|(m, _)| mode_ids.contains(m)) {
            for (setting, value) in settings.as_object().into_iter().flatten() {
                let Some(p) = params.iter_mut().find(|p| p.id == *setting) else { continue };
                match &mut p.lock {
                    None => p.lock = Some(Lock { modes: vec![mode_id.clone()], value: value.clone(), hint: "This way of making works with this value only".to_string() }),
                    Some(lock) if lock.value == *value => lock.modes.push(mode_id.clone()),
                    Some(_) => {}
                }
            }
        }
    }

    let unusable = whole.or_else(|| {
        if modes.is_empty() {
            Some(left_out.first().cloned().unwrap_or_else(|| "The app has no form for what this model does yet.".to_string()))
        } else {
            None
        }
    });
    let manifest = Manifest { id: id.clone(), name: name.clone(), kind: kind.to_string(), prompt_max_chars: PROMPT_MAX, prompt_optional, modes, inputs, params };
    let spec = json!({
        "v": 1,
        "shape": "generic",
        "fields": fields,
        "auto_ratio": auto,
        "no_auto_ratio": found["no_auto_ratio"].as_array().cloned().unwrap_or_default(),
        "no_prompt": no_prompt,
        "audio": offers_sound,
        "one_picture": picture && options["max_images"].is_number(),
    });
    Some(Mapped { id, name, maker, kind: kind.to_string(), manifest, unusable, left_out, price: price_of(entry), spec })
}

/// Every video and picture model of a catalogue answer (`{data: [...]}`), in its order.
pub fn map_catalogue(catalogue: &Value) -> Vec<Mapped> {
    catalogue["data"].as_array().map(|list| list.iter().filter_map(map_entry).collect()).unwrap_or_default()
}

/// How many models of each kind a catalogue answer lists, for the note of what was left out: `(videos and pictures,
/// others)`.
pub fn counts(catalogue: &Value) -> (usize, usize) {
    let list = catalogue["data"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let ours = list.iter().filter(|e| matches!(e["kind"].as_str(), Some("video" | "image"))).count();
    (ours, list.len() - ours)
}

/// Public files a quote may name: a picture, a short video and a sound file (the quote reads their size and length).
#[derive(Clone, Debug)]
pub struct SampleFiles {
    pub image: String,
    pub video: String,
    pub audio: String,
}

/// The smallest requests the form can send for a model: one for each way of making, with the model's default
/// settings (the shortest length), one file where a way needs one, and a second frames request with an end frame
/// where the model has one. Each is `(way, job)`; `way` is the mode id, or `frames+end`, `edit+image`.
pub fn sample_jobs(m: &Mapped, files: &SampleFiles) -> Vec<(String, Job)> {
    let mut out = Vec::new();
    let file_of = |kind: &str| match kind {
        "video" => files.video.clone(),
        "audio" => files.audio.clone(),
        _ => files.image.clone(),
    };
    for mode in &m.manifest.modes {
        let mut params = Map::new();
        for p in &m.manifest.params {
            let value = match p.lock.as_ref().filter(|l| l.modes.contains(&mode.id)) {
                Some(lock) => lock.value.clone(),
                None if p.id == "duration" => p.min.map_or(p.default.clone(), Value::from),
                None => p.default.clone(),
            };
            params.insert(p.id.clone(), value);
        }
        let refs_for = |roles: &[&String]| -> Vec<JobRef> {
            roles.iter().filter_map(|role| m.manifest.inputs.iter().find(|i| i.role == **role)).map(|i| JobRef { role: i.role.clone(), url: file_of(&i.kind) }).collect()
        };
        let job = |refs: Vec<JobRef>| Job {
            model: m.id.clone(),
            mode: mode.id.clone(),
            prompt: "A red ball rolls slowly across a white table.".to_string(),
            params: params.clone(),
            refs,
            max_cost_usd: None,
            spec: m.spec.clone(),
        };
        let required: Vec<&String> = mode.required.iter().collect();
        let all: Vec<&String> = mode.inputs.iter().collect();
        match mode.id.as_str() {
            "text" => out.push(("text".to_string(), job(Vec::new()))),
            "refs" => out.push(("refs".to_string(), job(refs_for(&all)))),
            "frames" => {
                out.push(("frames".to_string(), job(refs_for(&required))));
                if all.len() > required.len() {
                    out.push(("frames+end".to_string(), job(refs_for(&all))));
                }
            }
            _ => {
                out.push((mode.id.clone(), job(refs_for(&required))));
                if all.len() > required.len() {
                    out.push((format!("{}+image", mode.id), job(refs_for(&all))));
                }
            }
        }
    }
    out
}
