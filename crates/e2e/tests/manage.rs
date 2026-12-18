//! The manager side end to end (2026-11-14): the team server with its workers, a provider stand-in at the providers'
//! addresses, and the app core's own HTTP client (`Host` over `HttpGate` and `HttpRemote`: what the Tauri commands
//! `manage_*` and `invite_info` and the join screen call). An admin invites a person by the name Slack shows and the
//! person joins under it; a key goes to its provider and only its last four characters come back; a person put on a key
//! spends on that key, and the spend reaches the People and Keys answers; a manager changes keys, invites and names;
//! editors never reach a manager's answer; a person switched off is signed out and what they had not sent is cancelled.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use common::*;
use serde_json::json;
use takes_app_core::manage::{InviteInfo, InviteLookup, Key, KeyPatch, Keys, NewKey, People, Person, PersonPatch, Spend, MANAGERS_ONLY};
use takes_app_core::{RemoteError, SyncTiming};
use takes_server::auth::Role;
use takes_server::http::invites::INVITE_GONE;
use takes_server::testutil::{StatusCode, Value};

const JOB_MS: u64 = 600;
const DONE_WITHIN: Duration = Duration::from_secs(45);
/// A key the stand-in does not take (made up, as long as a real one).
const WRONG_KEY: &str = "e2e-mgr-wrong-key-8N2V";
/// Kie's dollars per credit as a manager types it: the stand-in's 20,000 credits are then 80 dollars.
const KIE_RATE: f64 = 0.004;

/// A team server whose provider addresses are the stand-in's, and its admin, signed in through the app core.
struct Team {
    w: World,
    boss: Laptop,
    boss_id: String,
    boss_dir: tempfile::TempDir,
}

/// Someone the admin invited through the app core, who joined with the link through the app core on their own laptop.
struct Member {
    laptop: Laptop,
    id: String,
    email: String,
    password: String,
    _dir: tempfile::TempDir,
}

fn team() -> Team {
    let w = keys_world(JOB_MS);
    let boss_dir = folder();
    let boss = laptop(&w.base(), boss_dir.path());
    let password = w.person("boss@test.local", "Boss", Role::Admin);
    boss.sign_in("boss@test.local", &password);
    let boss_id = boss.host.auth_state().user.expect("the admin is signed in").id;
    Team { w, boss, boss_id, boss_dir }
}

impl Team {
    /// Invites `name` through the admin's app and joins with the link on a new laptop.
    fn join(&self, name: &str, email: &str) -> Member {
        let made = self.boss.host.invite_person(name, email, "editor").expect("the invite");
        let dir = folder();
        let laptop = laptop(&self.w.base(), dir.path());
        let password = random_text();
        let state = laptop.host.accept_invite(&made.invite_url, name, &password).expect("joined");
        let id = state.user.expect("signed in").id;
        Member { laptop, id, email: email.to_string(), password, _dir: dir }
    }

    /// A manager (not an admin), signed in through the app core on a new laptop.
    fn manager(&self, email: &str, name: &str) -> (Laptop, tempfile::TempDir) {
        let dir = folder();
        let laptop = laptop(&self.w.base(), dir.path());
        let password = self.w.person(email, name, Role::Manager);
        laptop.sign_in(email, &password);
        (laptop, dir)
    }
}

fn person<'a>(people: &'a People, id: &str) -> &'a Person {
    people.people.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("person {id} is not listed: {people:?}"))
}

fn key<'a>(keys: &'a Keys, id: &str) -> &'a Key {
    keys.keys.iter().find(|k| k.id == id).unwrap_or_else(|| panic!("key {id} is not listed: {keys:?}"))
}

/// Dollars as whole cents (the answers are rounded to cents).
fn cents(usd: f64) -> i64 {
    (usd * 100.0).round() as i64
}

/// Today, this week, this month and all time, in cents.
fn of_person(p: &Person) -> [i64; 4] {
    [cents(p.spent_today_usd), cents(p.spent_week_usd), cents(p.spent_month_usd), cents(p.spent_total_usd)]
}

fn of_key(k: &Key) -> [i64; 4] {
    [cents(k.spent_today_usd), cents(k.spent_week_usd), cents(k.spent_month_usd), cents(k.spent_total_usd)]
}

fn of_team(s: &Spend) -> [i64; 4] {
    [cents(s.spent_today_usd), cents(s.spent_week_usd), cents(s.spent_month_usd), cents(s.spent_total_usd)]
}

/// One video's charge: the ledger's settle amount, and whether it falls in today, this week (from Monday) and this
/// month of the server's budget calendar (UTC in these tests). A test that runs over midnight still knows where it is.
struct Charge {
    usd: f64,
    day: bool,
    week: bool,
    month: bool,
}

fn charge(w: &World, sid: &str) -> Charge {
    let (usd, day, week, month): (f64, bool, bool, bool) = w
        .rt
        .block_on(
            sqlx::query_as(
                "SELECT amount_usd::float8,
                        date_trunc('day', at AT TIME ZONE 'UTC') = date_trunc('day', now() AT TIME ZONE 'UTC'),
                        date_trunc('week', at AT TIME ZONE 'UTC') = date_trunc('week', now() AT TIME ZONE 'UTC'),
                        date_trunc('month', at AT TIME ZONE 'UTC') = date_trunc('month', now() AT TIME ZONE 'UTC')
                   FROM usage_ledger WHERE generation_id = $1::uuid AND kind = 'settle'",
            )
            .bind(sid)
            .fetch_one(&w.app().db),
        )
        .expect("the video's settle row");
    Charge { usd, day, week, month }
}

/// What these charges add up to today, this week, this month and in all, in cents (summed, then rounded, as the server
/// does).
fn figures(charges: &[&Charge]) -> [i64; 4] {
    let sum = |within: fn(&Charge) -> bool| cents(charges.iter().filter(|c| within(c)).map(|c| c.usd).sum::<f64>());
    [sum(|c| c.day), sum(|c| c.week), sum(|c| c.month), sum(|_| true)]
}

/// One text column (or null) of the row with id `$1`.
fn text(w: &World, sql: &'static str, id: &str) -> Option<String> {
    w.rt.block_on(sqlx::query_scalar::<_, Option<String>>(sql).bind(id).fetch_one(&w.app().db)).unwrap_or_else(|e| panic!("{sql}: {e}"))
}

/// One whole number of the row with id `$1` (or of the whole table when the query has no `$1`).
fn number(w: &World, sql: &'static str, id: Option<&str>) -> i64 {
    let query = sqlx::query_scalar::<_, i64>(sql);
    let query = match id {
        Some(id) => query.bind(id.to_string()),
        None => query,
    };
    w.rt.block_on(query.fetch_one(&w.app().db)).unwrap_or_else(|e| panic!("{sql}: {e}"))
}

/// Whether `bytes` hold `needle` anywhere.
fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

/// Waits until `what` holds, for at most `within`.
fn wait_until(within: Duration, waiting_for: &str, what: impl Fn() -> bool) {
    let deadline = Instant::now() + within;
    while !what() {
        assert!(Instant::now() < deadline, "waited {within:?} for {waiting_for}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn an_invite_by_the_slack_name_becomes_the_account_name() {
    let t = team();
    let base = t.w.base();
    let made = t.boss.host.invite_person(" Sara Khan ", "sara@test.local", "editor").expect("the invite");

    // both links point at this server: the invite link and the installer download. The token opens an account, so no
    // message of this test shows it.
    let token = made
        .invite_url
        .strip_prefix(&format!("{base}/invite/"))
        .map(str::to_string)
        .unwrap_or_else(|| panic!("the invite link does not point at {base}"));
    assert!(token.len() >= 20, "a long token");
    assert_eq!(made.download_url, format!("{base}/download"));
    // the text to paste into Slack: hello by name, the download link, then what to do with the invite link
    let shown = made.message.replace(&token, "<token>");
    assert_eq!(made.message.lines().next(), Some("Hello Sara Khan, you are invited to Tavio Generator."), "{shown}");
    let download = made.message.find(&made.download_url);
    let paste = made.message.find(&format!("open Tavio Generator and paste this link: {}", made.invite_url));
    assert!(matches!((download, paste), (Some(d), Some(p)) if d < p), "{shown}");
    // good for a week; the token stays out of Debug
    let week_ms = 7 * 24 * 3600 * 1000;
    assert!((made.expires_at - now() * 1000 - week_ms).abs() < 120_000, "it expires at {}", made.expires_at);
    assert!(!format!("{made:?}").contains(&token), "the invite's Debug shows its token");
    // the server keeps the invite with that name
    let kept: (Option<String>, String, String) = t
        .w
        .rt
        .block_on(sqlx::query_as("SELECT name, email, role FROM invites WHERE id = $1::uuid").bind(&made.id).fetch_one(&t.w.app().db))
        .expect("the invite's row");
    assert_eq!(kept, (Some("Sara Khan".to_string()), "sara@test.local".to_string(), "editor".to_string()));

    // the admin's People lists it as an open invite, with the name
    let people = t.boss.host.people().expect("the people");
    let open: Vec<_> = people.invites.iter().map(|i| (i.id.as_str(), i.name.as_deref(), i.email.as_str(), i.role.as_str(), i.expires_at)).collect();
    assert_eq!(open, [(made.id.as_str(), Some("Sara Khan"), "sara@test.local", "editor", made.expires_at)]);
    assert!((people.invites[0].created_at - (made.expires_at - week_ms)).abs() < 1_000, "made at {}", people.invites[0].created_at);

    // the link's own page greets her by name and offers the installer, without showing the token
    let (status, kind, page) = t.w.rt.block_on(t.w.app().get_raw(None, &format!("/invite/{token}")));
    let page = String::from_utf8_lossy(&page).into_owned();
    let shown = page.replace(&token, "<token>");
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert!(kind.unwrap_or_default().starts_with("text/html"));
    assert!(page.contains("Hello Sara Khan, you are invited to Tavio Generator.") && page.contains("Download Tavio Generator"), "{shown}");
    assert!(!page.contains(&token), "the page holds the token");

    // on Sara's new laptop, before anyone signs in, the link tells who it is for
    let dir = folder();
    let sara = laptop(&base, dir.path());
    let invite = InviteInfo {
        name: Some("Sara Khan".to_string()),
        email: "sara@test.local".to_string(),
        role: "editor".to_string(),
        server_name: Some(base.trim_start_matches("http://").to_string()),
    };
    assert_eq!(sara.host.invite_info(&made.invite_url), InviteLookup::Found { invite });

    // she joins; the app sends another name in the body, and the account gets the invite's
    let password = random_text();
    let state = sara.host.accept_invite(&made.invite_url, "Somebody Else", &password).expect("joined");
    let user = state.user.expect("signed in");
    assert_eq!((user.name.as_str(), user.email.as_str(), user.role.as_str()), ("Sara Khan", "sara@test.local", "editor"));
    assert_eq!(text(&t.w, "SELECT name FROM users WHERE id = $1::uuid", &user.id).as_deref(), Some("Sara Khan"));
    // the link is used up: the join screen gets the server's sentence, and so does the link's page
    assert_eq!(sara.host.invite_info(&made.invite_url), InviteLookup::Refused { message: INVITE_GONE.to_string() });
    let (status, _, page) = t.w.rt.block_on(t.w.app().get_raw(None, &format!("/invite/{token}")));
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(String::from_utf8_lossy(&page).contains(INVITE_GONE));

    // the open invite is gone; she is listed under that name, on the team default, with nothing spent
    let people = t.boss.host.people().expect("the people");
    assert!(people.invites.is_empty(), "{:?}", people.invites);
    let names: Vec<&str> = people.people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Boss", "Sara Khan"]);
    let new = Person {
        id: user.id.clone(),
        name: "Sara Khan".to_string(),
        email: "sara@test.local".to_string(),
        role: "editor".to_string(),
        disabled: false,
        key_id: None,
        key_label: None,
        spent_today_usd: 0.0,
        spent_week_usd: 0.0,
        spent_month_usd: 0.0,
        spent_total_usd: 0.0,
        videos_today: 0,
        videos_total: 0,
        last_active_at: None,
        signs_in_with: Some("password".to_string()),
        reset_link: None,
    };
    assert_eq!(person(&people, &user.id), &new);
    assert_eq!(people.team, Spend::default());

    // the same address again, in other letters: the server's sentence
    assert_eq!(t.boss.host.invite_person("Sara Again", "SARA@test.local", "editor").unwrap_err(), "Someone already has an account with that email.");

    // an invite made without a name (`takes-server invite`) is listed without one, and its link names nobody: the person
    // types their name
    let plain = t.w.invite("omar@test.local");
    let people = t.boss.host.people().expect("the people");
    let open: Vec<_> = people.invites.iter().map(|i| (i.email.as_str(), i.name.clone())).collect();
    assert_eq!(open, [("omar@test.local", None)]);
    let omar_dir = folder();
    let omar = laptop(&base, omar_dir.path());
    match omar.host.invite_info(&plain) {
        InviteLookup::Found { invite } => assert_eq!((invite.name, invite.email.as_str()), (None, "omar@test.local")),
        other => panic!("the invite expected, got {other:?}"),
    }
    omar.join(&plain, "Omar Farooq");
    assert_eq!(omar.host.auth_state().user.expect("signed in").name, "Omar Farooq");
}

#[test]
fn a_key_goes_to_its_provider_and_only_its_last_four_come_back() {
    let t = team();
    let boss = &t.boss.host;
    let api = format!("http://{}", t.w.standin[0]);

    // a Revana key, pasted with spaces and a line end around it: kept at Revana's address (here the stand-in's), its
    // balance read at once
    let main = boss.add_key("revana", "Revana main", &format!("  {STANDIN_KEY}\n"), None).expect("the Revana key");
    assert_eq!((main.provider.as_str(), main.label.as_str(), main.key_last4.as_str()), ("revana", "Revana main", "5R7T"));
    assert_eq!((main.enabled, main.is_default, main.people, main.in_flight, main.last_fault.as_deref()), (true, true, 0, 0, None));
    assert_eq!(main.balance_usd, Some(100.0));
    let read_at = main.balance_at.expect("when the balance was read");
    assert!((read_at - now() * 1000).abs() < 120_000, "read at {read_at}");
    assert_eq!(of_key(&main), [0; 4]);
    // on the server: the account at the provider's address with the key sealed, priced, first in the model's list
    let (provider, base_url, last4, sealed): (String, String, String, Vec<u8>) = t
        .w
        .rt
        .block_on(
            sqlx::query_as("SELECT provider, base_url, key_last4, key_enc FROM provider_accounts WHERE id = $1::uuid").bind(&main.id).fetch_one(&t.w.app().db),
        )
        .expect("the account's row");
    assert_eq!((provider.as_str(), base_url.as_str(), last4.as_str()), ("revana", api.as_str(), "5R7T"));
    assert!(!holds(&sealed, STANDIN_KEY.as_bytes()), "the key is sealed");
    assert_eq!(t.w.routes(), ["1 Revana main revana on"]);
    assert_eq!(number(&t.w, "SELECT count(*) FROM price_table WHERE provider = 'revana' AND model = 'seedance-2.5'", None), 1);

    // a Kie key with its dollars per credit: its balance is its credits at that rate
    let spare = boss.add_key("kie", "Kie spare", STANDIN_KEY, Some(KIE_RATE)).expect("the Kie key");
    assert_eq!((spare.provider.as_str(), spare.is_default, spare.balance_usd, spare.last_fault.as_deref()), ("kie", false, Some(80.0), None));
    let (base_url, options): (String, Value) = t
        .w
        .rt
        .block_on(sqlx::query_as("SELECT base_url, options FROM provider_accounts WHERE id = $1::uuid").bind(&spare.id).fetch_one(&t.w.app().db))
        .expect("the account's row");
    assert_eq!((base_url.as_str(), options), (api.as_str(), json!({"usd_per_credit": KIE_RATE, "upload_base": api})));
    assert_eq!(t.w.routes(), ["1 Revana main revana on", "2 Kie spare kie on"]);
    assert_eq!(number(&t.w, "SELECT count(*) FROM price_table WHERE provider = 'kie' AND model = 'seedance-2.5'", None), 1);

    // a key the provider refuses is kept, with the fault the manager sees at once
    let old = boss.add_key("revana", "Revana old", WRONG_KEY, None).expect("the refused key is kept");
    assert_eq!((old.key_last4.as_str(), old.last_fault.as_deref(), old.balance_usd, old.balance_at), ("8N2V", Some("key refused"), None, None));

    // what the server refuses comes back as its own sentence
    assert_eq!(boss.add_key("revana", "Revana main", STANDIN_KEY, None).unwrap_err(), "A key is already called that. Give this one another name.");
    assert_eq!(boss.add_key("revana", "Too short", "abc12", None).unwrap_err(), "The provider key is missing or too short.");
    assert_eq!(boss.add_key("higgsfield", "Later", STANDIN_KEY, None).unwrap_err(), "Choose Revana or Kie.");
    // Kie without its dollars per credit: the app's client gets the server's refusal and its sentence...
    let remote = t.boss.core().remote.clone().expect("the admin's server");
    let no_rate = NewKey { provider: "kie".to_string(), label: "Kie no rate".to_string(), key: STANDIN_KEY.to_string(), usd_per_credit: None };
    let refused = remote.add_key(&no_rate).unwrap_err();
    assert!(matches!(&refused, RemoteError::Api { status: 422, code, .. } if code == "bad_provider_options"), "{refused:?}");
    assert_eq!(refused.sentence(), "Give the dollars per Kie credit, for example 0.005.");
    // ...and the app asks for it before sending anything
    assert_eq!(boss.add_key("kie", "Kie no rate", STANDIN_KEY, None).unwrap_err(), "Enter the dollars per credit, for example 0.005.");
    assert_eq!(number(&t.w, "SELECT count(*) FROM provider_accounts", None), 3, "no account was made by a refusal");

    // listed: the default first, then by label; and the providers a key can be added for
    let keys = boss.keys().expect("the keys");
    let labels: Vec<&str> = keys.keys.iter().map(|k| k.label.as_str()).collect();
    assert_eq!(labels, ["Revana main", "Kie spare", "Revana old"]);
    assert_eq!(keys.providers, ["revana", "kie"]);
    assert_eq!(key(&keys, &main.id), &main, "the list says what the add said");

    // the key's text never comes back: not in an answer or its Debug, not in an error, not in the app's files, not in
    // the server's audit
    let said = [
        format!("{keys:?}"),
        serde_json::to_string(&keys).expect("JSON"),
        format!("{main:?}{spare:?}{old:?}"),
        format!("{refused:?}"),
        refused.sentence(),
        format!("{no_rate:?}"),
    ];
    let audit: Vec<String> = t
        .w
        .rt
        .block_on(sqlx::query_scalar("SELECT action || ' ' || subject || ' ' || detail::text FROM audit_log").fetch_all(&t.w.app().db))
        .expect("the audit");
    assert!(audit.iter().any(|a| a.starts_with("provider_added")), "the audit is read: {audit:?}");
    let files = takes_server::testutil::files_under(t.boss_dir.path());
    assert!(!files.is_empty(), "the app's files are read");
    for secret in [STANDIN_KEY, WRONG_KEY] {
        for text in said.iter().chain(&audit) {
            assert!(!text.contains(secret), "a key in: {}", text.replace(secret, "<the key>"));
        }
        for f in &files {
            assert!(!holds(&std::fs::read(f).unwrap_or_default(), secret.as_bytes()), "{} holds a key", f.display());
        }
    }
}

#[test]
fn a_person_put_on_a_key_spends_on_that_key() {
    let t = team();
    let boss = &t.boss.host;
    let main = boss.add_key("revana", "Revana main", STANDIN_KEY, None).expect("the Revana key");
    let spare = boss.add_key("kie", "Kie spare", STANDIN_KEY, Some(KIE_RATE)).expect("the Kie key");
    let sara = t.join("Sara Khan", "sara@test.local");

    // the admin puts her on the Kie key (the team default is the Revana one)
    let on_spare = PersonPatch { key_id: Some(Some(spare.id.clone())), ..Default::default() };
    let p = boss.patch_person(&sara.id, &on_spare).expect("put on the key");
    assert_eq!((p.key_id.as_deref(), p.key_label.as_deref()), (Some(spare.id.as_str()), Some("Kie spare")));
    assert_eq!(text(&t.w, "SELECT provider_account_id::text FROM users WHERE id = $1::uuid", &sara.id), Some(spare.id.clone()));
    let keys = boss.keys().expect("the keys");
    assert_eq!((key(&keys, &spare.id).people, key(&keys, &main.id).people), (1, 0));

    // her video is made on that key's account, and the ledger settles the provider's charge there, in her name
    let core = sara.laptop.core();
    let project = core.project_create("Kites", now()).expect("a project").id;
    let first = sara.laptop.generate_short(project, "a red kite over a field");
    sara.laptop.sync_until(|c| finished(c, first), DONE_WITHIN);
    let first_sid = server_id(&core, first).expect("sent");
    assert_eq!((t.w.account_of(&first_sid), t.w.provider_of(&first_sid)), (spare.id.clone(), "kie".to_string()));
    let on_kie = charge(&t.w, &first_sid);
    assert!(on_kie.usd > 0.0, "a charge");
    let settled_to: (String, String) = t
        .w
        .rt
        .block_on(
            sqlx::query_as("SELECT user_id::text, provider_account_id::text FROM usage_ledger WHERE generation_id = $1::uuid AND kind = 'settle'")
                .bind(&first_sid)
                .fetch_one(&t.w.app().db),
        )
        .expect("the settle row");
    assert_eq!(settled_to, (sara.id.clone(), spare.id.clone()));

    // the admin's People and Keys answers show it: hers, the key's and the team's
    let people = boss.people().expect("the people");
    let her = person(&people, &sara.id);
    assert_eq!(of_person(her), figures(&[&on_kie]));
    assert_eq!((her.videos_today, her.videos_total), (i64::from(on_kie.day), 1));
    assert_eq!(her.last_active_at, Some(t.w.created_ms(&first_sid)));
    assert_eq!(of_team(&people.team), figures(&[&on_kie]));
    assert_eq!(of_person(person(&people, &t.boss_id)), [0; 4]);
    let keys = boss.keys().expect("the keys");
    assert_eq!((of_key(key(&keys, &spare.id)), of_key(key(&keys, &main.id))), (figures(&[&on_kie]), [0; 4]));
    assert_eq!(key(&keys, &spare.id).in_flight, 0);

    // back on the team default: her next video is made on the default key, and each key shows what it spent
    let p = boss.patch_person(&sara.id, &PersonPatch { key_id: Some(None), ..Default::default() }).expect("back on the default");
    assert_eq!((p.key_id, p.key_label), (None, None));
    assert_eq!(text(&t.w, "SELECT provider_account_id::text FROM users WHERE id = $1::uuid", &sara.id), None);
    let second = sara.laptop.generate_short(project, "a blue kite over a field");
    sara.laptop.sync_until(|c| finished(c, second), DONE_WITHIN);
    let second_sid = server_id(&core, second).expect("sent");
    assert_eq!((t.w.account_of(&second_sid), t.w.provider_of(&second_sid)), (main.id.clone(), "revana".to_string()));
    let on_revana = charge(&t.w, &second_sid);
    let people = boss.people().expect("the people");
    let her = person(&people, &sara.id);
    assert_eq!(of_person(her), figures(&[&on_kie, &on_revana]));
    assert_eq!((her.videos_today, her.videos_total), (i64::from(on_kie.day) + i64::from(on_revana.day), 2));
    assert_eq!(her.last_active_at, Some(t.w.created_ms(&second_sid)));
    assert_eq!(of_team(&people.team), figures(&[&on_kie, &on_revana]));
    let keys = boss.keys().expect("the keys");
    assert_eq!((of_key(key(&keys, &spare.id)), of_key(key(&keys, &main.id))), (figures(&[&on_kie]), figures(&[&on_revana])));
    assert_eq!((key(&keys, &spare.id).people, key(&keys, &main.id).people), (0, 0));

    // on her key again, a busy key hands her video on to the team default (`#busy`: the stand-in answers the first two
    // creates busy), and it is charged there
    boss.patch_person(&sara.id, &on_spare).expect("put on the key again");
    let third = sara.laptop.generate_short(project, "a green kite over a field #busy");
    sara.laptop.sync_until(|c| finished(c, third), DONE_WITHIN);
    let third_sid = server_id(&core, third).expect("sent");
    assert_eq!(t.w.account_of(&third_sid), main.id);
    let kinds: Vec<String> = t.w.ledger_of(&third_sid).into_iter().map(|(kind, _, _)| kind).collect();
    assert_eq!(kinds, ["hold", "release", "hold", "release", "settle"], "held on her key, moved, settled on the default");
    let moved = charge(&t.w, &third_sid);
    let keys = boss.keys().expect("the keys");
    assert_eq!((of_key(key(&keys, &spare.id)), of_key(key(&keys, &main.id))), (figures(&[&on_kie]), figures(&[&on_revana, &moved])));
    assert_eq!(of_person(person(&boss.people().expect("the people"), &sara.id)), figures(&[&on_kie, &on_revana, &moved]));
}

#[test]
fn a_manager_changes_keys_invites_and_names_through_the_app() {
    let t = team();
    let base = t.w.base();
    // a manager, not an admin, does all of this from their own app
    let (mona, _mona_dir) = t.manager("mona@test.local", "Mona");
    let m = &mona.host;
    let main = m.add_key("revana", "Revana main", STANDIN_KEY, None).expect("the Revana key");
    let spare = m.add_key("kie", "Kie spare", STANDIN_KEY, Some(KIE_RATE)).expect("the Kie key");
    let sara = t.join("Sara Khan", "sara@test.local");

    // the Kie key made the team default: first in the model's list, and a video of someone on the default goes there
    let made_default = m.patch_key(&spare.id, &KeyPatch { make_default: Some(true), ..Default::default() }).expect("made the default");
    assert!(made_default.is_default);
    assert_eq!(t.w.routes(), ["1 Kie spare kie on", "2 Revana main revana on"]);
    let keys = m.keys().expect("the keys");
    let order: Vec<(&str, bool)> = keys.keys.iter().map(|k| (k.label.as_str(), k.is_default)).collect();
    assert_eq!(order, [("Kie spare", true), ("Revana main", false)]);
    let core = sara.laptop.core();
    let project = core.project_create("Harbour", now()).expect("a project").id;
    let id = sara.laptop.generate_short(project, "boats rocking in a harbour");
    sara.laptop.sync_until(|c| finished(c, id), DONE_WITHIN);
    assert_eq!(t.w.account_of(&server_id(&core, id).expect("sent")), spare.id);

    // the Revana key switched off, then on again
    let off = m.patch_key(&main.id, &KeyPatch { enabled: Some(false), ..Default::default() }).expect("switched off");
    assert!(!off.enabled);
    assert_eq!(text(&t.w, "SELECT enabled::text FROM provider_accounts WHERE id = $1::uuid", &main.id).as_deref(), Some("false"));
    assert_eq!(t.w.routes(), ["1 Kie spare kie on", "2 Revana main revana off"]);
    let on = m.patch_key(&main.id, &KeyPatch { enabled: Some(true), ..Default::default() }).expect("switched on");
    assert!(on.enabled);
    assert_eq!(text(&t.w, "SELECT enabled::text FROM provider_accounts WHERE id = $1::uuid", &main.id).as_deref(), Some("true"));

    // renamed
    let renamed = m.patch_key(&main.id, &KeyPatch { label: Some("Revana first".to_string()), ..Default::default() }).expect("renamed");
    assert_eq!(renamed.label, "Revana first");
    assert_eq!(text(&t.w, "SELECT label FROM provider_accounts WHERE id = $1::uuid", &main.id).as_deref(), Some("Revana first"));

    // its key replaced: used at once (the account's revision goes up, so every worker builds it again); a key the
    // provider refuses shows at once
    let rev = number(&t.w, "SELECT rev::int8 FROM provider_accounts WHERE id = $1::uuid", Some(&main.id));
    let replaced = m.replace_key(&main.id, WRONG_KEY).expect("replaced");
    assert_eq!((replaced.key_last4.as_str(), replaced.last_fault.as_deref()), ("8N2V", Some("key refused")));
    assert_eq!(number(&t.w, "SELECT rev::int8 FROM provider_accounts WHERE id = $1::uuid", Some(&main.id)), rev + 1);
    assert_eq!(text(&t.w, "SELECT key_last4 FROM provider_accounts WHERE id = $1::uuid", &main.id).as_deref(), Some("8N2V"));
    // its balance cannot be read now: the server's sentence, and nothing is written
    let snapshots = "SELECT count(*) FROM provider_balance_snapshots WHERE provider_account_id = $1::uuid";
    let before = number(&t.w, snapshots, Some(&main.id));
    assert_eq!(m.refresh_balance(&main.id).unwrap_err(), "The provider did not give a balance: the provider did not accept the key.");
    assert_eq!(number(&t.w, snapshots, Some(&main.id)), before);
    // the right key again: the fault clears at once
    let fixed = m.replace_key(&main.id, STANDIN_KEY).expect("replaced again");
    assert_eq!((fixed.key_last4.as_str(), fixed.last_fault.as_deref(), fixed.balance_usd), ("5R7T", None, Some(100.0)));
    // a balance read on request: one more snapshot, read now
    let before = (number(&t.w, snapshots, Some(&main.id)), fixed.balance_at.expect("a balance time"));
    let read = m.refresh_balance(&main.id).expect("the balance");
    assert_eq!(read.balance_usd, Some(100.0));
    assert!(read.balance_at.expect("a balance time") >= before.1);
    assert_eq!(number(&t.w, snapshots, Some(&main.id)), before.0 + 1);

    // an invite taken back: it leaves the list and its link stops working
    let made = m.invite_person("Noor Ali", "noor@test.local", "editor").expect("the invite");
    assert!(m.people().expect("the people").invites.iter().any(|i| i.id == made.id));
    m.cancel_invite(&made.id).expect("taken back");
    assert!(!m.people().expect("the people").invites.iter().any(|i| i.id == made.id));
    assert!(text(&t.w, "SELECT revoked_at::text FROM invites WHERE id = $1::uuid", &made.id).is_some(), "marked taken back, not deleted");
    let noor_dir = folder();
    let noor = laptop(&base, noor_dir.path());
    assert_eq!(noor.host.invite_info(&made.invite_url), InviteLookup::Refused { message: INVITE_GONE.to_string() });
    assert_eq!(noor.host.accept_invite(&made.invite_url, "Noor Ali", &random_text()).unwrap_err(), "This invite link is not valid any more. Ask for a new one.");
    // a link nobody made, and one that ran out, get the same sentence; one that ran out leaves the list
    let made_up = format!("{base}/invite/{}", "a".repeat(43));
    assert_eq!(noor.host.invite_info(&made_up), InviteLookup::Refused { message: INVITE_GONE.to_string() });
    let late = m.invite_person("Late Comer", "late@test.local", "editor").expect("the invite");
    t.w.rt
        .block_on(sqlx::query("UPDATE invites SET expires_at = now() - interval '1 minute' WHERE id = $1::uuid").bind(&late.id).execute(&t.w.app().db))
        .expect("the invite runs out");
    assert_eq!(noor.host.invite_info(&late.invite_url), InviteLookup::Refused { message: INVITE_GONE.to_string() });
    assert!(!m.people().expect("the people").invites.iter().any(|i| i.id == late.id));

    // a person renamed
    let p = m.patch_person(&sara.id, &PersonPatch { name: Some("Sara K. Khan".to_string()), ..Default::default() }).expect("renamed");
    assert_eq!(p.name, "Sara K. Khan");
    assert_eq!(text(&t.w, "SELECT name FROM users WHERE id = $1::uuid", &sara.id).as_deref(), Some("Sara K. Khan"));
    assert_eq!(person(&m.people().expect("the people"), &sara.id).name, "Sara K. Khan");

    // a role is an admin's to change: the manager gets the server's sentence, the admin changes it
    let to_manager = PersonPatch { role: Some("manager".to_string()), ..Default::default() };
    assert_eq!(m.patch_person(&sara.id, &to_manager).unwrap_err(), "You are not allowed to do that.");
    assert_eq!(t.boss.host.patch_person(&sara.id, &to_manager).expect("the admin changes it").role, "manager");
    assert_eq!(text(&t.w, "SELECT role FROM users WHERE id = $1::uuid", &sara.id).as_deref(), Some("manager"));

    // someone invited as a manager through the app manages from their first sign-in; an admin invite is an admin's
    let made = m.invite_person("Lina Shah", "lina@test.local", "manager").expect("the invite");
    let lina_dir = folder();
    let lina = laptop(&base, lina_dir.path());
    let state = lina.host.accept_invite(&made.invite_url, "Lina Shah", &random_text()).expect("joined");
    assert_eq!(state.user.expect("signed in").role, "manager");
    assert!(lina.host.people().expect("a manager reads the people").people.iter().any(|p| p.email == "lina@test.local"));
    assert_eq!(m.invite_person("Root Two", "root2@test.local", "admin").unwrap_err(), "You are not allowed to do that.");
}

#[test]
fn a_provider_that_does_not_answer_still_leaves_the_manager_an_answer() {
    // Revana's address takes the connection and never answers: a listener nobody reads. The server waits 2 s for a
    // balance here (10 s in use); the app waits 30 s for any answer.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
    let address = format!("http://{}", silent.local_addr().expect("its address"));
    let w = keys_world_with(JOB_MS, |c| {
        c.revana_url = address.clone();
        c.balance_wait = Duration::from_secs(2);
    });
    let dir = folder();
    let boss = laptop(&w.base(), dir.path());
    let password = w.person("boss@test.local", "Boss", Role::Admin);
    boss.sign_in("boss@test.local", &password);

    // the key is saved and the manager is told so, without a balance yet, well before the app stops waiting
    let started = Instant::now();
    let slow = boss.host.add_key("revana", "Revana slow", STANDIN_KEY, None).expect("the key is saved and answered");
    assert!(started.elapsed() < Duration::from_secs(15), "answered after {:?}", started.elapsed());
    assert_eq!((slow.label.as_str(), slow.balance_usd, slow.last_fault.as_deref()), ("Revana slow", None, None));
    // a balance read on request: the server's sentence, not "Could not reach the server"
    let started = Instant::now();
    assert_eq!(boss.host.refresh_balance(&slow.id).unwrap_err(), "The provider did not give a balance: the provider did not answer in time.");
    assert!(started.elapsed() < Duration::from_secs(15), "answered after {:?}", started.elapsed());
    // a key replaced meanwhile is used and answered too
    let started = Instant::now();
    let replaced = boss.host.replace_key(&slow.id, WRONG_KEY).expect("the key is replaced and answered");
    assert!(started.elapsed() < Duration::from_secs(15), "answered after {:?}", started.elapsed());
    assert_eq!((replaced.key_last4.as_str(), replaced.balance_usd, replaced.last_fault.as_deref()), ("8N2V", None, None));
    assert_eq!(number(&w, "SELECT count(*) FROM provider_balance_snapshots", None), 0, "no balance was made up");
    drop(silent);
}

#[test]
fn an_editor_never_reaches_a_manager_answer() {
    let t = team();
    let main = t.boss.host.add_key("revana", "Revana main", STANDIN_KEY, None).expect("the Revana key");
    let open = t.boss.host.invite_person("Noor Ali", "noor@test.local", "editor").expect("an open invite");
    let sara = t.join("Sara Khan", "sara@test.local");
    let h = &sara.laptop.host;

    // her app sends none of the manager's calls: each is refused on the laptop with the app's own sentence
    let answers: Vec<(&str, Result<(), String>)> = vec![
        ("people", h.people().map(drop)),
        ("patch_person", h.patch_person(&t.boss_id, &PersonPatch { name: Some("Not Boss".to_string()), ..Default::default() }).map(drop)),
        ("invite_person", h.invite_person("Eve", "eve@test.local", "manager").map(drop)),
        ("cancel_invite", h.cancel_invite(&open.id)),
        ("keys", h.keys().map(drop)),
        ("add_key", h.add_key("revana", "Eve's key", STANDIN_KEY, None).map(drop)),
        ("replace_key", h.replace_key(&main.id, WRONG_KEY).map(drop)),
        ("patch_key", h.patch_key(&main.id, &KeyPatch { enabled: Some(false), ..Default::default() }).map(drop)),
        ("refresh_balance", h.refresh_balance(&main.id).map(drop)),
    ];
    for (call, answer) in answers {
        assert_eq!(answer, Err(MANAGERS_ONLY.to_string()), "{call}");
    }

    // the server refuses the same routes to her session by plain HTTP, with its own sentence
    let token = sara.laptop.token();
    let routes: Vec<(&str, String, Option<Value>)> = vec![
        ("GET", "/v1/admin/people".to_string(), None),
        ("PATCH", format!("/v1/admin/people/{}", t.boss_id), Some(json!({"name": "Not Boss"}))),
        ("POST", "/v1/admin/invites".to_string(), Some(json!({"name": "Eve", "email": "eve@test.local", "role": "manager"}))),
        ("DELETE", format!("/v1/admin/invites/{}", open.id), None),
        ("GET", "/v1/admin/keys".to_string(), None),
        ("POST", "/v1/admin/keys".to_string(), Some(json!({"provider": "revana", "label": "Eve's key", "key": WRONG_KEY}))),
        ("POST", format!("/v1/admin/keys/{}/key", main.id), Some(json!({"key": WRONG_KEY}))),
        ("PATCH", format!("/v1/admin/keys/{}", main.id), Some(json!({"enabled": false}))),
        ("POST", format!("/v1/admin/keys/{}/balance", main.id), Some(json!({}))),
        ("GET", "/v1/admin/overview".to_string(), None),
        ("GET", "/v1/admin/cost".to_string(), None),
    ];
    for (method, path, body) in routes {
        let (status, answer) = t.w.http(method, &path, Some(&token), body);
        assert_eq!((status, answer["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")), "{method} {path}: {answer}");
        assert_ne!(answer["error"]["message"].as_str(), Some(MANAGERS_ONLY), "the laptop's refusal above was its own");
    }
    // and nothing changed: the admin's name, the key, the invites
    let people = t.boss.host.people().expect("the people");
    assert_eq!(person(&people, &t.boss_id).name, "Boss");
    let open_emails: Vec<&str> = people.invites.iter().map(|i| i.email.as_str()).collect();
    assert_eq!(open_emails, ["noor@test.local"]);
    let keys = t.boss.host.keys().expect("the keys");
    let left: Vec<(&str, bool, &str)> = keys.keys.iter().map(|k| (k.label.as_str(), k.enabled, k.key_last4.as_str())).collect();
    assert_eq!(left, [("Revana main", true, "5R7T")]);

    // her own answers carry no cost, price, key or provider, also once a video was made on the key
    let core = sara.laptop.core();
    let project = core.project_create("Meadow", now()).expect("a project").id;
    let id = sara.laptop.generate_short(project, "a horse runs through a meadow");
    sara.laptop.sync_until(|c| finished(c, id), DONE_WITHIN);
    let sid = server_id(&core, id).expect("sent");
    let mut words: Vec<String> =
        ["revana", "kie", "standin", "stand-in", "provider", "usd", "cost", "price", "credit", "balance", "spent", "key_id", "key_label", "last4", "last_fault", "5r7t"]
            .iter()
            .map(|w| w.to_string())
            .collect();
    words.extend(t.w.standin.iter().cloned());
    let own = ["/v1/me".to_string(), "/v1/changes?after=0&limit=500".to_string(), "/v1/models".to_string(), format!("/v1/generations/{sid}"), "/v1/generations".to_string(), "/v1/status".to_string(), "/v1/projects".to_string()];
    for path in &own {
        let (status, answer) = t.w.http("GET", path, Some(&token), None);
        assert_eq!(status, StatusCode::OK, "{path}: {answer}");
        let said = answer.to_string().to_lowercase();
        for word in &words {
            assert!(!said.contains(word.as_str()), "{path} holds {word:?}: {said}");
        }
    }
    // the check sees what it looks for
    assert!(t.w.http("GET", &format!("/v1/generations/{sid}"), Some(&token), None).1.to_string().contains("meadow"));
    // nor does her laptop keep any of it
    let hits = provider_words(&core, &words);
    assert!(hits.is_empty(), "provider words in the local database: {hits:?}");
}

#[test]
fn switching_a_person_off_signs_them_out_and_cancels_what_was_not_sent() {
    let t = team();
    let boss = &t.boss.host;
    boss.add_key("revana", "Revana main", STANDIN_KEY, None).expect("the Revana key");
    let old = boss.add_key("revana", "Revana old", WRONG_KEY, None).expect("the refused key is kept");
    let sara = t.join("Sara Khan", "sara@test.local");

    // put on a key the provider refuses, her request waits on the server and is never sent to a provider
    boss.patch_person(&sara.id, &PersonPatch { key_id: Some(Some(old.id.clone())), ..Default::default() }).expect("put on the key");
    let id;
    let sid;
    let session;
    {
        let core = sara.laptop.core();
        let project = core.project_create("Lights out", now()).expect("a project").id;
        id = sara.laptop.generate_short(project, "a lantern goes out");
        assert_eq!(sara.laptop.drain().expect("sent to the server").sent, 1);
        sid = server_id(&core, id).expect("the server's id");
        assert_eq!(t.w.account_of(&sid), old.id);
        let state = "SELECT state::int8 FROM generations WHERE id = $1::uuid";
        let touched = "SELECT (extract(epoch FROM updated_at) * 1000000)::int8 FROM generations WHERE id = $1::uuid";
        let first = number(&t.w, touched, Some(&sid));
        wait_until(Duration::from_secs(20), "a worker to try it on the refused key and put it back", || {
            number(&t.w, touched, Some(&sid)) > first && number(&t.w, state, Some(&sid)) == 0
        });
        assert_eq!(text(&t.w, "SELECT provider_task_id FROM generations WHERE id = $1::uuid", &sid), None, "no provider has it");

        // her app runs its sync loop as the app does: rounds, and the live stream that wakes them
        let timing = SyncTiming { idle: Duration::from_millis(200), retry_first: Duration::from_millis(50), retry_max: Duration::from_millis(200), models_every: Duration::from_secs(600) };
        let engine = Arc::new(sara.laptop.engine().with_timing(timing));
        let (stop, expired) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (_wake, wake_rx) = mpsc::channel::<()>();
        let runner = {
            let (engine, stop, expired) = (engine.clone(), stop.clone(), expired.clone());
            std::thread::spawn(move || {
                engine.run(
                    stop,
                    wake_rx,
                    Box::new(move || {
                        expired.fetch_add(1, Ordering::SeqCst);
                    }),
                )
            })
        };
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(expired.load(Ordering::SeqCst), 0, "signed in while she is on");
        session = sara.laptop.token();

        // the admin switches her off through the app core
        let p = boss.patch_person(&sara.id, &PersonPatch { disabled: Some(true), ..Default::default() }).expect("switched off");
        assert!(p.disabled);
        // her app's loop learns that the session ended, once, and stops
        wait_until(Duration::from_secs(20), "her sync loop to end", || runner.is_finished());
        runner.join().expect("the loop thread");
        assert_eq!(expired.load(Ordering::SeqCst), 1);
        assert!(stop.load(Ordering::SeqCst), "the loop stopped itself");
        // her next call is refused as signed out
        let remote = core.remote.clone().expect("her server");
        assert!(matches!(remote.models(), Err(RemoteError::Unauthorized)), "signed out");
        assert!(matches!(sara.laptop.pull(), Err(RemoteError::Unauthorized)), "signed out");
    }
    sara.laptop.host.expire();
    assert!(!sara.laptop.host.auth_state().signed_in);

    // on the server the request she had not sent is cancelled and its hold released
    let cancelled = t.w.wait_state(&sid, 4, Duration::from_secs(20));
    assert_eq!(cancelled["error_code"].as_str(), Some("cancelled"), "{cancelled}");
    let ledger: Vec<(String, Value)> = t.w.ledger_of(&sid).into_iter().map(|(kind, _, detail)| (kind, detail)).collect();
    assert_eq!(ledger, [("hold".to_string(), json!({})), ("release".to_string(), json!({"why": "cancelled"}))]);
    assert_eq!(text(&t.w, "SELECT provider_task_id FROM generations WHERE id = $1::uuid", &sid), None, "it never reached a provider");
    // People shows her switched off
    assert!(person(&boss.people().expect("the people"), &sara.id).disabled);
    // nobody switches themselves off: a manager gets the server's sentence, and an admin is not changed here at all
    let (mona, _mona_dir) = t.manager("mona@test.local", "Mona");
    let mona_id = mona.host.auth_state().user.expect("signed in").id;
    let off = PersonPatch { disabled: Some(true), ..Default::default() };
    assert_eq!(mona.host.patch_person(&mona_id, &off).unwrap_err(), "You cannot switch yourself off.");
    assert_eq!(boss.patch_person(&t.boss_id, &off).unwrap_err(), "An admin is changed on the server, not here.");
    let people = boss.people().expect("the people");
    assert_eq!((person(&people, &mona_id).disabled, person(&people, &t.boss_id).disabled), (false, false));

    // switched on again: the ended session stays ended (she has no live one), she signs in again, and her laptop learns
    // the request was cancelled
    let p = boss.patch_person(&sara.id, &PersonPatch { disabled: Some(false), ..Default::default() }).expect("switched on");
    assert!(!p.disabled);
    assert_eq!(number(&t.w, "SELECT count(*) FROM sessions WHERE user_id = $1::uuid AND revoked_at IS NULL", Some(&sara.id)), 0);
    assert_eq!(t.w.http("GET", "/v1/me", Some(&session), None).0, StatusCode::UNAUTHORIZED, "the old session stays ended");
    sara.laptop.sign_in(&sara.email, &sara.password);
    sara.laptop.sync_until(|c| row(c, id).status == 4, DONE_WITHIN);
    assert_eq!(t.w.rt.block_on(t.w.app().row(&sid))["state"].as_i64(), Some(4), "it stays cancelled");
}
