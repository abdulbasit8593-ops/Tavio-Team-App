use serde_json::{json, Value};
use takes_core::manifest::*;

fn model() -> Manifest {
    builtin_models().remove(0)
}

fn req(mode: &str, prompt: &str, params: Value, refs: Value) -> Request {
    serde_json::from_value(json!({"mode": mode, "prompt": prompt, "params": params, "refs": refs})).unwrap()
}

fn refs_of(role: &str, kind: &str, n: usize) -> Value {
    Value::Array((0..n).map(|_| json!({"role": role, "kind": kind, "duration_ms": 0})).collect())
}

fn problem(m: &Manifest, r: &Request) -> Problem {
    normalize(m, &[], r).unwrap_err()
}

#[test]
fn the_built_in_manifest_matches_the_spec() {
    let m = &builtin_models()[0];
    assert_eq!((m.id.as_str(), m.prompt_max_chars), ("seedance-2.5", 20480));
    let max = |role: &str| m.inputs.iter().find(|i| i.role == role).unwrap().max;
    assert_eq!((max("image"), max("video"), max("audio"), max("start"), max("end"), max("source")), (30, 10, 10, 1, 1, 1));
    let p = |id: &str| m.params.iter().find(|p| p.id == id).unwrap();
    assert_eq!(p("resolution").options, ["480p", "720p"]);
    assert_eq!(p("aspect_ratio").options, ["auto", "9:16", "16:9", "1:1", "3:4", "4:3", "21:9"]);
    assert_eq!((p("duration").min, p("duration").max), (Some(4), Some(30)));
    let total = |role: &str| m.inputs.iter().find(|i| i.role == role).unwrap().total_label.clone();
    assert_eq!(total("video").as_deref(), Some("Reference videos"));
    assert_eq!(total("audio").as_deref(), Some("Reference audio"));
}

#[test]
fn every_shared_case_holds() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/composer_cases_v1.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(cases.len(), 36);
    let m = model();
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let caps: Vec<String> = serde_json::from_value(case["caps"].clone()).unwrap();
        let r: Request = serde_json::from_value(case["req"].clone()).unwrap();
        let got = normalize(&m, &caps, &r);
        if let Some(want) = case.get("ok") {
            let want: Normalized = serde_json::from_value(want.clone()).unwrap();
            assert_eq!(got, Ok(want), "{name}");
        } else {
            let p = got.expect_err(name);
            assert_eq!(p.code, case["problem"].as_str().unwrap(), "{name}");
            assert_eq!(p.message, case["message"].as_str().unwrap(), "{name}");
        }
    }
}

#[test]
fn counts_and_sentences() {
    let m = model();
    let p = problem(&m, &req("refs", "x", json!({}), refs_of("image", "image", 31)));
    assert_eq!((p.code.as_str(), p.message.as_str()), ("too_many", "That is the limit: 30 images for one video."));
    let p = problem(&m, &req("refs", "x", json!({}), refs_of("audio", "audio", 11)));
    assert_eq!(p.message, "That is the limit: 10 audio clips for one video.");
    let p = problem(&m, &req("refs", "x", json!({}), refs_of("video", "video", 11)));
    assert_eq!(p.message, "That is the limit: 10 videos for one video.");
    assert!(normalize(&m, &[], &req("refs", "x", json!({}), refs_of("image", "image", 30))).is_ok());
    let p = problem(&m, &req("refs", "@Image3 waves", json!({}), refs_of("image", "image", 2)));
    assert_eq!(p.message, "The prompt mentions @Image3, but there is no such reference.");
    assert_eq!(problem(&m, &req("refs", "@Image0", json!({}), refs_of("image", "image", 2))).code, "bad_mention");
    assert!(normalize(&m, &[], &req("text", "mail me @home", json!({}), json!([]))).is_ok());
    // a mention is checked against its own kind
    assert_eq!(problem(&m, &req("refs", "@Audio1", json!({}), refs_of("image", "image", 1))).code, "bad_mention");
}

#[test]
fn prompt_length_counts_characters() {
    let m = model();
    let ok = req("text", &"é".repeat(20480), json!({}), json!([]));
    assert!(normalize(&m, &[], &ok).is_ok());
    let long = req("text", &"é".repeat(20481), json!({}), json!([]));
    let p = problem(&m, &long);
    assert_eq!((p.code.as_str(), p.message.as_str()), ("prompt_too_long", "The prompt is too long. The limit is 20,480 characters."));
}

#[test]
fn the_first_problem_wins() {
    let m = model();
    // bad_mode beats an empty prompt
    assert_eq!(problem(&m, &req("draft", "", json!({}), json!([]))).code, "bad_mode");
    // prompt_empty beats prompt_too_long (20,481 spaces are empty)
    assert_eq!(problem(&m, &req("text", &" ".repeat(20481), json!({}), json!([]))).code, "prompt_empty");
    // prompt_too_long beats mixed_inputs
    let long = "x".repeat(20481);
    assert_eq!(problem(&m, &req("edit", &long, json!({}), refs_of("start", "image", 1))).code, "prompt_too_long");
    // mixed_inputs beats a missing source and a bad value
    assert_eq!(problem(&m, &req("edit", "x", json!({"duration": 99}), refs_of("start", "image", 1))).code, "mixed_inputs");
    // a missing start beats end_without_start
    assert_eq!(problem(&m, &req("frames", "x", json!({}), refs_of("end", "image", 1))).code, "start_missing");
    // too_many beats refs_too_long (11 videos of 4 s)
    let videos = Value::Array((0..11).map(|_| json!({"role": "video", "kind": "video", "duration_ms": 4000})).collect());
    assert_eq!(problem(&m, &req("refs", "x", json!({}), videos)).code, "too_many");
    // bad_mention beats bad_value
    let p = problem(&m, &req("refs", "@Image2", json!({"duration": 1}), refs_of("image", "image", 1)));
    assert_eq!(p.code, "bad_mention");
}

#[test]
fn values_are_checked_and_locks_win() {
    let m = model();
    for (id, v) in [("duration", json!(3.5)), ("duration", json!("fast")), ("duration", json!(3)), ("sound", json!("yes")), ("aspect_ratio", json!("2:1"))] {
        let p = problem(&m, &req("text", "x", json!({ id: v }), json!([])));
        assert_eq!(p.code, "bad_value", "{id}");
    }
    let p = problem(&m, &req("text", "x", json!({"sound": 1}), json!([])));
    assert_eq!(p.message, "Sound has a value this model does not accept.");
    // a locked parameter takes the lock's value whatever was sent, even a bad one
    let r = req("edit", "x", json!({"aspect_ratio": "nonsense"}), json!([{"role":"source","kind":"video","duration_ms":0}]));
    assert_eq!(normalize(&m, &[], &r).unwrap().params["aspect_ratio"], json!("auto"));
    // unknown parameters are dropped
    let r = req("text", "x", json!({"seed": 4}), json!([]));
    assert!(!normalize(&m, &[], &r).unwrap().params.contains_key("seed"));
    // 30 is the top of the range, 4 the bottom
    for d in [4, 30] {
        assert!(normalize(&m, &[], &req("text", "x", json!({"duration": d}), json!([]))).is_ok());
    }
}

#[test]
fn view_serializes_for_the_front_end() {
    let v = serde_json::to_value(ModelView { manifest: model(), caps: vec!["web_search".into()] }).unwrap();
    assert_eq!(v["manifest"]["id"], "seedance-2.5");
    assert_eq!(v["caps"], json!(["web_search"]));
}

#[test]
fn stored_and_request_params_are_inverse() {
    let m = model();
    let n = normalize(&m, &[], &req("text", "a dog", json!({}), json!([]))).unwrap();
    let stored = stored_params("seedance-2.5", &n);
    assert_eq!((stored["v"].clone(), stored["model"].clone(), stored["mode"].clone()), (json!(1), json!("seedance-2.5"), json!("text")));
    assert_eq!(request_params(&stored), n.params);
    assert_eq!(row_fields(&n), Ok((10_000, 0, true))); // defaults: 10 s, 480p, sound on
}

#[test]
fn placeholder_sizes() {
    assert_eq!(placeholder_size("9:16", "480p", None), (480, 854));
    assert_eq!(placeholder_size("auto", "720p", Some((1920, 1080))), (1280, 720));
}

#[test]
fn row_fields_map_every_resolution_and_refuse_unknown_ones() {
    let m = model();
    let mut n = normalize(&m, &[], &req("text", "a dog", json!({}), json!([]))).unwrap();
    for (name, byte) in [("480p", 0u8), ("720p", 1), ("1080p", 2)] {
        n.params.insert("resolution".into(), json!(name));
        assert_eq!(row_fields(&n).unwrap().1, byte, "{name}");
    }
    n.params.insert("resolution".into(), json!("4k"));
    assert!(row_fields(&n).is_err());
    assert_eq!(placeholder_size("9:16", "1080p", None), (1080, 1920));
}

#[test]
fn no_param_id_collides_with_the_stored_keys() {
    for m in builtin_models() {
        for p in &m.params {
            assert!(!["v", "model", "mode"].contains(&p.id.as_str()), "{}", p.id);
        }
    }
}
