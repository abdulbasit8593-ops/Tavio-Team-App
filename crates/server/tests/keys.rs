//! Keys (manager side, 2026-11-14): a manager adds a provider key (Revana or Kie) under a label, sees its balance, how
//! many people are put on it, what it has in flight and what it spent; makes one key the team default, replaces a key,
//! switches it off or renames it, and asks for its balance again. Each key is a provider account at the provider's
//! standard address (here the stand-in's), priced and routed for `seedance-2.5`. The key text never comes back: not in
//! an answer, an audit row, a log line, an error or a `Debug` output.

mod common;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use common::*;
use takes_server::auth::Role;
use takes_server::http::keys::NewKeyBody;
use takes_server::{admin, crypto};
use uuid::Uuid;

/// The stand-in's key (made up). Long, so its last four characters (shown on purpose) say nothing of the rest.
const GOOD_KEY: &str = "mgr-test-secret-key-7Q2X";
const WRONG_KEY: &str = "mgr-wrong-secret-key-9Z4W";
/// What no answer, row, line or error may hold.
const SECRETS: [&str; 4] = [GOOD_KEY, WRONG_KEY, "test-secret-key", "wrong-secret-key"];

/// Everything the server logs in this test binary (every level down to debug).
fn captured_logs() -> Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let sink = Sink(buf.clone());
        let _ = tracing_subscriber::fmt().with_max_level(tracing::Level::DEBUG).with_ansi(false).with_writer(move || sink.clone()).try_init();
        buf
    })
    .clone()
}

#[derive(Clone)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("the log buffer").extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A server whose provider addresses are a stand-in's (it takes `GOOD_KEY`), and a manager.
struct Keys {
    t: TestApp,
    boss: TestUser,
    api: String,
    _standin: takes_standin::Standin,
    _videos: tempfile::TempDir,
}

async fn keys_app() -> Keys {
    captured_logs();
    let videos = tempfile::Builder::new().prefix("standin ").tempdir().unwrap();
    let tall = tiny_mp4(videos.path(), 1, 720, 1280, false).await;
    let standin = takes_standin::serve(takes_standin::Options {
        api: "127.0.0.1:0".parse().unwrap(),
        files: "127.0.0.1:0".parse().unwrap(),
        samples: vec![tall],
        job_ms: 50,
        key: GOOD_KEY.to_string(),
    })
    .await
    .expect("the stand-in starts");
    let api = standin.api.clone();
    let t = app_with(|c| {
        c.revana_url = api.clone();
        c.kie_url = api.clone();
        c.kie_upload_url = api.clone();
    })
    .await;
    let boss = t.user("boss", Role::Manager).await;
    Keys { t, boss, api, _standin: standin, _videos: videos }
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_else(|| panic!("an error body, got {v}"))
}

fn assert_no_secret(what: &str, text: &str) {
    for s in SECRETS {
        assert!(!text.contains(s), "{what} holds {s:?}: {text}");
    }
}

impl Keys {
    async fn add(&self, body: Value) -> (StatusCode, Value) {
        let (s, v) = self.t.post(Some(&self.boss.token), "/v1/admin/keys", body).await;
        assert_no_secret("the answer", &v.to_string());
        (s, v)
    }

    /// Adds a key and returns its id.
    async fn added(&self, body: Value) -> Uuid {
        let (s, v) = self.add(body.clone()).await;
        assert_eq!(s, StatusCode::CREATED, "{body}: {v}");
        v["id"].as_str().unwrap().parse().unwrap()
    }

    async fn keys(&self) -> Value {
        let (s, v) = self.t.get(Some(&self.boss.token), "/v1/admin/keys").await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_no_secret("the keys answer", &v.to_string());
        v
    }

    async fn route(&self) -> Vec<String> {
        admin::list_routes(&self.t.db, "seedance-2.5").await.unwrap()
    }

    async fn snapshots(&self, account: Uuid) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM provider_balance_snapshots WHERE provider_account_id = $1").bind(account).fetch_one(&self.t.db).await.unwrap()
    }

    /// The newest balance snapshot's time in ms.
    async fn balance_at(&self, account: Uuid) -> i64 {
        sqlx::query_scalar("SELECT (extract(epoch FROM max(at)) * 1000)::bigint FROM provider_balance_snapshots WHERE provider_account_id = $1")
            .bind(account)
            .fetch_one(&self.t.db)
            .await
            .unwrap()
    }
}

/// Audit rows of `action`: (user, actor, subject, detail).
async fn audits(t: &TestApp, action: &str) -> Vec<(Option<Uuid>, String, String, Value)> {
    sqlx::query_as("SELECT user_id, actor, subject, detail FROM audit_log WHERE action = $1 ORDER BY id").bind(action).fetch_all(&t.db).await.unwrap()
}

/// An editor's new request: the account it was given.
async fn goes_to(t: &TestApp, ed: &TestUser, project: &str) -> Uuid {
    let (s, g) = t.submit(ed, project, "a cat").await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    t.row(g["id"].as_str().unwrap()).await["provider_account_id"].as_str().unwrap().parse().unwrap()
}

#[tokio::test]
async fn a_manager_adds_a_revana_key_then_a_kie_key() {
    let k = keys_app().await;
    let t = &k.t;
    // Revana already has prices of its own: they stay
    admin::set_price(&t.db, "revana", "seedance-2.5", &[("480p", 0.10), ("720p", 0.25)], &[("480p", 0.07), ("720p", 0.16)]).await.unwrap();

    let (s, v) = k.add(json!({"provider": "revana", "label": " Revana main ", "key": GOOD_KEY})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let main: Uuid = v["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        v,
        json!({"id": main.to_string(), "provider": "revana", "label": "Revana main", "key_last4": "7Q2X", "enabled": true, "is_default": true,
               "people": 0, "in_flight": 0, "last_fault": null, "balance_usd": 100.0, "balance_at": k.balance_at(main).await,
               "spent_today_usd": 0.0, "spent_week_usd": 0.0, "spent_month_usd": 0.0, "spent_total_usd": 0.0})
    );
    assert!((v["balance_at"].as_i64().unwrap() - now_ms()).abs() < 60_000);
    // the account is at the provider's standard address, sealed, routed first
    let (provider, base_url, options, enc): (String, String, Value, Vec<u8>) =
        sqlx::query_as("SELECT provider, base_url, options, key_enc FROM provider_accounts WHERE id = $1").bind(main).fetch_one(&t.db).await.unwrap();
    assert_eq!((provider.as_str(), base_url.as_str(), options), ("revana", k.api.as_str(), json!({})));
    assert_eq!(crypto::open(&t.state.cfg.master_key, &enc).unwrap(), GOOD_KEY.as_bytes());
    assert_eq!(k.route().await, ["1 Revana main revana on"]);
    let price: Value = sqlx::query_scalar("SELECT usd_per_second FROM price_table WHERE provider = 'revana'").fetch_one(&t.db).await.unwrap();
    assert_eq!(price, json!({"480p": 0.10, "720p": 0.25}), "a price already set is kept");

    // Kie: the credit rate is kept with the account, uploads go to Kie's upload host, Kie gets the list prices and the
    // key goes last in the route
    let (s, v) = k.add(json!({"provider": "kie", "label": "Kie spare", "key": GOOD_KEY, "usd_per_credit": 0.005})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let spare: Uuid = v["id"].as_str().unwrap().parse().unwrap();
    assert_eq!((v["provider"].as_str(), v["is_default"].as_bool(), v["balance_usd"].as_f64()), (Some("kie"), Some(false), Some(100.0)), "{v}");
    let (base_url, options): (String, Value) = sqlx::query_as("SELECT base_url, options FROM provider_accounts WHERE id = $1").bind(spare).fetch_one(&t.db).await.unwrap();
    assert_eq!((base_url.as_str(), options), (k.api.as_str(), json!({"usd_per_credit": 0.005, "upload_base": k.api})));
    let (per_second, video_input): (Value, Value) =
        sqlx::query_as("SELECT usd_per_second, video_input FROM price_table WHERE provider = 'kie' AND model = 'seedance-2.5'").fetch_one(&t.db).await.unwrap();
    assert_eq!((per_second, video_input), (json!({"480p": 0.14, "720p": 0.315}), json!({"480p": 0.085, "720p": 0.19})));
    assert_eq!(k.route().await, ["1 Revana main revana on", "2 Kie spare kie on"]);
    // a credit rate given for Revana is ignored
    let other = k.added(json!({"provider": "revana", "label": "Revana spare", "key": GOOD_KEY, "usd_per_credit": 0.9})).await;
    let options: Value = sqlx::query_scalar("SELECT options FROM provider_accounts WHERE id = $1").bind(other).fetch_one(&t.db).await.unwrap();
    assert_eq!(options, json!({}));

    // the list: the default first, then by label; and the providers a manager can add
    let all = k.keys().await;
    let labels: Vec<&str> = all["keys"].as_array().unwrap().iter().map(|x| x["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Revana main", "Kie spare", "Revana spare"]);
    assert_eq!(all["providers"], json!(["revana", "kie"]));
    // a request goes to the default
    let ed = t.editor("ed").await;
    let p = t.project(&ed, "Drops").await;
    assert_eq!(goes_to(t, &ed, &p).await, main);
    // the audit names the manager for every step
    for (action, n) in [("provider_added", 3), ("price_set", 1), ("route_set", 1), ("route_added", 2)] {
        let rows = audits(t, action).await;
        let ours: Vec<_> = rows.iter().filter(|r| r.0 == Some(k.boss.id)).collect();
        assert_eq!(ours.len(), n, "{action}: {rows:?}");
        assert!(ours.iter().all(|r| r.1 == "human"), "{action}: {rows:?}");
    }
    assert_eq!(audits(t, "price_set").await.last().unwrap().2, "kie/seedance-2.5");
}

#[tokio::test]
async fn what_adding_a_key_refuses() {
    let k = keys_app().await;
    let t = &k.t;
    k.added(json!({"provider": "revana", "label": "Revana main", "key": GOOD_KEY})).await;
    let count = || async { sqlx::query_scalar::<_, i64>("SELECT count(*) FROM provider_accounts").fetch_one(&t.db).await.unwrap() };
    for (body, status, want) in [
        (json!({"provider": "kie", "label": "Kie", "key": GOOD_KEY}), StatusCode::UNPROCESSABLE_ENTITY, "bad_provider_options"),
        (json!({"provider": "kie", "label": "Kie", "key": GOOD_KEY, "usd_per_credit": 0}), StatusCode::UNPROCESSABLE_ENTITY, "bad_provider_options"),
        (json!({"provider": "kie", "label": "Kie", "key": GOOD_KEY, "usd_per_credit": -1}), StatusCode::UNPROCESSABLE_ENTITY, "bad_provider_options"),
        (json!({"provider": "kie", "label": "Kie", "key": GOOD_KEY, "usd_per_credit": "0.005"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_provider_options"),
        (json!({"provider": "higgsfield", "label": "H", "key": GOOD_KEY}), StatusCode::UNPROCESSABLE_ENTITY, "bad_provider"),
        (json!({"label": "H", "key": GOOD_KEY}), StatusCode::UNPROCESSABLE_ENTITY, "bad_provider"),
        (json!({"provider": "revana", "label": "  ", "key": GOOD_KEY}), StatusCode::UNPROCESSABLE_ENTITY, "bad_label"),
        (json!({"provider": "revana", "key": GOOD_KEY}), StatusCode::UNPROCESSABLE_ENTITY, "bad_label"),
        (json!({"provider": "revana", "label": "l".repeat(81), "key": GOOD_KEY}), StatusCode::UNPROCESSABLE_ENTITY, "bad_label"),
        (json!({"provider": "revana", "label": "Short", "key": "short"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_key"),
        (json!({"provider": "revana", "label": "None"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_key"),
        (json!({"provider": "revana", "label": "Number", "key": 12345678901_i64}), StatusCode::UNPROCESSABLE_ENTITY, "bad_key"),
        (json!({"provider": "revana", "label": "Revana main", "key": GOOD_KEY}), StatusCode::CONFLICT, "label_taken"),
        (json!(["revana", GOOD_KEY]), StatusCode::UNPROCESSABLE_ENTITY, "bad_request"),
    ] {
        let (s, e) = k.add(body.clone()).await;
        assert_eq!((s, code(&e)), (status, want), "{body}: {e}");
        assert!(e["error"]["message"].as_str().is_some_and(|m| !m.is_empty()), "{e}");
    }
    let (s, e) = t.send_raw("POST", "/v1/admin/keys", Some(&k.boss.token), format!("{{\"key\": \"{GOOD_KEY}\", ").into_bytes()).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_request"), "{e}");
    assert_no_secret("a broken body's answer", &e.to_string());
    assert_eq!(count().await, 1, "a refusal writes no account");
    assert_eq!(k.route().await, ["1 Revana main revana on"]);
    let kie_prices: i64 = sqlx::query_scalar("SELECT count(*) FROM price_table WHERE provider = 'kie'").fetch_one(&t.db).await.unwrap();
    assert_eq!(kie_prices, 0);
}

#[tokio::test]
async fn a_refused_key_is_kept_with_its_fault_until_it_is_replaced() {
    let k = keys_app().await;
    let t = &k.t;
    let (s, v) = k.add(json!({"provider": "revana", "label": "Revana main", "key": WRONG_KEY})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id: Uuid = v["id"].as_str().unwrap().parse().unwrap();
    assert_eq!((v["last_fault"].as_str(), v["balance_usd"].clone(), v["balance_at"].clone(), v["key_last4"].as_str()), (Some("key refused"), Value::Null, Value::Null, Some("9Z4W")), "{v}");
    assert_eq!(k.snapshots(id).await, 0);
    // routed all the same (a manager may fix the key in a moment)
    assert_eq!(k.route().await, ["1 Revana main revana on"]);

    let (s, v) = t.post(Some(&k.boss.token), &format!("/v1/admin/keys/{id}/key"), json!({"key": GOOD_KEY})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_no_secret("the rotate answer", &v.to_string());
    assert_eq!((v["key_last4"].as_str(), v["last_fault"].clone(), v["balance_usd"].as_f64()), (Some("7Q2X"), Value::Null, Some(100.0)), "{v}");
    let (enc, rev): (Vec<u8>, i32) = sqlx::query_as("SELECT key_enc, rev FROM provider_accounts WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    assert_eq!((crypto::open(&t.state.cfg.master_key, &enc).unwrap(), rev), (GOOD_KEY.as_bytes().to_vec(), 1));
    // the workers' adapter is built again with it (the existing rotate: no restart)
    let route = t.state.providers.by_account(&t.db, id).await.unwrap();
    assert_eq!(route.provider.balance().await.unwrap(), 100.0);
    assert_eq!(
        audits(t, "provider_key_rotated").await,
        [(Some(k.boss.id), "human".to_string(), "Revana main".to_string(), json!({"account": id.to_string(), "last4": "7Q2X"}))]
    );
    for (body, status, want) in [(json!({"key": "short"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_key"), (json!({}), StatusCode::UNPROCESSABLE_ENTITY, "bad_key")] {
        let (s, e) = t.post(Some(&k.boss.token), &format!("/v1/admin/keys/{id}/key"), body.clone()).await;
        assert_eq!((s, code(&e)), (status, want), "{body}: {e}");
    }
    for missing in [Uuid::new_v4().to_string(), "nope".to_string()] {
        let (s, e) = t.post(Some(&k.boss.token), &format!("/v1/admin/keys/{missing}/key"), json!({"key": GOOD_KEY})).await;
        assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "no_such_key"), "{missing}: {e}");
    }
}

#[tokio::test]
async fn a_key_is_renamed_switched_off_and_made_the_default() {
    let k = keys_app().await;
    let t = &k.t;
    let main = k.added(json!({"provider": "revana", "label": "Revana main", "key": GOOD_KEY})).await;
    let spare = k.added(json!({"provider": "kie", "label": "Kie spare", "key": GOOD_KEY, "usd_per_credit": 0.005})).await;
    let ed = t.editor("ed").await;
    let p = t.project(&ed, "Drops").await;
    let patch = |id: Uuid, body: Value| {
        let k = &k;
        async move { k.t.patch(Some(&k.boss.token), &format!("/v1/admin/keys/{id}"), body).await }
    };

    let (s, v) = patch(spare, json!({"label": " Kie main "})).await;
    assert_eq!((s, v["label"].as_str()), (StatusCode::OK, Some("Kie main")), "{v}");
    for (body, status, want) in [
        (json!({"label": "Revana main"}), StatusCode::CONFLICT, "label_taken"),
        (json!({"label": ""}), StatusCode::UNPROCESSABLE_ENTITY, "bad_label"),
        (json!({"label": "l".repeat(81)}), StatusCode::UNPROCESSABLE_ENTITY, "bad_label"),
        (json!({"enabled": "no"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_request"),
        (json!({"default": "yes"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_request"),
    ] {
        let (s, e) = patch(spare, body.clone()).await;
        assert_eq!((s, code(&e)), (status, want), "{body}: {e}");
    }
    let (s, e) = patch(Uuid::new_v4(), json!({"label": "x"})).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "no_such_key"), "{e}");

    // the default: first in the route, first in the list, where requests go
    let (s, v) = patch(spare, json!({"default": true})).await;
    assert_eq!((s, v["is_default"].as_bool()), (StatusCode::OK, Some(true)), "{v}");
    assert_eq!(k.route().await, ["1 Kie main kie on", "2 Revana main revana on"]);
    let all = k.keys().await;
    let order: Vec<(&str, bool)> = all["keys"].as_array().unwrap().iter().map(|x| (x["label"].as_str().unwrap(), x["is_default"].as_bool().unwrap())).collect();
    assert_eq!(order, [("Kie main", true), ("Revana main", false)]);
    assert_eq!(goes_to(t, &ed, &p).await, spare);
    // making the default the default again, or asking for "not default", changes nothing
    patch(spare, json!({"default": true})).await;
    let (s, v) = patch(main, json!({"default": false})).await;
    assert_eq!((s, v["is_default"].as_bool()), (StatusCode::OK, Some(false)), "{v}");
    assert_eq!(k.route().await, ["1 Kie main kie on", "2 Revana main revana on"]);

    // switched off: it takes no new request (the next key in the route does); on again: back
    let (s, v) = patch(spare, json!({"enabled": false})).await;
    assert_eq!((s, v["enabled"].as_bool()), (StatusCode::OK, Some(false)), "{v}");
    assert_eq!(goes_to(t, &ed, &p).await, main);
    let (s, v) = patch(spare, json!({"enabled": true})).await;
    assert_eq!((s, v["enabled"].as_bool()), (StatusCode::OK, Some(true)), "{v}");
    assert_eq!(goes_to(t, &ed, &p).await, spare);
    // several fields at once
    let (s, v) = patch(main, json!({"label": "Revana old", "enabled": false})).await;
    assert_eq!((s, v["label"].as_str(), v["enabled"].as_bool()), (StatusCode::OK, Some("Revana old"), Some(false)), "{v}");

    // the audit names the manager for every change
    let id = spare.to_string();
    assert_eq!(
        audits(t, "provider_renamed").await[0],
        (Some(k.boss.id), "human".to_string(), "Kie main".to_string(), json!({"account": id, "from": "Kie spare", "to": "Kie main"}))
    );
    for action in ["provider_renamed", "route_set", "provider_disabled", "provider_enabled"] {
        let rows = audits(t, action).await;
        assert!(!rows.is_empty() && rows.iter().all(|r| r.0 == Some(k.boss.id) && r.1 == "human"), "{action}: {rows:?}");
    }
    assert_eq!(audits(t, "route_set").await.len(), 2, "the first key, then the one change of default");
    assert_eq!(audits(t, "provider_disabled").await.len(), 2);
}

#[tokio::test]
async fn the_balance_is_asked_for_again_on_request() {
    let k = keys_app().await;
    let t = &k.t;
    let id = k.added(json!({"provider": "revana", "label": "Revana main", "key": GOOD_KEY})).await;
    let first = k.balance_at(id).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let (s, v) = t.call("POST", &format!("/v1/admin/keys/{id}/balance"), Some(&k.boss.token)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["balance_usd"].as_f64(), v["balance_at"].as_i64()), (Some(100.0), Some(k.balance_at(id).await)), "{v}");
    assert!(v["balance_at"].as_i64().unwrap() > first);
    assert_eq!(k.snapshots(id).await, 2);
    // the provider will not answer (its key was changed to a wrong one from a terminal): 502 with a sentence, and the
    // key's row stays as it was (no snapshot, no fault noted)
    admin::rotate_key(&t.db, &t.state.cfg, "Revana main", WRONG_KEY).await.unwrap();
    let before: (i32, Option<String>) = sqlx::query_as("SELECT rev, last_fault FROM provider_accounts WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    let (s, e) = t.call("POST", &format!("/v1/admin/keys/{id}/balance"), Some(&k.boss.token)).await;
    assert_eq!((s, code(&e)), (StatusCode::BAD_GATEWAY, "provider_error"), "{e}");
    assert!(e["error"]["message"].as_str().unwrap().starts_with("The provider did not give a balance"), "{e}");
    assert_no_secret("the 502", &e.to_string());
    assert_eq!(k.snapshots(id).await, 2);
    let after: (i32, Option<String>) = sqlx::query_as("SELECT rev, last_fault FROM provider_accounts WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    assert_eq!(after, before);
    let (s, e) = t.call("POST", &format!("/v1/admin/keys/{}/balance", Uuid::new_v4()), Some(&k.boss.token)).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "no_such_key"), "{e}");
}

#[tokio::test]
async fn each_key_shows_its_people_what_it_has_in_flight_and_what_it_spent() {
    let k = keys_app().await;
    let t = &k.t;
    let main = k.added(json!({"provider": "revana", "label": "Revana main", "key": GOOD_KEY})).await;
    let spare = k.added(json!({"provider": "kie", "label": "Kie spare", "key": GOOD_KEY, "usd_per_credit": 0.005})).await;
    let (ann, bob, cat) = (t.editor("ann").await, t.editor("bob").await, t.editor("cat").await);
    for person in [&ann, &bob] {
        let (s, v) = t.patch(Some(&k.boss.token), &format!("/v1/admin/people/{}", person.id), json!({"key_id": spare.to_string()})).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    // ann's videos go to her key: one being made, one being sent, one queued; cat's to the default
    let p = t.project(&ann, "Drops").await;
    let mut ids = Vec::new();
    for prompt in ["a", "b", "c"] {
        let (s, g) = t.submit(&ann, &p, prompt).await;
        assert_eq!(s, StatusCode::CREATED, "{g}");
        ids.push(g["id"].as_str().unwrap().to_string());
    }
    for (id, state) in [(&ids[0], 1i16), (&ids[1], 5)] {
        sqlx::query("UPDATE generations SET state = $2 WHERE id = $1::uuid").bind(id).bind(state).execute(&t.db).await.unwrap();
    }
    let q = t.project(&cat, "Cats").await;
    assert_eq!(goes_to(t, &cat, &q).await, main);
    // what the provider charged on each key: today, and long ago
    for (account, usd, at) in [(spare, 1.25, "now()"), (spare, 2.0, "now() - interval '400 days'"), (main, 0.75, "now()")] {
        let hold: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "INSERT INTO usage_ledger (kind, user_id, provider_account_id, provider, model, amount_usd, at)
             VALUES ('hold', $1, $2, 'kie', 'seedance-2.5', $3::float8::numeric, {at}) RETURNING id"
        )))
        .bind(ann.id)
        .bind(account)
        .bind(usd)
        .fetch_one(&t.db)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO usage_ledger (kind, hold_id, user_id, provider_account_id, provider, model, amount_usd, at)
             VALUES ('settle', $1, $2, $3, 'kie', 'seedance-2.5', $4::float8::numeric, {at})"
        )))
        .bind(hold)
        .bind(ann.id)
        .bind(account)
        .bind(usd)
        .execute(&t.db)
        .await
        .unwrap();
    }
    let all = k.keys().await;
    let of = |id: Uuid| all["keys"].as_array().unwrap().iter().find(|x| x["id"] == id.to_string()).unwrap().clone();
    let s = of(spare);
    assert_eq!(
        (s["people"].as_i64(), s["in_flight"].as_i64(), s["spent_today_usd"].as_f64(), s["spent_week_usd"].as_f64(), s["spent_month_usd"].as_f64(), s["spent_total_usd"].as_f64()),
        (Some(2), Some(2), Some(1.25), Some(1.25), Some(1.25), Some(3.25)),
        "{s}"
    );
    let m = of(main);
    assert_eq!((m["people"].as_i64(), m["in_flight"].as_i64(), m["spent_today_usd"].as_f64(), m["spent_total_usd"].as_f64()), (Some(0), Some(0), Some(0.75), Some(0.75)), "{m}");
    // the people answer names the key of each person
    let (_, people) = t.get(Some(&k.boss.token), "/v1/admin/people").await;
    let label_of = |id: Uuid| people["people"].as_array().unwrap().iter().find(|x| x["id"] == id.to_string()).unwrap()["key_label"].clone();
    assert_eq!((label_of(ann.id), label_of(bob.id), label_of(cat.id)), (json!("Kie spare"), json!("Kie spare"), Value::Null));
}

#[tokio::test]
async fn the_key_text_never_comes_back() {
    let k = keys_app().await;
    let t = &k.t;
    let mut answers: Vec<String> = Vec::new();
    let mut keep = |v: &Value| answers.push(v.to_string());
    // added (one refused), replaced, refused again in every way a body can be wrong
    let (_, v) = k.add(json!({"provider": "revana", "label": "Revana main", "key": GOOD_KEY})).await;
    keep(&v);
    let main: Uuid = v["id"].as_str().unwrap().parse().unwrap();
    let (_, v) = k.add(json!({"provider": "kie", "label": "Kie spare", "key": WRONG_KEY, "usd_per_credit": 0.005})).await;
    keep(&v);
    let spare: Uuid = v["id"].as_str().unwrap().parse().unwrap();
    let (_, v) = t.post(Some(&k.boss.token), &format!("/v1/admin/keys/{spare}/key"), json!({"key": GOOD_KEY})).await;
    keep(&v);
    let (_, v) = t.post(Some(&k.boss.token), &format!("/v1/admin/keys/{}/key", Uuid::new_v4()), json!({"key": GOOD_KEY})).await;
    keep(&v);
    let (_, v) = k.add(json!({"provider": "revana", "label": "Revana main", "key": WRONG_KEY})).await;
    keep(&v);
    let (_, v) = k.add(json!({"provider": "nobody", "label": "X", "key": WRONG_KEY})).await;
    keep(&v);
    let (_, v) = k.add(json!({"provider": "revana", "label": "Lines", "key": format!("{WRONG_KEY}\nsecond")})).await;
    keep(&v);
    let (_, v) = t.send_raw("POST", "/v1/admin/keys", Some(&k.boss.token), format!("{{\"key\":\"{WRONG_KEY}\"").into_bytes()).await;
    keep(&v);
    let (_, v) = t.send_raw("POST", &format!("/v1/admin/keys/{main}/key"), Some(&k.boss.token), format!("[\"{WRONG_KEY}\"]").into_bytes()).await;
    keep(&v);
    // a provider that refuses the balance
    admin::rotate_key(&t.db, &t.state.cfg, "Revana main", WRONG_KEY).await.unwrap();
    let (_, v) = t.call("POST", &format!("/v1/admin/keys/{main}/balance"), Some(&k.boss.token)).await;
    keep(&v);
    let (_, v) = t.patch(Some(&k.boss.token), &format!("/v1/admin/keys/{main}"), json!({"label": "Renamed", "default": true})).await;
    keep(&v);
    // what managers read
    for path in ["/v1/admin/keys", "/v1/admin/people", "/v1/admin/overview", "/v1/status"] {
        let (_, v) = t.get(Some(&k.boss.token), path).await;
        keep(&v);
    }
    for a in &answers {
        assert_no_secret("an answer", a);
    }
    // the audit, every column of the accounts but the sealed key, the errors and Debug output
    let audit: String = sqlx::query_scalar("SELECT COALESCE(string_agg((audit_log.*)::text, ' '), '') FROM audit_log").fetch_one(&t.db).await.unwrap();
    assert!(audit.contains("provider_key_rotated"), "{audit}");
    assert_no_secret("the audit", &audit);
    let rows: String = sqlx::query_scalar(
        "SELECT string_agg(label || key_last4 || base_url || options::text || COALESCE(last_fault, ''), ' ') FROM provider_accounts",
    )
    .fetch_one(&t.db)
    .await
    .unwrap();
    assert_no_secret("the account rows", &rows);
    let body = format!("{{\"provider\": \"revana\", \"label\": \"x\", \"key\": \"{GOOD_KEY}\"}}");
    let parsed = NewKeyBody::parse(body.as_bytes()).unwrap();
    assert_no_secret("the body's Debug", &format!("{parsed:?}"));
    let e = admin::add_provider(&t.db, &t.state.cfg, "revana", "Kie spare", &k.api, GOOD_KEY, &json!({})).await.unwrap_err();
    assert_eq!(e.code, "label_taken");
    assert_no_secret("an error's Debug", &format!("{e:?}"));
    // and the log, at every level down to debug
    let logs = String::from_utf8_lossy(&captured_logs().lock().unwrap()).to_string();
    assert!(!logs.is_empty(), "the log was captured");
    assert_no_secret("the log", &logs);
}
