mod common;

use common::*;
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::http::ROUTES;
use uuid::Uuid;

const PASSWORD: &str = "long enough pw";

fn filled(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let j = rest[i..].find('}').expect("a closed path parameter") + i;
        let name = &rest[i + 1..j];
        out.push_str(&if name == "hash" || name == "hex" { "0".repeat(32) } else { Uuid::new_v4().to_string() });
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    out
}

#[tokio::test]
async fn an_invite_makes_an_account_once() {
    let t = app().await;
    let link = admin::create_invite(&t.db, &t.state.cfg, "sara@x.co", Role::Editor, None).await.unwrap();
    assert!(link.starts_with(&format!("{}/invite/", t.state.cfg.public_url)), "{link}");
    let token = link.rsplit('/').next().unwrap();
    let (s, body) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "Sara", "password": PASSWORD, "device": "pc"})).await;
    assert_eq!(s, 200);
    assert_eq!(body["user"]["role"], "editor");
    assert_eq!(body["user"]["email"], "sara@x.co");
    assert_eq!(t.get(Some(body["token"].as_str().unwrap()), "/v1/me").await.1["name"], "Sara");
    let (s, again) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "X", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 410);
    assert_eq!(again["error"]["code"], "invite_invalid");
    assert_eq!(again["error"]["message"], "This invite link is not valid any more. Ask for a new one.");
    let (s, _) = t.post(None, "/v1/invites/accept", json!({"token": "nonsense", "name": "X", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 410);
    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_log ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(actions, ["invite_created", "invite_accepted"]);
}

#[tokio::test]
async fn an_expired_invite_is_refused_and_lives_seven_days() {
    let t = app().await;
    let link = admin::create_invite(&t.db, &t.state.cfg, "late@x.co", Role::Manager, None).await.unwrap();
    let token = link.rsplit('/').next().unwrap();
    let days: i64 = sqlx::query_scalar("SELECT round(extract(epoch FROM expires_at - created_at) / 86400)::bigint FROM invites")
        .fetch_one(&t.db)
        .await
        .unwrap();
    assert_eq!(days, 7);
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 second'").execute(&t.db).await.unwrap();
    let (s, _) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "L", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 410);
}

#[tokio::test]
async fn sign_in_wrong_password_weak_password_and_lock() {
    let t = app().await;
    admin::create_user(&t.db, "Ana@x.co", "Ana", Role::Editor, PASSWORD).await.unwrap();
    let (s, ok) = t.post(None, "/v1/sessions", json!({"email": "ana@x.co", "password": PASSWORD, "device": "pc"})).await;
    assert_eq!(s, 200);
    assert_eq!(ok["user"]["name"], "Ana");
    assert!(ok["token"].as_str().unwrap().len() >= 40);

    let sentence = "The email or the password is not right.";
    let (s, wrong) = t.post(None, "/v1/sessions", json!({"email": "ana@x.co", "password": "not it at all", "device": ""})).await;
    assert_eq!(s, 401);
    assert_eq!(wrong["error"]["code"], "bad_credentials");
    assert_eq!(wrong["error"]["message"], sentence);
    let (s, unknown) = t.post(None, "/v1/sessions", json!({"email": "nobody@x.co", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 401);
    assert_eq!(unknown, wrong, "an unknown email answers exactly like a wrong password");

    // a weak password is refused when an invite is accepted
    let link = admin::create_invite(&t.db, &t.state.cfg, "weak@x.co", Role::Editor, None).await.unwrap();
    let token = link.rsplit('/').next().unwrap();
    let (s, weak) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "W", "password": "short", "device": ""})).await;
    assert_eq!(s, 422);
    assert_eq!(weak["error"]["code"], "weak_password");
    assert_eq!(weak["error"]["message"], "Choose a password with at least 10 characters.");
    let (s, noname) = t.post(None, "/v1/invites/accept", json!({"token": token, "name": "  ", "password": PASSWORD, "device": ""})).await;
    assert_eq!((s, noname["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("name_empty")));
    assert_eq!(noname["error"]["message"], "Enter your name.");
    // neither refusal used the invite up
    assert_eq!(t.post(None, "/v1/invites/accept", json!({"token": token, "name": "W", "password": PASSWORD, "device": ""})).await.0, 200);

    // the wrong password above is try 1: nine more make ten, and the tenth locks
    for i in 0..9 {
        let (s, _) = t.post(None, "/v1/sessions", json!({"email": "ana@x.co", "password": format!("wrong {i} wrong"), "device": ""})).await;
        assert_eq!(s, if i < 8 { 401 } else { 429 }, "try {i}");
    }
    let (s, locked) = t.post(None, "/v1/sessions", json!({"email": "ana@x.co", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 429);
    assert_eq!(locked["error"]["code"], "locked");
    assert_eq!(locked["error"]["message"], "Too many tries. Wait 15 minutes and try again.");
    sqlx::query("UPDATE login_failures SET locked_until = now() - interval '1 second'").execute(&t.db).await.unwrap();
    assert_eq!(t.post(None, "/v1/sessions", json!({"email": "ana@x.co", "password": PASSWORD, "device": ""})).await.0, 200);
    let failed: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'sign_in_failed'").fetch_one(&t.db).await.unwrap();
    assert_eq!(failed, 11);
    let ins: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'sign_in'").fetch_one(&t.db).await.unwrap();
    assert_eq!(ins, 2);
}

#[tokio::test]
async fn the_lock_does_not_reveal_which_emails_exist() {
    let t = app().await;
    admin::create_user(&t.db, "real@x.co", "Real", Role::Editor, PASSWORD).await.unwrap();
    let mut seen = Vec::new();
    for email in ["real@x.co", "ghost@x.co"] {
        let mut statuses = Vec::new();
        for _ in 0..10 {
            statuses.push(t.post(None, "/v1/sessions", json!({"email": email, "password": "wrong wrong wrong", "device": ""})).await.0.as_u16());
        }
        // locked even for the right password; the unknown address has no right password but answers the same
        let (s, body) = t.post(None, "/v1/sessions", json!({"email": email, "password": PASSWORD, "device": ""})).await;
        assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("locked")), "{email}");
        seen.push(statuses);
    }
    assert_eq!(seen[0], seen[1], "the same answers on the way to the lock for a real and an unknown address");
    assert_eq!(*seen[0].last().unwrap(), 429);
    // the address is compared without regard to case
    let (s, _) = t.post(None, "/v1/sessions", json!({"email": "REAL@x.co", "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 429);
}

#[tokio::test]
async fn tokens_are_stored_hashed_and_end_on_sign_out() {
    let t = app().await;
    let u = t.editor("eve").await;
    let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT token_hash FROM sessions").fetch_all(&t.db).await.unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].len(), 32);
    assert_ne!(stored[0], u.token.as_bytes());
    assert!(!u.token.contains('='), "base64url without padding");
    assert_eq!(t.get(Some(&u.token), "/v1/me").await.0, 200);
    assert_eq!(t.call("DELETE", "/v1/sessions/current", Some(&u.token)).await.0, 204);
    let (s, body) = t.get(Some(&u.token), "/v1/me").await;
    assert_eq!(s, 401);
    assert_eq!(body["error"]["code"], "unauthorized");
    assert_eq!(body["error"]["message"], "Sign in again.");
    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_log ORDER BY id").fetch_all(&t.db).await.unwrap();
    assert_eq!(actions, ["sign_out"]);
}

#[tokio::test]
async fn every_route_needs_a_token_and_the_overview_needs_a_manager() {
    let t = app().await;
    let editor = t.editor("ed").await;
    let manager = t.user("mgr", Role::Manager).await;
    let guarded: Vec<_> = ROUTES.iter().filter(|r| r.2).collect();
    assert!(guarded.len() >= 3, "the table lists the guarded routes");
    for (method, path, _) in guarded {
        assert_eq!(t.call(method, &filled(path), None).await.0, 401, "{method} {path}");
        assert_eq!(t.call(method, &filled(path), Some("garbage")).await.0, 401, "{method} {path} with a garbage token");
    }
    let (s, body) = t.get(Some(&editor.token), "/v1/admin/overview").await;
    assert_eq!((s, body["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")));
    assert_eq!(body["error"]["message"], "You are not allowed to do that.");
    let (s, body) = t.get(Some(&manager.token), "/v1/admin/overview").await;
    assert_eq!(s, 200);
    let users = body["users"].as_array().unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[0], json!({"email": "ed@test.local", "queued": 0, "active": 0, "done": 0, "failed": 0, "disabled": false, "spent_day_usd": 0.0, "spent_month_usd": 0.0, "held_usd": 0.0, "limit_day_usd": null, "limit_month_usd": null}));
}

#[tokio::test]
async fn the_overview_counts_generations_by_state_group() {
    let t = app().await;
    let mgr = t.user("boss", Role::Manager).await;
    let ed = t.editor("worker").await;
    let project: Uuid = sqlx::query_scalar("INSERT INTO projects (name, created_by) VALUES ('p', $1) RETURNING id")
        .bind(ed.id)
        .fetch_one(&t.db)
        .await
        .unwrap();
    for state in [0i16, 0, 1, 5, 6, 7, 2, 2, 2, 3, 4] {
        sqlx::query(
            "INSERT INTO generations (short_id, client_key, user_id, project_id, model, mode, prompt, params, width, height,
               duration_ms, resolution, has_audio, state, created_at)
             VALUES ('g' || nextval('gen_short_seq'), $1, $2, $3, 'm', 'text', 'p', '{}', 720, 1280, 5000, 0, true, $4, now())",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(ed.id)
        .bind(project)
        .bind(state)
        .execute(&t.db)
        .await
        .unwrap();
    }
    let (_, body) = t.get(Some(&mgr.token), "/v1/admin/overview").await;
    let row = body["users"].as_array().unwrap().iter().find(|u| u["email"] == ed.email).unwrap();
    assert_eq!(*row, json!({"email": ed.email, "queued": 2, "active": 4, "done": 3, "failed": 2, "disabled": false, "spent_day_usd": 0.0, "spent_month_usd": 0.0, "held_usd": 0.0, "limit_day_usd": null, "limit_month_usd": null}));
}

#[tokio::test]
async fn a_session_unused_for_31_days_is_refused() {
    let t = app().await;
    let u = t.editor("old").await;
    assert_eq!(t.get(Some(&u.token), "/v1/me").await.0, 200);
    sqlx::query("UPDATE sessions SET last_seen_at = now() - interval '31 days'").execute(&t.db).await.unwrap();
    assert_eq!(t.get(Some(&u.token), "/v1/me").await.0, 401);
}

#[tokio::test]
async fn use_refreshes_last_seen_at_at_most_once_a_minute_and_a_disabled_user_is_refused() {
    let t = app().await;
    let u = t.editor("busy").await;
    sqlx::query("UPDATE sessions SET last_seen_at = now() - interval '5 days'").execute(&t.db).await.unwrap();
    assert_eq!(t.get(Some(&u.token), "/v1/me").await.0, 200);
    let age: f64 = sqlx::query_scalar("SELECT extract(epoch FROM now() - last_seen_at)::float8 FROM sessions").fetch_one(&t.db).await.unwrap();
    assert!(age < 60.0, "refreshed: {age}");
    sqlx::query("UPDATE sessions SET last_seen_at = now() - interval '30 seconds'").execute(&t.db).await.unwrap();
    assert_eq!(t.get(Some(&u.token), "/v1/me").await.0, 200);
    let age: f64 = sqlx::query_scalar("SELECT extract(epoch FROM now() - last_seen_at)::float8 FROM sessions").fetch_one(&t.db).await.unwrap();
    assert!(age >= 29.0, "not refreshed within a minute: {age}");
    sqlx::query("UPDATE users SET disabled = true").execute(&t.db).await.unwrap();
    assert_eq!(t.get(Some(&u.token), "/v1/me").await.0, 401);
}

#[tokio::test]
async fn passwords_and_tokens() {
    use takes_server::auth::{hash_password, new_token, verify_password};
    let hash = hash_password(PASSWORD).unwrap();
    assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{hash}");
    assert!(verify_password(&hash, PASSWORD));
    assert!(!verify_password(&hash, "another password"));
    assert!(!verify_password("not a hash", PASSWORD));
    assert_ne!(hash, hash_password(PASSWORD).unwrap(), "each hash has its own salt");
    assert_eq!(hash_password("123456789").unwrap_err().code, "weak_password");
    assert!(hash_password("1234567890").is_ok());
    let (a, ha) = new_token();
    let (b, _) = new_token();
    assert_ne!(a, b);
    assert_eq!(ha.len(), 32);
    assert_eq!(a.len(), 43);
}

#[test]
fn the_admin_password_comes_from_the_variable_else_one_line() {
    use takes_server::cli::read_password;
    assert_eq!(read_password(Some("from env 12345".into()), &mut "ignored\n".as_bytes()).unwrap(), "from env 12345");
    assert_eq!(read_password(None, &mut "line pw 12345\r\nsecond\n".as_bytes()).unwrap(), "line pw 12345");
    assert_eq!(read_password(Some(String::new()), &mut "x y z 123456\n".as_bytes()).unwrap(), "x y z 123456");
    assert!(read_password(None, &mut "".as_bytes()).is_err());
}

#[tokio::test]
async fn the_admin_and_invite_commands_print_one_line_each() {
    use takes_server::cli::{run, AdminAction, Command};
    let t = app().await;
    let cfg = (*t.state.cfg).clone();
    let create = || Command::Admin { action: AdminAction::Create { email: "a@x.co".into(), name: "A".into() } };
    let line = run(create(), cfg.clone(), || Ok(PASSWORD.to_string())).await.unwrap();
    assert_eq!(line, "admin a@x.co created");
    let (s, body) = t.post(None, "/v1/sessions", json!({"email": "a@x.co", "password": PASSWORD, "device": "cli"})).await;
    assert_eq!((s, body["user"]["role"].as_str()), (StatusCode::OK, Some("admin")));
    let again = run(create(), cfg.clone(), || Ok(PASSWORD.to_string())).await.unwrap_err();
    assert_eq!(again, "Someone already has an account with that email.");
    let weak = run(Command::Admin { action: AdminAction::Create { email: "b@x.co".into(), name: "B".into() } }, cfg.clone(), || Ok("short".into())).await.unwrap_err();
    assert_eq!(weak, "Choose a password with at least 10 characters.");
    let link = run(Command::Invite { email: "c@x.co".into(), role: Role::Manager, name: None }, cfg.clone(), || unreachable!()).await.unwrap();
    assert!(link.contains("/invite/") && !link.contains('\n'), "{link}");
    assert_eq!(run(Command::Migrate, cfg, || unreachable!()).await.unwrap(), "migrated");
}

#[tokio::test]
async fn parallel_guesses_cannot_beat_the_limit() {
    let t = app().await;
    admin::create_user(&t.db, "race@x.co", "Race", Role::Editor, PASSWORD).await.unwrap();
    for email in ["race@x.co", "nobody-race@x.co"] {
        let mut set = tokio::task::JoinSet::new();
        for i in 0..20 {
            let (http, base) = (t.http.clone(), t.base.clone());
            let body = json!({"email": email, "password": format!("wrong guess {i}"), "device": ""});
            set.spawn(async move {
                let res = http.post(format!("{base}/v1/sessions")).header("content-type", "application/json").body(body.to_string()).send().await.unwrap();
                let status = res.status().as_u16();
                (status, serde_json::from_slice::<Value>(&res.bytes().await.unwrap()).unwrap()["error"]["code"].as_str().unwrap().to_string())
            });
        }
        let mut bad = 0;
        let mut locked = 0;
        while let Some(r) = set.join_next().await {
            match r.unwrap() {
                (401, code) => {
                    assert_eq!(code, "bad_credentials");
                    bad += 1;
                }
                (429, code) => {
                    assert_eq!(code, "locked");
                    locked += 1;
                }
                other => panic!("{other:?}"),
            }
        }
        assert!(bad <= 10, "{email}: {bad} wrong tries were verified");
        assert_eq!(bad + locked, 20);
        let (s, _) = t.post(None, "/v1/sessions", json!({"email": email, "password": PASSWORD, "device": ""})).await;
        assert_eq!(s, 429, "{email}: the right password is refused while locked");
    }
}

#[tokio::test]
async fn two_accepts_of_one_invite_at_once_make_one_user() {
    let t = app().await;
    let link = admin::create_invite(&t.db, &t.state.cfg, "twin@x.co", Role::Editor, None).await.unwrap();
    let token = link.rsplit('/').next().unwrap().to_string();
    let body = json!({"token": token, "name": "Twin", "password": PASSWORD, "device": ""});
    let (a, b) = tokio::join!(t.post(None, "/v1/invites/accept", body.clone()), t.post(None, "/v1/invites/accept", body));
    let mut statuses = [a.0.as_u16(), b.0.as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 410]);
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email = 'twin@x.co'").fetch_one(&t.db).await.unwrap();
    assert_eq!(users, 1);
}

#[tokio::test]
async fn old_failure_rows_are_swept_and_the_log_never_holds_the_typed_email() {
    let t = app().await;
    sqlx::query("INSERT INTO login_failures (email, failures, last_failed_at) VALUES ('old@x.co', 3, now() - interval '2 days')")
        .execute(&t.db)
        .await
        .unwrap();
    let typed = "my-secret-typed-here@x.co";
    let (s, _) = t.post(None, "/v1/sessions", json!({"email": typed, "password": PASSWORD, "device": ""})).await;
    assert_eq!(s, 401);
    let old: i64 = sqlx::query_scalar("SELECT count(*) FROM login_failures WHERE email = 'old@x.co'").fetch_one(&t.db).await.unwrap();
    assert_eq!(old, 0, "rows idle for a day are deleted");
    let (subject, detail): (String, Value) = sqlx::query_as("SELECT subject, detail FROM audit_log WHERE action = 'sign_in_failed'").fetch_one(&t.db).await.unwrap();
    assert_eq!(subject.len(), 16);
    assert!(subject.bytes().all(|b| b.is_ascii_hexdigit()), "{subject}");
    assert!(!subject.contains("secret") && !detail.to_string().contains("secret"));
    assert_eq!(detail["account"], false);
    assert_eq!(t.state.argon.available_permits(), 4, "argon2 work is capped");
}
