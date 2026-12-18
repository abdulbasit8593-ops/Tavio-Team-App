mod common;

use common::{
    gen_view, generate_text, img, local_project, open_host, open_host_with, project_view, request, row, synced_core,
    wait_until, Events, FakeGate, FakeRemote,
};
use serde_json::json;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use takes_app_core::{Core, DrainReport, Event, Host, MemoryKeychain, RemoteError, SyncEngine, SyncTiming};
use takes_app_core::drain::STUCK;
use takes_client_db::retry_wait_secs;
use takes_core::types::Hash128;

const SERVER: &str = "http://127.0.0.1:8787";
const EMAIL: &str = "a@x.co";
const PW: &str = "long enough pw";

/// Unix seconds.
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

/// Short waits so the loop tests stay fast.
fn quick() -> SyncTiming {
    SyncTiming { idle: Duration::from_millis(100), retry_first: Duration::from_millis(10), retry_max: Duration::from_millis(80), models_every: Duration::from_secs(600) }
}

fn engine(core: &Arc<Core>) -> (SyncEngine, Events) {
    let events: Events = Default::default();
    let sink = events.clone();
    (SyncEngine::new(core.clone(), Arc::new(move |e| sink.lock().unwrap().push(e))), events)
}

fn take(events: &Events) -> Vec<Event> {
    std::mem::take(&mut *events.lock().unwrap())
}

fn gens_events(events: &[Event]) -> Vec<takes_app_core::sim::Change> {
    events.iter().filter_map(|e| if let Event::Gens(c) = e { Some(c.clone()) } else { None }).collect()
}

fn projects_events(events: &[Event]) -> usize {
    events.iter().filter(|e| matches!(e, Event::Projects)).count()
}

fn count_rows(core: &Core) -> i64 {
    core.db.read(|db| Ok(db.conn().query_row("SELECT COUNT(*) FROM generations", [], |r| r.get(0))?)).unwrap()
}

fn local_id_of(core: &Core, server_id: &str) -> i64 {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT id FROM generations WHERE server_id = ?1", [server_id], |r| r.get(0))?))
        .unwrap()
}

fn server_id_of(core: &Core, id: i64) -> Option<String> {
    core.db.read(|db| Ok(db.conn().query_row("SELECT server_id FROM generations WHERE id = ?1", [id], |r| r.get(0))?)).unwrap()
}

fn project_server_id(core: &Core, pid: i64) -> Option<String> {
    core.db.read(|db| Ok(db.conn().query_row("SELECT server_id FROM projects WHERE id = ?1", [pid], |r| r.get(0))?)).unwrap()
}

fn client_key(core: &Core, id: i64) -> String {
    core.db.read(|db| Ok(db.conn().query_row("SELECT client_key FROM generations WHERE id = ?1", [id], |r| r.get(0))?)).unwrap()
}

fn ready(core: &Core) -> Vec<i64> {
    core.db.read(|db| db.outbox_ready(i64::MAX)).unwrap().iter().map(|j| j.generation_id).collect()
}

fn is_offline<T: std::fmt::Debug>(r: Result<T, RemoteError>) -> bool {
    matches!(r, Err(RemoteError::Offline(_)))
}

#[test]
fn pull_applies_every_page_and_says_what_changed() {
    let fake = FakeRemote::new();
    let p = fake.push_project(project_view("S1", "Shared", 1_790_000_000_000));
    for i in 0..1200 {
        fake.push(gen_view(&format!("G{i}"), &p.id, 1_790_000_000_000 + i * 1000));
    }
    let (_d, core) = synced_core(&fake);
    let (eng, events) = engine(&core);

    assert!(eng.pull_once().unwrap());
    assert_eq!(fake.pulls(), 3, "pages of 500 until more is false");
    assert_eq!(count_rows(&core), 1200);
    assert_eq!(core.db.read(|db| db.cursor()).unwrap(), 1201, "the last seq");
    let projects = core.list_projects(false).unwrap();
    assert_eq!((projects.len(), projects[0].name.as_str()), (1, "Shared"));
    // the server speaks epoch milliseconds, the local rows unix seconds
    let first = local_id_of(&core, "G0");
    assert_eq!(row(&core, first).created_at, 1_790_000_000);

    let got = take(&events);
    assert_eq!(projects_events(&got), 1);
    let gens = gens_events(&got);
    assert!(!gens.is_empty());
    assert!(gens.iter().all(|c| c.project_id == projects[0].id));
    // the first two pages touch 500 videos each (more than 200): read the project again
    assert!(gens[0].resync && gens[0].ids.is_empty());
    assert!(gens.iter().filter(|c| c.resync).count() >= 1);
    assert!(gens.iter().all(|c| c.resync || !c.ids.is_empty()));

    assert!(!eng.pull_once().unwrap());
    assert!(take(&events).is_empty());
}

#[test]
fn a_small_change_names_its_videos() {
    let fake = FakeRemote::new();
    let p = fake.push_project(project_view("S1", "Shared", 1_790_000_000_000));
    let mut g = fake.push(gen_view("G1", &p.id, 1_790_000_000_000));
    fake.push(gen_view("G2", &p.id, 1_790_000_001_000));
    let (_d, core) = synced_core(&fake);
    let (eng, events) = engine(&core);
    assert!(eng.pull_once().unwrap());
    take(&events);

    (g.state, g.progress) = (1, 40);
    fake.push(g);
    assert!(eng.pull_once().unwrap());
    let pid = core.list_projects(false).unwrap()[0].id;
    let id = local_id_of(&core, "G1");
    let got = take(&events);
    assert_eq!(gens_events(&got), vec![takes_app_core::sim::Change { project_id: pid, ids: vec![id], resync: false }]);
    assert_eq!(projects_events(&got), 0);
    let r = row(&core, id);
    assert_eq!((r.status, r.progress), (1, 40));
}

#[test]
fn drain_uploads_a_missing_reference_once_and_sends_each_request_once() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let a = img(&core);
    let params = json!({"duration": 5, "aspect_ratio": "16:9"});
    let one = core.generate(&request(pid, "refs", "@Image1 waves", params.clone(), &[("image", a)]), 1000).unwrap().id.unwrap();
    let two = core.generate(&request(pid, "refs", "@Image1 sand", params, &[("image", a)]), 1001).unwrap().id.unwrap();
    let (eng, events) = engine(&core);

    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 2, rejected: 0, left: 0 });
    assert_eq!((fake.puts(), fake.claims(), fake.created()), (1, 1, 2));
    // the project went to the server first and is bound to it
    let server_project = fake.project_named("Joint drops").expect("the project was created on the server");
    assert_eq!(project_server_id(&core, pid).as_deref(), Some(server_project.id.as_str()));
    for id in [one, two] {
        let key = client_key(&core, id);
        let on_server = fake.by_key(&key).expect("sent");
        assert_eq!(server_id_of(&core, id).as_deref(), Some(on_server.id.as_str()));
        assert_eq!(on_server.project_id, server_project.id);
        // the stored params go without v, model and mode (the fake adds them back like the server)
        assert_eq!(on_server.params["duration"], json!(5));
        assert_eq!(on_server.refs.len(), 1);
        assert_eq!(on_server.refs[0].hash, Hash128::of(&std::fs::read(core.store.ref_path(
            Hash128::from_hex(&on_server.refs[0].hash).unwrap(), "png")).unwrap()).to_hex());
    }
    // the request leaves in epoch milliseconds; the local row keeps its unix seconds
    assert_eq!(fake.by_key(&client_key(&core, one)).unwrap().created_at, 1_000_000);
    assert_eq!(row(&core, one).created_at, 1000);
    assert!(ready(&core).is_empty());
    let got = take(&events);
    assert_eq!(projects_events(&got), 1);
    let mut sent: Vec<i64> = gens_events(&got).into_iter().flat_map(|c| c.ids).collect();
    sent.sort();
    assert_eq!(sent, vec![one, two]);

    assert_eq!(eng.drain_once(3000).unwrap(), DrainReport { sent: 0, rejected: 0, left: 0 });
    assert_eq!((fake.puts(), fake.claims(), fake.created()), (1, 1, 2));
    assert!(take(&events).is_empty());
}

#[test]
fn a_file_the_server_already_holds_is_claimed_not_uploaded() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let a = img(&core);
    let hash = core.ref_files(&[a]).unwrap()[0].hash.clone();
    fake.hold_file(&hash);
    core.generate(&request(pid, "refs", "@Image1 waves", json!({}), &[("image", a)]), 1000).unwrap();
    let (eng, _events) = engine(&core);
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 1, rejected: 0, left: 0 });
    assert_eq!((fake.puts(), fake.claims(), fake.created()), (0, 1, 1));
}

#[test]
fn a_project_whose_name_is_taken_joins_the_servers_project() {
    let fake = FakeRemote::new();
    let theirs = fake.push_project(project_view("S1", "Joint drops", 1_790_000_000_000));
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let id = generate_text(&core, pid, "a cat", "16:9", 1000);
    let (eng, _events) = engine(&core);
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 1, rejected: 0, left: 0 });
    assert_eq!(fake.project_count(), 1);
    assert_eq!(project_server_id(&core, pid).as_deref(), Some(theirs.id.as_str()));
    assert_eq!(fake.by_key(&client_key(&core, id)).unwrap().project_id, theirs.id);
}

#[test]
fn a_reference_the_server_lost_is_uploaded_again_next_round() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let a = img(&core);
    let id = core.generate(&request(pid, "refs", "@Image1 waves", json!({}), &[("image", a)]), 1000).unwrap().id.unwrap();
    let hash = core.ref_files(&[a]).unwrap()[0].hash.clone();
    // this laptop believes the server has the file; the server says it does not
    core.db.write(|db| db.set_ref_uploaded(&hash, true)).unwrap();
    let (eng, _events) = engine(&core);
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 0, rejected: 0, left: 1 });
    let tries: i64 =
        core.db.read(|db| Ok(db.conn().query_row("SELECT tries FROM outbox WHERE generation_id = ?1", [id], |r| r.get(0))?)).unwrap();
    assert_eq!(tries, 1);
    assert_eq!(ready(&core), vec![id]);
    // that try counted, so the next one is spaced out (phase 3b): the round it is due in uploads the file and sends it
    let due = 2000 + retry_wait_secs(1);
    assert_eq!(eng.drain_once(due - 1).unwrap(), DrainReport::default(), "not before it is due");
    assert_eq!(eng.drain_once(due).unwrap(), DrainReport { sent: 1, rejected: 0, left: 0 });
    assert_eq!((fake.puts(), fake.created()), (1, 1));
}

#[test]
fn a_crash_after_the_post_resends_and_gets_the_same_video() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let id = generate_text(&core, pid, "a cat", "16:9", 1000);
    let key = client_key(&core, id);
    let (eng, _events) = engine(&core);

    fake.lose_next_answer();
    assert!(is_offline(eng.drain_once(2000)));
    assert_eq!(ready(&core), vec![id], "the outbox still lists the request");
    assert_eq!(server_id_of(&core, id), None);
    assert_eq!(fake.with_key(&key).len(), 1, "the server stored it");

    assert_eq!(eng.drain_once(2001).unwrap(), DrainReport { sent: 1, rejected: 0, left: 0 });
    let on_server = fake.with_key(&key);
    assert_eq!(on_server.len(), 1, "exactly one video for that key");
    assert_eq!(fake.created(), 1);
    assert_eq!(server_id_of(&core, id).as_deref(), Some(on_server[0].id.as_str()));
    assert!(ready(&core).is_empty());
}

/// Two queued requests made before the sign-in (on explicit files), then a Host signed in on them and one more request.
fn signed_in_with_old_requests() -> (tempfile::TempDir, Host, Events, Arc<FakeRemote>, i64, [i64; 3]) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("files").join("takes.db");
    let media = dir.path().join("files").join("media");
    let (pid, a, b) = {
        let mut config = common::config_in(dir.path());
        (config.db, config.media) = (db.clone(), media.clone());
        let core = Core::open(config, dir.path().join("dl"), "Tavio Generator").unwrap();
        let pid = core.project_create("Joint drops", 1).unwrap().id;
        (pid, generate_text(&core, pid, "old one", "16:9", 10), generate_text(&core, pid, "old two", "16:9", 20))
    };
    let gate = FakeGate::new();
    gate.add_user(EMAIL, PW);
    let fake = FakeRemote::new();
    gate.serve(EMAIL, &fake);
    let keychain = Arc::new(MemoryKeychain::default());
    let data = dir.path().join("data");
    let args = ["app.exe", "--db", db.to_str().unwrap(), "--media", media.to_str().unwrap()];
    let (host, events) = open_host(&args, &data, &keychain, &gate);
    host.sign_in(SERVER, EMAIL, PW).unwrap();
    let c = generate_text(&host.core().unwrap(), pid, "new one", "16:9", now() + 1);
    (dir, host, events, fake, pid, [a, b, c])
}

#[test]
fn requests_made_before_sign_in_wait_for_the_answer() {
    let (_d, host, events, fake, pid, [a, b, c]) = signed_in_with_old_requests();
    let core = host.core().unwrap();
    let (eng, _e) = engine(&core);
    assert_eq!(eng.drain_once(now()).unwrap(), DrainReport { sent: 1, rejected: 0, left: 0 });
    assert_eq!(fake.created(), 1);
    assert!(fake.by_key(&client_key(&core, c)).is_some());
    assert_eq!(host.auth_state().presignin, 2);

    let s = host.presignin_answer(true).unwrap();
    assert_eq!(s.presignin, 0);
    assert_eq!(eng.drain_once(now()).unwrap(), DrainReport { sent: 2, rejected: 0, left: 0 });
    assert_eq!(fake.created(), 3);
    assert!(project_server_id(&core, pid).is_some());
    for id in [a, b, c] {
        assert!(server_id_of(&core, id).is_some());
    }
    assert!(events.lock().unwrap().is_empty(), "sending changes no local row by itself");

    // a fresh copy kept here: both are cancelled locally and never leave
    let (_d, host, events, fake, pid, [a, b, _c]) = signed_in_with_old_requests();
    let core = host.core().unwrap();
    let (eng, _e) = engine(&core);
    let s = host.presignin_answer(false).unwrap();
    assert_eq!(s.presignin, 0);
    assert_eq!(eng.drain_once(now()).unwrap(), DrainReport { sent: 1, rejected: 0, left: 0 });
    assert_eq!(eng.drain_once(now()).unwrap(), DrainReport { sent: 0, rejected: 0, left: 0 });
    assert_eq!(fake.created(), 1);
    assert_eq!((row(&core, a).status, row(&core, b).status), (4, 4));
    assert_eq!(host.auth_state().presignin, 0);
    let got = take(&events);
    assert_eq!(gens_events(&got), vec![takes_app_core::sim::Change { project_id: pid, ids: vec![a, b], resync: false }]);
}

#[test]
fn a_refused_request_fails_with_the_servers_sentence() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let id = generate_text(&core, pid, "a cat", "16:9", 1000);
    let (eng, events) = engine(&core);
    fake.refuse_next("refs_too_long", "Reference videos can be 30 seconds in total.");
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 0, rejected: 1, left: 0 });
    let r = row(&core, id);
    assert_eq!((r.status, r.error_code.as_deref()), (3, Some("rejected")));
    assert_eq!(r.error_reason.as_deref(), Some("Reference videos can be 30 seconds in total."));
    assert!(ready(&core).is_empty());
    assert_eq!(gens_events(&take(&events)), vec![takes_app_core::sim::Change { project_id: pid, ids: vec![id], resync: false }]);
    assert_eq!(fake.created(), 0);
}

#[test]
fn too_many_requests_stops_the_round_and_keeps_the_rest() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let one = generate_text(&core, pid, "one", "16:9", 1000);
    let two = generate_text(&core, pid, "two", "16:9", 1001);
    let (eng, events) = engine(&core);
    fake.busy_next();
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 0, rejected: 0, left: 2 });
    assert_eq!(fake.created(), 0);
    assert_eq!(ready(&core), vec![one, two]);
    assert_eq!(row(&core, one).status, 0);
    assert_eq!(projects_events(&take(&events)), 1, "only the project changed");
    assert_eq!(eng.drain_once(2001).unwrap(), DrainReport { sent: 2, rejected: 0, left: 0 });
}

#[test]
fn offline_changes_nothing_and_an_expired_session_ends_the_loop() {
    let fake = FakeRemote::new();
    fake.push_project(project_view("S1", "Shared", 1_790_000_000_000));
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let id = generate_text(&core, pid, "a cat", "16:9", 1000);
    let (eng, events) = engine(&core);

    fake.set_offline(true);
    assert!(is_offline(eng.pull_once()));
    assert!(is_offline(eng.drain_once(2000)));
    assert_eq!(ready(&core), vec![id]);
    assert_eq!(core.db.read(|db| db.cursor()).unwrap(), 0);
    assert_eq!(core.list_projects(false).unwrap().len(), 1);
    assert!(take(&events).is_empty());

    fake.set_offline(false);
    fake.expire();
    let expired = Arc::new(AtomicUsize::new(0));
    let count = expired.clone();
    let eng = Arc::new(eng.with_timing(quick()));
    let stop = Arc::new(AtomicBool::new(false));
    let (_wake_tx, wake_rx) = mpsc::channel();
    let started = Instant::now();
    let loop_stop = stop.clone();
    let worker = std::thread::spawn(move || {
        eng.run(loop_stop, wake_rx, Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }))
    });
    assert!(wait_until(Duration::from_secs(2), || worker.is_finished()), "the loop ends within 2 s");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(expired.load(Ordering::SeqCst), 1);
    assert_eq!(ready(&core), vec![id]);
}

/// A Host with the sync loop on, short waits, signed in to `fake`.
fn syncing_host(dir: &Path, fake: &Arc<FakeRemote>) -> (Host, Events, Arc<FakeGate>) {
    let gate = FakeGate::new();
    gate.add_user(EMAIL, PW);
    gate.serve(EMAIL, fake);
    let keychain = Arc::new(MemoryKeychain::default());
    let (host, events) = open_host_with(&["app.exe"], dir, &keychain, &gate, true);
    host.set_sync_timing(SyncTiming { idle: Duration::from_secs(20), ..quick() });
    host.sign_in(SERVER, EMAIL, PW).unwrap();
    (host, events, gate)
}

fn session_flips(events: &Events) -> Vec<bool> {
    events.lock().unwrap().iter().filter_map(|e| if let Event::Session(s) = e { Some(s.online) } else { None }).collect()
}

#[test]
fn the_loop_sends_after_a_kick_follows_the_stream_and_says_when_it_is_offline() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeRemote::new();
    let (host, events, _gate) = syncing_host(dir.path(), &fake);
    let core = host.core().unwrap();
    // the first round stores the server's models
    assert!(wait_until(Duration::from_secs(2), || core.db.read(|db| db.state_get("models")).unwrap().is_some()));
    let models: serde_json::Value = serde_json::from_str(&core.db.read(|db| db.state_get("models")).unwrap().unwrap()).unwrap();
    assert_eq!(models[0]["caps"], json!([]));

    // Generate, then a kick: sent long before the 20 s idle wait ends
    let pid = core.project_create("Joint drops", 1).unwrap().id;
    let id = generate_text(&core, pid, "a cat", "16:9", now());
    host.kick();
    assert!(wait_until(Duration::from_secs(2), || server_id_of(&core, id).is_some()));
    assert_eq!(fake.created(), 1);

    // a change on the server reaches the laptop through the live stream
    let server_project = fake.project_named("Joint drops").unwrap();
    fake.push(gen_view("G-other", &server_project.id, 1_790_000_000_000));
    assert!(wait_until(Duration::from_secs(2), || count_rows(&core) == 2));

    // offline and back: each flip is one Session event
    assert!(session_flips(&events).is_empty());
    fake.set_offline(true);
    assert!(wait_until(Duration::from_secs(2), || !host.auth_state().online));
    assert_eq!(session_flips(&events), vec![false]);
    fake.set_offline(false);
    assert!(wait_until(Duration::from_secs(2), || host.auth_state().online));
    assert_eq!(session_flips(&events), vec![false, true]);
    host.sign_out().unwrap();
}

#[test]
fn signing_out_stops_the_loop_before_anything_else_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeRemote::new();
    let p = fake.push_project(project_view("S1", "Shared", 1_790_000_000_000));
    let (host, events, _gate) = syncing_host(dir.path(), &fake);
    let core = host.core().unwrap();
    assert!(wait_until(Duration::from_secs(2), || core.list_projects(false).unwrap().len() == 1));
    fake.push(gen_view("G1", &p.id, 1_790_000_000_000));
    assert!(wait_until(Duration::from_secs(2), || count_rows(&core) == 1));

    host.sign_out().unwrap();
    let seen = events.lock().unwrap().len();
    let cursor = core.db.read(|db| db.cursor()).unwrap();
    fake.push(gen_view("G2", &p.id, 1_790_000_001_000));
    fake.set_offline(true);
    fake.set_offline(false);
    std::thread::sleep(Duration::from_millis(150));
    let calls = fake.calls();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.calls(), calls, "the loop no longer calls the server");
    assert_eq!(events.lock().unwrap().len(), seen, "nothing is emitted for the signed-out account");
    assert_eq!(count_rows(&core), 1, "nothing is written into its database");
    assert_eq!(core.db.read(|db| db.cursor()).unwrap(), cursor);
}

#[test]
fn switching_accounts_stops_the_first_accounts_loop() {
    let dir = tempfile::tempdir().unwrap();
    let fake_a = FakeRemote::new();
    let pa = fake_a.push_project(project_view("SA", "Only a", 1_790_000_000_000));
    let (host, events, gate) = syncing_host(dir.path(), &fake_a);
    let core_a = host.core().unwrap();
    assert!(wait_until(Duration::from_secs(2), || core_a.list_projects(false).unwrap().len() == 1));

    let fake_b = FakeRemote::new();
    fake_b.push_project(project_view("SB", "Only b", 1_790_000_000_000));
    gate.add_user("b@x.co", "another long pw");
    gate.serve("b@x.co", &fake_b);
    host.sign_in(SERVER, "b@x.co", "another long pw").unwrap();
    let core_b = host.core().unwrap();
    assert!(!Arc::ptr_eq(&core_a, &core_b));
    assert!(wait_until(Duration::from_secs(2), || core_b.list_projects(false).unwrap().len() == 1));
    let seen = events.lock().unwrap().len();

    // a's server keeps changing; a's loop is gone, so nothing of it reaches either database or the web view
    fake_a.push(gen_view("GA", &pa.id, 1_790_000_000_000));
    std::thread::sleep(Duration::from_millis(150));
    let calls_a = fake_a.calls();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake_a.calls(), calls_a);
    assert_eq!((count_rows(&core_a), count_rows(&core_b)), (0, 0));
    assert_eq!(events.lock().unwrap().len(), seen);
    let names: Vec<String> = core_b.list_projects(false).unwrap().into_iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["Only b".to_string()]);

    // an old session ending later does not sign the new account out
    fake_a.expire();
    std::thread::sleep(Duration::from_millis(200));
    assert!(host.auth_state().signed_in);
    assert_eq!(host.auth_state().user.unwrap().email, "b@x.co");
    host.sign_out().unwrap();
}

#[test]
fn an_expired_session_signs_out_through_the_loop() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeRemote::new();
    let (host, events, _gate) = syncing_host(dir.path(), &fake);
    let core = host.core().unwrap();
    assert!(wait_until(Duration::from_secs(2), || core.db.read(|db| db.state_get("models")).unwrap().is_some()));
    fake.expire();
    host.kick();
    let signed_out = || -> Vec<bool> {
        events.lock().unwrap().iter().filter_map(|e| if let Event::Session(s) = e { Some(s.signed_in) } else { None }).collect()
    };
    // the event follows the local sign-out (keychain and settings first), so wait for the event itself
    assert!(wait_until(Duration::from_secs(2), || !host.auth_state().signed_in && !signed_out().is_empty()));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(signed_out(), vec![false]);
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
}

#[test]
fn a_reference_file_gone_from_this_computer_rejects_the_request() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let a = img(&core);
    let id = core.generate(&request(pid, "refs", "@Image1 waves", json!({}), &[("image", a)]), 1000).unwrap().id.unwrap();
    let file = &core.ref_files(&[a]).unwrap()[0];
    std::fs::remove_file(core.store.ref_path(Hash128::from_hex(&file.hash).unwrap(), &file.ext)).unwrap();
    let (eng, events) = engine(&core);
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 0, rejected: 1, left: 0 });
    let r = row(&core, id);
    assert_eq!(
        (r.status, r.error_code.as_deref(), r.error_reason.as_deref()),
        (3, Some("rejected"), Some("A reference file of this request is no longer on this computer."))
    );
    assert_eq!((fake.puts(), fake.created()), (0, 0));
    assert!(ready(&core).is_empty(), "never tried again");
    assert!(gens_events(&take(&events)).iter().any(|c| c.ids == vec![id]));
}

#[test]
fn a_sent_request_the_row_cannot_take_is_tried_again_and_counted() {
    let fake = FakeRemote::new();
    let p = fake.push_project(project_view("S1", "Shared", 1_790_000_000_000));
    fake.push(gen_view("G1", &p.id, 1_790_000_000_000));
    let (_d, core) = synced_core(&fake);
    let (eng, _events) = engine(&core);
    eng.pull_once().unwrap();
    let pid = local_project(&core, "Joint drops");
    let id = generate_text(&core, pid, "a cat", "16:9", 1000);
    // the server answers with the id another local row already holds: the row cannot take it
    fake.answer_next_with_id("G1");
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 0, rejected: 0, left: 1 });
    let tries: i64 =
        core.db.read(|db| Ok(db.conn().query_row("SELECT tries FROM outbox WHERE generation_id = ?1", [id], |r| r.get(0))?)).unwrap();
    assert_eq!(tries, 1);
    assert_eq!(ready(&core), vec![id], "still waiting");
    assert_eq!(server_id_of(&core, id), None);
}

#[test]
fn a_failing_model_list_does_not_stop_pull_and_drain() {
    let fake = FakeRemote::new();
    fake.fail_models(true);
    let p = fake.push_project(project_view("S1", "Shared", 1_790_000_000_000));
    fake.push(gen_view("G1", &p.id, 1_790_000_000_000));
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let id = generate_text(&core, pid, "a cat", "16:9", 1000);
    let (eng, _events) = engine(&core);
    let eng = Arc::new(eng.with_timing(SyncTiming { idle: Duration::from_secs(20), ..quick() }));
    let stop = Arc::new(AtomicBool::new(false));
    let (_wake, rx) = mpsc::channel();
    let (runner, run_stop) = (eng.clone(), stop.clone());
    std::thread::spawn(move || runner.run(run_stop, rx, Box::new(|| {})));
    assert!(wait_until(Duration::from_secs(2), || server_id_of(&core, id).is_some()), "the request was sent");
    assert_eq!(count_rows(&core), 2, "the server's video was pulled");
    assert!(eng.online(), "a failing model list is not offline");
    assert!(core.db.read(|db| db.state_get("models")).unwrap().is_none());
    stop.store(true, Ordering::SeqCst);
    eng.halt();
}

fn tries_of(core: &Core, id: i64) -> i64 {
    core.db.read(|db| Ok(db.conn().query_row("SELECT tries FROM outbox WHERE generation_id = ?1", [id], |r| r.get(0))?)).unwrap()
}

#[test]
fn a_request_that_keeps_failing_is_rejected_after_8_tries() {
    let fake = FakeRemote::new();
    let p = fake.push_project(project_view("S1", "Shared", 1_790_000_000_000));
    fake.push(gen_view("G1", &p.id, 1_790_000_000_000));
    let (_d, core) = synced_core(&fake);
    let (eng, events) = engine(&core);
    eng.pull_once().unwrap();
    let pid = local_project(&core, "Joint drops");
    let id = generate_text(&core, pid, "a cat", "16:9", 1000);
    core.db.write(|db| Ok(db.conn().execute("UPDATE outbox SET tries = 7 WHERE generation_id = ?1", [id])?)).unwrap();
    // the eighth try fails too (the row cannot take the answer)
    fake.answer_next_with_id("G1");
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 0, rejected: 0, left: 1 });
    assert_eq!(tries_of(&core, id), 8);
    take(&events);
    // a later request goes out in the same round as the stuck one is given up: the round the stuck one is due in
    // again (phase 3b spaces its tries out)
    let later = generate_text(&core, pid, "a dog", "16:9", 1001);
    assert_eq!(eng.drain_once(2000 + retry_wait_secs(8)).unwrap(), DrainReport { sent: 1, rejected: 1, left: 0 });
    let r = row(&core, id);
    assert_eq!((r.status, r.error_code.as_deref(), r.error_reason.as_deref()), (3, Some("rejected"), Some(STUCK)));
    assert_eq!(row(&core, later).status, 0);
    assert!(server_id_of(&core, later).is_some());
    assert!(ready(&core).is_empty());
    assert!(gens_events(&take(&events)).iter().any(|c| c.ids.contains(&id)));
}

#[test]
fn one_request_the_server_keeps_failing_does_not_block_the_rest() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let stuck = generate_text(&core, pid, "a broken one", "16:9", 1000);
    let fine = generate_text(&core, pid, "a cat", "16:9", 1001);
    fake.break_prompt("a broken one");
    let (eng, _events) = engine(&core);
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 1, rejected: 0, left: 1 });
    assert!(server_id_of(&core, fine).is_some());
    // the server answered the other request, so the failure was this request's: it counts, and its next try is
    // spaced out (phase 3b), so every later round below runs at the time it is due
    assert_eq!(tries_of(&core, stuck), 1);
    let mut due = 2000 + retry_wait_secs(1);
    // alone in later rounds, nothing shows the server is up: its failures end the round and are not counted
    assert!(is_offline(eng.drain_once(due)));
    assert_eq!(tries_of(&core, stuck), 1);
    for n in 0..7 {
        generate_text(&core, pid, &format!("more {n}"), "16:9", 1002 + n);
        assert_eq!(eng.drain_once(due).unwrap(), DrainReport { sent: 1, rejected: 0, left: 1 });
        due += retry_wait_secs(tries_of(&core, stuck));
    }
    assert_eq!(tries_of(&core, stuck), 8);
    generate_text(&core, pid, "last", "16:9", 1010);
    assert_eq!(eng.drain_once(due).unwrap(), DrainReport { sent: 1, rejected: 1, left: 0 });
    assert_eq!(row(&core, stuck).error_reason.as_deref(), Some(STUCK));
}

#[test]
fn a_request_the_server_keeps_failing_is_not_hammered() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let bad = generate_text(&core, pid, "a broken one", "16:9", 1000);
    let other = generate_text(&core, pid, "a cat", "16:9", 1001);
    fake.answer_500_to("a broken one");
    let (eng, _events) = engine(&core);
    // a 500 to one request is that request's own failure: it counts and the round goes on
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 1, rejected: 0, left: 1 });
    assert!(server_id_of(&core, other).is_some(), "the other request was sent in the first round");
    assert_eq!((fake.sends_of("a broken one"), tries_of(&core, bad)), (1, 1));
    // 20 rounds within the same second send it once
    for _ in 1..20 {
        assert_eq!(eng.drain_once(2000).unwrap(), DrainReport::default());
    }
    assert_eq!(fake.sends_of("a broken one"), 1);
    // alone, a 500 is still its own failure (the server answers): sent only at each due time, counted every time
    let mut due = 2000 + retry_wait_secs(1);
    for tries in 2..=8 {
        assert_eq!(eng.drain_once(due - 1).unwrap(), DrainReport::default(), "not before it is due");
        assert_eq!(eng.drain_once(due).unwrap(), DrainReport { sent: 0, rejected: 0, left: 1 });
        assert_eq!((fake.sends_of("a broken one"), tries_of(&core, bad)), (tries as usize, tries));
        due += retry_wait_secs(tries);
    }
    // 8 times in all: at its next due time it is given up without a ninth send
    assert_eq!(eng.drain_once(due).unwrap(), DrainReport { sent: 0, rejected: 1, left: 0 });
    assert_eq!(fake.sends_of("a broken one"), 8);
    let r = row(&core, bad);
    assert_eq!((r.status, r.error_code.as_deref(), r.error_reason.as_deref()), (3, Some("rejected"), Some(STUCK)));
    assert!(ready(&core).is_empty());
}

#[test]
fn a_server_that_is_down_counts_no_tries() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let one = generate_text(&core, pid, "one", "16:9", 1000);
    let two = generate_text(&core, pid, "two", "16:9", 1001);
    let (eng, _events) = engine(&core);
    eng.drain_once(1999).unwrap();
    let three = generate_text(&core, pid, "three", "16:9", 1002);
    let four = generate_text(&core, pid, "four", "16:9", 1003);
    fake.set_offline(true);
    let calls = fake.calls();
    assert!(is_offline(eng.drain_once(2000)));
    assert!(fake.calls() - calls <= 2, "a server that is down is not asked for every request");
    assert_eq!((tries_of(&core, three), tries_of(&core, four)), (0, 0));
    assert_eq!(ready(&core), vec![three, four]);
    let _ = (one, two);
}

#[test]
fn a_model_without_a_route_stops_the_round_and_keeps_the_requests() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Joint drops");
    let one = generate_text(&core, pid, "one", "16:9", 1000);
    let two = generate_text(&core, pid, "two", "16:9", 1001);
    let (eng, _events) = engine(&core);
    fake.refuse_next("no_route", "This model is not available.");
    assert_eq!(eng.drain_once(2000).unwrap(), DrainReport { sent: 0, rejected: 0, left: 2 });
    assert_eq!((row(&core, one).status, row(&core, one).error_code), (0, None));
    assert_eq!(ready(&core), vec![one, two]);
    assert_eq!(eng.drain_once(2001).unwrap(), DrainReport { sent: 2, rejected: 0, left: 0 });
}

/// A running loop on `fake` with short waits; `models_every` as given. Returns the loop's controls.
fn run_loop(core: &Arc<Core>, models_every: Duration) -> (Arc<SyncEngine>, Arc<AtomicBool>, mpsc::Sender<()>) {
    let (eng, _events) = engine(core);
    let eng = Arc::new(eng.with_timing(SyncTiming { idle: Duration::from_secs(20), models_every, ..quick() }));
    let stop = Arc::new(AtomicBool::new(false));
    let (wake, rx) = mpsc::channel();
    let (runner, run_stop) = (eng.clone(), stop.clone());
    std::thread::spawn(move || runner.run(run_stop, rx, Box::new(|| {})));
    (eng, stop, wake)
}

/// Wakes the loop and waits until it has pulled once more.
fn one_more_round(fake: &Arc<FakeRemote>, wake: &mpsc::Sender<()>) {
    let before = fake.pulls();
    wake.send(()).unwrap();
    assert!(wait_until(Duration::from_secs(2), || fake.pulls() > before), "a round ran");
}

#[test]
fn the_model_list_is_fetched_on_connect_and_when_idle_not_on_every_event() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let (eng, stop, wake) = run_loop(&core, Duration::from_secs(600));
    assert!(wait_until(Duration::from_secs(2), || fake.models_calls() == 1), "fetched on connect");
    for _ in 0..50 {
        one_more_round(&fake, &wake);
    }
    assert_eq!(fake.models_calls(), 1, "50 rounds woken by events asked for the models once");

    // an Offline round, then a good one: fetched again
    fake.set_offline(true);
    wake.send(()).unwrap();
    assert!(wait_until(Duration::from_secs(2), || !eng.online()));
    fake.set_offline(false);
    assert!(wait_until(Duration::from_secs(2), || fake.models_calls() == 2), "fetched again after being offline");
    // the models come first in a round and the link is set when the round ends: wait for that end
    assert!(wait_until(Duration::from_secs(10), || eng.online()), "online after the good round");

    // a request the server cannot route yet: the next round asks again
    let pid = local_project(&core, "Joint drops");
    fake.refuse_next("no_route", "No provider serves this model now.");
    generate_text(&core, pid, "a cat", "16:9", 1000);
    wake.send(()).unwrap();
    assert!(wait_until(Duration::from_secs(2), || fake.models_calls() == 3), "fetched again after no_route");
    assert!(wait_until(Duration::from_secs(2), || ready(&core).is_empty()), "the request went out in that round");
    one_more_round(&fake, &wake);
    one_more_round(&fake, &wake);
    assert_eq!(fake.models_calls(), 3, "quiet again");
    stop.store(true, Ordering::SeqCst);
    eng.halt();
}

#[test]
fn the_model_list_is_fetched_again_when_models_every_has_passed() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let (eng, stop, wake) = run_loop(&core, Duration::from_millis(200));
    assert!(wait_until(Duration::from_secs(2), || fake.models_calls() == 1));
    one_more_round(&fake, &wake);
    assert_eq!(fake.models_calls(), 1, "not yet due");
    std::thread::sleep(Duration::from_millis(250));
    one_more_round(&fake, &wake);
    assert_eq!(fake.models_calls(), 2, "due after models_every");
    stop.store(true, Ordering::SeqCst);
    eng.halt();
}
