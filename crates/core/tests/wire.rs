use serde_json::{json, Map, Value};
use takes_core::wire::*;

fn params() -> Map<String, Value> {
    json!({"duration": 10, "v": 1}).as_object().unwrap().clone()
}

fn sample_generation() -> GenerationView {
    GenerationView { made_by: String::new(), made_by_name: String::new(),
        id: "g1".into(),
        short_id: "ab12".into(),
        client_key: "ck".into(),
        project_id: "p1".into(),
        created_at: 1_700_000_000,
        state: 2,
        progress: 100,
        model: "seedance-2.5".into(),
        mode: "text".into(),
        prompt: "a dog".into(),
        params: params(),
        width: 480,
        height: 854,
        duration_ms: 10_000,
        resolution: 0,
        has_audio: true,
        error_code: Some("rejected".into()),
        error_reason: Some("why".into()),
        poster: Some("h1".into()),
        preview: Some("h2".into()),
        proxy: Some("h3".into()),
        thumbhash: Some("AAEC".into()),
        refs: vec![RefView {
            role: "image".into(),
            ord: 0,
            hash: "h4".into(),
            ext: "png".into(),
            kind: "image".into(),
            name: "a.png".into(),
            bytes: 12,
            width: 1,
            height: 2,
            duration_ms: 0,
            thumb: Some("h5".into()),
        }],
        seq: 7,
        archived: true,
    }
}

fn check_keys(json: &Value) {
    for key in all_keys(json) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "{key}");
        }
    }
}

fn round<T: serde::Serialize + serde::de::DeserializeOwned>(v: &T) -> Value {
    let json = serde_json::to_value(v).unwrap();
    let back: T = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), json);
    check_keys(&json);
    json
}

#[test]
fn a_generation_round_trips_and_names_nothing_secret() {
    let g = sample_generation();
    let json = serde_json::to_value(&g).unwrap();
    assert_eq!(serde_json::from_value::<GenerationView>(json.clone()).unwrap().client_key, g.client_key);
    for key in all_keys(&json) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "{key}");
        }
    }
    assert!(all_keys(&json).contains(&"duration_ms".to_string()));
}

#[test]
fn an_error_keeps_its_extra_fields() {
    let e: ErrorBody = serde_json::from_str(r#"{"error":{"code":"name_taken","message":"m","id":"p1"}}"#).unwrap();
    assert_eq!(e.error.extra["id"], "p1");
    let json = round(&e);
    assert_eq!(json["error"]["id"], "p1");
}

#[test]
fn every_other_type_round_trips() {
    let user = UserView { id: "u".into(), email: "e@x".into(), name: "N".into(), role: "editor".into() };
    round(&user);
    round(&SessionView { token: "t".into(), user });
    round(&SignInBody { email: "e".into(), password: "p".into(), device: "d".into() });
    round(&AcceptInviteBody { token: "t".into(), name: "n".into(), password: "p".into(), device: "d".into() });
    let project =
        ProjectView { access: String::new(), joined: 0, shared_with: 0, id: "p".into(), name: "n".into(), archived: false, created_at: 5, seq: 3, created_by: "u".into(), owner_name: "N".into() };
    round(&project);
    round(&NewProjectBody { name: "n".into() });
    round(&PatchProjectBody { name: Some("n".into()), archived: None });
    round(&NewGenRef { role: "image".into(), hash: "h".into(), name: "a".into() });
    round(&NewGenerationBody {
        client_key: "k".into(),
        project_id: "p".into(),
        created_at: 1,
        model: "m".into(),
        mode: "text".into(),
        prompt: "x".into(),
        params: params(),
        refs: vec![NewGenRef { role: "image".into(), hash: "h".into(), name: "a".into() }],
    });
    let changes = Changes { gone: Vec::new(), removed: Vec::new(), hidden: Vec::new(), cursor: 9, more: true, projects: vec![project], generations: vec![sample_generation()] };
    let json = round(&changes);
    assert_eq!(json["generations"][0]["refs"][0]["ord"], 0);
}

#[test]
fn all_keys_finds_keys_at_any_depth() {
    let mut keys = all_keys(&json!({"a": {"b": [{"c": 1}]}, "d": 2}));
    keys.sort();
    assert_eq!(keys, ["a", "b", "c", "d"]);
}
