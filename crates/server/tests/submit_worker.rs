mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use takes_providers::{Failure, ProviderError};
use takes_server::{queue, worker};
use uuid::Uuid;

/// An editor `ann` with a project.
async fn editor_with_project(t: &TestApp) -> (TestUser, String) {
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    (a, p)
}

fn id_of(g: &Value) -> String {
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

async fn queued(t: &TestApp, user: &TestUser, project: &str, prompt: &str) -> String {
    let (s, g) = t.submit(user, project, prompt).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    id_of(&g)
}

async fn owner_of(t: &TestApp, id: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT user_id FROM generations WHERE id = $1").bind(id).fetch_one(&t.db).await.expect("the row")
}

/// What an editor can read about their own work: every row of the changes feed as one string.
async fn editor_feed(t: &TestApp, user: &TestUser) -> String {
    let (s, body) = t.get(Some(&user.token), "/v1/changes?after=0").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body.to_string()
}

#[tokio::test]
async fn a_queued_request_reaches_the_provider_and_keeps_its_task_id() {
    let mut t = app().await;
    let stats = t.with_standin(60_000).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 1, Duration::from_secs(10)).await;
    assert!(row["provider_task_id"].as_str().is_some_and(|s| s.starts_with("gen_")), "{row}");
    assert!(row["submitted_at"].is_string(), "{row}");
    assert_eq!((row["progress"].as_i64(), row["attempt"].as_i64(), row["error_code"].as_str()), (Some(1), Some(0), None), "{row}");
    assert_eq!(stats.jobs.load(Ordering::SeqCst), 1);
    assert_eq!(stats.creates.load(Ordering::SeqCst), 1);
    // the editor sees it running, and nothing about the provider's task
    let feed = editor_feed(&t, &a).await;
    assert!(!feed.contains(row["provider_task_id"].as_str().unwrap()), "{feed}");
}

#[tokio::test]
async fn references_are_uploaded_once_and_reused() {
    let mut t = app().await;
    let stats = t.with_standin(60_000).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let img = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let frames = |key: &str| {
        json!({"client_key": key, "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "frames",
               "prompt": "she turns", "params": {"duration": 5}, "refs": [{"role": "start", "hash": img, "name": "Start"}]})
    };
    let (s, g) = t.submit_body(&a, frames("first-request-key")).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    t.wait_state(&id_of(&g), 1, Duration::from_secs(10)).await;
    assert_eq!(stats.uploads.load(Ordering::SeqCst), 1);
    let (s, g) = t.submit_body(&a, frames("second-request-key")).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    t.wait_state(&id_of(&g), 1, Duration::from_secs(10)).await;
    // 3b (decision 8): the account's upload is used again while it has more than 2 h left
    assert_eq!(stats.uploads.load(Ordering::SeqCst), 1);
    assert_eq!(stats.jobs.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn busy_is_retried_and_refusals_are_not() {
    // the stand-in answers "busy" twice for a "#busy" prompt (Retry-After: 1), then takes it
    {
        let mut t = app().await;
        let stats = t.with_standin(60_000).await.stats.clone();
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat #busy").await;
        let row = t.wait_state(&id, 1, Duration::from_secs(15)).await;
        // two busy answers spent two attempts of the submit; once taken, polling starts its own budget (Task 8)
        assert_eq!(row["attempt"].as_i64(), Some(0), "{row}");
        assert_eq!(stats.creates.load(Ordering::SeqCst), 3);
        assert_eq!(stats.jobs.load(Ordering::SeqCst), 1);
    }
    // a refusal is final: sent once, failed with the provider's neutral words; its raw text stays on the server
    {
        let mut t = app().await;
        let fake = Arc::new(FakeProvider::failing(ProviderError::Refused(Failure {
            code: "content_policy".into(),
            reason: "real_person".into(),
            detail: "RAW-PROVIDER-WORDS: a face matched".into(),
        })));
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat").await;
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("content_policy"), Some("real_person")), "{row}");
        assert!(row["provider_detail"].as_str().is_some_and(|d| d.contains("RAW-PROVIDER-WORDS")), "{row}");
        assert!(row["finished_at"].is_string(), "{row}");
        assert_eq!(fake.submits(), 1);
        assert!(!editor_feed(&t, &a).await.contains("RAW-PROVIDER-WORDS"));
    }
    // busy for ever: tried max_attempts times, then failed as busy
    {
        let mut t = app_with(|c| c.max_attempts = 3).await;
        let fake = Arc::new(FakeProvider::failing(ProviderError::Busy { retry_after: Some(Duration::from_millis(20)) }));
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat").await;
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_busy"), Some("busy")), "{row}");
        assert_eq!(fake.submits(), 3);
        assert_eq!(row["attempt"].as_i64(), Some(2), "{row}");
    }
}

#[tokio::test]
async fn refusal_words_that_are_not_plain_codes_are_not_shown() {
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::failing(ProviderError::Refused(Failure {
        code: "Content Policy!".into(),
        reason: "the face of <b>someone</b>".into(),
        detail: "RAW-PROVIDER-WORDS".into(),
    })));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_error"), Some("error")), "{row}");
    assert_eq!(row["provider_detail"].as_str(), Some("RAW-PROVIDER-WORDS"), "{row}");
    assert_eq!(fake.submits(), 1);
}

#[tokio::test]
async fn input_errors_fail_at_once_with_plain_words() {
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::failing(ProviderError::Invalid("RAW-PROVIDER-WORDS: field x is wrong".into())));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("invalid_input"), Some("invalid")), "{row}");
    assert!(row["provider_detail"].as_str().is_some_and(|d| d.contains("RAW-PROVIDER-WORDS")), "{row}");
    assert_eq!(fake.submits(), 1);
    assert!(!editor_feed(&t, &a).await.contains("RAW-PROVIDER-WORDS"));
}

#[tokio::test]
async fn an_unknown_submit_error_is_retried_only_where_a_retry_cannot_charge_twice() {
    // no idempotency key (Kie's shape): a network error after the request left may have made a task -> fail, never resend
    {
        let mut t = app().await;
        let fake = Arc::new(FakeProvider::failing(ProviderError::Network("RAW-PROVIDER-WORDS: connection reset".into())));
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat").await;
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("submit_unknown"), Some("unknown")), "{row}");
        assert!(row["provider_detail"].as_str().is_some_and(|d| d.contains("RAW-PROVIDER-WORDS")), "{row}");
        assert_eq!(fake.submits(), 1);
    }
    // with an idempotency key (Revana's shape) the same error is sent again with the same key
    {
        let mut t = app().await;
        let fake = Arc::new(FakeProvider::failing_first(vec![ProviderError::Network("connection reset".into())]).idempotent(true));
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat").await;
        let row = t.wait_state(&id, 1, Duration::from_secs(10)).await;
        // the resend spent one attempt of the submit; once taken, polling starts its own budget (Task 8)
        assert_eq!((row["attempt"].as_i64(), row["provider_task_id"].as_str()), (Some(0), Some("fake_2")), "{row}");
        assert_eq!(fake.submits(), 2);
    }
}

/// The row once a submit to a provider answered `e` (`idempotent`: Revana's shape): (error code, reason, submits).
async fn after_submit_error(e: ProviderError, idempotent: bool) -> (Value, u64) {
    let mut t = app_with(|c| c.max_attempts = 2).await;
    let fake = Arc::new(FakeProvider::failing_first(vec![e]).idempotent(idempotent));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let row = loop {
        let row = t.row(&id).await;
        if matches!(row["state"].as_i64(), Some(1 | 3)) {
            break row;
        }
        assert!(std::time::Instant::now() < deadline, "the row never settled: {row}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    (row, fake.submits())
}

#[tokio::test]
async fn without_idempotency_a_4xx_is_a_definite_refusal_and_a_5xx_may_have_made_a_task() {
    let http = |status: u16| ProviderError::Http { status, message: format!("the provider answered {status}") };
    // 4xx (Kie's 404, 433): the provider made no task -> provider_error, never resent
    for status in [404, 433] {
        let (row, submits) = after_submit_error(http(status), false).await;
        assert_eq!((row["state"].as_i64(), row["error_code"].as_str(), row["error_reason"].as_str()), (Some(3), Some("provider_error"), Some("error")), "{status}: {row}");
        assert_eq!(submits, 1, "{status}");
    }
    // 5xx, a network error or an unreadable answer: a task may exist -> submit_unknown, never resent
    for e in [http(500), http(501), http(505), ProviderError::Network("reset".into()), ProviderError::Other("the provider's answer was not JSON".into())] {
        let (row, submits) = after_submit_error(e.clone(), false).await;
        assert_eq!((row["state"].as_i64(), row["error_code"].as_str(), row["error_reason"].as_str()), (Some(3), Some("submit_unknown"), Some("unknown")), "{e:?}: {row}");
        assert_eq!(submits, 1, "{e:?}");
    }
}

#[tokio::test]
async fn a_409_to_a_create_is_submit_unknown_on_every_provider() {
    // C20 / decision 9: the key was used with another body; it is never sent again under a new key
    for idempotent in [true, false] {
        let (row, submits) = after_submit_error(ProviderError::Http { status: 409, message: "the provider answered 409 (idempotency_conflict)".into() }, idempotent).await;
        assert_eq!((row["state"].as_i64(), row["error_code"].as_str(), row["error_reason"].as_str()), (Some(3), Some("submit_unknown"), Some("unknown")), "{idempotent}: {row}");
        assert_eq!(submits, 1, "{idempotent}");
    }
    // with an idempotency key, other answers keep being retried with the same key (as before)
    let (row, submits) = after_submit_error(ProviderError::Http { status: 500, message: "the provider answered 500".into() }, true).await;
    assert_eq!((row["state"].as_i64(), row["provider_task_id"].as_str()), (Some(1), Some("fake_2")), "{row}");
    assert_eq!(submits, 2);
}

#[tokio::test]
async fn a_stale_submitting_job_on_a_non_idempotent_provider_fails() {
    const STALE: &str = "UPDATE generations SET state = 5, lease_until = now() - interval '1 minute', lease_token = gen_random_uuid() WHERE id = $1::uuid";
    {
        let mut t = app().await;
        let fake = Arc::new(FakeProvider::new());
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        let id = queued(&t, &a, &p, "a cat").await;
        sqlx::query(STALE).bind(&id).execute(&t.db).await.unwrap();
        t.start_workers();
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("submit_unknown"), Some("unknown")), "{row}");
        assert_eq!(fake.submits(), 0);
    }
    {
        let mut t = app().await;
        let stats = t.with_standin(60_000).await.stats.clone();
        let (a, p) = editor_with_project(&t).await;
        let id = queued(&t, &a, &p, "a cat").await;
        sqlx::query(STALE).bind(&id).execute(&t.db).await.unwrap();
        t.start_workers();
        let row = t.wait_state(&id, 1, Duration::from_secs(10)).await;
        assert!(row["provider_task_id"].is_string(), "{row}");
        assert_eq!(stats.jobs.load(Ordering::SeqCst), 1);
    }
    // a stale submitting row whose account cannot be opened stays submitting (never back to queued, never resent as
    // new) until the account opens; then the non-idempotent rule fails it
    {
        let mut t = app().await;
        let fake = Arc::new(FakeProvider::new());
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        let id = queued(&t, &a, &p, "a cat").await;
        let cfg = (*t.state.cfg).clone();
        let broken = takes_server::admin::add_provider(&t.db, &cfg, "revana", "broken", "http://127.0.0.1:9", &Uuid::new_v4().simple().to_string(), &json!({}))
            .await
            .unwrap();
        sqlx::query("UPDATE provider_accounts SET key_enc = decode('00', 'hex') WHERE id = $1").bind(broken).execute(&t.db).await.unwrap();
        sqlx::query("UPDATE generations SET provider_account_id = $2 WHERE id = $1::uuid").bind(&id).bind(broken).execute(&t.db).await.unwrap();
        sqlx::query(STALE).bind(&id).execute(&t.db).await.unwrap();
        t.start_workers();
        tokio::time::sleep(Duration::from_millis(600)).await;
        let row = t.row(&id).await;
        assert_eq!((row["state"].as_i64(), row["attempt"].as_i64()), (Some(5), Some(0)), "{row}");
        // the account opens (its adapter is a non-idempotent provider)
        t.state.providers.set_adapter(broken, fake.clone());
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("submit_unknown"), Some("unknown")), "{row}");
        assert_eq!(fake.submits(), 0);
    }
}

#[tokio::test]
async fn a_row_is_submitting_only_once_its_references_are_up() {
    // a crash during the uploads must leave a row that is still queued: nothing was sent
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::new().slow_uploads(Duration::from_millis(800)));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let img = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let body = json!({"client_key": "uploads-first", "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "frames",
                      "prompt": "she turns", "params": {"duration": 5}, "refs": [{"role": "start", "hash": img, "name": "Start"}]});
    let (s, g) = t.submit_body(&a, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = id_of(&g);
    let began = Instant::now();
    while fake.uploads() == 0 {
        assert!(began.elapsed() < Duration::from_secs(10), "the reference was never uploaded");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), fake.submits()), (Some(0), 0), "{row}");
    let row = t.wait_state(&id, 1, Duration::from_secs(10)).await;
    assert_eq!(row["provider_task_id"].as_str(), Some("fake_1"), "{row}");
}

#[tokio::test]
async fn the_provider_key_is_the_generation_id_not_the_client_key() {
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::new().idempotent(true));
    t.route_to(fake.clone()).await;
    let a = t.editor("ann").await;
    let b = t.editor("bob").await;
    let pa = t.project(&a, "Ann's").await;
    let pb = t.project(&b, "Bob's").await;
    let same = |project: &str| {
        json!({"client_key": "the-same-key", "project_id": project, "created_at": now_ms(), "model": "seedance-2.5", "mode": "text",
               "prompt": "a cat", "params": {"duration": 5}, "refs": []})
    };
    let (sa, ga) = t.submit_body(&a, same(&pa)).await;
    let (sb, gb) = t.submit_body(&b, same(&pb)).await;
    assert_eq!((sa, sb), (StatusCode::CREATED, StatusCode::CREATED), "{ga} {gb}");
    t.start_workers();
    let ra = t.wait_state(&id_of(&ga), 1, Duration::from_secs(10)).await;
    let rb = t.wait_state(&id_of(&gb), 1, Duration::from_secs(10)).await;
    let mut keys = fake.keys();
    keys.sort();
    let mut ids = vec![id_of(&ga), id_of(&gb)];
    ids.sort();
    assert_eq!(keys, ids, "each request goes to the provider under its own generation id");
    assert_ne!(ra["provider_task_id"], rb["provider_task_id"]);
}

#[tokio::test]
async fn a_retry_spends_an_attempt_and_frees_the_row() {
    let t = app().await;
    t.route_to(Arc::new(FakeProvider::new())).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    let c = queue::claim(&t.state.db, &t.state.cfg).await.unwrap().expect("the row");
    assert!(queue::retry_later(&t.state.db, &c.lease(), Duration::from_secs(30)).await.unwrap());
    let (state, attempt, leased, token, wait): (i16, i32, bool, Option<Uuid>, f64) = sqlx::query_as(
        "SELECT state, attempt, lease_until IS NOT NULL, lease_token, extract(epoch FROM run_after - now())::float8 FROM generations WHERE id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&t.db)
    .await
    .unwrap();
    assert_eq!((state, attempt, leased, token), (0, 1, false, None));
    assert!(wait > 25.0, "run_after is 30 s away, not {wait} s");
}

#[tokio::test]
async fn one_editor_cannot_starve_another() {
    let mut t = app_with(|c| c.poll_every = Duration::from_secs(60)).await;
    t.with_standin(60_000).await;
    let a = t.editor("ann").await;
    let b = t.editor("bob").await;
    let pa = t.project(&a, "Ann's").await;
    let pb = t.project(&b, "Bob's").await;
    let mut a_rows = Vec::new();
    for i in 0..6 {
        a_rows.push(queued(&t, &a, &pa, &format!("ann {i}")).await);
    }
    queued(&t, &b, &pb, "bob 0").await;
    let mut owners = Vec::new();
    let mut claimed = Vec::new();
    for _ in 0..3 {
        let c = queue::claim(&t.state.db, &t.state.cfg).await.unwrap().expect("a queued row");
        assert_eq!(c.state, 0);
        owners.push(owner_of(&t, c.id).await);
        claimed.push(c.id);
        worker::step(&t.state, c).await.unwrap();
    }
    // nothing in flight: the oldest (ann); then ann has one in flight and bob none (bob); then a tie, the oldest (ann)
    assert_eq!(owners, vec![a.id, b.id, a.id]);
    assert_eq!(claimed[0].to_string(), a_rows[0]);
    // a submitted row waits a poll interval and holds no lease
    let (state, leased, token, wait): (i16, bool, Option<Uuid>, f64) = sqlx::query_as(
        "SELECT state, lease_until IS NOT NULL, lease_token, extract(epoch FROM run_after - now())::float8 FROM generations WHERE id = $1",
    )
    .bind(claimed[0])
    .fetch_one(&t.db)
    .await
    .unwrap();
    assert_eq!((state, leased, token), (1, false, None));
    assert!(wait > 50.0, "the next poll is a poll interval away, not {wait} s");
    // with max_in_flight = 2 on the account, nothing more is claimed while two are in flight
    sqlx::query("UPDATE generations SET state = 2 WHERE id = $1").bind(claimed[0]).execute(&t.db).await.unwrap();
    sqlx::query("UPDATE provider_accounts SET max_in_flight = 2").execute(&t.db).await.unwrap();
    assert!(queue::claim(&t.state.db, &t.state.cfg).await.unwrap().is_none());
    // one finishes: a slot is free again
    sqlx::query("UPDATE generations SET state = 2 WHERE id = $1").bind(claimed[1]).execute(&t.db).await.unwrap();
    let next = queue::claim(&t.state.db, &t.state.cfg).await.unwrap().expect("a free slot");
    assert_eq!((next.state, owner_of(&t, next.id).await), (0, a.id));
}

#[tokio::test]
async fn parallel_claims_never_share_a_row_and_keep_the_limits() {
    let mut t = app_with(|c| c.poll_every = Duration::from_secs(60)).await;
    t.with_standin(60_000).await;
    let a = t.editor("ann").await;
    let b = t.editor("bob").await;
    let pa = t.project(&a, "Ann's").await;
    let pb = t.project(&b, "Bob's").await;
    for i in 0..6 {
        queued(&t, &a, &pa, &format!("ann {i}")).await;
    }
    for i in 0..6 {
        queued(&t, &b, &pb, &format!("bob {i}")).await;
    }
    let claim_at_once = |n: usize| {
        let st = t.state.clone();
        async move {
            let tasks: Vec<_> = (0..n)
                .map(|_| {
                    let st = st.clone();
                    tokio::spawn(async move { queue::claim(&st.db, &st.cfg).await.expect("a claim") })
                })
                .collect();
            let mut out = Vec::new();
            for task in tasks {
                if let Some(c) = task.await.expect("the claim task") {
                    out.push(c);
                }
            }
            out
        }
    };
    // a claimed row counts as in flight at once: eight workers at the same moment get exactly four of twelve
    sqlx::query("UPDATE provider_accounts SET max_in_flight = 4").execute(&t.db).await.unwrap();
    let got = claim_at_once(8).await;
    assert_eq!(got.len(), 4);
    let mut ids: Vec<Uuid> = got.iter().map(|c| c.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4, "a row was claimed twice");
    let tokens: std::collections::HashSet<Uuid> = got.iter().map(|c| c.token).collect();
    assert_eq!(tokens.len(), 4);
    // and the four are shared fairly between the two editors
    let mut by_ann = 0;
    for c in &got {
        if owner_of(&t, c.id).await == a.id {
            by_ann += 1;
        }
    }
    assert_eq!(by_ann, 2);
    // without the limit, the other eight rows go to eight different claims
    sqlx::query("UPDATE provider_accounts SET max_in_flight = 50").execute(&t.db).await.unwrap();
    let more = claim_at_once(10).await;
    assert_eq!(more.len(), 8);
    let mut all: Vec<Uuid> = got.iter().chain(more.iter()).map(|c| c.id).collect();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 12, "a row was claimed twice");
}

#[tokio::test]
async fn a_lost_lease_makes_later_writes_no_ops() {
    let t = app_with(|c| c.lease = Duration::from_millis(300)).await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    let first = queue::claim(&t.state.db, &t.state.cfg).await.unwrap().expect("the row");
    assert!(queue::claim(&t.state.db, &t.state.cfg).await.unwrap().is_none(), "a leased row is not claimed again");
    tokio::time::sleep(Duration::from_millis(450)).await;
    let second = queue::claim(&t.state.db, &t.state.cfg).await.unwrap().expect("the row after its lease ran out");
    assert_eq!(first.id, second.id);
    assert_ne!(first.token, second.token);
    // the first worker's writes change nothing now
    assert!(!queue::set_state(&t.state.db, &first.lease(), 5, 0).await.unwrap());
    assert!(!queue::fail(&t.state.db, &first.lease(), "provider_error", "error", "x").await.unwrap());
    assert!(!queue::save_task(&t.state.db, &first.lease(), "task-from-a-stale-worker", Duration::ZERO).await.unwrap());
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["provider_task_id"].as_str()), (Some(0), None), "{row}");
    assert_eq!(row["lease_token"].as_str(), Some(second.token.to_string().as_str()));
    // and its step stops before it sends anything
    assert!(worker::step(&t.state, first).await.is_err());
    assert_eq!(fake.submits(), 0);
    // the worker that holds the lease does the work
    worker::step(&t.state, second).await.unwrap();
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["provider_task_id"].as_str()), (Some(1), Some("fake_1")), "{row}");
    assert_eq!(fake.submits(), 1);
}

#[tokio::test]
async fn a_long_submit_keeps_its_lease() {
    // the submit takes longer than the lease: renewing it keeps the second worker away
    let mut t = app_with(|c| {
        c.lease = Duration::from_millis(600);
        c.workers = 2;
    })
    .await;
    let fake = Arc::new(FakeProvider::new().slow(Duration::from_millis(1500)));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 1, Duration::from_secs(10)).await;
    assert_eq!(row["provider_task_id"].as_str(), Some("fake_1"), "{row}");
    assert_eq!(fake.submits(), 1);
}

#[tokio::test]
async fn the_throttle_spreads_submits() {
    let mut t = app().await;
    let stats = t.with_standin(60_000).await.stats.clone();
    sqlx::query("UPDATE provider_accounts SET max_submits_per_10s = 2").execute(&t.db).await.unwrap();
    let (a, p) = editor_with_project(&t).await;
    let mut ids = Vec::new();
    for i in 0..5 {
        ids.push(queued(&t, &a, &p, &format!("cat {i}")).await);
    }
    t.start_workers();
    let began = Instant::now();
    while stats.creates.load(Ordering::SeqCst) < 2 {
        assert!(began.elapsed() < Duration::from_secs(10), "two submits never went out");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // the other three keep waiting (each comes back after 1 s and is told to wait again)
    tokio::time::sleep(Duration::from_millis(300)).await;
    t.stop_server().await;
    assert_eq!(stats.creates.load(Ordering::SeqCst), 2);
    // the three that waited spent no attempt
    let waiting: Vec<(i16, i32)> = sqlx::query_as("SELECT state, attempt FROM generations WHERE state = 0").fetch_all(&t.db).await.unwrap();
    assert_eq!(waiting, vec![(0, 0); 3]);
}

#[tokio::test]
async fn stopping_ends_idle_workers_at_once() {
    let mut t = app_with(|c| {
        c.idle_every = Duration::from_secs(60);
        c.workers = 4;
    })
    .await;
    t.start_workers();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let began = Instant::now();
    t.stop_server().await;
    assert!(began.elapsed() < Duration::from_secs(2), "stopping took {:?}", began.elapsed());
}
