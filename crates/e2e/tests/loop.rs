//! The whole loop in one test process: the team server with its workers, the provider stand-in, and the app core
//! talking HTTP to them. Every test builds its own server on a throwaway database; laptops are driven by hand.

mod common;

use std::time::Duration;

use common::*;
use takes_app_core::RemoteError;
use takes_core::tile::{FLAG_POSTER, FLAG_PREVIEW, FLAG_PROXY, REASON_REAL_PERSON};
use takes_core::types::{Hash128, MediaKind};
use takes_media::{respond, MediaRequest, MEDIA_CHUNK};

const JOB_MS: u64 = 600;
const DONE_WITHIN: Duration = Duration::from_secs(30);

fn get(core: &takes_app_core::Core, path: &str, range: Option<&str>) -> u16 {
    respond(&core.store, &MediaRequest { path, range, if_none_match: None }, MEDIA_CHUNK).status
}

#[test]
fn sign_in_generate_and_play() {
    let w = world(JOB_MS);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    let password = ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let walk = core.project_create("Walk", now()).expect("the project is made on the server").id;
    // the laptop's clock two minutes ahead: the server must keep the laptop's time, not its own (a request stamped
    // before this database's first sign-in would wait for the editor's answer instead of being sent)
    let at = now() + 120;
    let id = ann.generate_text_at(walk, "a dog walks along a quiet street", at);

    ann.sync_until(|c| finished(c, id), DONE_WITHIN);
    let t = tile(&core, walk, id);
    assert_eq!(t.flags & (FLAG_POSTER | FLAG_PREVIEW | FLAG_PROXY), FLAG_POSTER | FLAG_PREVIEW | FLAG_PROXY, "{t:?}");
    assert_eq!((t.status, t.progress, t.reason), (2, 100, 0));
    let r = row(&core, id);
    let poster = Hash128::from_hex(r.poster.as_deref().unwrap()).unwrap();
    assert!(core.store.exists(MediaKind::Poster, poster), "the poster file is here");

    // Q32: local seconds go out as milliseconds and come back as the same seconds
    let sid = server_id(&core, id).expect("sent");
    assert_eq!(w.created_ms(&sid), at * 1000, "the server keeps the laptop's time in milliseconds");
    assert_eq!(r.created_at, at, "the answer comes back in seconds");

    // the proxy is not here until it is played; the first play fetches it, hash-checked
    let proxy = r.proxy.clone().expect("a proxy");
    let proxy_hash = Hash128::from_hex(&proxy).unwrap();
    assert!(!core.store.exists(MediaKind::Proxy, proxy_hash));
    assert_eq!(get(&core, &format!("proxy/{proxy}.mp4"), Some("bytes=0-")), 206);
    let fetched = std::fs::read(core.store.path(MediaKind::Proxy, proxy_hash)).expect("the proxy is in the store");
    assert_eq!(Hash128::of(&fetched).to_hex(), proxy);

    // Download writes the server's original, named with the server's short id (the one its Drive archive files carry)
    let path = core.download(id, 0).expect("the download");
    let short = w.short_id(&sid);
    assert!(path.ends_with(&format!("_{short}.mp4")), "{path} is not named with the short id {short}");
    assert_eq!(std::fs::read(&path).expect("the downloaded file"), w.original(&sid));
    assert!(row(&core, id).downloaded);

    // another computer of the same editor pulls the video with the same local time
    let dir2 = folder();
    let other = laptop(&w.base(), dir2.path());
    other.sign_in("ann@test.local", &password);
    other.sync_until(|c| videos(c).len() == 1 && finished(c, videos(c)[0].id), DONE_WITHIN);
    let pulled = &videos(&other.core())[0];
    assert_eq!((pulled.created_at, pulled.prompt.as_str()), (at, "a dog walks along a quiet street"));
}

#[test]
fn a_refusal_shows_the_real_person_reason() {
    let w = world(JOB_MS);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let p = core.project_create("Portraits", now()).unwrap().id;
    let id = ann.generate_text(p, "#fail a woman waves at the camera");

    ann.sync_until(|c| row(c, id).status == 3, DONE_WITHIN);
    let r = row(&core, id);
    assert_eq!((r.error_code.as_deref(), r.error_reason.as_deref()), (Some("content_policy"), Some("real_person")));
    let t = tile(&core, p, id);
    assert_eq!((t.status, t.reason), (3, REASON_REAL_PERSON));
    assert_eq!(t.flags & (FLAG_POSTER | FLAG_PREVIEW | FLAG_PROXY), 0);
    // never sent again: the server holds it once
    assert_eq!(w.count_with_key(&client_key(&core, id)), 1);
}

#[test]
fn a_second_editor_sees_nothing_of_the_first() {
    let w = world(JOB_MS);
    let (dir_a, dir_b) = (folder(), folder());
    let ann = laptop(&w.base(), dir_a.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let a = ann.core();
    let shared = a.project_create("Shared walk", now()).unwrap().id;
    let a1 = ann.generate_text(shared, "a red kite over a field");
    let a2 = ann.generate_text(shared, "a blue kite over a field");
    ann.sync_until(|c| finished(c, a1) && finished(c, a2), DONE_WITHIN);
    let ann_poster = row(&a, a1).poster.unwrap();

    let bob = laptop(&w.base(), dir_b.path());
    bob.join(&w.invite("bob@test.local"), "Bob");
    w.add_member(&project_server_id(&a, shared), "bob@test.local");
    let b = bob.core();
    bob.sync_until(|c| c.list_projects(false).unwrap().len() == 1, DONE_WITHIN);
    let projects = b.list_projects(false).unwrap();
    assert_eq!((projects[0].name.as_str(), projects[0].count), ("Shared walk", 0));
    assert!(videos(&b).is_empty(), "bob sees none of ann's videos");

    // bob asking the server for ann's poster: 404, and his store does not get it either. Asked before bob has a video:
    // the stand-in answers every job with the same sample file, so bob's own video will have the very same poster bytes
    // (and hash), which are then his too.
    let remote = b.remote.clone().expect("bob's server");
    match remote.media(MediaKind::Poster, &ann_poster) {
        Err(RemoteError::Api { status: 404, .. }) => {}
        other => panic!("not found expected, got {:?}", other.map(|b| b.len())),
    }
    assert_eq!(get(&b, &format!("poster/{ann_poster}.webp"), None), 404);
    assert!(!b.store.exists(MediaKind::Poster, Hash128::from_hex(&ann_poster).unwrap()));
    // nor ann's original
    let probe = dir_b.path().join("ann's original.mp4");
    assert!(matches!(remote.original(&server_id(&a, a1).unwrap(), &probe), Err(RemoteError::Api { status: 404, .. })));
    assert!(!probe.exists());

    let b1 = bob.generate_text(projects[0].id, "a green kite over a field");
    bob.sync_until(|c| finished(c, b1), DONE_WITHIN);
    assert_eq!(videos(&b).len(), 1);
    ann.sync_once();
    let mine: Vec<i64> = videos(&a).iter().map(|r| r.id).collect();
    assert_eq!(mine, vec![a1, a2], "ann still has her two, and not bob's");
    assert_eq!(b.list_projects(false).unwrap()[0].count, 1);
}

#[test]
fn offline_generate_is_sent_once_when_the_server_returns() {
    let mut w = world(JOB_MS);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let p = core.project_create("Night", now()).unwrap().id;

    w.stop_server();
    let id = ann.generate_text(p, "rain on a window at night");
    assert_eq!(tile(&core, p, id).status, 0, "the tile shows it queued at once");
    match ann.drain() {
        Err(RemoteError::Offline(_)) => {}
        other => panic!("offline expected, got {other:?}"),
    }
    assert_eq!(row(&core, id).status, 0);
    assert!(server_id(&core, id).is_none());

    w.start_server();
    ann.sync_until(|c| finished(c, id), DONE_WITHIN);
    assert_eq!(w.count_with_key(&client_key(&core, id)), 1, "sent exactly once");
    // more rounds send nothing more
    ann.sync_once();
    assert_eq!(w.count_with_key(&client_key(&core, id)), 1);
}

#[test]
fn closing_the_laptop_does_not_stop_the_video() {
    let w = world(1500);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let p = core.project_create("Harbour", now()).unwrap().id;
    let id = ann.generate_text(p, "boats rocking in a harbour");
    let report = ann.drain().expect("sent");
    assert_eq!(report.sent, 1);
    let sid = server_id(&core, id).expect("the server's id");
    assert_ne!(row(&core, id).status, 2, "not done when the laptop closes");
    drop(core);

    let closed = ann.close();
    w.wait_state(&sid, 2, DONE_WITHIN);
    let ann = closed.open();
    let state = ann.host.auth_state();
    assert!(state.signed_in, "the saved session resumes: {state:?}");
    let core = ann.core();
    assert!(ann.pull().expect("a pull"));
    let r = row(&core, id);
    assert_eq!((r.status, r.progress), (2, 100));
    assert_eq!(server_id(&core, id).as_deref(), Some(sid.as_str()));
}

#[test]
fn the_laptop_holds_no_provider_word() {
    let w = world(JOB_MS);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let p = core.project_create("Meadow", now()).unwrap().id;
    let good = ann.generate_text(p, "a horse runs through a meadow");
    let refused = ann.generate_text(p, "#fail a man smiles");
    // a request with a start picture: the file is claimed, then uploaded, then used again without a second upload
    let with_image = ann.generate_with_image(p, "@Image1 the horse turns its head");
    let again = ann.generate_with_image(p, "@Image1 the horse lowers its head");
    ann.sync_until(
        |c| finished(c, good) && row(c, refused).status == 3 && finished(c, with_image) && finished(c, again),
        DONE_WITHIN,
    );
    assert_eq!(row(&core, with_image).refs.len(), 1);
    assert_eq!(w.ref_files(), 1, "the server keeps the picture once");
    // play and download too, so every local table has had its say
    let proxy = row(&core, good).proxy.unwrap();
    assert_eq!(get(&core, &format!("proxy/{proxy}.mp4"), Some("bytes=0-")), 206);
    core.download(good, 0).expect("the download");

    let mut words: Vec<String> = ["revana", "standin", "stand-in", "cost", "price"].iter().map(|s| s.to_string()).collect();
    words.extend(w.standin.iter().cloned());
    let hits = provider_words(&core, &words);
    assert!(hits.is_empty(), "provider words in the local database: {hits:?}");
    let settings = std::fs::read_to_string(dir.path().join("settings.json")).expect("settings.json").to_lowercase();
    for word in &words {
        assert!(!settings.contains(word.as_str()), "settings.json holds {word:?}");
    }
    // the check itself sees what it looks for
    assert!(!provider_words(&core, &["meadow".to_string()]).is_empty());
}

#[test]
fn the_live_stream_says_when_something_changed() {
    let w = world(JOB_MS);
    let dir = folder();
    let ann = laptop(&w.base(), dir.path());
    ann.join(&w.invite("ann@test.local"), "Ann");
    let core = ann.core();
    let p = core.project_create("Stream", now()).unwrap().id;
    let remote = core.remote.clone().expect("ann's server");
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let listening = stop.clone();
    // the stream ends when the server stops at the end of the test (or at the next line after `stop`)
    std::thread::spawn(move || {
        let _ = remote.listen(&mut || { let _ = tx.send(()); }, &listening);
    });
    rx.recv_timeout(Duration::from_secs(10)).expect("one event when the stream opens");

    let id = ann.generate_text(p, "leaves falling in a park");
    assert_eq!(ann.drain().expect("sent").sent, 1);
    rx.recv_timeout(Duration::from_secs(10)).expect("an event once the request is in");
    // and the pull it asks for brings the change
    ann.sync_until(|c| finished(c, id), DONE_WITHIN);
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
}
