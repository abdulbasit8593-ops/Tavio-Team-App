mod common;

use common::{core_with_project, done_row, generate_text, row};
use takes_app_core::sim::{Change, Simulator};
use takes_app_core::Core;
use takes_core::types::Status;

/// Three finished videos (720x1280, 1280x720, 960x960) and one seeded running row, none with a client key.
fn seeded(core: &Core, pid: i64) -> i64 {
    let mut running = done_row(pid, 720, 1280, 9);
    running.status = Status::Running;
    running.progress = 30;
    running.poster = None;
    running.proxy = None;
    running.preview = None;
    let rows = vec![done_row(pid, 720, 1280, 1), done_row(pid, 1280, 720, 2), done_row(pid, 960, 960, 3), running];
    core.db.write(|db| db.insert_generations(&rows)).unwrap();
    // the running row is the last one inserted
    core.db.read(|db| Ok(db.conn().query_row("SELECT MAX(id) FROM generations", [], |r| r.get(0))?)).unwrap()
}

#[test]
fn a_request_runs_to_done_with_the_nearest_shape() {
    let (_d, core, pid) = core_with_project();
    seeded(&core, pid);
    let id = generate_text(&core, pid, "A dog runs.", "16:9", 1000);
    let mut sim = Simulator::new();
    assert_eq!(sim.step(&core, 1000).unwrap(), vec![]);
    assert_eq!(sim.step(&core, 1001).unwrap(), vec![Change { project_id: pid, ids: vec![id], resync: false }]);
    assert_eq!((row(&core, id).status, row(&core, id).progress), (1, 1));
    let mut last = 0;
    for t in 0..40 {
        sim.step(&core, 1002 + t).unwrap();
        let r = row(&core, id);
        assert!(r.progress >= last);
        last = r.progress;
        if r.status == 2 {
            break;
        }
    }
    let r = row(&core, id);
    assert_eq!((r.status, r.progress, r.width, r.height), (2, 100, 1280, 720));
    assert!(r.proxy.is_some() && r.poster.is_some() && r.preview.is_some());
    assert_eq!(sim.step(&core, 2000).unwrap(), vec![]);
}

#[test]
fn starting_a_request_marks_its_outbox_entry_sent() {
    let (_d, core, pid) = core_with_project();
    seeded(&core, pid);
    let id = generate_text(&core, pid, "A dog runs.", "16:9", 1000);
    let later = generate_text(&core, pid, "A cat sits.", "16:9", 1001);
    let pending = || core.db.read(|db| db.outbox_pending()).unwrap().iter().map(|o| o.generation_id).collect::<Vec<_>>();
    let mut sim = Simulator::new();
    sim.step(&core, 1000).unwrap(); // too fresh: still queued, still pending
    assert_eq!(pending(), vec![id, later]);
    sim.step(&core, 1001).unwrap(); // the first one starts
    assert_eq!(row(&core, id).status, Status::Running as u8);
    assert_eq!(pending(), vec![later]);
    let sent: Option<i64> = core
        .db
        .read(|db| Ok(db.conn().query_row("SELECT sent_at FROM outbox WHERE generation_id = ?1", [id], |r| r.get(0))?))
        .unwrap();
    assert_eq!(sent, Some(1001));
    sim.step(&core, 1002).unwrap();
    assert!(pending().is_empty());
}

#[test]
fn marked_prompts_fail_and_seeded_rows_are_left_alone() {
    let (_d, core, pid) = core_with_project();
    let seeded_running = seeded(&core, pid);
    let bad = generate_text(&core, pid, "A dog runs #fail", "16:9", 1000);
    let slow = generate_text(&core, pid, "A cat sits #timeout", "9:16", 1000);
    let mut sim = Simulator::new();
    for t in 0..50 {
        sim.step(&core, 1001 + t).unwrap();
    }
    let r = row(&core, bad);
    assert_eq!((r.status, r.error_code.as_deref(), r.error_reason.as_deref()), (3, Some("content_policy"), Some("real_person")));
    assert!((40..=48).contains(&r.progress), "{}", r.progress);
    let r = row(&core, slow);
    assert_eq!((r.status, r.error_code.as_deref(), r.error_reason.as_deref()), (3, Some("timeout"), Some("timeout")));
    assert!(r.progress >= 90);
    let r = row(&core, seeded_running);
    assert_eq!((r.status, r.progress), (1, 30));
}

#[test]
fn changes_come_one_per_project_with_ascending_ids() {
    let (_d, core, p1) = core_with_project();
    let p2 = core.project_create("Other", 1).unwrap().id;
    seeded(&core, p1);
    let a = generate_text(&core, p2, "one", "1:1", 1000);
    let b = generate_text(&core, p1, "two", "1:1", 1000);
    let c = generate_text(&core, p2, "three", "1:1", 1000);
    let mut sim = Simulator::new();
    let mut changes = sim.step(&core, 1001).unwrap();
    changes.sort_by_key(|c| c.project_id);
    assert_eq!(changes, vec![Change { project_id: p1, ids: vec![b], resync: false }, Change { project_id: p2, ids: vec![a, c], resync: false }]);
}

#[test]
fn without_sample_media_a_request_fails_plainly() {
    let (_d, core, pid) = core_with_project();
    let id = generate_text(&core, pid, "A dog runs.", "16:9", 1000);
    let mut sim = Simulator::new();
    for t in 0..40 {
        sim.step(&core, 1001 + t).unwrap();
    }
    let r = row(&core, id);
    assert_eq!((r.status, r.error_code.as_deref(), r.error_reason.as_deref()), (3, Some("sim_no_media"), Some("no sample media")));
}
