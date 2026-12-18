//! Provider account commands (3b Task 10): options, key rotation, switching an account off and on, the list and the
//! balance, and which commands read a key.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use common::*;
use takes_server::cli::{self, Cli, Command, ProviderAction, RouteAction};
use takes_server::{admin, crypto};
use uuid::Uuid;

/// The stand-in's key (`takes_standin::testutil::KEY`).
const GOOD_KEY: &str = "standin-key";
const WRONG_KEY: &str = "wrong-key-123";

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

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn pairs(items: Vec<(&str, Value)>) -> Vec<(String, Value)> {
    items.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn provider(action: ProviderAction) -> Command {
    Command::Provider { action }
}

async fn account_id(t: &TestApp, label: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM provider_accounts WHERE label = $1").bind(label).fetch_one(&t.db).await.expect("the account")
}

/// The account's sealed key, `rev` and the last four characters it keeps.
async fn sealed(t: &TestApp, account: Uuid) -> (Vec<u8>, i32, String) {
    sqlx::query_as("SELECT key_enc, rev, key_last4 FROM provider_accounts WHERE id = $1").bind(account).fetch_one(&t.db).await.expect("the account")
}

/// The account's options and `rev`.
async fn options_of(t: &TestApp, label: &str) -> (Value, i32) {
    sqlx::query_as("SELECT options, rev FROM provider_accounts WHERE label = $1").bind(label).fetch_one(&t.db).await.expect("the account")
}

async fn last_fault(t: &TestApp, account: Uuid) -> Option<String> {
    sqlx::query_scalar("SELECT last_fault FROM provider_accounts WHERE id = $1").bind(account).fetch_one(&t.db).await.expect("the account")
}

/// Every audit row as text, in one string.
async fn audit_text(t: &TestApp) -> String {
    sqlx::query_scalar("SELECT COALESCE(string_agg((audit_log.*)::text, ' '), '') FROM audit_log").fetch_one(&t.db).await.expect("the audit log")
}

#[tokio::test]
async fn a_rotated_key_is_used_without_a_restart() {
    // the ops wait is long: a refused key makes the request wait for the fix, it must not run out here (tries 250 ms
    // apart stay inside the account's 20 submits per 10 s)
    let mut t = app_with(|c| {
        c.ops_wait = Duration::from_secs(300);
        c.ops_retry = Duration::from_millis(250);
    })
    .await;
    let stats = t.with_standin(300).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    let account = account_id(&t, "standin").await;
    let cfg = (*t.state.cfg).clone();
    t.start_workers();
    // the key in use works; its adapter is built and kept
    let first = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&first, 2, Duration::from_secs(30)).await;
    // a manager puts in a wrong key from a terminal (the command line's own pool), the server keeps running
    let rotate = || provider(ProviderAction::RotateKey { label: "standin".into() });
    let line = cli::run(rotate(), cfg.clone(), || Ok(WRONG_KEY.to_string())).await.unwrap();
    assert_eq!(line, "the key of standin was replaced");
    let second = queued(&t, &a, &p, "a dog").await;
    // the provider refuses the new key: the request waits (queued, or being sent), spends no attempt, never fails
    let deadline = Instant::now() + Duration::from_secs(15);
    while last_fault(&t, account).await.as_deref() != Some("key refused") {
        assert!(Instant::now() < deadline, "the refused key was never noted: {}", t.row(&second).await);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let watch = Instant::now() + Duration::from_secs(1);
    while Instant::now() < watch {
        let row = t.row(&second).await;
        assert!(matches!(row["state"].as_i64(), Some(0 | 5)), "{row}");
        assert_eq!((row["attempt"].as_i64(), row["error_code"].as_str()), (Some(0), None), "{row}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(stats.jobs.load(Ordering::SeqCst), 1, "the wrong key made no job");
    // the right key, again from a second pool
    let (enc_before, rev_before, _) = sealed(&t, account).await;
    let line = cli::run(rotate(), cfg.clone(), || Ok(GOOD_KEY.to_string())).await.unwrap();
    assert_eq!(line, "the key of standin was replaced");
    assert!(!line.contains(GOOD_KEY));
    let (enc_after, rev_after, last4) = sealed(&t, account).await;
    assert_ne!(enc_after, enc_before, "the sealed bytes changed");
    assert_eq!(rev_after, rev_before + 1);
    assert_eq!(last4, "-key");
    assert_eq!(crypto::open(&cfg.master_key, &enc_after).unwrap(), GOOD_KEY.as_bytes());
    assert!(!enc_after.windows(GOOD_KEY.len()).any(|w| w == GOOD_KEY.as_bytes()), "the key is stored sealed");
    // the waiting request goes out with it and ends done; the fault is cleared
    let row = t.wait_state(&second, 2, Duration::from_secs(30)).await;
    assert_eq!((row["attempt"].as_i64(), row["error_code"].as_str()), (Some(0), None), "{row}");
    assert_eq!(last_fault(&t, account).await, None);
    assert_eq!(stats.jobs.load(Ordering::SeqCst), 2);
    // the audit keeps the last four characters of each key, never more
    let rotated: Vec<(String, Value)> =
        sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = 'provider_key_rotated' ORDER BY id").fetch_all(&t.db).await.unwrap();
    let account_text = account.to_string();
    assert_eq!(
        rotated,
        [
            ("standin".to_string(), json!({"account": account_text, "last4": "-123"})),
            ("standin".to_string(), json!({"account": account_text, "last4": "-key"})),
        ]
    );
    let audit = audit_text(&t).await;
    assert!(!audit.contains(WRONG_KEY) && !audit.contains(GOOD_KEY), "{audit}");
}

#[tokio::test]
async fn options_are_checked_and_stored() {
    // NAME=VALUE: a number, a list of hosts, true or false, or text
    let parsed = admin::parse_options(&strings(&["usd_per_credit=0.005", "download_hosts=a.example,b.example", "hold_margin=1.45"])).unwrap();
    assert_eq!(parsed, pairs(vec![("usd_per_credit", json!(0.005)), ("download_hosts", json!(["a.example", "b.example"])), ("hold_margin", json!(1.45))]));
    let more = admin::parse_options(&strings(&["upload_base=https://up.example/a=b", " flag = true ", "download_hosts=", "name=main"])).unwrap();
    assert_eq!(more, pairs(vec![("upload_base", json!("https://up.example/a=b")), ("flag", json!(true)), ("download_hosts", json!([])), ("name", json!("main"))]));
    for bad in ["usd_per_credit", "=0.005", "hold_margin=inf", "hold_margin=NaN"] {
        let e = admin::parse_options(&strings(&[bad])).unwrap_err();
        assert!(e.contains(bad.trim()), "{bad}: {e}");
    }

    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let key = "kie-secret-key-9876";
    let add = |option: Vec<String>| {
        provider(ProviderAction::Add { provider: "kie".into(), label: "kie-main".into(), base_url: "https://api.kie.example".into(), option })
    };
    // a Kie account without its credit rate is refused, and nothing is stored
    assert_eq!(cli::run(add(vec![]), cfg.clone(), || Ok(key.to_string())).await.unwrap_err(), "a Kie account needs usd_per_credit");
    let accounts: i64 = sqlx::query_scalar("SELECT count(*) FROM provider_accounts").fetch_one(&t.db).await.unwrap();
    assert_eq!(accounts, 0);
    // an option the server does not know is refused before the key is read
    let e = cli::run(add(strings(&["usd_per_credit=0.005", "colour=red"])), cfg.clone(), || Ok(key.to_string())).await.unwrap_err();
    assert_eq!(e, "unknown option colour");
    let line = cli::run(add(strings(&["usd_per_credit=0.005", "download_hosts=kie.example"])), cfg.clone(), || Ok(key.to_string())).await.unwrap();
    assert_eq!(line, "provider account kie-main added");
    let stored = json!({"usd_per_credit": 0.005, "download_hosts": ["kie.example"]});
    assert_eq!(options_of(&t, "kie-main").await, (stored.clone(), 0));

    // refusals, each with its sentence; none of them writes anything
    for (options, code, words) in [
        (vec![("usd_per_credit", json!(0))], "bad_provider_options", "usd_per_credit must be a number above 0."),
        (vec![("colour", json!("red"))], "bad_provider_options", "unknown option colour"),
        (vec![("hold_margin", json!(0.5))], "bad_provider_options", "hold_margin must be a number of 1 or more."),
        (vec![("drift_tolerance_usd", json!(-1))], "bad_provider_options", "drift_tolerance_usd must be a number of 0 or more."),
        (vec![("download_hosts", json!("a.example"))], "bad_provider_options", "download_hosts must be a list of host names."),
        (vec![("upload_base", json!(7))], "bad_provider_options", "upload_base must be an address."),
        // the adapter is built with the new options before anything is written: its own sentence
        (vec![("upload_base", json!("https://10.0.0.5"))], "bad_provider", "the upload address must be an https address on a public host"),
    ] {
        let e = admin::set_account(&t.db, &cfg, "kie-main", &pairs(options.clone()), None, None).await.unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (code, words), "{options:?}");
    }
    let e = admin::set_account(&t.db, &cfg, "kie-main", &[], Some(0), None).await.unwrap_err();
    assert_eq!((e.code, e.message.as_str()), ("bad_provider_options", "--max-in-flight and --per-10s must be 1 or more."));
    assert_eq!(admin::set_account(&t.db, &cfg, "kie-main", &[], None, Some(0)).await.unwrap_err().code, "bad_provider_options");
    assert_eq!(admin::set_account(&t.db, &cfg, "nobody", &[], None, None).await.unwrap_err().code, "not_found");
    assert_eq!(options_of(&t, "kie-main").await, (stored, 0), "a refusal writes nothing");

    // the model routed there, so the route the workers read can be seen following the changes
    admin::set_price(&t.db, "kie", "seedance-2.5", KIE_PRICES.per_second, KIE_PRICES.video_input).await.unwrap();
    admin::set_route(&t.db, "seedance-2.5", "kie-main").await.unwrap();
    let before = t.state.providers.route(&t.db, "seedance-2.5").await.unwrap();
    assert_eq!((before.hold_margin, before.max_in_flight, before.max_submits_per_10s), (1.0, 50, 20));

    // a good change: merged into the stored options, the limits set, rev + 1
    let good = admin::parse_options(&strings(&["hold_margin=1.45", "drift_tolerance_usd=0.5"])).unwrap();
    admin::set_account(&t.db, &cfg, "kie-main", &good, Some(3), Some(5)).await.unwrap();
    let merged = json!({"usd_per_credit": 0.005, "download_hosts": ["kie.example"], "hold_margin": 1.45, "drift_tolerance_usd": 0.5});
    assert_eq!(options_of(&t, "kie-main").await, (merged, 1));
    let after = t.state.providers.route(&t.db, "seedance-2.5").await.unwrap();
    assert_eq!((after.hold_margin, after.max_in_flight, after.max_submits_per_10s), (1.45, 3, 5));
    assert!(!Arc::ptr_eq(&before.provider, &after.provider), "the adapter was built again with the new options");
    let again = t.state.providers.route(&t.db, "seedance-2.5").await.unwrap();
    assert!(Arc::ptr_eq(&after.provider, &again.provider), "and kept while nothing changes");

    // through the command line: the same sentences, and set never asks for a key
    let set = |option: Vec<String>, max_in_flight: Option<i32>| provider(ProviderAction::Set { label: "kie-main".into(), option, max_in_flight, per_10s: None });
    assert_eq!(cli::run(set(strings(&["colour=red"]), None), cfg.clone(), || unreachable!("set reads no key")).await.unwrap_err(), "unknown option colour");
    assert!(cli::run(set(strings(&["usd_per_credit"]), None), cfg.clone(), || unreachable!("set reads no key")).await.is_err());
    let line = cli::run(set(strings(&["usd_per_credit=0.004"]), Some(4)), cfg.clone(), || unreachable!("set reads no key")).await.unwrap();
    assert_eq!(line, "provider account kie-main changed");
    let (options, rev) = options_of(&t, "kie-main").await;
    assert_eq!((options["usd_per_credit"].as_f64(), options["hold_margin"].as_f64(), rev), (Some(0.004), Some(1.45), 2));
    let limits: (i32, i32) =
        sqlx::query_as("SELECT max_in_flight, max_submits_per_10s FROM provider_accounts WHERE label = 'kie-main'").fetch_one(&t.db).await.unwrap();
    assert_eq!(limits, (4, 5), "a limit that is not given stays");

    // the audit names what changed, and never holds the key
    let id = account_id(&t, "kie-main").await.to_string();
    let updated: Vec<Value> = sqlx::query_scalar("SELECT detail FROM audit_log WHERE action = 'provider_updated' ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(
        updated,
        [
            json!({"account": id, "options": ["hold_margin", "drift_tolerance_usd"], "max_in_flight": 3, "per_10s": 5}),
            json!({"account": id, "options": ["usd_per_credit"], "max_in_flight": 4, "per_10s": null}),
        ]
    );
    let audit = audit_text(&t).await;
    assert!(!audit.contains(key) && !audit.contains("kie-secret"), "{audit}");
}

#[tokio::test]
async fn a_switched_off_account_takes_no_new_request_but_finishes_its_videos() {
    // a `#slow` job takes 10 x 1 s: still being made when the account is switched off, even on a busy machine (the job
    // time-out is longer than that)
    let mut t = app_with(|c| c.job_timeout = Duration::from_secs(60)).await;
    let stats = t.with_standin(1_000).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    let cfg = (*t.state.cfg).clone();
    t.start_workers();
    let making = queued(&t, &a, &p, "a cat #slow").await;
    t.wait_state(&making, 1, Duration::from_secs(10)).await;
    let off = cli::run(provider(ProviderAction::Disable { label: "standin".into() }), cfg.clone(), || unreachable!("disable reads no key")).await.unwrap();
    assert_eq!(off, "provider account standin switched off");
    assert_eq!(t.row(&making).await["state"].as_i64(), Some(1), "the video is still being made");
    // no new request: the model leaves the editor's list and a submit is refused
    assert_eq!(t.get(Some(&a.token), "/v1/models").await, (StatusCode::OK, json!([])));
    let (s, body) = t.submit(&a, &p, "a dog").await;
    assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("no_route")), "{body}");
    let lines = admin::list_accounts(&t.db).await.unwrap();
    assert!(lines.len() == 1 && lines[0].starts_with("standin revana off key "), "{lines:?}");
    assert_eq!(admin::list_routes(&t.db, "seedance-2.5").await.unwrap(), ["1 standin revana off"]);
    // what it was already making still ends there
    let row = t.wait_state(&making, 2, Duration::from_secs(30)).await;
    assert_eq!(row["error_code"], Value::Null, "{row}");
    assert_eq!((stats.creates.load(Ordering::SeqCst), stats.jobs.load(Ordering::SeqCst)), (1, 1), "nothing new was sent");
    // switched on again: the model is back and a request goes out
    let on = cli::run(provider(ProviderAction::Enable { label: "standin".into() }), cfg.clone(), || unreachable!("enable reads no key")).await.unwrap();
    assert_eq!(on, "provider account standin switched on");
    let (_, models) = t.get(Some(&a.token), "/v1/models").await;
    assert_eq!(models.as_array().map(Vec::len), Some(1), "{models}");
    let next = queued(&t, &a, &p, "a bird").await;
    t.wait_state(&next, 1, Duration::from_secs(10)).await;
    assert_eq!(stats.jobs.load(Ordering::SeqCst), 2);
    let switches: Vec<(String, String)> =
        sqlx::query_as("SELECT action, subject FROM audit_log WHERE action IN ('provider_disabled', 'provider_enabled') ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(switches, [("provider_disabled".to_string(), "standin".to_string()), ("provider_enabled".to_string(), "standin".to_string())]);
    // an unknown label
    let e = cli::run(provider(ProviderAction::Disable { label: "nobody".into() }), cfg, || unreachable!("disable reads no key")).await.unwrap_err();
    assert_eq!(e, "There is no provider account with that label.");
}

#[tokio::test]
async fn an_account_without_a_price_is_skipped() {
    let t = app().await;
    let (ed, p) = editor_with_project(&t).await;
    // both in the model's list, the Kie account first
    let revana = t.route_to(Arc::new(FakeProvider::new())).await;
    let kie = t.route_to_as(Arc::new(FakeProvider::new()), "kie", json!({"usd_per_credit": 0.005}), KIE_PRICES, Place::First).await;
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap().account_id, kie);
    // Kie's price row goes away: that account is skipped, the next one in the list serves (a pair without a price would
    // escape the budgets)
    sqlx::query("DELETE FROM price_table WHERE provider = 'kie'").execute(&t.db).await.unwrap();
    let route = t.state.providers.route(&t.db, "seedance-2.5").await.unwrap();
    assert_eq!((route.account_id, route.provider_name.as_str()), (revana, "revana"));
    assert_eq!(admin::list_routes(&t.db, "seedance-2.5").await.unwrap(), ["1 fake-1 kie on", "2 fake-0 revana on"]);
    // the editor still has the model, and a request goes to the priced account with its price
    let (_, models) = t.get(Some(&ed.token), "/v1/models").await;
    assert_eq!(models.as_array().map(Vec::len), Some(1), "{models}");
    let id = queued(&t, &ed, &p, "a cat").await;
    let row = t.row(&id).await;
    assert_eq!((row["provider"].as_str(), row["provider_account_id"].as_str(), row["held_usd"].as_f64()), (Some("revana"), Some(revana.to_string().as_str()), Some(0.45)), "{row}");
    // with no priced account left there is no route at all
    sqlx::query("DELETE FROM price_table").execute(&t.db).await.unwrap();
    assert_eq!(t.state.providers.route(&t.db, "seedance-2.5").await.unwrap_err().code, "no_route");
    assert_eq!(t.get(Some(&ed.token), "/v1/models").await, (StatusCode::OK, json!([])));
    let (s, body) = t.submit(&ed, &p, "a dog").await;
    assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("no_route")), "{body}");
}

#[tokio::test]
async fn list_and_balance() {
    let mut t = app().await;
    let cfg = (*t.state.cfg).clone();
    let list = || provider(ProviderAction::List);
    assert_eq!(cli::run(list(), cfg.clone(), || unreachable!("list reads no key")).await.unwrap(), "no provider accounts");
    t.with_standin(60_000).await;
    let api = t.with_standin_kie(60_000).await.api.clone();
    admin::add_provider(&t.db, &cfg, "revana", "spare", &api, "spare-secret-9876", &json!({})).await.unwrap();
    let kie = account_id(&t, "standin-kie").await;
    // one line per account, by label, with only the last four characters of its key
    let lines = admin::list_accounts(&t.db).await.unwrap();
    assert_eq!(
        lines,
        [
            "spare revana on key \u{2026}9876 in-flight 0",
            "standin revana on key \u{2026}-key in-flight 0",
            "standin-kie kie on key \u{2026}-key in-flight 0",
        ]
    );
    // what is in flight (being sent or made) and the last fault show
    let (a, p) = editor_with_project(&t).await;
    let sent = queued(&t, &a, &p, "a cat").await;
    let made = queued(&t, &a, &p, "a dog").await;
    queued(&t, &a, &p, "a bird").await;
    sqlx::query("UPDATE generations SET state = 5 WHERE id = $1::uuid").bind(&sent).execute(&t.db).await.unwrap();
    sqlx::query("UPDATE generations SET state = 1 WHERE id = $1::uuid").bind(&made).execute(&t.db).await.unwrap();
    t.state.providers.note_fault(&t.db, kie, "no credit").await.unwrap();
    let line = cli::run(list(), cfg.clone(), || unreachable!("list reads no key")).await.unwrap();
    assert_eq!(
        line,
        "spare revana on key \u{2026}9876 in-flight 0\nstandin revana on key \u{2026}-key in-flight 0\nstandin-kie kie on key \u{2026}-key in-flight 2 fault: no credit"
    );
    for secret in [GOOD_KEY, "spare-secret", "secret-9876"] {
        assert!(!line.contains(secret), "{line}");
    }

    // the balance comes from the provider and is kept as a snapshot
    let standin = account_id(&t, "standin").await;
    assert_eq!(admin::account_balance(&t.db, &t.state.providers, "standin").await.unwrap(), 100.0);
    let snapshots = |account: Uuid| {
        let db = t.db.clone();
        async move {
            sqlx::query_scalar::<_, f64>("SELECT balance_usd::float8 FROM provider_balance_snapshots WHERE provider_account_id = $1 ORDER BY id")
                .bind(account)
                .fetch_all(&db)
                .await
                .unwrap()
        }
    };
    assert_eq!(snapshots(standin).await, [100.0]);
    // the command line asks through adapters of its own: the same answer, one more snapshot; Kie's credits in USD
    let balance = |label: &str| provider(ProviderAction::Balance { label: label.into() });
    assert_eq!(cli::run(balance("standin"), cfg.clone(), || unreachable!("balance reads no key")).await.unwrap(), "standin: 100.00 USD");
    assert_eq!(cli::run(balance("standin-kie"), cfg.clone(), || unreachable!("balance reads no key")).await.unwrap(), "standin-kie: 100.00 USD");
    assert_eq!(snapshots(standin).await, [100.0, 100.0]);
    assert_eq!(snapshots(kie).await, [100.0]);
    assert_eq!(cli::run(balance("nobody"), cfg.clone(), || unreachable!("balance reads no key")).await.unwrap_err(), "There is no provider account with that label.");
    // a provider that will not give one (the key is refused): a sentence without the key, and no snapshot
    let spare = account_id(&t, "spare").await;
    let e = admin::account_balance(&t.db, &t.state.providers, "spare").await.unwrap_err();
    assert_eq!((e.status, e.code), (StatusCode::BAD_GATEWAY, "provider_error"));
    assert!(e.message.starts_with("The provider did not give a balance") && !e.message.contains("spare-secret"), "{}", e.message);
    assert!(snapshots(spare).await.is_empty());
}

#[test]
fn the_provider_commands_parse_and_only_add_and_rotate_read_a_key() {
    let parse = |args: &[&str]| Cli::try_parse_from(std::iter::once("takes-server").chain(args.iter().copied())).map(|c| c.command.expect("a command"));
    let add = parse(&[
        "provider", "add", "--provider", "kie", "--label", "kie-main", "--base-url", "https://api.kie.example", "--option", "usd_per_credit=0.005", "--option",
        "download_hosts=a.example,b.example",
    ])
    .unwrap();
    match &add {
        Command::Provider { action: ProviderAction::Add { provider, label, base_url, option } } => {
            assert_eq!((provider.as_str(), label.as_str(), base_url.as_str()), ("kie", "kie-main", "https://api.kie.example"));
            assert_eq!(option, &strings(&["usd_per_credit=0.005", "download_hosts=a.example,b.example"]));
        }
        other => panic!("{other:?}"),
    }
    let set = parse(&["provider", "set", "--label", "kie-main", "--option", "hold_margin=1.45", "--max-in-flight", "3", "--per-10s", "5"]).unwrap();
    match &set {
        Command::Provider { action: ProviderAction::Set { label, option, max_in_flight, per_10s } } => {
            assert_eq!((label.as_str(), option.as_slice(), *max_in_flight, *per_10s), ("kie-main", &strings(&["hold_margin=1.45"])[..], Some(3), Some(5)));
        }
        other => panic!("{other:?}"),
    }
    let rotate = parse(&["provider", "rotate-key", "--label", "kie-main"]).unwrap();
    assert!(matches!(&rotate, Command::Provider { action: ProviderAction::RotateKey { label } } if label == "kie-main"), "{rotate:?}");
    // the key comes from TAKES_PROVIDER_KEY (or stdin) for these two only, and is never an argument
    assert_eq!(cli::secret_variable(&add), Some("TAKES_PROVIDER_KEY"));
    assert_eq!(cli::secret_variable(&rotate), Some("TAKES_PROVIDER_KEY"));
    assert!(parse(&["provider", "rotate-key", "--label", "kie-main", "--key", "sk-1234"]).is_err());
    assert!(parse(&["provider", "add", "--provider", "kie", "--label", "x", "--base-url", "https://a.example", "--key", "sk-1234"]).is_err());
    let readless: [&[&str]; 9] = [
        &["provider", "disable", "--label", "kie-main"],
        &["provider", "enable", "--label", "kie-main"],
        &["provider", "list"],
        &["provider", "balance", "--label", "kie-main"],
        &["route", "set", "--model", "seedance-2.5", "--account", "kie-main"],
        &["route", "add", "--model", "seedance-2.5", "--account", "kie-main"],
        &["route", "disable", "--model", "seedance-2.5", "--account", "kie-main"],
        &["route", "list", "--model", "seedance-2.5"],
        &["price", "set", "--provider", "kie", "--model", "seedance-2.5", "--per-second", "480p=0.14", "--per-second", "720p=0.315"],
    ];
    assert_eq!(cli::secret_variable(&set), None);
    for args in readless {
        let cmd = parse(args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        assert_eq!(cli::secret_variable(&cmd), None, "{args:?}");
    }
    assert!(matches!(parse(&["route", "add", "--model", "m", "--account", "b"]).unwrap(), Command::Route { action: RouteAction::Add { .. } }));
    // the admin's password is the only other secret
    assert_eq!(cli::secret_variable(&parse(&["admin", "create", "--email", "a@x.example", "--name", "A"]).unwrap()), Some("TAKES_ADMIN_PASSWORD"));
}
