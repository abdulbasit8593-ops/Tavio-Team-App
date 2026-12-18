//! Both provider shapes, the ledger and the limits in one test process (3b Task 23): the team server with its workers,
//! the stand-in in its Revana and Kie shapes, and the app core over HTTP. The editor never learns which provider made
//! a video, a limit refuses with one sentence and nothing else, the last-frame option appears only where a provider has
//! it, and a person switched off is signed out of the app.

mod common;

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use common::*;
use serde_json::json;
use takes_app_core::SyncTiming;
use takes_media::{respond, MediaRequest, MEDIA_CHUNK};
use takes_server::budgets::Period;

const DONE_WITHIN: Duration = Duration::from_secs(45);
const OVER_THE_DAY: &str = "You have reached your limit for today. Ask your manager.";

fn caps_of(core: &takes_app_core::Core) -> Vec<String> {
    let models = core.models();
    assert_eq!(models.len(), 1, "one model is offered");
    models[0].caps.clone()
}

#[test]
fn a_busy_first_provider_is_invisible_to_the_editor() {
    // a job takes 1.5 s at the stand-in: long enough for the laptop to see it running
    let mut w = world(1_500);
    w.add_kie_fallback();
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let p = core.project_create("Kites", now()).unwrap().id;
    // `#busy`: the first two creates are answered busy, here both by the Revana shape (it comes first in the list),
    // so the request moves on to the Kie shape. (`#down-revana` would do the same, but would put a provider's name
    // in the editor's own prompt, which the word check below reads.)
    let id = ann.generate_short(p, "a red kite over a field #busy");

    // the laptop sees one ordinary video: queued, then being made, then done; never failed or cancelled
    let seen = RefCell::new(vec![row(&core, id).status]);
    ann.sync_until(
        |c| {
            let status = row(c, id).status;
            if seen.borrow().last() != Some(&status) {
                seen.borrow_mut().push(status);
            }
            finished(c, id)
        },
        DONE_WITHIN,
    );
    let seen = seen.into_inner();
    assert_eq!((seen.first(), seen.last()), (Some(&0), Some(&2)), "{seen:?}");
    assert!(seen.iter().any(|s| matches!(s, 1 | 5 | 6 | 7)), "it was seen being made: {seen:?}");
    assert!(!seen.iter().any(|s| matches!(s, 3 | 4)), "{seen:?}");
    // it plays
    let proxy = row(&core, id).proxy.expect("a proxy");
    assert_eq!(respond(&core.store, &MediaRequest { path: &format!("proxy/{proxy}.mp4"), range: Some("bytes=0-"), if_none_match: None }, MEDIA_CHUNK).status, 206);

    // on the server the Kie shape made it, and the ledger moved the hold there before settling it
    let sid = server_id(&core, id).expect("sent");
    assert_eq!(w.provider_of(&sid), "kie");
    let rows = w.ledger_of(&sid);
    let kinds: Vec<(&str, f64)> = rows.iter().map(|(k, a, _)| (k.as_str(), *a)).collect();
    assert_eq!(kinds, [("hold", 0.45), ("release", 0.45), ("hold", 0.70), ("release", 0.70), ("settle", 0.45)], "{rows:?}");
    assert_eq!((&rows[1].2, &rows[3].2), (&json!({"why": "rerouted"}), &json!({"why": "settled"})));
    assert_eq!(w.count_with_key(&client_key(&core, id)), 1, "one request on the server");

    // and nothing on the laptop names a provider, a host of the stand-in, a cost or a price
    let mut words: Vec<String> = ["revana", "kie", "standin", "stand-in", "cost", "price", "credit"].iter().map(|s| s.to_string()).collect();
    words.extend(w.standin.iter().cloned());
    let hits = provider_words(&core, &words);
    assert!(hits.is_empty(), "provider words in the local database: {hits:?}");
}

#[test]
fn an_over_limit_request_fails_with_the_sentence_and_nothing_else() {
    let w = world(600);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    w.set_person_limit("ann@test.local", Period::Day, 0.50);
    let core = ann.core();
    let p = core.project_create("Budget", now()).unwrap().id;

    // 5 s at 480p holds 0.45: the first fits, the second would pass 0.50
    let first = ann.generate_short(p, "a green kite");
    ann.sync_until(|c| finished(c, first), DONE_WITHIN);
    let ledger = w.ledger_rows();
    let second = ann.generate_short(p, "a yellow kite");
    ann.sync_until(|c| row(c, second).status == 3, DONE_WITHIN);
    let r = row(&core, second);
    assert_eq!((r.error_code.as_deref(), r.error_reason.as_deref()), (Some("rejected"), Some(OVER_THE_DAY)));
    assert!(!OVER_THE_DAY.chars().any(|c| c.is_ascii_digit()), "no figure in the sentence");

    // nothing else: it left the outbox, the server keeps no row and no ledger line for it, and it is not sent again
    assert!(core.db.read(|db| db.outbox_pending()).unwrap().is_empty());
    let key = client_key(&core, second);
    assert_eq!(w.count_with_key(&key), 0);
    assert_eq!(w.ledger_rows(), ledger);
    ann.sync_once();
    assert_eq!((w.count_with_key(&key), row(&core, second).status), (0, 3));

    // a higher limit and a new press of Generate: made
    w.set_person_limit("ann@test.local", Period::Day, 5.0);
    let third = ann.generate_short(p, "a yellow kite");
    ann.sync_until(|c| finished(c, third), DONE_WITHIN);
    assert_eq!(row(&core, second).status, 3, "the refused one stays as it was");
}

#[test]
fn save_the_last_frame_appears_only_with_a_provider_that_has_it() {
    let mut w = world(600);
    w.add_kie_fallback();
    let (dir_a, dir_b) = (folder(), folder());

    // routed to the Revana shape first: the model comes without the option, and a request asking for it is taken
    // without it (an option the provider lacks is left out, as the composer leaves it out of More)
    let ann = laptop(&w.base(), dir_a.path());
    let password = ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    assert_eq!(caps_of(&core), Vec::<String>::new());
    let p = core.project_create("Frames", now()).unwrap().id;
    let with_frame = json!({"aspect_ratio": "9:16", "duration": 5, "resolution": "480p", "return_last_frame": true});
    let req = takes_app_core::GenerateRequest {
        project_id: p,
        model: "seedance-2.5".into(),
        mode: "text".into(),
        prompt: "a kite lands".into(),
        params: with_frame.as_object().cloned().unwrap(),
        refs: Vec::new(),
    };
    let made = core.generate(&req, now()).expect("Generate");
    let without = made.id.unwrap_or_else(|| panic!("taken: {:?}", made.problem.map(|p| p.message)));
    let stored: serde_json::Value = serde_json::from_str(&row(&core, without).params_json).unwrap();
    assert!(stored.get("return_last_frame").is_none(), "the option is left out: {stored}");

    // with the Kie shape first, a computer that connects gets the option and the frame comes down with the video
    w.kie_first();
    let other = laptop(&w.base(), dir_b.path());
    other.sign_in("ann@test.local", &password);
    let core_b = other.core();
    assert!(caps_of(&core_b).iter().any(|c| c == "return_last_frame"), "{:?}", caps_of(&core_b));
    let q = core_b.project_create("Frames 2", now()).unwrap().id;
    let id = other.generate_with(q, "a kite lands", with_frame);
    other.sync_until(|c| finished(c, id), DONE_WITHIN);
    let sid = server_id(&core_b, id).expect("sent");
    assert_eq!(w.provider_of(&sid), "kie");
    let video = std::path::PathBuf::from(core_b.download(id, 0).expect("the download"));
    assert_eq!(std::fs::read(&video).expect("the video"), w.original(&sid));
    let stem = video.file_stem().unwrap().to_string_lossy().into_owned();
    let frame = std::fs::read(video.with_file_name(format!("{stem}_last.jpg"))).expect("the last frame beside the video");
    assert!(frame.starts_with(&[0xFF, 0xD8]), "a JPEG");

    // a video made without the option downloads alone
    let plain = other.generate_short(q, "a kite rises");
    other.sync_until(|c| finished(c, plain), DONE_WITHIN);
    let video = std::path::PathBuf::from(core_b.download(plain, 0).expect("the download"));
    let stem = video.file_stem().unwrap().to_string_lossy().into_owned();
    assert!(!video.with_file_name(format!("{stem}_last.jpg")).exists());
}

#[test]
fn a_switched_off_person_is_signed_out_of_the_app() {
    let w = world(600);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let p = core.project_create("Lights out", now()).unwrap().id;
    let id = ann.generate_short(p, "a blue kite");
    ann.sync_until(|c| finished(c, id), DONE_WITHIN);
    let before = serde_json::to_value(videos(&core)).unwrap();

    // the sync loop runs as the app runs it: rounds, and the live stream that wakes them
    let timing = SyncTiming { idle: Duration::from_millis(200), retry_first: Duration::from_millis(50), retry_max: Duration::from_millis(200), models_every: Duration::from_secs(600) };
    let engine = Arc::new(ann.engine().with_timing(timing));
    let (stop, expired) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let (_wake, wake_rx) = mpsc::channel::<()>();
    let runner = {
        let (engine, stop, expired) = (engine.clone(), stop.clone(), expired.clone());
        std::thread::spawn(move || engine.run(stop, wake_rx, Box::new(move || {
            expired.fetch_add(1, Ordering::SeqCst);
        })))
    };
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(expired.load(Ordering::SeqCst), 0, "signed in while the person is on");

    let off = Instant::now();
    assert_eq!(w.switch_off("ann@test.local"), (1, 0));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !runner.is_finished() {
        assert!(Instant::now() < deadline, "the loop did not end; expired {} times", expired.load(Ordering::SeqCst));
        std::thread::sleep(Duration::from_millis(20));
    }
    let took = off.elapsed();
    runner.join().expect("the loop thread");
    // within a couple of rounds (the stream ends within one keep-alive and wakes the loop), and told once
    assert!(took < Duration::from_secs(5), "the session ended after {took:?}");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(expired.load(Ordering::SeqCst), 1);
    assert!(stop.load(Ordering::SeqCst), "the loop stopped itself");
    // the local rows are as they were
    assert_eq!(serde_json::to_value(videos(&core)).unwrap(), before);
}
