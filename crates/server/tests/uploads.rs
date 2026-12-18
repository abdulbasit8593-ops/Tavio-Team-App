mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use takes_providers::ProviderError;
use uuid::Uuid;

async fn editor_with_project(t: &TestApp) -> (TestUser, String) {
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    (a, p)
}

fn id_of(g: &Value) -> String {
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

/// A frames request whose start picture is `hash`, under a fresh client key; returns the generation id.
async fn with_picture(t: &TestApp, user: &TestUser, project: &str, hash: &str, prompt: &str) -> String {
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": project, "created_at": now_ms(), "model": "seedance-2.5",
        "mode": "frames", "prompt": prompt, "params": {"duration": 5, "resolution": "480p"}, "refs": [{"role": "start", "hash": hash, "name": "Start"}]});
    let (s, g) = t.submit_body(user, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    id_of(&g)
}

/// Every `provider_uploads` row: (account, url, seconds until it expires).
async fn upload_rows(t: &TestApp) -> Vec<(Uuid, String, f64)> {
    sqlx::query_as("SELECT provider_account_id, url, extract(epoch FROM expires_at - now())::float8 FROM provider_uploads ORDER BY created_at")
        .fetch_all(&t.db)
        .await
        .unwrap()
}

/// The ledger's open hold of a generation (None once released or settled).
async fn held(t: &TestApp, id: &str) -> Option<f64> {
    sqlx::query_scalar("SELECT held_usd::float8 FROM generations WHERE id = $1::uuid").bind(id).fetch_one(&t.db).await.unwrap()
}

const HOUR: f64 = 3600.0;

#[tokio::test]
async fn a_reference_is_uploaded_once_per_account() {
    // through the stand-in (Revana's shape): one upload, one row, and the row keeps Revana's own expiry (14 days)
    {
        let mut t = app().await;
        let stats = t.with_standin(60_000).await.stats.clone();
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let img = t.upload_ref(&a.token, &png(64, 64), "png").await;
        let first = with_picture(&t, &a, &p, &img, "she turns").await;
        t.wait_state(&first, 1, Duration::from_secs(10)).await;
        let second = with_picture(&t, &a, &p, &img, "she waves").await;
        t.wait_state(&second, 1, Duration::from_secs(10)).await;
        assert_eq!(stats.uploads.load(Ordering::SeqCst), 1, "the picture went up once");
        assert_eq!(stats.tickets.load(Ordering::SeqCst), 1);
        assert_eq!(stats.jobs.load(Ordering::SeqCst), 2);
        let rows = upload_rows(&t).await;
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(rows[0].1.starts_with("http://127.0.0.1:"), "{rows:?}");
        assert!(rows[0].2 > 13.0 * 24.0 * HOUR && rows[0].2 <= 14.0 * 24.0 * HOUR + 60.0, "Revana's expires_at is kept: {rows:?}");
    }
    // both jobs name the same address; another account uploads its own copy and never uses the first one's
    {
        let mut t = app().await;
        let first_account = Arc::new(FakeProvider::new());
        let a_id = t.route_to(first_account.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let img = t.upload_ref(&a.token, &png(64, 64), "png").await;
        let one = with_picture(&t, &a, &p, &img, "one").await;
        t.wait_state(&one, 1, Duration::from_secs(10)).await;
        let two = with_picture(&t, &a, &p, &img, "two").await;
        t.wait_state(&two, 1, Duration::from_secs(10)).await;
        assert_eq!(first_account.uploads(), 1);
        let jobs = first_account.jobs();
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].refs.len(), 1);
        assert_eq!(jobs[0].refs, jobs[1].refs, "both jobs carry the same address");
        let rows = upload_rows(&t).await;
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].0, rows[0].1.as_str()), (a_id, jobs[0].refs[0].url.as_str()));
        // an adapter that gives no expiry: the row is kept for 20 h
        assert!((rows[0].2 - 20.0 * HOUR).abs() < 120.0, "{rows:?}");

        let second_account = Arc::new(FakeProvider::new());
        let b_id = t.route_to(second_account.clone()).await;
        let three = with_picture(&t, &a, &p, &img, "three").await;
        t.wait_state(&three, 1, Duration::from_secs(10)).await;
        assert_eq!((first_account.uploads(), second_account.uploads()), (1, 1), "each account has its own upload");
        let b_jobs = second_account.jobs();
        assert_eq!(b_jobs.len(), 1);
        assert_ne!(b_jobs[0].refs[0].url, jobs[0].refs[0].url, "the other account's address is never used");
        let rows = upload_rows(&t).await;
        assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [a_id, b_id]);
        assert_eq!(rows[1].1, b_jobs[0].refs[0].url);
    }
}

#[tokio::test]
async fn an_expiring_upload_is_made_again() {
    let mut t = app().await;
    let stats = t.with_standin(60_000).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let img = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let first = with_picture(&t, &a, &p, &img, "she turns").await;
    t.wait_state(&first, 1, Duration::from_secs(10)).await;
    let before = upload_rows(&t).await;
    assert_eq!(before.len(), 1);
    // still valid for an hour: too close to its end to be put in a new request
    sqlx::query("UPDATE provider_uploads SET expires_at = now() + interval '1 hour'").execute(&t.db).await.unwrap();
    let second = with_picture(&t, &a, &p, &img, "she waves").await;
    t.wait_state(&second, 1, Duration::from_secs(10)).await;
    assert_eq!(stats.uploads.load(Ordering::SeqCst), 2, "uploaded again");
    let after = upload_rows(&t).await;
    assert_eq!(after.len(), 1, "the row is replaced, not doubled: {after:?}");
    assert_ne!(after[0].1, before[0].1, "the new address");
    assert!(after[0].2 > 13.0 * 24.0 * HOUR, "the new time: {after:?}");
    // a row still 3 h from its end is used as it is
    sqlx::query("UPDATE provider_uploads SET expires_at = now() + interval '3 hours'").execute(&t.db).await.unwrap();
    let third = with_picture(&t, &a, &p, &img, "she sits").await;
    t.wait_state(&third, 1, Duration::from_secs(10)).await;
    assert_eq!(stats.uploads.load(Ordering::SeqCst), 2, "a row more than 2 h from its end is reused");
    let kept = upload_rows(&t).await;
    assert_eq!(kept[0].1, after[0].1);
    assert!((kept[0].2 - 3.0 * HOUR).abs() < 120.0, "{kept:?}");
}

#[tokio::test]
async fn a_resubmit_after_a_crash_sends_the_same_body() {
    let mut t = app().await;
    let stats = t.with_standin(1_500).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let img = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let id = with_picture(&t, &a, &p, &img, "she turns").await;
    let running = t.wait_state(&id, 1, Duration::from_secs(10)).await;
    let task = running["provider_task_id"].as_str().expect("a task id").to_string();
    assert_eq!((stats.creates.load(Ordering::SeqCst), stats.jobs.load(Ordering::SeqCst)), (1, 1));
    // the worker stopped right after the provider took the create, before it could save the task id (ruling C18)
    t.stop_server().await;
    sqlx::query("UPDATE generations SET state = 5, provider_task_id = NULL, submitted_at = NULL, lease_until = NULL, lease_token = NULL WHERE id = $1::uuid")
        .bind(&id)
        .execute(&t.db)
        .await
        .unwrap();
    t.start_server().await;
    t.start_workers();
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!(row["provider_task_id"].as_str(), Some(task.as_str()), "the provider found the same job again under the same key");
    assert_eq!(stats.creates.load(Ordering::SeqCst), 2, "the create was sent again");
    assert_eq!(stats.jobs.load(Ordering::SeqCst), 1, "and made no second job");
    assert_eq!(stats.conflicts.load(Ordering::SeqCst), 0, "no 409: the body was the same");
    assert_eq!(stats.uploads.load(Ordering::SeqCst), 1, "the picture was not uploaded again");
    assert_eq!(row["error_code"], Value::Null, "{row}");
}

#[tokio::test]
async fn a_key_conflict_is_never_retried_under_a_new_key() {
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::failing(ProviderError::Http { status: 409, message: "the provider answered 409 (idempotency_conflict)".into() }).idempotent(true));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let (s, g) = t.submit(&a, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = id_of(&g);
    assert!(held(&t, &id).await.is_some_and(|h| h > 0.0), "a hold is open");
    t.start_workers();
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("submit_unknown"), Some("unknown")), "{row}");
    // a while later: still one submit, and only under the generation's own key
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(fake.submits(), 1);
    assert_eq!(fake.keys(), [id.clone()]);
    assert_eq!(held(&t, &id).await, None, "the hold was released");
    let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id").bind(&id).fetch_all(&t.db).await.unwrap();
    assert_eq!(kinds, ["hold", "release"]);
}
