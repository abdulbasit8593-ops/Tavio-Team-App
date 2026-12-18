//! Invites by name (manager side, 2026-11-14): a manager invites a person under the name Slack shows for them
//! (`POST /v1/admin/invites`), gets the link, the download address and a message to paste into Slack, and can take an
//! invite back (`DELETE /v1/admin/invites/{id}`). The link's page (`GET /invite/{token}`) greets the person and offers
//! the installer (`GET /download`); the app asks `GET /v1/invites/{token}` for the name, and the account gets the
//! invite's name when it is used. `takes-server invite --name` does the same from a terminal.

mod common;

use clap::Parser;
use common::*;
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::cli::{run, Cli, Command};
use uuid::Uuid;

const PASSWORD: &str = "long enough pw";

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_else(|| panic!("an error body, got {v}"))
}

fn token_of(link: &str) -> String {
    link.rsplit('/').next().expect("a token").to_string()
}

/// `GET <path>` as text: (status, content type, body, the answer's headers).
async fn page(t: &TestApp, path: &str) -> (StatusCode, String, String, reqwest::header::HeaderMap) {
    let res = t.http.get(format!("{}{path}", t.base)).send().await.expect("the server answers");
    let status = res.status();
    let headers = res.headers().clone();
    let kind = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    (status, kind, res.text().await.expect("the body"), headers)
}

async fn audits(t: &TestApp, action: &str) -> Vec<(Option<Uuid>, String, String, Value)> {
    sqlx::query_as("SELECT user_id, actor, subject, detail FROM audit_log WHERE action = $1 ORDER BY id").bind(action).fetch_all(&t.db).await.unwrap()
}

#[tokio::test]
async fn a_manager_invites_a_person_by_the_name_slack_shows() {
    let t = app_with(|c| c.public_url = "https://takes.example.com/".to_string()).await;
    let boss = t.user("boss", Role::Manager).await;
    let (s, v) = t.post(Some(&boss.token), "/v1/admin/invites", json!({"name": "  Sara Khan ", "email": " sara@example.com ", "role": "editor"})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let link = v["invite_url"].as_str().unwrap().to_string();
    let token = token_of(&link);
    assert_eq!(link, format!("https://takes.example.com/invite/{token}"));
    assert_eq!(token.len(), 43, "32 random bytes as base64url");
    assert_eq!(v["download_url"], "https://takes.example.com/download");
    let (id, expires): (Uuid, i64) =
        sqlx::query_as("SELECT id, (extract(epoch FROM expires_at) * 1000)::bigint FROM invites WHERE email = 'sara@example.com'").fetch_one(&t.db).await.unwrap();
    assert_eq!((v["id"].as_str(), v["expires_at"].as_i64()), (Some(id.to_string().as_str()), Some(expires)));
    let week = 7 * 24 * 3600 * 1000;
    assert!((expires - now_ms() - week).abs() < 60_000, "the link lives 7 days: {expires}");
    // a message to paste into Slack: hello, the download link, then what to do with the invite link
    let message = v["message"].as_str().unwrap();
    let (hello, download, open) = (message.find("Hello Sara Khan").unwrap(), message.find("https://takes.example.com/download").unwrap(), message.find(&link).unwrap());
    assert!(hello < download && download < open, "{message}");
    assert!(message.contains("open Tavio Generator and paste this link"), "{message}");
    assert!(message.lines().count() <= 5 && message.len() < 400, "a short text: {message}");
    // only the hash of the token is kept, the name as typed (trimmed), and the audit names the manager
    let (name, role, hash): (Option<String>, String, Vec<u8>) =
        sqlx::query_as("SELECT name, role, token_hash FROM invites WHERE id = $1").bind(id).fetch_one(&t.db).await.unwrap();
    assert_eq!((name.as_deref(), role.as_str(), hash.len()), (Some("Sara Khan"), "editor", 32));
    assert_eq!(
        audits(&t, "invite_created").await,
        [(Some(boss.id), "human".to_string(), "sara@example.com".to_string(), json!({"role": "editor", "name": "Sara Khan", "invite": id.to_string()}))]
    );
    let all: String = sqlx::query_scalar("SELECT string_agg((audit_log.*)::text, ' ') FROM audit_log").fetch_one(&t.db).await.unwrap();
    assert!(!all.contains(&token), "the token is in the audit: {all}");

    // the app asks who the link is for: that and nothing else about the team
    let (s, who) = t.get(None, &format!("/v1/invites/{token}")).await;
    assert_eq!(s, StatusCode::OK, "{who}");
    assert_eq!(who, json!({"name": "Sara Khan", "email": "sara@example.com", "role": "editor", "server_name": "takes.example.com"}));

    // the account gets the invite's name, whatever the app sends (older apps send one, newer ones may send none)
    let (s, joined) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "sara", "password": PASSWORD, "device": "pc"})).await;
    assert_eq!(s, StatusCode::OK, "{joined}");
    assert_eq!((joined["user"]["name"].as_str(), joined["user"]["email"].as_str(), joined["user"]["role"].as_str()), (Some("Sara Khan"), Some("sara@example.com"), Some("editor")));
    assert_eq!(t.get(Some(joined["token"].as_str().unwrap()), "/v1/me").await.1["name"], "Sara Khan");
    // used up: every way of asking about it now says it does not work
    let (s, e) = t.get(None, &format!("/v1/invites/{token}")).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "invite_not_found"), "{e}");
    let (s, e) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "X", "password": PASSWORD, "device": ""})).await;
    assert_eq!((s, code(&e)), (StatusCode::GONE, "invite_invalid"));

    // a named invite needs no name from the app (an empty one is fine)
    let (_, v) = t.post(Some(&boss.token), "/v1/admin/invites", json!({"name": "Omar Farooq", "email": "omar@example.com", "role": "manager"})).await;
    let omar = token_of(v["invite_url"].as_str().unwrap());
    let (s, joined) = t.post(None, "/v1/invites/accept", json!({"token": omar, "name": "   ", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, StatusCode::OK, "{joined}");
    assert_eq!((joined["user"]["name"].as_str(), joined["user"]["role"].as_str()), (Some("Omar Farooq"), Some("manager")));
    let users: Vec<(String, String)> = sqlx::query_as("SELECT name, role FROM users WHERE email = 'omar@example.com'").fetch_all(&t.db).await.unwrap();
    assert_eq!(users, [("Omar Farooq".to_string(), "manager".to_string())]);
}

#[tokio::test]
async fn a_named_invite_joins_without_a_name_in_the_body() {
    let t = app().await;
    let made = admin::create_named_invite(&t.db, &t.state.cfg, "lina@x.co", Role::Editor, Some("Lina Park"), None).await.unwrap();
    let (s, joined) = t.post(None, "/v1/invites/accept", json!({"token": token_of(&made.link), "password": PASSWORD, "device": "pc"})).await;
    assert_eq!((s, joined["user"]["name"].as_str()), (StatusCode::OK, Some("Lina Park")), "{joined}");
    // an invite without a name still needs one from the person
    let link = admin::create_invite(&t.db, &t.state.cfg, "noname@x.co", Role::Editor, None).await.unwrap();
    let (s, who) = t.get(None, &format!("/v1/invites/{}", token_of(&link))).await;
    assert_eq!((s, who["name"].clone()), (StatusCode::OK, Value::Null), "{who}");
    let (s, e) = t.post(None, "/v1/invites/accept", json!({"token": token_of(&link), "name": " ", "password": PASSWORD, "device": ""})).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "name_empty"));
    let (s, joined) = t.post(None, "/v1/invites/accept", json!({"token": token_of(&link), "name": " Noor ", "password": PASSWORD, "device": ""})).await;
    assert_eq!((s, joined["user"]["name"].as_str()), (StatusCode::OK, Some("Noor")), "{joined}");
}

#[tokio::test]
async fn what_an_invite_refuses() {
    let t = app().await;
    let boss = t.user("boss", Role::Manager).await;
    let root = t.user("root", Role::Admin).await;
    t.editor("taken").await;
    let invite = |token: String, body: Value| {
        let t = &t;
        async move { t.post(Some(&token), "/v1/admin/invites", body).await }
    };
    for (body, status, want) in [
        (json!({"name": "", "email": "a@x.co", "role": "editor"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"name": "   ", "email": "a@x.co", "role": "editor"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"email": "a@x.co", "role": "editor"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"name": "x".repeat(81), "email": "a@x.co", "role": "editor"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"name": "Tab\there", "email": "a@x.co", "role": "editor"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (json!({"name": "Sara", "email": "not an email", "role": "editor"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_email"),
        (json!({"name": "Sara", "role": "editor"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_email"),
        (json!({"name": "Sara", "email": "a@x.co", "role": "boss"}), StatusCode::UNPROCESSABLE_ENTITY, "bad_role"),
        (json!({"name": "Sara", "email": "TAKEN@test.local", "role": "editor"}), StatusCode::CONFLICT, "email_taken"),
        // only an admin invites an admin
        (json!({"name": "Sara", "email": "a@x.co", "role": "admin"}), StatusCode::FORBIDDEN, "forbidden"),
        (json!(["a list"]), StatusCode::UNPROCESSABLE_ENTITY, "bad_request"),
    ] {
        let (s, e) = invite(boss.token.clone(), body.clone()).await;
        assert_eq!((s, code(&e)), (status, want), "{body}: {e}");
    }
    let (s, e) = t.send_raw("POST", "/v1/admin/invites", Some(&boss.token), b"{".to_vec()).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_request"), "{e}");
    let none: i64 = sqlx::query_scalar("SELECT count(*) FROM invites").fetch_one(&t.db).await.unwrap();
    assert_eq!(none, 0, "a refusal writes nothing");
    // 80 characters is fine; an admin may invite an admin; the role defaults to editor
    let (s, v) = invite(boss.token.clone(), json!({"name": "n".repeat(80), "email": "long@x.co"})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (_, who) = t.get(None, &format!("/v1/invites/{}", token_of(v["invite_url"].as_str().unwrap()))).await;
    assert_eq!(who["role"], "editor");
    let (s, v) = invite(root.token.clone(), json!({"name": "Second Admin", "email": "admin2@x.co", "role": "admin"})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}

#[tokio::test]
async fn an_invite_taken_back_stops_working() {
    let t = app().await;
    let boss = t.user("boss", Role::Manager).await;
    let root = t.user("root", Role::Admin).await;
    let (_, v) = t.post(Some(&boss.token), "/v1/admin/invites", json!({"name": "Sara Khan", "email": "sara@x.co", "role": "editor"})).await;
    let (id, token) = (v["id"].as_str().unwrap().to_string(), token_of(v["invite_url"].as_str().unwrap()));
    let (_, people) = t.get(Some(&boss.token), "/v1/admin/people").await;
    assert_eq!(people["invites"].as_array().map(Vec::len), Some(1), "{people}");

    let (s, body) = t.call("DELETE", &format!("/v1/admin/invites/{id}"), Some(&boss.token)).await;
    assert_eq!((s, body), (StatusCode::NO_CONTENT, Value::Null));
    let (s, e) = t.get(None, &format!("/v1/invites/{token}")).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "invite_not_found"), "{e}");
    let (s, e) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "Sara", "password": PASSWORD, "device": ""})).await;
    assert_eq!((s, code(&e)), (StatusCode::GONE, "invite_invalid"), "{e}");
    let (s, _, html, _) = page(&t, &format!("/invite/{token}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(html.contains("This invite link does not work any more. Ask your manager for a new one."), "{html}");
    let (_, people) = t.get(Some(&boss.token), "/v1/admin/people").await;
    assert_eq!(people["invites"], json!([]));
    // the row stays (marked), the audit names who took it back; a second time changes nothing
    let (revoked, users): (bool, i64) = sqlx::query_as("SELECT revoked_at IS NOT NULL, (SELECT count(*) FROM users WHERE email = 'sara@x.co') FROM invites WHERE id = $1::uuid")
        .bind(&id)
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert_eq!((revoked, users), (true, 0));
    assert_eq!(t.call("DELETE", &format!("/v1/admin/invites/{id}"), Some(&boss.token)).await.0, StatusCode::NO_CONTENT);
    assert_eq!(audits(&t, "invite_revoked").await, [(Some(boss.id), "human".to_string(), "sara@x.co".to_string(), json!({"invite": id}))]);
    for missing in [format!("/v1/admin/invites/{}", Uuid::new_v4()), "/v1/admin/invites/nope".to_string()] {
        let (s, e) = t.call("DELETE", &missing, Some(&boss.token)).await;
        assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"), "{missing}: {e}");
    }
    // an admin's invite is taken back by an admin only
    let (_, v) = t.post(Some(&root.token), "/v1/admin/invites", json!({"name": "Admin Two", "email": "a2@x.co", "role": "admin"})).await;
    let admin_invite = v["id"].as_str().unwrap().to_string();
    let (s, e) = t.call("DELETE", &format!("/v1/admin/invites/{admin_invite}"), Some(&boss.token)).await;
    assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "forbidden"), "{e}");
    assert_eq!(t.call("DELETE", &format!("/v1/admin/invites/{admin_invite}"), Some(&root.token)).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn the_invite_page_greets_by_name_offers_the_installer_and_never_shows_the_token() {
    let t = app_with(|c| c.public_url = "https://takes.example.com".to_string()).await;
    let made = admin::create_named_invite(&t.db, &t.state.cfg, "sara@x.co", Role::Editor, Some("Sara <Khan> & \"Co\" 'x'"), None).await.unwrap();
    let token = token_of(&made.link);
    let (s, kind, html, headers) = page(&t, &format!("/invite/{token}")).await;
    assert_eq!(s, StatusCode::OK, "{html}");
    assert!(kind.starts_with("text/html") && kind.contains("utf-8"), "{kind}");
    // every value escaped
    assert!(html.contains("Hello Sara &lt;Khan&gt; &amp; &quot;Co&quot; &#39;x&#39;, you are invited to Tavio Generator."), "{html}");
    assert!(!html.contains("<Khan>"), "{html}");
    assert!(html.contains(r#"href="https://takes.example.com/download""#) && html.contains("Download Tavio Generator"), "{html}");
    assert!(html.contains("Then open Tavio Generator and paste this page&#39;s address.") || html.contains("Then open Tavio Generator and paste this page's address."), "{html}");
    assert!(html.contains("<title>Tavio Generator</title>"), "{html}");
    // the app's colours and font
    for colour in ["#0a0a0a", "#131313", "#eeeeee", "#d1fe17"] {
        assert!(html.to_lowercase().contains(colour), "{colour}: {html}");
    }
    assert!(html.contains("Inter"), "{html}");
    // the token is in the address only: not in the page, and the address is not passed on
    assert!(!html.contains(&token) && !html.contains(&token[..12]), "{html}");
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    assert_eq!(header("referrer-policy"), "no-referrer");
    assert_eq!(header("cache-control"), "no-store");
    assert_eq!(header("x-content-type-options"), "nosniff");
    assert!(header("content-security-policy").contains("default-src 'none'"), "{}", header("content-security-policy"));
    assert!(!format!("{headers:?}").contains(&token));
    // an invite without a name says hello all the same
    let plain = admin::create_invite(&t.db, &t.state.cfg, "plain@x.co", Role::Editor, None).await.unwrap();
    let (s, _, html, _) = page(&t, &format!("/invite/{}", token_of(&plain))).await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("Hello, you are invited to Tavio Generator."), "{html}");
    // a link that does not work: one sentence, nothing about anyone
    for bad in ["nonsense", &"A".repeat(43), "x%3Cscript%3E"] {
        let (s, kind, html, _) = page(&t, &format!("/invite/{bad}")).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{bad}");
        assert!(kind.starts_with("text/html"), "{kind}");
        assert!(html.contains("This invite link does not work any more. Ask your manager for a new one."), "{html}");
        assert!(!html.contains("sara") && !html.contains("<script>"), "{html}");
    }
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 second' WHERE email = 'sara@x.co'").execute(&t.db).await.unwrap();
    assert_eq!(page(&t, &format!("/invite/{token}")).await.0, StatusCode::NOT_FOUND);
    let (s, e) = t.get(None, &format!("/v1/invites/{token}")).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "invite_not_found"));
    assert_eq!(e["error"]["message"], "This invite link does not work any more. Ask your manager for a new one.");
}

/// A releases folder with these files and this `latest.json`.
fn releases(files: &[(&str, &[u8])], latest: Option<Value>) -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("releases ").tempdir().unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    if let Some(l) = latest {
        std::fs::write(dir.path().join("latest.json"), l.to_string()).unwrap();
    }
    dir
}

/// `GET /download` answers the small "nothing published" page.
async fn no_installer_page(t: &TestApp) {
    let (s, kind, html, _) = page(t, "/download").await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{html}");
    assert!(kind.starts_with("text/html"), "{kind}");
    assert!(html.contains("No installer has been published yet."), "{html}");
    assert!(html.contains("Tavio Generator"), "{html}");
}

fn latest(url: &str) -> Value {
    json!({"version": "0.2.0", "notes": "", "pub_date": "2026-11-14T10:00:00Z", "platforms": {"windows-x86_64": {"url": url, "signature": "sig"}}})
}

#[tokio::test]
async fn the_download_page_gives_the_newest_installer() {
    let installer: &[u8] = b"MZ pretend installer bytes";
    let name = "Tavio.Generator_0.2.0_x64-setup.exe";
    // the installer named by latest.json, in the three ways the release tool may name it
    for url in [name.to_string(), format!("/v1/app/files/{name}"), format!("https://takes.example.com/v1/app/files/{name}")] {
        let dir = releases(&[(name, installer), ("Tavio.Generator_0.1.0_x64-setup.exe", b"old")], Some(latest(&url)));
        let path = dir.path().to_path_buf();
        let t = app_with(|c| {
            c.public_url = "https://takes.example.com".to_string();
            c.releases_dir = Some(path);
        })
        .await;
        let res = t.http.get(format!("{}/download", t.base)).send().await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{url}");
        let disposition = res.headers().get("content-disposition").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        assert_eq!(disposition, format!("attachment; filename=\"{name}\""), "{url}");
        assert_eq!(res.bytes().await.unwrap().as_ref(), installer, "{url}");
    }
    // nothing to offer: a small page that says so; first with no releases folder at all
    no_installer_page(&app().await).await;
    // a folder without latest.json, one whose installer is not copied in yet, one naming something that is no
    // installer, and one without a Windows build
    for (files, l) in [
        (vec![(name, installer)], None),
        (vec![], Some(latest(name))),
        (vec![("notes.json", &b"{}"[..])], Some(latest("notes.json"))),
        (vec![(name, installer)], Some(json!({"version": "0.2.0", "platforms": {"darwin-aarch64": {"url": name, "signature": "s"}}}))),
        (vec![(name, installer)], Some(json!("not the shape"))),
    ] {
        let dir = releases(&files, l);
        let path = dir.path().to_path_buf();
        no_installer_page(&app_with(|c| c.releases_dir = Some(path)).await).await;
    }
    // an installer kept somewhere else: the browser is sent there
    let dir = releases(&[], Some(latest("https://files.example.com/Tavio.Generator_0.2.0_x64-setup.exe")));
    let path = dir.path().to_path_buf();
    let t = app_with(|c| c.releases_dir = Some(path)).await;
    let res = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap().get(format!("{}/download", t.base)).send().await.unwrap();
    assert!(res.status().is_redirection(), "{}", res.status());
    assert_eq!(res.headers().get("location").and_then(|v| v.to_str().ok()), Some("https://files.example.com/Tavio.Generator_0.2.0_x64-setup.exe"));
}

#[tokio::test]
async fn the_invite_command_takes_a_name() {
    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let parse = |args: &[&str]| Cli::try_parse_from(std::iter::once("takes-server").chain(args.iter().copied())).map(|c| c.command.expect("a command"));
    let with_name = parse(&["invite", "--email", "sara@x.co", "--role", "editor", "--name", "Sara Khan"]).unwrap();
    match &with_name {
        Command::Invite { email, role, name } => assert_eq!((email.as_str(), *role, name.as_deref()), ("sara@x.co", Role::Editor, Some("Sara Khan"))),
        other => panic!("{other:?}"),
    }
    let without = parse(&["invite", "--email", "omar@x.co", "--role", "manager"]).unwrap();
    assert!(matches!(&without, Command::Invite { name: None, .. }), "{without:?}");
    let link = run(with_name, cfg.clone(), || unreachable!("an invite reads no secret")).await.unwrap();
    assert!(link.contains("/invite/") && !link.contains('\n'), "{link}");
    let (s, who) = t.get(None, &format!("/v1/invites/{}", token_of(&link))).await;
    assert_eq!((s, who["name"].as_str()), (StatusCode::OK, Some("Sara Khan")), "{who}");
    let link = run(without, cfg.clone(), || unreachable!("an invite reads no secret")).await.unwrap();
    assert_eq!(t.get(None, &format!("/v1/invites/{}", token_of(&link))).await.1["name"], Value::Null);
    // the same rule for the name as in the app
    let bad = Command::Invite { email: "x@x.co".into(), role: Role::Editor, name: Some("  ".into()) };
    assert!(run(bad, cfg.clone(), || unreachable!("an invite reads no secret")).await.unwrap_err().contains("name"));
    let long = Command::Invite { email: "x@x.co".into(), role: Role::Editor, name: Some("z".repeat(81)) };
    assert!(run(long, cfg, || unreachable!("an invite reads no secret")).await.is_err());
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM invites WHERE email = 'x@x.co'").fetch_one(&t.db).await.unwrap();
    assert_eq!(rows, 0);
}
