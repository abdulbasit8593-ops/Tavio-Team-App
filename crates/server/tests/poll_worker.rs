mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use takes_providers::{OutFile, OutKind, Poll, ProviderError};
use takes_server::http::generations::generation_view;
use takes_server::{queue, worker};
use uuid::Uuid;

/// An editor `ann` with a project.
async fn editor_with_project(t: &TestApp) -> (TestUser, String) {
    editor_with_project_named(t, "ann").await
}

async fn editor_with_project_named(t: &TestApp, name: &str) -> (TestUser, String) {
    let a = t.editor(name).await;
    let p = t.project(&a, "Drops").await;
    (a, p)
}

async fn queued(t: &TestApp, user: &TestUser, project: &str, prompt: &str) -> String {
    let (s, g) = t.submit(user, project, prompt).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    g["id"].as_str().unwrap_or_else(|| panic!("a generation, got {g}")).to_string()
}

fn uuid(id: &str) -> Uuid {
    id.parse().expect("a generation id")
}

/// Everything an editor's app can receive about `id`: its `GenerationView` and the whole changes feed, as one string.
async fn what_the_editor_sees(t: &TestApp, user: &TestUser, id: &str) -> String {
    let view = generation_view(&t.db, uuid(id)).await.expect("the view");
    let (s, feed) = t.get(Some(&user.token), "/v1/changes?after=0").await;
    assert_eq!(s, StatusCode::OK, "{feed}");
    format!("{}\n{feed}", serde_json::to_string(&view).expect("the view as JSON"))
}

#[tokio::test]
async fn progress_rises_and_the_result_is_downloaded() {
    let mut t = app().await;
    // Revana reports no progress: the server's guess climbs with the seconds since the submit, so the job runs 2.5 s
    let (stats, api) = {
        let s = t.with_standin(2_500).await;
        (s.stats.clone(), s.api.trim_start_matches("http://").to_string())
    };
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    // watch the row while it runs
    let mut seen = BTreeSet::new();
    let deadline = Instant::now() + Duration::from_secs(15);
    let row = loop {
        let row = t.row(&id).await;
        match row["state"].as_u64() {
            Some(1) => {
                seen.insert(row["progress"].as_u64().expect("a progress"));
            }
            Some(7) => break row,
            Some(s @ (2..=4)) => panic!("ended in state {s}: {row}"),
            _ => {}
        }
        assert!(Instant::now() < deadline, "never downloaded: {row}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert!(seen.len() >= 2, "progress did not move while running: {seen:?}");
    assert!(seen.iter().all(|p| (1..=95).contains(p)), "progress left 1..=95 while running: {seen:?}");
    assert_eq!(row["progress"].as_i64(), Some(98), "{row}");
    assert_eq!(row["provider_cost_usd"].as_f64(), Some(0.45), "{row}");
    assert_eq!(row["attempt"].as_i64(), Some(0), "{row}");
    let done = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!(done["progress"].as_i64(), Some(100), "{done}");
    let original = worker::original_path(t.media.path(), uuid(&id));
    let hex = id.replace('-', "");
    assert!(original.ends_with(Path::new("original").join(&hex[..2]).join(format!("{id}.mp4"))), "{}", original.display());
    let tall = std::fs::read(&t.standin_samples()[0]).expect("the stand-in's tall sample");
    assert_eq!(std::fs::read(&original).expect("the original"), tall);
    assert!(files_under(&t.media.path().join("tmp")).is_empty(), "the download left files behind");
    // the saved result address stays on the server
    let detail = row["provider_detail"].as_str().expect("the saved addresses");
    assert!(detail.contains("/content"), "{detail}");
    let seen_by_editor = what_the_editor_sees(&t, &a, &id).await;
    assert!(!seen_by_editor.contains(&api) && !seen_by_editor.contains("127.0.0.1"), "{seen_by_editor}");
    assert!(!seen_by_editor.contains("/content") && !seen_by_editor.contains("0.45"), "{seen_by_editor}");
    assert_eq!(stats.creates.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_refusal_carries_the_real_person_reason() {
    let mut t = app().await;
    let (api, files) = {
        let s = t.with_standin(600).await;
        (s.api.trim_start_matches("http://").to_string(), s.files.trim_start_matches("http://").to_string())
    };
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat #fail").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(15)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("content_policy"), Some("real_person")), "{row}");
    assert_eq!(row["provider_detail"].as_str(), Some("content_policy: real_person"), "{row}");
    assert!(row["finished_at"].is_string(), "{row}");
    let view = generation_view(&t.db, uuid(&id)).await.expect("the view");
    assert_eq!(view.error_reason.as_deref(), Some("real_person"));
    let seen = what_the_editor_sees(&t, &a, &id).await;
    for word in ["revana", api.as_str(), files.as_str(), "127.0.0.1"] {
        assert!(!seen.to_lowercase().contains(word), "the editor can see {word:?}: {seen}");
    }
}

#[tokio::test]
async fn a_job_that_never_ends_times_out() {
    let mut t = app_with(|c| c.job_timeout = Duration::from_secs(1)).await;
    t.with_standin(600).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat #timeout").await;
    let row1 = t.wait_state(&id, 1, Duration::from_secs(10)).await;
    let started = Instant::now();
    let row = t.wait_state(&id, 3, Duration::from_secs(4)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("timeout"), Some("timeout")), "{row}");
    assert!(started.elapsed() < Duration::from_secs(4));
    assert!(row["finished_at"].is_string(), "{row}");
    assert_eq!(row["provider_task_id"], row1["provider_task_id"]);
}

#[tokio::test]
async fn a_restart_resumes_polling_and_never_submits_twice() {
    let mut t = app().await;
    let stats = t.with_standin(3_000).await.stats.clone();
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let running = t.wait_state(&id, 1, Duration::from_secs(10)).await;
    t.stop_server().await;
    // the stand-in keeps working on the job while the server is down
    let polls_before = stats.polls.load(Ordering::SeqCst);
    assert_eq!(t.row(&id).await["state"].as_i64(), Some(1));
    t.start_server().await;
    t.start_workers();
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!(stats.creates.load(Ordering::SeqCst), 1, "the job was sent again");
    assert_eq!(stats.jobs.load(Ordering::SeqCst), 1);
    assert!(stats.polls.load(Ordering::SeqCst) > polls_before, "the new server never polled");
    assert_eq!(row["provider_task_id"], running["provider_task_id"]);
    assert!(worker::original_path(t.media.path(), uuid(&id)).is_file());
}

#[tokio::test]
async fn a_provider_error_code_is_not_shown_to_the_editor() {
    let mut t = app().await;
    t.with_standin(600).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat #error").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(15)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_error"), Some("error")), "{row}");
    assert!(row["provider_detail"].as_str().is_some_and(|d| d.contains("processing_failed")), "{row}");
    let seen = what_the_editor_sees(&t, &a, &id).await;
    assert!(!seen.contains("processing_failed") && !seen.contains("processing"), "{seen}");
}

#[tokio::test]
async fn waiting_and_failed_polls_spend_no_attempt() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![
                Ok(Poll::Queued),
                Ok(Poll::Queued),
                Err(ProviderError::Network("cut off".into())),
                Err(ProviderError::Auth),
                Err(ProviderError::Busy { retry_after: None }),
                Err(ProviderError::Other("odd answer".into())),
                Ok(Poll::Running { progress: Some(250) }),
                Ok(FakeProvider::succeeded(1)),
            ])
            .with_outputs(vec![video.clone()]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(20)).await;
    assert_eq!(fake.polls(), 8);
    assert_eq!((row["attempt"].as_i64(), row["error_code"].as_str()), (Some(0), None), "{row}");
    assert_eq!(row["provider_cost_usd"].as_f64(), Some(0.3), "{row}");
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), uuid(&id))).unwrap(), video);
}

#[tokio::test]
async fn the_provider_progress_is_kept_inside_1_to_95() {
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::new().polling(vec![Ok(Poll::Running { progress: Some(100) })]));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while t.row(&id).await["progress"].as_i64() != Some(95) {
        assert!(Instant::now() < deadline, "progress never reached 95: {}", t.row(&id).await);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // written only when it changes: polls go on, and the row's seq stays where it is
    let seq = t.row(&id).await["seq"].as_i64();
    let polls = fake.polls();
    while fake.polls() < polls + 3 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["progress"].as_i64(), row["seq"].as_i64()), (Some(1), Some(95), seq), "{row}");
}

#[tokio::test]
async fn a_download_that_keeps_failing_spends_its_attempts_then_fails_and_leaves_nothing() {
    let mut t = app_with(|c| c.max_attempts = 3).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![b"video bytes".to_vec()]).fetch_failing_first(100));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_error"), Some("error")), "{row}");
    assert!(row["provider_detail"].as_str().is_some_and(|d| d.contains("broke off")), "{row}");
    assert_eq!(fake.fetches(), 3);
    assert!(!worker::original_path(t.media.path(), uuid(&id)).exists());
    assert!(files_under(&t.media.path().join("tmp")).is_empty(), "the failed download left files behind");
    assert!(files_under(&t.media.path().join("original")).is_empty());
}

#[tokio::test]
async fn a_download_cut_off_twice_by_the_network_is_tried_again_later_and_finishes() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video.clone()]).fetch_failing_first(2));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!(fake.fetches(), 3);
    // the two cut-off tries spent attempts of the download; `downloaded` then starts processing's own budget (Task 8)
    assert_eq!((row["attempt"].as_i64(), row["error_code"].as_str()), (Some(0), None), "{row}");
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), uuid(&id))).unwrap(), video);
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
}

#[tokio::test]
async fn a_download_answered_500_is_tried_again_later() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let e = ProviderError::Http { status: 500, message: "the provider answered 500".into() };
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video.clone()]).fetch_failing_first_with(1, e));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    // processing starts with a fresh retry budget (`downloaded` resets it, Task 8)
    assert_eq!((fake.fetches(), row["attempt"].as_i64()), (2, Some(0)), "{row}");
}

#[tokio::test]
async fn a_busy_download_waits_as_long_as_the_provider_asks() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let e = ProviderError::Busy { retry_after: Some(Duration::from_millis(10)) };
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video.clone()]).fetch_failing_first_with(1, e));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let deadline = Instant::now() + Duration::from_secs(15);
    while fake.fetches() < 1 {
        assert!(Instant::now() < deadline, "no download was tried");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // the backoff for a first retry is 2 s; the provider asked for 10 ms
    let first = Instant::now();
    while fake.fetches() < 2 {
        assert!(first.elapsed() < Duration::from_millis(1500), "the retry waited the backoff, not the provider's Retry-After");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    t.wait_state(&id, 2, Duration::from_secs(20)).await;
}

#[tokio::test]
async fn a_download_the_server_will_not_fetch_fails_at_once() {
    for e in [ProviderError::TooLarge { limit: 10 }, ProviderError::BadUrl("the provider gave an address inside a private network".into())] {
        let mut t = app().await;
        let fake = Arc::new(FakeProvider::new().finishing_with(vec![b"video bytes".to_vec()]).fetch_failing_first_with(100, e.clone()));
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project(&t).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat").await;
        let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
        assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{e:?}: {row}");
        assert_eq!(fake.fetches(), 1, "{e:?}: a definite no is not tried again");
        assert!(files_under(&t.media.path().join("tmp")).is_empty());
    }
}

#[tokio::test]
async fn a_download_with_no_credit_is_tried_again_later() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video]).fetch_failing_first_with(1, ProviderError::NoCredit));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    // processing starts with a fresh retry budget (`downloaded` resets it, Task 8)
    assert_eq!((fake.fetches(), row["attempt"].as_i64()), (2, Some(0)), "{row}");
}

#[tokio::test]
async fn the_worker_passes_the_configured_limits_to_the_download() {
    // a result larger than TAKES_MAX_OUTPUT_BYTES is refused by the adapter and fails as bad_output
    let mut t = app_with(|c| c.max_output_bytes = 1000).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![vec![1u8; 1001]]));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{row}");
    assert_eq!(fake.fetches(), 1);
}

#[tokio::test]
async fn a_download_answered_404_fails_at_once() {
    let mut t = app().await;
    let e = ProviderError::Http { status: 404, message: "the provider answered 404".into() };
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![b"video bytes".to_vec()]).fetch_failing_first_with(100, e));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{row}");
    assert_eq!(fake.fetches(), 1);
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
}

#[tokio::test]
async fn a_poll_error_past_the_time_out_is_polled_again() {
    // every poll is past the time-out: only a real Queued or Running answer may end it as timed out
    let mut t = app_with(|c| c.job_timeout = Duration::ZERO).await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![
                Err(ProviderError::Network("cut off".into())),
                Err(ProviderError::Busy { retry_after: None }),
                Ok(FakeProvider::succeeded(1)),
            ])
            .with_outputs(vec![video]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(20)).await;
    assert_eq!((fake.polls(), row["error_code"].as_str()), (3, None), "{row}");
}

#[tokio::test]
async fn poll_errors_past_the_time_out_get_a_bounded_grace() {
    let mut t = app_with(|c| {
        c.job_timeout = Duration::ZERO;
        c.max_attempts = 3;
    })
    .await;
    let fake = Arc::new(FakeProvider::new().polling(vec![Err(ProviderError::Network("cut off".into()))]));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("timeout"), Some("timeout")), "{row}");
    assert_eq!(fake.polls(), 3);
}

#[tokio::test]
async fn an_empty_result_fails_at_once() {
    let mut t = app().await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![Vec::new()]));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{row}");
    assert_eq!(fake.fetches(), 1);
    assert!(!worker::original_path(t.media.path(), uuid(&id)).exists());
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
}

#[tokio::test]
async fn every_returned_file_is_kept() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video.clone(), b"its last frame".to_vec()]));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(20)).await;
    let gid = uuid(&id);
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), gid)).unwrap(), video);
    assert_eq!(std::fs::read(worker::extra_path(t.media.path(), gid, 1)).unwrap(), b"its last frame");
    let saved: Value = serde_json::from_str(row["provider_detail"].as_str().expect("the saved addresses")).expect("JSON");
    assert_eq!(saved["files"].as_array().map(Vec::len), Some(2), "{saved}");
}

/// A small JPEG of `w` x `h`.
fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([200, 90, 30]));
    image::codecs::jpeg::JpegEncoder::new(&mut out).encode_image(&img).expect("encode a test jpeg");
    out
}

fn file(kind: OutKind, n: usize) -> OutFile {
    OutFile { kind, url: format!("http://fake.invalid/result/{n}") }
}

/// Every `<id>.last*.jpg` under the media folder's `original/`.
fn last_frames_on_disk(t: &TestApp, id: &str) -> Vec<std::path::PathBuf> {
    files_under(&t.media.path().join("original")).into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{id}.last")))).collect()
}

#[tokio::test]
async fn a_last_frame_is_kept_as_its_own_output() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let picture = jpeg(64, 36);
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![Ok(FakeProvider::succeeded_with(vec![file(OutKind::Video, 0), file(OutKind::LastFrame, 1)]))])
            .with_outputs(vec![video.clone(), picture.clone()]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(20)).await;
    assert_eq!(row["error_code"].as_str(), None, "{row}");
    let gid = uuid(&id);
    let outputs: Vec<(String, i32, i32, i32, String)> =
        sqlx::query_as("SELECT kind, ord, width, height, path FROM outputs WHERE generation_id = $1 ORDER BY kind, ord").bind(gid).fetch_all(&t.db).await.unwrap();
    let kinds: Vec<(&str, i32)> = outputs.iter().map(|o| (o.0.as_str(), o.1)).collect();
    assert_eq!(kinds, [("last_frame", 0), ("original", 0), ("poster", 0), ("preview", 0), ("proxy", 0)], "{outputs:?}");
    let last = &outputs[0];
    assert_eq!((last.2, last.3), (64, 36));
    assert!(last.4.ends_with(&format!("{id}.last0.jpg")), "{}", last.4);
    // the saved file is the provider's, on disk, and the original is still the video
    assert_eq!(std::fs::read(t.media.path().join(&last.4)).unwrap(), picture);
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), gid)).unwrap(), video);
    assert_eq!(fake.fetches(), 1);
    let saw = what_the_editor_sees(&t, &a, &id).await;
    for word in ["last_frame", "last0", "last frame", ".jpg"] {
        assert!(!saw.contains(word), "the editor can see \"{word}\": {saw}");
    }
}

#[tokio::test]
async fn a_broken_last_frame_never_fails_the_video() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    for (name, bytes) in [("html", b"<html>".to_vec()), ("empty", Vec::new())] {
        let fake = Arc::new(
            FakeProvider::new()
                .polling(vec![Ok(FakeProvider::succeeded_with(vec![file(OutKind::Video, 0), file(OutKind::LastFrame, 1)]))])
                .with_outputs(vec![video.clone(), bytes]),
        );
        t.route_to(fake.clone()).await;
        let (a, p) = editor_with_project_named(&t, name).await;
        t.start_workers();
        let id = queued(&t, &a, &p, "a cat").await;
        let row = t.wait_state(&id, 2, Duration::from_secs(20)).await;
        assert_eq!(row["error_code"].as_str(), None, "{name}: {row}");
        let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM outputs WHERE generation_id = $1").bind(uuid(&id)).fetch_all(&t.db).await.unwrap();
        assert!(!kinds.iter().any(|k| k == "last_frame"), "{name}: {kinds:?}");
        assert_eq!(kinds.iter().filter(|k| *k == "original").count(), 1, "{name}");
        // C16: no <id>.last*.jpg is left (the video's original stays under original/)
        assert!(last_frames_on_disk(&t, &id).is_empty(), "{name}: {:?}", last_frames_on_disk(&t, &id));
        assert!(worker::original_path(t.media.path(), uuid(&id)).is_file());
        assert!(files_under(&t.media.path().join("tmp")).is_empty());
    }
}

/// A last frame that cannot be had never costs the paid video: it reaches state 2 with its original and no last frame.
async fn assert_video_kept_without_last_frame(t: &TestApp, fake: &FakeProvider, id: &str, video: &[u8]) {
    let row = t.wait_state(id, 2, Duration::from_secs(20)).await;
    assert_eq!(row["error_code"].as_str(), None, "{row}");
    assert_eq!(fake.fetches(), 1, "one download, no retry");
    let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM outputs WHERE generation_id = $1").bind(uuid(id)).fetch_all(&t.db).await.unwrap();
    assert!(!kinds.iter().any(|k| k == "last_frame"), "{kinds:?}");
    assert_eq!(kinds.iter().filter(|k| *k == "original").count(), 1);
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), uuid(id))).unwrap(), video);
    assert!(last_frames_on_disk(t, id).is_empty(), "{:?}", last_frames_on_disk(t, id));
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
}

#[tokio::test]
async fn a_last_frame_over_the_image_limit_does_not_fail_the_video() {
    let mut t = app_with(|c| c.max_frame_bytes = 100).await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![Ok(FakeProvider::succeeded_with(vec![file(OutKind::Video, 0), file(OutKind::LastFrame, 1)]))])
            .with_outputs(vec![video.clone(), vec![7u8; 101]]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    assert_video_kept_without_last_frame(&t, &fake, &id, &video).await;
}

#[tokio::test]
async fn a_last_frame_that_answers_404_does_not_fail_the_video() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![Ok(FakeProvider::succeeded_with(vec![file(OutKind::Video, 0), file(OutKind::LastFrame, 1)]))])
            .with_outputs(vec![video.clone(), jpeg(8, 8)])
            .with_missing(vec![1]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    assert_video_kept_without_last_frame(&t, &fake, &id, &video).await;
}

#[tokio::test]
async fn a_webp_last_frame_is_not_kept_as_a_jpeg() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let mut webp = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([1, 2, 3]))).write_to(&mut std::io::Cursor::new(&mut webp), image::ImageFormat::WebP).expect("encode a test webp");
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![Ok(FakeProvider::succeeded_with(vec![file(OutKind::Video, 0), file(OutKind::LastFrame, 1)]))])
            .with_outputs(vec![video.clone(), webp]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    assert_video_kept_without_last_frame(&t, &fake, &id, &video).await;
}

#[tokio::test]
async fn a_result_without_a_video_is_bad_output() {
    let mut t = app().await;
    let fake = Arc::new(
        FakeProvider::new().polling(vec![Ok(FakeProvider::succeeded_with(vec![file(OutKind::LastFrame, 0)]))]).with_outputs(vec![jpeg(64, 36)]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(10)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{row}");
    assert_eq!(fake.fetches(), 0, "nothing is fetched when there is no video");
    assert!(!worker::original_path(t.media.path(), uuid(&id)).exists());
    assert!(last_frames_on_disk(&t, &id).is_empty());
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM outputs WHERE generation_id = $1").bind(uuid(&id)).fetch_one(&t.db).await.unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn a_last_frame_before_the_video_and_a_second_video_are_numbered_apart() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(
        FakeProvider::new()
            .polling(vec![Ok(FakeProvider::succeeded_with(vec![file(OutKind::LastFrame, 0), file(OutKind::Video, 1), file(OutKind::Video, 2), file(OutKind::LastFrame, 3)]))])
            .with_outputs(vec![jpeg(8, 8), video.clone(), b"second".to_vec(), jpeg(16, 12)]),
    );
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&id, 2, Duration::from_secs(20)).await;
    let gid = uuid(&id);
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), gid)).unwrap(), video);
    assert_eq!(std::fs::read(worker::extra_path(t.media.path(), gid, 1)).unwrap(), b"second");
    let frames: Vec<(i32, i32, i32)> =
        sqlx::query_as("SELECT ord, width, height FROM outputs WHERE generation_id = $1 AND kind = 'last_frame' ORDER BY ord").bind(gid).fetch_all(&t.db).await.unwrap();
    assert_eq!(frames, [(0, 8, 8), (1, 16, 12)]);
    assert_eq!(last_frames_on_disk(&t, &id).len(), 2);
}

#[tokio::test]
async fn a_long_download_keeps_its_lease() {
    // the test lease is 2 s: a 3 s download outlasts it and is renewed, so no second worker downloads it again
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video.clone()]).slow_fetch(Duration::from_secs(3)));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&id, 2, Duration::from_secs(25)).await;
    assert_eq!(fake.fetches(), 1);
    assert_eq!(std::fs::read(worker::original_path(t.media.path(), uuid(&id))).unwrap(), video);
}

#[tokio::test]
async fn a_lost_lease_mid_download_moves_nothing_and_writes_nothing() {
    let t = app().await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![b"video bytes".to_vec()]).slow_fetch(Duration::from_secs(4)));
    t.route_to(fake.clone()).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    // by hand: submit, then the poll that finds it done
    worker::step(&t.state, t.claim_row(&id).await).await.expect("the submit");
    worker::step(&t.state, t.claim_row(&id).await).await.expect("the poll");
    assert_eq!(t.row(&id).await["state"].as_i64(), Some(6));
    let c = t.claim_row(&id).await;
    let st = t.state.clone();
    let download = tokio::spawn(async move { worker::step(&st, c).await });
    // the first half of the file is down
    let tmp = t.media.path().join("tmp");
    let deadline = Instant::now() + Duration::from_secs(5);
    while files_under(&tmp).is_empty() {
        assert!(Instant::now() < deadline, "the download never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // another worker takes the row over
    let other = Uuid::new_v4();
    sqlx::query("UPDATE generations SET lease_token = $2, lease_until = now() + interval '1 minute' WHERE id = $1")
        .bind(uuid(&id))
        .bind(other)
        .execute(&t.db)
        .await
        .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(3), download).await.expect("the step stops once its lease is gone");
    assert!(ended.expect("the step task").is_err(), "a step that lost its lease reports it");
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["progress"].as_i64()), (Some(6), Some(96)), "{row}");
    assert_eq!(row["lease_token"].as_str(), Some(other.to_string().as_str()));
    assert!(!worker::original_path(t.media.path(), uuid(&id)).exists(), "a step without the lease moved the file");
    assert!(files_under(&tmp).is_empty(), "the cut-off download left files behind");
}

#[tokio::test]
async fn the_time_since_submit_comes_from_the_database() {
    let t = app().await;
    t.route_to(Arc::new(FakeProvider::new())).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    // the database's clock says it was sent 90 s ago, whatever the server's clock says
    sqlx::query("UPDATE generations SET state = 1, provider_task_id = 'x', submitted_at = clock_timestamp() - interval '90 seconds' WHERE id = $1")
        .bind(uuid(&id))
        .execute(&t.db)
        .await
        .unwrap();
    let c = t.claim_row(&id).await;
    let since = c.since_submit.expect("a time since the submit");
    assert!((Duration::from_secs(89)..Duration::from_secs(95)).contains(&since), "{since:?}");
    // out of the way for a minute
    queue::later(&t.db, &c.lease(), Duration::from_secs(60)).await.unwrap();
    // never sent: no time
    let fresh = queued(&t, &a, &p, "a dog").await;
    assert_eq!(t.claim_row(&fresh).await.since_submit, None);
}
