//! Key, credit and switch trouble makes a job wait instead of failing (3b Task 11): a refused key, no credit or an
//! account that is switched off never spends an attempt; the request waits `ops_retry` between tries until `ops_wait`
//! has passed since the server took it in; the account notes the fault, and the next call that works clears it.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use takes_providers::{Poll, ProviderError};
use takes_server::{admin, worker};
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

/// One worker step on the row `id`, claimed as soon as it is due (no workers run in these tests unless started).
async fn step(t: &TestApp, id: &str) {
    let c = t.claim_row(id).await;
    worker::step(&t.state, c).await.expect("the step");
}

/// The account's last fault and when it was noted.
async fn fault_of(t: &TestApp, account: Uuid) -> (Option<String>, Option<f64>) {
    sqlx::query_as("SELECT last_fault, extract(epoch FROM last_fault_at)::float8 FROM provider_accounts WHERE id = $1")
        .bind(account)
        .fetch_one(&t.db)
        .await
        .expect("the account")
}

async fn fault(t: &TestApp, account: Uuid) -> Option<String> {
    fault_of(t, account).await.0
}

/// Seconds until the row is due again, by the database's clock.
async fn due_in(t: &TestApp, id: &str) -> f64 {
    sqlx::query_scalar("SELECT extract(epoch FROM run_after - now())::float8 FROM generations WHERE id = $1::uuid").bind(id).fetch_one(&t.db).await.unwrap()
}

/// The ledger rows of a generation, in order: (kind, amount, detail).
async fn ledger_of(t: &TestApp, id: &str) -> Vec<(String, f64, Value)> {
    sqlx::query_as("SELECT kind, amount_usd::float8, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id").bind(id).fetch_all(&t.db).await.unwrap()
}

fn kinds(rows: &[(String, f64, Value)]) -> Vec<(&str, f64)> {
    rows.iter().map(|(k, a, _)| (k.as_str(), *a)).collect()
}

/// (state, attempt, error code) of the row.
async fn where_is(t: &TestApp, id: &str) -> (Option<i64>, Option<i64>, Option<String>) {
    let row = t.row(id).await;
    (row["state"].as_i64(), row["attempt"].as_i64(), row["error_code"].as_str().map(str::to_string))
}

#[tokio::test]
async fn a_bad_key_makes_jobs_wait_and_a_good_one_releases_them() {
    // more refusals than max_attempts (8): none of them spends an attempt, none fails the request
    let t = app_with(|c| c.ops_wait = Duration::from_secs(300)).await;
    let fake = Arc::new(FakeProvider::failing_first(vec![ProviderError::Auth; 12]));
    let account = t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    let mut noted_at = None;
    for n in 1..=12u64 {
        step(&t, &id).await;
        assert_eq!(where_is(&t, &id).await, (Some(0), Some(0), None), "after {n} refusals");
        assert_eq!(fake.submits(), n);
        let (words, at) = fault_of(&t, account).await;
        assert_eq!(words.as_deref(), Some("key refused"), "after {n} refusals");
        // only a change is written: the time stays the first refusal's
        assert!(at.is_some());
        assert_eq!(*noted_at.get_or_insert(at), at, "after {n} refusals");
        // tried again `ops_retry` (50 ms) later: no backoff
        let wait = due_in(&t, &id).await;
        assert!(wait <= 0.05 + 0.01, "after {n} refusals it waits {wait} s");
    }
    assert_eq!(t.row(&id).await["held_usd"].as_f64(), Some(0.45), "the hold stays while it waits");
    // the provider takes the 13th: the request is sent, and the account's fault is cleared
    step(&t, &id).await;
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["attempt"].as_i64(), row["provider_task_id"].as_str()), (Some(1), Some(0), Some("fake_13")), "{row}");
    assert_eq!(fault_of(&t, account).await, (None, None));
}

#[tokio::test]
async fn no_credit_waits_and_then_fails_as_busy() {
    // ops_wait 2 s; nothing else can take it. Every try is a create and takes one of the account's 20 submits per 10 s:
    // tries 600 ms apart stay inside that throttle (at most 2 per second), which would otherwise hold the request back
    let mut t = app_with(|c| c.ops_retry = Duration::from_millis(600)).await;
    let fake = Arc::new(FakeProvider::failing(ProviderError::NoCredit));
    let account = t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_busy"), Some("busy")), "{row}");
    assert_eq!(row["attempt"].as_i64(), Some(0), "no attempt was spent: {row}");
    assert!(fake.submits() >= 2, "it was tried again while it waited ({} submits)", fake.submits());
    // it failed about when the ops wait had passed since the server took it in (the database's clock)
    let waited: f64 = sqlx::query_scalar("SELECT extract(epoch FROM finished_at - received_at)::float8 FROM generations WHERE id = $1::uuid")
        .bind(&id)
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert!((2.0..10.0).contains(&waited), "it failed after {waited} s");
    // the hold is released and the account says why
    let rows = ledger_of(&t, &id).await;
    assert_eq!(kinds(&rows), [("hold", 0.45), ("release", 0.45)]);
    assert_eq!(rows[1].2, json!({"why": "failed"}));
    assert_eq!(fault(&t, account).await.as_deref(), Some("no credit"));
}

#[tokio::test]
async fn a_finished_video_is_downloaded_after_the_key_is_fixed() {
    let t = app_with(|c| c.ops_wait = Duration::from_secs(300)).await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video.clone()]).fetch_failing_first_with(15, ProviderError::Auth));
    let account = t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    step(&t, &id).await; // sent
    step(&t, &id).await; // the provider finished it and charged: settled, downloading
    assert_eq!(where_is(&t, &id).await, (Some(6), Some(0), None));
    for n in 1..=15u64 {
        step(&t, &id).await;
        assert_eq!(where_is(&t, &id).await, (Some(6), Some(0), None), "after {n} refused downloads");
        assert_eq!(fake.fetches(), n);
        assert_eq!(fault(&t, account).await.as_deref(), Some("key refused"), "after {n} refused downloads");
        let wait = due_in(&t, &id).await;
        assert!(wait <= 0.05 + 0.01, "after {n} refused downloads it waits {wait} s");
    }
    // the key works again: the paid video is fetched, the fault cleared, the video finished
    step(&t, &id).await;
    assert_eq!(where_is(&t, &id).await, (Some(7), Some(0), None));
    assert_eq!(fault(&t, account).await, None);
    step(&t, &id).await;
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["error_code"].as_str()), (Some(2), None), "{row}");
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), id.parse().unwrap())).unwrap(), video);
    // settled once, at the provider's charge
    assert_eq!(kinds(&ledger_of(&t, &id).await), [("hold", 0.45), ("release", 0.45), ("settle", 0.3)]);
}

#[tokio::test]
async fn a_key_that_is_never_fixed_ends_the_download_as_unreadable() {
    let mut t = app_with(|c| {
        c.job_timeout = Duration::from_secs(1);
        c.ops_wait = Duration::from_secs(2);
    })
    .await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video]).fetch_failing_first_with(u64::MAX, ProviderError::Auth));
    let account = t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{row}");
    assert_eq!(row["attempt"].as_i64(), Some(0), "{row}");
    assert!(fake.fetches() >= 2, "the download was tried again while it waited ({} fetches)", fake.fetches());
    // the time-out plus the ops wait, counted from the submit (the database's clock)
    let waited: f64 = sqlx::query_scalar("SELECT extract(epoch FROM finished_at - submitted_at)::float8 FROM generations WHERE id = $1::uuid")
        .bind(&id)
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert!(waited >= 3.0, "it gave up after {waited} s");
    // the video was paid for: the settle stays, and there is only one
    let rows = ledger_of(&t, &id).await;
    assert_eq!(kinds(&rows), [("hold", 0.45), ("release", 0.45), ("settle", 0.3)]);
    assert_eq!(rows[1].2, json!({"why": "settled"}));
    assert_eq!(fault(&t, account).await.as_deref(), Some("key refused"));
    assert!(!worker::original_path(t.media.path(), id.parse().unwrap()).exists());
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
}

#[tokio::test]
async fn a_fault_is_noted_and_cleared_by_the_next_call_that_works() {
    // the job never times out here: every poll answer is the provider's, in order
    let t = app_with(|c| {
        c.ops_wait = Duration::from_secs(300);
        c.job_timeout = Duration::from_secs(300);
    })
    .await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![
                Err(ProviderError::Auth),
                Err(ProviderError::Auth),
                Err(ProviderError::NoCredit),
                Err(ProviderError::Network("cut off".into())),
                Ok(Poll::Running { progress: None }),
                Err(ProviderError::Auth),
                Ok(FakeProvider::succeeded(1)),
            ])
            .with_outputs(vec![video]),
    );
    let account = t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    step(&t, &id).await;
    assert_eq!((where_is(&t, &id).await, fault(&t, account).await), ((Some(1), Some(0), None), None));
    // a refused key while the provider makes the video: noted, polled again, no attempt spent
    step(&t, &id).await;
    let (words, first_at) = fault_of(&t, account).await;
    assert_eq!((where_is(&t, &id).await, words.as_deref()), ((Some(1), Some(0), None), Some("key refused")));
    // the same fault again changes nothing, not even its time
    step(&t, &id).await;
    assert_eq!(fault_of(&t, account).await, (Some("key refused".to_string()), first_at));
    // another fault replaces it
    step(&t, &id).await;
    assert_eq!(fault(&t, account).await.as_deref(), Some("no credit"));
    // a failure that says nothing about the account leaves it as it is
    step(&t, &id).await;
    assert_eq!(fault(&t, account).await.as_deref(), Some("no credit"));
    // the next call that works clears it
    step(&t, &id).await;
    assert_eq!(fault_of(&t, account).await, (None, None));
    assert_eq!(where_is(&t, &id).await, (Some(1), Some(0), None));
    step(&t, &id).await;
    assert_eq!(fault(&t, account).await.as_deref(), Some("key refused"));
    step(&t, &id).await;
    assert_eq!(fault(&t, account).await, None);
    assert_eq!(where_is(&t, &id).await, (Some(6), Some(0), None));
}

#[tokio::test]
async fn a_queued_row_on_a_switched_off_account_waits_without_using_up_an_attempt() {
    {
        let t = app_with(|c| c.ops_wait = Duration::from_secs(300)).await;
        let fake = Arc::new(FakeProvider::new());
        let account = t.route_to(fake.clone()).await;
        let label = t.label_of(account).await;
        let (a, p) = editor_with_project(&t).await;
        let id = queued(&t, &a, &p, "a cat").await;
        admin::enable_account(&t.db, &label, false).await.unwrap();
        // more tries than max_attempts: it stays queued, sends nothing, and a manager's switch is not a fault
        for n in 1..=10 {
            step(&t, &id).await;
            assert_eq!(where_is(&t, &id).await, (Some(0), Some(0), None), "after {n} tries");
            assert!(due_in(&t, &id).await <= 0.06, "after {n} tries");
        }
        assert_eq!(fake.submits(), 0);
        assert_eq!(fault(&t, account).await, None);
        assert_eq!(t.row(&id).await["held_usd"].as_f64(), Some(0.45), "the hold stays while it waits");
        // switched on again: it goes out
        admin::enable_account(&t.db, &label, true).await.unwrap();
        step(&t, &id).await;
        assert_eq!(where_is(&t, &id).await, (Some(1), Some(0), None));
        assert_eq!(fake.submits(), 1);
    }
    // never switched on again: once the ops wait has passed it fails as busy, without ever being sent
    {
        let t = app_with(|c| c.ops_wait = Duration::from_secs(1)).await;
        let fake = Arc::new(FakeProvider::new());
        let account = t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        let id = queued(&t, &a, &p, "a cat").await;
        admin::enable_account(&t.db, &t.label_of(account).await, false).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while t.row(&id).await["state"].as_i64() == Some(0) {
            assert!(Instant::now() < deadline, "it never gave up: {}", t.row(&id).await);
            step(&t, &id).await;
        }
        let row = t.row(&id).await;
        assert_eq!((row["state"].as_i64(), row["error_code"].as_str(), row["error_reason"].as_str()), (Some(3), Some("provider_busy"), Some("busy")), "{row}");
        assert_eq!(row["attempt"].as_i64(), Some(0), "{row}");
        let waited: f64 = sqlx::query_scalar("SELECT extract(epoch FROM finished_at - received_at)::float8 FROM generations WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&t.db)
            .await
            .unwrap();
        assert!(waited >= 1.0, "it failed after {waited} s");
        assert_eq!(fake.submits(), 0);
        assert_eq!(kinds(&ledger_of(&t, &id).await), [("hold", 0.45), ("release", 0.45)]);
    }
}
