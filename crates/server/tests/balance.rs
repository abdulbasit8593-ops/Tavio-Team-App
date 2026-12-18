//! The hourly balance check (`balance::check_all`, run by `balance::run` once per `balance_every` with the workers):
//! each enabled provider account's balance is kept as a snapshot and how far it fell since the last one is compared
//! with what the ledger settled on the account in that window (on Revana, plus the change in its open holds). A gap
//! above the account's `drift_tolerance_usd` (default 1.00) is written down for managers; a top-up is not compared.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use sqlx::PgPool;
use takes_providers::{FetchMax, Job, OutFile, Poll, Provider, ProviderError, RefUpload, Uploaded};
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::balance;
use takes_server::cli::{run, Command, ProviderAction};
use uuid::Uuid;

/// A provider account whose balance the test sets; it is never sent a job.
#[derive(Debug, Default)]
struct Wallet {
    usd: Mutex<f64>,
    asked: AtomicU64,
    first_asked: Mutex<Option<Instant>>,
}

impl Wallet {
    fn set(&self, usd: f64) {
        *self.usd.lock().unwrap() = usd;
    }

    /// How many times the balance was asked for.
    fn asked(&self) -> u64 {
        self.asked.load(Ordering::SeqCst)
    }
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
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.first_asked.lock().unwrap().get_or_insert_with(Instant::now);
        Ok(*self.usd.lock().unwrap())
    }
}

/// A provider account called `label` (of `provider`, with `options`) whose balance is the returned wallet's.
async fn account(t: &TestApp, provider: &str, label: &str, options: Value) -> (Uuid, Arc<Wallet>) {
    let cfg = (*t.state.cfg).clone();
    let id = admin::add_provider(&t.db, &cfg, provider, label, "http://127.0.0.1:9", "made-up-key-0001", &options).await.expect("the account");
    let wallet = Arc::new(Wallet::default());
    t.state.providers.set_adapter(id, wallet.clone());
    (id, wallet)
}

/// A spend the ledger settled on `account` now: a hold, its release and its settle (no generation: only the money
/// counts).
async fn settled_on(db: &PgPool, account: Uuid, usd: f64) {
    let hold: i64 = sqlx::query_scalar(
        "INSERT INTO usage_ledger (kind, provider_account_id, provider, model, amount_usd) VALUES ('hold', $1, 'revana', 'seedance-2.5', $2::float8::numeric) RETURNING id",
    )
    .bind(account)
    .bind(usd)
    .fetch_one(db)
    .await
    .unwrap();
    for kind in ["release", "settle"] {
        sqlx::query(
            "INSERT INTO usage_ledger (kind, hold_id, provider_account_id, provider, model, amount_usd) VALUES ($1, $2, $3, 'revana', 'seedance-2.5', $4::float8::numeric)",
        )
        .bind(kind)
        .bind(hold)
        .bind(account)
        .bind(usd)
        .execute(db)
        .await
        .unwrap();
    }
}

/// A queued request of `user` on `account` with an open hold of `usd`; returns its id.
async fn held_on(db: &PgPool, user: Uuid, project: &str, account: Uuid, usd: f64) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO generations (short_id, client_key, user_id, project_id, provider_account_id, provider, model, mode, prompt, params,
           width, height, duration_ms, resolution, has_audio, state, created_at, held_usd)
         VALUES ('g' || nextval('gen_short_seq'), $1, $2, $3::uuid, $4, 'revana', 'seedance-2.5', 'text', 'p', '{}', 720, 1280, 5000, 0, true, 0, now(),
                 $5::float8::numeric)
         RETURNING id",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user)
    .bind(project)
    .bind(account)
    .bind(usd)
    .fetch_one(db)
    .await
    .unwrap()
}

/// The account's snapshots, oldest first: (balance, open holds then).
async fn snapshots(db: &PgPool, account: Uuid) -> Vec<(f64, Option<f64>)> {
    sqlx::query_as("SELECT balance_usd::float8, open_holds_usd::float8 FROM provider_balance_snapshots WHERE provider_account_id = $1 ORDER BY id")
        .bind(account)
        .fetch_all(db)
        .await
        .unwrap()
}

/// The account's drift: the amount, and whether its time is set.
async fn drift(db: &PgPool, account: Uuid) -> (Option<f64>, bool) {
    sqlx::query_as("SELECT drift_usd::float8, drift_at IS NOT NULL FROM provider_accounts WHERE id = $1").bind(account).fetch_one(db).await.unwrap()
}

/// Every `provider_drift` audit row: (subject, detail).
async fn drift_rows(db: &PgPool) -> Vec<(String, Value)> {
    sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = 'provider_drift' ORDER BY id").fetch_all(db).await.unwrap()
}

async fn check(t: &TestApp) {
    balance::check_all(&t.state).await.expect("the balance check runs");
}

async fn list_line(t: &TestApp, label: &str) -> String {
    let lines = admin::list_accounts(&t.db).await.unwrap();
    lines.into_iter().find(|l| l.starts_with(&format!("{label} "))).unwrap_or_else(|| panic!("no line for {label}"))
}

#[tokio::test]
async fn a_balance_that_fell_by_the_settled_spend_is_no_drift() {
    let t = app().await;
    let (main, wallet) = account(&t, "revana", "main", json!({})).await;
    // spent before the first check: outside every window
    settled_on(&t.db, main, 3.0).await;
    wallet.set(100.0);
    check(&t).await;
    assert_eq!(snapshots(&t.db, main).await, [(100.0, Some(0.0))], "the first check only notes the balance");
    wallet.set(100.0);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (None, false), "the spend before the first check is not in the window");

    // 2.50 settled, and the balance fell by as much
    settled_on(&t.db, main, 2.5).await;
    wallet.set(97.5);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (None, false));
    // a gap of exactly the tolerance is still no drift
    settled_on(&t.db, main, 1.0).await;
    wallet.set(95.5);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (None, false));
    assert!(drift_rows(&t.db).await.is_empty());
    assert_eq!(snapshots(&t.db, main).await, [(100.0, Some(0.0)), (100.0, Some(0.0)), (97.5, Some(0.0)), (95.5, Some(0.0))]);
    assert!(!list_line(&t, "main").await.contains("drift"));
}

#[tokio::test]
async fn a_gap_above_the_tolerance_is_written_down_for_managers() {
    let t = app().await;
    let boss = t.user("boss", Role::Manager).await;
    let ed = t.editor("ed").await;
    let (main, wallet) = account(&t, "revana", "main", json!({})).await;
    let (tolerant, lenient) = account(&t, "revana", "tolerant", json!({"drift_tolerance_usd": 5.0})).await;
    wallet.set(100.0);
    lenient.set(100.0);
    check(&t).await;

    // 2.00 settled, but the balance fell 5.00: 3.00 the ledger does not know about
    for (account, w) in [(main, &wallet), (tolerant, &lenient)] {
        settled_on(&t.db, account, 2.0).await;
        w.set(95.0);
    }
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (Some(3.0), true));
    assert_eq!(drift(&t.db, tolerant).await, (None, false), "the account's own tolerance (5.00) holds the same gap");
    assert_eq!(
        drift_rows(&t.db).await,
        [("main".to_string(), json!({"account": main.to_string(), "balance_before": 100.0, "balance_now": 95.0, "fell": 5.0, "settled": 2.0,
                                      "holds_change": 0.0, "difference": 3.0, "tolerance": 1.0}))]
    );
    // a warning in the overview and in `provider list`, and nothing of it for an editor
    let (s, body) = t.get(Some(&boss.token), "/v1/admin/overview").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let acc = body["accounts"].as_array().unwrap().iter().find(|a| a["label"] == "main").expect("the account").clone();
    assert_eq!((&acc["drift_usd"], &acc["warning"]), (&json!(3.0), &json!("The provider balance does not match the ledger by 3.00 USD.")), "{acc}");
    assert!(acc["drift_at"].is_string(), "{acc}");
    assert!(list_line(&t, "main").await.ends_with(" drift: 3.00 USD"), "{}", list_line(&t, "main").await);
    let cfg = (*t.state.cfg).clone();
    let listed = run(Command::Provider { action: ProviderAction::List }, cfg, || Err("no secret".to_string())).await.expect("provider list");
    assert!(listed.lines().any(|l| l.starts_with("main ") && l.ends_with(" drift: 3.00 USD")), "{listed}");
    assert!(listed.lines().any(|l| l.starts_with("tolerant ") && !l.contains("drift")), "{listed}");
    assert_eq!(t.get(Some(&ed.token), "/v1/admin/overview").await.0, StatusCode::FORBIDDEN);

    // the other way round: the balance fell 3.00 less than the ledger says
    settled_on(&t.db, main, 4.0).await;
    wallet.set(94.0);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (Some(-3.0), true));
    assert_eq!(drift_rows(&t.db).await.len(), 2);

    // a later check that matches clears the warning
    settled_on(&t.db, main, 1.0).await;
    wallet.set(93.0);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (None, false));
    assert!(!list_line(&t, "main").await.contains("drift"));
    assert_eq!(drift_rows(&t.db).await.len(), 2, "a match writes no audit row");
}

#[tokio::test]
async fn a_top_up_is_not_compared() {
    let t = app().await;
    let (main, wallet) = account(&t, "kie", "main", json!({"usd_per_credit": 0.005})).await;
    wallet.set(100.0);
    check(&t).await;
    // 2.00 spent, then 52.00 put on the account: the balance rose
    settled_on(&t.db, main, 2.0).await;
    wallet.set(150.0);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (None, false));
    assert!(drift_rows(&t.db).await.is_empty());
    // the new balance is kept, so the next window starts from it
    assert_eq!(snapshots(&t.db, main).await.last(), Some(&(150.0, Some(0.0))));
    settled_on(&t.db, main, 1.0).await;
    wallet.set(149.0);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (None, false));
    // and a real gap after a top-up is still found
    wallet.set(140.0);
    check(&t).await;
    assert_eq!(drift(&t.db, main).await, (Some(9.0), true));
}

#[tokio::test]
async fn revanas_change_in_open_holds_is_counted() {
    let t = app().await;
    let ed = t.editor("ed").await;
    let p = t.project(&ed, "Drops").await;
    let (revana, rw) = account(&t, "revana", "on-revana", json!({})).await;
    let (kie, kw) = account(&t, "kie", "on-kie", json!({"usd_per_credit": 0.005})).await;
    rw.set(100.0);
    kw.set(100.0);
    check(&t).await;

    // 3.00 held on each account and nothing settled; both balances fell 3.00
    let held = held_on(&t.db, ed.id, &p, revana, 3.0).await;
    held_on(&t.db, ed.id, &p, kie, 3.0).await;
    rw.set(97.0);
    kw.set(97.0);
    check(&t).await;
    // Revana reserves a job's money when it is created: its fall is the new holds
    assert_eq!(drift(&t.db, revana).await, (None, false));
    assert_eq!(snapshots(&t.db, revana).await, [(100.0, Some(0.0)), (97.0, Some(3.0))]);
    // Kie charges when a job ends: holds explain nothing there
    assert_eq!(drift(&t.db, kie).await, (Some(3.0), true));
    assert_eq!(drift_rows(&t.db).await.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(), ["on-kie"]);

    // the Revana job ends: its 3.00 reservation goes back and it costs 2.50, so the balance rises by 0.50
    sqlx::query("UPDATE generations SET held_usd = NULL, state = 2 WHERE id = $1").bind(held).execute(&t.db).await.unwrap();
    settled_on(&t.db, revana, 2.5).await;
    rw.set(97.5);
    check(&t).await;
    assert_eq!(drift(&t.db, revana).await, (None, false), "a rise from released holds is compared and matches");
    assert_eq!(drift_rows(&t.db).await.len(), 1);
}

#[tokio::test]
async fn a_switched_off_account_is_skipped() {
    let t = app().await;
    let (off, wallet) = account(&t, "revana", "off", json!({})).await;
    wallet.set(100.0);
    check(&t).await;
    assert_eq!(wallet.asked(), 1);
    admin::enable_account(&t.db, "off", false).await.unwrap();
    wallet.set(90.0);
    check(&t).await;
    assert_eq!(wallet.asked(), 1, "a switched-off account is not asked");
    assert_eq!(snapshots(&t.db, off).await.len(), 1);
    assert_eq!(drift(&t.db, off).await, (None, false));
    assert!(drift_rows(&t.db).await.is_empty());
}

#[tokio::test]
async fn the_check_waits_one_interval_before_its_first_round() {
    let every = Duration::from_millis(1500);
    let mut t = app_with(|c| c.balance_every = every).await;
    let (main, wallet) = account(&t, "revana", "main", json!({})).await;
    wallet.set(100.0);
    let started = Instant::now();
    t.start_workers();

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(wallet.asked(), 0, "nothing is asked before the first interval has passed");
    assert!(snapshots(&t.db, main).await.is_empty());

    // then a round every interval
    let deadline = Instant::now() + Duration::from_secs(20);
    while snapshots(&t.db, main).await.len() < 2 {
        assert!(Instant::now() < deadline, "two rounds within 20 s; asked {} times", wallet.asked());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let first = wallet.first_asked.lock().unwrap().expect("asked once");
    assert!(first.duration_since(started) >= every, "the first round came {:?} after the start", first.duration_since(started));

    // a stop ends the loop at once (a loop that kept running would hold the stop for its 10 s grace)
    let stopping = Instant::now();
    t.stop_server().await;
    assert!(stopping.elapsed() < Duration::from_secs(8), "the stop took {:?}", stopping.elapsed());
    let asked = wallet.asked();
    tokio::time::sleep(every * 2).await;
    assert_eq!(wallet.asked(), asked, "no round after the stop");
}
