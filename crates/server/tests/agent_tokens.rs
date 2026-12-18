//! Agent tokens (phase 5): made by a signed-in person for the command line Claude Code drives, shown once, kept as a
//! SHA-256 only, acting with the person's role read at every call, refused once revoked or once the person is switched
//! off, never able to make tokens, revoked by signing out with them, and everything they write is marked agent.

mod common;
#[path = "common/phase5.rs"]
mod phase5;

use std::time::Duration;

use base64::Engine;
use common::*;
use phase5::*;
use sha2::{Digest, Sha256};
use takes_server::admin;
use takes_server::auth::Role;
use uuid::Uuid;

async fn token_row(t: &TestApp, short: &str) -> (Uuid, Vec<u8>, String, Option<i64>, Option<i64>) {
    sqlx::query_as(
        "SELECT user_id, token_hash, name, (extract(epoch FROM last_used_at) * 1000)::bigint, (extract(epoch FROM revoked_at) * 1000)::bigint
           FROM agent_tokens WHERE short_id = $1",
    )
    .bind(short)
    .fetch_one(&t.db)
    .await
    .expect("the token's row")
}

async fn set_role(t: &TestApp, user: &TestUser, role: &str) {
    sqlx::query("UPDATE users SET role = $2 WHERE id = $1").bind(user.id).bind(role).execute(&t.db).await.unwrap();
}

/// The status of four calls with `token`: status, projects, the listing and a batch of one row.
async fn four_routes(t: &TestApp, token: &str, project: &str) -> Vec<StatusCode> {
    vec![
        t.get(Some(token), "/v1/status").await.0,
        t.get(Some(token), "/v1/projects").await.0,
        t.get(Some(token), "/v1/generations").await.0,
        send_batch(t, token, project, "after", &rows(1)).await.0,
    ]
}

#[tokio::test]
async fn new_ls_and_revoke() {
    let t = app().await;
    let a = t.editor("ann").await;

    // new: shown once, with its short id
    let (s, made) = t.post(Some(&a.token), "/v1/agent-tokens", json!({"name": "claude on desk"})).await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    assert_eq!((made["short"].as_str(), made["name"].as_str()), (Some("t10"), Some("claude on desk")), "{made}");
    let token = made["token"].as_str().expect("the token").to_string();
    assert_eq!(token.len(), 43, "32 bytes of base64url");
    assert!(made["id"].as_str().unwrap().parse::<Uuid>().is_ok() && made["created_at"].as_i64().unwrap() > 0, "{made}");
    // it works at once, as the person, marked as the agent
    let (s, me) = t.get(Some(&token), "/v1/status").await;
    assert_eq!(s, StatusCode::OK, "{me}");
    assert_eq!((me["email"].as_str(), me["role"].as_str(), me["actor"].as_str(), me["token"].as_str()), (Some(a.email.as_str()), Some("editor"), Some("agent"), Some("t10")));
    let (s, me) = t.get(Some(&token), "/v1/me").await;
    assert_eq!((s, me["id"].as_str()), (StatusCode::OK, Some(a.id.to_string().as_str())));

    // a second one; names are cleaned (trimmed, no control characters, at most 60 characters, "agent" when empty)
    let (_, second) = t.post(Some(&a.token), "/v1/agent-tokens", json!({"name": format!("  ci\tbot\n{}  ", "x".repeat(80))})).await;
    assert_eq!(second["short"].as_str(), Some("t11"));
    let name = second["name"].as_str().unwrap();
    assert!(name.starts_with("cibot") && name.chars().count() == 60 && !name.chars().any(char::is_control), "{name:?}");
    let (_, third) = t.post(Some(&a.token), "/v1/agent-tokens", json!({})).await;
    assert_eq!((third["short"].as_str(), third["name"].as_str()), (Some("t12"), Some("agent")));

    // ls: the caller's tokens, newest first, never the token itself; `current` marks the one making the call
    let (s, list) = t.get(Some(&token), "/v1/agent-tokens").await;
    assert_eq!(s, StatusCode::OK, "{list}");
    assert_eq!(list["total"].as_u64(), Some(3));
    let shorts: Vec<&str> = list["tokens"].as_array().unwrap().iter().map(|x| x["short"].as_str().unwrap()).collect();
    assert_eq!(shorts, ["t12", "t11", "t10"]);
    let current: Vec<bool> = list["tokens"].as_array().unwrap().iter().map(|x| x["current"].as_bool().unwrap()).collect();
    assert_eq!(current, [false, false, true]);
    for x in list["tokens"].as_array().unwrap() {
        assert!(x.get("token").is_none() && x["revoked_at"].is_null(), "{x}");
    }
    assert!(!list.to_string().contains(&token), "{list}");
    // the call above used t10: its last use is kept
    assert!(list["tokens"][2]["last_used_at"].as_i64().is_some(), "{list}");
    assert!(list["tokens"][0]["last_used_at"].is_null(), "{list}");
    // with the person's own sign-in none is current
    let (_, list) = t.get(Some(&a.token), "/v1/agent-tokens").await;
    assert!(list["tokens"].as_array().unwrap().iter().all(|x| x["current"] == json!(false)), "{list}");

    // revoke by short id (any case): it stops working at once; revoking again is fine
    let (s, _) = t.call("DELETE", "/v1/agent-tokens/T10", Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, e) = t.get(Some(&token), "/v1/status").await;
    assert_eq!((s, code(&e)), (StatusCode::UNAUTHORIZED, "unauthorized"));
    let (s, _) = t.call("DELETE", "/v1/agent-tokens/t10", Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    // by its id
    let second_id = second["id"].as_str().unwrap();
    let (s, _) = t.call("DELETE", &format!("/v1/agent-tokens/{second_id}"), Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, list) = t.get(Some(&a.token), "/v1/agent-tokens").await;
    let revoked: Vec<bool> = list["tokens"].as_array().unwrap().iter().map(|x| x["revoked_at"].as_i64().is_some()).collect();
    assert_eq!(revoked, [false, true, true], "{list}");
    // one audit line per real revoke
    let n = count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'agent_token_revoked'").await;
    assert_eq!(n, 2);

    // someone else's token is the same 404 as none, for an editor and a manager; an admin may revoke anyone's
    let b = t.editor("bo").await;
    let m = t.user("mia", Role::Manager).await;
    let boss = t.user("ada", Role::Admin).await;
    let third_short = third["short"].as_str().unwrap();
    for who in [&b, &m] {
        let (s, e) = t.call("DELETE", &format!("/v1/agent-tokens/{third_short}"), Some(&who.token)).await;
        assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"));
    }
    let (s, _) = t.call("DELETE", "/v1/agent-tokens/t99", Some(&a.token)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, bo_list) = t.get(Some(&b.token), "/v1/agent-tokens").await;
    assert_eq!((bo_list["total"].as_u64(), bo_list["tokens"].clone()), (Some(0), json!([])));
    let (s, _) = t.call("DELETE", &format!("/v1/agent-tokens/{third_short}"), Some(&boss.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let third_token = third["token"].as_str().unwrap();
    let (s, _) = t.get(Some(third_token), "/v1/status").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // no sign-in, no token
    let (s, _) = t.post(None, "/v1/agent-tokens", json!({})).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = t.get(None, "/v1/agent-tokens").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn at_most_twenty_live_tokens_a_person() {
    let t = app().await;
    let a = t.editor("ann").await;
    let mut first = None;
    for _ in 0..20 {
        let (_, short) = agent_token(&t, &a).await;
        first.get_or_insert(short);
    }
    let (s, e) = t.post(Some(&a.token), "/v1/agent-tokens", json!({})).await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, "too_many_tokens"));
    assert!(e["error"]["message"].as_str().unwrap().contains("takes agent-token revoke"), "{e}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM agent_tokens").await, 20);
    // revoking one makes room
    let (s, _) = t.call("DELETE", &format!("/v1/agent-tokens/{}", first.unwrap()), Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = t.post(Some(&a.token), "/v1/agent-tokens", json!({})).await;
    assert_eq!(s, StatusCode::CREATED);
}

#[tokio::test]
async fn only_the_sha256_is_stored() {
    let t = app().await;
    let a = t.editor("ann").await;
    let (token, short) = agent_token(&t, &a).await;
    // use it, so every place a call can write (last use, audit lines, a project) has had its chance
    let (s, _) = t.post(Some(&token), "/v1/projects", json!({"name": "By the agent"})).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = t.get(Some(&token), "/v1/agent-tokens").await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = t.call("DELETE", &format!("/v1/agent-tokens/{short}"), Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&token).expect("base64url");
    assert_eq!(raw.len(), 32);
    let (_, hash, _, _, _) = token_row(&t, &short).await;
    assert_eq!(hash, Sha256::digest(&raw).to_vec(), "the stored hash is the SHA-256 of the token's bytes");

    // no cell of any table holds the token, its bytes, or anything but the hash
    let raw_hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let text_hex: String = token.bytes().map(|b| format!("{b:02x}")).collect();
    let tables: Vec<String> = sqlx::query_scalar("SELECT tablename::text FROM pg_tables WHERE schemaname = 'public'").fetch_all(&t.db).await.unwrap();
    assert!(tables.iter().any(|x| x == "agent_tokens") && tables.iter().any(|x| x == "audit_log"), "{tables:?}");
    for table in &tables {
        let cells: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT to_jsonb(x)::text FROM \"{table}\" x"))).fetch_all(&t.db).await.unwrap();
        for c in cells {
            assert!(!c.contains(&token), "{table} holds the token");
            assert!(!c.to_ascii_lowercase().contains(&raw_hex), "{table} holds the token's bytes");
            assert!(!c.to_ascii_lowercase().contains(&text_hex), "{table} holds the token's text as bytes");
        }
    }
}

#[tokio::test]
async fn the_role_is_the_persons_at_each_call() {
    let t = app().await;
    let a = t.editor("ann").await;
    let (token, _) = agent_token(&t, &a).await;

    // an editor's agent: no cost report, no money on the status
    let (s, e) = t.get(Some(&token), "/v1/admin/cost").await;
    assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "forbidden"));
    let (_, st) = t.get(Some(&token), "/v1/status").await;
    assert_eq!(st["role"].as_str(), Some("editor"));
    assert_no_money(&st);

    // made a manager: the same token is a manager's at its next call
    set_role(&t, &a, "manager").await;
    let (s, v) = t.get(Some(&token), "/v1/admin/cost").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, st) = t.get(Some(&token), "/v1/status").await;
    assert_eq!(st["role"].as_str(), Some("manager"));
    assert!(st["today_usd"].is_number() && st["month_usd"].is_number() && st["held_usd"].is_number(), "{st}");

    // and back: never more than the person
    set_role(&t, &a, "editor").await;
    let (s, _) = t.get(Some(&token), "/v1/admin/cost").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, st) = t.get(Some(&token), "/v1/status").await;
    assert_eq!(st["role"].as_str(), Some("editor"));
    assert_no_money(&st);
}

#[tokio::test]
async fn refused_once_revoked_or_once_the_person_is_switched_off() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;

    // revoked
    let (token, short) = agent_token(&t, &a).await;
    assert_eq!(four_routes(&t, &token, &p).await, [StatusCode::OK, StatusCode::OK, StatusCode::OK, StatusCode::CREATED]);
    let (s, _) = t.call("DELETE", &format!("/v1/agent-tokens/{short}"), Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(four_routes(&t, &token, &p).await, [StatusCode::UNAUTHORIZED; 4]);

    // the person switched off by the flag alone: refused while it is set (the token itself was not revoked)
    let (token, short) = agent_token(&t, &a).await;
    sqlx::query("UPDATE users SET disabled = true WHERE id = $1").bind(a.id).execute(&t.db).await.unwrap();
    assert_eq!(four_routes(&t, &token, &p).await, [StatusCode::UNAUTHORIZED; 4]);
    sqlx::query("UPDATE users SET disabled = false WHERE id = $1").bind(a.id).execute(&t.db).await.unwrap();
    assert_eq!(t.get(Some(&token), "/v1/status").await.0, StatusCode::OK);
    assert!(token_row(&t, &short).await.4.is_none());

    // switched off by a manager: every agent token is revoked, and switching back on does not bring them back
    admin::disable_user(&t.db, &a.email).await.unwrap();
    assert!(token_row(&t, &short).await.4.is_some(), "disable_user revokes the person's agent tokens");
    assert_eq!(four_routes(&t, &token, &p).await, [StatusCode::UNAUTHORIZED; 4]);
    admin::enable_user(&t.db, &a.email).await.unwrap();
    assert_eq!(four_routes(&t, &token, &p).await, [StatusCode::UNAUTHORIZED; 4]);
    // nothing was written by the refused calls: the one batch row is the first token's
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 1);
}

#[tokio::test]
async fn an_agent_token_cannot_make_tokens() {
    let t = app().await;
    let a = t.editor("ann").await;
    let (token, _) = agent_token(&t, &a).await;
    let (s, e) = t.post(Some(&token), "/v1/agent-tokens", json!({"name": "child"})).await;
    assert_eq!((s, code(&e)), (StatusCode::FORBIDDEN, "agent_cannot_make_tokens"));
    assert!(e["error"]["message"].as_str().unwrap().contains("takes login"), "the sentence says the fix: {e}");
    assert!(e.get("token").is_none() && e["error"].get("token").is_none(), "{e}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM agent_tokens").await, 1);
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'agent_token_created'").await, 1);
}

#[tokio::test]
async fn signing_out_with_one_revokes_it() {
    let t = app().await;
    let a = t.editor("ann").await;
    let (token, short) = agent_token(&t, &a).await;
    let (other, other_short) = agent_token(&t, &a).await;
    let (s, _) = t.call("DELETE", "/v1/sessions/current", Some(&token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(token_row(&t, &short).await.4.is_some(), "the token is revoked");
    assert_eq!(t.get(Some(&token), "/v1/status").await.0, StatusCode::UNAUTHORIZED);
    // the person's own sign-in and their other token are untouched
    assert_eq!(t.get(Some(&a.token), "/v1/status").await.0, StatusCode::OK);
    assert_eq!(t.get(Some(&other), "/v1/status").await.0, StatusCode::OK);
    assert!(token_row(&t, &other_short).await.4.is_none());
    let live: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL").bind(a.id).fetch_one(&t.db).await.unwrap();
    assert_eq!(live, 1);
    // the audit line is the agent's, and no sign-out of a session was written
    let lines: Vec<(Option<Uuid>, String, String, Value)> =
        sqlx::query_as("SELECT user_id, actor, subject, detail FROM audit_log WHERE action IN ('agent_token_revoked', 'sign_out')").fetch_all(&t.db).await.unwrap();
    assert_eq!(lines, [(Some(a.id), "agent".to_string(), short.clone(), json!({"agent_token": short}))]);
}

#[tokio::test]
async fn the_live_stream_takes_an_agent_token_and_ends_when_it_is_revoked() {
    let t = app().await;
    let a = t.editor("ann").await;
    let (token, short) = agent_token(&t, &a).await;
    let mut res = t.http.get(format!("{}/v1/stream", t.base)).header("authorization", format!("Bearer {token}")).send().await.expect("the stream opens");
    assert_eq!(res.status(), StatusCode::OK);
    let first = tokio::time::timeout(Duration::from_secs(10), res.chunk()).await.expect("a first event").expect("a chunk");
    assert!(first.is_some());
    let (s, _) = t.call("DELETE", &format!("/v1/agent-tokens/{short}"), Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let ended = tokio::time::timeout(Duration::from_secs(15), async { while let Ok(Some(_)) = res.chunk().await {} }).await;
    assert!(ended.is_ok(), "the stream ends after its agent token is revoked");
}

/// (user, actor, action, detail) of every audit line with `action`, oldest first.
async fn audit_of(t: &TestApp, action: &str) -> Vec<(Option<Uuid>, String, Value)> {
    sqlx::query_as("SELECT user_id, actor, detail FROM audit_log WHERE action = $1 ORDER BY id").bind(action).fetch_all(&t.db).await.unwrap()
}

#[tokio::test]
async fn what_an_agent_writes_is_marked_agent() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let (token, short) = agent_token(&t, &a).await;
    let agent = |extra: Value| {
        let mut d = extra;
        d["agent_token"] = json!(short);
        d
    };

    // projects: made, renamed, archived
    let (s, p) = t.post(Some(&token), "/v1/projects", json!({"name": "Agent work"})).await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let pid = p["id"].as_str().unwrap().to_string();
    let (s, _) = t.patch(Some(&token), &format!("/v1/projects/{pid}"), json!({"name": "Agent work 2"})).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = t.patch(Some(&token), &format!("/v1/projects/{pid}"), json!({"archived": true})).await;
    assert_eq!(s, StatusCode::OK);
    // a single request, a batch, and the cancels of both
    let body = json!({"client_key": "agent-key-1", "project_id": pid, "created_at": now_ms(), "model": "seedance-2.5", "mode": "text",
                      "prompt": "a cat", "params": {"duration": 5, "resolution": "480p"}, "refs": []});
    let (s, g) = t.post(Some(&token), "/v1/generations", body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let gid = g["id"].as_str().unwrap().to_string();
    let (s, b) = send_batch(&t, &token, &pid, "hooks", &rows(2)).await;
    assert_eq!(s, StatusCode::CREATED, "{b}");
    let (s, _) = t.post(Some(&token), &format!("/v1/generations/{}/cancel", g["short_id"].as_str().unwrap()), json!({})).await;
    assert_eq!(s, StatusCode::OK);
    let (s, c) = t.post(Some(&token), "/v1/batches/b10/cancel", json!({})).await;
    assert_eq!((s, c["cancelled"].as_u64()), (StatusCode::OK, Some(2)), "{c}");

    assert_eq!(audit_of(&t, "project_created").await, [(Some(a.id), "agent".to_string(), agent(json!({"name": "Agent work"})))]);
    assert_eq!(audit_of(&t, "project_renamed").await, [(Some(a.id), "agent".to_string(), agent(json!({"name": "Agent work 2"})))]);
    assert_eq!(audit_of(&t, "project_archived").await, [(Some(a.id), "agent".to_string(), agent(json!({"archived": true})))]);
    let submitted = audit_of(&t, "generation_submitted").await;
    assert_eq!(submitted.len(), 3);
    for (user, actor, detail) in &submitted {
        assert_eq!((user, actor.as_str(), &detail["agent_token"]), (&Some(a.id), "agent", &json!(short)), "{detail}");
    }
    assert_eq!(audit_of(&t, "batch_created").await, [(Some(a.id), "agent".to_string(), agent(json!({"name": "hooks", "project": "p10"})))]);
    let cancelled = audit_of(&t, "generation_cancelled").await;
    assert_eq!(cancelled.len(), 3);
    assert!(cancelled.iter().all(|(u, actor, d)| *u == Some(a.id) && actor == "agent" && d == &agent(json!({}))), "{cancelled:?}");
    assert_eq!(audit_of(&t, "batch_cancelled").await, [(Some(a.id), "agent".to_string(), agent(json!({"cancelled": 2})))]);
    // the rows themselves, the batch and the holds are the agent's too
    let actors: Vec<String> = sqlx::query_scalar("SELECT DISTINCT actor FROM generations").fetch_all(&t.db).await.unwrap();
    assert_eq!(actors, ["agent"]);
    assert_eq!(t.row(&gid).await["actor"], "agent");
    let batch_actor: String = sqlx::query_scalar("SELECT actor FROM batches").fetch_one(&t.db).await.unwrap();
    assert_eq!(batch_actor, "agent");
    let ledger: Vec<(String, String)> = sqlx::query_as("SELECT DISTINCT kind, actor FROM usage_ledger ORDER BY kind").fetch_all(&t.db).await.unwrap();
    assert_eq!(ledger, [("hold".to_string(), "agent".to_string()), ("release".to_string(), "agent".to_string())]);
    // the token's own revoke, made by the agent
    let (s, _) = t.call("DELETE", &format!("/v1/agent-tokens/{short}"), Some(&token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(audit_of(&t, "agent_token_revoked").await, [(Some(a.id), "agent".to_string(), agent(json!({})))]);

    // the same done by the person: marked human, without a token in the detail
    let (s, p2) = t.post(Some(&a.token), "/v1/projects", json!({"name": "Mine"})).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = send_batch(&t, &a.token, p2["id"].as_str().unwrap(), "hooks", &rows(1)).await;
    assert_eq!(s, StatusCode::CREATED);
    let created = audit_of(&t, "project_created").await;
    assert_eq!(created[1], (Some(a.id), "human".to_string(), json!({"name": "Mine"})));
    let made = audit_of(&t, "batch_created").await;
    assert_eq!(made[1], (Some(a.id), "human".to_string(), json!({"name": "hooks", "project": "p11"})));
    let last = audit_of(&t, "generation_submitted").await.pop().unwrap();
    assert_eq!((last.1.as_str(), last.2.get("agent_token")), ("human", None));
    let human_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM generations WHERE actor = 'human'").fetch_one(&t.db).await.unwrap();
    assert_eq!(human_rows, 1);
    // making the token was the person's own act
    let made_token = audit_of(&t, "agent_token_created").await;
    assert_eq!(made_token, [(Some(a.id), "human".to_string(), json!({"name": "claude"}))]);
}
