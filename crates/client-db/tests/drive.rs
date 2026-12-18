//! Whether a video is in the team's Drive archive: the server's `archived` flag is carried into the row the app reads
//! (never where it is in Drive).

mod common;
use common::{gen_view, project_view, request};
use takes_client_db::Db;
use takes_core::wire::{Changes, GenerationView};

fn page(cursor: i64, generations: Vec<GenerationView>) -> Changes {
    Changes { gone: Vec::new(), removed: Vec::new(), hidden: Vec::new(), cursor, more: false, projects: vec![project_view("P", "Ads", 1)], generations }
}

fn archived(db: &Db, id: i64) -> bool {
    db.rows(&[id]).unwrap()[0].archived
}

#[test]
fn a_video_from_another_laptop_carries_archived_both_ways() {
    let mut db = Db::open_in_memory().unwrap();
    let mut v = gen_view("G1", "other-laptop", "P", 3);
    (v.state, v.progress) = (2, 100);
    let applied = db.apply_changes(&page(3, vec![v.clone()])).unwrap();
    let id = applied.gens[0].1[0];
    assert!(!archived(&db, id), "a finished video is not in Drive until the server says so");

    // the server checked Drive's copy
    (v.archived, v.seq) = (true, 4);
    let applied = db.apply_changes(&page(4, vec![v.clone()])).unwrap();
    assert_eq!(applied.gens, vec![(applied.gens[0].0, vec![id])], "the row counts as changed, so the app redraws it");
    assert!(archived(&db, id));
    // the row the app gets says so, under that name
    let row = serde_json::to_value(&db.rows(&[id]).unwrap()[0]).unwrap();
    assert_eq!(row["archived"], true);

    // an older view changes nothing
    let mut old = v.clone();
    (old.archived, old.seq) = (false, 2);
    db.apply_changes(&page(4, vec![old])).unwrap();
    assert!(archived(&db, id));

    // the sweep found Drive's copy gone: not archived until the new copy is checked
    (v.archived, v.seq) = (false, 5);
    db.apply_changes(&page(5, vec![v.clone()])).unwrap();
    assert!(!archived(&db, id));
    (v.archived, v.seq) = (true, 6);
    db.apply_changes(&page(6, vec![v])).unwrap();
    assert!(archived(&db, id));
}

#[test]
fn my_own_request_learns_it_is_archived_and_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("takes.db");
    let mut db = Db::open(&path).unwrap();
    let pid = db.create_project("Ads", 1).unwrap();
    assert_eq!(db.bind_project(pid, "P").unwrap(), pid);
    let id = db.insert_request(&request(pid, 10, "K1", vec![])).unwrap();
    assert!(!archived(&db, id), "a request starts not archived");
    let mut v = gen_view("G7", "K1", "P", 5);
    (v.state, v.progress, v.archived) = (2, 100, true);
    assert_eq!(db.apply_generation(&v).unwrap(), (pid, id));
    assert!(archived(&db, id));
    // the database file keeps it
    drop(db);
    let db = Db::open(&path).unwrap();
    assert!(archived(&db, id));
    assert!(Db::open_read_only(&path).unwrap().rows(&[id]).unwrap()[0].archived);
}

#[test]
fn a_server_without_the_flag_means_not_archived() {
    // an older server sends no `archived`: the view reads as not archived
    let mut v = serde_json::to_value(gen_view("G2", "k", "P", 3)).unwrap();
    v.as_object_mut().unwrap().remove("archived");
    let view: GenerationView = serde_json::from_value(v).unwrap();
    assert!(!view.archived);
    let mut db = Db::open_in_memory().unwrap();
    let applied = db.apply_changes(&page(3, vec![view])).unwrap();
    assert!(!archived(&db, applied.gens[0].1[0]));
}
