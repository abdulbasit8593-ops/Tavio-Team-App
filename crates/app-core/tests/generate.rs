mod common;

use common::{core_with_project, img, img_sized, request};
use serde_json::json;
use takes_app_core::{placeholder_size, DEFAULT_CAPS};
use takes_client_db::Filter;
use takes_core::tile::decode_tiles;

#[test]
fn one_press_is_one_queued_row_one_outbox_entry_and_its_refs() {
    let (_d, core, pid) = core_with_project();
    let a = img(&core);
    let req = request(pid, "refs", "@Image1 waves", json!({"duration": 8, "resolution": "720p", "aspect_ratio": "16:9"}), &[("image", a)]);
    let g = core.generate(&req, 1000).unwrap();
    let row = &core.rows(&[g.id.unwrap()]).unwrap()[0];
    assert_eq!((row.status, row.mode.as_str(), row.width, row.height, row.duration_ms, row.resolution, row.has_audio), (0, "refs", 1280, 720, 8000, 1, true));
    let p: serde_json::Value = serde_json::from_str(&row.params_json).unwrap();
    assert_eq!(
        (p["v"].clone(), p["model"].clone(), p["mode"].clone(), p["sound"].clone(), p["duration"].clone()),
        (json!(1), json!("seedance-2.5"), json!("refs"), json!(true), json!(8))
    );
    assert_eq!(row.model, "seedance-2.5");
    assert_eq!((row.refs.len(), row.refs[0].role.as_str(), row.refs[0].file.id), (1, "image", a));
    let out = core.db.read(|db| db.outbox_pending()).unwrap();
    assert_eq!((out.len(), out[0].generation_id, out[0].client_key.len()), (1, g.id.unwrap(), 32));
    assert!(out[0].client_key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    assert_eq!(core.running_count().unwrap(), 1);
}

#[test]
fn auto_duration_is_zero_and_sound_off_is_stored() {
    let (_d, core, pid) = core_with_project();
    let req = request(pid, "text", "a cat", json!({"duration": "auto", "sound": false}), &[]);
    let id = core.generate(&req, 5).unwrap().id.unwrap();
    let row = &core.rows(&[id]).unwrap()[0];
    assert_eq!((row.duration_ms, row.has_audio, row.resolution, row.width, row.height), (0, false, 0, 480, 854));
}

#[test]
fn thirty_fast_presses_are_thirty_rows() {
    let (_d, core, pid) = core_with_project();
    let ids: Vec<i64> = (0..30)
        .map(|i| core.generate(&request(pid, "text", &format!("take {i}"), json!({}), &[]), 1000).unwrap().id.unwrap())
        .collect();
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 30);
    let out = core.db.read(|db| db.outbox_pending()).unwrap();
    assert_eq!(out.len(), 30);
    let mut keys: Vec<_> = out.iter().map(|o| o.client_key.clone()).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 30);
    let f = Filter { query: String::new(), since: None, hide_failed: false, downloaded_only: false };
    let listed: Vec<i64> = decode_tiles(&core.tile_index(pid, &f).unwrap()).unwrap().iter().map(|t| t.id as i64).collect();
    let mut newest_first = ids.clone();
    newest_first.sort_by(|a, b| b.cmp(a));
    assert_eq!(listed, newest_first);
}

#[test]
fn a_problem_writes_nothing() {
    let (_d, core, pid) = core_with_project();
    let g = core.generate(&request(pid, "text", "   ", json!({}), &[]), 10).unwrap();
    let p = g.problem.unwrap();
    assert_eq!((g.id, p.code.as_str(), p.message.as_str()), (None, "prompt_empty", "Write a prompt first."));
    let written = |core: &takes_app_core::Core| {
        (core.db.read(|db| db.outbox_pending()).unwrap().len(), core.list_projects(false).unwrap()[0].count)
    };
    assert_eq!(written(&core), (0, 0));

    // Frames lock the ratio to the frame's own shape.
    let start = img_sized(&core, 1280, 720);
    let g = core.generate(&request(pid, "frames", "go", json!({"aspect_ratio": "9:16"}), &[("start", start)]), 11).unwrap();
    let row = &core.rows(&[g.id.unwrap()]).unwrap()[0];
    let p: serde_json::Value = serde_json::from_str(&row.params_json).unwrap();
    assert_eq!((p["aspect_ratio"].clone(), row.width, row.height), (json!("auto"), 854, 480));

    // A reference that does not exist is an error, and so are an unknown model and project.
    assert!(core.generate(&request(pid, "refs", "@Image1", json!({}), &[("image", 999)]), 12).is_err());
    let mut bad = request(pid, "text", "x", json!({}), &[]);
    bad.model = "nope".into();
    assert!(core.generate(&bad, 13).is_err());
    assert!(core.generate(&request(pid + 99, "text", "x", json!({}), &[]), 14).is_err());
    assert_eq!(written(&core), (1, 1)); // only the frames video
}

#[test]
fn a_mention_problem_comes_back_as_a_sentence() {
    let (_d, core, pid) = core_with_project();
    let g = core.generate(&request(pid, "text", "@Image2 dances", json!({}), &[]), 10).unwrap();
    assert_eq!(g.problem.unwrap().code, "bad_mention");
}

#[test]
fn a_source_video_gives_the_edit_its_size() {
    let (d, core, pid) = core_with_project();
    let path = d.path().join("v.mp4");
    std::fs::write(&path, b"not really a video").unwrap();
    let f = core.ref_add_path(&path, 1).unwrap();
    let f = core.ref_set_probe(f.id, 1920, 1080, 8000, None).unwrap();
    let g = core.generate(&request(pid, "edit", "make it night", json!({"resolution": "720p"}), &[("source", f.id)]), 20).unwrap();
    let row = &core.rows(&[g.id.unwrap()]).unwrap()[0];
    assert_eq!((row.width, row.height), (1280, 720));
}

#[test]
fn placeholder_sizes() {
    assert_eq!(placeholder_size("9:16", "480p", None), (480, 854));
    assert_eq!(placeholder_size("16:9", "720p", None), (1280, 720));
    assert_eq!(placeholder_size("1:1", "480p", None), (480, 480));
    assert_eq!(placeholder_size("21:9", "480p", None), (1120, 480));
    assert_eq!(placeholder_size("auto", "480p", None), (480, 854));
    assert_eq!(placeholder_size("auto", "720p", Some((1920, 1080))), (1280, 720));
    assert_eq!(placeholder_size("auto", "480p", Some((0, 0))), (480, 854));
    assert_eq!(placeholder_size("3:4", "480p", None), (480, 640));
    assert_eq!(placeholder_size("weird", "480p", None), (480, 854));
}

#[test]
fn project_commands_speak_in_sentences() {
    let (_d, core, pid) = core_with_project();
    assert_eq!(core.project_create("", 2).unwrap_err(), "Give the project a name.");
    assert_eq!(core.project_create("joint DROPS", 2).unwrap_err(), "You already have a project with that name.");
    let card = core.project_create("  Second  ", 5).unwrap();
    assert_eq!((card.name.as_str(), card.count, card.opened_at), ("Second", 0, 5));
    core.project_open(pid, 99).unwrap();
    assert_eq!(core.list_projects(false).unwrap()[0].opened_at, 99);
    core.project_rename(pid, "Renamed").unwrap();
    assert_eq!(core.project_rename(pid, "second").unwrap_err(), "You already have a project with that name.");
    core.project_set_archived(card.id, true).unwrap();
    assert_eq!(core.list_projects(true).unwrap().len(), 1);
    assert_eq!(core.models()[0].caps, DEFAULT_CAPS.iter().map(|c| c.to_string()).collect::<Vec<_>>());
}

#[test]
fn caps_come_from_the_config_when_it_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = common::config_in(dir.path());
    config.caps = Some(vec![]);
    let core = takes_app_core::Core::open(config, dir.path().join("dl"), "Tavio Generator").unwrap();
    assert_eq!(core.models()[0].caps, Vec::<String>::new());
    // With no capability the "needs" parameters are left out of what is sent.
    let pid = core.project_create("P", 1).unwrap().id;
    let id = core.generate(&request(pid, "text", "x", json!({}), &[]), 1).unwrap().id.unwrap();
    let p: serde_json::Value = serde_json::from_str(&core.rows(&[id]).unwrap()[0].params_json).unwrap();
    assert!(p.get("web_search").is_none());
}

#[test]
fn with_a_server_the_models_and_caps_are_the_servers() {
    use takes_app_core::Remote;
    let fake = common::FakeRemote::new();
    let (_d, core) = common::synced_core(&fake);
    let pid = common::local_project(&core, "P");
    // before the server's list arrived: no model to show, and Generate offers no provider feature
    assert!(core.models().is_empty());
    let id = core.generate(&request(pid, "text", "x", json!({}), &[]), 1).unwrap().id.unwrap();
    let p: serde_json::Value = serde_json::from_str(&core.rows(&[id]).unwrap()[0].params_json).unwrap();
    assert!(p.get("web_search").is_none());
    let store = |caps: &[&str]| {
        fake.set_caps(caps);
        let text = serde_json::to_string(&fake.models().unwrap()).unwrap();
        core.db.write(|db| db.state_set("models", &text)).unwrap();
    };
    let sent = |prompt: &str| -> serde_json::Value {
        let id = core.generate(&request(pid, "text", prompt, json!({}), &[]), 1).unwrap().id.unwrap();
        serde_json::from_str(&core.rows(&[id]).unwrap()[0].params_json).unwrap()
    };
    // the server offers no provider feature: the "needs" parameters stay out, whatever this build's defaults are
    store(&[]);
    assert_eq!(core.models()[0].caps, Vec::<String>::new());
    assert!(sent("one").get("web_search").is_none());
    store(&["web_search"]);
    assert_eq!(core.models()[0].caps, vec!["web_search".to_string()]);
    assert!(sent("two").get("web_search").is_some());
}
