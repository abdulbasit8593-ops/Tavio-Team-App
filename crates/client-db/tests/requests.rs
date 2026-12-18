mod common;
use common::{generation, project, ref_file, request};
use takes_client_db::{Db, Filter, GenPatch, Media};
use takes_core::tile::{decode_tiles, FLAG_DOWNLOADED};
use takes_core::types::{Hash128, RefKind, Status};

#[test]
fn a_request_is_one_row_its_refs_and_one_outbox_entry() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let img = db.upsert_ref_file(&ref_file(1, RefKind::Image, "png")).unwrap();
    let aud = db.upsert_ref_file(&ref_file(2, RefKind::Audio, "mp3")).unwrap();
    assert_eq!(db.upsert_ref_file(&ref_file(1, RefKind::Image, "png")).unwrap(), img);
    let id = db
        .insert_request(&request(pid, 500, "key-1", vec![("image".into(), img), ("image".into(), img), ("audio".into(), aud)]))
        .unwrap();
    let row = &db.rows(&[id]).unwrap()[0];
    assert_eq!((row.status, row.progress, row.model.as_str()), (0, 0, "seedance-2.5"));
    assert_eq!(
        row.refs.iter().map(|r| (r.role.as_str(), r.ord)).collect::<Vec<_>>(),
        [("image", 0), ("image", 1), ("audio", 0)]
    );
    assert_eq!(row.refs[2].file.name, "f2.mp3");
    let out = db.outbox_pending().unwrap();
    assert_eq!((out.len(), out[0].generation_id, out[0].client_key.as_str()), (1, id, "key-1"));
    assert_eq!(db.project_card(pid).unwrap().unwrap().opened_at, 500);
    assert!(db.insert_request(&request(pid, 501, "key-1", vec![])).is_err()); // the same key twice
    assert_eq!(db.outbox_pending().unwrap().len(), 1); // and nothing half-written
    let card = db.project_card(pid).unwrap().unwrap();
    assert_eq!((card.count, card.opened_at), (1, 500));
}

#[test]
fn refs_come_back_in_role_order_then_ord() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let f = db.upsert_ref_file(&ref_file(1, RefKind::Image, "png")).unwrap();
    let roles = ["audio", "end", "image", "video", "start", "source"];
    let refs = roles.iter().map(|r| (r.to_string(), f)).collect();
    let id = db.insert_request(&request(pid, 5, "k", refs)).unwrap();
    let got: Vec<String> = db.rows(&[id]).unwrap()[0].refs.iter().map(|r| r.role.clone()).collect();
    assert_eq!(got, ["source", "start", "end", "image", "video", "audio"]);
}

#[test]
fn a_ref_with_an_unknown_file_leaves_nothing_behind() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    assert!(db.insert_request(&request(pid, 9, "k", vec![("image".into(), 12345)])).is_err());
    assert!(db.outbox_pending().unwrap().is_empty());
    let card = db.project_card(pid).unwrap().unwrap();
    assert_eq!((card.count, card.opened_at), (0, 1));
}

#[test]
fn ref_probe_and_lookup_keep_the_asked_order() {
    let db = Db::open_in_memory().unwrap();
    let a = db.upsert_ref_file(&ref_file(1, RefKind::Image, "png")).unwrap();
    let b = db.upsert_ref_file(&ref_file(2, RefKind::Video, "mp4")).unwrap();
    db.set_ref_probe(b, 640, 360, 7000, Some(Hash128([9; 16]))).unwrap();
    let got = db.ref_files(&[b, 999, a]).unwrap();
    assert_eq!(got.iter().map(|f| f.id).collect::<Vec<_>>(), [b, a]);
    let f = &got[0];
    assert_eq!((f.kind.as_str(), f.ext.as_str(), f.width, f.height, f.duration_ms), ("video", "mp4", 640, 360, 7000));
    assert_eq!(f.hash, Hash128([2; 16]).to_hex());
    assert_eq!(f.thumb, Some(Hash128([9; 16]).to_hex()));
    assert_eq!(got[1].thumb, None);
}

#[test]
fn update_generation_sets_only_what_is_given() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let id = db.insert_request(&request(pid, 5, "k", vec![])).unwrap();

    db.update_generation(id, &GenPatch { progress: Some(40), ..Default::default() }).unwrap();
    let r = &db.rows(&[id]).unwrap()[0];
    assert_eq!((r.status, r.progress, r.poster.clone(), r.error_code.clone()), (0, 40, None, None));

    let media = Media {
        width: 1280,
        height: 720,
        duration_ms: 6000,
        has_audio: false,
        poster: Some(Hash128([1; 16])),
        preview: Some(Hash128([2; 16])),
        proxy: Some(Hash128([3; 16])),
        thumbhash: Some(vec![7, 8, 9]),
    };
    db.update_generation(id, &GenPatch { status: Some(Status::Done), progress: Some(100), media: Some(media), ..Default::default() })
        .unwrap();
    let r = &db.rows(&[id]).unwrap()[0];
    assert_eq!((r.status, r.progress, r.width, r.height, r.duration_ms, r.has_audio), (2, 100, 1280, 720, 6000, false));
    assert_eq!(r.poster, Some(Hash128([1; 16]).to_hex()));
    assert_eq!(r.preview, Some(Hash128([2; 16]).to_hex()));
    assert_eq!(r.proxy, Some(Hash128([3; 16]).to_hex()));
    assert_eq!(r.prompt, "a prompt");

    db.update_generation(
        id,
        &GenPatch { status: Some(Status::Failed), error: Some(("timeout".into(), "slow".into())), ..Default::default() },
    )
    .unwrap();
    let r = &db.rows(&[id]).unwrap()[0];
    assert_eq!((r.status, r.error_code.as_deref(), r.error_reason.as_deref()), (3, Some("timeout"), Some("slow")));
    assert_eq!(r.progress, 100);
    assert_eq!(r.poster, Some(Hash128([1; 16]).to_hex()));
}

#[test]
fn an_empty_patch_changes_nothing() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let id = db.insert_request(&request(pid, 5, "k", vec![])).unwrap();
    db.update_generation(id, &GenPatch::default()).unwrap();
    assert_eq!(db.rows(&[id]).unwrap()[0].progress, 0);
}

#[test]
fn set_downloaded_marks_the_tile() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    db.insert_generations(&[generation(pid, 10, "x")]).unwrap();
    db.set_downloaded(1, "C:\\Downloads\\a.mp4").unwrap();
    let t = &decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap()[0];
    assert_eq!(t.flags & FLAG_DOWNLOADED, FLAG_DOWNLOADED);
    let r = &db.rows(&[1]).unwrap()[0];
    assert!(r.downloaded);
    assert_eq!(r.download_path.as_deref(), Some("C:\\Downloads\\a.mp4"));
}

#[test]
fn the_outbox_lists_unsent_requests_oldest_first() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let a = db.insert_request(&request(pid, 10, "a", vec![])).unwrap();
    let b = db.insert_request(&request(pid, 20, "b", vec![])).unwrap();
    assert_eq!(db.outbox_pending().unwrap().iter().map(|o| o.generation_id).collect::<Vec<_>>(), [a, b]);
}

#[test]
fn starting_a_request_runs_it_and_marks_its_outbox_entry_sent() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.create_project("A", 1).unwrap();
    let a = db.insert_request(&request(pid, 10, "a", vec![])).unwrap();
    let b = db.insert_request(&request(pid, 20, "b", vec![])).unwrap();
    db.start_generation(a, 1, 30).unwrap();
    let r = &db.rows(&[a]).unwrap()[0];
    assert_eq!((r.status, r.progress), (Status::Running as u8, 1));
    assert_eq!(db.outbox_pending().unwrap().iter().map(|o| o.generation_id).collect::<Vec<_>>(), [b]);
    let sent: Option<i64> =
        db.conn().query_row("SELECT sent_at FROM outbox WHERE generation_id = ?1", [a], |r| r.get(0)).unwrap();
    assert_eq!(sent, Some(30));
    // a second start keeps the first sent time
    db.start_generation(a, 1, 99).unwrap();
    let sent: Option<i64> =
        db.conn().query_row("SELECT sent_at FROM outbox WHERE generation_id = ?1", [a], |r| r.get(0)).unwrap();
    assert_eq!(sent, Some(30));
}

#[test]
fn bump_running_moves_only_the_projects_running_rows_and_wraps_at_100() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let other = db.insert_project(&project("B")).unwrap();
    let running = |created_at: i64, progress: u8| {
        let mut g = generation(pid, created_at, "r");
        g.status = Status::Running;
        g.progress = progress;
        g
    };
    let mut elsewhere = generation(other, 5, "o");
    elsewhere.status = Status::Running;
    elsewhere.progress = 10;
    // ids 1..=3 running (10, 50, 98), 4 done (100), 5 running in the other project.
    db.insert_generations(&[running(1, 10), running(2, 50), running(3, 98), generation(pid, 4, "d"), elsewhere]).unwrap();

    let mut ids = db.bump_running(pid, 3).unwrap();
    ids.sort();
    assert_eq!(ids, [1, 2, 3]);
    let got: Vec<(i64, u8, u8)> = db.rows(&[1, 2, 3, 4, 5]).unwrap().iter().map(|r| (r.id, r.status, r.progress)).collect();
    assert_eq!(got, [(1, 1, 13), (2, 1, 53), (3, 1, 1), (4, 2, 100), (5, 1, 10)]);
    assert!(db.bump_running(999, 3).unwrap().is_empty());
}

#[test]
fn bench_arrive_copies_the_newest_finished_video_and_bench_remove_takes_it_back() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let other = db.insert_project(&project("B")).unwrap();
    let with_media = |created_at: i64, n: u8| {
        let mut g = generation(pid, created_at, "p");
        g.width = 1280;
        g.height = 720;
        g.duration_ms = 6_000;
        g.poster = Some(Hash128([n; 16]));
        g.preview = Some(Hash128([n + 1; 16]));
        g.proxy = Some(Hash128([n + 2; 16]));
        g.thumbhash = Some(vec![n; 5]);
        g
    };
    let mut running = generation(pid, 30, "r"); // newer, but not finished
    running.status = Status::Running;
    running.progress = 40;
    let mut elsewhere = with_media(40, 90); // newest, but in another project
    elsewhere.project_id = other;
    // ids: 1 done (10, hashes 1..), 2 done (20, hashes 7..) = the newest finished, 3 running (30), 4 other project.
    db.insert_generations(&[with_media(10, 1), with_media(20, 7), running, elsewhere]).unwrap();
    let count = |db: &Db| db.conn().query_row("SELECT COUNT(*) FROM generations", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(&db), 4);

    let id = db.bench_arrive(pid, 500).unwrap();
    assert_eq!(count(&db), 5);
    let row = &db.rows(&[id]).unwrap()[0];
    let source = &db.rows(&[2]).unwrap()[0];
    assert_eq!((row.status, row.progress, row.created_at), (Status::Done as u8, 100, 500));
    assert_eq!((row.width, row.height, row.duration_ms), (1280, 720, 6_000));
    assert_eq!((&row.poster, &row.preview, &row.proxy), (&source.poster, &source.preview, &source.proxy));
    assert!(row.poster.is_some());
    // It is the newest video of the project: first in the project's tile index.
    let f = Filter { query: String::new(), since: None, hide_failed: false, downloaded_only: false };
    let tiles = decode_tiles(&db.tile_index(pid, &f).unwrap()).unwrap();
    assert_eq!((tiles.len(), tiles[0].id as i64), (4, id));
    // The next arrival copies the newest finished video again, which is now the first arrival.
    let id2 = db.bench_arrive(pid, 501).unwrap();
    assert_eq!(db.rows(&[id2]).unwrap()[0].poster, source.poster);

    db.bench_remove(&[id, id2]).unwrap();
    assert_eq!(count(&db), 4);
    assert!(db.rows(&[id, id2]).unwrap().is_empty());
    assert_eq!(decode_tiles(&db.tile_index(pid, &f).unwrap()).unwrap().len(), 3);
    db.bench_remove(&[]).unwrap();
    // A project without a finished video has nothing to copy.
    let empty = db.insert_project(&project("C")).unwrap();
    assert!(db.bench_arrive(empty, 600).is_err());
    assert_eq!(count(&db), 4);
}
