mod common;

use common::*;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use uuid::Uuid;

/// A server whose model `seedance-2.5` is routed to a stand-in, one editor and one project of theirs.
async fn ready(configure: impl FnOnce(&mut takes_server::Config)) -> (TestApp, TestUser, String) {
    let mut t = app_with(configure).await;
    t.with_standin(50).await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    (t, a, p)
}

fn text_body(project: &str, key: &str, params: Value) -> Value {
    json!({"client_key": key, "project_id": project, "created_at": now_ms(), "model": "seedance-2.5", "mode": "text",
           "prompt": "a cat", "params": params, "refs": []})
}

fn params_720() -> Value {
    json!({"duration": 6, "aspect_ratio": "9:16", "resolution": "720p", "sound": true})
}

async fn count(t: &TestApp, table: &str) -> i64 {
    let sql = match table {
        "generations" => "SELECT count(*) FROM generations",
        "generation_refs" => "SELECT count(*) FROM generation_refs",
        "holds" => "SELECT count(*) FROM usage_ledger WHERE kind = 'hold'",
        other => panic!("count does not know {other}"),
    };
    sqlx::query_scalar(sql).fetch_one(&t.db).await.expect("a count")
}

fn assert_no_forbidden_keys(v: &Value) {
    for key in all_keys(v) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "the key {key} contains {bad}: {v}");
        }
    }
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_else(|| panic!("an error body, got {v}"))
}

#[tokio::test]
async fn a_request_is_stored_once_per_client_key() {
    let (t, a, p) = ready(|_| {}).await;
    let body = text_body(&p, &"k".repeat(32), params_720());
    let (s1, g1) = t.submit_body(&a, body.clone()).await;
    let (s2, g2) = t.submit_body(&a, body).await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK), "{g1} {g2}");
    assert_eq!(g1["id"], g2["id"]);
    assert_eq!(g1, g2);
    assert_eq!(
        (g1["state"].as_u64(), g1["width"].as_u64(), g1["height"].as_u64(), g1["duration_ms"].as_u64(), g1["resolution"].as_u64()),
        (Some(0), Some(720), Some(1280), Some(6000), Some(1))
    );
    assert_eq!((g1["has_audio"].as_bool(), g1["short_id"].as_str(), g1["mode"].as_str()), (Some(true), Some("g100"), Some("text")));
    assert_eq!(g1["params"]["model"], "seedance-2.5");
    assert_eq!(g1["params"]["v"], 1);
    assert_eq!(count(&t, "generations").await, 1);
    assert_no_forbidden_keys(&g1);
    // the row itself keeps the provider and the account, which no answer shows
    let (provider, account): (Option<String>, Option<Uuid>) =
        sqlx::query_as("SELECT provider, provider_account_id FROM generations").fetch_one(&t.db).await.unwrap();
    assert_eq!(provider.as_deref(), Some("revana"));
    assert!(account.is_some());
    // one audit row, for the first request only
    let audits: Vec<(String, Option<Uuid>)> = sqlx::query_as("SELECT action, user_id FROM audit_log WHERE action = 'generation_submitted'").fetch_all(&t.db).await.unwrap();
    assert_eq!(audits, [("generation_submitted".to_string(), Some(a.id))]);
    // the next one is the next short id
    let (s3, g3) = t.submit(&a, &p, "another").await;
    assert_eq!((s3, g3["short_id"].as_str()), (StatusCode::CREATED, Some("g101")));
    assert_no_forbidden_keys(&g3);
    // one hold per stored request, none for the replay
    assert_eq!(count(&t, "holds").await, 2);
}

#[tokio::test]
async fn the_same_key_twice_at_once_gives_one_row() {
    let (t, a, p) = ready(|_| {}).await;
    let body = text_body(&p, &"c".repeat(32), params_720());
    let (r1, r2, r3, r4) = tokio::join!(t.submit_body(&a, body.clone()), t.submit_body(&a, body.clone()), t.submit_body(&a, body.clone()), t.submit_body(&a, body));
    let all = [r1, r2, r3, r4];
    let created = all.iter().filter(|(s, _)| *s == StatusCode::CREATED).count();
    let again = all.iter().filter(|(s, _)| *s == StatusCode::OK).count();
    assert_eq!((created, again), (1, 3), "{all:?}");
    assert!(all.iter().all(|(_, g)| g["id"] == all[0].1["id"]), "{all:?}");
    assert_eq!(count(&t, "generations").await, 1);
    assert_eq!(count(&t, "holds").await, 1);
    // the audit log has one line for it as well
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'generation_submitted'").fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn the_same_key_of_two_editors_is_two_requests() {
    let (t, a, p) = ready(|_| {}).await;
    let b = t.editor("bo").await;
    let q = t.project(&b, "Mine").await;
    let key = "s".repeat(32);
    let (s1, g1) = t.submit_body(&a, text_body(&p, &key, params_720())).await;
    let (s2, g2) = t.submit_body(&b, text_body(&q, &key, params_720())).await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::CREATED));
    assert_ne!(g1["id"], g2["id"]);
}

#[tokio::test]
async fn the_server_checks_again() {
    let (t, a, p) = ready(|_| {}).await;
    let b = t.editor("bo").await;
    let key = || Uuid::new_v4().simple().to_string();

    // an empty prompt
    let mut body = text_body(&p, &key(), params_720());
    body["prompt"] = json!("   ");
    let (s, e) = t.submit_body(&a, body).await;
    assert_eq!((s, code(&e), e["error"]["message"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "prompt_empty", Some("Write a prompt first.")));
    assert_no_forbidden_keys(&e);

    // a value the model does not take
    let (s, e) = t.submit_body(&a, text_body(&p, &key(), json!({"resolution": "4k"}))).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "bad_value"));

    // not a member
    let (s, e) = t.submit_body(&b, text_body(&p, &key(), params_720())).await;
    assert_eq!((s, code(&e), e["error"]["message"].as_str()), (StatusCode::FORBIDDEN, "not_member", Some("You are not a member of that project.")));
    // a project that does not exist
    let (s, e) = t.submit_body(&a, text_body(&Uuid::new_v4().to_string(), &key(), params_720())).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, "not_found"));

    // no route
    let mut body = text_body(&p, &key(), params_720());
    body["model"] = json!("some-other-model");
    let (s, e) = t.submit_body(&a, body).await;
    assert_eq!((s, code(&e), e["error"]["message"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "no_route", Some("This model is not available.")));

    // a reference hash the server lacks
    let ghost = "0123456789abcdef0123456789abcdef";
    let mut body = text_body(&p, &key(), params_720());
    body["mode"] = json!("refs");
    body["refs"] = json!([{"role": "image", "hash": ghost, "name": "Image1"}]);
    let (s, e) = t.submit_body(&a, body).await;
    assert_eq!((s, code(&e), &e["error"]["hashes"]), (StatusCode::CONFLICT, "refs_missing", &json!([ghost])));
    assert_eq!(e["error"]["message"], "Some files are not on the server yet.");

    // a file another editor uploaded and this one has not claimed
    let png_hash = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let q_owner = t.project(&b, "Bo's").await;
    let mut body = text_body(&q_owner, &key(), params_720());
    body["mode"] = json!("refs");
    body["refs"] = json!([{"role": "image", "hash": png_hash, "name": "Image1"}]);
    let (s, e) = t.submit_body(&b, body.clone()).await;
    assert_eq!((s, code(&e), &e["error"]["hashes"]), (StatusCode::CONFLICT, "refs_missing", &json!([png_hash])));
    // after a claim it goes through
    assert_eq!(t.post(Some(&b.token), &format!("/v1/refs/{png_hash}/claim"), json!({})).await.0, StatusCode::NO_CONTENT);
    let (s, g) = t.submit_body(&b, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");

    // a malformed hash cannot be a stored file
    let mut body = text_body(&p, &key(), params_720());
    body["mode"] = json!("refs");
    body["refs"] = json!([{"role": "image", "hash": "../../etc", "name": "Image1"}]);
    let (s, e) = t.submit_body(&a, body).await;
    assert_eq!((s, code(&e), &e["error"]["hashes"]), (StatusCode::CONFLICT, "refs_missing", &json!(["../../etc"])));

    // two 20 s reference videos: the server's own probe says 40 s in total
    let dir = tempfile::tempdir().unwrap();
    let v1 = std::fs::read(tiny_mp4(dir.path(), 20, 320, 240, false).await).unwrap();
    let v2 = std::fs::read(tiny_mp4(dir.path(), 20, 322, 240, false).await).unwrap();
    let (h1, h2) = (t.upload_ref(&a.token, &v1, "mp4").await, t.upload_ref(&a.token, &v2, "mp4").await);
    let mut body = text_body(&p, &key(), params_720());
    body["mode"] = json!("refs");
    body["refs"] = json!([{"role": "video", "hash": h1, "name": "Video1"}, {"role": "video", "hash": h2, "name": "Video2"}]);
    let (s, e) = t.submit_body(&a, body).await;
    assert_eq!((s, code(&e), e["error"]["message"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "refs_too_long", Some("Reference videos can be 30 seconds in total.")));

    // the kind is the server's: a picture offered as a video is refused whatever the role says
    let mut body = text_body(&p, &key(), params_720());
    body["mode"] = json!("refs");
    body["refs"] = json!([{"role": "video", "hash": png_hash, "name": "Video1"}]);
    let (s, e) = t.submit_body(&a, body).await;
    assert_eq!((s, code(&e)), (StatusCode::UNPROCESSABLE_ENTITY, "mixed_inputs"));

    // none of the refusals stored anything for ann
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM generations WHERE user_id = $1").bind(a.id).fetch_one(&t.db).await.unwrap();
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn references_are_stored_with_the_names_the_editor_gave() {
    let (t, a, p) = ready(|_| {}).await;
    let wide = t.upload_ref(&a.token, &png(640, 360), "png").await;
    let end = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let body = json!({"client_key": "r".repeat(32), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "frames",
                      "prompt": "she turns", "params": {"duration": 5, "aspect_ratio": "1:1"},
                      "refs": [{"role": "start", "hash": wide, "name": "Start"}, {"role": "end", "hash": end, "name": "End"}]});
    let (s, g) = t.submit_body(&a, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    // frames lock the ratio to "auto": the tile takes the start frame's shape at 480p
    assert_eq!((g["width"].as_u64(), g["height"].as_u64(), g["params"]["aspect_ratio"].as_str()), (Some(854), Some(480), Some("auto")));
    let refs = g["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    let roles: Vec<(&str, u64, &str, &str, &str)> =
        refs.iter().map(|r| (r["role"].as_str().unwrap(), r["ord"].as_u64().unwrap(), r["name"].as_str().unwrap(), r["kind"].as_str().unwrap(), r["hash"].as_str().unwrap())).collect();
    assert_eq!(roles, [("end", 0, "End", "image", end.as_str()), ("start", 0, "Start", "image", wide.as_str())]);
    assert_eq!((refs[1]["width"].as_u64(), refs[1]["height"].as_u64(), refs[1]["ext"].as_str()), (Some(640), Some(360), Some("png")));
    // the thumbnail is named by its file hash in hex, like poster, preview and proxy (Q28)
    let thumb: Vec<u8> = sqlx::query_scalar("SELECT thumb_hash FROM ref_files WHERE hash = $1")
        .bind(&takes_core::types::Hash128::from_hex(&wide).unwrap().0[..])
        .fetch_one(&t.db)
        .await
        .expect("a thumbnail");
    let thumb_hex = takes_core::types::Hash128(thumb.try_into().unwrap()).to_hex();
    assert_eq!(refs[1]["thumb"].as_str(), Some(thumb_hex.as_str()));
    assert_no_forbidden_keys(&g);
    assert_eq!(count(&t, "generation_refs").await, 2);
}

#[tokio::test]
async fn the_active_limit() {
    let (t, a, p) = ready(|c| c.max_active_per_user = 2).await;
    assert_eq!(t.submit(&a, &p, "one").await.0, StatusCode::CREATED);
    assert_eq!(t.submit(&a, &p, "two").await.0, StatusCode::CREATED);
    let (s, e) = t.submit(&a, &p, "three").await;
    assert_eq!((s, code(&e), e["error"]["message"].as_str()), (StatusCode::TOO_MANY_REQUESTS, "too_many_active", Some("You have too many videos in the making. Wait for some to finish.")));
    assert_eq!(count(&t, "generations").await, 2);
    // another editor has a limit of their own
    let b = t.editor("bo").await;
    let q = t.project(&b, "Bo's").await;
    assert_eq!(t.submit(&b, &q, "mine").await.0, StatusCode::CREATED);
    // a finished video no longer counts, a failed one neither; a running one does
    sqlx::query("UPDATE generations SET state = 2 WHERE user_id = $1 AND prompt = 'one'").bind(a.id).execute(&t.db).await.unwrap();
    assert_eq!(t.submit(&a, &p, "four").await.0, StatusCode::CREATED);
    sqlx::query("UPDATE generations SET state = 7 WHERE user_id = $1 AND prompt = 'four'").bind(a.id).execute(&t.db).await.unwrap();
    assert_eq!(t.submit(&a, &p, "five").await.0, StatusCode::TOO_MANY_REQUESTS);
    sqlx::query("UPDATE generations SET state = 3 WHERE user_id = $1").bind(a.id).execute(&t.db).await.unwrap();
    assert_eq!(t.submit(&a, &p, "six").await.0, StatusCode::CREATED);
}

#[tokio::test]
async fn the_active_limit_holds_when_requests_arrive_together() {
    let (t, a, p) = ready(|c| c.max_active_per_user = 2).await;
    let b = t.editor("bo").await;
    let q = t.project(&b, "Bo's").await;
    let (a1, a2, a3, a4, a5, a6, b1, b2) = tokio::join!(
        t.submit(&a, &p, "1"),
        t.submit(&a, &p, "2"),
        t.submit(&a, &p, "3"),
        t.submit(&a, &p, "4"),
        t.submit(&a, &p, "5"),
        t.submit(&a, &p, "6"),
        t.submit(&b, &q, "x"),
        t.submit(&b, &q, "y")
    );
    let mine = [a1, a2, a3, a4, a5, a6];
    let ok = mine.iter().filter(|(s, _)| *s == StatusCode::CREATED).count();
    let refused = mine.iter().filter(|(s, g)| *s == StatusCode::TOO_MANY_REQUESTS && code(g) == "too_many_active").count();
    assert_eq!((ok, refused), (2, 4), "{mine:?}");
    assert_eq!((b1.0, b2.0), (StatusCode::CREATED, StatusCode::CREATED), "one editor's burst does not use another's room");
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM generations WHERE user_id = $1").bind(a.id).fetch_one(&t.db).await.unwrap();
    assert_eq!(stored, 2);
}

#[tokio::test]
async fn submits_and_project_changes_together_do_not_block_each_other() {
    // The submit lock, the project lock and the seq trigger's lock are always taken in the same order.
    let (t, a, p) = ready(|_| {}).await;
    let (s1, s2, s3, s4, c1, c2, c3, c4) = tokio::join!(
        t.submit(&a, &p, "1"),
        t.submit(&a, &p, "2"),
        t.submit(&a, &p, "3"),
        t.submit(&a, &p, "4"),
        t.post(Some(&a.token), "/v1/projects", json!({"name": "P1"})),
        t.post(Some(&a.token), "/v1/projects", json!({"name": "P2"})),
        t.post(Some(&a.token), "/v1/projects", json!({"name": "P3"})),
        t.post(Some(&a.token), "/v1/projects", json!({"name": "P4"}))
    );
    for (s, v) in [s1, s2, s3, s4, c1, c2, c3, c4] {
        assert_eq!(s, StatusCode::CREATED, "{v}");
    }
    assert_eq!(count(&t, "generations").await, 4);
}

#[tokio::test]
async fn a_far_off_client_clock_is_replaced() {
    let (t, a, p) = ready(|_| {}).await;
    let day = 24 * 60 * 60 * 1000;
    let created = |g: &Value| -> i64 { g["created_at"].as_i64().unwrap() };
    // ten days ahead, and ten days behind
    for skew in [10 * day, -10 * day] {
        let mut body = text_body(&p, &Uuid::new_v4().simple().to_string(), params_720());
        body["created_at"] = json!(now_ms() + skew);
        let (s, g) = t.submit_body(&a, body).await;
        assert_eq!(s, StatusCode::CREATED);
        assert!((created(&g) - now_ms()).abs() < 5_000, "{g}");
        let stored: f64 = sqlx::query_scalar("SELECT extract(epoch FROM now() - created_at)::float8 FROM generations WHERE id = $1")
            .bind(g["id"].as_str().unwrap().parse::<Uuid>().unwrap())
            .fetch_one(&t.db)
            .await
            .unwrap();
        assert!(stored.abs() < 5.0, "stored {stored} s from now");
    }
    // an hour off is the client's own time (a laptop's queue may be older than the server's clock)
    let mut body = text_body(&p, &Uuid::new_v4().simple().to_string(), params_720());
    let hour_ago = now_ms() - 3_600_000;
    body["created_at"] = json!(hour_ago);
    let (_, g) = t.submit_body(&a, body).await;
    assert_eq!(created(&g), hour_ago);
}

/// Holds the editor's submit lock from the test, fires `fire` and checks nothing was stored while the lock was held.
/// Returns the answers after the lock is let go. A handler that does not take the lock stores rows during the wait.
async fn while_the_lock_is_held<F, T>(t: &TestApp, user: &TestUser, fire: F) -> T
where
    F: std::future::Future<Output = T>,
{
    let mut tx = t.db.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2))")
        .bind(takes_server::http::generations::SUBMIT_LOCK_CLASS)
        .bind(user.id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let release = async {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        let stored = count(t, "generations").await;
        tx.commit().await.unwrap();
        stored
    };
    let (stored, answers) = tokio::join!(release, fire);
    assert_eq!(stored, 0, "a request was stored while another request of the same editor held the lock");
    answers
}

#[tokio::test]
async fn a_submit_waits_for_the_editors_lock_and_the_limit_still_holds() {
    let (t, a, p) = ready(|c| c.max_active_per_user = 2).await;
    let (r1, r2, r3) = while_the_lock_is_held(&t, &a, async { tokio::join!(t.submit(&a, &p, "1"), t.submit(&a, &p, "2"), t.submit(&a, &p, "3")) }).await;
    let answers = [r1, r2, r3];
    let ok = answers.iter().filter(|(s, _)| *s == StatusCode::CREATED).count();
    let refused = answers.iter().filter(|(s, e)| *s == StatusCode::TOO_MANY_REQUESTS && code(e) == "too_many_active").count();
    assert_eq!((ok, refused), (2, 1), "{answers:?}");
    assert_eq!(count(&t, "generations").await, 2);
}

#[tokio::test]
async fn a_repeated_key_waits_for_the_editors_lock_and_is_answered_from_the_row() {
    let (t, a, p) = ready(|_| {}).await;
    let body = text_body(&p, &"w".repeat(32), params_720());
    let (r1, r2) = while_the_lock_is_held(&t, &a, async { tokio::join!(t.submit_body(&a, body.clone()), t.submit_body(&a, body.clone())) }).await;
    let mut statuses = [r1.0, r2.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CREATED], "{r1:?} {r2:?}");
    assert_eq!(r1.1["id"], r2.1["id"]);
    assert_eq!(count(&t, "generations").await, 1);
}
