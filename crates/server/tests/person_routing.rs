//! Routing by person (manager side, 2026-11-14): a person put on a key gets that key first for their videos while it is
//! switched on and routed for the model (in the model's list, switched on there, priced); everyone else, and they when
//! it is not, get the model's route in its order. Every fallback rule holds as before: a busy key hands the request on
//! (for that person: to the team default, then down the route, never back), a switched-off key hands its queued
//! requests on, and a create that may have reached the key never moves.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use takes_providers::ProviderError;
use takes_server::admin;
use takes_server::auth::Role;
use uuid::Uuid;

fn busy() -> ProviderError {
    ProviderError::Busy { retry_after: None }
}

/// Busy, asking for a 10 ms wait: a provider busy for ever reaches `max_attempts` quickly.
fn busy_soon() -> ProviderError {
    ProviderError::Busy { retry_after: Some(Duration::from_millis(10)) }
}

/// The team default `a` (first in the route, label `fake-0`) and the key `b` (last, label `fake-1`), both Revana's
/// shape and prices.
async fn default_and_key(t: &TestApp, a: FakeProvider, b: FakeProvider) -> (Arc<FakeProvider>, Arc<FakeProvider>, Uuid, Uuid) {
    let (a, b) = (Arc::new(a), Arc::new(b));
    let a_id = t.route_to(a.clone()).await;
    let b_id = t.route_to_as(b.clone(), "revana", json!({}), REVANA_PRICES, Place::Last).await;
    (a, b, a_id, b_id)
}

/// A manager puts `person` on `key` (`None`: the team default) through the People answer.
async fn put_on(t: &TestApp, person: &TestUser, key: Option<Uuid>) {
    let boss = match sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = 'boss@test.local'").fetch_optional(&t.db).await.unwrap() {
        Some(id) => TestUser { id, email: "boss@test.local".into(), token: admin::session_for(&t.db, id, "test").await.unwrap() },
        None => t.user("boss", Role::Manager).await,
    };
    let (s, v) = t.patch(Some(&boss.token), &format!("/v1/admin/people/{}", person.id), json!({"key_id": key.map(|k| k.to_string())})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
}

async fn queued(t: &TestApp, user: &TestUser, project: &str) -> String {
    let (s, g) = t.submit(user, project, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    g["id"].as_str().unwrap().to_string()
}

fn account_of(row: &Value) -> Uuid {
    row["provider_account_id"].as_str().unwrap_or_else(|| panic!("an account, got {row}")).parse().unwrap()
}

/// The audit rows `rerouted`: (from, to, why).
async fn rerouted(t: &TestApp) -> Vec<(String, String, String)> {
    let rows: Vec<Value> = sqlx::query_scalar("SELECT detail FROM audit_log WHERE action = 'rerouted' ORDER BY id").fetch_all(&t.db).await.unwrap();
    rows.iter().map(|d| (d["from"].as_str().unwrap().to_string(), d["to"].as_str().unwrap().to_string(), d["why"].as_str().unwrap().to_string())).collect()
}

/// The ledger of a generation: (kind, amount, account, detail).
async fn ledger_of(t: &TestApp, id: &str) -> Vec<(String, f64, Uuid, Value)> {
    sqlx::query_as("SELECT kind, amount_usd::float8, provider_account_id, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id")
        .bind(id)
        .fetch_all(&t.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_person_on_key_b_gets_b_and_everyone_else_the_default() {
    let mut t = app().await;
    let (a, b, a_id, b_id) = default_and_key(&t, FakeProvider::new(), FakeProvider::new()).await;
    let (ann, bob) = (t.editor("ann").await, t.editor("bob").await);
    put_on(&t, &ann, Some(b_id)).await;
    let (pa, pb) = (t.project(&ann, "Ann's").await, t.project(&bob, "Bob's").await);
    t.start_workers();
    let (ann_video, bob_video) = (queued(&t, &ann, &pa).await, queued(&t, &bob, &pb).await);
    let ra = t.wait_state(&ann_video, 1, Duration::from_secs(20)).await;
    let rb = t.wait_state(&bob_video, 1, Duration::from_secs(20)).await;
    assert_eq!((account_of(&ra), account_of(&rb)), (b_id, a_id));
    assert_eq!((a.submits(), b.submits()), (1, 1));
    assert_eq!(b.keys(), [ann_video.clone()]);
    assert!(rerouted(&t).await.is_empty());
    // the hold is on the account the request went to
    let ledger = ledger_of(&t, &ann_video).await;
    assert_eq!(ledger.iter().map(|(k, usd, acc, _)| (k.as_str(), *usd, *acc)).collect::<Vec<_>>(), [("hold", 0.45, b_id)]);
    // back on the team default: the default again
    put_on(&t, &ann, None).await;
    let again = queued(&t, &ann, &pa).await;
    assert_eq!(account_of(&t.wait_state(&again, 1, Duration::from_secs(20)).await), a_id);
}

#[tokio::test]
async fn the_models_a_person_sees_follow_their_key() {
    let t = app().await;
    let a = Arc::new(FakeProvider::new());
    let b = Arc::new(FakeProvider::new().with_caps(KIE_CAPS));
    t.route_to(a.clone()).await;
    let b_id = t.route_to_as(b.clone(), "kie", json!({"usd_per_credit": 0.005}), KIE_PRICES, Place::Last).await;
    let (ann, bob) = (t.editor("ann").await, t.editor("bob").await);
    put_on(&t, &ann, Some(b_id)).await;
    let (_, mine) = t.get(Some(&ann.token), "/v1/models").await;
    let (_, theirs) = t.get(Some(&bob.token), "/v1/models").await;
    assert_eq!((mine[0]["caps"].clone(), theirs[0]["caps"].clone()), (json!(KIE_CAPS), json!([])), "{mine} {theirs}");
    // the option only her key has goes with her request to her key, priced at its prices
    let p = t.project(&ann, "Ann's").await;
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "text",
        "prompt": "a cat", "params": {"duration": 5, "resolution": "480p", "return_last_frame": true}, "refs": []});
    let (s, g) = t.submit_body(&ann, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let row = t.row(g["id"].as_str().unwrap()).await;
    assert_eq!((account_of(&row), row["provider"].as_str(), row["held_usd"].as_f64()), (b_id, Some("kie"), Some(0.7)), "{row}");
}

#[tokio::test]
async fn key_b_switched_off_sends_the_persons_videos_to_the_default() {
    let mut t = app().await;
    let (a, b, a_id, b_id) = default_and_key(&t, FakeProvider::new(), FakeProvider::new()).await;
    let ann = t.editor("ann").await;
    put_on(&t, &ann, Some(b_id)).await;
    let p = t.project(&ann, "Ann's").await;
    let waiting = queued(&t, &ann, &p).await;
    assert_eq!(account_of(&t.row(&waiting).await), b_id);
    admin::enable_account(&t.db, &t.label_of(b_id).await, false).await.unwrap();
    // a new request goes to the default at once
    let fresh = queued(&t, &ann, &p).await;
    assert_eq!(account_of(&t.row(&fresh).await), a_id);
    // the one already queued on the key is handed on when a worker comes to it, nothing having been sent
    t.start_workers();
    for id in [&waiting, &fresh] {
        assert_eq!(account_of(&t.wait_state(id, 1, Duration::from_secs(20)).await), a_id);
    }
    assert_eq!((a.submits(), b.submits()), (2, 0));
    assert_eq!(rerouted(&t).await, [("fake-1".to_string(), "fake-0".to_string(), "switched off".to_string())]);
}

#[tokio::test]
async fn key_b_busy_hands_the_request_to_the_default() {
    // fallback_after is 2 in tests; without routing by person b would be last in the route, with nothing after it
    let mut t = app().await;
    let (a, b, a_id, b_id) = default_and_key(&t, FakeProvider::new(), FakeProvider::failing(busy())).await;
    let ann = t.editor("ann").await;
    put_on(&t, &ann, Some(b_id)).await;
    let p = t.project(&ann, "Ann's").await;
    t.start_workers();
    let id = queued(&t, &ann, &p).await;
    let row = t.wait_state(&id, 1, Duration::from_secs(20)).await;
    assert_eq!((account_of(&row), row["attempt"].as_i64()), (a_id, Some(0)), "{row}");
    assert_eq!((a.submits(), b.submits()), (1, 2));
    // the hold on the key released because the request moved, a new one on the default
    let ledger = ledger_of(&t, &id).await;
    assert_eq!(ledger.iter().map(|(k, usd, acc, _)| (k.as_str(), *usd, *acc)).collect::<Vec<_>>(), [("hold", 0.45, b_id), ("release", 0.45, b_id), ("hold", 0.45, a_id)]);
    assert_eq!(ledger[1].3, json!({"why": "rerouted"}));
    assert_eq!(rerouted(&t).await, [("fake-1".to_string(), "fake-0".to_string(), "busy".to_string())]);
}

#[tokio::test]
async fn a_create_that_may_have_reached_key_b_never_moves() {
    // Revana's shape: the first create is cut off, so it may have made a task; the resends answer busy. It stays on the
    // key and ends there: the default is never sent anything (it could be charged twice)
    let mut t = app_with(|c| {
        c.ops_wait = Duration::from_secs(1);
        c.ops_retry = Duration::from_millis(100);
    })
    .await;
    let cut_off = FakeProvider::failing_first(vec![ProviderError::Network("connection reset".into())]).then_failing(busy_soon()).idempotent(true);
    let (a, b, _, b_id) = default_and_key(&t, FakeProvider::new(), cut_off).await;
    let ann = t.editor("ann").await;
    put_on(&t, &ann, Some(b_id)).await;
    let p = t.project(&ann, "Ann's").await;
    t.start_workers();
    let id = queued(&t, &ann, &p).await;
    let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!((row["error_code"].as_str(), account_of(&row)), (Some("provider_busy"), b_id), "{row}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(b.submits() >= 2, "it was sent again on the key ({} submits)", b.submits());
    assert!(b.keys().iter().all(|k| *k == id), "every try under the generation's own key: {:?}", b.keys());
    assert_eq!(a.submits(), 0, "the default was sent nothing");
    assert!(rerouted(&t).await.is_empty());

    // a create cut off by a stop (state 5) on a key without an idempotency key: it fails there, never sent anywhere
    let mut t = app().await;
    let (a, b, _, b_id) = default_and_key(&t, FakeProvider::new(), FakeProvider::new()).await;
    let ann = t.editor("ann").await;
    put_on(&t, &ann, Some(b_id)).await;
    let p = t.project(&ann, "Ann's").await;
    let id = queued(&t, &ann, &p).await;
    sqlx::query("UPDATE generations SET state = 5, lease_until = now() - interval '1 minute', lease_token = gen_random_uuid() WHERE id = $1::uuid")
        .bind(&id)
        .execute(&t.db)
        .await
        .unwrap();
    t.start_workers();
    let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!((row["error_code"].as_str(), account_of(&row)), (Some("submit_unknown"), b_id), "{row}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((a.submits(), b.submits()), (0, 0));
    assert!(rerouted(&t).await.is_empty());
}

#[tokio::test]
async fn the_route_is_never_walked_back_to_the_persons_key() {
    // the route: a (busy), c, then b (busy, ann's key). Ann's order is b, a, c: from b to a, from a to c; c is the end
    let mut t = app().await;
    let (a, c, b) = (Arc::new(FakeProvider::failing(busy())), Arc::new(FakeProvider::new()), Arc::new(FakeProvider::failing(busy())));
    let a_id = t.route_to(a.clone()).await;
    let c_id = t.route_to_as(c.clone(), "revana", json!({}), REVANA_PRICES, Place::Last).await;
    let b_id = t.route_to_as(b.clone(), "revana", json!({}), REVANA_PRICES, Place::Last).await;
    let ann = t.editor("ann").await;
    put_on(&t, &ann, Some(b_id)).await;
    let p = t.project(&ann, "Ann's").await;
    t.start_workers();
    let id = queued(&t, &ann, &p).await;
    let row = t.wait_state(&id, 1, Duration::from_secs(20)).await;
    assert_eq!(account_of(&row), c_id, "{row}");
    assert_eq!((b.submits(), a.submits(), c.submits()), (2, 2, 1));
    assert_eq!(
        rerouted(&t).await,
        [("fake-2".to_string(), "fake-0".to_string(), "busy".to_string()), ("fake-0".to_string(), "fake-1".to_string(), "busy".to_string())]
    );
    let accounts: Vec<Uuid> = ledger_of(&t, &id).await.iter().filter(|r| r.0 == "hold").map(|r| r.2).collect();
    assert_eq!(accounts, [b_id, a_id, c_id]);
}

#[tokio::test]
async fn a_key_that_is_not_routed_for_the_model_is_passed_over() {
    let t = app().await;
    let a = Arc::new(FakeProvider::new());
    let b = Arc::new(FakeProvider::new());
    let a_id = t.route_to(a.clone()).await;
    let b_id = t.route_to_as(b.clone(), "kie", json!({"usd_per_credit": 0.005}), KIE_PRICES, Place::Last).await;
    let ann = t.editor("ann").await;
    put_on(&t, &ann, Some(b_id)).await;
    let p = t.project(&ann, "Ann's").await;
    let label = t.label_of(b_id).await;
    assert_eq!(account_of(&t.row(&queued(&t, &ann, &p).await).await), b_id);
    // switched off in the model's list
    admin::disable_route(&t.db, "seedance-2.5", &label).await.unwrap();
    assert_eq!(account_of(&t.row(&queued(&t, &ann, &p).await).await), a_id);
    admin::add_route(&t.db, "seedance-2.5", &label).await.unwrap();
    assert_eq!(account_of(&t.row(&queued(&t, &ann, &p).await).await), b_id);
    // its provider has no price for the model (a pair without a price would escape the budgets)
    sqlx::query("DELETE FROM price_table WHERE provider = 'kie'").execute(&t.db).await.unwrap();
    let row = t.row(&queued(&t, &ann, &p).await).await;
    assert_eq!((account_of(&row), row["provider"].as_str(), row["held_usd"].as_f64()), (a_id, Some("revana"), Some(0.45)), "{row}");
    // with no route at all there is none for her either
    admin::enable_account(&t.db, &t.label_of(a_id).await, false).await.unwrap();
    let (s, e) = t.submit(&ann, &p, "a dog").await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("no_route")), "{e}");
    assert_eq!((a.submits(), b.submits()), (0, 0));
}
