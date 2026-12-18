//! The manager's calls and the invite lookup over HTTP (`HttpRemote`, `HttpGate`) against a tiny server: the exact
//! JSON the app sends, the contract's JSON read back (times in Unix milliseconds, money in dollars), and the server's
//! sentences when it refuses.

mod common;

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use takes_app_core::manage::{KeyPatch, KeyText, NewInvite, NewKey, PersonPatch};
use takes_app_core::{Gate, HttpGate, HttpRemote, Remote, RemoteError};

/// One request as the tiny server saw it.
#[derive(Clone, Debug)]
struct Seen {
    /// "METHOD url"
    line: String,
    auth: Option<String>,
    content_type: Option<String>,
    body: String,
}

impl Seen {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{} sent a body that is not JSON ({e}): {:?}", self.line, self.body))
    }
}

/// A tiny server on this computer answering "METHOD url" with (status, body) and recording every request. Returns its
/// origin.
fn record(answers: Vec<(&str, u16, String)>) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let answers: Vec<(String, u16, String)> = answers.into_iter().map(|(k, s, b)| (k.to_string(), s, b)).collect();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let origin = format!("http://127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let line = format!("{} {}", req.method(), req.url());
            let header = |name: &'static str| req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.to_string());
            let (auth, content_type) = (header("Authorization"), header("Content-Type"));
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            log.lock().unwrap().push(Seen { line: line.clone(), auth, content_type, body });
            let (status, text) = answers.iter().find(|(k, _, _)| *k == line).map(|(_, s, b)| (*s, b.clone())).unwrap_or((404, "{}".into()));
            let json = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            let _ = req.respond(tiny_http::Response::from_string(text).with_status_code(status).with_header(json));
        }
    });
    (origin, seen)
}

/// The person object exactly as the contract writes it.
const SARA: &str = r#"{"id": "8d5c2c1e-0000-4000-8000-000000000001", "name": "Sara Khan", "email": "sara@example.com", "role": "editor", "disabled": false,
 "key_id": null, "key_label": null,
 "spent_today_usd": 1.35, "spent_week_usd": 4.2, "spent_month_usd": 12.6, "spent_total_usd": 40.05,
 "videos_today": 3, "videos_total": 88, "last_active_at": 1763100000000}"#;

/// The key object exactly as the contract writes it.
const REVANA: &str = r#"{"id": "6f1d1a7e-0000-4000-8000-000000000002", "provider": "revana", "label": "Revana main", "key_last4": "ab12", "enabled": true,
 "is_default": true, "people": 3, "in_flight": 0, "last_fault": null,
 "balance_usd": 12.34, "balance_at": 1763100000000,
 "spent_today_usd": 1.35, "spent_week_usd": 4.2, "spent_month_usd": 12.6, "spent_total_usd": 40.05}"#;

fn refusal(code: &str, message: &str) -> String {
    json!({"error": {"code": code, "message": message}}).to_string()
}

#[test]
fn people_reads_the_contracts_json_with_the_session_token() {
    let token = common::random_hex(24);
    let people = format!(
        r#"{{"team": {{"spent_today_usd": 2.5, "spent_week_usd": 9.75, "spent_month_usd": 31.2, "spent_total_usd": 1040.05}},
            "people": [{SARA}, {{"id": "p2", "name": "Ali Raza", "email": "ali@example.com", "role": "manager", "disabled": true,
              "key_id": "k9", "key_label": "Kie spare", "spent_today_usd": 0, "spent_week_usd": 0, "spent_month_usd": 0,
              "spent_total_usd": 0, "videos_today": 0, "videos_total": 0, "last_active_at": null}}],
            "invites": [{{"id": "i1", "name": "Noor", "email": "noor@example.com", "role": "editor", "created_at": 1763000000000, "expires_at": 1763604800000}},
                        {{"id": "i2", "name": null, "email": "old@example.com", "role": "manager", "created_at": 1762000000000, "expires_at": 1762604800000}}]}}"#
    );
    let (origin, seen) = record(vec![("GET /v1/admin/people", 200, people)]);
    let got = HttpRemote::new(&origin, &token).people().unwrap();
    assert_eq!(
        (got.team.spent_today_usd, got.team.spent_week_usd, got.team.spent_month_usd, got.team.spent_total_usd),
        (2.5, 9.75, 31.2, 1040.05)
    );
    let sara = &got.people[0];
    assert_eq!((sara.id.as_str(), sara.name.as_str(), sara.email.as_str(), sara.role.as_str()), ("8d5c2c1e-0000-4000-8000-000000000001", "Sara Khan", "sara@example.com", "editor"));
    assert_eq!((sara.disabled, sara.key_id.as_deref(), sara.key_label.as_deref()), (false, None, None));
    assert_eq!((sara.spent_today_usd, sara.spent_week_usd, sara.spent_month_usd, sara.spent_total_usd), (1.35, 4.2, 12.6, 40.05));
    assert_eq!((sara.videos_today, sara.videos_total, sara.last_active_at), (3, 88, Some(1_763_100_000_000)));
    let ali = &got.people[1];
    assert_eq!((ali.disabled, ali.key_id.as_deref(), ali.key_label.as_deref(), ali.last_active_at), (true, Some("k9"), Some("Kie spare"), None));
    assert_eq!(got.invites.len(), 2);
    assert_eq!((got.invites[0].name.as_deref(), got.invites[0].created_at, got.invites[0].expires_at), (Some("Noor"), 1_763_000_000_000, 1_763_604_800_000));
    assert_eq!((got.invites[1].name.as_deref(), got.invites[1].role.as_str()), (None, "manager"));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].auth.as_deref(), Some(format!("Bearer {token}").as_str()));
    // what the web view gets is the same JSON, money and milliseconds untouched
    let shown = serde_json::to_value(&got.people[0]).unwrap();
    assert_eq!(shown, serde_json::from_str::<Value>(SARA).unwrap());
}

#[test]
fn a_change_to_a_person_sends_only_the_fields_set() {
    let (origin, seen) = record(vec![("PATCH /v1/admin/people/p1", 200, SARA.to_string())]);
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    let patches = [
        (PersonPatch { key_id: Some(None), ..Default::default() }, json!({"key_id": null})),
        (PersonPatch { key_id: Some(Some("k2".into())), ..Default::default() }, json!({"key_id": "k2"})),
        (PersonPatch { name: Some("Sara K.".into()), ..Default::default() }, json!({"name": "Sara K."})),
        (PersonPatch { disabled: Some(false), ..Default::default() }, json!({"disabled": false})),
        (PersonPatch { role: Some("manager".into()), ..Default::default() }, json!({"role": "manager"})),
    ];
    for (patch, _) in &patches {
        assert_eq!(remote.patch_person("p1", patch).unwrap().name, "Sara Khan");
    }
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), patches.len());
    for (s, (_, want)) in seen.iter().zip(&patches) {
        assert_eq!((s.line.as_str(), s.content_type.as_deref()), ("PATCH /v1/admin/people/p1", Some("application/json")));
        assert_eq!(s.json(), *want);
    }
    assert_eq!(seen[0].body, r#"{"key_id":null}"#, "null, not a missing field");
}

#[test]
fn an_invite_sends_the_name_email_and_role_and_reads_the_message_and_links() {
    let made = json!({
        "id": "i9", "invite_url": "https://takes.example.com/invite/Zz09_-tok", "download_url": "https://takes.example.com/download",
        "expires_at": 1763604800000_i64,
        "message": "Hello Sara Khan, you are invited to Tavio Generator.\nDownload it: https://takes.example.com/download\nThen open Tavio Generator and paste this link: https://takes.example.com/invite/Zz09_-tok"
    });
    let (origin, seen) = record(vec![
        ("POST /v1/admin/invites", 201, made.to_string()),
        ("DELETE /v1/admin/invites/i9", 204, String::new()),
        ("DELETE /v1/admin/invites/i8", 404, refusal("not_found", "That does not exist.")),
    ]);
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    let body = NewInvite { name: "Sara Khan".into(), email: "sara@example.com".into(), role: "editor".into() };
    let got = remote.invite(&body).unwrap();
    assert_eq!((got.id.as_str(), got.expires_at), ("i9", 1_763_604_800_000));
    assert_eq!(got.invite_url, "https://takes.example.com/invite/Zz09_-tok");
    assert_eq!(got.download_url, "https://takes.example.com/download");
    assert_eq!(got.message, made["message"]);
    remote.cancel_invite("i9").expect("204 is done");
    assert_eq!(remote.cancel_invite("i8").unwrap_err().sentence(), "That does not exist.");
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].line, "POST /v1/admin/invites");
    assert_eq!(seen[0].json(), json!({"name": "Sara Khan", "email": "sara@example.com", "role": "editor"}));
    assert_eq!((seen[1].line.as_str(), seen[1].body.as_str()), ("DELETE /v1/admin/invites/i9", ""));
}

#[test]
fn adding_a_key_sends_the_contracts_body_once_and_reads_the_key() {
    let added = REVANA.to_string();
    let (origin, seen) = record(vec![("POST /v1/admin/keys", 201, added)]);
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    let secret = format!("kie-made-up-{}", common::random_hex(10));
    let kie = NewKey { provider: "kie".into(), label: "Kie main".into(), key: secret.clone(), usd_per_credit: Some(0.005) };
    let key = remote.add_key(&kie).unwrap();
    assert_eq!((key.provider.as_str(), key.label.as_str(), key.key_last4.as_str()), ("revana", "Revana main", "ab12"));
    assert_eq!((key.enabled, key.is_default, key.people, key.in_flight, key.last_fault.as_deref()), (true, true, 3, 0, None));
    assert_eq!((key.balance_usd, key.balance_at), (Some(12.34), Some(1_763_100_000_000)));
    assert_eq!((key.spent_today_usd, key.spent_week_usd, key.spent_month_usd, key.spent_total_usd), (1.35, 4.2, 12.6, 40.05));
    let revana = NewKey { provider: "revana".into(), label: "Revana main".into(), key: "rv-made-up-0001".into(), usd_per_credit: None };
    remote.add_key(&revana).unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "each key went once");
    assert_eq!((seen[0].line.as_str(), seen[0].content_type.as_deref()), ("POST /v1/admin/keys", Some("application/json")));
    assert_eq!(seen[0].json(), json!({"provider": "kie", "label": "Kie main", "key": secret, "usd_per_credit": 0.005}));
    assert_eq!(seen[1].json(), json!({"provider": "revana", "label": "Revana main", "key": "rv-made-up-0001"}), "no dollars per credit for Revana");
}

#[test]
fn a_refused_key_is_the_servers_sentence() {
    let (origin, _) = record(vec![("POST /v1/admin/keys", 409, refusal("label_taken", "That label is already used by another key."))]);
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    let body = NewKey { provider: "revana".into(), label: "Revana main".into(), key: "rv-made-up-0001".into(), usd_per_credit: None };
    match remote.add_key(&body) {
        Err(e @ RemoteError::Api { status: 409, .. }) => assert_eq!(e.sentence(), "That label is already used by another key."),
        other => panic!("expected the server's refusal, got {other:?}"),
    }
}

#[test]
fn keys_are_listed_replaced_changed_and_their_balance_read() {
    let keys = format!(r#"{{"keys": [{REVANA}, {{"id": "k2", "provider": "kie", "label": "Kie spare", "key_last4": "9z9z", "enabled": false,
        "is_default": false, "people": 0, "in_flight": 2, "last_fault": "key refused", "balance_usd": null, "balance_at": null,
        "spent_today_usd": 0, "spent_week_usd": 0, "spent_month_usd": 0.5, "spent_total_usd": 7}}], "providers": ["revana", "kie"]}}"#);
    let provider_down = refusal("provider_failed", "Revana did not answer. Try again in a moment.");
    let (origin, seen) = record(vec![
        ("GET /v1/admin/keys", 200, keys),
        ("POST /v1/admin/keys/k1/key", 200, REVANA.to_string()),
        ("PATCH /v1/admin/keys/k1", 200, REVANA.to_string()),
        ("POST /v1/admin/keys/k1/balance", 200, REVANA.to_string()),
        ("POST /v1/admin/keys/k2/balance", 502, provider_down),
        ("POST /v1/admin/keys/k3/balance", 502, "<html>Bad gateway</html>".to_string()),
    ]);
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    let got = remote.keys().unwrap();
    assert_eq!(got.providers, ["revana", "kie"]);
    let k2 = &got.keys[1];
    assert_eq!((k2.enabled, k2.in_flight, k2.last_fault.as_deref(), k2.balance_usd, k2.balance_at), (false, 2, Some("key refused"), None, None));
    assert_eq!((k2.spent_month_usd, k2.spent_total_usd), (0.5, 7.0));

    let secret = format!("rv-made-up-{}", common::random_hex(10));
    remote.rotate_key("k1", &KeyText { key: secret.clone() }).unwrap();
    remote.patch_key("k1", &KeyPatch { make_default: Some(true), ..Default::default() }).unwrap();
    remote.patch_key("k1", &KeyPatch { enabled: Some(false), ..Default::default() }).unwrap();
    remote.patch_key("k1", &KeyPatch { label: Some("Revana old".into()), ..Default::default() }).unwrap();
    assert_eq!(remote.refresh_balance("k1").unwrap().balance_usd, Some(12.34));
    // a provider that fails: 502 with the server's own sentence
    match remote.refresh_balance("k2") {
        Err(e @ RemoteError::Api { status: 502, .. }) => assert_eq!(e.sentence(), "Revana did not answer. Try again in a moment."),
        other => panic!("expected the server's sentence, got {other:?}"),
    }
    // a 5xx without the server's error body (a proxy in front of it) is server trouble
    let e = remote.refresh_balance("k3").unwrap_err();
    assert!(matches!(e, RemoteError::Server(_)), "{e:?}");
    assert_eq!(e.sentence(), "The server has a problem. Try again in a moment.");

    let seen = seen.lock().unwrap();
    let sent: Vec<(&str, Value)> = seen[1..5].iter().map(|s| (s.line.as_str(), s.json())).collect();
    assert_eq!(
        sent,
        [
            ("POST /v1/admin/keys/k1/key", json!({"key": secret})),
            ("PATCH /v1/admin/keys/k1", json!({"default": true})),
            ("PATCH /v1/admin/keys/k1", json!({"enabled": false})),
            ("PATCH /v1/admin/keys/k1", json!({"label": "Revana old"})),
        ]
    );
    assert_eq!(seen[5].line, "POST /v1/admin/keys/k1/balance");
}

#[test]
fn an_editors_token_gets_the_servers_refusal() {
    let (origin, _) = record(vec![("GET /v1/admin/people", 403, refusal("forbidden", "Only managers can see this."))]);
    let e = HttpRemote::new(&origin, &common::random_hex(24)).people().unwrap_err();
    assert!(matches!(e, RemoteError::Api { status: 403, .. }), "{e:?}");
    assert_eq!(e.sentence(), "Only managers can see this.");
}

#[test]
fn an_invite_lookup_needs_no_session_and_reads_the_name() {
    let token = format!("Zz09_-{}", common::random_hex(8));
    let named = json!({"name": "Sara Khan", "email": "sara@example.com", "role": "editor", "server_name": "Tavio"}).to_string();
    let plain = json!({"name": null, "email": "ann@example.com", "role": "manager", "server_name": "Tavio"}).to_string();
    let (origin, seen) = record(vec![
        (&*format!("GET /v1/invites/{token}"), 200, named),
        ("GET /v1/invites/plain", 200, plain),
        ("GET /v1/invites/used", 404, refusal("invite_not_found", "This invite link does not work any more. Ask your manager for a new one.")),
    ]);
    let gate = HttpGate::new();
    let got = gate.invite_info(&origin, &token).unwrap();
    assert_eq!((got.name.as_deref(), got.email.as_str(), got.role.as_str(), got.server_name.as_deref()), (Some("Sara Khan"), "sara@example.com", "editor", Some("Tavio")));
    let got = gate.invite_info(&origin, "plain").unwrap();
    assert_eq!((got.name, got.role.as_str()), (None, "manager"));
    match gate.invite_info(&origin, "used") {
        Err(e @ RemoteError::Api { status: 404, .. }) => assert_eq!(e.sentence(), "This invite link does not work any more. Ask your manager for a new one."),
        other => panic!("expected the server's refusal, got {other:?}"),
    }
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].line, format!("GET /v1/invites/{token}"));
    assert!(seen.iter().all(|s| s.auth.is_none()), "no session is sent: {seen:?}");
}

#[test]
fn an_invite_lookup_that_gets_no_answer_never_shows_the_token() {
    // a port nobody listens on
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let token = format!("tok{}", common::random_hex(12));
    let e = HttpGate::new().invite_info(&format!("http://127.0.0.1:{port}"), &token).unwrap_err();
    assert!(matches!(e, RemoteError::Offline(_)), "{e:?}");
    assert!(!format!("{e:?}").contains(&token), "{e:?}");
}
