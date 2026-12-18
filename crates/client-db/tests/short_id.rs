//! The server's short id (`g1a`) is kept with the row: a download is named with it, the same id the video's Drive
//! archive files carry (decision 6 of docs/plans/2026-11-14-manager-side.md).

mod common;
use common::{gen_view, project_view, request};
use takes_client_db::Db;
use takes_core::wire::Changes;

fn short_id(db: &Db, id: i64) -> Option<String> {
    db.conn().query_row("SELECT short_id FROM generations WHERE id = ?1", [id], |r| r.get(0)).unwrap()
}

fn local_id(db: &Db, server_id: &str) -> i64 {
    db.conn().query_row("SELECT id FROM generations WHERE server_id = ?1", [server_id], |r| r.get(0)).unwrap()
}

#[test]
fn a_pulled_video_keeps_the_servers_short_id() {
    let mut db = Db::open_in_memory().unwrap();
    db.bind_account("https://t.example|u1", 1).unwrap();
    let mut a = gen_view("G-a", "", "P1", 2);
    a.short_id = "g1a".into();
    let mut b = gen_view("G-b", "", "P1", 3);
    b.short_id = String::new();
    db.apply_changes(&Changes { gone: Vec::new(), removed: Vec::new(), hidden: Vec::new(), cursor: 3, more: false, projects: vec![project_view("P1", "Spring ads", 1)], generations: vec![a.clone(), b] })
        .unwrap();
    let (ia, ib) = (local_id(&db, "G-a"), local_id(&db, "G-b"));
    assert_eq!(short_id(&db, ia).as_deref(), Some("g1a"));
    assert_eq!(short_id(&db, ib), None, "an empty short id is none");
    // a newer view of the same video keeps it; an older one changes nothing
    a.seq = 4;
    a.state = 2;
    db.apply_generation(&a).unwrap();
    assert_eq!(short_id(&db, ia).as_deref(), Some("g1a"));
    let mut old = a.clone();
    (old.seq, old.short_id) = (1, "g9".into());
    db.apply_generation(&old).unwrap();
    assert_eq!(short_id(&db, ia).as_deref(), Some("g1a"));
}

#[test]
fn a_request_sent_from_here_gets_its_short_id_with_the_servers_answer() {
    let mut db = Db::open_in_memory().unwrap();
    db.bind_account("https://t.example|u1", 1).unwrap();
    let pid = db.create_project("Clinic story", 1).unwrap();
    db.bind_project(pid, "P1").unwrap();
    let id = db.insert_request(&request(pid, 10, "K", vec![])).unwrap();
    assert_eq!(short_id(&db, id), None, "nothing before the server answered");
    let mut v = gen_view("G1", "K", "P1", 5);
    v.short_id = "g2b".into();
    db.mark_sent(id, &v, 11).unwrap();
    assert_eq!(short_id(&db, id).as_deref(), Some("g2b"));
}

#[test]
fn an_older_database_gains_the_column_empty() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("v6.db");
    {
        let db = Db::open(&p).unwrap();
        db.conn().execute_batch("INSERT INTO projects(name, created_at, opened_at) VALUES ('Old', 1, 1);").unwrap();
        // back to level 6, as a database made before this column was
        db.conn().execute_batch("ALTER TABLE generations DROP COLUMN short_id; PRAGMA user_version = 6;").unwrap();
    }
    let db = Db::open(&p).unwrap();
    let v: i64 = db.conn().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, 7);
    let pid: i64 = db.conn().query_row("SELECT id FROM projects", [], |r| r.get(0)).unwrap();
    db.conn()
        .execute("INSERT INTO generations(project_id, created_at, state, mode, prompt, params, resolution) VALUES (?1, 5, 2, 'video', 'p', '{}', 0)", [pid])
        .unwrap();
    assert_eq!(short_id(&db, 1), None);
}
