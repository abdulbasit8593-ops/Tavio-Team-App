mod common;

use std::time::Duration;

use common::*;
use takes_core::wire::{all_keys, Changes, FORBIDDEN_KEYS};
use takes_server::admin;
use uuid::Uuid;

/// A server whose model is routed to a stand-in.
async fn routed() -> TestApp {
    let mut t = app().await;
    t.with_standin(50).await;
    t
}

async fn pull(t: &TestApp, u: &TestUser, query: &str) -> Value {
    let (s, body) = t.get(Some(&u.token), &format!("/v1/changes{query}")).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    for key in all_keys(&body) {
        for bad in FORBIDDEN_KEYS {
            assert!(!key.contains(bad), "the key {key} contains {bad}: {body}");
        }
    }
    body
}

fn seqs(list: &Value) -> Vec<i64> {
    list.as_array().expect("a list").iter().map(|r| r["seq"].as_i64().expect("a seq")).collect()
}

fn ok_submit((s, g): (StatusCode, Value)) -> Value {
    assert_eq!(s, StatusCode::CREATED, "{g}");
    g
}

/// An open `GET /v1/stream`.
struct Stream {
    res: reqwest::Response,
    buf: String,
}

impl Stream {
    async fn open(t: &TestApp, u: &TestUser) -> Stream {
        let res = t.http.get(format!("{}/v1/stream", t.base)).header("authorization", format!("Bearer {}", u.token)).send().await.expect("the stream opens");
        assert_eq!(res.status(), StatusCode::OK);
        assert!(res.headers()["content-type"].to_str().unwrap().starts_with("text/event-stream"));
        Stream { res, buf: String::new() }
    }

    /// True when a `change` event arrives within `within`.
    async fn event(&mut self, within: Duration) -> bool {
        let end = tokio::time::Instant::now() + within;
        loop {
            while let Some(i) = self.buf.find("\n\n") {
                let block: String = self.buf.drain(..i + 2).collect();
                if block.contains("event: change") {
                    assert!(block.contains("data: {}"), "{block}");
                    return true;
                }
            }
            match tokio::time::timeout_at(end, self.res.chunk()).await {
                Ok(Ok(Some(c))) => self.buf.push_str(&String::from_utf8_lossy(&c).replace("\r\n", "\n")),
                Ok(Ok(None)) | Ok(Err(_)) | Err(_) => return false,
            }
        }
    }

    /// The server closed the stream.
    async fn ended(&mut self, within: Duration) -> bool {
        tokio::time::timeout(within, async { while let Ok(Some(_)) = self.res.chunk().await {} }).await.is_ok()
    }
}

#[tokio::test]
async fn an_editor_gets_only_their_own_rows() {
    let t = routed().await;
    let (a, b, c) = (t.editor("ann").await, t.editor("bob").await, t.editor("cy").await);
    let p = t.project(&a, "Shared").await;
    admin::add_member(&t.db, p.parse().unwrap(), &b.email).await.unwrap();
    let ga = ok_submit(t.submit(&a, &p, "from ann").await);
    let gb = ok_submit(t.submit(&b, &p, "from bob").await);

    let for_a = pull(&t, &a, "").await;
    let for_b = pull(&t, &b, "").await;
    assert_eq!((for_a["projects"].as_array().unwrap().len(), for_a["generations"].as_array().unwrap().len()), (1, 1), "{for_a}");
    assert_eq!((for_b["projects"].as_array().unwrap().len(), for_b["generations"].as_array().unwrap().len()), (1, 1), "{for_b}");
    assert_eq!(for_a["generations"][0]["id"], ga["id"]);
    assert_eq!(for_b["generations"][0]["id"], gb["id"]);
    assert_eq!(for_a["projects"][0]["id"].as_str(), Some(p.as_str()));
    assert_eq!(for_b["projects"][0]["id"].as_str(), Some(p.as_str()));
    // nothing about the other person
    let text_a = for_a.to_string();
    assert!(!text_a.contains(&b.id.to_string()) && !text_a.contains(&b.email) && !text_a.contains("from bob"), "{text_a}");
    let text_b = for_b.to_string();
    assert!(!text_b.contains(&a.id.to_string()) && !text_b.contains(&a.email) && !text_b.contains("from ann"), "{text_b}");
    // the wire type parses it
    let parsed: Changes = serde_json::from_value(for_a.clone()).expect("a Changes body");
    assert!(!parsed.more);
    assert_eq!(parsed.cursor, seqs(&for_a["projects"]).into_iter().chain(seqs(&for_a["generations"])).max().unwrap());
    // the project row matches the one the project endpoints give
    let view = takes_server::http::projects::project_view(&t.db, p.parse().unwrap(), a.id).await.unwrap();
    assert_eq!(for_a["projects"][0], serde_json::to_value(view).unwrap());
    // a stranger gets nothing
    let for_c = pull(&t, &c, "").await;
    assert_eq!((&for_c["projects"], &for_c["generations"], &for_c["cursor"], &for_c["more"]), (&json!([]), &json!([]), &json!(0), &json!(false)));
    // no token, no answer
    let (s, _) = t.get(None, "/v1/changes").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = t.get(None, "/v1/stream").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn pages_never_drop_or_repeat_a_row() {
    let t = routed().await;
    let a = t.editor("ann").await;
    let b = t.editor("bob").await;
    // 3 projects and 7 generations in a mixed order across both tables, plus noise of another editor
    let p1 = t.project(&a, "One").await;
    ok_submit(t.submit(&a, &p1, "g1").await);
    ok_submit(t.submit(&a, &p1, "g2").await);
    let pb = t.project(&b, "Bobs").await;
    ok_submit(t.submit(&b, &pb, "noise").await);
    let p2 = t.project(&a, "Two").await;
    ok_submit(t.submit(&a, &p2, "g3").await);
    ok_submit(t.submit(&a, &p1, "g4").await);
    ok_submit(t.submit(&a, &p2, "g5").await);
    let p3 = t.project(&a, "Three").await;
    ok_submit(t.submit(&a, &p3, "g6").await);
    // a rename moves a project's seq past the generations written before it
    let (s, _) = t.patch(Some(&a.token), &format!("/v1/projects/{p1}"), json!({"name": "One again"})).await;
    assert_eq!(s, StatusCode::OK);
    ok_submit(t.submit(&a, &p3, "g7").await);

    // what the database says a should get, in seq order
    let mut expected: Vec<(i64, &str)> = Vec::new();
    for (s,) in sqlx::query_as::<_, (i64,)>("SELECT seq FROM generations WHERE user_id = $1").bind(a.id).fetch_all(&t.db).await.unwrap() {
        expected.push((s, "g"));
    }
    for (s,) in sqlx::query_as::<_, (i64,)>("SELECT GREATEST(p.seq, m.seq) FROM projects p JOIN project_members m ON m.project_id = p.id WHERE m.user_id = $1")
        .bind(a.id)
        .fetch_all(&t.db)
        .await
        .unwrap()
    {
        expected.push((s, "p"));
    }
    expected.sort();
    assert_eq!(expected.len(), 10);
    assert!(expected.windows(2).all(|w| w[0].0 != w[1].0), "seqs are unique");
    assert!(expected.windows(2).any(|w| w[0].1 != w[1].1), "written in a mixed order");

    let mut after = 0i64;
    let mut got: Vec<(i64, &str)> = Vec::new();
    let mut pages = 0;
    loop {
        pages += 1;
        assert!(pages < 20, "paging does not end");
        let c = pull(&t, &a, &format!("?after={after}&limit=2")).await;
        let (ps, gs) = (seqs(&c["projects"]), seqs(&c["generations"]));
        let cursor = c["cursor"].as_i64().unwrap();
        assert!(ps.len() <= 2 && gs.len() <= 2, "{c}");
        assert!(ps.windows(2).all(|w| w[0] < w[1]) && gs.windows(2).all(|w| w[0] < w[1]), "rising within a list: {c}");
        for s in ps.iter().chain(&gs) {
            assert!(*s > after && *s <= cursor, "seq {s} outside ({after}, {cursor}]: {c}");
        }
        let more = c["more"].as_bool().unwrap();
        if more {
            assert!(cursor > after, "a page must move the cursor: {c}");
        }
        let mut page: Vec<(i64, &str)> = ps.into_iter().map(|s| (s, "p")).chain(gs.into_iter().map(|s| (s, "g"))).collect();
        page.sort();
        got.extend(page);
        after = cursor;
        if !more {
            break;
        }
    }
    let largest = expected.last().unwrap().0;
    assert_eq!(after, largest, "the final cursor is the largest seq");
    assert!(pages >= 3, "limit=2 over 10 rows takes several pages, took {pages}");
    // every row exactly once, and each page sits wholly above the one before it
    assert_eq!(got, expected);
    // a pull after it is empty with the same cursor
    let end = pull(&t, &a, &format!("?after={largest}&limit=2")).await;
    assert_eq!((&end["projects"], &end["generations"], end["cursor"].as_i64(), &end["more"]), (&json!([]), &json!([]), Some(largest), &json!(false)));
    // limits are clamped: 0 acts as 1, a huge one as 2000, and a bad one is refused
    let one = pull(&t, &a, "?limit=0").await;
    assert!(one["projects"].as_array().unwrap().len() + one["generations"].as_array().unwrap().len() == 1 && one["more"] == json!(true), "{one}");
    let all = pull(&t, &a, "?limit=999999").await;
    assert_eq!((all["projects"].as_array().unwrap().len(), all["generations"].as_array().unwrap().len(), &all["more"]), (3, 7, &json!(false)));
    let (s, e) = t.get(Some(&a.token), "/v1/changes?after=soon").await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("bad_request")));
}

#[tokio::test]
async fn a_reader_never_skips_a_late_commit() {
    let t = routed().await;
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    let g1 = ok_submit(t.submit(&a, &p, "first").await);
    let base = pull(&t, &a, "").await["cursor"].as_i64().unwrap();

    // tx1 changes G1 and keeps the sequence lock until it ends
    let mut tx = t.db.begin().await.unwrap();
    sqlx::query("UPDATE generations SET state = 1 WHERE id = $1").bind(g1["id"].as_str().unwrap().parse::<Uuid>().unwrap()).execute(&mut *tx).await.unwrap();
    // G2 goes through the API from another task: it has to wait for the lock
    let (http, base_url, token, project) = (t.http.clone(), t.base.clone(), a.token.clone(), p.clone());
    let mut second = tokio::spawn(async move {
        let body = json!({"client_key": "late-key", "project_id": project, "created_at": now_ms(), "model": "seedance-2.5", "mode": "text", "prompt": "second",
            "params": {"duration": 5, "aspect_ratio": "9:16", "resolution": "480p", "sound": true}, "refs": []});
        let res = http.post(format!("{base_url}/v1/generations")).header("authorization", format!("Bearer {token}")).json(&body).send().await.expect("answer");
        (res.status(), res.json::<Value>().await.expect("json"))
    });
    assert!(tokio::time::timeout(Duration::from_millis(700), &mut second).await.is_err(), "G2 finished while tx1 was open");
    let during = pull(&t, &a, &format!("?after={base}")).await;
    assert_eq!((&during["projects"], &during["generations"], during["cursor"].as_i64()), (&json!([]), &json!([]), Some(base)));

    tx.commit().await.unwrap();
    let (s, g2) = tokio::time::timeout(Duration::from_secs(10), second).await.expect("G2 finishes after the commit").unwrap();
    assert_eq!(s, StatusCode::CREATED, "{g2}");
    let after = pull(&t, &a, &format!("?after={base}")).await;
    let gens = after["generations"].as_array().unwrap();
    assert_eq!(gens.len(), 2, "{after}");
    assert_eq!((gens[0]["id"].as_str(), gens[1]["id"].as_str()), (g1["id"].as_str(), g2["id"].as_str()));
    assert!(gens[0]["seq"].as_i64().unwrap() < gens[1]["seq"].as_i64().unwrap());
    assert_eq!(gens[0]["state"], 1);
    assert_eq!(after["cursor"], gens[1]["seq"]);
}

#[tokio::test]
async fn the_stream_tells_the_right_person() {
    let t = routed().await;
    let (a, b) = (t.editor("ann").await, t.editor("bob").await);
    t.project(&a, "Anns").await;
    let pb = t.project(&b, "Bobs").await;
    let mut sa = Stream::open(&t, &a).await;
    let mut sb = Stream::open(&t, &b).await;
    assert!(sa.event(Duration::from_secs(2)).await, "a gets the first event");
    assert!(sb.event(Duration::from_secs(2)).await, "b gets the first event");
    // quiet
    assert!(!sa.event(Duration::from_millis(300)).await && !sb.event(Duration::from_millis(300)).await);

    ok_submit(t.submit(&b, &pb, "bob's video").await);
    assert!(sb.event(Duration::from_secs(2)).await, "b's stream tells b");
    assert!(!sa.event(Duration::from_millis(500)).await, "a's stream stays quiet about b's video");

    // a membership change reaches the streams (a project change wakes all); a then finds the project in the next pull
    let before = pull(&t, &a, "").await["cursor"].as_i64().unwrap();
    admin::add_member(&t.db, pb.parse().unwrap(), &a.email).await.unwrap();
    assert!(sa.event(Duration::from_secs(2)).await, "a's stream tells a about the new project");
    let next = pull(&t, &a, &format!("?after={before}")).await;
    assert_eq!(next["projects"].as_array().unwrap().len(), 1, "{next}");
    assert_eq!(next["projects"][0]["id"].as_str(), Some(pb.as_str()));
}

#[tokio::test]
async fn events_within_a_moment_become_one() {
    let t = routed().await;
    let a = t.editor("ann").await;
    let mut s = Stream::open(&t, &a).await;
    assert!(s.event(Duration::from_secs(2)).await);
    // six notifications from one statement: for a, for everyone and for a stranger
    sqlx::query("SELECT pg_notify('takes_changes', CASE WHEN n % 3 = 0 THEN '*' WHEN n % 3 = 1 THEN $1 ELSE $2 END) FROM generate_series(1, 6) AS n")
        .bind(a.id.to_string())
        .bind(Uuid::new_v4().to_string())
        .execute(&t.db)
        .await
        .unwrap();
    assert!(s.event(Duration::from_secs(2)).await, "one event arrives");
    assert!(!s.event(Duration::from_millis(500)).await, "and only one");
    // a notification for a stranger alone says nothing
    sqlx::query("SELECT pg_notify('takes_changes', $1)").bind(Uuid::new_v4().to_string()).execute(&t.db).await.unwrap();
    assert!(!s.event(Duration::from_millis(500)).await);
}

#[tokio::test]
async fn stopping_the_server_ends_open_streams() {
    let mut t = routed().await;
    let a = t.editor("ann").await;
    let mut s1 = Stream::open(&t, &a).await;
    let mut s2 = Stream::open(&t, &a).await;
    assert!(s1.event(Duration::from_secs(2)).await && s2.event(Duration::from_secs(2)).await);
    tokio::time::timeout(Duration::from_secs(10), t.stop_server()).await.expect("stop does not hang on open streams");
    assert!(s1.ended(Duration::from_secs(2)).await && s2.ended(Duration::from_secs(2)).await, "the streams end cleanly");
    // and it starts again with the same database: a new stream works
    t.start_server().await;
    let mut s3 = Stream::open(&t, &a).await;
    assert!(s3.event(Duration::from_secs(2)).await);
}

#[tokio::test]
async fn a_dropped_or_idle_client_does_not_block_the_others() {
    let t = routed().await;
    let b = t.editor("bob").await;
    let pb = t.project(&b, "Bobs").await;
    let mut gone = Stream::open(&t, &b).await;
    let _idle = Stream::open(&t, &b).await; // never read again, so its connection buffers fill up
    let mut live = Stream::open(&t, &b).await;
    assert!(gone.event(Duration::from_secs(2)).await && live.event(Duration::from_secs(2)).await);
    drop(gone);
    for i in 0..30 {
        ok_submit(t.submit(&b, &pb, &format!("v{i}")).await);
        assert!(live.event(Duration::from_secs(2)).await, "the live client still hears (video {i})");
    }
}
