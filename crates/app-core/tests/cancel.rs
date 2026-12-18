//! Cancel in the app (`Core::cancel`, what the Tauri command `cancel_generation` runs): a request still in the local
//! outbox is cancelled here and never sent, one the server has is cancelled there first, the server's refusal comes
//! back as its own sentence, and without a connection the answer is a plain sentence.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{generate_text, img, request, row, synced_core, wait_until, FakeRemote};
use serde_json::json;
use takes_app_core::remote::{OFFLINE, SIGN_IN_AGAIN};
use takes_app_core::{Core, DrainReport, SyncEngine};

fn engine(core: &Arc<Core>) -> SyncEngine {
    SyncEngine::new(core.clone(), Arc::new(|_| {}))
}

fn server_id_of(core: &Core, id: i64) -> Option<String> {
    core.db.read(|db| Ok(db.conn().query_row("SELECT server_id FROM generations WHERE id = ?1", [id], |r| r.get(0))?)).unwrap()
}

fn client_key(core: &Core, id: i64) -> String {
    core.db.read(|db| Ok(db.conn().query_row("SELECT client_key FROM generations WHERE id = ?1", [id], |r| r.get(0))?)).unwrap()
}

/// A synced laptop with one project on the fake server and one request in it; the request's local id.
fn one_request(fake: &Arc<FakeRemote>) -> (tempfile::TempDir, Arc<Core>, i64) {
    let (dir, core) = synced_core(fake);
    let pid = core.project_create("Drops", 1).unwrap().id;
    let id = generate_text(&core, pid, "a cat", "9:16", 10);
    (dir, core, id)
}

/// `one_request`, sent to the fake server; also returns its server id.
fn sent_request(fake: &Arc<FakeRemote>) -> (tempfile::TempDir, Arc<Core>, i64, String) {
    let (dir, core, id) = one_request(fake);
    assert_eq!(engine(&core).drain_once(20).unwrap().sent, 1);
    let sid = server_id_of(&core, id).expect("sent");
    (dir, core, id, sid)
}

#[test]
fn a_request_still_in_the_outbox_is_cancelled_here_and_never_sent() {
    let fake = FakeRemote::new();
    let (_d, core, id) = one_request(&fake);
    // no server is needed: a call would fail, and none is made
    fake.set_offline(true);
    let calls = fake.calls();
    core.cancel(id, 11).expect("cancelled here");
    assert_eq!(fake.calls(), calls, "no server call");
    assert!(fake.cancels().is_empty());
    assert_eq!(row(&core, id).status, 4);
    assert!(core.db.read(|db| db.outbox_pending()).unwrap().is_empty(), "it left the outbox");

    // the server is back: the next rounds send nothing
    fake.set_offline(false);
    assert_eq!(engine(&core).drain_once(20).unwrap(), DrainReport { sent: 0, rejected: 0, left: 0 });
    assert_eq!((fake.created(), fake.sends_of("a cat")), (0, 0));
    assert!(server_id_of(&core, id).is_none());
    // cancelling it again, or a video that does not exist
    assert_eq!(core.cancel(id, 12).unwrap_err(), "This video is already being made.");
    assert_eq!(core.cancel(id + 100, 12).unwrap_err(), "That video does not exist.");
}

#[test]
fn a_sent_request_is_cancelled_on_the_server_first() {
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = sent_request(&fake);
    core.cancel(id, 30).expect("cancelled");
    assert_eq!(fake.cancels(), [sid.clone()]);
    assert_eq!(row(&core, id).status, 4);
    let server = fake.by_key(&client_key(&core, id)).expect("the server's row");
    assert_eq!((server.state, server.error_code.as_deref()), (4, Some("cancelled")));
    // what the next pull brings keeps it cancelled
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 4);
    assert_eq!(fake.created(), 1, "sent once, never again");
}

#[test]
fn the_servers_refusal_comes_back_as_its_own_sentence() {
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = sent_request(&fake);
    // a worker took it on the server while this laptop still shows it queued
    fake.start(&sid);
    assert_eq!(core.cancel(id, 30).unwrap_err(), "This video is already being made.");
    assert_eq!(fake.cancels(), [sid.clone()]);
    assert_eq!(row(&core, id).status, 0, "the row is not changed here: the pull brings the truth");
    // a sentence the app does not know comes back word for word
    fake.refuse_cancel(409, "not_cancellable", "The video went to the provider a moment ago.");
    assert_eq!(core.cancel(id, 31).unwrap_err(), "The video went to the provider a moment ago.");
    assert_eq!(row(&core, id).status, 0);
    // once the laptop knows it is running, Cancel is refused here without asking the server
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 1);
    assert_eq!(core.cancel(id, 32).unwrap_err(), "This video is already being made.");
    assert_eq!(fake.cancels().len(), 2, "no third call");
}

#[test]
fn without_a_connection_the_answer_is_a_plain_sentence() {
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = sent_request(&fake);
    fake.set_offline(true);
    assert_eq!(core.cancel(id, 30).unwrap_err(), OFFLINE);
    assert_eq!(OFFLINE, "Could not reach the server. Try again.");
    assert_eq!(row(&core, id).status, 0, "nothing changed here");
    assert_eq!(fake.by_key(&client_key(&core, id)).unwrap().state, 0, "nor on the server");
    // back online, the same press works
    fake.set_offline(false);
    core.cancel(id, 40).expect("cancelled");
    assert_eq!((row(&core, id).status, fake.cancels().last().cloned()), (4, Some(sid)));

    // an ended session says so
    let fake = FakeRemote::new();
    let (_d, core, id, _sid) = sent_request(&fake);
    fake.expire();
    assert_eq!(core.cancel(id, 30).unwrap_err(), SIGN_IN_AGAIN);
    assert_eq!(row(&core, id).status, 0);
}

#[test]
fn a_cancel_while_the_answer_is_on_its_way_is_not_lost() {
    let fake = FakeRemote::new();
    let (_d, core, id) = one_request(&fake);
    fake.hold_create_answers(true);
    let drain = {
        let core = core.clone();
        std::thread::spawn(move || engine(&core).drain_once(20))
    };
    assert!(wait_until(Duration::from_secs(10), || fake.sends_of("a cat") == 1), "the request reached the server");
    // the laptop has no answer yet, so Cancel is answered here at once
    core.cancel(id, 21).expect("cancelled");
    assert_eq!(row(&core, id).status, 4);
    fake.hold_create_answers(false);
    drain.join().expect("the drain thread").expect("the round");

    // the server does not make a video the editor cancelled, and the tile stays cancelled
    let server = fake.by_key(&client_key(&core, id)).expect("the server's row");
    assert_eq!((server.state, server.error_code.as_deref()), (4, Some("cancelled")), "{server:?}");
    assert_eq!(row(&core, id).status, 4);
    assert_eq!(server_id_of(&core, id).as_deref(), Some(server.id.as_str()));
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 4);
    assert_eq!(fake.created(), 1, "sent once");
}

#[test]
fn a_cancel_while_the_files_go_up_sends_nothing() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = core.project_create("Drops", 1).unwrap().id;
    let picture = img(&core);
    let req = request(pid, "refs", "@Image1 waves", json!({"aspect_ratio": "9:16"}), &[("image", picture)]);
    let id = core.generate(&req, 10).unwrap().id.unwrap();
    fake.hold_uploads(true);
    let drain = {
        let core = core.clone();
        std::thread::spawn(move || engine(&core).drain_once(20))
    };
    assert!(wait_until(Duration::from_secs(10), || fake.puts() == 1), "the picture is going up");
    core.cancel(id, 21).expect("cancelled");
    fake.hold_uploads(false);
    drain.join().expect("the drain thread").expect("the round");

    assert_eq!(fake.sends_of("@Image1 waves"), 0, "the request was never sent");
    assert!(fake.with_key(&client_key(&core, id)).is_empty());
    assert_eq!(row(&core, id).status, 4);
    assert!(server_id_of(&core, id).is_none());
    assert!(fake.cancels().is_empty());
}

#[test]
fn a_cancel_that_a_send_overtook_goes_to_the_server() {
    // the press read the row before the drain recorded the server's answer (no server id then): its local write finds
    // the server id and does not land, and the next round cancels on the server
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = sent_request(&fake);
    core.cancel_after_read(id, 0, None, 30).expect("cancelled");
    assert_eq!(fake.cancels(), [sid.clone()], "the second round went to the server");
    assert_eq!(row(&core, id).status, 4);
    assert_eq!(fake.by_key(&client_key(&core, id)).unwrap().state, 4, "the server does not make it");

    // the server refuses on that round: its sentence, and nothing changes here
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = sent_request(&fake);
    fake.start(&sid);
    assert_eq!(core.cancel_after_read(id, 0, None, 30).unwrap_err(), "This video is already being made.");
    assert_eq!(row(&core, id).status, 0);
    assert_eq!(fake.cancels(), [sid]);

    // the laptop learned meanwhile that it is being made: refused without asking the server
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = sent_request(&fake);
    fake.start(&sid);
    engine(&core).pull_once().unwrap();
    assert_eq!(core.cancel_after_read(id, 0, None, 30).unwrap_err(), "This video is already being made.");
    assert!(fake.cancels().is_empty());
}

/// Whether the server's copy of request `id` is still to be cancelled (the mark the drain sets when the editor
/// cancelled the request here while it was on its way).
fn cancel_pending(core: &Core, id: i64) -> bool {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT cancel_pending FROM outbox WHERE generation_id = ?1", [id], |r| r.get::<_, bool>(0))?))
        .unwrap()
}

/// `one_request`, cancelled here while its create was on the way (the drain round runs at 20, the press at 21); the
/// network drops before the drain can cancel the server's copy. Returns the server id as well.
fn cancelled_on_the_way_offline(fake: &Arc<FakeRemote>) -> (tempfile::TempDir, Arc<Core>, i64, String) {
    let (dir, core, id) = one_request(fake);
    fake.hold_create_answers(true);
    let drain = {
        let core = core.clone();
        std::thread::spawn(move || engine(&core).drain_once(20))
    };
    assert!(wait_until(Duration::from_secs(10), || fake.sends_of("a cat") == 1), "the request reached the server");
    core.cancel(id, 21).expect("cancelled here");
    // the create's answer was already on its way; the cancel of the server's copy meets no network
    fake.set_offline(true);
    fake.hold_create_answers(false);
    drain.join().expect("the drain thread").expect("the round");
    let sid = server_id_of(&core, id).expect("the server id is recorded");
    (dir, core, id, sid)
}

/// The same laptop after the app was closed and started again: a new Core on the same folder.
fn reopen(dir: &tempfile::TempDir, core: Arc<Core>, fake: &Arc<FakeRemote>) -> Arc<Core> {
    drop(Arc::try_unwrap(core).ok().expect("nothing else holds the old Core"));
    let mut core = Core::open(common::config_in(dir.path()), dir.path().join("dl"), "Tavio Generator").unwrap();
    core.remote = Some(fake.clone());
    Arc::new(core)
}

#[test]
fn a_cancel_the_server_never_hears_of_is_asked_again_until_it_answers() {
    // (this replaced the known gap pinned here before, by the owner's decision: a lost cancel is now sent again)
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = cancelled_on_the_way_offline(&fake);
    assert!(fake.cancels().is_empty(), "the first try never reached the server");
    assert_eq!(fake.by_key(&client_key(&core, id)).expect("the server's row").state, 0, "the server still has it queued");
    assert_eq!(row(&core, id).status, 4, "the tile keeps saying Cancelled");
    assert!(cancel_pending(&core, id), "the cancel is still to be sent");

    // back online, a pull brings the server's queued row: the editor's cancel is the newer intent
    fake.set_offline(false);
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 4, "a pull does not show it queued again");
    // the next try waits like the outbox's tries: 10 s after the first failure (at 20)
    assert_eq!(engine(&core).drain_once(29).unwrap(), DrainReport::default());
    assert!(fake.cancels().is_empty(), "not asked before its time");

    // the second try gets no answer either: one call, and it waits 20 s more
    fake.set_offline(true);
    let calls = fake.calls();
    engine(&core).drain_once(30).unwrap();
    assert_eq!(fake.calls(), calls + 1, "one try");
    assert!(cancel_pending(&core, id));
    assert_eq!(row(&core, id).status, 4);
    fake.set_offline(false);
    engine(&core).drain_once(49).unwrap();
    assert!(fake.cancels().is_empty(), "not asked before its time");

    // the third try is answered: cancelled on the server and here, and nothing is asked again
    engine(&core).drain_once(50).unwrap();
    assert_eq!(fake.cancels(), [sid.clone()]);
    let server = fake.by_key(&client_key(&core, id)).unwrap();
    assert_eq!((server.state, server.error_code.as_deref()), (4, Some("cancelled")), "the server does not make it");
    let r = row(&core, id);
    assert_eq!((r.status, r.error_code.as_deref()), (4, Some("cancelled")));
    assert!(!cancel_pending(&core, id), "the mark is gone");
    engine(&core).drain_once(10_000).unwrap();
    engine(&core).pull_once().unwrap();
    assert_eq!((fake.cancels().len(), row(&core, id).status), (1, 4));
    assert_eq!(fake.created(), 1, "sent once");
}

#[test]
fn a_cancel_still_to_send_survives_a_restart() {
    let fake = FakeRemote::new();
    let (dir, core, id, sid) = cancelled_on_the_way_offline(&fake);
    assert_eq!(row(&core, id).status, 4);
    assert!(cancel_pending(&core, id));

    // the app is closed and started again; the network is back
    let core = reopen(&dir, core, &fake);
    fake.set_offline(false);
    assert_eq!(row(&core, id).status, 4);
    assert!(cancel_pending(&core, id), "the mark is in the local database");
    // the first round of the new start: the pull keeps it cancelled, the drain sends the cancel
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 4);
    engine(&core).drain_once(30).unwrap();
    assert_eq!(fake.cancels(), [sid]);
    assert_eq!(fake.by_key(&client_key(&core, id)).unwrap().state, 4, "the server does not make it");
    assert_eq!(row(&core, id).status, 4);
    assert!(!cancel_pending(&core, id));
}

#[test]
fn a_cancel_the_server_refuses_leaves_the_tile_with_the_server() {
    // the server took it into the making before the cancel got through: the row follows the server
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = cancelled_on_the_way_offline(&fake);
    fake.set_offline(false);
    fake.start(&sid);
    engine(&core).drain_once(30).unwrap();
    assert_eq!(fake.cancels(), [sid.clone()]);
    assert!(!cancel_pending(&core, id), "the server answered: the mark is gone");
    assert_eq!(row(&core, id).status, 1, "being made, as the server says");
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 1, "the server's rows win again");
    engine(&core).drain_once(10_000).unwrap();
    assert_eq!(fake.cancels().len(), 1, "not asked again");

    // a pull that brings the running row first: shown at once (it is not queued), and the refusal clears the mark
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = cancelled_on_the_way_offline(&fake);
    fake.set_offline(false);
    fake.start(&sid);
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 1);
    engine(&core).drain_once(30).unwrap();
    assert!(!cancel_pending(&core, id));
    assert_eq!(row(&core, id).status, 1);
}

#[test]
fn a_try_without_a_clear_answer_is_asked_again_and_cancelled_already_ends_it() {
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = cancelled_on_the_way_offline(&fake);
    fake.set_offline(false);
    // server trouble (a 5xx) is no answer about the cancel
    fake.answer_500_to_cancels(true);
    engine(&core).drain_once(30).unwrap();
    assert_eq!((row(&core, id).status, cancel_pending(&core, id)), (4, true));
    fake.answer_500_to_cancels(false);
    // the next try reaches the server and cancels it, but its answer is lost on the way back
    fake.lose_next_cancel_answer();
    engine(&core).drain_once(50).unwrap();
    assert_eq!(fake.by_key(&client_key(&core, id)).unwrap().state, 4, "the server cancelled it");
    assert!(cancel_pending(&core, id), "the laptop did not hear it");
    // the try after that is told it is cancelled already (409, state cancelled): the answer it waited for
    engine(&core).drain_once(90).unwrap();
    assert_eq!(fake.cancels(), [sid.clone(), sid.clone(), sid]);
    assert!(!cancel_pending(&core, id));
    assert_eq!(row(&core, id).status, 4);
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 4);
}

#[test]
fn a_cancel_the_server_does_not_know_ends_and_the_pull_has_the_last_word() {
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = cancelled_on_the_way_offline(&fake);
    fake.set_offline(false);
    fake.refuse_cancel(404, "not_found", "That does not exist.");
    engine(&core).drain_once(30).unwrap();
    assert_eq!(fake.cancels(), [sid]);
    assert!(!cancel_pending(&core, id), "the server answered: the mark is gone");
    assert_eq!(row(&core, id).status, 4, "nothing new from the server yet");
    // with the mark gone the server's rows win again, as before the cancel
    engine(&core).pull_once().unwrap();
    assert_eq!(row(&core, id).status, 0);
    engine(&core).drain_once(10_000).unwrap();
    assert_eq!(fake.cancels().len(), 1, "not asked again");
}

#[test]
fn a_press_the_server_already_carried_out_is_cancelled() {
    // an earlier press reached the server, but its answer was lost: the next press is told "cancelled" in a 409
    let fake = FakeRemote::new();
    let (_d, core, id, sid) = sent_request(&fake);
    fake.lose_next_cancel_answer();
    assert_eq!(core.cancel(id, 30).unwrap_err(), OFFLINE);
    assert_eq!(row(&core, id).status, 0, "nothing changed here");
    assert_eq!(fake.by_key(&client_key(&core, id)).unwrap().state, 4, "the server cancelled it");
    core.cancel(id, 31).expect("cancelled");
    assert_eq!(row(&core, id).status, 4);
    assert_eq!(fake.cancels(), [sid.clone(), sid]);
}
