mod common;
use common::{generation, project};
use takes_client_db::{match_expr, Db};

#[test]
fn opens_in_wal_and_migrates_once() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.db");
    {
        let db = Db::open(&p).unwrap();
        let mode: String = db.conn().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        let v: i64 = db.conn().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 7);
    }
    Db::open(&p).unwrap();
}

#[test]
fn search_follows_inserts() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    db.insert_generations(&[
        generation(pid, 100, "a red ball rolls"),
        generation(pid, 200, "golden retriever in the garden"),
    ])
    .unwrap();
    let hits = |q: &str| -> i64 {
        db.conn()
            .query_row(
                "SELECT count(*) FROM generations_fts WHERE generations_fts MATCH ?1",
                [match_expr(q).unwrap()],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(hits("retr"), 1);
    assert_eq!(hits("red ball"), 1);
    assert_eq!(hits("garden ball"), 0);
}

fn hits(db: &Db, q: &str) -> Vec<i64> {
    let mut stmt =
        db.conn().prepare("SELECT rowid FROM generations_fts WHERE generations_fts MATCH ?1 ORDER BY rowid").unwrap();
    stmt.query_map([match_expr(q).unwrap()], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// Rows the FTS index has written: a re-index adds a segment, so an untouched index keeps its count.
fn index_writes(db: &Db) -> i64 {
    db.conn().query_row("SELECT count(*) FROM generations_fts_data", [], |r| r.get(0)).unwrap()
}

#[test]
fn search_follows_prompt_updates_and_deletes_only() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    db.insert_generations(&[generation(pid, 100, "a red ball rolls"), generation(pid, 200, "a cat sleeps")]).unwrap();
    let (ball, cat) = (1i64, 2i64);
    assert_eq!(hits(&db, "ball"), vec![ball]);

    // A new prompt: the old word stops matching, the new one matches.
    db.conn().execute("UPDATE generations SET prompt = 'a blue kite flies' WHERE id = ?1", [ball]).unwrap();
    assert_eq!(hits(&db, "ball"), Vec::<i64>::new());
    assert_eq!(hits(&db, "kite"), vec![ball]);

    // Only progress changes: the search results and the index stay as they were.
    let before = index_writes(&db);
    db.conn().execute("UPDATE generations SET progress = 42 WHERE id = ?1", [cat]).unwrap();
    assert_eq!(hits(&db, "cat"), vec![cat]);
    assert_eq!(hits(&db, "kite"), vec![ball]);
    assert_eq!(index_writes(&db), before, "a progress update re-indexed the prompt");

    // A deleted row leaves the index.
    db.conn().execute("DELETE FROM generations WHERE id = ?1", [cat]).unwrap();
    assert_eq!(hits(&db, "cat"), Vec::<i64>::new());
    assert_eq!(hits(&db, "a"), vec![ball]);
}

#[test]
fn hostile_search_text_never_errors() {
    let db = Db::open_in_memory().unwrap();
    for q in ["\"", "*", "(", "a OR b", "col:x", "he said \"hi\"", "-drop* NEAR", "ｆｕｌｌ", "café"] {
        if let Some(m) = match_expr(q) {
            db.conn()
                .query_row(
                    "SELECT count(*) FROM generations_fts WHERE generations_fts MATCH ?1",
                    [m],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap();
        }
    }
}

#[test]
fn a_phase_1_database_is_upgraded_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("old.db");
    {
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(include_str!("../migrations/0001_init.sql")).unwrap();
        c.execute("INSERT INTO projects(name, created_at, opened_at) VALUES ('Old', 1, 1)", []).unwrap();
        c.execute(
            "INSERT INTO generations(project_id, created_at, state, mode, prompt, params, resolution) VALUES (1, 5, 2, 'video', 'old prompt', '{}', 0)",
            [],
        )
        .unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
    }
    let mut db = Db::open(&p).unwrap();
    let v: i64 = db.conn().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, 7);
    let row = &db.rows(&[1]).unwrap()[0];
    assert_eq!((row.prompt.as_str(), row.model.as_str()), ("old prompt", "seedance-2.5"));
    assert!(row.refs.is_empty());
    assert_eq!(row.download_path, None);
    // the old row has no client key, so new requests can still be keyed
    let id = db.insert_request(&common::request(1, 9, "k", vec![])).unwrap();
    assert_eq!(db.rows(&[id]).unwrap()[0].status, 0);
}

#[test]
fn a_phase_2_database_with_requests_is_upgraded_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("v2.db");
    {
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(include_str!("../migrations/0001_init.sql")).unwrap();
        c.execute_batch(include_str!("../migrations/0002_phase2.sql")).unwrap();
        c.execute_batch(
            "INSERT INTO projects(name, created_at, opened_at) VALUES ('Old', 1, 1);
             INSERT INTO generations(project_id, created_at, state, mode, prompt, params, resolution, poster_hash)
               VALUES (1, 5, 2, 'video', 'an old done video', '{}', 0, x'01010101010101010101010101010101');
             INSERT INTO generations(project_id, created_at, state, mode, prompt, params, resolution, client_key)
               VALUES (1, 9, 0, 'video', 'a queued request', '{}', 0, 'key-1');
             INSERT INTO ref_files(hash, kind, ext, name, bytes, created_at) VALUES (x'02020202020202020202020202020202', 'image', 'png', 'a.png', 10, 1);
             INSERT INTO generation_refs(generation_id, role, ord, ref_id) VALUES (2, 'image', 0, 1);
             INSERT INTO outbox(generation_id, created_at) VALUES (2, 9);",
        )
        .unwrap();
        c.pragma_update(None, "user_version", 2).unwrap();
    }
    let db = Db::open(&p).unwrap();
    let v: i64 = db.conn().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, 7);
    let rows = db.rows(&[1, 2]).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].poster, Some(takes_core::types::Hash128([1; 16]).to_hex()));
    assert_eq!((rows[1].status, rows[1].refs.len(), rows[1].refs[0].file.name.as_str()), (0, 1, "a.png"));
    let (seq, remote): (i64, Option<Vec<u8>>) =
        db.conn().query_row("SELECT seq, remote_poster FROM generations WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((seq, remote), (0, None));
    let tries: i64 = db.conn().query_row("SELECT tries FROM outbox", [], |r| r.get(0)).unwrap();
    let uploaded: i64 = db.conn().query_row("SELECT uploaded FROM ref_files", [], |r| r.get(0)).unwrap();
    assert_eq!((tries, uploaded), (0, 0));
    // no cancel is left to send for an old request
    let cancel_pending: i64 = db.conn().query_row("SELECT cancel_pending FROM outbox", [], |r| r.get(0)).unwrap();
    assert_eq!(cancel_pending, 0);
    let pending = db.outbox_pending().unwrap();
    assert_eq!((pending.len(), pending[0].client_key.as_str()), (1, "key-1"));
    assert_eq!(db.running_count().unwrap(), 1);
    let active: String =
        db.conn().query_row("SELECT sql FROM sqlite_master WHERE name = 'generations_active'", [], |r| r.get(0)).unwrap();
    assert!(active.contains("IN (0, 1, 5, 6, 7)"), "{active}");
    let wanted: i64 =
        db.conn().query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'generations_poster_wanted'", [], |r| r.get(0)).unwrap();
    assert_eq!(wanted, 1);
    let by_poster: i64 =
        db.conn().query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'generations_remote_poster'", [], |r| r.get(0)).unwrap();
    assert_eq!(by_poster, 1);
    assert_eq!(hits(&db, "queued"), vec![2]);
    // nothing of the old history is wanted from the server
    assert!(db.posters_wanted(None, 10).unwrap().is_empty());
}
