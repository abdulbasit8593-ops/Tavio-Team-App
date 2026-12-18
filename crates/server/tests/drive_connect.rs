//! The Drive archive's settings and `takes-server drive connect | status | disconnect`, against the fake Google.

mod common;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use common::drive::*;
use common::google::*;
use common::*;
use takes_server::auth::Role;
use takes_server::drive;
use takes_server::Config;

/// The settings `Config::from_env` sees: the required three plus `extra`.
fn env_with(extra: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let mut vars: HashMap<String, String> = HashMap::from([
        ("TAKES_DATABASE_URL".to_string(), "postgres://u:p@127.0.0.1:1/x".to_string()),
        ("TAKES_MEDIA_DIR".to_string(), "media".to_string()),
        // base64 of 32 zero bytes (made up)
        ("TAKES_MASTER_KEY".to_string(), "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string()),
    ]);
    for (k, v) in extra {
        vars.insert(k.to_string(), v.to_string());
    }
    move |name: &str| vars.get(name).cloned()
}

fn config(extra: &[(&str, &str)]) -> Result<Config, String> {
    Config::from_env(&env_with(extra))
}

#[test]
fn the_google_client_is_both_or_neither_and_its_addresses_are_https() {
    let both = "set both TAKES_GOOGLE_CLIENT_ID and TAKES_GOOGLE_CLIENT_SECRET, or neither (the Drive archive is then off)";
    // only one of the two is refused, whichever it is
    assert_eq!(config(&[("TAKES_GOOGLE_CLIENT_ID", "id")]).unwrap_err(), both);
    assert_eq!(config(&[("TAKES_GOOGLE_CLIENT_SECRET", "s3cret")]).unwrap_err(), both);
    assert_eq!(config(&[("TAKES_GOOGLE_CLIENT_ID", "id"), ("TAKES_GOOGLE_CLIENT_SECRET", " ")]).unwrap_err(), both, "a blank value is not set");
    // neither: the archive is off and nothing else changes
    let off = config(&[]).unwrap();
    assert!(!off.drive_configured());
    assert_eq!((off.google_client_id.as_deref(), off.google_client_secret.as_deref()), (None, None));
    // both
    let on = config(&[("TAKES_GOOGLE_CLIENT_ID", "id"), ("TAKES_GOOGLE_CLIENT_SECRET", "s3cret-value")]).unwrap();
    assert!(on.drive_configured());
    // the defaults
    assert_eq!(on.google_oauth_url, "https://oauth2.googleapis.com");
    assert_eq!(on.google_api_url, "https://www.googleapis.com");
    assert_eq!(on.google_sheets_url, "https://sheets.googleapis.com");
    assert_eq!((on.drive_root_name.as_str(), on.drive_warn_gb, on.archive_keep_days, on.drive_workers), ("Tavio Generator Archive", 600, 30, 2));
    // the seams keep the production sizes and intervals
    assert_eq!((on.drive_small_upload_bytes, on.drive_piece_bytes), (5 * 1024 * 1024, 32 * 1024 * 1024));
    assert_eq!((on.drive_idle, on.drive_plan_every), (Duration::from_secs(5), Duration::from_secs(15)));
    // the secret never shows in Debug; the client id is not a secret
    let shown = format!("{on:?}");
    assert!(!shown.contains("s3cret-value"), "the client secret is in Debug");
    assert!(shown.contains("google_client_secret: Some(\"<hidden>\")"), "{shown}");

    // a token travels to these addresses: https only, http only in development (a stand-in)
    for name in ["TAKES_GOOGLE_OAUTH_URL", "TAKES_GOOGLE_API_URL", "TAKES_GOOGLE_SHEETS_URL"] {
        assert_eq!(config(&[(name, "http://127.0.0.1:9")]).unwrap_err(), format!("{name} must be an https:// address"));
        assert_eq!(config(&[(name, "ftp://example.com"), ("TAKES_DEV", "1")]).unwrap_err(), format!("{name} must be an https:// address"));
        assert_eq!(config(&[(name, "not an address")]).unwrap_err(), format!("{name} must be an https:// address"));
        let dev = config(&[(name, "http://127.0.0.1:9/"), ("TAKES_DEV", "1")]).unwrap();
        let got = match name {
            "TAKES_GOOGLE_OAUTH_URL" => dev.google_oauth_url,
            "TAKES_GOOGLE_API_URL" => dev.google_api_url,
            _ => dev.google_sheets_url,
        };
        assert_eq!(got, "http://127.0.0.1:9", "{name}: kept without its last slash");
        let own = config(&[(name, "https://google.example.org")]).unwrap();
        assert!(format!("{own:?}").contains("https://google.example.org"));
    }

    // the other Drive settings
    assert!(config(&[("TAKES_DRIVE_ROOT_NAME", "a/b")]).is_err());
    assert!(config(&[("TAKES_DRIVE_ROOT_NAME", "a\\b")]).is_err());
    assert!(config(&[("TAKES_DRIVE_ROOT_NAME", &"x".repeat(101))]).is_err());
    assert_eq!(config(&[("TAKES_DRIVE_ROOT_NAME", "Team Videos")]).unwrap().drive_root_name, "Team Videos");
    for (name, bad) in [("TAKES_DRIVE_WARN_GB", "0"), ("TAKES_DRIVE_WARN_GB", "1.5"), ("TAKES_ARCHIVE_KEEP_DAYS", "0"), ("TAKES_DRIVE_WORKERS", "0"), ("TAKES_DRIVE_WORKERS", "17")] {
        assert!(config(&[(name, bad)]).is_err(), "{name}={bad}");
    }
    let set = config(&[("TAKES_DRIVE_WARN_GB", "700"), ("TAKES_ARCHIVE_KEEP_DAYS", "45"), ("TAKES_DRIVE_WORKERS", "4")]).unwrap();
    assert_eq!((set.drive_warn_gb, set.archive_keep_days, set.drive_workers), (700, 45, 4));
}

#[tokio::test]
async fn connect_stores_the_refresh_token_sealed_and_never_shows_it() {
    let logs = Logs::capture();
    let (t, g) = drive_app(|_| {}).await;
    let owner = t.user("owner", Role::Admin).await;
    // the person types the code a little later: one poll is still pending
    g.device_answers(vec![DeviceAnswer::Pending]);
    let said = Mutex::new(Vec::<String>::new());
    let started = Instant::now();
    let line = drive::connect(&t.db, &t.state.cfg, Some(" OWNER@test.local "), &|l| said.lock().unwrap().push(l.to_string())).await.expect("connect");
    assert!(started.elapsed() >= Duration::from_secs(2), "it waits the interval Google gave between polls");
    assert_eq!(line, "Drive connected: archive@example.com. The archive is the folder \"Tavio Generator Archive\" in its My Drive.");
    let said = said.into_inner().unwrap();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("Open https://www.google.com/device and enter the code FAKE-CODE"), "{}", said[0]);
    assert_eq!(g.count(Kind::DeviceToken), 2, "one pending poll, then the one that finished");
    // only the drive.file scope is asked for
    assert_eq!(g.scopes(), vec![DRIVE_FILE_SCOPE.to_string()]);

    let refresh = g.refresh_tokens().pop().expect("a refresh token");
    let access = g.access_tokens().pop().expect("an access token");
    let device = g.device_codes().pop().expect("a device code");
    let secrets = [("refresh token", refresh.as_str()), ("access token", access.as_str()), ("client secret", CLIENT_SECRET), ("device code", device.as_str())];
    // what was printed holds no secret
    assert_no_secret(&said[0], &secrets, "the printed line");
    assert_no_secret(&line, &secrets, "the answer");

    // the archive's top folder was made in My Drive and is the account's root
    let root = g.archive_root();
    assert_eq!(root.mime, FOLDER);
    let row: (String, Vec<u8>, String, String, bool, Option<uuid::Uuid>) =
        sqlx::query_as("SELECT email, refresh_token_enc, root_name, root_folder_id, enabled, connected_by FROM drive_accounts").fetch_one(&t.db).await.unwrap();
    let (email, sealed, root_name, root_id, enabled, by) = row;
    assert_eq!((email.as_str(), root_name.as_str(), root_id.as_str(), enabled, by), ("archive@example.com", "Tavio Generator Archive", root.id.as_str(), true, Some(owner.id)));
    // sealed: the stored bytes are not the token and hold no piece of it, yet the master key opens them to it
    // (plain asserts: a failure must never print a token)
    assert!(sealed != refresh.as_bytes(), "the stored bytes are the refresh token");
    assert!(!sealed.windows(refresh.len()).any(|w| w == refresh.as_bytes()), "the refresh token is stored in clear");
    let opened = takes_server::crypto::open(&t.state.cfg.master_key, &sealed).expect("the master key opens it");
    assert!(opened == refresh.as_bytes(), "the sealed value is the refresh token");
    assert!(takes_server::crypto::open(&[1; 32], &sealed).is_err(), "another key cannot open it");
    // no cell of any table holds a secret in clear (the audit log included)
    for (name, secret) in secrets {
        assert_eq!(where_in_db(&t, secret).await, Vec::<String>::new(), "the {name} is stored in clear");
    }

    // one audit row, naming who connected it, with no secret
    let rows = audits(&t, "drive_connected").await;
    assert_eq!(rows.len(), 1);
    let (user, subject, detail) = &rows[0];
    assert_eq!((user, subject.as_str()), (&Some(owner.id), "archive@example.com"));
    assert_eq!(detail["folder"], "Tavio Generator Archive");
    assert_eq!(detail["replaced"], json!([]));
    assert!(detail["account"].as_str().is_some());
    assert_no_secret(&detail.to_string(), &secrets, "the audit row");

    // Debug output of everything that holds a secret
    let d = archive(&t);
    let acct = drive::connected(&t.db).await.unwrap().expect("connected");
    let debug = format!("{:?} {:?} {:?} {:?}", t.state.cfg, d, d.google, acct);
    assert_no_secret(&debug, &secrets, "Debug output");
    assert_eq!(format!("{:?}", drive::google::Secret::new(refresh.clone())), "<hidden>");
    let fresh = d.access_token(&t.db, &t.state.cfg.master_key, acct.id).await.expect("an access token");
    assert_eq!(format!("{fresh:?}"), "<hidden>");
    let tokens = d.google.refresh(&drive::google::Secret::new(refresh.clone())).await.expect("a refresh");
    assert_no_secret(&format!("{tokens:?}"), &[("access token", tokens.access.expose())], "Debug of the tokens");

    // the logs of all of it (the server's own lines at every level, everything else from debug up)
    assert_no_secret(&logs.text(), &secrets, "the logs");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn status_is_one_line_and_never_a_token() {
    let (t, g) = drive_app(|_| {}).await;
    let cfg = t.state.cfg.clone();
    assert_eq!(drive::status(&t.db, &cfg).await.unwrap(), "drive: not connected");
    connect(&t, None).await.unwrap();
    let a = t.editor("ann").await;
    let p = t.project(&a, "Spring").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(1000, 1)).await;
    let mut line = drive::status(&t.db, &cfg).await.unwrap();
    assert!(!line.contains('\n'), "{line}");
    assert!(line.starts_with("drive: connected to archive@example.com since "), "{line}");
    assert!(line.contains(" UTC, folder \"Tavio Generator Archive\"; 0 archived, 1 waiting, 0 given up; 0.0 GB sent today (UTC; warning at 600 GB)"), "{line}");
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation);
    line = drive::status(&t.db, &cfg).await.unwrap();
    assert!(line.contains("; 1 archived, 0 waiting, 0 given up; "), "{line}");
    // a pause and the last problem show in the same line
    sqlx::query("UPDATE drive_accounts SET paused_until = now() + interval '1 hour', last_error = 'The Drive account is full.'").execute(&t.db).await.unwrap();
    line = drive::status(&t.db, &cfg).await.unwrap();
    assert!(!line.contains('\n'));
    assert!(line.contains(" UTC; last problem: The Drive account is full."), "{line}");
    assert!(line.contains("; paused until "), "{line}");
    let refresh = g.refresh_tokens().pop().unwrap();
    assert_no_secret(&line, &[("refresh token", refresh.as_str()), ("client secret", CLIENT_SECRET)], "the status line");
    // without a Google client the line says nothing is archived
    let mut off = (*cfg).clone();
    off.google_client_id = None;
    off.google_client_secret = None;
    line = drive::status(&t.db, &off).await.unwrap();
    assert!(!line.contains('\n'));
    assert!(line.ends_with("; TAKES_GOOGLE_CLIENT_ID/SECRET are not set, so nothing is archived"), "{line}");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn connecting_again_replaces_the_account_and_keeps_its_files() {
    let (t, g) = drive_app(|_| {}).await;
    connect(&t, None).await.unwrap();
    let first: uuid::Uuid = sqlx::query_scalar("SELECT id FROM drive_accounts WHERE enabled").fetch_one(&t.db).await.unwrap();
    let root = g.archive_root();
    let line = connect(&t, None).await.unwrap();
    assert!(line.starts_with("Drive connected: archive@example.com."), "{line}");
    let rows: Vec<(uuid::Uuid, bool, Vec<u8>, bool, String)> =
        sqlx::query_as("SELECT id, enabled, refresh_token_enc, disconnected_at IS NOT NULL, root_folder_id FROM drive_accounts ORDER BY connected_at")
            .fetch_all(&t.db)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    // the old account: switched off, its sealed token emptied, its row kept as history
    assert_eq!((rows[0].0, rows[0].1, rows[0].2.is_empty(), rows[0].3), (first, false, true, true));
    // the new one is the only one connected, with its own sealed token, and found the same folder instead of making one
    assert!(rows[1].1 && !rows[1].2.is_empty() && !rows[1].3);
    assert_eq!(rows[1].4, root.id);
    assert_eq!(g.named(&g.root_id(), "Tavio Generator Archive").len(), 1, "the top folder was found again, not made twice");
    let refresh = g.refresh_tokens();
    assert_eq!(refresh.len(), 2);
    let opened = takes_server::crypto::open(&t.state.cfg.master_key, &rows[1].2).unwrap();
    assert!(opened == refresh[1].as_bytes(), "the new account holds the new refresh token");
    // the audit row says which account it replaced
    let rows = audits(&t, "drive_connected").await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].2["replaced"], json!(["archive@example.com"]));
    assert_eq!(rows[0].0, None, "connected without --by");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn disconnect_empties_the_token_and_asks_google_to_revoke_it() {
    let (t, g) = connected_app(|_| {}).await;
    let refresh = g.refresh_tokens().pop().unwrap();
    let a = t.editor("ann").await;
    let p = t.project(&a, "Spring").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(1000, 2)).await;
    archive_due(&t).await;
    let before = g.files().len();
    let line = drive::disconnect(&t.db, &t.state.cfg).await.unwrap();
    assert_eq!(line, "drive: disconnected from archive@example.com; files already in Drive stay there; Google's access was ended");
    let (enabled, sealed, gone): (bool, Vec<u8>, bool) =
        sqlx::query_as("SELECT enabled, refresh_token_enc, disconnected_at IS NOT NULL FROM drive_accounts").fetch_one(&t.db).await.unwrap();
    assert_eq!((enabled, sealed.is_empty(), gone), (false, true, true));
    // Google was asked to end exactly the stored sign-in
    let revoked = g.revoked();
    assert_eq!(revoked.len(), 1);
    assert!(revoked[0] == refresh, "the revoked token is the stored refresh token");
    let rows = audits(&t, "drive_disconnected").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "archive@example.com");
    assert_no_secret(&rows[0].2.to_string(), &[("refresh token", refresh.as_str())], "the audit row");
    assert_eq!(where_in_db(&t, &refresh).await, Vec::<String>::new());
    // nothing in Drive was touched: the files stay, and the server still says the video is archived
    assert_eq!(g.files().len(), before);
    assert!(archived(&t, v.id).await.generation);
    // the archive stops: no job is claimed without a connected account, and the old sign-in is not used again
    let w = finished(&t, &a, &p, "a dog", &bytes(1000, 3)).await;
    assert_eq!(archive_due(&t).await, 0);
    assert_eq!(job(&t, w.id).await.state, 0);
    assert_eq!(drive::status(&t.db, &t.state.cfg).await.unwrap(), "drive: not connected");
    assert_eq!(drive::disconnect(&t.db, &t.state.cfg).await.unwrap(), "drive: not connected; nothing to do");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn the_archive_folder_takes_the_configured_name() {
    let (t, g) = drive_app(|c| c.drive_root_name = "Team Videos".to_string()).await;
    let line = connect(&t, None).await.unwrap();
    assert_eq!(line, "Drive connected: archive@example.com. The archive is the folder \"Team Videos\" in its My Drive.");
    let root = g.child(&g.root_id(), "Team Videos");
    assert!(g.named(&g.root_id(), "Tavio Generator Archive").is_empty());
    let (name, id): (String, String) = sqlx::query_as("SELECT root_name, root_folder_id FROM drive_accounts WHERE enabled").fetch_one(&t.db).await.unwrap();
    assert_eq!((name.as_str(), id.as_str()), ("Team Videos", root.id.as_str()));
    assert!(drive::status(&t.db, &t.state.cfg).await.unwrap().contains("folder \"Team Videos\""));
    let a = t.editor("ann").await;
    let p = t.project(&a, "Spring").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(1000, 6)).await;
    archive_due(&t).await;
    assert!(archived(&t, v.id).await.generation);
    g.child(&root.id, "Spring");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn a_refused_or_expired_sign_in_stores_nothing() {
    let (t, g) = drive_app(|_| {}).await;
    g.device_answers(vec![DeviceAnswer::Deny]);
    assert_eq!(connect(&t, None).await.unwrap_err(), "The sign-in was refused in the browser. Nothing was stored.");
    g.device_answers(vec![DeviceAnswer::Pending, DeviceAnswer::Expire]);
    assert_eq!(connect(&t, None).await.unwrap_err(), "The code ran out before it was entered. Nothing was stored; run the command again.");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM drive_accounts").fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 0);
    assert!(audits(&t, "drive_connected").await.is_empty());
    assert!(g.refresh_tokens().is_empty());
    // an unknown --by is refused before Google is asked anything
    let calls = g.calls().len();
    assert_eq!(connect(&t, Some("nobody@test.local")).await.unwrap_err(), "There is no account with that email (--by).");
    assert_eq!(g.calls().len(), calls);
    // Google busy while the person types the code: the command asks again at the next turn and finishes
    g.fail(Kind::DeviceToken, Fault::Status(503), 1);
    assert!(connect(&t, None).await.unwrap().starts_with("Drive connected: archive@example.com."));
    assert_eq!(g.refresh_tokens().len(), 1);
    // Google refusing the client (a wrong secret) stores nothing and says so
    g.fail(Kind::DeviceCode, Fault::Status(401), 1);
    let e = connect(&t, None).await.unwrap_err();
    assert!(e.starts_with("Google did not start the sign-in: "), "{e}");
    assert_no_secret(&e, &[("client secret", CLIENT_SECRET)], "the error");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM drive_accounts").fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 1, "only the account connected above");
    g.assert_nothing_deleted();
}

#[tokio::test]
async fn without_a_client_the_archive_is_off_and_nothing_else_changes() {
    let g = FakeGoogle::start().await;
    // no client; the addresses still point at the fake, so a mistake could never reach Google
    let mut t = app_with(|c| g.point(c)).await;
    assert!(!t.state.cfg.drive_configured());
    assert!(t.state.drive.is_none(), "no archive without a client");
    t.route_to(std::sync::Arc::new(FakeProvider::new())).await;
    // connect refuses at once and asks Google nothing
    assert_eq!(
        connect(&t, None).await.unwrap_err(),
        "Set TAKES_GOOGLE_CLIENT_ID and TAKES_GOOGLE_CLIENT_SECRET first (a Google OAuth client of type \"TVs and Limited Input devices\")."
    );
    // even with an account left connected from before, no archive worker runs
    sqlx::query("INSERT INTO drive_accounts (email, refresh_token_enc, root_name, root_folder_id) VALUES ('archive@example.com', '\\x00', 'Tavio Generator Archive', 'fkroot')")
        .execute(&t.db)
        .await
        .unwrap();
    let a = t.editor("ann").await;
    let p = t.project(&a, "Spring").await;
    let v = finished(&t, &a, &p, "a cat", &bytes(2000, 4)).await;
    t.start_workers();
    // the planner would queue the video within one `drive_plan_every` (200 ms in tests); give it many
    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline {
        let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM archive_jobs").fetch_one(&t.db).await.unwrap();
        assert_eq!(jobs, 0, "an archive job was made without a Google client");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(g.calls().is_empty(), "Google was called without a client: {:?}", g.calls());
    // everything else works as before: the original comes from the server's disk, the app hears nothing of Drive
    let (s, _, body) = t.get_raw(Some(&a.token), &format!("/v1/generations/{}/original", v.id)).await;
    assert_eq!((s, body), (StatusCode::OK, v.bytes.clone()));
    let line = drive::status(&t.db, &t.state.cfg).await.unwrap();
    assert!(line.ends_with("; TAKES_GOOGLE_CLIENT_ID/SECRET are not set, so nothing is archived"), "{line}");
    assert!(!archived(&t, v.id).await.generation);
    t.stop_server().await;
}

#[tokio::test]
async fn with_a_client_the_workers_archive_a_finished_video_on_their_own() {
    let (mut t, g) = connected_app(|_| {}).await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Spring").await;
    let v = finished(&t, &a, &p, "a cat on a bike", &bytes(3000, 5)).await;
    t.start_workers();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !archived(&t, v.id).await.generation {
        assert!(Instant::now() < deadline, "the workers did not archive the video within 20 s: {:?}", job(&t, v.id).await);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    while job(&t, v.id).await.state != 1 {
        assert!(Instant::now() < deadline, "the job did not end within 20 s: {:?}", job(&t, v.id).await);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let folder = g.archive_root();
    let project = g.child(&folder.id, "Spring");
    assert!(!g.children(&project.id).is_empty());
    t.stop_server().await;
    g.assert_nothing_deleted();
}
