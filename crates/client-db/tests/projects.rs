mod common;
use common::{generation, project};
use takes_client_db::{Db, DbError};
use takes_core::types::Status;

#[test]
fn names_are_trimmed_limited_and_unique_without_case() {
    let db = Db::open_in_memory().unwrap();
    let id = db.create_project("  Clinic story ", 10).unwrap();
    assert_eq!(db.project_card(id).unwrap().unwrap().name, "Clinic story");
    for bad in ["", "   ", &"x".repeat(61), "clinic STORY"] {
        assert!(matches!(db.create_project(bad, 11), Err(DbError::Invalid(_))), "{bad:?}");
    }
    assert!(db.create_project(&"é".repeat(60), 12).is_ok()); // 60 characters, 120 bytes
    db.rename_project(id, "CLINIC STORY").unwrap(); // its own name in another case
    assert_eq!(db.project_card(id).unwrap().unwrap().name, "CLINIC STORY");
    db.set_project_archived(id, true).unwrap();
    assert!(matches!(db.create_project("Clinic Story", 13), Err(DbError::Invalid(_)))); // archived names still count
    assert_eq!(db.list_projects(true).unwrap().len(), 1);
}

#[test]
fn name_errors_are_sentences_for_the_editor() {
    let db = Db::open_in_memory().unwrap();
    db.create_project("A", 1).unwrap();
    let say = |r: Result<i64, DbError>| r.unwrap_err().to_string();
    assert_eq!(say(db.create_project(" ", 2)), "Give the project a name.");
    assert_eq!(say(db.create_project(&"x".repeat(61), 2)), "A project name can have up to 60 characters.");
    assert_eq!(say(db.create_project("a", 2)), "You already have a project with that name.");
    let b = db.create_project("B", 3).unwrap();
    assert_eq!(db.rename_project(b, "A").unwrap_err().to_string(), "You already have a project with that name.");
}

#[test]
fn touching_sets_the_open_time_and_unknown_cards_are_none() {
    let db = Db::open_in_memory().unwrap();
    let id = db.create_project("A", 10).unwrap();
    assert_eq!(db.project_card(id).unwrap().unwrap().opened_at, 10);
    db.touch_project(id, 99).unwrap();
    assert_eq!(db.project_card(id).unwrap().unwrap().opened_at, 99);
    assert!(db.project_card(id + 1).unwrap().is_none());
}

#[test]
fn queued_and_running_both_count_as_running() {
    let mut db = Db::open_in_memory().unwrap();
    let a = db.insert_project(&project("A")).unwrap();
    let b = db.insert_project(&project("B")).unwrap();
    let mut queued = generation(a, 1, "q");
    queued.status = Status::Queued;
    let mut running = generation(a, 2, "r");
    running.status = Status::Running;
    let mut other = generation(b, 3, "o");
    other.status = Status::Running;
    db.insert_generations(&[queued, running, generation(a, 4, "d"), other]).unwrap();
    let card = db.project_card(a).unwrap().unwrap();
    assert_eq!((card.running, card.count), (2, 3));
    assert_eq!(db.list_projects(false).unwrap().iter().find(|c| c.id == a).unwrap().running, 2);
    assert_eq!(db.running_count().unwrap(), 3);
}

#[test]
fn running_counts_every_active_state() {
    let mut db = Db::open_in_memory().unwrap();
    let a = db.insert_project(&project("A")).unwrap();
    let rows: Vec<_> = [
        Status::Queued, Status::Running, Status::Done, Status::Failed, Status::Cancelled, Status::Submitting, Status::Downloading, Status::Processing,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, st)| {
        let mut g = generation(a, 1 + i as i64, "x");
        g.status = st;
        g
    })
    .collect();
    db.insert_generations(&rows).unwrap();
    assert_eq!(db.running_count().unwrap(), 5);
    assert_eq!(db.project_card(a).unwrap().unwrap().running, 5);
    assert_eq!(db.list_projects(false).unwrap()[0].running, 5);
}
