//! Batches (phase 5): one manifest sent by the command line. Rows are marked with the caller's actor, their batch and
//! their row key; a dry run writes nothing; at most 500 rows and 32 MB a call; the same manifest sent twice never spends
//! twice; a batch is per person, project and name; counts by state; cancel takes queued rows only; retrying failed rows
//! makes one child batch; every ledger row carries the actor.

mod common;
#[path = "common/phase5.rs"]
mod phase5;

use std::collections::HashMap;
use std::time::Duration;

use common::*;
use phase5::*;
use takes_server::admin;
use takes_server::auth::Role;
use takes_server::budgets::{Period, Scope};
use takes_server::http::batches::row_client_key;
use takes_server::queue;
use uuid::Uuid;

fn ok_batch((s, v): (StatusCode, Value)) -> Value {
    assert!(s == StatusCode::CREATED || s == StatusCode::OK, "{s} {v}");
    v
}

fn pid(p: &str) -> Uuid {
    p.parse().expect("a project id")
}

/// Holds per generation: every generation of the server has exactly one.
async fn holds_per_generation(t: &TestApp) -> Vec<i64> {
    sqlx::query_scalar("SELECT count(l.id) FROM generations g LEFT JOIN usage_ledger l ON l.generation_id = g.id AND l.kind = 'hold' GROUP BY g.id")
        .fetch_all(&t.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn create_writes_rows_marked_with_the_actor_the_batch_and_the_row_key() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let (token, _) = agent_token(&t, &a).await;
    let p = t.project(&a, "Drops").await;
    let start = t.upload_ref(&token, &png(72, 128), "png").await;
    let image = t.upload_ref(&token, &png(80, 80), "png").await;
    let source = t.upload_ref(&token, &tiny_mp4_bytes(5, 320, 568, false).await, "mp4").await;
    let short = |s: &str| json!({"duration": 5, "resolution": "480p", "aspect_ratio": s});
    let rows = vec![
        row("B012-a", "The dog lies down."),
        json!({"key": "B013-a", "prompt": "Push in.", "params": {"duration": 5}, "refs": [{"role": "start", "hash": start, "name": "B013.png"}]}),
        json!({"key": "B014-a", "prompt": "The woman in @Image1 smiles.", "params": short("9:16"), "refs": [{"role": "image", "hash": image, "name": "woman.png"}]}),
        json!({"key": "B015-a", "prompt": "Make it night.", "params": {}, "refs": [{"role": "source", "hash": source, "name": "day.mp4"}]}),
        // a mode said outright wins over the files
        json!({"key": "B016-a", "prompt": "A woman, @Image1.", "mode": "refs", "params": short("1:1"), "refs": [{"role": "image", "hash": image, "name": "woman.png"}]}),
    ];
    // by the project's short id
    let v = ok_batch(send_batch(&t, &token, "P10", "hooks-v1", &rows).await);
    assert_eq!(
        (v["batch"].as_str(), v["name"].as_str(), v["project"].as_str(), v["dry_run"].as_bool()),
        (Some("b10"), Some("hooks-v1"), Some("p10"), Some(false)),
        "{v}"
    );
    assert_eq!((v["n"].as_u64(), v["ok"].as_u64(), v["new"].as_u64(), v["rejected"].clone()), (Some(5), Some(5), Some(5), json!([])), "{v}");
    assert_no_money(&v);

    let (bid, name, project, user, actor, parent): (Uuid, String, Uuid, Uuid, String, Option<Uuid>) =
        sqlx::query_as("SELECT id, name, project_id, user_id, actor, parent_id FROM batches").fetch_one(&t.db).await.unwrap();
    assert_eq!((name.as_str(), project, user, actor.as_str(), parent), ("hooks-v1", pid(&p), a.id, "agent", None));
    assert_eq!(v["id"].as_str(), Some(bid.to_string().as_str()));
    let gens: Vec<(String, Option<String>, String, String, Option<Uuid>, String)> =
        sqlx::query_as("SELECT short_id, row_key, client_key, actor, batch_id, mode FROM generations ORDER BY short_id").fetch_all(&t.db).await.unwrap();
    let want: Vec<(String, Option<String>, String, String, Option<Uuid>, String)> = [
        ("g100", "B012-a", "text"),
        ("g101", "B013-a", "frames"),
        ("g102", "B014-a", "refs"),
        ("g103", "B015-a", "edit"),
        ("g104", "B016-a", "refs"),
    ]
    .iter()
    .map(|(g, k, mode)| (g.to_string(), Some(k.to_string()), row_client_key(a.id, pid(&p), "hooks-v1", k), "agent".to_string(), Some(bid), mode.to_string()))
    .collect();
    assert_eq!(gens, want);
    for (_, _, key, _, _, _) in &gens {
        assert!(key.starts_with("batch:") && key.len() == 38, "{key}");
    }
    // every row went through the single request's write: its references, its hold, its audit line
    assert_eq!(count(&t.db, "SELECT count(*) FROM generation_refs").await, 4);
    assert_eq!(holds_per_generation(&t).await, [1, 1, 1, 1, 1]);
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_submitted' AND actor = 'agent'").await, 5);

    // the project by its id works too; the batch name is cleaned
    let v = ok_batch(send_batch(&t, &token, &p, "  second  ", &rows[..1]).await);
    assert_eq!((v["batch"].as_str(), v["name"].as_str()), (Some("b11"), Some("second")));

    // what is not a batch
    let b = t.editor("bo").await;
    for (who, project, name, rows, status, code_) in [
        (&token, "p10", "", rows.clone(), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (&token, "p10", &"n".repeat(121)[..], rows.clone(), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (&token, "p10", "tab\there", rows.clone(), StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        (&token, "p10", "empty", vec![], StatusCode::UNPROCESSABLE_ENTITY, "no_rows"),
        (&token, "p99", "x", rows.clone(), StatusCode::NOT_FOUND, "not_found"),
        (&b.token, "p10", "x", rows.clone(), StatusCode::FORBIDDEN, "not_member"),
    ] {
        let (s, e) = send_batch(&t, who, project, name, &rows).await;
        assert_eq!((s, code(&e)), (status, code_), "{name}: {e}");
    }
    let (s, _) = send_batch(&t, "not-a-token", "p10", "x", &rows).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(count(&t.db, "SELECT count(*) FROM batches").await, 2);
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 6);
}

#[tokio::test]
async fn a_refused_row_is_reported_with_its_key_and_the_others_are_taken() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    let start = t.upload_ref(&a.token, &png(72, 128), "png").await;
    let image = t.upload_ref(&a.token, &png(80, 80), "png").await;
    let rows = vec![
        row("ok-1", "fine"),
        row("ok-1", "the same key again"),
        row("", "no key"),
        row(&"k".repeat(65), "a key too long"),
        row("tab\tkey", "a key with a tab"),
        row("empty", "   "),
        json!({"key": "big", "prompt": "x", "params": {"resolution": "4k"}}),
        json!({"key": "gone", "prompt": "x", "params": {}, "refs": [{"role": "image", "hash": "0".repeat(32), "name": "gone.png"}]}),
        json!({"key": "mixed", "prompt": "x", "params": {}, "refs": [{"role": "start", "hash": start, "name": "s.png"}, {"role": "image", "hash": image, "name": "i.png"}]}),
        json!({"key": "mention", "prompt": "@Image3 walks", "params": {}, "refs": [{"role": "image", "hash": image, "name": "i.png"}]}),
        json!({"key": "end-only", "prompt": "x", "params": {}, "refs": [{"role": "end", "hash": start, "name": "e.png"}]}),
        // a mode said outright is used, not the one the files suggest (refs)
        json!({"key": "wrong-mode", "prompt": "x", "mode": "edit", "params": {}, "refs": [{"role": "image", "hash": image, "name": "i.png"}]}),
        row("ok-2", "fine too"),
    ];
    let v = ok_batch(send_batch(&t, &a.token, &p, "mixed bag", &rows).await);
    assert_eq!((v["n"].as_u64(), v["ok"].as_u64(), v["new"].as_u64()), (Some(13), Some(2), Some(2)), "{v}");
    let refused: Vec<(String, String)> =
        v["rejected"].as_array().unwrap().iter().map(|r| (r["key"].as_str().unwrap().to_string(), r["code"].as_str().unwrap().to_string())).collect();
    let want: Vec<(String, String)> = [
        ("ok-1", "dup_key"),
        ("", "bad_key"),
        (&"k".repeat(65)[..], "bad_key"),
        ("tab\tkey", "bad_key"),
        ("empty", "prompt_empty"),
        ("big", "bad_value"),
        ("gone", "refs_missing"),
        ("mixed", "mixed_inputs"),
        ("mention", "bad_mention"),
        ("end-only", "start_missing"),
        ("wrong-mode", "source_missing"),
    ]
    .iter()
    .map(|(k, c)| (k.to_string(), c.to_string()))
    .collect();
    assert_eq!(refused, want, "{v}");
    for r in v["rejected"].as_array().unwrap() {
        assert!(!r["message"].as_str().unwrap().is_empty(), "every refusal has its sentence: {r}");
    }
    // the missing file names its hash, so the command line can put it on the server
    let gone = v["rejected"].as_array().unwrap().iter().find(|r| r["key"] == "gone").unwrap();
    assert_eq!(gone["hashes"], json!(["0".repeat(32)]));
    let keys: Vec<String> = sqlx::query_scalar("SELECT row_key FROM generations ORDER BY short_id").fetch_all(&t.db).await.unwrap();
    assert_eq!(keys, ["ok-1", "ok-2"]);
    assert_eq!(count(&t.db, "SELECT count(*) FROM usage_ledger").await, 2);
}

#[tokio::test]
async fn at_most_500_rows_and_a_body_of_at_most_32_mb() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    let many = |n: usize| -> Vec<Value> { (0..n).map(|i| row(&format!("r{i}"), "a cat")).collect() };

    let (s, e) = send_batch(&t, &a.token, &p, "too many", &many(501)).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "too_many_rows"), "{e}");
    assert!(e["error"]["message"].as_str().unwrap().contains("500"), "{e}");
    let (s, v) = dry_run(&t, &a.token, &p, "just enough", &many(500)).await;
    assert_eq!((s, v["n"].as_u64(), v["ok"].as_u64()), (StatusCode::OK, Some(500), Some(500)), "{}", v["rejected"]);

    // a body above the usual 1 MB is taken here (120 rows of 17,000 characters: about 2 MB)...
    let long = "a slow push in on the jar ".repeat(654);
    assert!(long.len() > 17_000 && long.len() < 20_480);
    let big: Vec<Value> = (0..120).map(|i| row(&format!("long{i}"), &long)).collect();
    let body = json!({"project_id": p, "name": "long prompts", "rows": big, "dry_run": true});
    assert!(body.to_string().len() > 2_000_000 && body.to_string().len() > takes_server::http::JSON_LIMIT);
    let (s, v) = t.post(Some(&a.token), "/v1/batches", body).await;
    assert_eq!((s, v["ok"].as_u64()), (StatusCode::OK, Some(120)), "{}", v["rejected"]);
    // ...while every other route keeps the 1 MB limit
    let mut single = json!({"client_key": "k1", "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "text",
                            "prompt": "x", "params": {}, "refs": []});
    single["prompt"] = json!("p".repeat(1_100_000));
    let (s, _) = t.post(Some(&a.token), "/v1/generations", single).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);

    // above 32 MB is refused before anything is read into rows
    let huge = "h".repeat(17 * 1024 * 1024);
    let body = json!({"project_id": p, "name": "huge", "rows": [row("h1", &huge), row("h2", &huge)], "dry_run": true});
    assert!(body.to_string().len() > 32 * 1024 * 1024);
    let (s, _) = t.post(Some(&a.token), "/v1/batches", body).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(count(&t.db, "SELECT count(*) FROM batches").await, 0);
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 0);
}

#[tokio::test]
async fn a_dry_run_writes_nothing_and_checks_the_limits_row_after_row() {
    let t = ready_with(|c| c.max_active_per_user = 3).await;
    let a = t.editor("ann").await;
    let m = t.user("mia", Role::Manager).await;
    let p = t.project(&a, "Drops").await;
    let audit_before = count(&t.db, "SELECT count(*) FROM audit_log").await;

    // a batch not made yet: no batch in the answer, the rows before count against the active limit
    let (s, v) = dry_run(&t, &a.token, &p, "hooks", &rows(5)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!((v["batch"].clone(), v["dry_run"].as_bool(), v["n"].as_u64(), v["ok"].as_u64(), v["new"].as_u64()), (Value::Null, Some(true), Some(5), Some(3), Some(3)), "{v}");
    let codes: Vec<&str> = v["rejected"].as_array().unwrap().iter().map(|r| r["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["too_many_active", "too_many_active"]);
    assert_eq!(v["rejected"][0]["key"], "k4");
    assert_no_money(&v);
    for table in ["batches", "generations", "generation_refs", "usage_ledger"] {
        assert_eq!(count(&t.db, &format!("SELECT count(*) FROM {table}")).await, 0, "{table}");
    }
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log").await, audit_before);

    // rows already in the making count too; a batch that exists is named, its rows taken are ok but not new
    ok_batch(send_batch(&t, &a.token, &p, "hooks", &rows(1)).await);
    let (_, v) = dry_run(&t, &a.token, &p, "hooks", &rows(5)).await;
    assert_eq!((v["batch"].as_str(), v["ok"].as_u64(), v["new"].as_u64(), v["rejected"].as_array().unwrap().len()), (Some("b10"), Some(3), Some(2), 2), "{v}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 1);

    // the spending limits, with the estimate of the rows before: 2 x 0.45 fit under 1.00, the third does not
    let q = t.project(&m, "Money").await;
    admin::set_budget(&t.db, Scope::User, Some(&m.email), Period::Day, 1.0).await.unwrap();
    let (_, v) = dry_run(&t, &m.token, &q, "spend", &rows(3)).await;
    assert_eq!((v["ok"].as_u64(), v["rejected"][0]["key"].as_str(), v["rejected"][0]["code"].as_str()), (Some(2), Some("k3"), Some("over_limit")), "{v}");
    let sentence = v["rejected"][0]["message"].as_str().unwrap();
    assert!(!sentence.chars().any(|c| c.is_ascii_digit() || c == '$'), "no figure in a refusal: {sentence}");
    // a manager sees the estimate of what would be sent
    assert!(same_usd(v["est_usd"].as_f64().unwrap(), 0.90), "{v}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 1);
    assert_eq!(count(&t.db, "SELECT count(*) FROM usage_ledger").await, 1);
}

#[tokio::test]
async fn the_same_manifest_sent_twice_never_spends_twice() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let (token, _) = agent_token(&t, &a).await;
    let p = t.project(&a, "Drops").await;

    let (s1, v1) = send_batch(&t, &token, &p, "hooks", &rows(3)).await;
    let (s2, v2) = send_batch(&t, &token, &p, "hooks", &rows(3)).await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK), "{v1} {v2}");
    assert_eq!((v1["batch"].as_str(), v1["new"].as_u64()), (Some("b10"), Some(3)));
    assert_eq!((v2["batch"].as_str(), v2["ok"].as_u64(), v2["new"].as_u64(), v2["rejected"].clone()), (Some("b10"), Some(3), Some(0), json!([])), "{v2}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM batches").await, 1);
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 3);
    assert_eq!(holds_per_generation(&t).await, [1, 1, 1]);
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_submitted'").await, 3);
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'batch_created'").await, 1);

    // keys win: a row sent again with another prompt is the row already taken
    let mut changed = rows(3);
    changed[0]["prompt"] = json!("something else entirely");
    let v = ok_batch(send_batch(&t, &token, &p, "hooks", &changed).await);
    assert_eq!((v["ok"].as_u64(), v["new"].as_u64()), (Some(3), Some(0)));
    let prompt: String = sqlx::query_scalar("SELECT prompt FROM generations WHERE row_key = 'k1'").fetch_one(&t.db).await.unwrap();
    assert_eq!(prompt, "shot 1");

    // a row that failed or was cancelled is not sent again by sending the manifest again (retry does that)
    let b = "b10";
    fail_row(&t, id_of(&t.db, b, "k1").await, "provider_error").await;
    let (s, _) = t.post(Some(&token), &format!("/v1/generations/{}/cancel", rows_of_batch(&t.db, b).await[1].1), json!({})).await;
    assert_eq!(s, StatusCode::OK);
    let v = ok_batch(send_batch(&t, &token, &p, "hooks", &rows(3)).await);
    assert_eq!((v["ok"].as_u64(), v["new"].as_u64()), (Some(3), Some(0)), "{v}");

    // a manifest that grew: only the new row is new
    let v = ok_batch(send_batch(&t, &token, &p, "hooks", &rows(4)).await);
    assert_eq!((v["ok"].as_u64(), v["new"].as_u64()), (Some(4), Some(1)), "{v}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 4);
    assert_eq!(holds_per_generation(&t).await, [1, 1, 1, 1]);
    // the person's own sign-in sending the same manifest finds the same rows (the key is the person's, not the token's)
    let v = ok_batch(send_batch(&t, &a.token, &p, "hooks", &rows(4)).await);
    assert_eq!((v["batch"].as_str(), v["new"].as_u64()), (Some("b10"), Some(0)), "{v}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM usage_ledger WHERE kind = 'hold'").await, 4);
}

#[tokio::test]
async fn the_same_manifest_sent_four_times_at_once_spends_once() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    let r = rows(6);
    let (x1, x2, x3, x4) = tokio::join!(
        send_batch(&t, &a.token, &p, "hooks", &r),
        send_batch(&t, &a.token, &p, "hooks", &r),
        send_batch(&t, &a.token, &p, "hooks", &r),
        send_batch(&t, &a.token, &p, "hooks", &r)
    );
    let all = [x1, x2, x3, x4];
    for (s, v) in &all {
        assert!(*s == StatusCode::CREATED || *s == StatusCode::OK, "{s} {v}");
        assert_eq!((v["batch"].as_str(), v["ok"].as_u64(), v["rejected"].clone()), (Some("b10"), Some(6), json!([])), "{v}");
    }
    let new: u64 = all.iter().map(|(_, v)| v["new"].as_u64().unwrap()).sum();
    assert_eq!(new, 6, "{all:?}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM batches").await, 1);
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 6);
    assert_eq!(holds_per_generation(&t).await, [1; 6]);
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'batch_created'").await, 1);
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_submitted'").await, 6);
}

#[tokio::test]
async fn the_same_name_in_two_projects_makes_two_batches() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let p = t.project(&a, "One").await;
    let q = t.project(&a, "Two").await;
    let v1 = ok_batch(send_batch(&t, &a.token, &p, "shots", &rows(2)).await);
    let v2 = ok_batch(send_batch(&t, &a.token, &q, "shots", &rows(2)).await);
    assert_eq!((v1["batch"].as_str(), v1["project"].as_str(), v1["new"].as_u64()), (Some("b10"), Some("p10"), Some(2)));
    assert_eq!((v2["batch"].as_str(), v2["project"].as_str(), v2["new"].as_u64()), (Some("b11"), Some("p11"), Some(2)));
    // another member of the same project with the same name and keys: a batch of their own
    admin::add_member(&t.db, pid(&p), &b.email).await.unwrap();
    let v3 = ok_batch(send_batch(&t, &b.token, &p, "shots", &rows(2)).await);
    assert_eq!((v3["batch"].as_str(), v3["new"].as_u64()), (Some("b12"), Some(2)));
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations").await, 6);
    let keys: Vec<String> = sqlx::query_scalar("SELECT DISTINCT client_key FROM generations").fetch_all(&t.db).await.unwrap();
    assert_eq!(keys.len(), 6, "every row has its own request key");
    let owners: Vec<(String, Uuid)> = sqlx::query_as("SELECT short_id, user_id FROM batches ORDER BY short_id").fetch_all(&t.db).await.unwrap();
    assert_eq!(owners, [("b10".to_string(), a.id), ("b11".to_string(), a.id), ("b12".to_string(), b.id)]);
    // the name is matched exactly: another case is another batch
    let v4 = ok_batch(send_batch(&t, &a.token, &p, "Shots", &rows(1)).await);
    assert_eq!(v4["batch"].as_str(), Some("b13"));
}

#[tokio::test]
async fn get_returns_the_counts_by_state() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    ok_batch(send_batch(&t, &a.token, &p, "hooks", &rows(8)).await);
    let id = |k: &'static str| {
        let db = t.db.clone();
        async move { id_of(&db, "b10", k).await }
    };
    // k1 stays queued; k2 is being sent; k3 runs at the provider; k4 is done; k5, k6 failed one way, k7 another; k8 cancelled
    assert!(mark_sent(&t, id("k2").await).await);
    let c = claim_this(&t, id("k3").await).await;
    assert!(queue::save_task(&t.db, &c.lease(), "task-3", Duration::from_secs(60)).await.unwrap());
    finish_row(&t, id("k4").await, 0.30).await;
    fail_row(&t, id("k5").await, "provider_error").await;
    fail_row(&t, id("k6").await, "provider_error").await;
    fail_row(&t, id("k7").await, "content_policy").await;
    let (s, _) = t.post(Some(&a.token), &format!("/v1/generations/{}/cancel", id("k8").await), json!({})).await;
    assert_eq!(s, StatusCode::OK);

    let (s, v) = t.get(Some(&a.token), "/v1/batches/b10").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["batch"].as_str(), v["name"].as_str(), v["project"].as_str(), v["parent"].clone(), v["actor"].as_str()),
        (Some("b10"), Some("hooks"), Some("p10"), Value::Null, Some("human"))
    );
    let counts: Vec<i64> = ["n", "queued", "running", "done", "failed", "cancelled"].iter().map(|k| v[*k].as_i64().unwrap()).collect();
    assert_eq!(counts, [8, 1, 2, 1, 3, 1], "{v}");
    assert_eq!(v["failures"], json!([{"code": "provider_error", "n": 2}, {"code": "content_policy", "n": 1}]));
    assert!(v["created_at"].as_i64().unwrap() > 0);
    // an editor never sees what it spent or holds
    assert_no_money(&v);
    // the id or the short id in any case; anyone else's is the same 404 as none
    let bid = v["id"].as_str().unwrap().to_string();
    for path in [format!("/v1/batches/{bid}"), "/v1/batches/B10".to_string()] {
        let (s, w) = t.get(Some(&a.token), &path).await;
        assert_eq!((s, w["batch"].as_str()), (StatusCode::OK, Some("b10")), "{path}");
    }
    let m = t.user("mia", Role::Manager).await;
    for path in [format!("/v1/batches/{bid}"), "/v1/batches/b10".to_string(), "/v1/batches/b99".to_string()] {
        let (s, e) = t.get(Some(&m.token), &path).await;
        assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"), "{path}");
    }

    // a manager's own batch shows what it spent (settled) and still holds
    let q = t.project(&m, "Money").await;
    ok_batch(send_batch(&t, &m.token, &q, "spend", &rows(3)).await);
    finish_row(&t, id_of(&t.db, "b11", "k1").await, 0.30).await;
    fail_row(&t, id_of(&t.db, "b11", "k2").await, "provider_error").await;
    let (_, v) = t.get(Some(&m.token), "/v1/batches/b11").await;
    assert!(same_usd(v["spent_usd"].as_f64().unwrap(), 0.30) && same_usd(v["held_usd"].as_f64().unwrap(), 0.45), "{v}");
}

#[tokio::test]
async fn cancel_takes_queued_rows_only() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    ok_batch(send_batch(&t, &a.token, &p, "hooks", &rows(5)).await);
    let ids: HashMap<String, Uuid> = rows_of_batch(&t.db, "b10").await.into_iter().map(|(id, _, k)| (k, id)).collect();
    // k3 is being sent by a worker, k4 failed, k5 is done; k1 and k2 are queued
    assert!(mark_sent(&t, ids["k3"]).await);
    fail_row(&t, ids["k4"], "provider_error").await;
    finish_row(&t, ids["k5"], 0.25).await;

    let (s, v) = t.post(Some(&a.token), "/v1/batches/b10/cancel", json!({})).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v, json!({"batch": "b10", "cancelled": 2, "left": 1}));
    let state = |k: &str| {
        let id = ids[k].to_string();
        let t = &t;
        async move { t.row(&id).await }
    };
    for k in ["k1", "k2"] {
        let r = state(k).await;
        assert_eq!((r["state"].as_u64(), r["error_code"].as_str(), r["held_usd"].clone()), (Some(4), Some("cancelled"), Value::Null), "{r}");
        let released: Vec<(String, Value)> = sqlx::query_as("SELECT kind, detail FROM usage_ledger WHERE generation_id = $1 AND kind <> 'hold'").bind(ids[k]).fetch_all(&t.db).await.unwrap();
        assert_eq!(released, [("release".to_string(), json!({"why": "cancelled"}))]);
    }
    // the row being sent runs on, its hold still open; the others keep their state
    let r = state("k3").await;
    assert_eq!(r["state"].as_u64(), Some(5));
    assert!(r["held_usd"].as_f64().is_some(), "{r}");
    assert_eq!((state("k4").await["state"].as_u64(), state("k5").await["state"].as_u64()), (Some(3), Some(2)));
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'generation_cancelled'").await, 2);
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'batch_cancelled'").await, 1);

    // again: nothing more, and no new audit line
    let (_, v) = t.post(Some(&a.token), "/v1/batches/b10/cancel", json!({})).await;
    assert_eq!(v, json!({"batch": "b10", "cancelled": 0, "left": 1}));
    assert_eq!(count(&t.db, "SELECT count(*) FROM audit_log WHERE action = 'batch_cancelled'").await, 1);
    // anyone else's batch is the same 404 as none
    let b = t.editor("bo").await;
    let (s, e) = t.post(Some(&b.token), "/v1/batches/b10/cancel", json!({})).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"));
    assert_eq!(count(&t.db, "SELECT count(*) FROM generations WHERE state = 4").await, 2);
}

#[tokio::test]
async fn a_claimed_row_is_cancelled_before_it_is_sent_and_never_sent_after() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    ok_batch(send_batch(&t, &a.token, &p, "hooks", &rows(1)).await);
    let id = id_of(&t.db, "b10", "k1").await;
    // a worker holds the row and has not marked it as being sent yet: the cancel takes it (fast-mode decision 7bc6ddc)
    let c = claim_this(&t, id).await;
    let (_, v) = t.post(Some(&a.token), "/v1/batches/b10/cancel", json!({})).await;
    assert_eq!(v, json!({"batch": "b10", "cancelled": 1, "left": 0}));
    // the worker's next step changes nothing: it never sends it
    assert!(!queue::set_state(&t.db, &c.lease(), 5, 0).await.unwrap(), "the worker lost its lease to the cancel");
    let r = t.row(&id.to_string()).await;
    assert_eq!((r["state"].as_u64(), r["held_usd"].clone(), r["lease_token"].clone()), (Some(4), Value::Null, Value::Null), "{r}");
}

/// A worker claims queued rows one after another and marks each as being sent, until nothing queued is left to claim:
/// (row, whether the mark took).
async fn worker_marks_all(t: &TestApp) -> Vec<(Uuid, bool)> {
    let mut out = Vec::new();
    while let Some(c) = queue::claim(&t.db, &t.state.cfg).await.unwrap() {
        if c.state != 0 {
            queue::later(&t.db, &c.lease(), Duration::ZERO).await.unwrap();
            break;
        }
        let sent = queue::set_state(&t.db, &c.lease(), 5, 0).await.unwrap();
        if sent {
            // a worker sending it keeps its lease
            queue::renew(&t.db, &c.lease(), Duration::from_secs(3600)).await.unwrap();
        }
        out.push((c.id, sent));
        tokio::task::yield_now().await;
    }
    out
}

#[tokio::test]
async fn a_cancel_racing_a_worker_never_cancels_a_row_being_sent() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    for round in 0..3 {
        let name = format!("race {round}");
        let v = ok_batch(send_batch(&t, &a.token, &p, &name, &rows(12)).await);
        let batch = v["batch"].as_str().unwrap().to_string();
        let path = format!("/v1/batches/{batch}/cancel");
        let ((s, answer), marks) = tokio::join!(t.post(Some(&a.token), &path, json!({})), worker_marks_all(&t));
        assert_eq!(s, StatusCode::OK, "{answer}");
        let rows = rows_of_batch(&t.db, &batch).await;
        let mut cancelled = 0;
        let mut sending = 0;
        for (id, short, _) in &rows {
            let r = t.row(&id.to_string()).await;
            let marked = marks.iter().find(|(m, _)| m == id).map(|(_, took)| *took);
            let releases = count(&t.db, &format!("SELECT count(*) FROM usage_ledger WHERE generation_id = '{id}' AND kind = 'release'")).await;
            match r["state"].as_u64() {
                Some(4) => {
                    cancelled += 1;
                    assert_ne!(marked, Some(true), "{short} was cancelled after a worker marked it as being sent");
                    assert!(r["held_usd"].is_null() && releases == 1, "{r}");
                }
                Some(5) => {
                    sending += 1;
                    assert_eq!(marked, Some(true), "{short}");
                    assert!(r["held_usd"].as_f64().is_some() && releases == 0, "{r}");
                }
                other => panic!("{short} ended in state {other:?}: {r}"),
            }
        }
        assert_eq!((answer["cancelled"].as_i64(), answer["left"].as_i64()), (Some(cancelled), Some(sending)), "round {round}: {answer}");
    }
}

#[tokio::test]
async fn retrying_failed_rows_makes_one_child_batch() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let (token, _) = agent_token(&t, &a).await;
    let p = t.project(&a, "Drops").await;
    let start = t.upload_ref(&token, &png(72, 128), "png").await;
    let mut r = rows(4);
    r[0] = json!({"key": "k1", "prompt": "The dog lies down.", "params": {"duration": 5, "resolution": "480p"},
                  "refs": [{"role": "start", "hash": start, "name": "B012.png"}]});
    ok_batch(send_batch(&t, &token, &p, "hooks", &r).await);
    fail_row(&t, id_of(&t.db, "b10", "k1").await, "provider_error").await;
    fail_row(&t, id_of(&t.db, "b10", "k2").await, "timeout").await;

    let (s, v) = t.post(Some(&token), "/v1/batches/b10/retry", json!({"failed": true})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (v["batch"].as_str(), v["name"].as_str(), v["project"].as_str(), v["n"].as_u64(), v["ok"].as_u64(), v["new"].as_u64(), v["rejected"].clone()),
        (Some("b11"), Some("b10 retry"), Some("p10"), Some(2), Some(2), Some(2), json!([])),
        "{v}"
    );
    assert_no_money(&v);
    let (parent_of, actor): (Option<Uuid>, String) = sqlx::query_as("SELECT parent_id, actor FROM batches WHERE short_id = 'b11'").fetch_one(&t.db).await.unwrap();
    let b10: Uuid = sqlx::query_scalar("SELECT id FROM batches WHERE short_id = 'b10'").fetch_one(&t.db).await.unwrap();
    assert_eq!((parent_of, actor.as_str()), (Some(b10), "agent"));
    let (_, child) = t.get(Some(&token), "/v1/batches/b11").await;
    assert_eq!((child["parent"].as_str(), child["n"].as_i64(), child["queued"].as_i64()), (Some("b10"), Some(2), Some(2)), "{child}");
    // the same rows: keys, prompts, settings, references and mode
    let again: Vec<(String, String, String, Value, String)> = sqlx::query_as(
        "SELECT g.row_key, g.prompt, g.mode, g.params, g.client_key FROM generations g JOIN batches b ON b.id = g.batch_id
          WHERE b.short_id = 'b11' ORDER BY g.short_id",
    )
    .fetch_all(&t.db)
    .await
    .unwrap();
    let first: Vec<(String, String, String, Value)> = sqlx::query_as(
        "SELECT g.row_key, g.prompt, g.mode, g.params FROM generations g JOIN batches b ON b.id = g.batch_id
          WHERE b.short_id = 'b10' AND g.state = 3 ORDER BY g.short_id",
    )
    .fetch_all(&t.db)
    .await
    .unwrap();
    assert_eq!(again.iter().map(|x| (x.0.clone(), x.1.clone(), x.2.clone(), x.3.clone())).collect::<Vec<_>>(), first);
    assert_eq!(again[0].2, "frames");
    for x in &again {
        assert_eq!(x.4, row_client_key(a.id, pid(&p), "b10 retry", &x.0));
    }
    let refs: Vec<(String, String)> = sqlx::query_as(
        "SELECT r.role, r.name FROM generation_refs r JOIN generations g ON g.id = r.generation_id JOIN batches b ON b.id = g.batch_id WHERE b.short_id = 'b11'",
    )
    .fetch_all(&t.db)
    .await
    .unwrap();
    assert_eq!(refs, [("start".to_string(), "B012.png".to_string())]);

    // the same call again: the same child, nothing sent twice
    let holds = count(&t.db, "SELECT count(*) FROM usage_ledger WHERE kind = 'hold'").await;
    let (s, v) = t.post(Some(&token), "/v1/batches/b10/retry", json!({"failed": true})).await;
    assert_eq!((s, v["batch"].as_str(), v["ok"].as_u64(), v["new"].as_u64()), (StatusCode::OK, Some("b11"), Some(2), Some(0)), "{v}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM usage_ledger WHERE kind = 'hold'").await, holds);
    assert_eq!(count(&t.db, "SELECT count(*) FROM batches").await, 2);

    // a row of the parent that fails later joins the same child
    fail_row(&t, id_of(&t.db, "b10", "k3").await, "provider_busy").await;
    let (_, v) = t.post(Some(&token), "/v1/batches/b10/retry", json!({"failed": true})).await;
    assert_eq!((v["batch"].as_str(), v["n"].as_u64(), v["new"].as_u64()), (Some("b11"), Some(3), Some(1)), "{v}");

    // changed settings make their own child, the same one for the same settings in any order
    let (s, v) = t.post(Some(&token), "/v1/batches/b10/retry", json!({"failed": true, "set": {"duration": 6, "aspect_ratio": "16:9"}})).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let name = v["name"].as_str().unwrap().to_string();
    assert!(name.starts_with("b10 retry ") && name.len() == "b10 retry ".len() + 8, "{name}");
    // (a short id is drawn for every call that might make a batch, so the numbers of new batches can skip)
    let with_set = v["batch"].as_str().unwrap().to_string();
    assert!(!["b10", "b11"].contains(&with_set.as_str()) && v["new"].as_u64() == Some(3), "{v}");
    let durations: Vec<Value> = sqlx::query_scalar(
        "SELECT g.params->'duration' FROM generations g JOIN batches b ON b.id = g.batch_id WHERE b.short_id = $1 ORDER BY g.short_id",
    )
    .bind(&with_set)
    .fetch_all(&t.db)
    .await
    .unwrap();
    assert_eq!(durations, [json!(6), json!(6), json!(6)]);
    let (s, v) = t.post(Some(&token), "/v1/batches/b10/retry", json!({"failed": true, "set": {"aspect_ratio": "16:9", "duration": 6}})).await;
    assert_eq!((s, v["batch"].as_str(), v["name"].as_str(), v["new"].as_u64()), (StatusCode::OK, Some(with_set.as_str()), Some(name.as_str()), Some(0)), "{v}");
    let (_, w) = t.get(Some(&token), &format!("/v1/batches/{with_set}")).await;
    assert_eq!(w["parent"].as_str(), Some("b10"), "{w}");

    // a row failing again in the child is retried from the child
    fail_row(&t, id_of(&t.db, "b11", "k2").await, "timeout").await;
    let (_, v) = t.post(Some(&token), "/v1/batches/b11/retry", json!({"failed": true})).await;
    assert_eq!((v["name"].as_str(), v["n"].as_u64(), v["new"].as_u64()), (Some("b11 retry"), Some(1), Some(1)), "{v}");
    let grandchild = v["batch"].as_str().unwrap().to_string();
    let (_, w) = t.get(Some(&token), &format!("/v1/batches/{grandchild}")).await;
    assert_eq!(w["parent"].as_str(), Some("b11"), "{w}");

    // what is not a retry
    let (s, e) = t.post(Some(&token), "/v1/batches/b10/retry", json!({})).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_request"));
    let (s, e) = t.post(Some(&token), "/v1/batches/b10/retry", json!({"failed": true, "set": {"colour": "red"}})).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_set"));
    let sentence = e["error"]["message"].as_str().unwrap();
    assert!(sentence.contains("colour") && sentence.contains("duration") && sentence.contains("aspect_ratio"), "{sentence}");
    let b = t.editor("bo").await;
    let (s, _) = t.post(Some(&b.token), "/v1/batches/b10/retry", json!({"failed": true})).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // a batch with nothing failed: no child at all
    let batches = count(&t.db, "SELECT count(*) FROM batches").await;
    let (s, v) = t.post(Some(&token), &format!("/v1/batches/{with_set}/retry"), json!({"failed": true})).await;
    assert_eq!((s, v["n"].as_u64(), v["batch"].clone()), (StatusCode::OK, Some(0), Value::Null), "{v}");
    assert_eq!(count(&t.db, "SELECT count(*) FROM batches").await, batches);

    // a manager's retry shows its estimate
    let m = t.user("mia", Role::Manager).await;
    let q = t.project(&m, "Money").await;
    ok_batch(send_batch(&t, &m.token, &q, "spend", &rows(2)).await);
    let mb = sqlx::query_scalar::<_, String>("SELECT short_id FROM batches WHERE user_id = $1").bind(m.id).fetch_one(&t.db).await.unwrap();
    fail_row(&t, id_of(&t.db, &mb, "k1").await, "provider_error").await;
    let (_, v) = t.post(Some(&m.token), &format!("/v1/batches/{mb}/retry"), json!({"failed": true, "set": {"duration": 6}})).await;
    assert!(same_usd(v["est_usd"].as_f64().unwrap(), 0.54), "{v}");
}

#[tokio::test]
async fn holds_settles_and_releases_carry_the_actor() {
    let t = ready().await;
    let a = t.editor("ann").await;
    let (token, _) = agent_token(&t, &a).await;
    let p = t.project(&a, "Drops").await;
    for (who, name) in [(token.as_str(), "by the agent"), (a.token.as_str(), "by ann")] {
        let v = ok_batch(send_batch(&t, who, &p, name, &rows(4)).await);
        let b = v["batch"].as_str().unwrap().to_string();
        settle_row(&t, id_of(&t.db, &b, "k1").await, 0.30).await;
        fail_row(&t, id_of(&t.db, &b, "k2").await, "provider_error").await;
        let (s, _) = t.post(Some(who), &format!("/v1/generations/{}/cancel", id_of(&t.db, &b, "k3").await), json!({})).await;
        assert_eq!(s, StatusCode::OK);
    }
    let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT b.name, l.kind, l.actor, count(*) FROM usage_ledger l JOIN generations g ON g.id = l.generation_id JOIN batches b ON b.id = g.batch_id
          GROUP BY 1, 2, 3 ORDER BY 1, 2, 3",
    )
    .fetch_all(&t.db)
    .await
    .unwrap();
    let want: Vec<(String, String, String, i64)> = [
        ("by ann", "hold", "human", 4),
        ("by ann", "release", "human", 3),
        ("by ann", "settle", "human", 1),
        ("by the agent", "hold", "agent", 4),
        ("by the agent", "release", "agent", 3),
        ("by the agent", "settle", "agent", 1),
    ]
    .iter()
    .map(|(b, k, a, n)| (b.to_string(), k.to_string(), a.to_string(), *n))
    .collect();
    assert_eq!(rows, want);
}
