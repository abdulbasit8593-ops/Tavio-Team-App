//! Whole jobs on the Kie shape through the server (3b Task 13), against the stand-in's Kie mode: a reference uploaded
//! the Kie way, the last frame kept, the charge read from credits, refusals in the editor's words, a cut-off create
//! never sent again, and the account's submit throttle.

mod common;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use common::*;
use takes_core::wire::{all_keys, FORBIDDEN_KEYS};
use takes_server::admin;
use takes_server::http::generations::generation_view;
use uuid::Uuid;

async fn editor_with_project(t: &TestApp) -> (TestUser, String) {
    let a = t.editor("ann").await;
    let p = t.project(&a, "Drops").await;
    (a, p)
}

fn id_of(g: &Value) -> String {
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

async fn queued(t: &TestApp, user: &TestUser, project: &str, prompt: &str) -> String {
    let (s, g) = t.submit(user, project, prompt).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    id_of(&g)
}

/// The ledger rows of a generation, in order: (kind, amount, provider, detail).
async fn ledger_of(t: &TestApp, id: &str) -> Vec<(String, f64, String, Value)> {
    sqlx::query_as("SELECT kind, amount_usd::float8, provider, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id")
        .bind(id)
        .fetch_all(&t.db)
        .await
        .unwrap()
}

fn kinds(rows: &[(String, f64, String, Value)]) -> Vec<(&str, f64)> {
    rows.iter().map(|(k, a, ..)| (k.as_str(), *a)).collect()
}

/// Everything an editor's app can receive about `id` (its view and the changes feed), as one string; checked for the
/// keys an editor must never get.
async fn what_the_editor_sees(t: &TestApp, user: &TestUser, id: &str) -> String {
    let view = serde_json::to_value(generation_view(&t.db, id.parse().unwrap()).await.unwrap()).unwrap();
    let (s, feed) = t.get(Some(&user.token), "/v1/changes?after=0").await;
    assert_eq!(s, StatusCode::OK, "{feed}");
    for v in [&view, &feed] {
        for key in all_keys(v) {
            for bad in FORBIDDEN_KEYS {
                assert!(!key.contains(bad), "the editor gets the key {key}: {v}");
            }
        }
    }
    format!("{view}\n{feed}")
}

#[tokio::test]
async fn a_video_with_a_reference_and_its_last_frame_through_kie() {
    let mut t = app().await;
    let (stats, api, files) = {
        let s = t.with_standin_kie(600).await;
        (s.stats.clone(), s.api.trim_start_matches("http://").to_string(), s.files.trim_start_matches("http://").to_string())
    };
    let (a, p) = editor_with_project(&t).await;
    // the model offers Kie's provider-only options, and nothing else of the provider
    let (s, models) = t.get(Some(&a.token), "/v1/models").await;
    assert_eq!(s, StatusCode::OK, "{models}");
    assert_eq!(models.as_array().map(Vec::len), Some(1), "{models}");
    assert_eq!(models[0]["caps"], json!(["return_last_frame", "web_search"]));
    let text = models.to_string().to_lowercase();
    for word in ["kie", "standin", "usd", "credit", api.as_str()] {
        assert!(!text.contains(word), "the models answer holds {word:?}: {text}");
    }
    t.start_workers();
    let picture = png(64, 64);
    let img = t.upload_ref(&a.token, &picture, "png").await;
    let body = json!({"client_key": Uuid::new_v4().simple().to_string(), "project_id": p, "created_at": now_ms(), "model": "seedance-2.5", "mode": "refs",
        "prompt": "@Image1 waves", "params": {"duration": 5, "resolution": "480p", "return_last_frame": true},
        "refs": [{"role": "image", "hash": img, "name": "Her"}]});
    let (s, g) = t.submit_body(&a, body).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    let id = id_of(&g);
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!((row["provider"].as_str(), row["error_code"].as_str()), (Some("kie"), None), "{row}");
    assert_eq!(row["params"]["return_last_frame"], json!(true), "{row}");
    // the picture went up once, the Kie way; one create, one job; the key never went to the file host
    assert_eq!((stats.uploads.load(Ordering::SeqCst), stats.tickets.load(Ordering::SeqCst)), (1, 0));
    assert_eq!((stats.creates.load(Ordering::SeqCst), stats.jobs.load(Ordering::SeqCst)), (1, 1));
    assert_eq!(stats.key_on_file_host.load(Ordering::SeqCst), 0);
    let kept: (String, f64) = sqlx::query_as("SELECT url, extract(epoch FROM expires_at - now())::float8 FROM provider_uploads").fetch_one(&t.db).await.unwrap();
    assert!(kept.0.starts_with(&format!("http://{files}/f/")), "{kept:?}");
    assert!(kept.1 > 19.0 * 3600.0 && kept.1 <= 20.0 * 3600.0 + 60.0, "a Kie upload is kept 20 h at most: {kept:?}");
    // the video, its proxy, preview and poster, and the last frame as its own picture
    let mut outputs: Vec<(String, i32, String, String)> =
        sqlx::query_as("SELECT kind, ord, path, encode(hash, 'hex') FROM outputs WHERE generation_id = $1::uuid").bind(&id).fetch_all(&t.db).await.unwrap();
    outputs.sort();
    let output_kinds: Vec<(&str, i32)> = outputs.iter().map(|(k, o, ..)| (k.as_str(), *o)).collect();
    assert_eq!(output_kinds, [("last_frame", 0), ("original", 0), ("poster", 0), ("preview", 0), ("proxy", 0)]);
    let frame = std::fs::read(t.media.path().join(&outputs[0].2)).expect("the last frame");
    assert!(frame.starts_with(&[0xff, 0xd8]), "the last frame is a JPEG");
    let frame_hash = outputs[0].3.clone();
    // the ledger: Kie's list price held (5 s x 0.14), settled at the credits the task consumed (90 x 0.005)
    let rows = ledger_of(&t, &id).await;
    assert_eq!(kinds(&rows), [("hold", 0.7), ("release", 0.7), ("settle", 0.45)]);
    assert!(rows.iter().all(|r| r.2 == "kie"), "{rows:?}");
    assert_eq!((rows[1].3.clone(), rows[2].3.clone()), (json!({"why": "settled"}), json!({})), "a reported charge is not an estimate");
    assert_eq!(row["provider_cost_usd"].as_f64(), Some(0.45), "{row}");
    // the editor gets the video and none of this; the last frame is kept on the server only (decision 13)
    let seen = what_the_editor_sees(&t, &a, &id).await.to_lowercase();
    for word in ["kie", api.as_str(), files.as_str(), frame_hash.as_str(), "0.45", "0.7", "credit"] {
        assert!(!seen.contains(word), "the editor can see {word:?}: {seen}");
    }
}

#[tokio::test]
async fn kie_refusals_reach_the_editor_in_the_same_words() {
    let mut t = app().await;
    t.with_standin_kie(600).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    for (tag, code, reason, detail) in [
        ("#fail", "content_policy", "real_person", "501: The input image may contain a real person"),
        ("#refuse", "content_policy", "refused", "501: Content policy violation"),
        // a task Kie says failed for being busy, and no other account to take it: the same neutral words as Revana's
        ("#late-busy", "provider_busy", "busy", "500: Service busy, please try again later"),
    ] {
        let id = queued(&t, &a, &p, &format!("a cat {tag}")).await;
        let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
        assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some(code), Some(reason)), "{tag}: {row}");
        // Kie's own code and words stay on the server
        assert_eq!(row["provider_detail"].as_str(), Some(detail), "{tag}: {row}");
        assert!(row["finished_at"].is_string(), "{row}");
        // nothing was charged: the hold is released
        let rows = ledger_of(&t, &id).await;
        assert_eq!(kinds(&rows), [("hold", 0.7), ("release", 0.7)], "{tag}");
        assert_eq!(rows[1].3, json!({"why": "failed"}), "{tag}");
        let view = generation_view(&t.db, id.parse().unwrap()).await.unwrap();
        assert_eq!((view.error_code.as_deref(), view.error_reason.as_deref()), (Some(code), Some(reason)), "{tag}");
        let seen = what_the_editor_sees(&t, &a, &id).await.to_lowercase();
        for word in ["input image", "violation", "service busy", "kie"] {
            assert!(!seen.contains(word), "{tag}: the editor can see {word:?}: {seen}");
        }
    }
}

#[tokio::test]
async fn a_cut_off_create_on_kie_is_never_sent_again() {
    let mut t = app().await;
    let stats = t.with_standin_kie(3_000).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&id, 1, Duration::from_secs(10)).await;
    assert_eq!((stats.creates.load(Ordering::SeqCst), stats.jobs.load(Ordering::SeqCst)), (1, 1));
    // the worker stopped right after Kie took the create, before the task id was saved (ruling C18)
    t.stop_server().await;
    sqlx::query("UPDATE generations SET state = 5, provider_task_id = NULL, submitted_at = NULL, lease_until = NULL, lease_token = NULL WHERE id = $1::uuid")
        .bind(&id)
        .execute(&t.db)
        .await
        .unwrap();
    t.start_server().await;
    t.start_workers();
    let row = t.wait_state(&id, 3, Duration::from_secs(15)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("submit_unknown"), Some("unknown")), "{row}");
    // Kie has no idempotency key: the create is never sent again, so no second job
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((stats.creates.load(Ordering::SeqCst), stats.jobs.load(Ordering::SeqCst)), (1, 1));
    let rows = ledger_of(&t, &id).await;
    assert_eq!(kinds(&rows), [("hold", 0.7), ("release", 0.7)]);
}

#[tokio::test]
async fn kie_is_throttled_per_ten_seconds() {
    let mut t = app().await;
    let stats = t.with_standin_kie(60_000).await.stats.clone();
    let cfg = (*t.state.cfg).clone();
    admin::set_account(&t.db, &cfg, "standin-kie", &[], None, Some(2)).await.unwrap();
    let (a, p) = editor_with_project(&t).await;
    for i in 0..5 {
        queued(&t, &a, &p, &format!("cat {i}")).await;
    }
    t.start_workers();
    let creates = || stats.creates.load(Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(15);
    while creates() == 0 {
        assert!(Instant::now() < deadline, "nothing was sent");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let first = Instant::now();
    // two go out at once; the third only once the first has left the 10 s window
    let deadline = first + Duration::from_secs(25);
    while creates() < 3 {
        assert!(Instant::now() < deadline, "the third create never went out");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let third = first.elapsed();
    assert!(third >= Duration::from_millis(9_000), "the third create went out {third:?} after the first");
    t.stop_server().await;
    // never more than two in any 10 s (by the database's clock of each send)
    let mut sent: Vec<f64> = sqlx::query_scalar("SELECT extract(epoch FROM submitted_at)::float8 FROM generations WHERE submitted_at IS NOT NULL")
        .fetch_all(&t.db)
        .await
        .unwrap();
    sent.sort_by(f64::total_cmp);
    assert!((3..=4).contains(&sent.len()), "{sent:?}");
    for (i, s) in sent.iter().enumerate() {
        let within = sent[i..].iter().filter(|x| **x - s < 9.5).count();
        assert!(within <= 2, "{within} creates within 10 s of {s}: {sent:?}");
    }
    // the ones that waited spent no attempt
    let waiting: Vec<(i16, i32)> = sqlx::query_as("SELECT state, attempt FROM generations WHERE submitted_at IS NULL").fetch_all(&t.db).await.unwrap();
    assert_eq!(waiting.len(), 5 - sent.len());
    assert!(waiting.iter().all(|w| *w == (0, 0)), "{waiting:?}");
}
