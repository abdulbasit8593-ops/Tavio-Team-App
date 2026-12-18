//! The manager's overview (3b Task 14): spend per person and for the team with their limits, who is switched off,
//! and the provider accounts' health (in flight, the last fault, the balance check's drift warning). It is the only
//! route that carries a figure, and editors never get it.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use sqlx::PgPool;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_providers::{FetchMax, Job, OutFile, Poll, Provider, ProviderError, RefUpload, Uploaded};
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::balance;
use takes_server::budgets::{Period, Scope};
use uuid::Uuid;

/// The cost and budget keys only a manager's answer may hold.
const MONEY_KEYS: [&str; 3] = ["spent_day_usd", "held_usd", "limit_day_usd"];

fn id_of(g: &Value) -> String {
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

async fn overview(t: &TestApp, manager: &TestUser) -> Value {
    let (s, body) = t.get(Some(&manager.token), "/v1/admin/overview").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    body
}

fn person<'a>(body: &'a Value, email: &str) -> &'a Value {
    body["users"].as_array().expect("users").iter().find(|u| u["email"] == email).unwrap_or_else(|| panic!("no {email} in {body}"))
}

fn account<'a>(body: &'a Value, label: &str) -> &'a Value {
    body["accounts"].as_array().expect("accounts").iter().find(|a| a["label"] == label).unwrap_or_else(|| panic!("no account {label} in {body}"))
}

/// Fails when an editor's answer holds a provider, cost or budget key anywhere.
fn assert_editor_clean(what: &str, v: &Value) {
    for key in all_keys(v) {
        for bad in FORBIDDEN_KEYS.iter().chain(MONEY_KEYS.iter()) {
            assert!(!key.contains(bad), "{what}: the key {key} contains {bad}: {v}");
        }
    }
}

/// A provider account whose balance the test sets; it is never sent a job.
#[derive(Debug, Default)]
struct Wallet {
    usd: Mutex<f64>,
}

#[async_trait::async_trait]
impl Provider for Wallet {
    fn id(&self) -> &'static str {
        "wallet"
    }
    fn caps(&self) -> &'static [&'static str] {
        &[]
    }
    fn idempotent_submit(&self) -> bool {
        true
    }
    async fn upload_reference(&self, _file: &RefUpload<'_>) -> Result<Uploaded, ProviderError> {
        Err(ProviderError::Other("the wallet takes no files".to_string()))
    }
    async fn estimate(&self, _job: &Job) -> Result<f64, ProviderError> {
        Ok(0.0)
    }
    async fn submit(&self, _job: &Job, _key: &str) -> Result<String, ProviderError> {
        Err(ProviderError::Other("the wallet takes no jobs".to_string()))
    }
    async fn poll(&self, _task_id: &str) -> Result<Poll, ProviderError> {
        Err(ProviderError::Other("the wallet has no jobs".to_string()))
    }
    async fn fetch_outputs(&self, _task_id: &str, _files: &[OutFile], _dir: &Path, _max: &FetchMax) -> Result<Vec<(OutFile, PathBuf)>, ProviderError> {
        Err(ProviderError::Other("the wallet has no files".to_string()))
    }
    async fn balance(&self) -> Result<f64, ProviderError> {
        Ok(*self.usd.lock().unwrap())
    }
}

/// A generation row of `user` on `account` in `state`, written by hand (only the overview's counts read it).
async fn row_in_state(db: &PgPool, user: Uuid, project: &str, account: Uuid, state: i16) {
    sqlx::query(
        "INSERT INTO generations (short_id, client_key, user_id, project_id, provider_account_id, provider, model, mode, prompt, params,
           width, height, duration_ms, resolution, has_audio, state, created_at)
         VALUES ('g' || nextval('gen_short_seq'), $1, $2, $3::uuid, $4, 'revana', 'seedance-2.5', 'text', 'p', '{}', 720, 1280, 5000, 0, true, $5, now())",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user)
    .bind(project)
    .bind(account)
    .bind(state)
    .execute(db)
    .await
    .unwrap();
}

async fn account_id(db: &PgPool, label: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM provider_accounts WHERE label = $1").bind(label).fetch_one(db).await.unwrap()
}

#[tokio::test]
async fn the_overview_shows_spend_per_person_and_for_the_team() {
    // a #slow job takes 10 x 1.5 s at the stand-in: long enough to read the overview while it runs
    let mut t = app_with(|c| c.job_timeout = Duration::from_secs(120)).await;
    t.with_standin(1_500).await;
    let mgr = t.user("boss", Role::Manager).await;
    let a = t.editor("ann").await;
    let b = t.editor("bob").await;
    let p = t.project(&a, "Drops").await;
    admin::set_budget(&t.db, Scope::Team, None, Period::Day, 150.0).await.unwrap();
    admin::set_budget(&t.db, Scope::User, Some(&a.email), Period::Day, 25.0).await.unwrap();
    t.start_workers();

    let (s, g) = t.submit(&a, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    t.wait_state(&id_of(&g), 2, Duration::from_secs(30)).await;
    let (s, g) = t.submit(&a, &p, "a slow cat #slow").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    t.wait_state(&id_of(&g), 1, Duration::from_secs(15)).await;

    let body = overview(&t, &mgr).await;
    assert_eq!(
        *person(&body, &a.email),
        json!({"email": a.email, "queued": 0, "active": 1, "done": 1, "failed": 0, "disabled": false,
               "spent_day_usd": 0.45, "spent_month_usd": 0.45, "held_usd": 0.45, "limit_day_usd": 25.0, "limit_month_usd": null})
    );
    assert_eq!(
        *person(&body, &b.email),
        json!({"email": b.email, "queued": 0, "active": 0, "done": 0, "failed": 0, "disabled": false,
               "spent_day_usd": 0.0, "spent_month_usd": 0.0, "held_usd": 0.0, "limit_day_usd": null, "limit_month_usd": null})
    );
    assert_eq!(body["team"], json!({"spent_day_usd": 0.45, "spent_month_usd": 0.45, "held_usd": 0.45, "limit_day_usd": 150.0, "limit_month_usd": null}));
    assert_eq!(
        body["accounts"],
        json!([{"label": "standin", "provider": "revana", "enabled": true, "key_last4": "-key", "in_flight": 1, "last_fault": null,
                "last_fault_at": null, "drift_usd": null, "drift_at": null, "warning": null}])
    );
    // the key itself is nowhere in the answer, only its last four characters
    assert!(!body.to_string().contains(takes_standin::testutil::KEY), "{body}");
}

#[tokio::test]
async fn an_editor_never_gets_it() {
    let mut t = app().await;
    t.with_standin(60_000).await;
    let ed = t.editor("ed").await;
    let p = t.project(&ed, "Drops").await;

    let (s, body) = t.get(Some(&ed.token), "/v1/admin/overview").await;
    assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{body}");
    assert_editor_clean("the refusal", &body);
    let (s, _) = t.get(None, "/v1/admin/overview").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // no other answer an editor gets carries a provider, cost or budget key
    let (s, me) = t.get(Some(&ed.token), "/v1/me").await;
    assert_eq!(s, StatusCode::OK, "{me}");
    assert_editor_clean("me", &me);
    let (s, models) = t.get(Some(&ed.token), "/v1/models").await;
    assert_eq!(s, StatusCode::OK, "{models}");
    assert_eq!(models.as_array().map(Vec::len), Some(1), "{models}");
    assert_editor_clean("models", &models);
    let (s, g) = t.submit(&ed, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    assert_editor_clean("a submit", &g);
    let (s, changes) = t.get(Some(&ed.token), "/v1/changes?after=0").await;
    assert_eq!(s, StatusCode::OK, "{changes}");
    assert_editor_clean("changes", &changes);
    let (s, cancelled) = t.post(Some(&ed.token), &format!("/v1/generations/{}/cancel", id_of(&g)), json!({})).await;
    assert_eq!(s, StatusCode::OK, "{cancelled}");
    assert_editor_clean("a cancel", &cancelled);
    let (s, refused) = t.post(Some(&ed.token), &format!("/v1/generations/{}/cancel", id_of(&g)), json!({})).await;
    assert_eq!(s, StatusCode::CONFLICT, "{refused}");
    assert_editor_clean("a refused cancel", &refused);
    // over the limit: a sentence, no figure
    admin::set_budget(&t.db, Scope::User, Some(&ed.email), Period::Day, 0.10).await.unwrap();
    let (s, over) = t.submit(&ed, &p, "another cat").await;
    assert_eq!((s, over["error"]["code"].as_str()), (StatusCode::PAYMENT_REQUIRED, Some("over_limit")), "{over}");
    assert_editor_clean("the over-limit refusal", &over);
    assert!(!over.to_string().chars().any(|c| c.is_ascii_digit()), "no figure in the refusal: {over}");
}

#[tokio::test]
async fn the_overview_shows_who_is_switched_off_and_how_each_account_is() {
    let mut t = app().await;
    let mgr = t.user("boss", Role::Manager).await;
    let a = t.editor("ann").await;
    let b = t.editor("bob").await;
    let p = t.project(&a, "Drops").await;

    // a switched-off person shows as such
    admin::disable_user(&t.db, &b.email).await.unwrap();
    let body = overview(&t, &mgr).await;
    assert_eq!(person(&body, &b.email)["disabled"], json!(true));
    assert_eq!(person(&body, &a.email)["disabled"], json!(false));

    // in flight: the account's rows being sent (5) or made (1); queued, downloading, processing and done do not count
    let refused_key = Arc::new(FakeProvider::failing(ProviderError::Auth));
    let fake = t.route_to(refused_key.clone()).await;
    for state in [0, 1, 1, 5, 6, 7, 2, 3] {
        row_in_state(&t.db, a.id, &p, fake, state).await;
    }
    let body = overview(&t, &mgr).await;
    let acc = account(&body, "fake-0");
    assert_eq!((acc["provider"].as_str(), acc["enabled"].as_bool(), acc["in_flight"].as_i64()), (Some("revana"), Some(true), Some(3)), "{acc}");
    assert_eq!((&acc["last_fault"], &acc["last_fault_at"]), (&Value::Null, &Value::Null), "{acc}");
    assert_eq!(acc["key_last4"].as_str().map(|k| k.chars().count()), Some(4), "{acc}");

    // a refused key, met by a worker, is noted on the account with its time (the hand-made rows are put out of the
    // workers' way first)
    sqlx::query("UPDATE generations SET state = 3").execute(&t.db).await.unwrap();
    t.start_workers();
    let (s, g) = t.submit(&a, &p, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let deadline = Instant::now() + Duration::from_secs(15);
    let acc = loop {
        let body = overview(&t, &mgr).await;
        let acc = account(&body, "fake-0").clone();
        if !acc["last_fault"].is_null() {
            break acc;
        }
        assert!(Instant::now() < deadline, "the refused key was never noted: {body}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(acc["last_fault"], json!("key refused"), "{acc}");
    let at = acc["last_fault_at"].as_str().unwrap_or_else(|| panic!("a time: {acc}"));
    assert!(at.len() == 20 && at.ends_with('Z') && at.as_bytes()[10] == b'T', "an RFC 3339 UTC time: {at}");
    assert!(refused_key.submits() >= 1);

    // a switched-off account says so
    admin::enable_account(&t.db, "fake-0", false).await.unwrap();
    assert_eq!(account(&overview(&t, &mgr).await, "fake-0")["enabled"], json!(false));

    // the balance check's mismatch is a warning on the account, for managers only
    let wallet = Arc::new(Wallet::default());
    let cfg = (*t.state.cfg).clone();
    let wallet_id = admin::add_provider(&t.db, &cfg, "revana", "wallet", "http://127.0.0.1:9", "made-up-key-0001", &json!({})).await.unwrap();
    t.state.providers.set_adapter(wallet_id, wallet.clone());
    *wallet.usd.lock().unwrap() = 100.0;
    balance::check_all(&t.state).await.unwrap();
    assert!(account(&overview(&t, &mgr).await, "wallet")["warning"].is_null(), "the first check only notes the balance");
    *wallet.usd.lock().unwrap() = 95.0; // 5 USD gone with nothing settled on the account
    balance::check_all(&t.state).await.unwrap();
    let body = overview(&t, &mgr).await;
    let acc = account(&body, "wallet");
    assert_eq!(acc["drift_usd"], json!(5.0), "{acc}");
    assert_eq!(acc["warning"], json!("The provider balance does not match the ledger by 5.00 USD."), "{acc}");
    assert!(acc["drift_at"].as_str().is_some_and(|s| s.ends_with('Z')), "{acc}");
    assert_eq!(account_id(&t.db, "wallet").await, wallet_id);
    let (s, _) = t.get(Some(&a.token), "/v1/admin/overview").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}
