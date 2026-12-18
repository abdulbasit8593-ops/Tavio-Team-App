//! The manager's calls through the app core (`Host`: what the Tauri commands `manage_*` and `invite_info` run). Only a
//! manager or an admin reaches them, each one sends exactly the contract's body, the server's refusals come back as its
//! own sentences, a provider key's text is sent once and kept nowhere, and an invite link tells its name before sign-in.

mod common;

use std::sync::Arc;

use common::{files_containing, key, open_host, person, random_hex, FakeGate, FakeRemote};
use serde_json::{json, Value};
use takes_app_core::manage::{InviteLookup, Key, KeyPatch, KeyText, NewKey, OpenInvite, Person, PersonPatch, Spend, MANAGERS_ONLY};
use takes_app_core::remote::{NEED_HTTPS, NOT_INVITE, OFFLINE, SIGN_IN_AGAIN};
use takes_app_core::{Host, MemoryKeychain, SIGN_IN_FIRST};

const SERVER: &str = "http://127.0.0.1:8787";
const PW: &str = "long enough pw";

fn team() -> Spend {
    Spend { spent_today_usd: 1.35, spent_week_usd: 4.2, spent_month_usd: 12.6, spent_total_usd: 40.05 }
}

fn invite_of(id: &str, name: Option<&str>) -> OpenInvite {
    OpenInvite {
        id: id.into(),
        name: name.map(Into::into),
        email: "new@x.co".into(),
        role: "editor".into(),
        created_at: 1_800_000_000_000,
        expires_at: 1_800_604_800_000,
        wrong_google: None,
    }
}

/// A host signed in as a person with `role`, whose server is a fake with two people, one open invite and two keys.
fn signed_in(role: &str) -> (tempfile::TempDir, Host, Arc<FakeRemote>) {
    let gate = FakeGate::new();
    gate.add_person("m@x.co", PW, role);
    let fake = FakeRemote::new();
    gate.serve("m@x.co", &fake);
    let sara = Person { spent_today_usd: 1.35, spent_total_usd: 40.05, videos_total: 88, ..person("p1", "Sara Khan", "editor") };
    fake.set_people(team(), vec![sara, person("p2", "Ali Raza", "manager")], vec![invite_of("i1", Some("Noor"))]);
    fake.set_keys(vec![
        Key { is_default: true, ..key("k1", "revana", "Revana main") },
        key("k2", "kie", "Kie spare"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let keychain = Arc::new(MemoryKeychain::default());
    let (host, _) = open_host(&["app.exe"], &dir.path().join("data"), &keychain, &gate);
    host.sign_in(SERVER, "m@x.co", PW).unwrap();
    (dir, host, fake)
}

fn last_call(fake: &FakeRemote) -> (String, Value) {
    fake.admin_calls().pop().expect("a manager call reached the server")
}

fn call(route: &str, body: Value) -> (String, Value) {
    (route.to_string(), body)
}

#[test]
fn the_role_from_the_sign_in_reaches_the_web_view_and_survives_a_restart() {
    let gate = FakeGate::new();
    gate.add_person("m@x.co", PW, "manager");
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let keychain = Arc::new(MemoryKeychain::default());
    {
        let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
        let s = host.sign_in(SERVER, "m@x.co", PW).unwrap();
        assert_eq!(s.user.as_ref().unwrap().role, "manager");
        // what the web view reads (`auth_state`) carries it
        assert_eq!(serde_json::to_value(host.auth_state()).unwrap()["user"]["role"], "manager");
    }
    gate.set_offline(true);
    let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
    assert_eq!(serde_json::to_value(host.auth_state()).unwrap()["user"]["role"], "manager", "kept across a restart");
}

#[test]
fn an_editor_never_reaches_a_manager_call() {
    let (_d, host, fake) = signed_in("editor");
    let before = fake.calls();
    let answers = [
        host.people().map(|_| ()),
        host.patch_person("p1", &PersonPatch { disabled: Some(true), ..Default::default() }).map(|_| ()),
        host.invite_person("Sara Khan", "sara@x.co", "editor").map(|_| ()),
        host.cancel_invite("i1"),
        host.keys().map(|_| ()),
        host.add_key("revana", "Revana two", "rv-key-made-up-0001", None).map(|_| ()),
        host.replace_key("k1", "rv-key-made-up-0002").map(|_| ()),
        host.patch_key("k1", &KeyPatch { make_default: Some(true), ..Default::default() }).map(|_| ()),
        host.refresh_balance("k1").map(|_| ()),
    ];
    for (n, answer) in answers.into_iter().enumerate() {
        assert_eq!(answer.unwrap_err(), MANAGERS_ONLY, "call {n}");
    }
    assert_eq!(fake.calls(), before, "not one call left the app");
    assert!(fake.admin_calls().is_empty());
    assert_eq!(MANAGERS_ONLY, "Only managers can do this.");
}

#[test]
fn nobody_signed_in_and_local_mode_have_no_manager_calls() {
    let gate = FakeGate::new();
    let dir = tempfile::tempdir().unwrap();
    let keychain = Arc::new(MemoryKeychain::default());
    let (host, _) = open_host(&["app.exe"], &dir.path().join("server"), &keychain, &gate);
    assert_eq!(host.people().unwrap_err(), SIGN_IN_FIRST);
    assert_eq!(host.keys().unwrap_err(), SIGN_IN_FIRST);
    let (local, _) = open_host(&["app.exe", "--local"], &dir.path().join("local"), &keychain, &gate);
    assert_eq!(local.people().unwrap_err(), "This mode runs on local files without a server.");
    assert_eq!(
        local.invite_info(&format!("{SERVER}/invite/abc")),
        InviteLookup::Refused { message: "This mode runs on local files without a server.".into() }
    );
}

#[test]
fn a_manager_or_an_admin_reads_the_people_with_the_team_spend_and_the_open_invites() {
    for role in ["manager", "admin"] {
        let (_d, host, fake) = signed_in(role);
        let people = host.people().unwrap();
        assert_eq!(people.team, team());
        let names: Vec<&str> = people.people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Ali Raza", "Sara Khan"], "{role}");
        let sara = &people.people[1];
        assert_eq!((sara.spent_today_usd, sara.spent_total_usd, sara.videos_total, sara.key_id.as_deref()), (1.35, 40.05, 88, None));
        assert_eq!(people.invites, [invite_of("i1", Some("Noor"))]);
        assert_eq!(fake.admin_calls(), [call("GET /v1/admin/people", Value::Null)]);
    }
}

#[test]
fn changing_a_persons_key_name_or_switch_sends_only_that_field() {
    let (_d, host, fake) = signed_in("manager");
    let on = |id: Option<&str>| PersonPatch { key_id: Some(id.map(Into::into)), ..Default::default() };
    let p = host.patch_person("p1", &on(Some("k2"))).unwrap();
    assert_eq!((p.key_id.as_deref(), p.key_label.as_deref()), (Some("k2"), Some("Kie spare")));
    let p = host.patch_person("p1", &on(None)).unwrap();
    assert_eq!((p.key_id, p.key_label), (None, None), "back on the team default");
    let p = host.patch_person("p1", &PersonPatch { name: Some("Sara K.".into()), ..Default::default() }).unwrap();
    assert_eq!(p.name, "Sara K.");
    let p = host.patch_person("p1", &PersonPatch { disabled: Some(true), ..Default::default() }).unwrap();
    assert!(p.disabled);
    assert_eq!(
        fake.admin_calls(),
        [
            call("PATCH /v1/admin/people/p1", json!({"key_id": "k2"})),
            call("PATCH /v1/admin/people/p1", json!({"key_id": null})),
            call("PATCH /v1/admin/people/p1", json!({"name": "Sara K."})),
            call("PATCH /v1/admin/people/p1", json!({"disabled": true})),
        ]
    );
    // the server's refusals come back as its own sentences
    assert_eq!(host.patch_person("p1", &on(Some("gone"))).unwrap_err(), "That key does not exist.");
    fake.refuse_next_admin(409, "not_yourself", "You cannot switch yourself off.");
    assert_eq!(
        host.patch_person("p2", &PersonPatch { disabled: Some(true), ..Default::default() }).unwrap_err(),
        "You cannot switch yourself off."
    );
}

#[test]
fn a_change_from_the_web_view_keeps_null_apart_from_absent() {
    // what the Tauri command `manage_patch_person` gets from the web view
    let read = |v: Value| serde_json::from_value::<PersonPatch>(v).unwrap();
    assert_eq!(read(json!({"key_id": null})).key_id, Some(None), "null: the team default");
    assert_eq!(read(json!({"key_id": "k1"})).key_id, Some(Some("k1".into())));
    assert_eq!(read(json!({"name": "Sara"})).key_id, None, "absent: the key stays");
    let keys = serde_json::from_value::<KeyPatch>(json!({"default": true})).unwrap();
    assert_eq!((keys.make_default, keys.enabled, keys.label.as_deref()), (Some(true), None, None));
    assert_eq!(serde_json::to_value(&keys).unwrap(), json!({"default": true}));
    assert_eq!(serde_json::to_value(PersonPatch::default()).unwrap(), json!({}));
}

#[test]
fn an_invite_comes_back_with_the_message_to_paste_and_both_links() {
    let (_d, host, fake) = signed_in("manager");
    let made = host.invite_person("  Sara Khan ", " sara.k@x.co ", "editor").unwrap();
    assert_eq!(last_call(&fake), call("POST /v1/admin/invites", json!({"name": "Sara Khan", "email": "sara.k@x.co", "role": "editor"})));
    assert!(made.message.contains(&made.invite_url) && made.message.contains(&made.download_url), "{}", made.message);
    assert!(made.message.starts_with("Hello Sara Khan"));
    // the link's token is not in Debug output (the link is for the person, not for logs)
    let token = made.invite_url.rsplit('/').next().unwrap().to_string();
    assert!(!format!("{made:?}").contains(&token));
    // it is listed as open until it is cancelled
    let open = host.people().unwrap().invites;
    assert_eq!((open[0].id.as_str(), open[0].name.as_deref()), (made.id.as_str(), Some("Sara Khan")));
    host.cancel_invite(&made.id).unwrap();
    assert_eq!(last_call(&fake), call(&format!("DELETE /v1/admin/invites/{}", made.id), Value::Null));
    assert!(fake.open_invites().iter().all(|i| i.id != made.id));
    // an email with an account: the server's sentence
    assert_eq!(host.invite_person("Ali", "ali@x.co", "manager").unwrap_err(), "That email already has an account.");
    assert_eq!(host.cancel_invite(&made.id).unwrap_err(), "That does not exist.");
}

#[test]
fn a_key_is_sent_once_and_kept_nowhere_on_this_computer() {
    let (dir, host, fake) = signed_in("manager");
    let secret = format!("kie-made-up-{}", random_hex(10));
    let added = host.add_key("kie", " Kie main ", &format!(" {secret}\n"), Some(0.005)).unwrap();
    assert_eq!(added.key_last4, secret[secret.len() - 4..]);
    let sent: Vec<(String, Value)> = fake.admin_calls().into_iter().filter(|(_, b)| b.to_string().contains(&secret)).collect();
    assert_eq!(
        sent,
        [call("POST /v1/admin/keys", json!({"provider": "kie", "label": "Kie main", "key": secret, "usd_per_credit": 0.005}))],
        "sent once, trimmed, with the dollars per credit"
    );
    // nothing the web view gets, and no file of the app (database, settings, media), holds it
    assert!(!serde_json::to_string(&added).unwrap().contains(&secret));
    assert!(!serde_json::to_string(&host.keys().unwrap()).unwrap().contains(&secret));
    assert!(files_containing(dir.path(), &secret).is_empty(), "on disk: {:?}", files_containing(dir.path(), &secret));

    // a Revana key goes without the dollars per credit
    let revana = format!("rv-made-up-{}", random_hex(10));
    host.add_key("revana", "Revana two", &revana, Some(0.01)).unwrap();
    assert_eq!(last_call(&fake), call("POST /v1/admin/keys", json!({"provider": "revana", "label": "Revana two", "key": revana})));

    // replacing a key sends the new text once
    let newer = format!("kie-made-up-{}", random_hex(10));
    let replaced = host.replace_key(&added.id, &format!("{newer} ")).unwrap();
    assert_eq!(replaced.key_last4, newer[newer.len() - 4..]);
    assert_eq!(last_call(&fake), call(&format!("POST /v1/admin/keys/{}/key", added.id), json!({"key": newer})));
    assert!(files_containing(dir.path(), &newer).is_empty());

    // the request bodies never show the key in Debug
    let body = NewKey { provider: "kie".into(), label: "x".into(), key: secret.clone(), usd_per_credit: Some(0.005) };
    assert!(!format!("{body:?}").contains(&secret), "{body:?}");
    assert!(!format!("{:?}", KeyText { key: secret.clone() }).contains(&secret));
}

#[test]
fn a_refused_key_shows_the_servers_sentence_and_never_the_key() {
    let (_d, host, fake) = signed_in("manager");
    // a label in use
    assert_eq!(host.add_key("revana", "Revana main", "rv-made-up-123456", None).unwrap_err(), "That label is already used by another key.");
    // a sentence that repeats the key does not show it
    let secret = format!("rv-made-up-{}", random_hex(10));
    fake.refuse_next_admin(422, "bad_key", &format!("The key {secret} is not a Revana key."));
    assert_eq!(host.add_key("revana", "Other", &secret, None).unwrap_err(), "The key •••• is not a Revana key.");
    fake.refuse_next_admin(422, "bad_key", &format!("The key {secret} is not a Revana key."));
    assert_eq!(host.replace_key("k1", &secret).unwrap_err(), "The key •••• is not a Revana key.");
    // a key the provider refuses is still saved, with its fault, so the manager sees it at once
    let saved = host.add_key("revana", "Refused one", "refused-made-up-9876", None).unwrap();
    assert_eq!((saved.last_fault.as_deref(), saved.key_last4.as_str()), (Some("key refused"), "9876"));
}

#[test]
fn a_key_without_its_parts_is_not_sent() {
    let (_d, host, fake) = signed_in("manager");
    let rate = "Enter the dollars per credit, for example 0.005.";
    for bad in [None, Some(0.0), Some(-0.005), Some(f64::NAN), Some(f64::INFINITY)] {
        assert_eq!(host.add_key("kie", "Kie two", "kie-made-up-1234", bad).unwrap_err(), rate, "{bad:?}");
    }
    assert_eq!(host.add_key("kie", "Kie two", "  ", Some(0.005)).unwrap_err(), "Paste the key.");
    assert_eq!(host.add_key("revana", " ", "rv-made-up-1234", None).unwrap_err(), "Give the key a label.");
    assert_eq!(host.replace_key("k1", "\n").unwrap_err(), "Paste the key.");
    assert!(fake.admin_calls().is_empty(), "nothing was sent");
}

#[test]
fn make_default_switch_off_and_a_balance_read() {
    let (_d, host, fake) = signed_in("manager");
    let k2 = host.patch_key("k2", &KeyPatch { make_default: Some(true), ..Default::default() }).unwrap();
    assert!(k2.is_default);
    assert_eq!(last_call(&fake), call("PATCH /v1/admin/keys/k2", json!({"default": true})));
    let order: Vec<String> = host.keys().unwrap().keys.into_iter().map(|k| k.id).collect();
    assert_eq!(order, ["k2", "k1"], "the default comes first");
    let k1 = host.patch_key("k1", &KeyPatch { enabled: Some(false), ..Default::default() }).unwrap();
    assert!(!k1.enabled);
    assert_eq!(last_call(&fake), call("PATCH /v1/admin/keys/k1", json!({"enabled": false})));
    host.patch_key("k1", &KeyPatch { label: Some("Revana old".into()), ..Default::default() }).unwrap();
    assert_eq!(last_call(&fake), call("PATCH /v1/admin/keys/k1", json!({"label": "Revana old"})));

    let read = host.refresh_balance("k1").unwrap();
    assert_eq!((read.balance_usd, read.balance_at), (Some(12.34), Some(1_800_000_100_000)));
    assert_eq!(last_call(&fake), call("POST /v1/admin/keys/k1/balance", Value::Null));
    // a provider that does not answer: the server's sentence, nothing changed
    fake.fail_balance(true);
    assert_eq!(host.refresh_balance("k1").unwrap_err(), "Revana did not answer. Try again in a moment.");
    assert_eq!(host.patch_key("nope", &KeyPatch { enabled: Some(true), ..Default::default() }).unwrap_err(), "That key does not exist.");
}

#[test]
fn without_a_connection_or_a_session_the_answer_is_a_plain_sentence() {
    let (_d, host, fake) = signed_in("manager");
    fake.set_offline(true);
    assert_eq!(host.people().unwrap_err(), OFFLINE);
    assert_eq!(host.keys().unwrap_err(), OFFLINE);
    fake.set_offline(false);
    // a manager made an editor since signing in: the server refuses with its sentence
    fake.refuse_next_admin(403, "forbidden", "Only managers can see this.");
    assert_eq!(host.people().unwrap_err(), "Only managers can see this.");
    fake.expire();
    assert_eq!(host.keys().unwrap_err(), SIGN_IN_AGAIN);
}

#[test]
fn an_invite_link_tells_its_name_before_anyone_signs_in() {
    let gate = FakeGate::new();
    let named = gate.add_named_invite("sara@x.co", "Sara Khan", "editor");
    let plain = gate.add_invite("ann@x.co");
    let dir = tempfile::tempdir().unwrap();
    let keychain = Arc::new(MemoryKeychain::default());
    let (host, _) = open_host(&["app.exe"], &dir.path().join("data"), &keychain, &gate);

    let found = host.invite_info(&format!(" {SERVER}/invite/{named} "));
    match &found {
        InviteLookup::Found { invite } => {
            assert_eq!((invite.name.as_deref(), invite.email.as_str(), invite.role.as_str()), (Some("Sara Khan"), "sara@x.co", "editor"));
        }
        other => panic!("expected the invite, got {other:?}"),
    }
    // what the web view reads
    assert_eq!(
        serde_json::to_value(&found).unwrap(),
        json!({"kind": "found", "invite": {"name": "Sara Khan", "email": "sara@x.co", "role": "editor", "server_name": "Tavio"}})
    );
    assert_eq!(gate.looked_up(), [named.clone()], "asked with the token, before any session");
    match host.invite_info(&format!("{SERVER}/invite/{plain}")) {
        InviteLookup::Found { invite } => assert_eq!(invite.name, None, "no name: the join screen keeps its name field"),
        other => panic!("expected the invite, got {other:?}"),
    }

    // a link that does not work: the server's sentence
    let gone = InviteLookup::Refused { message: "This invite link does not work any more. Ask your manager for a new one.".into() };
    assert_eq!(host.invite_info(&format!("{SERVER}/invite/not{named}")), gone);
    assert_eq!(serde_json::to_value(&gone).unwrap()["kind"], "refused");
    // the app's own checks come first, without asking anyone
    let asked = gate.looked_up().len();
    assert_eq!(host.invite_info("https://x.co/join/abc"), InviteLookup::Refused { message: NOT_INVITE.into() });
    assert_eq!(host.invite_info("http://takes.example.com/invite/abc"), InviteLookup::Refused { message: NEED_HTTPS.into() });
    assert_eq!(gate.looked_up().len(), asked);
    // no answer, or a server from before invite lookups: nothing is said, the join screen asks for the name
    gate.set_offline(true);
    assert_eq!(host.invite_info(&format!("{SERVER}/invite/{named}")), InviteLookup::Unknown);
    assert_eq!(serde_json::to_value(InviteLookup::Unknown).unwrap(), json!({"kind": "unknown"}));
    gate.set_offline(false);
    gate.set_old_server(true);
    assert_eq!(host.invite_info(&format!("{SERVER}/invite/{named}")), InviteLookup::Unknown);
    gate.set_old_server(false);

    // joining: the account gets the invite's name
    let s = host.accept_invite(&format!("{SERVER}/invite/{named}"), "Sara Khan", PW).unwrap();
    assert_eq!(s.user.unwrap().name, "Sara Khan");
}
