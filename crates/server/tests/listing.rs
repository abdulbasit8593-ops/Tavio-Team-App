//! What the command line reads (phase 5): the compact, paged listing of videos, one video by its short id or uuid,
//! each person's own work only, money for managers only (never a provider for anyone), projects with short ids, and
//! the status line.

mod common;
#[path = "common/phase5.rs"]
mod phase5;

use std::collections::HashSet;

use common::*;
use phase5::*;
use takes_core::types::Hash128;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_server::admin;
use takes_server::auth::Role;
use uuid::Uuid;

fn ok_batch((s, v): (StatusCode, Value)) -> Value {
    assert!(s == StatusCode::CREATED || s == StatusCode::OK, "{s} {v}");
    v
}

fn shorts(v: &Value) -> Vec<String> {
    v["rows"].as_array().unwrap_or_else(|| panic!("rows, got {v}")).iter().map(|r| r["short"].as_str().unwrap().to_string()).collect()
}

/// A manager's answer may carry money, but never a provider, a price or anything of the provider's.
fn assert_no_provider(v: &Value) {
    for key in all_keys(v) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "the key {key} contains {bad}: {v}");
        }
    }
    let text = v.to_string();
    assert!(!text.contains("revana") && !text.contains("standin"), "{v}");
}

/// Adds an output row of `kind` to a finished generation, as the processing step does.
async fn add_output(t: &TestApp, id: Uuid, kind: &str, seed: u8) -> String {
    let hash = Hash128([seed; 16]);
    sqlx::query(
        "INSERT INTO outputs (generation_id, kind, ord, hash, path, bytes, width, height, duration_ms)
         VALUES ($1, $2, 0, $3, $4, 1000, 720, 1280, 5000)",
    )
    .bind(id)
    .bind(kind)
    .bind(&hash.0[..])
    .bind(format!("{kind}/{}.bin", hash.to_hex()))
    .execute(&t.db)
    .await
    .unwrap();
    hash.to_hex()
}

#[tokio::test]
async fn the_listing_is_compact_and_paged() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "One").await;
    let q = t.project(&a, "Two").await;
    ok_batch(send_batch(&t, &a.token, &p, "hooks", &rows(7)).await);
    ok_batch(send_batch(&t, &a.token, &q, "other", &rows(2)).await);

    // a batch reads in the order it was sent, a page at a time
    let (s, v) = t.get(Some(&a.token), "/v1/generations?batch=b10&limit=3").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["total"].as_i64(), shorts(&v), v["next"].as_str()), (Some(7), vec!["g100".to_string(), "g101".into(), "g102".into()], Some("g102")));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?batch=b10&limit=3&after=g102").await;
    assert_eq!((shorts(&v), v["next"].as_str()), (vec!["g103".to_string(), "g104".into(), "g105".into()], Some("g105")));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?batch=B10&limit=3&after=G105").await;
    assert_eq!((v["total"].as_i64(), shorts(&v), v["next"].clone()), (Some(7), vec!["g106".to_string()], Value::Null));

    // without a batch: everything of the caller, newest first
    let (_, v) = t.get(Some(&a.token), "/v1/generations?limit=4").await;
    assert_eq!((v["total"].as_i64(), shorts(&v), v["next"].as_str()), (Some(9), vec!["g108".to_string(), "g107".into(), "g106".into(), "g105".into()], Some("g105")));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?limit=4&after=g105").await;
    assert_eq!((shorts(&v), v["next"].as_str()), (vec!["g104".to_string(), "g103".into(), "g102".into(), "g101".into()], Some("g101")));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?limit=4&after=g101").await;
    assert_eq!((shorts(&v), v["next"].clone()), (vec!["g100".to_string()], Value::Null));
    // the default page holds them all
    let (_, v) = t.get(Some(&a.token), "/v1/generations").await;
    assert_eq!((shorts(&v).len(), v["next"].clone()), (9, Value::Null));

    // compact: these fields and no more (no prompt, no settings, nothing of the provider)
    let (_, v) = t.get(Some(&a.token), "/v1/generations?batch=b10&limit=1").await;
    let r = &v["rows"][0];
    let fields: HashSet<String> = r.as_object().unwrap().keys().cloned().collect();
    let want: HashSet<String> = [
        "id", "short", "key", "batch", "project", "state", "progress", "model", "mode", "duration_s", "w", "h", "ratio", "resolution", "error_code",
        "error_reason", "proxy", "poster", "original", "created_at",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(fields, want, "{r}");
    assert_eq!(
        (r["short"].as_str(), r["key"].as_str(), r["batch"].as_str(), r["project"].as_str(), r["state"].as_str(), r["model"].as_str(), r["mode"].as_str()),
        (Some("g100"), Some("k1"), Some("b10"), Some("p10"), Some("queued"), Some("seedance-2.5"), Some("text"))
    );
    assert_eq!((r["duration_s"].as_i64(), r["w"].as_i64(), r["h"].as_i64(), r["ratio"].as_str(), r["resolution"].as_str()), (Some(5), Some(480), Some(854), Some("9:16"), Some("480p")));
    assert_eq!((r["proxy"].clone(), r["poster"].clone(), r["original"].as_bool(), r["error_code"].clone()), (Value::Null, Value::Null, Some(false), Value::Null));
    assert!(r["id"].as_str().unwrap().parse::<Uuid>().is_ok() && r["created_at"].as_i64().unwrap() > 0, "{r}");
    assert_no_money(&v);

    // what a finished and a failed row say
    let done = id_of(&t.db, "b10", "k2").await;
    finish_row(&t, done, 0.25).await;
    let proxy = add_output(&t, done, "proxy", 1).await;
    let poster = add_output(&t, done, "poster", 2).await;
    add_output(&t, done, "original", 3).await;
    fail_row(&t, id_of(&t.db, "b10", "k3").await, "provider_error").await;
    let (_, v) = t.get(Some(&a.token), "/v1/generations?batch=b10&limit=3").await;
    assert_eq!((v["rows"][1]["state"].as_str(), v["rows"][1]["proxy"].as_str(), v["rows"][1]["poster"].as_str(), v["rows"][1]["original"].as_bool()),
        (Some("done"), Some(proxy.as_str()), Some(poster.as_str()), Some(true)), "{v}");
    assert_eq!((v["rows"][2]["state"].as_str(), v["rows"][2]["error_code"].as_str(), v["rows"][2]["error_reason"].as_str()), (Some("failed"), Some("provider_error"), Some("error")));
    assert_no_money(&v);

    // filters: state (names, aliases, lists), key, project
    let (_, v) = t.get(Some(&a.token), "/v1/generations?state=failed").await;
    assert_eq!((v["total"].as_i64(), shorts(&v)), (Some(1), vec!["g102".to_string()]));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?batch=b10&state=fail,done").await;
    assert_eq!(shorts(&v), ["g101", "g102"]);
    let (_, v) = t.get(Some(&a.token), "/v1/generations?batch=b10&state=queued").await;
    assert_eq!(v["total"].as_i64(), Some(5));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?batch=b10&state=active").await;
    assert_eq!(v["total"].as_i64(), Some(5));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?key=k1").await;
    assert_eq!((v["total"].as_i64(), shorts(&v)), (Some(2), vec!["g107".to_string(), "g100".into()]));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?project=p11").await;
    assert_eq!(shorts(&v), ["g108", "g107"]);
    let (_, v) = t.get(Some(&a.token), &format!("/v1/generations?project={q}")).await;
    assert_eq!(v["total"].as_i64(), Some(2));
    let (_, v) = t.get(Some(&a.token), "/v1/generations?limit=0").await;
    assert_eq!(shorts(&v).len(), 1, "a page holds at least one row");
    for (query, status, code_) in [
        ("state=sideways", StatusCode::UNPROCESSABLE_ENTITY, "bad_state"),
        ("limit=lots", StatusCode::UNPROCESSABLE_ENTITY, "bad_request"),
        ("batch=b99", StatusCode::NOT_FOUND, "not_found"),
        ("project=p99", StatusCode::NOT_FOUND, "not_found"),
    ] {
        let (s, e) = t.get(Some(&a.token), &format!("/v1/generations?{query}")).await;
        assert_eq!((s, code(&e)), (status, code_), "{query}: {e}");
    }
    let (s, _) = t.get(None, "/v1/generations").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn one_video_by_its_short_id_or_its_uuid() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let (token, _) = agent_token(&t, &a).await;
    let p = t.project(&a, "One").await;
    ok_batch(send_batch(&t, &token, &p, "hooks", &rows(2)).await);
    let id = id_of(&t.db, "b10", "k1").await;
    for path in ["/v1/generations/g100".to_string(), "/v1/generations/G100".to_string(), format!("/v1/generations/{id}")] {
        let (s, v) = t.get(Some(&a.token), &path).await;
        assert_eq!(s, StatusCode::OK, "{path}: {v}");
        assert_eq!(
            (v["id"].as_str(), v["short_id"].as_str(), v["state_name"].as_str(), v["batch"].as_str(), v["key"].as_str(), v["actor"].as_str(), v["project"].as_str()),
            (Some(id.to_string().as_str()), Some("g100"), Some("queued"), Some("b10"), Some("k1"), Some("agent"), Some("p10")),
            "{path}"
        );
        assert_eq!((v["prompt"].as_str(), v["params"]["duration"].as_i64(), v["original"].as_bool()), (Some("shot 1"), Some(5), Some(false)));
        assert_no_money(&v);
    }
    // a request made without a batch has none
    let (_, g) = t.submit(&a, &p, "single").await;
    let (_, v) = t.get(Some(&a.token), &format!("/v1/generations/{}", g["short_id"].as_str().unwrap())).await;
    assert_eq!((v["batch"].clone(), v["key"].clone(), v["actor"].as_str()), (Value::Null, Value::Null, Some("human")), "{v}");
    // anyone else's, or none, is 404
    let b = t.editor("bo").await;
    for path in ["/v1/generations/g100".to_string(), format!("/v1/generations/{id}")] {
        let (s, e) = t.get(Some(&b.token), &path).await;
        assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"), "{path}");
    }
    for path in ["/v1/generations/g999", "/v1/generations/not-an-id"] {
        let (s, _) = t.get(Some(&a.token), path).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn an_editor_sees_only_their_own_videos() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let m = t.user("mia", Role::Manager).await;
    let p = t.project(&a, "Shared").await;
    for who in [&b, &m] {
        admin::add_member(&t.db, p.parse().unwrap(), &who.email).await.unwrap();
    }
    ok_batch(send_batch(&t, &a.token, &p, "ann's", &rows(3)).await);
    ok_batch(send_batch(&t, &b.token, &p, "bo's", &rows(2)).await);
    ok_batch(send_batch(&t, &m.token, &p, "mia's", &rows(1)).await);

    for (who, total, batch) in [(&a, 3, "b10"), (&b, 2, "b11"), (&m, 1, "b12")] {
        let (_, v) = t.get(Some(&who.token), "/v1/generations").await;
        assert_eq!(v["total"].as_i64(), Some(total), "{v}");
        assert!(v["rows"].as_array().unwrap().iter().all(|r| r["batch"] == batch), "{v}");
        let (_, v) = t.get(Some(&who.token), &format!("/v1/generations?project={p}")).await;
        assert_eq!(v["total"].as_i64(), Some(total), "the shared project shows only the caller's own videos: {v}");
    }
    // another's video, batch or cancel is the same 404 as none, also for a manager
    let anns = rows_of_batch(&t.db, "b10").await;
    for who in [&b, &m] {
        for path in [format!("/v1/generations/{}", anns[0].1), format!("/v1/generations/{}", anns[0].0), "/v1/batches/b10".to_string()] {
            let (s, e) = t.get(Some(&who.token), &path).await;
            assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"), "{path}");
        }
        let (s, _) = t.get(Some(&who.token), "/v1/generations?batch=b10").await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = t.post(Some(&who.token), &format!("/v1/generations/{}/cancel", anns[0].1), json!({})).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = t.post(Some(&who.token), "/v1/batches/b10/cancel", json!({})).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = t.post(Some(&who.token), "/v1/batches/b10/retry", json!({"failed": true})).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations WHERE state = 0").await, 6, "nothing of ann's was touched");
    // nothing of the others in an editor's answers
    let (_, v) = t.get(Some(&b.token), "/v1/generations").await;
    let text = v.to_string();
    assert!(!text.contains(&a.id.to_string()) && !text.contains(&a.email) && !text.contains("\"b10\""), "{text}");
}

#[tokio::test]
async fn money_only_for_managers_and_a_provider_for_nobody() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let m = t.user("mia", Role::Manager).await;
    let (a_agent, _) = agent_token(&t, &a).await;
    let (m_agent, _) = agent_token(&t, &m).await;
    let p = t.project(&a, "Editor's").await;
    let q = t.project(&m, "Manager's").await;

    // the editor (own sign-in and agent token): no estimate, no spend, no held amount anywhere
    for (n, token) in [&a.token, &a_agent].into_iter().enumerate() {
        let name = format!("ed{n}");
        let (_, dry) = dry_run(&t, token, &p, &name, &rows(2)).await;
        let made = ok_batch(send_batch(&t, token, &p, &name, &rows(2)).await);
        let b = made["batch"].as_str().unwrap().to_string();
        finish_row(&t, id_of(&t.db, &b, "k1").await, 0.30).await;
        fail_row(&t, id_of(&t.db, &b, "k2").await, "provider_error").await;
        let (_, retried) = t.post(Some(token), &format!("/v1/batches/{b}/retry"), json!({"failed": true})).await;
        let (_, got) = t.get(Some(token), &format!("/v1/batches/{b}")).await;
        let (_, status) = t.get(Some(token), "/v1/status").await;
        let (_, list) = t.get(Some(token), &format!("/v1/generations?batch={b}")).await;
        let (_, one) = t.get(Some(token), &format!("/v1/generations/{}", id_of(&t.db, &b, "k1").await)).await;
        let (_, projects) = t.get(Some(token), "/v1/projects").await;
        for v in [&dry, &made, &retried, &got, &status, &list, &one, &projects] {
            assert!(v.get("error").is_none(), "{v}");
            assert_no_money(v);
        }
    }

    // the manager (own sign-in and agent token): estimates and spending, still no provider
    for (n, token) in [&m.token, &m_agent].into_iter().enumerate() {
        let name = format!("mg{n}");
        let (_, dry) = dry_run(&t, token, &q, &name, &rows(2)).await;
        assert!(same_usd(dry["est_usd"].as_f64().unwrap(), 0.90), "{dry}");
        let made = ok_batch(send_batch(&t, token, &q, &name, &rows(2)).await);
        assert!(same_usd(made["est_usd"].as_f64().unwrap(), 0.90), "{made}");
        let again = ok_batch(send_batch(&t, token, &q, &name, &rows(2)).await);
        assert!(same_usd(again["est_usd"].as_f64().unwrap(), 0.0), "nothing new, nothing estimated: {again}");
        let b = made["batch"].as_str().unwrap().to_string();
        finish_row(&t, id_of(&t.db, &b, "k1").await, 0.30).await;
        fail_row(&t, id_of(&t.db, &b, "k2").await, "provider_error").await;
        let (_, retried) = t.post(Some(token), &format!("/v1/batches/{b}/retry"), json!({"failed": true})).await;
        assert!(same_usd(retried["est_usd"].as_f64().unwrap(), 0.45), "{retried}");
        let (_, got) = t.get(Some(token), &format!("/v1/batches/{b}")).await;
        assert!(same_usd(got["spent_usd"].as_f64().unwrap(), 0.30) && same_usd(got["held_usd"].as_f64().unwrap(), 0.0), "{got}");
        let (_, status) = t.get(Some(token), "/v1/status").await;
        assert!(status["today_usd"].is_number() && status["month_usd"].is_number() && status["held_usd"].is_number(), "{status}");
        for v in [&dry, &made, &retried, &got, &status] {
            assert_no_provider(v);
        }
        // the listing and one video carry no money for anyone
        let (_, list) = t.get(Some(token), &format!("/v1/generations?batch={b}")).await;
        let (_, one) = t.get(Some(token), &format!("/v1/generations/{}", id_of(&t.db, &b, "k1").await)).await;
        assert_no_money(&list);
        assert_no_money(&one);
    }
    // the team's figures on a manager's status: 4 settles of 0.30, and the 4 retried rows still held (4 x 0.45)
    let (_, status) = t.get(Some(&m.token), "/v1/status").await;
    assert!(same_usd(status["today_usd"].as_f64().unwrap(), 1.20) && same_usd(status["month_usd"].as_f64().unwrap(), 1.20), "{status}");
    assert!(same_usd(status["held_usd"].as_f64().unwrap(), 1.80), "{status}");
}

#[tokio::test]
async fn projects_have_short_ids() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let one = t.project(&a, "One").await;
    let two = t.project(&a, "Two").await;
    let (s, v) = t.get(Some(&a.token), "/v1/projects").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["total"].as_i64(), Some(2));
    // none used yet: the newest first
    let list: Vec<(String, String, String)> = v["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["short"].as_str().unwrap().to_string(), x["name"].as_str().unwrap().to_string(), x["id"].as_str().unwrap().to_string()))
        .collect();
    assert_eq!(list, [("p11".to_string(), "Two".to_string(), two.clone()), ("p10".to_string(), "One".to_string(), one.clone())]);
    let first = &v["projects"][0];
    let fields: HashSet<String> = first.as_object().unwrap().keys().cloned().collect();
    assert_eq!(fields, ["id", "short", "name", "archived", "videos", "last_at"].iter().map(|s| s.to_string()).collect());
    assert_eq!((first["archived"].as_bool(), first["videos"].as_i64(), first["last_at"].clone()), (Some(false), Some(0), Value::Null));

    // the one used last comes first; the video count is the caller's own
    admin::add_member(&t.db, one.parse().unwrap(), &b.email).await.unwrap();
    ok_batch(send_batch(&t, &a.token, &one, "x", &rows(1)).await);
    ok_batch(send_batch(&t, &b.token, "p10", "y", &rows(2)).await);
    let (_, v) = t.get(Some(&a.token), "/v1/projects").await;
    assert_eq!((v["projects"][0]["short"].as_str(), v["projects"][0]["videos"].as_i64()), (Some("p10"), Some(1)), "{v}");
    assert!(v["projects"][0]["last_at"].as_i64().is_some());
    let (_, v) = t.get(Some(&b.token), "/v1/projects").await;
    assert_eq!((v["total"].as_i64(), v["projects"][0]["short"].as_str(), v["projects"][0]["videos"].as_i64()), (Some(1), Some("p10"), Some(2)), "{v}");
    // archiving is the caller's own
    let (s, _) = t.patch(Some(&a.token), &format!("/v1/projects/{one}"), json!({"archived": true})).await;
    assert_eq!(s, StatusCode::OK);
    let (_, v) = t.get(Some(&a.token), "/v1/projects").await;
    let archived: Vec<(String, bool)> = v["projects"].as_array().unwrap().iter().map(|x| (x["short"].as_str().unwrap().to_string(), x["archived"].as_bool().unwrap())).collect();
    assert_eq!(archived, [("p10".to_string(), true), ("p11".to_string(), false)]);
    let (_, v) = t.get(Some(&b.token), "/v1/projects").await;
    assert_eq!(v["projects"][0]["archived"].as_bool(), Some(false));
    let (s, _) = t.get(None, "/v1/projects").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn projects_made_before_the_command_line_get_short_ids_too() {
    // the migrations before 0015: 0001, 0002, 0003, 0004, 0005 and 0010
    let (db, url) = test_db_until(6).await;
    let has_column: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name = 'projects' AND column_name = 'short_id')")
            .fetch_one(&db)
            .await
            .unwrap();
    let user: Uuid = sqlx::query_scalar("INSERT INTO users (email, name, role) VALUES ('old@test.local', 'old', 'editor') RETURNING id").fetch_one(&db).await.unwrap();
    for name in ["Old one", "Old two"] {
        sqlx::query("INSERT INTO projects (name, created_by) VALUES ($1, $2)").bind(name).bind(user).execute(&db).await.unwrap();
    }
    db.close().await;
    let db = takes_server::connect(&url).await.expect("the rest of the migrations run");
    let old: Vec<String> = sqlx::query_scalar("SELECT short_id FROM projects ORDER BY short_id").fetch_all(&db).await.unwrap();
    let new: String = sqlx::query_scalar("INSERT INTO projects (name, created_by) VALUES ('New', $1) RETURNING short_id").bind(user).fetch_one(&db).await.unwrap();
    db.close().await;
    drop_db(&url).await;
    assert!(!has_column, "the helper stops before 0015");
    assert_eq!(old, ["p10", "p11"]);
    assert_eq!(new, "p12");
}

#[tokio::test]
async fn the_status_line() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let m = t.user("mia", Role::Manager).await;
    let p = t.project(&a, "One").await;
    let (s, v) = t.get(Some(&a.token), "/v1/status").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v, json!({"user": "ann", "email": a.email, "role": "editor", "actor": "human", "queued": 0, "running": 0}));

    ok_batch(send_batch(&t, &a.token, &p, "x", &rows(4)).await);
    let q = t.project(&b, "Bo's").await;
    ok_batch(send_batch(&t, &b.token, &q, "y", &rows(2)).await);
    assert!(mark_sent(&t, id_of(&t.db, "b10", "k1").await).await);
    finish_row(&t, id_of(&t.db, "b10", "k2").await, 0.30).await;
    fail_row(&t, id_of(&t.db, "b10", "k3").await, "timeout").await;
    // only the caller's own videos are counted: one queued, one being sent (running)
    let (_, v) = t.get(Some(&a.token), "/v1/status").await;
    assert_eq!((v["queued"].as_i64(), v["running"].as_i64()), (Some(1), Some(1)), "{v}");
    assert_no_money(&v);
    // through an agent token: marked so, with the token's short id
    let (token, short) = agent_token(&t, &a).await;
    let (_, v) = t.get(Some(&token), "/v1/status").await;
    assert_eq!((v["actor"].as_str(), v["token"].as_str(), v["queued"].as_i64()), (Some("agent"), Some(short.as_str()), Some(1)), "{v}");
    assert_no_money(&v);
    // a manager sees the team's figures: settled today and this month, and every open hold (ann's two, bo's two)
    let (_, v) = t.get(Some(&m.token), "/v1/status").await;
    assert_eq!((v["role"].as_str(), v["queued"].as_i64(), v["running"].as_i64()), (Some("manager"), Some(0), Some(0)), "{v}");
    assert!(same_usd(v["today_usd"].as_f64().unwrap(), 0.30) && same_usd(v["month_usd"].as_f64().unwrap(), 0.30), "{v}");
    assert!(same_usd(v["held_usd"].as_f64().unwrap(), 4.0 * 0.45), "{v}");
    let (s, _) = t.get(None, "/v1/status").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}
