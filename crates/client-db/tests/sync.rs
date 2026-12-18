mod common;
use common::{b64, gen_view, project_view, ref_file, ref_view, request};
use std::time::Instant;
use takes_client_db::{Applied, Db, Filter, Sent};
use takes_core::tile::{decode_tiles, TileRecord, FLAG_DOWNLOADED, FLAG_POSTER, FLAG_PREVIEW, FLAG_PROXY, REASON_CANCELLED, REASON_OTHER};
use takes_core::types::{Hash128, RefKind, Status};
use takes_core::wire::Changes;

const ACCOUNT: &str = "https://t.example|u1";

fn page(cursor: i64, projects: Vec<takes_core::wire::ProjectView>, generations: Vec<takes_core::wire::GenerationView>) -> Changes {
    Changes { gone: Vec::new(), removed: Vec::new(), hidden: Vec::new(), cursor, more: false, projects, generations }
}

fn tiles(db: &Db, pid: i64) -> Vec<TileRecord> {
    decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap()
}

fn server_id(db: &Db, id: i64) -> Option<String> {
    db.conn().query_row("SELECT server_id FROM generations WHERE id = ?1", [id], |r| r.get(0)).unwrap()
}

fn sent_at(db: &Db, id: i64) -> Option<i64> {
    db.conn().query_row("SELECT sent_at FROM outbox WHERE generation_id = ?1", [id], |r| r.get(0)).unwrap()
}

fn search(db: &Db, pid: i64, q: &str) -> Vec<u32> {
    let f = Filter { query: q.into(), ..Default::default() };
    decode_tiles(&db.tile_index(pid, &f).unwrap()).unwrap().iter().map(|t| t.id).collect()
}

#[test]
fn a_bound_database_refuses_another_account() {
    let mut db = Db::open_in_memory().unwrap();
    assert_eq!(db.state_get("account").unwrap(), None);
    db.bind_account(ACCOUNT, 100).unwrap();
    db.bind_account(ACCOUNT, 200).unwrap();
    assert_eq!(db.state_get("first_sign_in_at").unwrap().as_deref(), Some("100"));
    assert_eq!(db.state_get("account").unwrap().as_deref(), Some(ACCOUNT));
    assert_eq!(db.bind_account("https://t.example|u2", 300).unwrap_err().to_string(), "This database belongs to another account.");
    assert_eq!(db.state_get("account").unwrap().as_deref(), Some(ACCOUNT));
    // the plain key-value store and the cursor
    assert_eq!(db.cursor().unwrap(), 0);
    db.state_set("models", "[]").unwrap();
    db.state_set("models", "[{}]").unwrap();
    assert_eq!(db.state_get("models").unwrap().as_deref(), Some("[{}]"));
}

#[test]
fn a_change_updates_my_own_queued_row_in_place() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    assert_eq!(db.bind_project(pid, "P1").unwrap(), pid);
    let id = db.insert_request(&request(pid, 10, "K", vec![])).unwrap();

    let mut v = gen_view("G1", "K", "P1", 5);
    (v.state, v.progress) = (1, 30);
    assert_eq!(db.apply_generation(&v).unwrap(), (pid, id));
    let r = &db.rows(&[id]).unwrap()[0];
    assert_eq!((r.status, r.progress), (1, 30));
    assert_eq!(server_id(&db, id).as_deref(), Some("G1"));
    assert!(db.outbox_pending().unwrap().is_empty());
    assert!(sent_at(&db, id).is_some());
    assert_eq!(db.conn().query_row("SELECT COUNT(*) FROM generations", [], |r| r.get::<_, i64>(0)).unwrap(), 1);

    // an older view changes nothing, and a page holding only it names no video
    let mut old = gen_view("G1", "K", "P1", 4);
    (old.state, old.progress) = (2, 100);
    assert_eq!(db.apply_generation(&old).unwrap(), (pid, id));
    let applied = db.apply_changes(&page(4, vec![], vec![old])).unwrap();
    assert!(applied.gens.is_empty());
    assert!(!applied.projects_changed);
    let r = &db.rows(&[id]).unwrap()[0];
    assert_eq!((r.status, r.progress), (1, 30));

    // the same seq again is kept (newer or equal wins)
    let mut same = gen_view("G1", "K", "P1", 5);
    (same.state, same.progress) = (1, 40);
    db.apply_generation(&same).unwrap();
    assert_eq!(db.rows(&[id]).unwrap()[0].progress, 40);
}

#[test]
fn a_finished_video_from_another_laptop_arrives_whole() {
    let mut db = Db::open_in_memory().unwrap();
    let (poster, preview, proxy, thumb) = (Hash128([1; 16]), Hash128([2; 16]), Hash128([3; 16]), Hash128([5; 16]));
    let mut v = gen_view("G9", "other-laptop", "P", 3);
    (v.state, v.progress, v.has_audio, v.resolution) = (2, 100, true, 1);
    v.prompt = "a golden retriever runs".into();
    v.params.insert("duration".into(), serde_json::json!(5));
    v.poster = Some(poster.to_hex());
    v.preview = Some(preview.to_hex());
    v.proxy = Some(proxy.to_hex());
    v.thumbhash = Some(b64(&[7, 8, 9]));
    v.refs = vec![ref_view(4, "image", 0, "cat.png", Some(b64(&thumb.0)))];

    let applied: Applied = db.apply_changes(&page(9, vec![project_view("P", "Ads", 1)], vec![v.clone()])).unwrap();
    assert!(applied.projects_changed);
    assert_eq!(applied.gens.len(), 1);
    let (p, ids) = &applied.gens[0];
    let (p, id) = (*p, ids[0]);
    assert_eq!(ids.len(), 1);
    let card = db.project_card(p).unwrap().unwrap();
    assert_eq!((card.name.as_str(), card.opened_at, card.archived), ("Ads", 50, false));

    let r = &db.rows(&[id]).unwrap()[0];
    assert_eq!((r.status, r.progress, r.resolution, r.has_audio, r.downloaded), (2, 100, 1, true, false));
    assert_eq!(r.preview, Some(preview.to_hex()));
    assert_eq!(r.proxy, Some(proxy.to_hex()));
    assert_eq!(r.poster, None);
    assert_eq!(r.params_json, r#"{"duration":5}"#);
    assert_eq!(r.prompt, "a golden retriever runs");
    assert_eq!(r.refs.len(), 1);
    assert_eq!((r.refs[0].role.as_str(), r.refs[0].file.name.as_str(), r.refs[0].file.kind.as_str()), ("image", "cat.png", "image"));
    assert_eq!(r.refs[0].file.thumb, Some(thumb.to_hex()));
    let uploaded: i64 = db.conn().query_row("SELECT uploaded FROM ref_files", [], |r| r.get(0)).unwrap();
    assert_eq!(uploaded, 1);

    let t = &tiles(&db, p)[0];
    assert_eq!(t.flags & (FLAG_PREVIEW | FLAG_PROXY), FLAG_PREVIEW | FLAG_PROXY);
    assert_eq!(t.flags & FLAG_POSTER, 0);
    assert_eq!(t.thumbhash, vec![7, 8, 9]);
    assert_eq!(db.cursor().unwrap(), 9);
    assert_eq!(search(&db, p, "retriever"), vec![id as u32]);
    assert_eq!(db.posters_wanted(None, 10).unwrap(), vec![(p, id, poster)]);

    assert_eq!(db.poster_arrived(poster).unwrap(), vec![(p, id)]);
    let t = &tiles(&db, p)[0];
    assert_eq!(t.flags & FLAG_POSTER, FLAG_POSTER);
    assert_eq!(t.poster, poster);
    assert_eq!(db.rows(&[id]).unwrap()[0].poster, Some(poster.to_hex()));
    assert!(db.posters_wanted(None, 10).unwrap().is_empty());
    assert!(db.poster_arrived(poster).unwrap().is_empty());

    // a later change keeps what only this laptop knows (downloaded, its path, the poster file) and follows the prompt
    db.set_downloaded(id, "C:\\Downloads\\g9.mp4").unwrap();
    let mut later = v.clone();
    later.seq = 4;
    later.prompt = "a black cat sleeps".into();
    db.apply_changes(&page(10, vec![], vec![later])).unwrap();
    let r = &db.rows(&[id]).unwrap()[0];
    assert!(r.downloaded);
    assert_eq!(r.download_path.as_deref(), Some("C:\\Downloads\\g9.mp4"));
    assert_eq!(r.poster, Some(poster.to_hex()));
    assert!(db.posters_wanted(None, 10).unwrap().is_empty(), "a poster already here is not wanted again");
    assert_eq!(r.refs.len(), 1);
    assert_eq!(tiles(&db, p)[0].flags & FLAG_DOWNLOADED, FLAG_DOWNLOADED);
    assert!(search(&db, p, "retriever").is_empty());
    assert_eq!(search(&db, p, "cat"), vec![id as u32]);

    // references that differ replace the old ones
    let mut swapped = v.clone();
    swapped.seq = 5;
    swapped.refs = vec![ref_view(6, "start", 0, "first.png", None), ref_view(4, "image", 0, "cat.png", None)];
    db.apply_generation(&swapped).unwrap();
    let r = &db.rows(&[id]).unwrap()[0];
    assert_eq!(r.refs.iter().map(|u| (u.role.as_str(), u.file.name.as_str())).collect::<Vec<_>>(), [("start", "first.png"), ("image", "cat.png")]);
    assert_eq!(r.refs[1].file.thumb, Some(thumb.to_hex()), "a view without a thumbnail keeps the known one");
}

#[test]
fn an_unknown_state_or_project_never_fails_the_page() {
    let mut db = Db::open_in_memory().unwrap();
    let mut v = gen_view("G1", "k1", "NEVER-SEEN", 1);
    v.state = 8;
    v.progress = 250;
    v.poster = Some("not hex".into());
    v.preview = Some("abcd".into());
    v.thumbhash = Some("%%% not base64".into());
    v.refs = vec![ref_view(1, "image", 0, "a.png", Some("??".into()))];
    v.refs[0].hash = "zz".into(); // a reference with a broken hash is skipped
    let mut fine = gen_view("G2", "k2", "NEVER-SEEN", 2);
    fine.state = 2;
    let applied = db.apply_changes(&page(2, vec![], vec![v, fine])).unwrap();
    assert_eq!(db.cursor().unwrap(), 2);
    let projects = db.list_projects(false).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "Project");
    let pid = projects[0].id;
    assert_eq!(applied.gens, vec![(pid, vec![1, 2])]);
    assert!(!applied.projects_changed);
    let t = tiles(&db, pid);
    assert_eq!(t.len(), 2);
    let odd = t.iter().find(|t| t.id == 1).unwrap();
    assert_eq!((odd.status, odd.progress, odd.flags & (FLAG_POSTER | FLAG_PREVIEW)), (8, 100, 0));
    assert!(db.rows(&[1]).unwrap()[0].refs.is_empty());

    // the real project arrives later and names the placeholder
    db.apply_changes(&page(3, vec![project_view("NEVER-SEEN", "Real name", 3)], vec![])).unwrap();
    let projects = db.list_projects(false).unwrap();
    assert_eq!((projects.len(), projects[0].id, projects[0].name.as_str()), (1, pid, "Real name"));
    let mut archived = project_view("NEVER-SEEN", "Real name", 4);
    archived.archived = true;
    assert_eq!(db.upsert_project(&archived).unwrap(), pid);
    assert_eq!(db.list_projects(true).unwrap().len(), 1);
}

/// Before the bind: queued requests at 10 and 20, one at 15 the simulator started; bound at 50; a request at 60.
fn before_and_after_sign_in() -> (Db, i64, [i64; 4]) {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let img = db.upsert_ref_file(&ref_file(1, RefKind::Image, "png")).unwrap();
    let a = db.insert_request(&request(pid, 10, "a", vec![])).unwrap();
    let started = db.insert_request(&request(pid, 15, "s", vec![])).unwrap();
    db.start_generation(started, 1, 16).unwrap();
    let b = db.insert_request(&request(pid, 20, "b", vec![])).unwrap();
    assert!(db.outbox_ready(i64::MAX).unwrap().is_empty(), "nothing is ready before the bind");
    assert_eq!(db.presignin_count().unwrap(), 0);
    db.bind_account(ACCOUNT, 50).unwrap();
    let d = db.insert_request(&request(pid, 60, "d", vec![("image".into(), img)])).unwrap();
    (db, pid, [a, started, b, d])
}

fn ready(db: &Db) -> Vec<i64> {
    db.outbox_ready(i64::MAX).unwrap().iter().map(|j| j.generation_id).collect()
}

#[test]
fn only_queued_requests_made_after_sign_in_are_ready() {
    let (mut db, pid, [a, _started, b, d]) = before_and_after_sign_in();
    assert_eq!(ready(&db), [d]);
    assert_eq!(db.presignin_count().unwrap(), 2);
    let job = &db.outbox_ready(i64::MAX).unwrap()[0];
    assert_eq!((job.client_key.as_str(), job.created_at, job.project_id), ("d", 60, pid));
    assert_eq!((job.project_server_id.clone(), job.project_name.as_str()), (None, "A"));
    assert_eq!((job.model.as_str(), job.mode.as_str(), job.prompt.as_str(), job.params_json.as_str()), ("seedance-2.5", "video", "a prompt", "{}"));
    assert_eq!(job.refs.len(), 1);
    let rf = &job.refs[0];
    assert_eq!((rf.role.as_str(), rf.hash.clone(), rf.ext.as_str(), rf.name.as_str(), rf.uploaded), ("image", Hash128([1; 16]).to_hex(), "png", "f1.png", false));
    db.set_ref_uploaded(&rf.hash, true).unwrap();
    assert!(db.outbox_ready(i64::MAX).unwrap()[0].refs[0].uploaded);
    db.set_ref_uploaded(&Hash128([1; 16]).to_hex(), false).unwrap();
    assert!(!db.outbox_ready(i64::MAX).unwrap()[0].refs[0].uploaded);

    assert!(db.presignin_answer(true).unwrap().is_empty(), "sending changes no local row");
    assert_eq!(ready(&db), [a, b, d]);
    assert_eq!(db.presignin_count().unwrap(), 0);
    assert_eq!(db.state_get("presignin").unwrap().as_deref(), Some("send"));

    // a fresh copy kept here: both become cancelled locally
    let (mut db, pid, [a, _started, b, d]) = before_and_after_sign_in();
    assert_eq!(db.presignin_answer(false).unwrap(), vec![(pid, a), (pid, b)]);
    assert_eq!(db.state_get("presignin").unwrap().as_deref(), Some("keep"));
    let rows = db.rows(&[a, b]).unwrap();
    assert!(rows.iter().all(|r| r.status == Status::Cancelled as u8));
    for t in tiles(&db, pid).iter().filter(|t| t.id == a as u32 || t.id == b as u32) {
        assert_eq!(t.reason, REASON_CANCELLED);
    }
    assert_eq!(ready(&db), [d]);
    assert_eq!(db.presignin_count().unwrap(), 0);
}

#[test]
fn an_answer_before_any_sign_in_is_refused() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let a = db.insert_request(&request(pid, 10, "a", vec![])).unwrap();
    assert_eq!(db.presignin_answer(false).unwrap_err().to_string(), "Sign in first.");
    assert_eq!(db.rows(&[a]).unwrap()[0].status, 0);
    assert_eq!(db.state_get("presignin").unwrap(), None);
}

#[test]
fn sent_and_rejected_requests_leave_the_outbox() {
    let (mut db, pid, [_a, _s, _b, d]) = before_and_after_sign_in();
    db.bind_project(pid, "P1").unwrap();
    db.bump_tries(d, 0).unwrap();
    db.bump_tries(d, 0).unwrap();
    let tries: i64 = db.conn().query_row("SELECT tries FROM outbox WHERE generation_id = ?1", [d], |r| r.get(0)).unwrap();
    assert_eq!(tries, 2);
    assert_eq!(db.outbox_ready(i64::MAX).unwrap()[0].project_server_id.as_deref(), Some("P1"));

    let mut v = gen_view("G-d", "d", "P1", 7);
    v.refs = vec![ref_view(1, "image", 0, "f1.png", None)];
    db.mark_sent(d, &v, 70).unwrap();
    assert!(ready(&db).is_empty());
    assert_eq!(sent_at(&db, d), Some(70));
    assert_eq!(server_id(&db, d).as_deref(), Some("G-d"));
    let seq: i64 = db.conn().query_row("SELECT seq FROM generations WHERE id = ?1", [d], |r| r.get(0)).unwrap();
    assert_eq!(seq, 7);
    assert_eq!(db.rows(&[d]).unwrap()[0].refs.len(), 1);

    let e = db.insert_request(&request(pid, 80, "e", vec![])).unwrap();
    assert_eq!(ready(&db), [e]);
    db.reject_request(e, "Reference videos can be 30 seconds in total.", 81).unwrap();
    let r = &db.rows(&[e]).unwrap()[0];
    assert_eq!((r.status, r.error_code.as_deref()), (Status::Failed as u8, Some("rejected")));
    assert_eq!(r.error_reason.as_deref(), Some("Reference videos can be 30 seconds in total."));
    assert_eq!(sent_at(&db, e), Some(81));
    assert_eq!(tiles(&db, pid).iter().find(|t| t.id == e as u32).unwrap().reason, REASON_OTHER);
    assert!(ready(&db).is_empty());
}

#[test]
fn posters_are_wanted_open_project_first_then_newest() {
    let mut db = Db::open_in_memory().unwrap();
    let mut views = Vec::new();
    for (n, (project, created_at)) in [("P1", 100), ("P2", 200), ("P1", 300), ("P2", 50), ("P1", 150)].into_iter().enumerate() {
        let mut v = gen_view(&format!("G{n}"), &format!("k{n}"), project, n as i64 + 1);
        (v.state, v.created_at) = (2, created_at);
        v.poster = Some(Hash128([n as u8 + 1; 16]).to_hex());
        views.push(v);
    }
    let mut no_poster = gen_view("G9", "k9", "P2", 9);
    no_poster.created_at = 999;
    views.push(no_poster);
    db.apply_changes(&page(9, vec![project_view("P1", "One", 1), project_view("P2", "Two", 2)], views)).unwrap();
    let (p1, p2) = (1i64, 2i64);
    let got = |first: Option<i64>, limit: usize| -> Vec<(i64, i64)> {
        db.posters_wanted(first, limit).unwrap().iter().map(|&(p, id, h)| {
            assert_eq!(h, Hash128([id as u8; 16]));
            (p, id)
        }).collect()
    };
    // ids follow the page order: 1 (P1,100), 2 (P2,200), 3 (P1,300), 4 (P2,50), 5 (P1,150)
    assert_eq!(got(Some(p2), 10), [(p2, 2), (p2, 4), (p1, 3), (p1, 5), (p1, 1)]);
    assert_eq!(got(Some(p1), 10), [(p1, 3), (p1, 5), (p1, 1), (p2, 2), (p2, 4)]);
    assert_eq!(got(None, 10), [(p1, 3), (p2, 2), (p1, 5), (p1, 1), (p2, 4)]);
    assert_eq!(got(Some(p2), 3), [(p2, 2), (p2, 4), (p1, 3)]);
}

#[test]
fn binding_a_local_project_to_one_already_synced_merges_them() {
    let mut db = Db::open_in_memory().unwrap();
    let mut theirs = gen_view("G1", "k-server", "S1", 1);
    theirs.prompt = "made on the other laptop".into();
    db.apply_changes(&page(1, vec![project_view("S1", "Shared", 1)], vec![theirs])).unwrap();
    let synced = db.list_projects(false).unwrap()[0].id;
    let local = db.create_project("Mine", 5).unwrap();
    let mut req = request(local, 800, "k-local", vec![]);
    req.prompt = "made here offline".into();
    let mine = db.insert_request(&req).unwrap();
    db.touch_project(local, 900).unwrap();
    db.bind_account(ACCOUNT, 1).unwrap();

    assert_eq!(db.bind_project(local, "S1").unwrap(), synced);
    let projects = db.list_projects(false).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!((projects[0].id, projects[0].count, projects[0].opened_at), (synced, 2, 900));
    assert_eq!(db.rows(&[mine]).unwrap()[0].project_id, synced);
    assert_eq!(tiles(&db, synced).len(), 2);
    assert_eq!(search(&db, synced, "offline"), vec![mine as u32]);
    let job = &db.outbox_ready(i64::MAX).unwrap()[0];
    assert_eq!((job.project_id, job.project_server_id.as_deref(), job.project_name.as_str()), (synced, Some("S1"), "Shared"));

    // binding again, or binding a project nobody else has, keeps it
    assert_eq!(db.bind_project(synced, "S1").unwrap(), synced);
    let other = db.create_project("Other", 6).unwrap();
    assert_eq!(db.bind_project(other, "S2").unwrap(), other);
    assert_eq!(db.list_projects(false).unwrap().len(), 2);
}

#[test]
fn a_full_page_is_applied_quickly() {
    let mut db = Db::open_in_memory().unwrap();
    let views: Vec<_> = (0..2000)
        .map(|n| {
            let mut v = gen_view(&format!("G{n}"), &format!("k{n}"), if n % 2 == 0 { "P1" } else { "P2" }, n + 1);
            (v.state, v.created_at) = (2, 1000 + n);
            v.poster = Some(Hash128::of(&n.to_le_bytes()).to_hex());
            v.preview = Some(Hash128::of(&(n + 1).to_le_bytes()).to_hex());
            v.thumbhash = Some(b64(&[1, 2, 3, 4]));
            v.refs = vec![ref_view((n % 5) as u8, "image", 0, "r.png", None)];
            v
        })
        .collect();
    let t0 = Instant::now();
    let applied = db.apply_changes(&page(2000, vec![project_view("P1", "One", 1)], views.clone())).unwrap();
    let first = t0.elapsed();
    assert_eq!(applied.gens.iter().map(|(_, ids)| ids.len()).sum::<usize>(), 2000);
    let t1 = Instant::now();
    let again: Vec<_> = views.into_iter().map(|mut v| { v.seq += 2000; v.progress = 50; v }).collect();
    db.apply_changes(&page(4000, vec![], again)).unwrap();
    let second = t1.elapsed();
    eprintln!("2000 rows: insert {first:?}, update {second:?}");
    assert!(first.as_millis() < 3000 && second.as_millis() < 3000, "insert {first:?}, update {second:?}");
}

#[test]
fn a_server_id_held_by_another_row_leaves_the_request_unsent() {
    let (mut db, pid, [_a, _s, _b, d]) = before_and_after_sign_in();
    db.bind_project(pid, "P1").unwrap();
    // a row pulled earlier already holds G-x
    db.apply_changes(&page(3, vec![], vec![gen_view("G-x", "", "P1", 3)])).unwrap();
    let holder: i64 = db.conn().query_row("SELECT id FROM generations WHERE server_id = 'G-x'", [], |r| r.get(0)).unwrap();
    let mut v = gen_view("G-x", "d", "P1", 4);
    v.prompt = "must not land".into();
    assert!(db.mark_sent(d, &v, 70).is_err());
    assert_eq!(ready(&db), [d]);
    assert_eq!(sent_at(&db, d), None);
    assert_eq!(server_id(&db, d), None);
    assert_eq!(db.rows(&[holder]).unwrap()[0].prompt, "a prompt", "nothing of the failed call is kept");
}

#[test]
fn a_merge_into_a_placeholder_keeps_the_editors_name() {
    let mut db = Db::open_in_memory().unwrap();
    // a video arrived before its project: the project is a placeholder
    db.apply_changes(&page(1, vec![], vec![gen_view("G1", "", "S1", 1)])).unwrap();
    let placeholder = db.list_projects(false).unwrap()[0].id;
    assert_eq!(db.list_projects(false).unwrap()[0].name, "Project");
    let local = db.create_project("Joint drops", 5).unwrap();
    assert_eq!(db.bind_project(local, "S1").unwrap(), placeholder);
    let projects = db.list_projects(false).unwrap();
    assert_eq!((projects.len(), projects[0].name.as_str()), (1, "Joint drops"));

    // a real name on the survivor stays
    let mut db = Db::open_in_memory().unwrap();
    db.apply_changes(&page(1, vec![project_view("S1", "Shared", 1)], vec![])).unwrap();
    let local = db.create_project("Shared copy", 5).unwrap();
    db.bind_project(local, "S1").unwrap();
    assert_eq!(db.list_projects(false).unwrap()[0].name, "Shared");
}

/// A file database with one project and `rows` generations, each waiting for a poster of its own.
fn waiting_for_posters(dir: &std::path::Path, rows: i64) -> Db {
    let db = Db::open(&dir.join("big.db")).unwrap();
    db.conn()
        .execute_batch(&format!(
            "INSERT INTO projects(name, created_at, opened_at) VALUES ('Big', 1, 1);
             WITH RECURSIVE s(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM s WHERE i < {rows})
             INSERT INTO generations(project_id, created_at, state, mode, prompt, params, resolution, remote_poster)
             SELECT 1, i, 2, 'text', 'a cat ' || i, '{{}}', 0, randomblob(16) FROM s;"
        ))
        .unwrap();
    db
}

#[test]
fn a_poster_arriving_finds_its_rows_through_an_index() {
    let dir = tempfile::tempdir().unwrap();
    let db = waiting_for_posters(dir.path(), 100);
    let plan: Vec<String> = db
        .conn()
        .prepare("EXPLAIN QUERY PLAN UPDATE generations SET poster_hash = ?1, remote_poster = NULL WHERE remote_poster = ?1 RETURNING project_id, id")
        .unwrap()
        .query_map([Hash128([1; 16]).0.as_slice()], |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(plan.iter().any(|d| d.starts_with("SEARCH") && d.contains("INDEX generations_remote_poster")), "{plan:?}");
    assert!(!plan.iter().any(|d| d.starts_with("SCAN")), "{plan:?}");
}

#[test]
fn a_round_of_64_posters_is_quick_on_a_big_history() {
    // the seeded history shares one real poster file, so it cannot show this: 50,000 rows waiting on posters of their
    // own, and one fetch round writing 64 arrivals in one transaction while it holds the only writer
    let dir = tempfile::tempdir().unwrap();
    let db = waiting_for_posters(dir.path(), 50_000);
    let newest: Vec<Hash128> = db
        .conn()
        .prepare("SELECT remote_poster FROM generations ORDER BY created_at DESC LIMIT 64")
        .unwrap()
        .query_map([], |r| r.get::<_, Vec<u8>>(0))
        .unwrap()
        .map(|b| Hash128(<[u8; 16]>::try_from(b.unwrap().as_slice()).unwrap()))
        .collect();
    assert_eq!(newest.len(), 64);
    let started = Instant::now();
    let tx = db.conn().unchecked_transaction().unwrap();
    let mut lit = 0;
    for h in &newest {
        lit += db.poster_arrived(*h).unwrap().len();
    }
    tx.commit().unwrap();
    let took = started.elapsed();
    assert_eq!(lit, 64);
    eprintln!("64 poster arrivals over 50,000 waiting rows: {took:?}");
    assert!(took < std::time::Duration::from_millis(100), "{took:?}");
}

#[test]
fn a_reference_with_an_unknown_extension_is_skipped() {
    let mut db = Db::open_in_memory().unwrap();
    let mut v = gen_view("G1", "k1", "S1", 1);
    v.refs = vec![ref_view(1, "image", 0, "a.png", None), ref_view(2, "image", 1, "b.png", None), ref_view(3, "image", 2, "c.png", None)];
    v.refs[1].ext = "../../evil".into(); // the extension becomes part of a file name in the local store
    v.refs[2].ext = "exe".into();
    db.apply_changes(&page(1, vec![project_view("S1", "Shared", 1)], vec![v])).unwrap();
    let r = &db.rows(&[1]).unwrap()[0];
    assert_eq!(r.refs.iter().map(|u| u.file.name.as_str()).collect::<Vec<_>>(), ["a.png"]);
    let stored: Vec<String> =
        db.conn().prepare("SELECT ext FROM ref_files").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
    assert_eq!(stored, ["png"]);
}

#[test]
fn a_cancel_with_a_stale_server_id_changes_nothing() {
    let (mut db, pid, [_a, _s, _b, d]) = before_and_after_sign_in();
    db.bind_project(pid, "P1").unwrap();
    // the drain recorded the server's answer after the cancel read the row (it had no server id then)
    db.mark_sent(d, &gen_view("G-d", "d", "P1", 7), 70).unwrap();
    assert_eq!(db.cancel_queued(d, None, 80).unwrap(), None);
    assert_eq!(db.cancel_queued(d, Some("G-other"), 80).unwrap(), None);
    assert_eq!(db.rows(&[d]).unwrap()[0].status, Status::Queued as u8, "a cancel the server has not heard of does not land");
    // with the server id the row holds now, it lands
    assert_eq!(db.cancel_queued(d, Some("G-d"), 81).unwrap(), Some(pid));
    assert_eq!(db.rows(&[d]).unwrap()[0].status, Status::Cancelled as u8);

    // a request the server never had: cancelled without a server id, and it leaves the outbox
    let e = db.insert_request(&request(pid, 90, "e", vec![])).unwrap();
    assert_eq!(db.cancel_queued(e, Some("G-e"), 91).unwrap(), None, "it has no server id");
    assert_eq!(db.cancel_queued(e, None, 92).unwrap(), Some(pid));
    assert_eq!(sent_at(&db, e), Some(92));
    assert!(ready(&db).is_empty());
    // not queued any more: left alone
    assert_eq!(db.cancel_queued(e, None, 93).unwrap(), None);
    assert_eq!(sent_at(&db, e), Some(92));
}

#[test]
fn a_send_recorded_after_a_cancel_here_keeps_the_cancel_and_says_so() {
    let (mut db, pid, [_a, _s, _b, d]) = before_and_after_sign_in();
    db.bind_project(pid, "P1").unwrap();
    // cancelled here while its create was on the way; then the server's answer (queued) is recorded
    assert_eq!(db.cancel_queued(d, None, 65).unwrap(), Some(pid));
    let sent = db.mark_sent(d, &gen_view("G-d", "d", "P1", 7), 70).unwrap();
    assert_eq!(sent, Sent { project_id: pid, id: d, cancelled_here: true });
    let r = &db.rows(&[d]).unwrap()[0];
    assert_eq!((r.status, r.prompt.as_str()), (Status::Cancelled as u8, "a prompt"), "the cancel is kept");
    assert_eq!(server_id(&db, d).as_deref(), Some("G-d"), "the server id is kept, for the cancel there");
    assert_eq!(sent_at(&db, d), Some(65), "it left the outbox when it was cancelled");
    // the server's copy was cancelled too: its view lands
    let mut cancelled = gen_view("G-d", "d", "P1", 8);
    (cancelled.state, cancelled.error_code, cancelled.error_reason) = (4, Some("cancelled".into()), Some("cancelled".into()));
    assert_eq!(db.apply_generation(&cancelled).unwrap(), (pid, d));
    let r = &db.rows(&[d]).unwrap()[0];
    assert_eq!((r.status, r.error_code.as_deref()), (Status::Cancelled as u8, Some("cancelled")));

    // the server refused the cancel (it is making the video): the row follows the server's answer. Until that answer
    // is recorded, the server's queued row does not undo the editor's cancel (the owner's decision on the lost cancel)
    let e = db.insert_request(&request(pid, 80, "e", vec![])).unwrap();
    db.cancel_queued(e, None, 81).unwrap();
    let answer = gen_view("G-e", "e", "P1", 9);
    assert!(db.mark_sent(e, &answer, 82).unwrap().cancelled_here);
    db.apply_generation(&answer).unwrap();
    assert_eq!(db.rows(&[e]).unwrap()[0].status, Status::Cancelled as u8);
    assert_eq!(db.cancel_answered(e, None, Some(Status::Running as u8)).unwrap(), (pid, e));
    assert_eq!(db.rows(&[e]).unwrap()[0].status, Status::Running as u8, "the state the server named");
    db.apply_generation(&answer).unwrap();
    assert_eq!(db.rows(&[e]).unwrap()[0].status, Status::Queued as u8, "the server's rows win again");

    // a request nobody cancelled is recorded as before, and says so
    let f = db.insert_request(&request(pid, 90, "f", vec![])).unwrap();
    let mut running = gen_view("G-f", "f", "P1", 10);
    (running.state, running.progress) = (1, 5);
    assert_eq!(db.mark_sent(f, &running, 91).unwrap(), Sent { project_id: pid, id: f, cancelled_here: false });
    assert_eq!(db.rows(&[f]).unwrap()[0].status, 1);
    assert!(db.cancels_due(i64::MAX).unwrap().iter().all(|(id, _)| *id != f), "nothing of it is left to cancel on the server");
}

fn status(db: &Db, id: i64) -> u8 {
    db.rows(&[id]).unwrap()[0].status
}

#[test]
fn a_cancel_still_to_send_is_kept_spaced_and_never_undone_by_a_queued_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let mut db = Db::open(&path).unwrap();
    let pid = db.create_project("A", 1).unwrap();
    db.bind_account(ACCOUNT, 1).unwrap();
    db.bind_project(pid, "P1").unwrap();
    let d = db.insert_request(&request(pid, 10, "d", vec![])).unwrap();
    // two failed sends before: their tries do not space the cancel
    db.bump_tries(d, 0).unwrap();
    db.bump_tries(d, 0).unwrap();
    assert!(db.cancels_due(i64::MAX).unwrap().is_empty());
    // cancelled here while its create was on the way: the server's copy is still to be cancelled, at once
    db.cancel_queued(d, None, 60).unwrap();
    assert!(db.mark_sent(d, &gen_view("G-d", "d", "P1", 7), 61).unwrap().cancelled_here);
    assert_eq!(db.cancels_due(61).unwrap(), [(d, "G-d".to_string())]);

    // a try without an answer at 61: the next one waits 10 s, then 20 s, as the outbox's tries do
    db.bump_tries(d, 61).unwrap();
    assert!(db.cancels_due(70).unwrap().is_empty());
    assert_eq!(db.cancels_due(71).unwrap().len(), 1);
    db.bump_tries(d, 71).unwrap();
    assert!(db.cancels_due(90).unwrap().is_empty());
    assert_eq!(db.cancels_due(91).unwrap().len(), 1);

    // the server's queued row arrives in a pull: the editor's cancel is the newer intent
    let applied = db.apply_changes(&page(7, vec![], vec![gen_view("G-d", "d", "P1", 7)])).unwrap();
    assert_eq!(status(&db, d), Status::Cancelled as u8);
    assert_eq!(applied.gens, vec![(pid, vec![d])]);
    let seq: i64 = db.conn().query_row("SELECT seq FROM generations WHERE id = ?1", [d], |r| r.get(0)).unwrap();
    assert_eq!(seq, 7, "the rest of the server's row is kept");
    // the mark is in the file: the app may close before the server answers
    drop(db);
    let mut db = Db::open(&path).unwrap();
    assert_eq!(db.cancels_due(91).unwrap(), [(d, "G-d".to_string())]);
    assert_eq!(status(&db, d), Status::Cancelled as u8);

    // a row the server is making is shown as it is (it is not queued), and the mark stays until the cancel's answer
    let mut running = gen_view("G-d", "d", "P1", 8);
    (running.state, running.progress) = (1, 3);
    db.apply_generation(&running).unwrap();
    assert_eq!(status(&db, d), Status::Running as u8);
    assert_eq!(db.cancels_due(91).unwrap().len(), 1);
    // the server cancelled it after all (its answer carries the row): the row lands and the mark is gone
    let mut cancelled = gen_view("G-d", "d", "P1", 9);
    (cancelled.state, cancelled.error_code, cancelled.error_reason) = (4, Some("cancelled".into()), Some("cancelled".into()));
    assert_eq!(db.cancel_answered(d, Some(&cancelled), None).unwrap(), (pid, d));
    let r = &db.rows(&[d]).unwrap()[0];
    assert_eq!((r.status, r.error_code.as_deref()), (Status::Cancelled as u8, Some("cancelled")));
    assert!(db.cancels_due(i64::MAX).unwrap().is_empty());

    // "cancelled already" (a 409 naming that state): the mark goes, the row stays cancelled
    let e = db.insert_request(&request(pid, 20, "e", vec![])).unwrap();
    db.cancel_queued(e, None, 62).unwrap();
    db.mark_sent(e, &gen_view("G-e", "e", "P1", 10), 63).unwrap();
    assert_eq!(db.cancel_answered(e, None, Some(Status::Cancelled as u8)).unwrap(), (pid, e));
    assert_eq!(status(&db, e), Status::Cancelled as u8);
    assert!(db.cancels_due(i64::MAX).unwrap().is_empty());
    // unknown to the server (404): the mark goes, and the next queued row it sends wins as it always did
    let f = db.insert_request(&request(pid, 30, "f", vec![])).unwrap();
    db.cancel_queued(f, None, 64).unwrap();
    db.mark_sent(f, &gen_view("G-f", "f", "P1", 11), 65).unwrap();
    db.cancel_answered(f, None, None).unwrap();
    assert_eq!(status(&db, f), Status::Cancelled as u8);
    assert!(db.cancels_due(i64::MAX).unwrap().is_empty());
    db.apply_changes(&page(12, vec![], vec![gen_view("G-f", "f", "P1", 12)])).unwrap();
    assert_eq!(status(&db, f), Status::Queued as u8);
}
