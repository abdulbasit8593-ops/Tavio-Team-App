//! The route list and fallback to the next provider (3b Task 12): a request moves to the next account in the model's
//! list only when the first one definitely has no task for it (a busy or no-credit create, a task the provider says
//! failed for a busy reason, an account switched off or whose key wait ran out), within the per-job ceiling and every
//! spending limit, never with a provider-only option, and never after a time-out, a request that may have been sent,
//! a refusal or an invalid input.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_providers::{Failure, Poll, ProviderError, RefLimits};
use takes_server::budgets::{Period, Scope};
use takes_server::cli::{self, Command, RouteAction};
use takes_server::http::generations::generation_view;
use takes_server::{admin, Config};
use uuid::Uuid;

fn kie_options() -> Value {
    json!({"usd_per_credit": 0.005})
}

fn busy() -> ProviderError {
    ProviderError::Busy { retry_after: None }
}

/// Busy, asking for a 10 ms wait (ruling C11): a provider busy for ever reaches `max_attempts` (8) quickly.
fn busy_soon() -> ProviderError {
    ProviderError::Busy { retry_after: Some(Duration::from_millis(10)) }
}

/// `first` (provider `revana`, Revana's prices, label `fake-0`) put first with `route set`, and `second` (provider
/// `kie`, Kie's prices 0.14 / 0.315 and input video 0.085 / 0.19, label `fake-1`) put last with `route add`. Returns
/// both adapters and both account ids.
async fn two_accounts(t: &TestApp, first: FakeProvider, second: FakeProvider) -> (Arc<FakeProvider>, Arc<FakeProvider>, Uuid, Uuid) {
    let (first, second) = (Arc::new(first), Arc::new(second));
    let a = t.route_to(first.clone()).await;
    let b = t.route_to_as(second.clone(), "kie", kie_options(), KIE_PRICES, Place::Last).await;
    (first, second, a, b)
}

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

/// A text request (480p) with these params on top, under a fresh key.
async fn queued_with(t: &TestApp, user: &TestUser, project: &str, extra: &[(&str, Value)]) -> String {
    let mut params = json!({"duration": 5, "resolution": "480p"});
    for (k, v) in extra {
        params[*k] = v.clone();
    }
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": project, "created_at": now_ms(), "model": "seedance-2.5",
        "mode": "text", "prompt": "a cat", "params": params, "refs": []});
    let (s, g) = t.submit_body(user, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    id_of(&g)
}

/// A ledger row: kind, amount, provider, account, detail.
type LedgerRow = (String, f64, String, Uuid, Value);

async fn ledger_of(t: &TestApp, id: &str) -> Vec<LedgerRow> {
    sqlx::query_as("SELECT kind, amount_usd::float8, provider, provider_account_id, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id")
        .bind(id)
        .fetch_all(&t.db)
        .await
        .unwrap()
}

fn moves(rows: &[LedgerRow]) -> Vec<(&str, f64, &str, Uuid)> {
    rows.iter().map(|(k, a, p, acc, _)| (k.as_str(), *a, p.as_str(), *acc)).collect()
}

/// The audit rows `rerouted`: (subject, detail).
async fn rerouted(t: &TestApp) -> Vec<(String, Value)> {
    sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = 'rerouted' ORDER BY id").fetch_all(&t.db).await.unwrap()
}

/// The row's (state, error code, error reason, account).
async fn ended(t: &TestApp, id: &str) -> (Option<i64>, Option<String>, Option<String>, Option<String>) {
    let row = t.row(id).await;
    let text = |k: &str| row[k].as_str().map(str::to_string);
    (row["state"].as_i64(), text("error_code"), text("error_reason"), text("provider_account_id"))
}

/// What the editor's app can receive about their work (the changes feed and the request's view) has no provider key,
/// word, label or figure in it.
async fn assert_editor_sees_no_provider(t: &TestApp, user: &TestUser, id: &str) {
    let (s, feed) = t.get(Some(&user.token), "/v1/changes?after=0").await;
    assert_eq!(s, StatusCode::OK, "{feed}");
    let view = serde_json::to_value(generation_view(&t.db, id.parse().unwrap()).await.unwrap()).unwrap();
    for v in [&feed, &view] {
        for key in all_keys(v) {
            for bad in FORBIDDEN_KEYS {
                assert!(!key.contains(bad), "the editor gets the key {key}: {v}");
            }
        }
        let text = v.to_string().to_lowercase();
        for word in ["kie", "revana", "fake-", "rerouted", "0.45", "0.7"] {
            assert!(!text.contains(word), "the editor can see {word:?}: {text}");
        }
    }
}

#[tokio::test]
async fn a_busy_first_provider_hands_the_request_to_the_next() {
    // fallback_after is 2 in tests
    let mut t = app().await;
    let (first, second, a_id, b_id) = two_accounts(&t, FakeProvider::failing(busy()), FakeProvider::new()).await;
    let (ed, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &ed, &p, "a cat").await;
    let row = t.wait_state(&id, 1, Duration::from_secs(20)).await;
    assert_eq!((row["provider"].as_str(), row["provider_account_id"].as_str()), (Some("kie"), Some(b_id.to_string().as_str())), "{row}");
    assert_eq!((row["attempt"].as_i64(), row["provider_task_id"].as_str(), row["held_usd"].as_f64()), (Some(0), Some("fake_1"), Some(0.7)), "{row}");
    assert_eq!((first.submits(), second.submits()), (2, 1));
    // the new hold is the most the second provider may charge
    assert_eq!(second.jobs()[0].max_cost_usd, Some(0.7));
    // the ledger: the first hold released because the request moved, then a new hold on the second account
    let rows = ledger_of(&t, &id).await;
    assert_eq!(moves(&rows), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id), ("hold", 0.7, "kie", b_id)]);
    assert_eq!(rows[1].4, json!({"why": "rerouted"}));
    // the audit says where it went and why
    let short = row["short_id"].as_str().unwrap().to_string();
    assert_eq!(rerouted(&t).await, [(short, json!({"generation": id, "from": "fake-0", "to": "fake-1", "why": "busy", "hold_usd": 0.7}))]);
    assert_editor_sees_no_provider(&t, &ed, &id).await;
}

#[tokio::test]
async fn a_task_the_provider_says_failed_busy_moves_on_without_a_second_charge() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let failed = Poll::Failed(Failure { code: "provider_busy".into(), reason: "busy".into(), detail: "model_busy: The model is busy.".into() });
    let (first, second, a_id, b_id) = two_accounts(&t, FakeProvider::new().polling(vec![Ok(failed)]), FakeProvider::new().finishing_with(vec![video])).await;
    let (ed, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &ed, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!((row["provider"].as_str(), row["provider_account_id"].as_str(), row["error_code"].as_str()), (Some("kie"), Some(b_id.to_string().as_str()), None), "{row}");
    assert_eq!((first.submits(), second.submits()), (1, 1));
    assert!(first.polls() >= 1);
    assert_eq!(first.fetches(), 0);
    // one charge only: the settle is on the second account, the first hold was released when the request moved
    let rows = ledger_of(&t, &id).await;
    assert_eq!(
        moves(&rows),
        [
            ("hold", 0.45, "revana", a_id),
            ("release", 0.45, "revana", a_id),
            ("hold", 0.7, "kie", b_id),
            ("release", 0.7, "kie", b_id),
            ("settle", 0.3, "kie", b_id),
        ]
    );
    assert_eq!((rows[1].4.clone(), rows[3].4.clone()), (json!({"why": "rerouted"}), json!({"why": "settled"})));
    let audit = rerouted(&t).await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].1["why"], "failed busy");
    assert_editor_sees_no_provider(&t, &ed, &id).await;
}

/// A request on `first` (with an account after it) that ends failed with `code` / `reason`: sent once, never to the
/// second account, never moved, its hold released.
async fn ends_where_it_was_sent(cfg: impl FnOnce(&mut Config), first: FakeProvider, code: &str, reason: &str) {
    let mut t = app_with(cfg).await;
    let (first, second, a_id, _) = two_accounts(&t, first, FakeProvider::new()).await;
    let (ed, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &ed, &p, "a cat").await;
    t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!(ended(&t, &id).await, (Some(3), Some(code.to_string()), Some(reason.to_string()), Some(a_id.to_string())));
    // a while later: still sent once, and never anywhere else
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((first.submits(), second.submits()), (1, 0), "{code}");
    assert!(rerouted(&t).await.is_empty(), "{code}");
    let rows = ledger_of(&t, &id).await;
    assert_eq!(moves(&rows), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id)], "{code}");
    assert_eq!(rows[1].4, json!({"why": "failed"}), "{code}");
}

#[tokio::test]
async fn a_timed_out_or_unknown_request_is_never_sent_elsewhere() {
    // (a) taken, then running for ever: it times out where it is (the provider may still charge for it)
    ends_where_it_was_sent(|c| c.job_timeout = Duration::from_secs(1), FakeProvider::new(), "timeout", "timeout").await;
    // (b) no idempotency key and the create may have arrived (a network error, a 5xx): never resent
    ends_where_it_was_sent(|_| {}, FakeProvider::failing(ProviderError::Network("connection reset".into())).idempotent(false), "submit_unknown", "unknown").await;
    ends_where_it_was_sent(|_| {}, FakeProvider::failing(ProviderError::Http { status: 502, message: "the provider answered 502".into() }), "submit_unknown", "unknown")
        .await;
    // (c) a content refusal: the editor decides
    let refusal = Failure { code: "content_policy".into(), reason: "real_person".into(), detail: "content_policy: real_person".into() };
    ends_where_it_was_sent(|_| {}, FakeProvider::failing(ProviderError::Refused(refusal)), "content_policy", "real_person").await;
    // (d) an input the provider will not take
    ends_where_it_was_sent(|_| {}, FakeProvider::failing(ProviderError::Invalid("the prompt is empty".into())), "invalid_input", "invalid").await;
    // (e) a task the provider says failed for a content reason
    let failed = Poll::Failed(Failure { code: "content_policy".into(), reason: "copyright".into(), detail: "content_policy: copyright".into() });
    ends_where_it_was_sent(|_| {}, FakeProvider::new().polling(vec![Ok(failed)]), "content_policy", "copyright").await;
    // (f) a create cut off by a stop (state 5, no task id) on a provider without an idempotency key: it may have
    // reached the provider, so it is sent nowhere again
    let mut t = app().await;
    let (first, second, a_id, _) = two_accounts(&t, FakeProvider::new(), FakeProvider::new()).await;
    let (ed, p) = editor_with_project(&t).await;
    let id = queued(&t, &ed, &p, "a cat").await;
    sqlx::query("UPDATE generations SET state = 5, lease_until = now() - interval '1 minute', lease_token = gen_random_uuid() WHERE id = $1::uuid")
        .bind(&id)
        .execute(&t.db)
        .await
        .unwrap();
    t.start_workers();
    t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!(ended(&t, &id).await, (Some(3), Some("submit_unknown".to_string()), Some("unknown".to_string()), Some(a_id.to_string())));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((first.submits(), second.submits()), (0, 0));
    assert!(rerouted(&t).await.is_empty());
}

#[tokio::test]
async fn a_create_that_may_have_reached_an_idempotent_provider_is_never_sent_elsewhere() {
    // Revana's shape (an idempotency key): the first create is cut off or answered 5xx, so it may have made a task;
    // it is sent again under the same key. A busy or no-credit answer to such a resend does not say the first create
    // made nothing, so the request never goes to the next account (it could be charged twice); it stays on its own
    // account and ends there
    let reset = || ProviderError::Network("connection reset".into());
    let server_error = || ProviderError::Http { status: 500, message: "the provider answered 500".into() };
    for (cut_off, then, code) in [(reset(), busy_soon(), "provider_busy"), (server_error(), ProviderError::NoCredit, "provider_busy")] {
        let mut t = app_with(|c| {
            c.ops_wait = Duration::from_secs(1);
            c.ops_retry = Duration::from_millis(100);
        })
        .await;
        let first = FakeProvider::failing_first(vec![cut_off.clone()]).then_failing(then.clone()).idempotent(true);
        let (first, second, a_id, _) = two_accounts(&t, first, FakeProvider::new()).await;
        let (ed, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &ed, &p, "a cat").await;
        t.wait_state(&id, 3, Duration::from_secs(20)).await;
        assert_eq!(ended(&t, &id).await, (Some(3), Some(code.to_string()), Some("busy".to_string()), Some(a_id.to_string())), "{cut_off:?} then {then:?}");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(first.submits() >= 2, "{cut_off:?} then {then:?}: it was sent again ({} submits)", first.submits());
        assert_eq!(second.submits(), 0, "{cut_off:?} then {then:?}: sent to the next account");
        assert!(first.keys().iter().all(|k| *k == id), "every try under the generation's own key: {:?}", first.keys());
        assert!(rerouted(&t).await.is_empty(), "{cut_off:?} then {then:?}");
        assert_eq!(moves(&ledger_of(&t, &id).await), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id)], "{cut_off:?} then {then:?}");
    }
}

#[tokio::test]
async fn a_provider_only_option_keeps_the_request_where_it_is() {
    // the first account has Kie's provider-only options and is busy for ever; the request switches one on. Ruling C19:
    // it never moves, whether or not the next account has the option too
    let none: &'static [&'static str] = &[];
    for (option, next_caps) in [("return_last_frame", none), ("web_search", KIE_CAPS)] {
        let mut t = app().await;
        let (first, second, a_id, _) = two_accounts(&t, FakeProvider::failing(busy_soon()).with_caps(KIE_CAPS), FakeProvider::new().with_caps(next_caps)).await;
        let (ed, p) = editor_with_project(&t).await;
        let (_, models) = t.get(Some(&ed.token), "/v1/models").await;
        assert_eq!(models[0]["caps"], json!(KIE_CAPS), "{models}");
        t.start_workers();
        let id = queued_with(&t, &ed, &p, &[(option, json!(true))]).await;
        assert_eq!(t.row(&id).await["params"][option], json!(true), "{option} is kept with the request");
        t.wait_state(&id, 3, Duration::from_secs(20)).await;
        assert_eq!(ended(&t, &id).await, (Some(3), Some("provider_busy".to_string()), Some("busy".to_string()), Some(a_id.to_string())), "{option}");
        assert_eq!((first.submits(), second.submits()), (8, 0), "{option}");
        assert!(rerouted(&t).await.is_empty(), "{option}");
        assert_eq!(moves(&ledger_of(&t, &id).await), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id)], "{option}");
    }
}

/// The first account busy for ever, the second after it (made with `second`); a request with `extra` params ends
/// provider_busy on the first account and the second is never sent anything.
async fn stays_busy_on_the_first(t: &mut TestApp, second: FakeProvider, extra: &[(&str, Value)], limit: Option<f64>) {
    let (first, second, a_id, _) = two_accounts(t, FakeProvider::failing(busy_soon()), second).await;
    let (ed, p) = editor_with_project(t).await;
    if let Some(usd) = limit {
        admin::set_budget(&t.db, Scope::User, Some(&ed.email), Period::Day, usd).await.unwrap();
    }
    t.start_workers();
    let id = queued_with(t, &ed, &p, extra).await;
    t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!(ended(t, &id).await, (Some(3), Some("provider_busy".to_string()), Some("busy".to_string()), Some(a_id.to_string())));
    assert_eq!((first.submits(), second.submits()), (8, 0));
    assert!(rerouted(t).await.is_empty());
    // nothing of a move reached the ledger: the first hold, released when the request failed
    let rows = ledger_of(t, &id).await;
    assert_eq!(moves(&rows), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id)]);
    assert_eq!(rows[1].4, json!({"why": "failed"}));
}

#[tokio::test]
async fn the_ceiling_and_the_limits_hold_for_the_second_provider_too() {
    // the second hold (0.70) above 1.2 x the first (0.54)
    let mut t = app_with(|c| c.fallback_factor = 1.2).await;
    stays_busy_on_the_first(&mut t, FakeProvider::new(), &[], None).await;
    // inside the ceiling (2.0 x 0.45 = 0.90), but a day limit of 0.50 for the person: 0.45 is held, 0.70 would pass it
    let mut t = app().await;
    stays_busy_on_the_first(&mut t, FakeProvider::new(), &[], Some(0.50)).await;
    // ruling C4: the old hold is released before the limit is checked, so it never counts twice (a day limit of 1.00:
    // 0.70 fits, 0.45 + 0.70 would not)
    let mut t = app().await;
    let (first, second, a_id, b_id) = two_accounts(&t, FakeProvider::failing(busy_soon()), FakeProvider::new()).await;
    let (ed, p) = editor_with_project(&t).await;
    admin::set_budget(&t.db, Scope::User, Some(&ed.email), Period::Day, 1.00).await.unwrap();
    t.start_workers();
    let id = queued(&t, &ed, &p, "a cat").await;
    t.wait_state(&id, 1, Duration::from_secs(20)).await;
    assert_eq!((first.submits(), second.submits()), (2, 1));
    assert_eq!(moves(&ledger_of(&t, &id).await), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id), ("hold", 0.7, "kie", b_id)]);
    // an auto duration is held at each provider's own auto length: 5 s on the first (0.45), 30 s on Kie (4.20, above
    // the ceiling): it stays
    let mut t = app().await;
    stays_busy_on_the_first(&mut t, FakeProvider::new().with_auto_seconds(30), &[("duration", json!("auto"))], None).await;
    // the same with Kie holding 5 s (0.70, inside the ceiling): it moves
    let mut t = app().await;
    let (first, second, a_id, b_id) = two_accounts(&t, FakeProvider::failing(busy_soon()), FakeProvider::new().with_auto_seconds(5)).await;
    let (ed, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued_with(&t, &ed, &p, &[("duration", json!("auto"))]).await;
    t.wait_state(&id, 1, Duration::from_secs(20)).await;
    assert_eq!((first.submits(), second.submits()), (2, 1));
    assert_eq!(moves(&ledger_of(&t, &id).await), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id), ("hold", 0.7, "kie", b_id)]);
}

#[tokio::test]
async fn a_switched_off_account_hands_its_queued_requests_on() {
    let mut t = app().await;
    let (first, second, a_id, b_id) = two_accounts(&t, FakeProvider::new(), FakeProvider::new()).await;
    let (ed, p) = editor_with_project(&t).await;
    let id = queued(&t, &ed, &p, "a cat").await;
    admin::enable_account(&t.db, &t.label_of(a_id).await, false).await.unwrap();
    t.start_workers();
    let row = t.wait_state(&id, 1, Duration::from_secs(20)).await;
    assert_eq!((row["provider"].as_str(), row["provider_account_id"].as_str()), (Some("kie"), Some(b_id.to_string().as_str())), "{row}");
    assert_eq!((first.submits(), second.submits()), (0, 1));
    assert_eq!(moves(&ledger_of(&t, &id).await), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id), ("hold", 0.7, "kie", b_id)]);
    let audit = rerouted(&t).await;
    assert_eq!(audit.len(), 1);
    assert_eq!((audit[0].1["from"].as_str(), audit[0].1["to"].as_str(), audit[0].1["why"].as_str()), (Some("fake-0"), Some("fake-1"), Some("switched off")));
}

#[tokio::test]
async fn no_credit_moves_on_at_once_and_a_refused_key_once_its_wait_ran_out() {
    // ruling C3: an account without credit offers the request to the next one at the first answer
    {
        let mut t = app_with(|c| c.ops_wait = Duration::from_secs(300)).await;
        let (first, second, a_id, b_id) = two_accounts(&t, FakeProvider::failing(ProviderError::NoCredit), FakeProvider::new()).await;
        let (ed, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &ed, &p, "a cat").await;
        let row = t.wait_state(&id, 1, Duration::from_secs(20)).await;
        assert_eq!(row["provider_account_id"].as_str(), Some(b_id.to_string().as_str()), "{row}");
        assert_eq!((first.submits(), second.submits()), (1, 1));
        assert_eq!(moves(&ledger_of(&t, &id).await), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id), ("hold", 0.7, "kie", b_id)]);
        assert_eq!(rerouted(&t).await[0].1["why"], "no credit");
        let fault: Option<String> = sqlx::query_scalar("SELECT last_fault FROM provider_accounts WHERE id = $1").bind(a_id).fetch_one(&t.db).await.unwrap();
        assert_eq!(fault.as_deref(), Some("no credit"));
    }
    // a refused key may be fixed: the request waits on its own account first, and moves once the ops wait has run out
    {
        let mut t = app_with(|c| {
            c.ops_wait = Duration::from_secs(1);
            c.ops_retry = Duration::from_millis(100);
        })
        .await;
        let (first, second, _, b_id) = two_accounts(&t, FakeProvider::failing(ProviderError::Auth), FakeProvider::new()).await;
        let (ed, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &ed, &p, "a cat").await;
        let row = t.wait_state(&id, 1, Duration::from_secs(20)).await;
        assert_eq!(row["provider_account_id"].as_str(), Some(b_id.to_string().as_str()), "{row}");
        assert!(first.submits() >= 2, "it waited on its own account first ({} submits)", first.submits());
        assert_eq!(second.submits(), 1);
        assert_eq!(rerouted(&t).await[0].1["why"], "key refused");
        let moved_after: f64 = sqlx::query_scalar(
            "SELECT extract(epoch FROM (SELECT at FROM audit_log WHERE action = 'rerouted') - received_at)::float8 FROM generations WHERE id = $1::uuid",
        )
        .bind(&id)
        .fetch_one(&t.db)
        .await
        .unwrap();
        assert!(moved_after >= 1.0, "it moved after {moved_after} s");
    }
}

#[tokio::test]
async fn a_reference_too_big_for_the_next_provider_keeps_the_request_where_it_is() {
    let mut t = app().await;
    let small = RefLimits { image_bytes: 1_000, video_bytes: 1_000, audio_bytes: 1_000 };
    let (first, second, a_id, b_id) =
        two_accounts(&t, FakeProvider::failing(busy_soon()).with_ref_limits(KIE_REF_LIMITS), FakeProvider::new().with_ref_limits(small)).await;
    let (ed, p) = editor_with_project(&t).await;
    let picture = png(256, 256);
    assert!(picture.len() > 1_000, "the picture is {} bytes", picture.len());
    let img = t.upload_ref(&ed.token, &picture, "png").await;
    t.start_workers();
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "refs",
        "prompt": "she waves", "params": {"duration": 5, "resolution": "480p"}, "refs": [{"role": "image", "hash": img, "name": "Her"}]});
    let (s, g) = t.submit_body(&ed, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let with_picture = id_of(&g);
    // a request without the picture moves on: the picture is what keeps the other one where it is
    let plain = queued(&t, &ed, &p, "a dog").await;
    let row = t.wait_state(&plain, 1, Duration::from_secs(20)).await;
    assert_eq!(row["provider_account_id"].as_str(), Some(b_id.to_string().as_str()), "{row}");
    t.wait_state(&with_picture, 3, Duration::from_secs(20)).await;
    assert_eq!(ended(&t, &with_picture).await, (Some(3), Some("provider_busy".to_string()), Some("busy".to_string()), Some(a_id.to_string())));
    assert_eq!((second.submits(), second.uploads()), (1, 0), "the picture never went to the second account");
    assert_eq!(first.submits(), 2 + 8);
}

#[tokio::test]
async fn a_busy_upload_never_moves_the_request() {
    // fast-A decision: a fallback is tried only when the create itself answers busy, never when an upload does
    let mut t = app().await;
    let (first, second, a_id, _) = two_accounts(&t, FakeProvider::new().failing_uploads(busy_soon()), FakeProvider::new()).await;
    let (ed, p) = editor_with_project(&t).await;
    let img = t.upload_ref(&ed.token, &png(64, 64), "png").await;
    t.start_workers();
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "refs",
        "prompt": "she waves", "params": {"duration": 5, "resolution": "480p"}, "refs": [{"role": "image", "hash": img, "name": "Her"}]});
    let (s, g) = t.submit_body(&ed, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = id_of(&g);
    t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!(ended(&t, &id).await, (Some(3), Some("provider_busy".to_string()), Some("busy".to_string()), Some(a_id.to_string())));
    assert_eq!((first.uploads(), first.submits()), (8, 0), "every try stopped at the upload");
    assert_eq!((second.uploads(), second.submits()), (0, 0));
    assert!(rerouted(&t).await.is_empty());
    assert_eq!(moves(&ledger_of(&t, &id).await), [("hold", 0.45, "revana", a_id), ("release", 0.45, "revana", a_id)]);
}

#[tokio::test]
async fn the_route_commands() {
    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let a = admin::add_provider(&t.db, &cfg, "revana", "a", "https://api.revana.example", "key-aaaa1111", &json!({})).await.unwrap();
    let b = admin::add_provider(&t.db, &cfg, "kie", "b", "https://api.kie.example", "key-bbbb2222", &kie_options()).await.unwrap();
    let run = |action: RouteAction| cli::run(Command::Route { action }, cfg.clone(), || unreachable!("a route command reads no key"));
    let model = || "seedance-2.5".to_string();
    let list = || async { admin::list_routes(&t.db, "seedance-2.5").await.unwrap() };
    let first = || async { t.state.providers.route(&t.db, "seedance-2.5").await.unwrap().account_id };
    assert_eq!(run(RouteAction::List { model: model() }).await.unwrap(), "seedance-2.5 has no route");
    admin::set_price(&t.db, "revana", "seedance-2.5", REVANA_PRICES.per_second, REVANA_PRICES.video_input).await.unwrap();
    assert_eq!(run(RouteAction::Set { model: model(), account: "a".into() }).await.unwrap(), "seedance-2.5 now goes to a");
    // b's provider has no price for the model yet: refused, nothing written
    let e = admin::add_route(&t.db, "seedance-2.5", "b").await.unwrap_err();
    assert_eq!((e.status, e.code), (StatusCode::UNPROCESSABLE_ENTITY, "no_price"));
    assert_eq!(run(RouteAction::Add { model: model(), account: "b".into() }).await.unwrap_err(), "That model has no price for this provider yet. Set one first.");
    assert_eq!(list().await, ["1 a revana on"]);
    admin::set_price(&t.db, "kie", "seedance-2.5", KIE_PRICES.per_second, KIE_PRICES.video_input).await.unwrap();
    // route add: last in the list, the fallback
    assert_eq!(run(RouteAction::Add { model: model(), account: "b".into() }).await.unwrap(), "b is now last in the list of seedance-2.5");
    assert_eq!(list().await, ["1 a revana on", "2 b kie on"]);
    assert_eq!(run(RouteAction::List { model: model() }).await.unwrap(), "1 a revana on\n2 b kie on");
    assert_eq!(first().await, a);
    // route set: first
    admin::set_route(&t.db, "seedance-2.5", "b").await.unwrap();
    assert_eq!(list().await, ["1 b kie on", "2 a revana on"]);
    assert_eq!(first().await, b);
    // route disable: the entry stays, switched off, and the next one serves
    assert_eq!(run(RouteAction::Disable { model: model(), account: "b".into() }).await.unwrap(), "b is switched off in the list of seedance-2.5");
    assert_eq!(list().await, ["1 b kie off", "2 a revana on"]);
    assert_eq!(first().await, a);
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM model_policy").fetch_one(&t.db).await.unwrap();
    assert_eq!(entries, 2);
    // route add switches it on again, at the end
    admin::add_route(&t.db, "seedance-2.5", "b").await.unwrap();
    assert_eq!(list().await, ["1 a revana on", "2 b kie on"]);
    // a switched-off account shows off too
    admin::enable_account(&t.db, "a", false).await.unwrap();
    assert_eq!(list().await, ["1 a revana off", "2 b kie on"]);
    assert_eq!(first().await, b);
    // refusals
    admin::add_provider(&t.db, &cfg, "revana", "c", "https://api.revana.example", "key-cccc3333", &json!({})).await.unwrap();
    let e = admin::disable_route(&t.db, "seedance-2.5", "c").await.unwrap_err();
    assert_eq!((e.status, e.code, e.message.as_str()), (StatusCode::NOT_FOUND, "not_found", "That account is not in the model's list."));
    assert_eq!(admin::add_route(&t.db, "seedance-2.5", "nobody").await.unwrap_err().code, "not_found");
    assert_eq!(admin::disable_route(&t.db, "seedance-2.5", "nobody").await.unwrap_err().code, "not_found");
    assert_eq!(admin::add_route(&t.db, "nope", "a").await.unwrap_err().code, "unknown_model");
    assert_eq!(admin::list_routes(&t.db, "nope").await.unwrap_err().code, "unknown_model");
    // each change is in the audit, never a key
    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action LIKE 'route_%' ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(actions, ["route_set", "route_added", "route_set", "route_disabled", "route_added"]);
    let audit: String = sqlx::query_scalar("SELECT string_agg((audit_log.*)::text, ' ') FROM audit_log").fetch_one(&t.db).await.unwrap();
    assert!(!audit.contains("aaaa1111") && !audit.contains("bbbb2222"), "{audit}");
}
