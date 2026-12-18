//! Switching a person off and on (3b Task 15): their sessions and agent tokens end at once, their requests that were
//! never sent are cancelled with the hold released, an open live stream ends, videos already at a provider are finished
//! and kept, and nothing is deleted. A worker that holds a queued row of a switched-off person cancels it before any
//! upload (ruling C7). The last enabled admin cannot be switched off.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use common::*;
use sqlx::PgPool;
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::cli::{run, Cli, Command, UserAction};
use takes_server::worker;
use uuid::Uuid;

fn id_of(g: &Value) -> String {
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

async fn queued(t: &TestApp, user: &TestUser, project: &str, prompt: &str) -> String {
    let (s, g) = t.submit(user, project, prompt).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    id_of(&g)
}

/// A person with a password the test knows (TestApp::user makes one nobody knows) and one session.
async fn person(t: &TestApp, name: &str, role: Role) -> (TestUser, String) {
    let email = format!("{name}@test.local");
    let password = Uuid::new_v4().to_string();
    let id = admin::create_user(&t.db, &email, name, role, &password).await.unwrap();
    let token = admin::session_for(&t.db, id, "laptop").await.unwrap();
    (TestUser { id, email, token }, password)
}

async fn sign_in(t: &TestApp, email: &str, password: &str) -> (StatusCode, Value) {
    t.post(None, "/v1/sessions", json!({"email": email, "password": password, "device": "laptop"})).await
}

/// The ledger rows of a generation, in order: (kind, amount, detail).
async fn ledger_of(db: &PgPool, id: &str) -> Vec<(String, f64, Value)> {
    sqlx::query_as("SELECT kind, amount_usd::float8, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id")
        .bind(id)
        .fetch_all(db)
        .await
        .unwrap()
}

/// How many users, sessions, agent tokens, generations and ledger rows there are.
async fn counts(db: &PgPool) -> Vec<i64> {
    let mut out = Vec::new();
    for table in ["users", "sessions", "agent_tokens", "generations", "usage_ledger"] {
        out.push(sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}"))).fetch_one(db).await.unwrap());
    }
    out
}

/// One `audit_log` row's (subject, detail) per `action`, in order.
async fn audits(db: &PgPool, action: &str) -> Vec<(String, Value)> {
    sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = $1 ORDER BY id").bind(action).fetch_all(db).await.unwrap()
}

/// An open `GET /v1/stream`.
struct Stream {
    res: reqwest::Response,
    buf: String,
}

impl Stream {
    async fn open(t: &TestApp, token: &str) -> Stream {
        let res = t.http.get(format!("{}/v1/stream", t.base)).header("authorization", format!("Bearer {token}")).send().await.expect("the stream opens");
        assert_eq!(res.status(), StatusCode::OK);
        Stream { res, buf: String::new() }
    }

    /// True when a `change` event arrives within `within` (one comes when the stream opens).
    async fn event(&mut self, within: Duration) -> bool {
        let end = tokio::time::Instant::now() + within;
        loop {
            if let Some(i) = self.buf.find("event: change") {
                self.buf.drain(..i + 13);
                return true;
            }
            match tokio::time::timeout_at(end, self.res.chunk()).await {
                Ok(Ok(Some(c))) => self.buf.push_str(&String::from_utf8_lossy(&c).replace("\r\n", "\n")),
                Ok(Ok(None)) | Ok(Err(_)) | Err(_) => return false,
            }
        }
    }

    /// True when the server ends the stream within `within`.
    async fn ended(&mut self, within: Duration) -> bool {
        tokio::time::timeout(within, async { while let Ok(Some(_)) = self.res.chunk().await {} }).await.is_ok()
    }
}

#[tokio::test]
async fn a_switched_off_person_is_out_at_once() {
    // a #slow job runs 10 x 1 s at the stand-in; the account takes one request at a time, so a second one stays
    // queued while the first runs (as ruling C9 keeps a request queued)
    let mut t = app_with(|c| c.job_timeout = Duration::from_secs(120)).await;
    let stats = t.with_standin(1_000).await.stats.clone();
    let cfg = (*t.state.cfg).clone();
    admin::set_account(&t.db, &cfg, "standin", &[], Some(1), None).await.unwrap();
    let (ann, password) = person(&t, "ann", Role::Editor).await;
    let desk = admin::session_for(&t.db, ann.id, "desk").await.unwrap();
    let p = t.project(&ann, "Drops").await;
    t.start_workers();
    let running = queued(&t, &ann, &p, "a slow cat #slow").await;
    t.wait_state(&running, 1, Duration::from_secs(15)).await;
    let waiting = queued(&t, &ann, &p, "a second cat").await;
    assert_eq!(t.row(&waiting).await["state"], json!(0));
    let before = counts(&t.db).await;

    assert_eq!(admin::disable_user(&t.db, &ann.email).await.unwrap(), (2, 1));

    // out at once: both sessions, and signing in again with the right password
    for token in [&ann.token, &desk] {
        let (s, body) = t.get(Some(token), "/v1/me").await;
        assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("unauthorized")), "{body}");
    }
    let (s, body) = sign_in(&t, &ann.email, &password).await;
    assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("bad_credentials")), "{body}");
    let (s, body) = t.submit(&ann, &p, "one more").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "{body}");

    // the request never sent is cancelled and its hold released, in the same words a cancel has
    let row = t.row(&waiting).await;
    assert_eq!((&row["state"], &row["error_code"], &row["error_reason"]), (&json!(4), &json!("cancelled"), &json!("cancelled")), "{row}");
    assert!(row["finished_at"].is_string() && row["held_usd"].is_null() && row["submitted_at"].is_null(), "{row}");
    let rows = ledger_of(&t.db, &waiting).await;
    assert_eq!(rows, [("hold".to_string(), 0.45, json!({})), ("release".to_string(), 0.45, json!({"why": "cancelled"}))]);

    // the video already at the provider is finished, kept and paid
    t.wait_state(&running, 2, Duration::from_secs(30)).await;
    let kinds: Vec<(String, f64)> = ledger_of(&t.db, &running).await.into_iter().map(|(k, a, _)| (k, a)).collect();
    assert_eq!(kinds, [("hold".to_string(), 0.45), ("release".to_string(), 0.45), ("settle".to_string(), 0.45)]);
    // the cancelled request never reached the provider, not even once the account was free again
    assert_eq!(stats.creates.load(Ordering::SeqCst), 1);
    assert_eq!(t.row(&waiting).await["state"], json!(4));

    // nothing was deleted (the ledger only grew: the cancelled request's release, the finished video's release and settle)
    let mut after = counts(&t.db).await;
    assert_eq!(after.pop().unwrap() - before.last().unwrap(), 3);
    assert_eq!(after, before[..4]);
    let revoked: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NOT NULL").bind(ann.id).fetch_one(&t.db).await.unwrap();
    assert_eq!(revoked, 2);
    assert_eq!(
        audits(&t.db, "user_disabled").await,
        [(ann.email.clone(), json!({"user": ann.id.to_string(), "sessions": 2, "agent_tokens": 0, "cancelled": 1}))]
    );
}

#[tokio::test]
async fn an_open_stream_ends() {
    let every = Duration::from_millis(500);
    let t = app_with(|c| c.stream_keep_alive = every).await;
    let ann = t.editor("ann").await;
    let bob = t.editor("bob").await;
    let (s, made) = t.post(Some(&ann.token), "/v1/agent-tokens", json!({"name": "claude"})).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let agent = made["token"].as_str().unwrap().to_string();

    let mut ann_app = Stream::open(&t, &ann.token).await;
    let mut ann_agent = Stream::open(&t, &agent).await;
    let mut bob_app = Stream::open(&t, &bob.token).await;
    for s in [&mut ann_app, &mut ann_agent, &mut bob_app] {
        assert!(s.event(Duration::from_secs(10)).await, "a stream says hello when it opens");
    }

    let off = Instant::now();
    admin::disable_user(&t.db, &ann.email).await.unwrap();
    assert!(ann_app.ended(Duration::from_secs(10)).await, "the switched-off person's stream ends");
    assert!(ann_agent.ended(Duration::from_secs(10)).await, "and so does the stream of their agent token");
    let took = off.elapsed();
    // the session is read again at every keep-alive tick: within 2 intervals (plus room for a busy machine)
    assert!(took < every * 2 + Duration::from_secs(1), "the streams ended after {took:?}");
    // someone else's stream stays open
    assert!(!bob_app.ended(every * 3).await, "another person's stream stays open");

    // signing out ends that session's stream the same way
    let signed_out = Instant::now();
    assert_eq!(t.call("DELETE", "/v1/sessions/current", Some(&bob.token)).await.0, StatusCode::NO_CONTENT);
    assert!(bob_app.ended(Duration::from_secs(10)).await, "a signed-out session's stream ends");
    assert!(signed_out.elapsed() < every * 2 + Duration::from_secs(1), "it ended after {:?}", signed_out.elapsed());
}

#[tokio::test]
async fn switching_back_on_needs_a_new_sign_in() {
    let t = app().await;
    t.route_to(Arc::new(FakeProvider::new())).await;
    let (ann, password) = person(&t, "ann", Role::Editor).await;
    let p = t.project(&ann, "Drops").await;
    let waiting = queued(&t, &ann, &p, "a cat").await;
    let cfg = (*t.state.cfg).clone();

    let off = run(Command::User { action: UserAction::Disable { email: ann.email.clone() } }, cfg.clone(), || Err("no secret".to_string())).await;
    assert_eq!(off.as_deref(), Ok("ann@test.local switched off: 1 sessions ended, 1 requests cancelled"));
    let on = Cli::try_parse_from(["takes-server", "user", "enable", "--email", "ann@test.local"]).expect("the command parses");
    let on = run(on.command.expect("a command"), cfg, || Err("no secret".to_string())).await;
    assert_eq!(on.as_deref(), Ok("ann@test.local switched on"));

    // the old session stays ended; signing in again works
    assert_eq!(t.get(Some(&ann.token), "/v1/me").await.0, StatusCode::UNAUTHORIZED);
    let (s, body) = sign_in(&t, &ann.email, &password).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let token = body["token"].as_str().expect("a new session").to_string();
    assert_eq!(t.get(Some(&token), "/v1/me").await.0, StatusCode::OK);
    // the cancelled request stays cancelled, and a new one is taken
    let row = t.row(&waiting).await;
    assert_eq!((&row["state"], &row["error_code"]), (&json!(4), &json!("cancelled")), "{row}");
    let again = TestUser { token, ..ann.clone() };
    queued(&t, &again, &p, "a cat again").await;
    assert_eq!(audits(&t.db, "user_enabled").await, [(ann.email.clone(), json!({"user": ann.id.to_string()}))]);
}

#[tokio::test]
async fn the_last_admin_stays() {
    let t = app().await;
    let root = t.user("root", Role::Admin).await;
    let e = admin::disable_user(&t.db, &root.email).await.expect_err("the only admin");
    assert_eq!((e.status, e.code, e.message.as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "last_admin", "There must be one admin left."));
    assert_eq!(t.get(Some(&root.token), "/v1/me").await.0, StatusCode::OK, "nothing changed");
    assert!(audits(&t.db, "user_disabled").await.is_empty());

    // with a second admin one of them may go, then the other is the last one
    let deputy = t.user("deputy", Role::Admin).await;
    assert_eq!(admin::disable_user(&t.db, &deputy.email).await.unwrap(), (1, 0));
    let e = admin::disable_user(&t.db, &root.email).await.expect_err("the last enabled admin");
    assert_eq!(e.code, "last_admin");
    // a manager is no admin: switching one off is fine
    let mgr = t.user("mgr", Role::Manager).await;
    assert_eq!(admin::disable_user(&t.db, &mgr.email).await.unwrap(), (1, 0));
    let disabled: Vec<String> = sqlx::query_scalar("SELECT email FROM users WHERE disabled ORDER BY email").fetch_all(&t.db).await.unwrap();
    assert_eq!(disabled, ["deputy@test.local", "mgr@test.local"]);
    // an unknown person
    assert_eq!(admin::disable_user(&t.db, "nobody@test.local").await.expect_err("nobody").code, "not_found");
}

#[tokio::test]
async fn a_worker_cancels_a_queued_row_of_a_switched_off_person_before_any_upload() {
    let t = app().await;
    let fake = Arc::new(FakeProvider::new());
    t.route_to(fake.clone()).await;
    let ann = t.editor("ann").await;
    let p = t.project(&ann, "Drops").await;
    let picture = t.upload_ref(&ann.token, &png(64, 64), "png").await;
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5",
        "mode": "frames", "prompt": "she turns", "params": {"duration": 5, "resolution": "480p"}, "refs": [{"role": "start", "hash": picture, "name": "Start"}]});
    let (s, g) = t.submit_body(&ann, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = id_of(&g);

    // a worker holds the row when the person is switched off, so the switch leaves it to the worker
    let claimed = t.claim_row(&id).await;
    assert_eq!(admin::disable_user(&t.db, &ann.email).await.unwrap(), (1, 0));
    assert_eq!(t.row(&id).await["state"], json!(0));
    worker::step(&t.state, claimed).await.expect("the step");

    let row = t.row(&id).await;
    assert_eq!((&row["state"], &row["error_code"], &row["error_reason"]), (&json!(4), &json!("cancelled"), &json!("cancelled")), "{row}");
    assert!(row["held_usd"].is_null() && row["lease_token"].is_null() && row["submitted_at"].is_null(), "{row}");
    assert_eq!(ledger_of(&t.db, &id).await, [("hold".to_string(), 0.45, json!({})), ("release".to_string(), 0.45, json!({"why": "cancelled"}))]);
    // nothing reached the provider: no upload, no create
    assert_eq!((fake.uploads(), fake.submits()), (0, 0));
}
