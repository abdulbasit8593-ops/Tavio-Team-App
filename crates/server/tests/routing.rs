mod common;

use std::sync::Arc;

use common::*;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_server::cli::{read_secret, run, Command, PriceAction, ProviderAction, RouteAction};
use takes_server::{admin, crypto};

const KEY: &str = "sk-live-abcd1234";

async fn price(t: &TestApp) {
    admin::set_price(&t.db, "revana", "seedance-2.5", LIST_PER_SECOND, LIST_VIDEO_INPUT).await.unwrap();
}

async fn price_for(t: &TestApp, provider: &str) {
    admin::set_price(&t.db, provider, "seedance-2.5", &[("480p", 0.14), ("720p", 0.315)], &[("480p", 0.085), ("720p", 0.085)]).await.unwrap();
}

#[test]
fn seal_and_open() {
    let s = crypto::seal(&[7; 32], b"secret-key-1234");
    assert_ne!(&s[24..], b"secret-key-1234");
    assert_eq!(crypto::open(&[7; 32], &s).unwrap(), b"secret-key-1234");
    assert!(crypto::open(&[8; 32], &s).is_err());
    // a random nonce: the same text seals differently each time
    assert_ne!(s, crypto::seal(&[7; 32], b"secret-key-1234"));
    // short or altered input is refused, never a panic
    assert!(crypto::open(&[7; 32], &s[..10]).is_err());
    let mut bent = s.clone();
    *bent.last_mut().unwrap() ^= 1;
    assert!(crypto::open(&[7; 32], &bent).is_err());
}

#[tokio::test]
async fn the_key_is_stored_sealed_and_never_returned() {
    let t = app().await;
    let editor = t.editor("ed").await;
    let cfg = (*t.state.cfg).clone();
    let id = admin::add_provider(&t.db, &cfg, "revana", "acme-main", "http://127.0.0.1:9", KEY, &json!({})).await.unwrap();
    let (enc, last4): (Vec<u8>, String) = sqlx::query_as("SELECT key_enc, key_last4 FROM provider_accounts WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    assert_eq!(last4, "1234");
    assert!(!enc.windows(KEY.len()).any(|w| w == KEY.as_bytes()) && !enc.windows(4).any(|w| w == b"sk-l"));
    assert_eq!(crypto::open(&cfg.master_key, &enc).unwrap(), KEY.as_bytes());
    // no other column of the row holds the key
    let row_text: String = sqlx::query_scalar("SELECT (provider_accounts.key_last4 || provider_accounts.label || provider_accounts.base_url || provider_accounts.options::text) FROM provider_accounts WHERE id = $1")
        .bind(id)
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert!(!row_text.contains("abcd1234") && !row_text.contains("sk-live"), "{row_text}");
    // the audit log says what happened and never the key
    let audit: Vec<String> = sqlx::query_scalar("SELECT (audit_log.*)::text FROM audit_log WHERE action = 'provider_added'").fetch_all(&t.db).await.unwrap();
    assert_eq!(audit.len(), 1);
    assert!(!audit[0].contains("sk-live") && !audit[0].contains("abcd1234"), "{}", audit[0]);

    price(&t).await;
    admin::set_route(&t.db, "seedance-2.5", "acme-main").await.unwrap();
    let all_audit: String = sqlx::query_scalar("SELECT string_agg((audit_log.*)::text, ' ') FROM audit_log").fetch_one(&t.db).await.unwrap();
    assert!(all_audit.contains("route_set") && !all_audit.contains("sk-live") && !all_audit.contains("abcd1234"));

    // the adapter is built from the decrypted key, and nothing it prints shows the key
    let route = t.state.providers.route(&t.db, "seedance-2.5").await.unwrap();
    assert_eq!(route.account_id, id);
    assert!(!format!("{route:?}").contains("abcd1234") && !format!("{:?}", t.state.providers).contains("abcd1234"));

    // the editor's endpoint: model information only
    let (s, body) = t.get(Some(&editor.token), "/v1/models").await;
    assert_eq!(s, StatusCode::OK);
    let text = body.to_string().to_lowercase();
    for secret in ["sk-live", "abcd1234", "acme", "revana", "127.0.0.1", "usd", "0.05"] {
        assert!(!text.contains(secret), "the models answer holds \"{secret}\": {text}");
    }
    for key in all_keys(&body) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "key {key} holds {bad}");
        }
    }

    // a second label, a bad address and an unknown provider say nothing about the key
    let again = admin::add_provider(&t.db, &cfg, "revana", "acme-main", "http://127.0.0.1:9", KEY, &json!({})).await.unwrap_err();
    assert_eq!(again.code, "label_taken");
    let bad = admin::add_provider(&t.db, &cfg, "revana", "other", "ftp://nowhere", KEY, &json!({})).await.unwrap_err();
    assert!(!bad.message.contains("sk-live") && !format!("{bad:?}").contains("abcd1234"), "{bad:?}");
    let bad_provider = admin::add_provider(&t.db, &cfg, "nobody", "x", "http://127.0.0.1:9", KEY, &json!({})).await.unwrap_err();
    assert!(!bad_provider.message.contains("sk-live") && !format!("{bad_provider:?}").contains("abcd1234"));
    let bad_key = admin::add_provider(&t.db, &cfg, "revana", "newline", "http://127.0.0.1:9", "sk-live-abcd1234\nx", &json!({})).await.unwrap_err();
    assert!(!bad_key.message.contains("abcd1234"));
}

#[tokio::test]
async fn models_follow_the_routing() {
    let mut t = app().await;
    let ed = t.editor("ed").await;
    assert_eq!(t.get(None, "/v1/models").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(t.get(Some(&ed.token), "/v1/models").await, (StatusCode::OK, json!([])));
    let none = t.state.providers.route(&t.db, "nope").await.unwrap_err();
    assert_eq!((none.status, none.code, none.message.as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "no_route", "This model is not available."));
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap_err().code, "no_route");

    t.with_standin(50).await;
    let (s, models) = t.get(Some(&ed.token), "/v1/models").await;
    assert_eq!(s, StatusCode::OK);
    let list = models.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["manifest"]["id"], "seedance-2.5");
    assert_eq!(list[0]["caps"], json!([]));
    assert_eq!(t.state.providers.route(&t.db, "nope").await.unwrap_err().code, "no_route");

    // the account's own limits come with the route
    let route = t.state.providers.route(&t.db, "seedance-2.5").await.unwrap();
    assert_eq!((route.max_submits_per_10s, route.max_in_flight), (20, 50));
    // the adapter was built once and is shared; the stored key opens the stand-in's door
    let again = t.state.providers.by_account(&t.db, route.account_id).await.unwrap();
    assert!(Arc::ptr_eq(&route.provider, &again.provider));
    assert_eq!(again.account_id, route.account_id);
    assert!(route.provider.balance().await.is_ok());

    // a disabled account is no route, and the model disappears
    sqlx::query("UPDATE provider_accounts SET enabled = false").execute(&t.db).await.unwrap();
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap_err().code, "no_route");
    assert_eq!(t.get(Some(&ed.token), "/v1/models").await, (StatusCode::OK, json!([])));
    sqlx::query("UPDATE provider_accounts SET enabled = true").execute(&t.db).await.unwrap();
    sqlx::query("UPDATE model_policy SET enabled = false").execute(&t.db).await.unwrap();
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap_err().code, "no_route");
    assert_eq!(t.state.providers.by_account(&t.db, uuid::Uuid::new_v4()).await.unwrap_err().code, "no_route");
}

#[tokio::test]
async fn a_route_needs_a_price_and_the_first_enabled_account_wins() {
    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let a = admin::add_provider(&t.db, &cfg, "revana", "first", "http://127.0.0.1:9", "key-aaaa1111", &json!({})).await.unwrap();
    let b = admin::add_provider(&t.db, &cfg, "revana", "second", "http://127.0.0.1:9", "key-bbbb2222", &json!({})).await.unwrap();
    // no price row: refused, nothing written
    let e = admin::set_route(&t.db, "seedance-2.5", "first").await.unwrap_err();
    assert_eq!((e.status, e.code), (StatusCode::UNPROCESSABLE_ENTITY, "no_price"));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM model_policy").fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 0);
    // a price needs every resolution the model offers, and sane numbers
    for bad in [
        vec![("480p", 0.05)],
        vec![("480p", 0.05), ("720p", -1.0)],
        vec![("480p", 0.05), ("720p", f64::NAN)],
        vec![("480p", 0.05), ("720p", 0.1), ("4k", 1.0)],
    ] {
        assert_eq!(admin::set_price(&t.db, "revana", "seedance-2.5", &bad, &[]).await.unwrap_err().code, "bad_price", "{bad:?}");
    }
    assert_eq!(admin::set_price(&t.db, "revana", "nope", &[("480p", 1.0)], &[]).await.unwrap_err().code, "unknown_model");
    price(&t).await;
    assert_eq!(admin::set_route(&t.db, "nope", "first").await.unwrap_err().code, "unknown_model");
    assert_eq!(admin::set_route(&t.db, "seedance-2.5", "missing").await.unwrap_err().code, "not_found");
    admin::set_route(&t.db, "seedance-2.5", "first").await.unwrap();
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap().account_id, a);
    // the newest route goes in front; setting the same one again changes nothing
    admin::set_route(&t.db, "seedance-2.5", "second").await.unwrap();
    admin::set_route(&t.db, "seedance-2.5", "second").await.unwrap();
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap().account_id, b);
    // when the first one in the list is disabled the next one serves
    sqlx::query("UPDATE provider_accounts SET enabled = false WHERE id = $1").bind(b).execute(&t.db).await.unwrap();
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap().account_id, a);
    let actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action IN ('provider_added', 'route_set', 'price_set') ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(actions, ["provider_added", "provider_added", "price_set", "route_set", "route_set", "route_set"]);
}

#[test]
fn the_key_is_read_from_the_variable_else_one_line() {
    let mut empty: &[u8] = b"";
    assert_eq!(read_secret("TAKES_PROVIDER_KEY", Some("from-env".into()), &mut "ignored\n".as_bytes()).unwrap(), "from-env");
    assert_eq!(read_secret("TAKES_PROVIDER_KEY", None, &mut "line-key\r\nsecond\n".as_bytes()).unwrap(), "line-key");
    let e = read_secret("TAKES_PROVIDER_KEY", None, &mut empty).unwrap_err();
    assert!(e.contains("TAKES_PROVIDER_KEY"), "{e}");
}

#[tokio::test]
async fn the_commands_print_one_line_and_never_the_key() {
    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let add = Command::Provider {
        action: ProviderAction::Add { provider: "revana".into(), label: "cli-acct".into(), base_url: "http://127.0.0.1:9".into(), option: vec![] },
    };
    let line = run(add, cfg.clone(), || Ok(KEY.to_string())).await.unwrap();
    assert_eq!(line, "provider account cli-acct added");
    let price_cmd = Command::Price {
        action: PriceAction::Set { provider: "revana".into(), model: "seedance-2.5".into(), per_second: vec!["480p=0.09".into(), "720p=0.21".into()],
            video_input: vec!["480p=0.06".into(), "720p=0.15".into()],
        },
    };
    assert_eq!(run(price_cmd, cfg.clone(), || unreachable!()).await.unwrap(), "price for seedance-2.5 on revana set");
    let row: (Value, Value) = sqlx::query_as("SELECT usd_per_second, video_input FROM price_table WHERE provider = 'revana'").fetch_one(&t.db).await.unwrap();
    assert_eq!(row, (json!({"480p": 0.09, "720p": 0.21}), json!({"480p": 0.06, "720p": 0.15})));
    // --video-input names each resolution, like --per-second
    for video_input in [vec!["0.06".to_string()], vec!["480p=0.06".to_string()], vec!["480p=0.06".to_string(), "720p=x".to_string()]] {
        let cmd = Command::Price {
            action: PriceAction::Set { provider: "revana".into(), model: "seedance-2.5".into(), per_second: vec!["480p=0.09".into(), "720p=0.21".into()], video_input },
        };
        assert!(run(cmd, cfg.clone(), || unreachable!()).await.is_err());
    }
    let bad_price = Command::Price {
        action: PriceAction::Set { provider: "revana".into(), model: "seedance-2.5".into(), per_second: vec!["480p".into()], video_input: vec![] },
    };
    assert!(run(bad_price, cfg.clone(), || unreachable!()).await.is_err());
    let route = Command::Route { action: RouteAction::Set { model: "seedance-2.5".into(), account: "cli-acct".into() } };
    assert_eq!(run(route, cfg.clone(), || unreachable!()).await.unwrap(), "seedance-2.5 now goes to cli-acct");
    let ed = t.editor("ed2").await;
    assert_eq!(t.get(Some(&ed.token), "/v1/models").await.1.as_array().unwrap().len(), 1);
    // an empty key is refused, and the answer does not carry any key text
    let empty = Command::Provider { action: ProviderAction::Add { provider: "revana".into(), label: "x".into(), base_url: "http://127.0.0.1:9".into(), option: vec![] } };
    let e = run(empty, cfg, || Ok(String::new())).await.unwrap_err();
    assert!(!e.contains("sk-live"), "{e}");
}

#[tokio::test]
async fn a_provider_on_plain_http_is_refused_outside_development() {
    let t = app().await;
    let mut cfg = (*t.state.cfg).clone();
    cfg.dev = false;
    let sentence = "The provider address must start with https://.";
    // 3b (Q3): outside development the key never travels over plain http, not even to this computer
    let plain = ["http://api.example.com", "HTTP://api.example.com/v1", "http://localhost@api.example.com", "http://10.0.0.5:8788", "http://127.0.0.1:8788", "http://localhost:8788", "http://[::1]:8788", "ftp://api.example.com"];
    for (n, url) in plain.iter().enumerate() {
        let e = admin::add_provider(&t.db, &cfg, "revana", &format!("plain {n}"), url, KEY, &json!({})).await.unwrap_err();
        assert_eq!((e.code, e.message.as_str()), ("bad_provider_url", sentence), "{url}");
    }
    admin::add_provider(&t.db, &cfg, "revana", "fine", "https://api.example.com", KEY, &json!({})).await.unwrap();
    // TAKES_DEV=1 allows it (a stand-in on another machine of the developer's)
    cfg.dev = true;
    admin::add_provider(&t.db, &cfg, "revana", "dev plain", "http://api.example.com", KEY, &json!({})).await.unwrap();
}

#[tokio::test]
async fn a_kie_account_keeps_its_options_and_needs_its_credit_rate() {
    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let none = admin::add_provider(&t.db, &cfg, "kie", "kie-main", "https://api.kie.ai", KEY, &json!({})).await.unwrap_err();
    assert_eq!((none.code, none.message.as_str()), ("bad_provider", "a Kie account needs usd_per_credit"));
    let options = json!({"usd_per_credit": 0.005, "upload_base": "https://kieai.redpandaai.co", "download_hosts": ["kie.example"]});
    let id = admin::add_provider(&t.db, &cfg, "kie", "kie-main", "https://api.kie.ai", KEY, &options).await.unwrap();
    let (provider, stored): (String, Value) = sqlx::query_as("SELECT provider, options FROM provider_accounts WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    assert_eq!((provider.as_str(), stored), ("kie", options));
    // the adapter the server builds from the row is Kie's
    price_for(&t, "kie").await;
    admin::set_route(&t.db, "seedance-2.5", "kie-main").await.unwrap();
    let route = t.state.providers.route(&t.db, "seedance-2.5").await.unwrap();
    assert_eq!((route.account_id, route.provider.id(), route.provider.idempotent_submit()), (id, "kie", false));
    // options that are not an object are refused
    let odd = admin::add_provider(&t.db, &cfg, "revana", "odd", "https://api.revana.si", KEY, &json!(["x"])).await.unwrap_err();
    assert_eq!(odd.code, "bad_provider_options");
}
