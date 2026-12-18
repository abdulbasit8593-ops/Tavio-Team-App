mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use sqlx::PgPool;
use takes_providers::{OutFile, OutKind, Poll, ProviderError};
use takes_server::budgets::{self, Spend};
use takes_server::queue;
use uuid::Uuid;

async fn editor_with_project(t: &TestApp) -> (TestUser, String) {
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    (a, p)
}

async fn queued(t: &TestApp, user: &TestUser, project: &str, prompt: &str) -> String {
    let (s, g) = t.submit(user, project, prompt).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

fn uuid(id: &str) -> Uuid {
    id.parse().expect("a generation id")
}

/// The ledger rows of a generation, in order: (kind, amount, detail).
async fn rows_of(db: &PgPool, id: &str) -> Vec<(String, f64, Value)> {
    sqlx::query_as("SELECT kind, amount_usd::float8, detail FROM usage_ledger WHERE generation_id = $1 ORDER BY id")
        .bind(uuid(id))
        .fetch_all(db)
        .await
        .unwrap()
}

fn kinds(rows: &[(String, f64, Value)]) -> Vec<(&str, f64)> {
    rows.iter().map(|(k, a, _)| (k.as_str(), *a)).collect()
}

async fn all_ledger_rows(db: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM usage_ledger").fetch_one(db).await.unwrap()
}

/// A succeeded poll for one video with this reported charge.
fn succeeded_at(cost_usd: Option<f64>) -> Poll {
    Poll::Succeeded { files: vec![OutFile { kind: OutKind::Video, url: "http://fake.invalid/result/0".to_string() }], cost_usd }
}

const NOTHING: Spend = Spend { day_usd: 0.0, month_usd: 0.0, held_usd: 0.0 };

#[tokio::test]
async fn a_finished_video_is_settled_at_the_reported_charge() {
    let mut t = app().await;
    t.with_standin(50).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert!(row["held_usd"].is_null(), "{row}");
    let rows = rows_of(&t.db, &id).await;
    assert_eq!(kinds(&rows), [("hold", 0.45), ("release", 0.45), ("settle", 0.45)]);
    assert_eq!(rows[1].2, json!({"why": "settled"}));
    assert_eq!(rows[2].2, json!({}), "a reported charge is not an estimate");
    assert_eq!(budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap(), Spend { day_usd: 0.45, month_usd: 0.45, held_usd: 0.0 });
    // the settle came with the success, before the download: the editor's views never carry any of it
    let (_, feed) = t.get(Some(&a.token), "/v1/changes?after=0").await;
    assert!(!feed.to_string().contains("0.45") && !feed.to_string().contains("settle"), "{feed}");
}

#[tokio::test]
async fn a_success_without_a_reported_charge_settles_the_hold() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 720, 1280, false).await;
    let fake = Arc::new(FakeProvider::new().polling(vec![Ok(succeeded_at(None))]).with_outputs(vec![video]));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&id, 2, Duration::from_secs(30)).await;
    let rows = rows_of(&t.db, &id).await;
    assert_eq!(kinds(&rows), [("hold", 0.45), ("release", 0.45), ("settle", 0.45)]);
    assert_eq!(rows[2].2, json!({"estimated": true}));
    assert_eq!(budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap().day_usd, 0.45);
}

#[tokio::test]
async fn a_charge_above_the_hold_is_recorded_and_audited() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 720, 1280, false).await;
    let fake = Arc::new(FakeProvider::new().polling(vec![Ok(succeeded_at(Some(0.80)))]).with_outputs(vec![video]));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!(kinds(&rows_of(&t.db, &id).await), [("hold", 0.45), ("release", 0.45), ("settle", 0.80)]);
    let audit: Vec<(String, Value)> = sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = 'settle_over_hold'").fetch_all(&t.db).await.unwrap();
    assert_eq!(audit, [(id.clone(), json!({"hold": 0.45, "charge": 0.80}))]);
    // the caps count what was really spent
    assert_eq!(budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap(), Spend { day_usd: 0.80, month_usd: 0.80, held_usd: 0.0 });
}

#[tokio::test]
async fn a_refused_or_failed_request_is_released_and_spends_nothing() {
    // refused by the provider while it ran
    {
        let mut t = app().await;
        t.with_standin(300).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat #fail").await;
        let row = t.wait_state(&id, 3, Duration::from_secs(15)).await;
        assert!(row["held_usd"].is_null(), "{row}");
        let rows = rows_of(&t.db, &id).await;
        assert_eq!(kinds(&rows), [("hold", 0.45), ("release", 0.45)]);
        assert_eq!(rows[1].2, json!({"why": "failed"}));
        assert_eq!(budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap(), NOTHING);
    }
    // a submit the provider refused as invalid input
    {
        let mut t = app().await;
        let fake = Arc::new(FakeProvider::failing(ProviderError::Invalid("the prompt is empty".into())));
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat").await;
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!(row["error_code"].as_str(), Some("invalid_input"), "{row}");
        assert_eq!(kinds(&rows_of(&t.db, &id).await), [("hold", 0.45), ("release", 0.45)]);
        assert_eq!(budgets::spend_of(&t.db, None, "UTC").await.unwrap(), NOTHING);
    }
    // a job that never ends
    {
        let mut t = app_with(|c| c.job_timeout = Duration::from_secs(1)).await;
        t.with_standin(600).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat #timeout").await;
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!(row["error_code"].as_str(), Some("timeout"), "{row}");
        assert_eq!(kinds(&rows_of(&t.db, &id).await), [("hold", 0.45), ("release", 0.45)]);
        assert_eq!(budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap(), NOTHING);
    }
}

#[tokio::test]
async fn a_paid_video_that_cannot_be_read_stays_settled() {
    let mut t = app().await;
    t.with_standin(50).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat #garbage").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(30)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{row}");
    let rows = rows_of(&t.db, &id).await;
    // one release only: the one that came with the settle
    assert_eq!(kinds(&rows), [("hold", 0.45), ("release", 0.45), ("settle", 0.45)]);
    assert_eq!(rows[1].2, json!({"why": "settled"}));
    assert_eq!(budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap().day_usd, 0.45);
}

#[tokio::test]
async fn a_charge_recorded_before_a_failure_is_settled_not_released() {
    // a row the provider charged for whose hold is still open (a stop between the two writes of an older server):
    // failing it settles the charge, it never releases the hold as if nothing was spent (ruling Q5)
    let t = app().await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    let c = t.claim_row(&id).await;
    sqlx::query("UPDATE generations SET state = 6, provider_cost_usd = 0.40 WHERE id = $1").bind(c.id).execute(&t.db).await.unwrap();
    assert!(queue::fail(&t.state.db, &c.lease(), "bad_output", "unreadable", "not a video").await.unwrap());
    let rows = rows_of(&t.db, &id).await;
    assert_eq!(kinds(&rows), [("hold", 0.45), ("release", 0.45), ("settle", 0.40)]);
    assert_eq!(rows[1].2, json!({"why": "settled"}));
    assert_eq!(budgets::spend_of(&t.db, Some(a.id), "UTC").await.unwrap(), Spend { day_usd: 0.40, month_usd: 0.40, held_usd: 0.0 });
}

#[tokio::test]
async fn the_hold_is_the_ceiling_sent_to_the_provider() {
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::new());
    let account = t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let first = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&first, 1, Duration::from_secs(10)).await;
    sqlx::query("UPDATE provider_accounts SET options = '{\"hold_margin\": 1.45}' WHERE id = $1").bind(account).execute(&t.db).await.unwrap();
    let second = queued(&t, &a, &p, "a dog").await;
    t.wait_state(&second, 1, Duration::from_secs(10)).await;
    let ceilings: Vec<(String, Option<f64>)> = fake.jobs().into_iter().map(|j| (j.prompt, j.max_cost_usd)).collect();
    assert_eq!(ceilings, [("a cat".to_string(), Some(0.45)), ("a dog".to_string(), Some(0.6525))]);
}

#[tokio::test]
async fn a_row_without_a_hold_is_sent_without_a_ceiling() {
    // phase 3a's rows were taken in before the ledger existed
    let t = app().await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "an old one").await;
    let mut tx = t.db.begin().await.unwrap();
    assert!(takes_server::ledger::release(&mut tx, uuid(&id), "test").await.unwrap());
    tx.commit().await.unwrap();
    let c = t.claim_row(&id).await;
    takes_server::worker::step(&t.state, c).await.unwrap();
    let jobs = fake.jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].max_cost_usd, None);
}

#[tokio::test]
async fn each_phase_has_its_own_retry_budget() {
    // busy six times at the provider, then taken; the download cut off seven times, then fine: 13 failures, 8 tries
    // per phase
    let mut t = app().await;
    let busy = || ProviderError::Busy { retry_after: Some(Duration::from_millis(10)) };
    let video = tiny_mp4_bytes(1, 720, 1280, false).await;
    let fake = Arc::new(
        FakeProvider::failing_first((0..6).map(|_| busy()).collect())
            .finishing_with(vec![video])
            .fetch_failing_first_with(7, busy()),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!(fake.submits(), 7);
    assert_eq!(fake.fetches(), 8);
    assert_eq!(row["attempt"].as_i64(), Some(0), "{row}");
}

#[tokio::test]
async fn save_task_succeeded_and_downloaded_each_start_a_fresh_retry_budget() {
    let t = app().await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    let attempt = |n: i32| {
        let db = t.db.clone();
        let id = uuid(&id);
        async move { sqlx::query("UPDATE generations SET attempt = $2 WHERE id = $1").bind(id).bind(n).execute(&db).await.unwrap() }
    };
    let attempt_now = || async { t.row(&id).await["attempt"].as_i64() };

    attempt(6).await;
    let c = t.claim_row(&id).await;
    assert!(queue::save_task(&t.state.db, &c.lease(), "task-1", Duration::ZERO).await.unwrap());
    assert_eq!(attempt_now().await, Some(0));

    attempt(5).await;
    let c = t.claim_row(&id).await;
    assert!(queue::succeeded(&t.state.db, &c.lease(), &[], Some(0.45)).await.unwrap());
    assert_eq!(attempt_now().await, Some(0));

    attempt(4).await;
    let c = t.claim_row(&id).await;
    assert!(queue::downloaded(&t.state.db, &c.lease()).await.unwrap());
    assert_eq!(attempt_now().await, Some(0));

    // a busy answer still spends one
    let c = t.claim_row(&id).await;
    assert!(queue::retry_later(&t.state.db, &c.lease(), Duration::ZERO).await.unwrap());
    assert_eq!(attempt_now().await, Some(1));
}

#[tokio::test]
async fn a_worker_that_lost_its_lease_writes_no_ledger_row() {
    let t = app_with(|c| c.lease = Duration::from_millis(300)).await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    let first = t.claim_row(&id).await;
    tokio::time::sleep(Duration::from_millis(450)).await;
    let second = t.claim_row(&id).await;
    assert_ne!(first.token, second.token);
    let before = all_ledger_rows(&t.db).await;
    assert!(!queue::fail(&t.state.db, &first.lease(), "provider_error", "error", "x").await.unwrap());
    assert!(!queue::succeeded(&t.state.db, &first.lease(), &[], Some(0.45)).await.unwrap());
    assert_eq!(all_ledger_rows(&t.db).await, before);
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["held_usd"].as_f64()), (Some(0), Some(0.45)), "{row}");
    // the holder of the lease closes it, once
    assert!(queue::fail(&t.state.db, &second.lease(), "provider_error", "error", "x").await.unwrap());
    assert!(!queue::fail(&t.state.db, &second.lease(), "provider_error", "error", "x").await.unwrap(), "the lease is gone with the fail");
    assert_eq!(kinds(&rows_of(&t.db, &id).await), [("hold", 0.45), ("release", 0.45)]);
}
