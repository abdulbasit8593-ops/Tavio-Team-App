mod common;

use common::{files_containing, local_project, open_host, FakeGate};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use takes_app_core::{Event, Keychain, MemoryKeychain};
use takes_client_db::NewProject;

const SERVER: &str = "http://127.0.0.1:8787";
const PW: &str = "long enough pw";

/// The keychain account of `email` on SERVER.
fn account(gate: &FakeGate, email: &str) -> String {
    format!("{SERVER}|{}", gate.user_of(email).id)
}

fn setup() -> (tempfile::TempDir, Arc<MemoryKeychain>, Arc<FakeGate>) {
    let gate = FakeGate::new();
    gate.add_user("a@x.co", PW);
    gate.add_user("b@x.co", "another long pw");
    (tempfile::tempdir().unwrap(), Arc::new(MemoryKeychain::default()), gate)
}

fn project_names(host: &takes_app_core::Host) -> Vec<String> {
    host.core().unwrap().list_projects(false).unwrap().into_iter().map(|p| p.name).collect()
}

fn settings(data: &std::path::Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(data.join("settings.json")).unwrap()).unwrap()
}

#[test]
fn local_mode_opens_at_once() {
    let (dir, keychain, gate) = setup();
    for flag in ["--simulate", "--local", "--bench"] {
        let data = dir.path().join(flag.trim_start_matches('-'));
        let (host, events) = open_host(&["app.exe", flag], &data, &keychain, &gate);
        let core = host.core().unwrap();
        assert!(core.remote.is_none());
        assert_eq!(core.config.db, data.join("takes.db"));
        let s = host.auth_state();
        assert_eq!((s.mode.as_str(), s.signed_in, s.server.is_none(), s.user.is_none()), ("local", true, true, true));
        // signing in means nothing here
        assert!(host.sign_in(SERVER, "a@x.co", PW).is_err());
        assert!(!data.join("settings.json").exists());
        assert!(events.lock().unwrap().is_empty());
    }
    assert!(keychain.accounts().is_empty());
}

#[test]
fn nothing_works_before_sign_in_and_the_token_goes_to_the_keychain_only() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    let (host, _events) = open_host(&["app.exe"], &data, &keychain, &gate);
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
    let s = host.auth_state();
    assert_eq!((s.mode.as_str(), s.signed_in), ("server", false));

    // a wrong password: the server's sentence, and still nothing works
    assert_eq!(host.sign_in(SERVER, "a@x.co", "not the password").unwrap_err(), "The email or the password is not right.");
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
    assert!(keychain.accounts().is_empty());
    // plain http to another computer never leaves the app
    assert_eq!(host.sign_in("http://takes.example.com", "a@x.co", PW).unwrap_err(), "The server address must start with https://");
    // the server is down
    gate.set_offline(true);
    assert_eq!(host.sign_in(SERVER, "a@x.co", PW).unwrap_err(), "Could not reach the server. Try again.");
    gate.set_offline(false);

    let s = host.sign_in(&format!(" {SERVER}/ "), "a@x.co", PW).unwrap();
    assert!(s.signed_in && s.user.as_ref().unwrap().email == "a@x.co");
    assert_eq!((s.mode.as_str(), s.server.as_deref()), ("server", Some(SERVER)));
    let token = gate.token_of("a@x.co");
    assert_eq!(keychain.get(&account(&gate, "a@x.co")).unwrap().as_deref(), Some(token.as_str()));
    assert_eq!(keychain.accounts(), vec![account(&gate, "a@x.co")]);
    // the origin alone is not an entry (C4)
    assert_eq!(keychain.get(SERVER).unwrap(), None);

    let core = host.core().unwrap();
    assert!(core.remote.is_some());
    local_project(&core, "Joint drops");
    let a = gate.user_of("a@x.co");
    assert_eq!(core.config.db, takes_app_core::account_dir(&data, SERVER, &a.id).join("takes.db"));
    assert_eq!(core.config.media, takes_app_core::account_dir(&data, SERVER, &a.id).join("media"));
    let bound = core.db.read(|db| db.state_get("account")).unwrap();
    assert_eq!(bound, Some(format!("{SERVER}|{}", a.id)));

    let st = settings(&data);
    assert_eq!(st["server"], SERVER);
    assert_eq!(st["user"]["email"], "a@x.co");
    assert_eq!(st["user"]["id"], a.id.as_str());
    assert!(st.get("token").is_none() && !st.to_string().contains("token"));
    assert!(files_containing(&data, &token).is_empty(), "the token is on disk: {:?}", files_containing(&data, &token));
    // nothing the app shows or logs carries it either
    let shown = serde_json::to_string(&s).unwrap() + &format!("{:?}", host.auth_state());
    assert!(!shown.contains(&token));
}

#[test]
fn a_restart_resumes_without_the_network() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    {
        let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
        host.sign_in(SERVER, "a@x.co", PW).unwrap();
        local_project(&host.core().unwrap(), "Joint drops");
    }
    gate.set_offline(true);
    let (host, events) = open_host(&["app.exe"], &data, &keychain, &gate);
    let s = host.auth_state();
    assert!(s.signed_in);
    assert_eq!((s.server.as_deref(), s.user.unwrap().email.as_str()), (Some(SERVER), "a@x.co"));
    assert!(host.core().unwrap().remote.is_some());
    assert_eq!(project_names(&host), ["Joint drops"]);
    assert!(events.lock().unwrap().is_empty());
    assert!(files_containing(&data, &gate.token_of("a@x.co")).is_empty());
}

#[test]
fn a_missing_keychain_entry_opens_signed_out_with_the_server_filled_in() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    {
        let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
        host.sign_in(SERVER, "a@x.co", PW).unwrap();
    }
    keychain.delete(&account(&gate, "a@x.co")).unwrap();
    let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
    let s = host.auth_state();
    assert!(!s.signed_in && s.user.is_none());
    assert_eq!(s.server.as_deref(), Some(SERVER));
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
}

#[test]
fn a_second_person_gets_their_own_files() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    let a_db = host.core().unwrap().config.db.clone();
    let p = NewProject { name: "A's project".into(), archived: false, created_at: 1, opened_at: 1 };
    host.core().unwrap().db.write(|db| db.insert_project(&p)).unwrap();

    let s = host.sign_out().unwrap();
    assert!(!s.signed_in && s.user.is_none());
    assert_eq!(s.server.as_deref(), Some(SERVER));
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
    assert!(keychain.accounts().is_empty(), "sign out removes the Credential Manager entry");
    assert_eq!(gate.sign_outs.load(Ordering::SeqCst), 1, "the server is told");
    assert!(settings(&data).get("user").is_none());
    assert_eq!(settings(&data)["server"], SERVER);
    assert!(a_db.exists(), "the files stay");

    host.sign_in(SERVER, "b@x.co", "another long pw").unwrap();
    assert!(host.core().unwrap().list_projects(false).unwrap().is_empty());
    let b_db = host.core().unwrap().config.db.clone();
    assert_ne!(a_db, b_db);
    host.sign_out().unwrap();

    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    assert_eq!(host.core().unwrap().config.db, a_db);
    assert_eq!(project_names(&host), ["A's project"]);
}

#[test]
fn two_accounts_in_two_data_folders_keep_their_own_tokens() {
    // one Windows user, one Credential Manager, two data folders: neither sign-in overwrites the other's token
    let (dir, keychain, gate) = setup();
    let (d1, d2) = (dir.path().join("one"), dir.path().join("two"));
    {
        let (h1, _) = open_host(&["app.exe"], &d1, &keychain, &gate);
        let (h2, _) = open_host(&["app.exe"], &d2, &keychain, &gate);
        h1.sign_in(SERVER, "a@x.co", PW).unwrap();
        h2.sign_in(SERVER, "b@x.co", "another long pw").unwrap();
        local_project(&h1.core().unwrap(), "Only A");
        local_project(&h2.core().unwrap(), "Only B");
    }
    let (ta, tb) = (gate.token_of("a@x.co"), gate.token_of("b@x.co"));
    assert_ne!(ta, tb);
    assert_eq!(keychain.get(&account(&gate, "a@x.co")).unwrap(), Some(ta));
    assert_eq!(keychain.get(&account(&gate, "b@x.co")).unwrap(), Some(tb));
    gate.set_offline(true);
    let (h1, _) = open_host(&["app.exe"], &d1, &keychain, &gate);
    let (h2, _) = open_host(&["app.exe"], &d2, &keychain, &gate);
    assert_eq!(h1.auth_state().user.unwrap().email, "a@x.co");
    assert_eq!(h2.auth_state().user.unwrap().email, "b@x.co");
    assert_eq!(project_names(&h1), ["Only A"]);
    assert_eq!(project_names(&h2), ["Only B"]);
    // one signing out leaves the other signed in
    h1.sign_out().unwrap();
    assert_eq!(keychain.accounts(), vec![account(&gate, "b@x.co")]);
    drop(h2);
    let (h2, _) = open_host(&["app.exe"], &d2, &keychain, &gate);
    assert!(h2.auth_state().signed_in);
}

#[test]
fn explicit_paths_bind_to_the_first_account() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    let db = dir.path().join("mine").join("takes.db");
    let media = dir.path().join("mine").join("media");
    let args = ["app.exe", "--db", db.to_str().unwrap(), "--media", media.to_str().unwrap()];
    let (host, _) = open_host(&args, &data, &keychain, &gate);
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    assert_eq!((host.core().unwrap().config.db.clone(), host.core().unwrap().config.media.clone()), (db.clone(), media));
    host.sign_out().unwrap();
    assert_eq!(host.sign_in(SERVER, "b@x.co", "another long pw").unwrap_err(), "This database belongs to another account.");
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
    assert!(keychain.accounts().is_empty(), "the refused account's token is not kept");
    assert!(settings(&data).get("user").is_none());
    assert_eq!(gate.sign_outs.load(Ordering::SeqCst), 2, "the refused session is closed on the server");
    assert!(!data.join("accounts").exists());
    // the first account still opens it
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    assert_eq!(host.core().unwrap().config.db, db);
}

#[test]
fn an_invite_link_joins_and_signs_in() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
    assert_eq!(host.accept_invite("https://x.co/abc", "Cee", PW).unwrap_err(), "That is not an invite link.");
    assert_eq!(
        host.accept_invite("http://takes.example.com/invite/abc", "Cee", PW).unwrap_err(),
        "The server address must start with https://"
    );
    let token = gate.add_invite("c@x.co");
    let s = host.accept_invite(&format!("{SERVER}/invite/{token}"), "Cee", PW).unwrap();
    assert!(s.signed_in);
    let user = s.user.unwrap();
    assert_eq!((user.email.as_str(), user.name.as_str()), ("c@x.co", "Cee"));
    assert_eq!(keychain.get(&account(&gate, "c@x.co")).unwrap(), Some(gate.token_of("c@x.co")));
    assert!(host.core().is_ok());
    // a used invite says the server's sentence
    host.sign_out().unwrap();
    assert_eq!(
        host.accept_invite(&format!("{SERVER}/invite/{token}"), "Cee", PW).unwrap_err(),
        "This invite link is not valid any more. Ask for a new one."
    );
}

#[test]
fn an_expired_session_signs_out_and_says_so() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    let (host, events) = open_host(&["app.exe"], &data, &keychain, &gate);
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    let db = host.core().unwrap().config.db.clone();
    host.expire();
    let got = events.lock().unwrap().clone();
    assert_eq!(got.len(), 1, "{got:?}");
    match &got[0] {
        Event::Session(s) => assert!(!s.signed_in && s.user.is_none() && s.server.as_deref() == Some(SERVER)),
        other => panic!("expected a session event, got {other:?}"),
    }
    assert_eq!(host.core().err().unwrap(), "Sign in first.");
    assert!(db.exists(), "the files stay");
    assert!(keychain.accounts().is_empty());
    assert_eq!(gate.sign_outs.load(Ordering::SeqCst), 0, "the server is not called");
    // a second expiry while signed out says nothing more
    host.expire();
    assert_eq!(events.lock().unwrap().len(), 1);
}

#[test]
fn signing_in_over_another_account_ends_the_first_one() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    let a_token = gate.token_of("a@x.co");
    // b signs in without a signing out first
    host.sign_in(SERVER, "b@x.co", "another long pw").unwrap();
    assert_eq!(keychain.accounts(), vec![account(&gate, "b@x.co")], "no entry is left behind for a");
    assert_eq!(*gate.ended.lock().unwrap(), vec![a_token], "a's server session is ended");
    assert_eq!(host.auth_state().user.unwrap().email, "b@x.co");
    host.sign_out().unwrap();
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    gate.ended.lock().unwrap().clear();
    // an invite over a signed-in account does the same
    let invite = gate.add_invite("c@x.co");
    let a_token = gate.token_of("a@x.co");
    host.accept_invite(&format!("{SERVER}/invite/{invite}"), "Cee", PW).unwrap();
    assert_eq!(keychain.accounts(), vec![account(&gate, "c@x.co")]);
    assert_eq!(*gate.ended.lock().unwrap(), vec![a_token]);
}

#[test]
fn signing_in_again_as_the_same_person_ends_the_old_session() {
    let (dir, keychain, gate) = setup();
    let data = dir.path().join("data");
    let (host, _) = open_host(&["app.exe"], &data, &keychain, &gate);
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    let old = gate.token_of("a@x.co");
    host.sign_in(SERVER, "a@x.co", PW).unwrap();
    let new = gate.token_of("a@x.co");
    assert_ne!(old, new);
    assert_eq!(keychain.get(&account(&gate, "a@x.co")).unwrap(), Some(new.clone()));
    assert_eq!(keychain.accounts().len(), 1);
    assert_eq!(*gate.ended.lock().unwrap(), vec![old], "only the old session is ended");
    assert!(host.core().is_ok());
}
