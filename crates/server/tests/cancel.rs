//! The editor's Cancel, `POST /v1/generations/{id}/cancel`: only the owner's own request, only while it is queued
//! (state 0). The request becomes cancelled and its hold is released in one transaction, the audit log gets
//! `generation_cancelled`, and a worker that had already claimed the row can no longer send it.

mod common;

use std::sync::Arc;

use common::*;
use sqlx::PgPool;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::worker;
use uuid::Uuid;

const NOT_CANCELLABLE: &str = "This video is already being made.";

async fn cancel(t: &TestApp, user: &TestUser, id: &str) -> (StatusCode, Value) {
    t.post(Some(&user.token), &format!("/v1/generations/{id}/cancel"), json!({})).await
}

/// A routed server (workers off), an editor and a project of theirs.
async fn ready() -> (TestApp, Arc<FakeProvider>, TestUser, String) {
    let t = app().await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let ann = t.editor("ann").await;
    let p = t.project(&ann, "Drops").await;
    (t, fake, ann, p)
}

async fn submitted(t: &TestApp, user: &TestUser, project: &str, prompt: &str) -> Value {
    let (s, g) = t.submit(user, project, prompt).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    g
}

fn id_of(g: &Value) -> String {
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

/// The ledger rows of a generation, in order: (kind, amount, detail).
async fn ledger_of(db: &PgPool, id: &str) -> Vec<(String, f64, Value)> {
    sqlx::query_as("SELECT kind, amount_usd::float8, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id")
        .bind(id)
        .fetch_all(db)
        .await
        .unwrap()
}

async fn count(db: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
}

fn released(why: &str) -> Vec<(String, f64, Value)> {
    vec![("hold".to_string(), 0.45, json!({})), ("release".to_string(), 0.45, json!({"why": why}))]
}

#[tokio::test]
async fn only_the_owner_cancels_their_own_request() {
    let (t, _fake, ann, p) = ready().await;
    let bob = t.editor("bob").await;
    admin::add_member(&t.db, p.parse().unwrap(), &bob.email).await.unwrap();
    let boss = t.user("boss", Role::Manager).await;
    let g = submitted(&t, &ann, &p, "a cat").await;
    let (id, short) = (id_of(&g), g["short_id"].as_str().unwrap().to_string());

    // anyone else's request is the same 404 as none: another editor of the project, a manager
    for (who, target) in [(&bob, &id), (&bob, &short), (&boss, &id)] {
        let (s, body) = cancel(&t, who, target).await;
        assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")), "{body}");
    }
    for nothing in [Uuid::new_v4().to_string(), "gzzzz".to_string()] {
        assert_eq!(cancel(&t, &ann, &nothing).await.0, StatusCode::NOT_FOUND);
    }
    let row = t.row(&id).await;
    assert_eq!((&row["state"], row["held_usd"].as_f64()), (&json!(0), Some(0.45)), "untouched: {row}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_cancelled'").await, 0);

    // the owner cancels it by its short id and gets the row back, with nothing of the provider or the money in it
    let (s, view) = cancel(&t, &ann, &short).await;
    assert_eq!(s, StatusCode::OK, "{view}");
    assert_eq!((view["id"].as_str(), &view["state"], &view["error_code"], &view["error_reason"]), (Some(id.as_str()), &json!(4), &json!("cancelled"), &json!("cancelled")));
    for key in all_keys(&view) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "the key {key} contains {bad}: {view}");
        }
    }
    assert!(!view.to_string().contains("0.45") && !view.to_string().contains("held"), "{view}");
}

#[tokio::test]
async fn the_cancel_is_written_in_the_audit_log() {
    let (t, _fake, ann, p) = ready().await;
    let id = id_of(&submitted(&t, &ann, &p, "a cat").await);
    assert_eq!(cancel(&t, &ann, &id).await.0, StatusCode::OK);
    let audit: Vec<(Option<Uuid>, String, String, Value)> =
        sqlx::query_as("SELECT user_id, actor, subject, detail FROM audit_log WHERE action = 'generation_cancelled'").fetch_all(&t.db).await.unwrap();
    assert_eq!(audit, [(Some(ann.id), "human".to_string(), id.clone(), json!({}))]);
}

#[tokio::test]
async fn only_a_queued_request_can_be_cancelled() {
    let (t, _fake, ann, p) = ready().await;
    for (state, name) in [(1i16, "running"), (5, "submitting"), (6, "downloading"), (7, "processing"), (2, "done"), (3, "failed")] {
        let id = id_of(&submitted(&t, &ann, &p, &format!("a cat in state {state}")).await);
        sqlx::query("UPDATE generations SET state = $2 WHERE id = $1::uuid").bind(&id).bind(state).execute(&t.db).await.unwrap();
        let ledger_before = count(&t.db, "SELECT count(*) FROM usage_ledger").await;
        let (s, body) = cancel(&t, &ann, &id).await;
        assert_eq!(s, StatusCode::CONFLICT, "state {state}: {body}");
        assert_eq!(body["error"], json!({"code": "not_cancellable", "message": NOT_CANCELLABLE, "state": name}), "state {state}");
        let row = t.row(&id).await;
        assert_eq!((&row["state"], row["held_usd"].as_f64(), &row["error_code"]), (&json!(state), Some(0.45), &Value::Null), "state {state}: {row}");
        assert_eq!(count(&t.db, "SELECT count(*) FROM usage_ledger").await, ledger_before, "state {state}: nothing written");
    }
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_cancelled'").await, 0);

    // cancelling twice: the second answer is a refusal and the hold is not released again
    let id = id_of(&submitted(&t, &ann, &p, "a dog").await);
    assert_eq!(cancel(&t, &ann, &id).await.0, StatusCode::OK);
    let (s, body) = cancel(&t, &ann, &id).await;
    assert_eq!((s, &body["error"]), (StatusCode::CONFLICT, &json!({"code": "not_cancellable", "message": NOT_CANCELLABLE, "state": "cancelled"})));
    assert_eq!(ledger_of(&t.db, &id).await, released("cancelled"));
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_cancelled'").await, 1);
}

#[tokio::test]
async fn the_cancel_and_the_hold_release_are_one_transaction() {
    let (t, _fake, ann, p) = ready().await;
    let id = id_of(&submitted(&t, &ann, &p, "a cat").await);
    assert_eq!(cancel(&t, &ann, &id).await.0, StatusCode::OK);
    let row = t.row(&id).await;
    assert!(row["held_usd"].is_null() && row["finished_at"].is_string() && row["lease_token"].is_null(), "{row}");
    assert_eq!(ledger_of(&t.db, &id).await, released("cancelled"));
    let closes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM usage_ledger r JOIN usage_ledger h ON h.id = r.hold_id
          WHERE r.generation_id = $1::uuid AND r.kind = 'release' AND h.kind = 'hold' AND h.generation_id = r.generation_id",
    )
    .bind(&id)
    .fetch_one(&t.db)
    .await
    .unwrap();
    assert_eq!(closes, 1, "the release names the hold it closes");

    // a release that cannot be written takes the state change back with it: nothing is half done
    let other = id_of(&submitted(&t, &ann, &p, "a dog").await);
    sqlx::query(
        "CREATE FUNCTION no_release() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN IF NEW.kind = 'release' THEN RAISE EXCEPTION 'no release in this test'; END IF; RETURN NEW; END $$",
    )
    .execute(&t.db)
    .await
    .unwrap();
    sqlx::query("CREATE TRIGGER no_release BEFORE INSERT ON usage_ledger FOR EACH ROW EXECUTE FUNCTION no_release()").execute(&t.db).await.unwrap();
    let (s, body) = cancel(&t, &ann, &other).await;
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    let row = t.row(&other).await;
    assert_eq!((&row["state"], row["held_usd"].as_f64(), &row["error_code"]), (&json!(0), Some(0.45), &Value::Null), "{row}");
    assert_eq!(ledger_of(&t.db, &other).await, vec![("hold".to_string(), 0.45, json!({}))]);
    sqlx::query("DROP TRIGGER no_release ON usage_ledger").execute(&t.db).await.unwrap();
    assert_eq!(cancel(&t, &ann, &other).await.0, StatusCode::OK);
    assert_eq!(ledger_of(&t.db, &other).await, released("cancelled"));
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_cancelled'").await, 2);
}

#[tokio::test]
async fn a_worker_that_already_claimed_the_row_never_sends_it() {
    let (t, fake, ann, p) = ready().await;
    let text = id_of(&submitted(&t, &ann, &p, "a cat").await);
    let picture = t.upload_ref(&ann.token, &png(64, 64), "png").await;
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5",
        "mode": "frames", "prompt": "she turns", "params": {"duration": 5, "resolution": "480p"}, "refs": [{"role": "start", "hash": picture, "name": "Start"}]});
    let (s, g) = t.submit_body(&ann, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let framed = id_of(&g);

    for id in [&text, &framed] {
        // a worker has just claimed the row when the editor presses Cancel
        let claimed = t.claim_row(id).await;
        let (s, view) = cancel(&t, &ann, id).await;
        assert_eq!((s, &view["state"]), (StatusCode::OK, &json!(4)), "{view}");
        // its leased write to state 5 changes nothing, so it stops before the create
        let step = worker::step(&t.state, claimed).await;
        assert!(step.is_err(), "the worker lost the row: {step:?}");
        let row = t.row(id).await;
        assert_eq!((&row["state"], &row["provider_task_id"], &row["submitted_at"]), (&json!(4), &Value::Null, &Value::Null), "{row}");
        assert_eq!(ledger_of(&t.db, id).await, released("cancelled"));
    }
    assert_eq!(fake.submits(), 0, "the provider never got a create");
}
