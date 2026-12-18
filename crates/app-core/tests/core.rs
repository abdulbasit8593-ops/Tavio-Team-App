mod common;

use common::config_in;
use std::sync::Arc;
use std::time::{Duration, Instant};
use takes_app_core::Core;
use takes_client_db::{Filter, GenPatch};
use takes_core::types::Status;

#[test]
fn opens_and_reads_while_a_write_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let core = Arc::new(Core::open(config_in(dir.path()), dir.path().join("dl"), "Tavio Generator").unwrap());
    assert!(dir.path().join("a").is_dir() && dir.path().join("m").is_dir());
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let writer = {
        let core = core.clone();
        std::thread::spawn(move || {
            core.db
                .write(|_| {
                    held_tx.send(()).unwrap();
                    std::thread::sleep(Duration::from_secs(3));
                    Ok(())
                })
                .unwrap()
        })
    };
    held_rx.recv().unwrap(); // the write now holds the lock
    let t = Instant::now();
    assert!(core.list_projects(false).unwrap().is_empty());
    // Generous bound (P23): the read must not wait for the 3 s write.
    assert!(t.elapsed() < Duration::from_secs(1), "read waited {:?}", t.elapsed());
    writer.join().unwrap();
    assert_eq!(core.downloads, dir.path().join("dl"));
}

#[test]
fn downloads_prefers_the_config_and_reads_answer_on_an_empty_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = config_in(dir.path());
    config.downloads = Some(dir.path().join("mine"));
    let core = Core::open(config, dir.path().join("default"), "Tavio Generator").unwrap();
    assert_eq!(core.downloads, dir.path().join("mine"));
    let f = Filter { query: String::new(), since: None, hide_failed: false, downloaded_only: false };
    core.tile_index(1, &f).unwrap();
    core.tiles_for(1, &f, &[]).unwrap();
    assert!(core.rows(&[1, 2]).unwrap().is_empty());
}

#[test]
fn bench_tick_works_only_in_bench_mode() {
    let dir = tempfile::tempdir().unwrap();
    let normal = Core::open(config_in(dir.path()), dir.path().join("dl"), "Tavio Generator").unwrap();
    let err = normal.bench_tick(1, 3).unwrap_err();
    assert!(err.contains("bench_tick") && err.contains("--bench"), "{err}");
    drop(normal);
    let mut config = config_in(dir.path());
    config.bench = true;
    let bench = Core::open(config, dir.path().join("dl"), "Tavio Generator").unwrap();
    let pid = bench.project_create("P", 1).unwrap().id;
    assert!(bench.bench_tick(pid, 3).unwrap().is_empty()); // no running rows yet
    let id = common::generate_text(&bench, pid, "a prompt", "9:16", 2);
    let patch = GenPatch { status: Some(Status::Running), progress: Some(40), ..Default::default() };
    bench.db.write(|db| db.update_generation(id, &patch)).unwrap();
    assert_eq!(bench.bench_tick(pid, 3).unwrap(), [id]);
    assert_eq!(bench.rows(&[id]).unwrap()[0].progress, 43);
}

#[test]
fn bench_arrive_and_bench_remove_work_only_in_bench_mode() {
    let dir = tempfile::tempdir().unwrap();
    let normal = Core::open(config_in(dir.path()), dir.path().join("dl"), "Tavio Generator").unwrap();
    let err = normal.bench_arrive(1, 5).unwrap_err();
    assert!(err.contains("bench_arrive") && err.contains("--bench"), "{err}");
    let err = normal.bench_remove(&[1]).unwrap_err();
    assert!(err.contains("bench_remove") && err.contains("--bench"), "{err}");
    drop(normal);
    let mut config = config_in(dir.path());
    config.bench = true;
    let bench = Core::open(config, dir.path().join("dl"), "Tavio Generator").unwrap();
    let pid = bench.project_create("P", 1).unwrap().id;
    assert!(bench.bench_arrive(pid, 5).is_err()); // nothing finished to copy yet
    bench.db.write(|db| db.insert_generations(&[common::done_row(pid, 720, 1280, 3)])).unwrap();
    let id = bench.bench_arrive(pid, 50).unwrap();
    let r = common::row(&bench, id);
    assert_eq!((r.status, r.created_at, r.width, r.height), (Status::Done as u8, 50, 720, 1280));
    bench.bench_remove(&[id]).unwrap();
    assert!(bench.rows(&[id]).unwrap().is_empty());
}
