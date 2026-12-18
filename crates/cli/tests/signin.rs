//! The command line's own sign-in: `takes login`, `takes agent-token new | ls | revoke` and `takes logout`. These keep
//! tokens in the OS keychain, so this test runs `takes` with a keychain service name of its own
//! (`TAKES_KEYCHAIN_SERVICE=takes-cli-test-<32 hex>`), never the real `takes-cli`, and removes every entry it made, even
//! when it fails (and asserts that they are gone).

mod common;

use common::*;
use takes_app_core::{Keychain, OsKeychain};
use takes_server::admin;
use takes_server::auth::Role;

/// The keychain entries the test can make under its own service name; removed when it is dropped, even after a panic.
struct Entries {
    service: String,
    accounts: Vec<String>,
}

impl Entries {
    fn get(&self, account: usize) -> Option<String> {
        OsKeychain::new(&self.service).get(&self.accounts[account]).expect("read the keychain")
    }

    /// The accounts that still have an entry.
    fn left(&self) -> Vec<String> {
        (0..self.accounts.len()).filter(|i| self.get(*i).is_some()).map(|i| self.accounts[i].clone()).collect()
    }
}

impl Drop for Entries {
    fn drop(&mut self) {
        let kc = OsKeychain::new(&self.service);
        for a in &self.accounts {
            let _ = kc.delete(a);
        }
    }
}

const SESSION: usize = 0;
const AGENT: usize = 1;

async fn token_revoked(t: &TestApp, short: &str) -> bool {
    let at: Option<i64> = sqlx::query_scalar("SELECT (extract(epoch FROM revoked_at) * 1000)::bigint FROM agent_tokens WHERE short_id = $1")
        .bind(short)
        .fetch_one(&t.db)
        .await
        .expect("the token's row");
    at.is_some()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn login_agent_token_and_logout_with_a_keychain_of_its_own() {
    let k = Takes::new().await;
    assert!(k.keychain_service.starts_with("takes-cli-test-") && k.keychain_service.len() == "takes-cli-test-".len() + 32);
    let password = "a-test-password-1234";
    let id = admin::create_user(&k.t.db, "kim@test.local", "kim", Role::Editor, password).await.expect("the person");
    let base = k.t.base.clone();
    let entries = Entries { service: k.keychain_service.clone(), accounts: ["session", "agent"].iter().map(|kind| format!("{base}|{id}|{kind}")).collect() };
    let settings = k.config.path().join("config.json");
    let real = OsKeychain::new("takes-cli");

    // login: the password from TAKES_PASSWORD; the sign-in goes to the keychain, the settings file holds no secret
    let out = k.run_with(None, None, &["login", &base, "kim@test.local"], &[("TAKES_PASSWORD", password)]).await;
    assert_eq!(
        out.ok(),
        format!("signed in user=kim@test.local role=editor server={base} actor=human\n  for Claude Code, make an agent token so its work is marked actor=agent: takes agent-token new\n")
    );
    let session = entries.get(SESSION).expect("the sign-in is in the test's keychain");
    assert!(!out.out.contains(password) && !out.out.contains(&session));
    let text = std::fs::read_to_string(&settings).expect("the settings file");
    assert!(text.contains("kim@test.local") && !text.contains(&session) && !text.contains(password), "no secret in the settings file");
    assert_eq!(real.get(&entries.accounts[SESSION]).expect("read the keychain"), None, "nothing under the real service");
    let me = |args: &'static [&'static str]| {
        let k = &k;
        async move { k.run_with(None, None, args, &[]).await }
    };
    assert_eq!(me(&["status"]).await.ok(), "user=kim@test.local role=editor actor=human running=0 queued=0\n");

    // agent-token new: made with the person's sign-in, kept in the keychain, never printed; from now on actor=agent
    let out = me(&["agent-token", "new", "--name", "claude here"]).await;
    assert_eq!(out.ok(), "t10 claude here stored in the keychain; takes now acts as an agent (actor=agent)\n");
    let agent = entries.get(AGENT).expect("the agent token is in the test's keychain");
    assert_ne!(agent, session);
    assert!(!out.out.contains(&agent));
    let text = std::fs::read_to_string(&settings).unwrap();
    assert!(text.contains("t10") && !text.contains(&agent) && !text.contains(&session), "the settings name the token, never hold it");
    assert_eq!(me(&["status"]).await.ok(), "user=kim@test.local role=editor actor=agent running=0 queued=0\n");
    // its work is the agent's, end to end
    assert_eq!(me(&["project", "new", "Kim's work"]).await.ok(), "p10  Kim's work\n");
    k.write("shots.jsonl", text_manifest("by claude", "k", 2));
    assert_eq!(me(&["submit", "-p", "p10", "-f", "shots.jsonl"]).await.ok(), "b10 n=2 ok=2 rejected=0\n");
    let actors: Vec<String> = sqlx::query_scalar("SELECT actor FROM generations UNION ALL SELECT actor FROM batches").fetch_all(&k.t.db).await.unwrap();
    assert_eq!(actors, ["agent", "agent", "agent"]);
    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE actor = 'agent' AND detail->>'agent_token' = 't10'").fetch_one(&k.t.db).await.unwrap();
    assert!(audit >= 4, "project, batch and two submits are the agent's: {audit}");

    // a second token replaces the first: one per computer, the old one revoked on the server
    let out = me(&["agent-token", "new"]).await;
    let line = out.ok();
    assert!(line.starts_with("t11 claude-code") && line.ends_with(" stored in the keychain; takes now acts as an agent (actor=agent)\n"), "{line}");
    assert!(token_revoked(&k.t, "t10").await);
    let (s, _) = k.t.get(Some(&agent), "/v1/status").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let out = me(&["agent-token", "ls"]).await;
    let lines = out.lines();
    assert_eq!(lines.len(), 3, "{out:#?}");
    assert!(lines[0].starts_with("t11  claude-code") && lines[0].ends_with("  (this computer)"), "{}", lines[0]);
    assert!(lines[1].starts_with("t10  claude here  made=") && lines[1].contains(" revoked="), "{}", lines[1]);
    assert_eq!(lines[2], "total=2");

    // revoking this computer's own token forgets it here: back to the person's own sign-in
    assert_eq!(me(&["agent-token", "revoke", "T11"]).await.ok(), "t11 revoked\n");
    assert!(token_revoked(&k.t, "t11").await);
    assert_eq!(entries.get(AGENT), None);
    assert_eq!(me(&["status"]).await.ok(), "user=kim@test.local role=editor actor=human running=0 queued=2\n");

    // logout: the agent token is revoked and the sign-in ended on the server, and both are forgotten here
    let out = me(&["agent-token", "new"]).await;
    assert!(out.ok().starts_with("t12 "), "{out:#?}");
    let agent = entries.get(AGENT).expect("the third token");
    assert_eq!(me(&["logout"]).await.ok(), "signed out\n");
    assert!(token_revoked(&k.t, "t12").await);
    for token in [&session, &agent] {
        let (s, _) = k.t.get(Some(token), "/v1/status").await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    assert!(entries.left().is_empty(), "every entry this test made is gone: {:?}", entries.left());
    assert!(!settings.exists());
    assert_eq!(me(&["status"]).await.error(), "Not signed in. Run: takes login <server> <email> (the password from TAKES_PASSWORD or one line on stdin)");
    assert_eq!(me(&["logout"]).await.ok(), "signed out (nothing was signed in)\n");
    for account in &entries.accounts {
        assert_eq!(real.get(account).expect("read the keychain"), None, "nothing under the real service");
    }
}
