mod common;
use common::{generation, project};
use takes_client_db::{Db, Filter};
use takes_core::tile::{
    decode_tiles, DEFAULT_ASPECT, REASON_CANCELLED, REASON_NONE, REASON_REAL_PERSON, REASON_OTHER, REASON_REFUSED, REASON_TIMED_OUT, FLAG_AUDIO, FLAG_DOWNLOADED, FLAG_POSTER, FLAG_PREVIEW, FLAG_PROXY,
};
use takes_core::types::{Hash128, Resolution, Status};

fn five() -> (Db, i64) {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let mut rows = Vec::new();
    for (i, t) in [100, 200, 300, 400, 500].into_iter().enumerate() {
        let prompt = if t == 100 || t == 500 { "a red ball" } else { "a cat" };
        let mut g = generation(pid, t, prompt);
        if t == 300 {
            g.status = Status::Failed;
        }
        if t == 200 {
            g.downloaded = true;
        }
        let _ = i;
        rows.push(g);
    }
    db.insert_generations(&rows).unwrap();
    (db, pid)
}

fn times(db: &Db, pid: i64, f: &Filter) -> Vec<u32> {
    decode_tiles(&db.tile_index(pid, f).unwrap()).unwrap().iter().map(|t| t.created_at).collect()
}

#[test]
fn newest_first_and_every_filter() {
    let (db, pid) = five();
    assert_eq!(times(&db, pid, &Filter::default()), vec![500, 400, 300, 200, 100]);
    assert_eq!(times(&db, pid, &Filter { hide_failed: true, ..Default::default() }), vec![500, 400, 200, 100]);
    assert_eq!(times(&db, pid, &Filter { downloaded_only: true, ..Default::default() }), vec![200]);
    assert_eq!(times(&db, pid, &Filter { since: Some(300), ..Default::default() }), vec![500, 400, 300]);
    assert_eq!(times(&db, pid, &Filter { query: "ball".into(), ..Default::default() }), vec![500, 100]);
    assert_eq!(times(&db, pid, &Filter { query: "*".into(), ..Default::default() }), vec![500, 400, 300, 200, 100]);
}

#[test]
fn another_project_never_leaks_in() {
    let (mut db, pid) = five();
    let other = db.insert_project(&project("B")).unwrap();
    db.insert_generations(&[generation(other, 999, "ball")]).unwrap();
    assert_eq!(times(&db, pid, &Filter::default()).len(), 5);
    assert_eq!(times(&db, other, &Filter::default()), vec![999]);
    assert_eq!(times(&db, other, &Filter { query: "ball".into(), ..Default::default() }), vec![999]);
}

#[test]
fn a_record_carries_the_row() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let mut g = generation(pid, 10, "x");
    g.resolution = Resolution::P720;
    g.has_audio = true;
    g.poster = Some(Hash128([1; 16]));
    g.preview = Some(Hash128([2; 16]));
    g.proxy = Some(Hash128([3; 16]));
    g.thumbhash = Some(vec![9; 21]);
    db.insert_generations(&[g]).unwrap();
    let t = &decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap()[0];
    assert_eq!(t.aspect, 0.5625);
    assert_eq!(t.duration_ds, 100);
    assert_eq!(t.status, Status::Done as u8);
    assert_eq!(t.flags, FLAG_AUDIO | FLAG_POSTER | FLAG_PREVIEW | FLAG_PROXY);
    assert_eq!(t.resolution, Resolution::P720 as u8);
    assert_eq!(t.thumbhash, vec![9; 21]);
    assert_eq!(t.poster, Hash128([1; 16]));
    assert_eq!(t.progress, 100);
}

#[test]
fn downloaded_flag_and_duration_cap() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let mut g = generation(pid, 10, "x");
    g.downloaded = true;
    g.duration_ms = 100_000_000;
    db.insert_generations(&[g]).unwrap();
    let t = &decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap()[0];
    assert_eq!(t.flags, FLAG_DOWNLOADED);
    assert_eq!(t.duration_ds, 65_535);
    assert!(t.thumbhash.is_empty());
    assert_eq!(t.poster, Hash128([0; 16]));
}

#[test]
fn zero_size_gets_the_default_aspect() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let mut g = generation(pid, 10, "x");
    g.width = 0;
    g.height = 0;
    db.insert_generations(&[g]).unwrap();
    let t = &decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap()[0];
    assert_eq!(t.aspect, DEFAULT_ASPECT);
}

#[test]
fn an_empty_project_is_a_valid_empty_index() {
    let db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let b = db.tile_index(pid, &Filter::default()).unwrap();
    assert_eq!(b.len(), 16);
    assert_eq!(decode_tiles(&b).unwrap().len(), 0);
}

#[test]
fn unknown_state_or_resolution_does_not_empty_the_wall() {
    let (db, pid) = five();
    db.conn().execute("UPDATE generations SET state = 9, resolution = 7 WHERE id = 1", []).unwrap();
    let t = decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap();
    assert_eq!(t.len(), 5);
    let r = t.iter().find(|r| r.id == 1).unwrap();
    assert_eq!((r.status, r.resolution), (9, 7));
}

#[test]
fn out_of_range_flags_and_progress_do_not_empty_the_wall() {
    let (db, pid) = five();
    db.conn().execute("UPDATE generations SET progress = 250, has_audio = 'yes', downloaded = 7 WHERE id = 1", []).unwrap();
    db.conn().execute("UPDATE generations SET progress = -5, has_audio = 2.5, downloaded = 'x' WHERE id = 2", []).unwrap();
    db.conn().execute("UPDATE generations SET progress = 'lots' WHERE id = 3", []).unwrap();
    let t = decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap();
    assert_eq!(t.len(), 5);
    let r = |id: u32| t.iter().find(|r| r.id == id).unwrap();
    assert_eq!((r(1).progress, r(1).flags & FLAG_AUDIO, r(1).flags & FLAG_DOWNLOADED), (100, 0, FLAG_DOWNLOADED));
    assert_eq!((r(2).progress, r(2).flags & FLAG_AUDIO, r(2).flags & FLAG_DOWNLOADED), (0, FLAG_AUDIO, 0));
    assert_eq!(r(3).progress, 0);
    let one = decode_tiles(&db.tiles_for(pid, &Filter::default(), &[1]).unwrap()).unwrap();
    assert_eq!(one[0].progress, 100);
}

#[test]
fn failed_rows_carry_a_reason() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let cases: [(Status, Option<&str>); 6] = [
        (Status::Failed, Some("content_policy")),
        (Status::Failed, Some("timeout")),
        (Status::Failed, Some("x")),
        (Status::Failed, None),
        (Status::Done, Some("content_policy")),
        (Status::Done, None),
    ];
    let rows: Vec<_> = cases
        .iter()
        .enumerate()
        .map(|(i, (st, code))| {
            let mut g = generation(pid, 100 + i as i64, "x");
            g.status = *st;
            g.error_code = code.map(String::from);
            g
        })
        .collect();
    db.insert_generations(&rows).unwrap();
    let t = decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap();
    let reason = |id: u32| t.iter().find(|r| r.id == id).unwrap().reason;
    assert_eq!(
        [reason(1), reason(2), reason(3), reason(4), reason(5), reason(6)],
        [REASON_REFUSED, REASON_TIMED_OUT, REASON_OTHER, REASON_OTHER, REASON_NONE, REASON_NONE]
    );
}

#[test]
fn tiles_for_gives_only_asked_ids_that_pass_the_filter() {
    let (mut db, pid) = five();
    let ids = |b: Vec<u8>| decode_tiles(&b).unwrap().iter().map(|t| t.id).collect::<Vec<_>>();
    assert_eq!(ids(db.tiles_for(pid, &Filter::default(), &[1, 3, 999]).unwrap()), vec![3, 1]);
    let hide = Filter { hide_failed: true, ..Default::default() };
    assert_eq!(ids(db.tiles_for(pid, &hide, &[1, 3, 999]).unwrap()), vec![1]);
    let other = db.insert_project(&project("B")).unwrap();
    db.insert_generations(&[generation(other, 999, "ball")]).unwrap();
    assert_eq!(ids(db.tiles_for(pid, &Filter::default(), &[6]).unwrap()), Vec::<u32>::new());
    assert_eq!(ids(db.tiles_for(other, &Filter::default(), &[6, 1]).unwrap()), vec![6]);
    let empty = db.tiles_for(pid, &Filter::default(), &[]).unwrap();
    assert_eq!((empty.len(), ids(empty)), (16, vec![]));
}

#[test]
fn rows_keep_the_asked_order() {
    let (db, _) = five();
    assert_eq!(db.rows(&[3, 1, 99]).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), vec![3, 1]);
    assert!(db.rows(&[]).unwrap().is_empty());
}

#[test]
fn a_row_carries_text_hashes() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let mut g = generation(pid, 10, "x");
    g.poster = Some(Hash128([0xab; 16]));
    g.error_code = Some("E".into());
    db.insert_generations(&[g]).unwrap();
    let r = &db.rows(&[1]).unwrap()[0];
    assert_eq!(r.poster.as_deref(), Some("abababababababababababababababab"));
    assert_eq!(r.preview, None);
    assert_eq!(r.error_code.as_deref(), Some("E"));
    assert_eq!((r.status, r.resolution, r.width, r.height), (2, 0, 720, 1280));
}

#[test]
fn project_cards() {
    let mut db = Db::open_in_memory().unwrap();
    let a = db.insert_project(&project("A")).unwrap();
    let mut b = project("B");
    b.archived = true;
    db.insert_project(&b).unwrap();
    let mut rows = Vec::new();
    for t in 1..=6 {
        let mut g = generation(a, t * 100, "x");
        g.poster = Some(Hash128([t as u8; 16]));
        rows.push(g);
    }
    let mut run = generation(a, 700, "x");
    run.status = Status::Running;
    rows.push(run);
    db.insert_generations(&rows).unwrap();
    let cards = db.list_projects(false).unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!((cards[0].count, cards[0].running, cards[0].covers.len()), (7, 1, 4));
    assert_eq!(cards[0].covers[0], Hash128([6; 16]).to_hex());
    assert_eq!(cards[0].last_created_at, Some(700));
    let archived = db.list_projects(true).unwrap();
    assert_eq!(archived.len(), 1);
    assert_eq!((archived[0].count, archived[0].last_created_at, archived[0].covers.len()), (0, None, 0));
}

#[test]
#[ignore]
fn index_of_50_000_under_150_ms() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let rows: Vec<_> = (0..50_000)
        .map(|i| {
            let mut g = generation(pid, i, "a red ball");
            g.poster = Some(Hash128([7; 16]));
            g.thumbhash = Some(vec![5; 21]);
            g
        })
        .collect();
    db.insert_generations(&rows).unwrap();
    let t = std::time::Instant::now();
    let b = db.tile_index(pid, &Filter::default()).unwrap();
    let el = t.elapsed();
    println!("tile_index of 50_000 took {el:?}");
    assert_eq!(b.len(), 16 + 50_000 * 64);
    assert!(el < std::time::Duration::from_millis(150), "{el:?}");
}

#[test]
fn reasons_real_person_and_cancelled() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let cases: [(Status, Option<&str>, Option<&str>); 5] = [
        (Status::Failed, Some("content_policy"), Some("real_person")),
        (Status::Failed, Some("content_policy"), Some("copyright")),
        (Status::Failed, Some("timeout"), Some("timeout")),
        (Status::Cancelled, None, None),
        (Status::Failed, Some("provider_error"), Some("error")),
    ];
    let rows: Vec<_> = cases
        .iter()
        .enumerate()
        .map(|(i, (st, code, why))| {
            let mut g = generation(pid, 100 + i as i64, "x");
            g.status = *st;
            g.error_code = code.map(String::from);
            g.error_reason = why.map(String::from);
            g
        })
        .collect();
    db.insert_generations(&rows).unwrap();
    let t = decode_tiles(&db.tile_index(pid, &Filter::default()).unwrap()).unwrap();
    let reasons: Vec<u8> = (1..=5).map(|id| t.iter().find(|r| r.id == id).unwrap().reason).collect();
    assert_eq!(reasons, vec![4, 1, 2, 5, 3]);
    assert_eq!((REASON_REAL_PERSON, REASON_CANCELLED), (4, 5));
}

#[test]
fn hide_failed_also_hides_cancelled() {
    let mut db = Db::open_in_memory().unwrap();
    let pid = db.insert_project(&project("A")).unwrap();
    let rows: Vec<_> = [(Status::Done, 100), (Status::Failed, 200), (Status::Cancelled, 300), (Status::Processing, 400)]
        .into_iter()
        .map(|(st, t)| {
            let mut g = generation(pid, t, "x");
            g.status = st;
            g
        })
        .collect();
    db.insert_generations(&rows).unwrap();
    assert_eq!(times(&db, pid, &Filter { hide_failed: true, ..Default::default() }), vec![400, 100]);
    assert_eq!(times(&db, pid, &Filter::default()), vec![400, 300, 200, 100]);
}
