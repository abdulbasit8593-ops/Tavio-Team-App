mod common;

use common::{gen_view, open_host, project_view, synced_core, wait_until, Events, FakeGate, FakeRemote};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc};
use std::time::{Duration, SystemTime};
use takes_app_core::{media_fetcher_with, Core, Event, HttpRemote, MemoryKeychain, SyncEngine, SyncTiming};
use takes_client_db::Filter;
use takes_core::tile::{decode_tiles, FLAG_POSTER};
use takes_core::types::{Hash128, MediaKind};

const SERVER: &str = "http://127.0.0.1:8787";
const EMAIL: &str = "a@x.co";
const PW: &str = "long enough pw";
const OFFLINE_PROJECTS: &str = "You are offline. Projects can be changed when the connection is back.";

fn engine(core: &Arc<Core>) -> (SyncEngine, Events) {
    let events: Events = Default::default();
    let sink = events.clone();
    (SyncEngine::new(core.clone(), Arc::new(move |e| sink.lock().unwrap().push(e))), events)
}

fn take(events: &Events) -> Vec<Event> {
    std::mem::take(&mut *events.lock().unwrap())
}

fn all() -> Filter {
    Filter { query: String::new(), since: None, hide_failed: false, downloaded_only: false }
}

/// The poster flag of every tile of the project.
fn poster_flags(core: &Core, pid: i64) -> Vec<bool> {
    decode_tiles(&core.tile_index(pid, &all()).unwrap()).unwrap().iter().map(|t| t.flags & FLAG_POSTER != 0).collect()
}

fn local_project_of(core: &Core, server_id: &str) -> i64 {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT id FROM projects WHERE server_id = ?1", [server_id], |r| r.get(0))?))
        .unwrap()
}

fn local_id_of(core: &Core, server_id: &str) -> i64 {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT id FROM generations WHERE server_id = ?1", [server_id], |r| r.get(0))?))
        .unwrap()
}

fn project_server_id(core: &Core, pid: i64) -> Option<String> {
    core.db.read(|db| Ok(db.conn().query_row("SELECT server_id FROM projects WHERE id = ?1", [pid], |r| r.get(0))?)).unwrap()
}

/// A finished video on the server whose poster, preview and proxy the fake serves; returns the poster's hex.
fn finished(fake: &FakeRemote, id: &str, project: &str, created_ms: i64) -> String {
    let poster = fake.add_media(format!("poster of {id}").as_bytes());
    let preview = fake.add_media(format!("preview of {id}").as_bytes());
    let proxy = fake.add_media(format!("proxy of {id}").as_bytes());
    let mut v = gen_view(id, project, created_ms);
    (v.state, v.progress) = (2, 100);
    (v.poster, v.preview, v.proxy) = (Some(poster.clone()), Some(preview), Some(proxy));
    fake.push(v);
    poster
}

#[test]
fn posters_arrive_open_project_first_and_light_up_the_tile() {
    let fake = FakeRemote::new();
    let (s1, s2) = (fake.push_project(project_view("S1", "One", 1)).id, fake.push_project(project_view("S2", "Two", 1)).id);
    // the second project's videos are older: without the open project first they would come last
    let p2_posters: HashSet<String> = (0..3).map(|i| finished(&fake, &format!("B{i}"), &s2, 1_790_000_000_000 + i * 1000)).collect();
    let p1_posters: HashSet<String> = (0..3).map(|i| finished(&fake, &format!("A{i}"), &s1, 1_795_000_000_000 + i * 1000)).collect();
    let (_d, core) = synced_core(&fake);
    let (eng, events) = engine(&core);
    eng.pull_once().unwrap();
    let (p1, p2) = (local_project_of(&core, &s1), local_project_of(&core, &s2));
    core.project_open(p2, 100).unwrap();
    assert_eq!(poster_flags(&core, p1), vec![false; 3], "no tile has a poster before the files are here");
    assert_eq!(poster_flags(&core, p2), vec![false; 3]);
    take(&events);

    // which posters a call claims, not the order parallel threads happen to log them: a call for three takes exactly
    // the open project's three, then the next call the others
    assert_eq!(eng.fetch_posters_once(3).unwrap(), 3);
    let calls = fake.media_calls();
    assert_eq!(calls.len(), 3, "one call per poster");
    let first: HashSet<String> = calls.iter().map(|(_, hex)| hex.clone()).collect();
    assert_eq!(first, p2_posters, "the open project's posters come first");
    assert_eq!(poster_flags(&core, p1), vec![false; 3]);
    assert_eq!(poster_flags(&core, p2), vec![true; 3]);
    assert_eq!(eng.fetch_posters_once(64).unwrap(), 3);
    let calls = fake.media_calls();
    assert_eq!(calls.len(), 6, "one call per poster");
    assert!(calls.iter().all(|(kind, _)| *kind == MediaKind::Poster));
    let rest: HashSet<String> = calls[3..].iter().map(|(_, hex)| hex.clone()).collect();
    assert_eq!(rest, p1_posters);
    assert_eq!(poster_flags(&core, p1), vec![true; 3]);
    assert_eq!(poster_flags(&core, p2), vec![true; 3]);
    for hex in p1_posters.iter().chain(&p2_posters) {
        assert!(core.store.exists(MediaKind::Poster, Hash128::from_hex(hex).unwrap()));
    }
    // one Gens event per project (per call), naming its three videos
    let got = take(&events);
    let mut gens: Vec<(i64, usize)> =
        got.iter().filter_map(|e| if let Event::Gens(c) = e { Some((c.project_id, c.ids.len())) } else { None }).collect();
    gens.sort();
    let mut want = vec![(p1, 3), (p2, 3)];
    want.sort();
    assert_eq!(gens, want);

    // nothing left: no call, no event
    assert_eq!(eng.fetch_posters_once(64).unwrap(), 0);
    assert_eq!(fake.media_calls().len(), 6);
    assert!(take(&events).is_empty());
}

/// Task 26 walk-through, step 11: 50,000 seeded videos share one poster, so its arrival lit 50,000 rows in one
/// event; the page then asked `tiles_for` with 50,000 ids (over SQLite's 32,766 variables) and the wall never showed
/// a poster. A poster that lights more rows of a project than a page may name says "read the list again" instead.
#[test]
fn a_poster_shared_by_many_videos_asks_the_page_to_read_the_list_again() {
    use takes_app_core::sync::RESYNC_OVER;
    let fake = FakeRemote::new();
    let s1 = fake.push_project(project_view("S1", "Many", 1)).id;
    let s2 = fake.push_project(project_view("S2", "Few", 1)).id;
    let shared = fake.add_media(b"one poster for many videos");
    let many = RESYNC_OVER + 1;
    for i in 0..many {
        let mut v = gen_view(&format!("M{i}"), &s1, 1_790_000_000_000 + i as i64 * 1000);
        (v.state, v.progress, v.poster) = (2, 100, Some(shared.clone()));
        fake.push(v);
    }
    for i in 0..2 {
        let mut v = gen_view(&format!("F{i}"), &s2, 1_790_000_000_000 + i * 1000);
        (v.state, v.progress, v.poster) = (2, 100, Some(shared.clone()));
        fake.push(v);
    }
    let (_d, core) = synced_core(&fake);
    let (eng, events) = engine(&core);
    while eng.pull_once().unwrap() {}
    let (p1, p2) = (local_project_of(&core, &s1), local_project_of(&core, &s2));
    take(&events);

    assert_eq!(eng.fetch_posters_once(64).unwrap(), many + 2, "every row waiting for the file gets it");
    assert_eq!(fake.media_calls().len(), 1, "one file, one call");
    assert!(poster_flags(&core, p1).iter().all(|f| *f) && poster_flags(&core, p2).iter().all(|f| *f));
    let mut gens: Vec<(i64, usize, bool)> =
        take(&events).iter().filter_map(|e| if let Event::Gens(c) = e { Some((c.project_id, c.ids.len(), c.resync)) } else { None }).collect();
    gens.sort();
    let mut want = vec![(p1, 0, true), (p2, 2, false)];
    want.sort();
    assert_eq!(gens, want, "the big project is read again, the small one patched by id");
}

#[test]
fn a_poster_already_here_is_adopted_and_a_broken_one_is_left_after_three_tries() {
    let fake = FakeRemote::new();
    let s = fake.push_project(project_view("S1", "One", 1)).id;
    let here = finished(&fake, "A0", &s, 1_790_000_000_000);
    let broken = finished(&fake, "A1", &s, 1_790_000_001_000);
    fake.break_media(&broken);
    let (_d, core) = synced_core(&fake);
    core.store.put_bytes(MediaKind::Poster, b"poster of A0").unwrap();
    let (eng, _events) = engine(&core);
    eng.pull_once().unwrap();
    let pid = local_project_of(&core, &s);

    assert_eq!(eng.fetch_posters_once(64).unwrap(), 1, "the file already here is adopted without a call");
    assert!(fake.media_calls().iter().all(|(_, hex)| *hex != here));
    let row = &core.rows(&[local_id_of(&core, "A0")]).unwrap()[0];
    assert_eq!(row.poster.as_deref(), Some(here.as_str()));
    // the broken one: refused, nothing written, tried again up to three times in this run
    let tries = |fake: &FakeRemote| fake.media_calls().iter().filter(|(_, hex)| *hex == broken).count();
    assert_eq!(tries(&fake), 1);
    assert!(!core.store.exists(MediaKind::Poster, Hash128::from_hex(&broken).unwrap()));
    assert_eq!(eng.fetch_posters_once(64).unwrap(), 0);
    assert_eq!(eng.fetch_posters_once(64).unwrap(), 0);
    assert_eq!(tries(&fake), 3);
    assert_eq!(eng.fetch_posters_once(64).unwrap(), 0);
    assert_eq!(tries(&fake), 3, "left until the next start");
    assert_eq!(poster_flags(&core, pid).iter().filter(|f| **f).count(), 1);
    // the next start tries again, and a fixed file lights the tile
    fake.add_media(b"poster of A1");
    let (eng, _events) = engine(&core);
    assert_eq!(eng.fetch_posters_once(64).unwrap(), 1);
    assert_eq!(tries(&fake), 4);
    assert_eq!(poster_flags(&core, pid), vec![true, true]);
}

#[test]
fn previews_proxies_and_references_come_on_first_use() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    core.store.set_fetcher(takes_app_core::media_fetcher(fake.clone(), core.store.clone()));
    let proxy = fake.add_media(&vec![5u8; 200_000]);
    let reference = fake.add_ref_bytes(b"a reference picture");
    let get = |path: &str| {
        let r = takes_media::respond(&core.store, &takes_media::MediaRequest { path, range: None, if_none_match: None }, u64::MAX);
        (r.status, takes_media::read_body(&r.body).unwrap())
    };
    let (status, body) = get(&format!("proxy/{proxy}.mp4"));
    assert_eq!((status, body.len()), (200, 200_000));
    let (status, body) = get(&format!("ref/{reference}.png"));
    assert_eq!((status, body.as_slice()), (200, b"a reference picture".as_slice()));
    // no temporary file is left beside them
    let proxy_dir = core.store.path(MediaKind::Proxy, Hash128::from_hex(&proxy).unwrap()).parent().unwrap().to_path_buf();
    assert_eq!(std::fs::read_dir(&proxy_dir).unwrap().count(), 1);
    let ref_dir = core.store.ref_path(Hash128::from_hex(&reference).unwrap(), "png").parent().unwrap().to_path_buf();
    assert_eq!(std::fs::read_dir(&ref_dir).unwrap().count(), 1);
    // a file whose bytes do not match is not kept; an unknown one is 404
    let broken = fake.add_media(b"the real preview");
    fake.break_media(&broken);
    assert_eq!(get(&format!("preview/{broken}.mp4")).0, 404);
    assert!(!core.store.exists(MediaKind::Preview, Hash128::from_hex(&broken).unwrap()));
    let preview_dir = core.store.path(MediaKind::Preview, Hash128::from_hex(&broken).unwrap()).parent().unwrap().to_path_buf();
    assert!(!preview_dir.exists() || std::fs::read_dir(&preview_dir).unwrap().count() == 0, "no partial file");
    assert_eq!(get(&format!("proxy/{}.mp4", Hash128::of(b"nobody has it").to_hex())).0, 404);
    // offline: 404, and the file comes once the server is back
    let later = fake.add_media(b"a later proxy");
    fake.set_offline(true);
    assert_eq!(get(&format!("proxy/{later}.mp4")).0, 404);
    fake.set_offline(false);
    assert_eq!(get(&format!("proxy/{later}.mp4")).0, 200);
}

#[test]
fn the_host_fetches_with_the_signed_in_accounts_server_only() {
    let dir = tempfile::tempdir().unwrap();
    let gate = FakeGate::new();
    gate.add_user(EMAIL, PW);
    gate.add_user("b@x.co", PW);
    let (fa, fb) = (FakeRemote::new(), FakeRemote::new());
    gate.serve(EMAIL, &fa);
    gate.serve("b@x.co", &fb);
    let keychain = Arc::new(MemoryKeychain::default());
    let (host, _events) = open_host(&["app.exe"], dir.path(), &keychain, &gate);
    let (only_a, only_b) = (fa.add_media(b"a's proxy"), fb.add_media(b"b's proxy"));
    let get = |core: &Core, path: &str| {
        takes_media::respond(&core.store, &takes_media::MediaRequest { path, range: None, if_none_match: None }, u64::MAX).status
    };
    host.sign_in(SERVER, EMAIL, PW).unwrap();
    let a = host.core().unwrap();
    assert_eq!(get(&a, &format!("proxy/{only_a}.mp4")), 200);
    assert_eq!(get(&a, &format!("proxy/{only_b}.mp4")), 404, "a's store never asks b's server");
    assert!(fb.media_calls().is_empty());
    let a_calls = fa.media_calls().len();
    assert_eq!(a_calls, 2);
    host.sign_in(SERVER, "b@x.co", PW).unwrap();
    let b = host.core().unwrap();
    assert_eq!(get(&b, &format!("proxy/{only_b}.mp4")), 200);
    assert_eq!(get(&b, &format!("proxy/{only_a}.mp4")), 404, "b's store asks b's server only");
    assert_eq!(fb.media_calls().len(), 2);
    assert_eq!(fa.media_calls().len(), a_calls, "a's server hears nothing from b's store");
    // local mode installs no fetcher
    let local_dir = tempfile::tempdir().unwrap();
    let (local, _) = open_host(&["app.exe", "--local"], local_dir.path(), &keychain, &gate);
    assert_eq!(get(&local.core().unwrap(), &format!("proxy/{only_a}.mp4")), 404);
}

#[test]
fn download_fetches_the_original_and_a_local_row_still_copies_its_proxy() {
    let fake = FakeRemote::new();
    let s = fake.push_project(project_view("S1", "Shared/one", 1)).id;
    finished(&fake, "G1", &s, 1_794_000_000_000);
    finished(&fake, "G2", &s, 1_794_000_060_000);
    let original = vec![9u8; 2_000_000];
    fake.set_original("G1", &original);
    let (_d, core) = synced_core(&fake);
    let (eng, _events) = engine(&core);
    eng.pull_once().unwrap();
    let id = local_id_of(&core, "G1");

    let path = std::path::PathBuf::from(core.download(id, 300).unwrap());
    // named with the server's short id (`G1` in this fake), the id its Drive archive files carry (decision 6, 2026-11-14)
    assert_eq!(path, core.downloads.join("Tavio Generator").join("Shared_one").join("2026-11-07_0220_G1.mp4"));
    assert_eq!(std::fs::read(&path).unwrap(), original, "the original, not a proxy");
    let row = &core.rows(&[id]).unwrap()[0];
    assert_eq!((row.downloaded, row.download_path.as_deref()), (true, path.to_str()));
    let folder = path.parent().unwrap().to_path_buf();
    let names = || -> Vec<String> {
        std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    };
    assert_eq!(names().len(), 1, "{:?}", names());

    // offline: the server's sentence, and no partial file
    fake.set_offline(true);
    let g2 = local_id_of(&core, "G2");
    assert_eq!(core.download(g2, 300).unwrap_err(), "Could not reach the server. Try again.");
    assert_eq!(names().len(), 1, "{:?}", names());
    assert!(!core.rows(&[g2]).unwrap()[0].downloaded);
    // the server refuses (no original yet): its sentence, nothing left behind
    fake.set_offline(false);
    assert_eq!(core.download(g2, 300).unwrap_err(), "This video is not finished yet.");
    assert_eq!(names().len(), 1, "{:?}", names());

    // a row made on this computer only copies its proxy as before
    let local = common::local_project(&core, "Mine");
    let proxy = core.store.put_bytes(MediaKind::Proxy, b"local proxy bytes").unwrap();
    let mut row = common::done_row(local, 480, 854, 2);
    row.proxy = Some(proxy);
    core.db.write(|db| db.insert_generations(&[row])).unwrap();
    let mine = core.db.read(|db| Ok(db.conn().query_row("SELECT MAX(id) FROM generations", [], |r| r.get::<_, i64>(0))?)).unwrap();
    let path = core.download(mine, 0).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"local proxy bytes");
}

#[test]
fn projects_go_through_the_server() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let card = core.project_create("  Joint drops ", 50).unwrap();
    let on_server = fake.project_named("Joint drops").expect("created on the server");
    assert_eq!(project_server_id(&core, card.id).as_deref(), Some(on_server.id.as_str()));
    assert_eq!((card.name.as_str(), card.opened_at, card.count), ("Joint drops", 50, 0));
    // the server's milliseconds become the local seconds
    let created: i64 =
        core.db.read(|db| Ok(db.conn().query_row("SELECT created_at FROM projects WHERE id = ?1", [card.id], |r| r.get(0))?)).unwrap();
    assert_eq!(created, on_server.created_at / 1000);
    // an empty name is refused here, without a call
    let calls = fake.calls();
    assert_eq!(core.project_create("  ", 51).unwrap_err(), "Give the project a name.");
    assert_eq!(fake.calls(), calls);

    // offline: the sentence and no local row
    fake.set_offline(true);
    assert_eq!(core.project_create("Other", 52).unwrap_err(), OFFLINE_PROJECTS);
    assert_eq!(core.list_projects(false).unwrap().len(), 1);
    assert_eq!(core.project_rename(card.id, "Renamed").unwrap_err(), OFFLINE_PROJECTS);
    assert_eq!(core.project_set_archived(card.id, true).unwrap_err(), OFFLINE_PROJECTS);
    assert_eq!(core.list_projects(false).unwrap()[0].name, "Joint drops");
    fake.set_offline(false);

    // a name the server already has
    fake.push_project(project_view("S9", "Taken", 1_790_000_000_000));
    assert_eq!(core.project_create("taken", 53).unwrap_err(), "You already have a project with that name.");
    assert_eq!(core.list_projects(false).unwrap().len(), 1);
    assert_eq!(core.project_rename(card.id, "TAKEN").unwrap_err(), "You already have a project with that name.");

    // rename and archive reach the server, then the local copy
    core.project_rename(card.id, "Renamed").unwrap();
    assert_eq!(fake.project_named("Renamed").map(|p| p.id), Some(on_server.id.clone()));
    assert_eq!(core.list_projects(false).unwrap()[0].name, "Renamed");
    core.project_set_archived(card.id, true).unwrap();
    assert!(fake.project_named("Renamed").unwrap().archived);
    assert_eq!(core.list_projects(true).unwrap()[0].id, card.id);
    assert!(core.list_projects(false).unwrap().is_empty());
    assert_eq!(fake.patches(), 2);

    // a project made on this computer only (before sign-in) is changed here, as before
    let local = common::local_project(&core, "Before");
    let patches = fake.patches();
    core.project_rename(local, "Before sign-in").unwrap();
    assert_eq!(fake.patches(), patches);
    assert_eq!(core.db.read(|db| db.project_card(local)).unwrap().unwrap().name, "Before sign-in");
}

#[test]
fn models_come_from_the_server_and_still_work_offline() {
    // sign-in stores them before it returns
    let dir = tempfile::tempdir().unwrap();
    let gate = FakeGate::new();
    gate.add_user(EMAIL, PW);
    let fake = FakeRemote::new();
    gate.serve(EMAIL, &fake);
    let keychain = Arc::new(MemoryKeychain::default());
    let (host, _events) = open_host(&["app.exe"], dir.path(), &keychain, &gate);
    host.sign_in(SERVER, EMAIL, PW).unwrap();
    let models = host.core().unwrap().models();
    assert_eq!(models[0].manifest.id, "seedance-2.5");
    assert!(models[0].caps.is_empty(), "no provider feature: More is hidden");
    // offline: the same answer from this computer
    fake.set_offline(true);
    let again = host.core().unwrap().models();
    assert_eq!((again.len(), again[0].manifest.id.as_str(), again[0].caps.len()), (models.len(), "seedance-2.5", 0));

    // one loop round writes them too, and a later change reaches the composer
    let fake = FakeRemote::new();
    fake.set_caps(&["web_search"]);
    let (_d, core) = synced_core(&fake);
    assert!(core.models().is_empty(), "nothing before the first round");
    let (eng, _events) = engine(&core);
    let eng = Arc::new(eng.with_timing(SyncTiming {
        idle: Duration::from_secs(20),
        retry_first: Duration::from_millis(10),
        retry_max: Duration::from_millis(50),
        models_every: Duration::from_secs(600),
    }));
    let stop = Arc::new(AtomicBool::new(false));
    let (_wake, rx) = mpsc::channel();
    let (runner, run_stop) = (eng.clone(), stop.clone());
    std::thread::spawn(move || runner.run(run_stop, rx, Box::new(|| {})));
    assert!(wait_until(Duration::from_secs(2), || !core.models().is_empty()));
    assert_eq!(core.models()[0].caps, vec!["web_search".to_string()]);
    fake.set_offline(true);
    assert_eq!(core.models()[0].manifest.id, "seedance-2.5");
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    eng.halt();
}

/// Sets the file's modification time to `ago` before now (older than the hour in which a cache file counts as in use).
fn age(path: &std::path::Path, ago: Duration) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - ago).unwrap();
}

#[test]
fn the_cache_is_trimmed_on_every_nth_fetch() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    // two old proxies here already: together over the budget
    let old: Vec<Hash128> = (0..2u8)
        .map(|i| {
            let h = core.store.put_bytes(MediaKind::Proxy, &vec![i; 1000]).unwrap();
            age(&core.store.path(MediaKind::Proxy, h), Duration::from_secs(3 * 3600 - u64::from(i) * 3600));
            h
        })
        .collect();
    core.store.set_fetcher(media_fetcher_with(fake.clone(), core.store.clone(), 1000, 3));
    let get = |hex: &str| {
        takes_media::respond(&core.store, &takes_media::MediaRequest { path: &format!("preview/{hex}.mp4"), range: None, if_none_match: None }, u64::MAX)
            .status
    };
    let fetched: Vec<String> = (0..3u8).map(|i| fake.add_media(&vec![100 + i; 500])).collect();
    assert_eq!(get(&fetched[0]), 200);
    assert_eq!(get(&fetched[1]), 200);
    assert!(old.iter().all(|h| core.store.exists(MediaKind::Proxy, *h)), "no trim before the third fetch");
    // a hit is no fetch and does not count
    assert_eq!(get(&fetched[1]), 200);
    assert!(old.iter().all(|h| core.store.exists(MediaKind::Proxy, *h)));
    assert_eq!(get(&fetched[2]), 200);
    assert!(old.iter().all(|h| !core.store.exists(MediaKind::Proxy, *h)), "the third fetch trims the old ones");
    for hex in &fetched {
        assert!(core.store.exists(MediaKind::Preview, Hash128::from_hex(hex).unwrap()), "files in use stay");
    }
}

/// A server that answers every request with `body`; the requests it saw are counted.
fn serving(body: Vec<u8>) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let origin = format!("http://127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
    let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = seen.clone();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = req.respond(tiny_http::Response::from_data(body.clone()));
        }
    });
    (origin, seen)
}

#[test]
fn an_oversized_poster_counts_as_a_failure_not_as_offline() {
    let (origin, seen) = serving(vec![7u8; takes_app_core::remote::MEDIA_MAX as usize + 1]);
    let (_d, mut core) = common::core();
    core.db.write(|db| db.bind_account("http://127.0.0.1:8787|u1", 1)).unwrap();
    core.remote = Some(Arc::new(HttpRemote::new(&origin, &common::random_hex(24))));
    let core = Arc::new(core);
    let poster = Hash128::of(b"the poster that was promised").to_hex();
    let mut v = gen_view("G1", "S1", 1_790_000_000);
    (v.state, v.progress, v.poster) = (2, 100, Some(poster));
    let page = takes_core::wire::Changes { gone: Vec::new(), removed: Vec::new(), hidden: Vec::new(), cursor: 1, more: false, projects: vec![project_view("S1", "One", 1)], generations: vec![v] };
    core.db.write(|db| db.apply_changes(&page)).unwrap();
    let (eng, _events) = engine(&core);
    for n in 1..=3 {
        assert_eq!(eng.fetch_posters_once(64).unwrap(), 0, "a refusal, not offline (try {n})");
        assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), n);
    }
    assert_eq!(eng.fetch_posters_once(64).unwrap(), 0);
    assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 3, "left after three tries");
}
