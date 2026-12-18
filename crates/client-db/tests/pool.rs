mod common;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};
use takes_client_db::DbPool;

#[test]
fn readers_see_writes_and_cannot_write() {
    let dir = tempfile::tempdir().unwrap();
    let pool = DbPool::open(&dir.path().join("t.db"), 2).unwrap();
    pool.write(|db| db.insert_project(&common::project("A"))).unwrap();
    assert_eq!(pool.read(|db| db.list_projects(false)).unwrap().len(), 1);
    assert!(pool.read(|db| db.insert_project(&common::project("B"))).is_err());
}

#[test]
fn a_read_does_not_wait_for_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let pool = Arc::new(DbPool::open(&dir.path().join("t.db"), 2).unwrap());
    pool.write(|db| db.insert_project(&common::project("A"))).unwrap();
    let started = Arc::new(Barrier::new(2));
    let writer = {
        let (pool, started) = (pool.clone(), started.clone());
        std::thread::spawn(move || {
            pool.write(|db| {
                db.conn().execute_batch("BEGIN IMMEDIATE")?;
                db.insert_project(&common::project("B"))?;
                started.wait();
                std::thread::sleep(Duration::from_secs(2));
                db.conn().execute_batch("COMMIT")?;
                Ok(())
            })
            .unwrap();
        })
    };
    started.wait();
    let t = Instant::now();
    assert_eq!(pool.read(|db| db.list_projects(false)).unwrap().len(), 1, "only the committed project is visible");
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    writer.join().unwrap();
    assert_eq!(pool.read(|db| db.list_projects(false)).unwrap().len(), 2);
}

#[test]
fn a_busy_reader_leaves_the_other_one_free() {
    let dir = tempfile::tempdir().unwrap();
    let pool = Arc::new(DbPool::open(&dir.path().join("t.db"), 2).unwrap());
    let started = Arc::new(Barrier::new(2));
    let slow = {
        let (pool, started) = (pool.clone(), started.clone());
        std::thread::spawn(move || {
            pool.read(|_| {
                started.wait();
                std::thread::sleep(Duration::from_secs(2));
                Ok(())
            })
            .unwrap();
        })
    };
    started.wait();
    let t = Instant::now();
    pool.read(|db| db.list_projects(false)).unwrap();
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    slow.join().unwrap();
}
