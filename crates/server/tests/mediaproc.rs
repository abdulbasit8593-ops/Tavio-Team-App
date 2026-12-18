mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use common::*;
use takes_core::types::{Hash128, MediaKind};
use takes_server::http::generations::generation_view;
use takes_server::mediaproc::{check_tools, faststart, poster_size, preview_size, probe, process, ProcessError};
use takes_server::{queue, worker, Config};
use uuid::Uuid;

/// Settings for calling `mediaproc` directly (no database is used).
fn cfg_for(dir: &Path) -> Config {
    Config::for_tests("postgres://unused/takes".to_string(), dir.to_path_buf())
}

fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

async fn size_of(p: &Path) -> (u32, u32) {
    let probe = probe(&cfg_for(Path::new(".")), p).await.expect("a readable video");
    (probe.width, probe.height)
}

/// The longest time between two keyframes of the video at `p`, in seconds.
async fn max_keyframe_gap_s(p: &Path) -> f64 {
    let out = tokio::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v", "-skip_frame", "nokey", "-show_frames", "-show_entries", "frame=pts_time", "-of", "csv=p=0"])
        .arg(p)
        .output()
        .await
        .expect("ffprobe runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let times: Vec<f64> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().trim_end_matches(',').parse().ok())
        .collect();
    assert!(times.len() >= 2, "too few keyframes to measure: {times:?}");
    times.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max)
}

/// Shared rows of `outputs` for one generation, ordered by kind and ord.
#[derive(Debug, sqlx::FromRow)]
struct OutRow {
    kind: String,
    ord: i32,
    hash: Vec<u8>,
    path: String,
    bytes: i64,
    width: i32,
    height: i32,
    thumbhash: Option<Vec<u8>>,
}

async fn outputs_of(t: &TestApp, id: &str) -> Vec<OutRow> {
    sqlx::query_as("SELECT kind, ord, hash, path, bytes, width, height, thumbhash FROM outputs WHERE generation_id = $1::uuid ORDER BY kind, ord")
        .bind(id)
        .fetch_all(&t.db)
        .await
        .expect("read the outputs")
}

async fn editor_with_project(t: &TestApp) -> (TestUser, String) {
    let a = t.editor("ann").await;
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

/// `media/original/<2 hex>/<id>.mp4` as the `outputs.path` column holds it (relative to the media folder).
fn rel_original(id: &str) -> String {
    let hex = id.replace('-', "");
    format!("original/{}/{id}.mp4", &hex[..2])
}

#[tokio::test]
async fn the_three_files_have_the_promised_shape() {
    let dir = tempfile::Builder::new().prefix("mediaproc ").tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let cfg = cfg_for(dir.path());
    let p = process(&cfg, &tiny_mp4(dir.path(), 5, 720, 1280, true).await, &work, true).await.unwrap();
    assert!(faststart(&read(&p.proxy)) && faststart(&read(&p.preview)));
    assert_eq!(size_of(&p.proxy).await, (720, 1280));
    assert_eq!(size_of(&p.preview).await, (360, 640));
    assert_eq!(p.poster_size, (270, 480));
    assert_eq!(image::image_dimensions(&p.poster).expect("the poster is a picture"), (270, 480));
    assert!(probe(&cfg, &p.proxy).await.unwrap().has_audio && !probe(&cfg, &p.preview).await.unwrap().has_audio);
    assert!(max_keyframe_gap_s(&p.proxy).await <= 1.01);
    assert!(!p.thumbhash.is_empty() && p.thumbhash.len() <= 28, "{:?}", p.thumbhash);
    assert_eq!((p.probe.width, p.probe.height, p.probe.has_audio, p.probe.has_video), (720, 1280, true, true));
    assert!((4900..=5100).contains(&p.probe.duration_ms), "{}", p.probe.duration_ms);
    // every file is in the work folder, with the extension its demuxer is forced from
    for (f, name) in [(&p.proxy, "proxy.mp4"), (&p.preview, "preview.mp4"), (&p.poster, "poster.webp")] {
        assert_eq!(f, &work.join(name));
    }
    assert_eq!(preview_size(1680, 720), (840, 360));
    assert_eq!(poster_size(1280, 720), (480, 270));
}

#[tokio::test]
async fn sound_off_gives_a_silent_proxy() {
    let dir = tempfile::Builder::new().prefix("mediaproc ").tempdir().unwrap();
    let cfg = cfg_for(dir.path());
    let clip = tiny_mp4(dir.path(), 2, 1280, 720, true).await;
    assert!(probe(&cfg, &clip).await.unwrap().has_audio, "the clip itself has sound");
    let off = dir.path().join("off");
    std::fs::create_dir_all(&off).unwrap();
    let p = process(&cfg, &clip, &off, false).await.unwrap();
    assert!(!probe(&cfg, &p.proxy).await.unwrap().has_audio);
    assert!(!p.probe.has_audio);
    assert_eq!((p.probe.width, p.probe.height), (1280, 720));
    assert_eq!(size_of(&p.preview).await, (640, 360));
    assert_eq!(p.poster_size, (480, 270));
    // sound asked for, but the clip has none: a silent proxy, not an error
    let silent = tiny_mp4(dir.path(), 2, 1280, 720, false).await;
    let on = dir.path().join("on");
    std::fs::create_dir_all(&on).unwrap();
    let p = process(&cfg, &silent, &on, true).await.unwrap();
    assert!(!p.probe.has_audio);
}

#[tokio::test]
async fn something_that_is_not_a_video_cannot_be_processed() {
    let dir = tempfile::Builder::new().prefix("mediaproc ").tempdir().unwrap();
    let cfg = cfg_for(dir.path());
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let html = dir.path().join("0.mp4");
    std::fs::write(&html, b"<html>error</html>").unwrap();
    assert!(matches!(process(&cfg, &html, &work, true).await, Err(ProcessError::Unreadable(_))));
    // a sound file has no video stream
    let wav = dir.path().join("beep.mp4");
    let made = tokio::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "aac", "-y"])
        .arg(&wav)
        .status()
        .await
        .unwrap();
    assert!(made.success());
    match process(&cfg, &wav, &work, true).await {
        Err(ProcessError::Unreadable(e)) => assert!(e.contains("video"), "{e}"),
        other => panic!("an audio file is unreadable as a video: {other:?}"),
    }
}

#[tokio::test]
async fn a_tool_that_cannot_start_is_the_servers_fault() {
    let dir = tempfile::Builder::new().prefix("mediaproc ").tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let clip = tiny_mp4(dir.path(), 1, 180, 320, false).await;
    for (ffmpeg, ffprobe) in [(missing_tool("ffmpeg"), "ffprobe".to_string()), ("ffmpeg".to_string(), missing_tool("ffprobe"))] {
        let mut cfg = cfg_for(dir.path());
        (cfg.ffmpeg, cfg.ffprobe) = (ffmpeg, ffprobe);
        match process(&cfg, &clip, &work, true).await {
            Err(ProcessError::Server(e)) => assert!(e.contains("could not start"), "{e}"),
            other => panic!("a missing tool is the server's fault: {other:?}"),
        }
    }
}

#[tokio::test]
async fn the_tools_are_checked_before_the_server_starts() {
    let dir = tempfile::Builder::new().prefix("mediaproc ").tempdir().unwrap();
    let cfg = cfg_for(dir.path());
    check_tools(&cfg).await.expect("ffmpeg and ffprobe on PATH run");
    for (field, variable) in [("ffmpeg", "TAKES_FFMPEG"), ("ffprobe", "TAKES_FFPROBE")] {
        let mut bad = cfg.clone();
        if field == "ffmpeg" {
            bad.ffmpeg = missing_tool(field);
        } else {
            bad.ffprobe = missing_tool(field);
        }
        let e = check_tools(&bad).await.expect_err("a missing tool stops the start");
        assert!(e.contains(field) && e.contains(variable), "{e}");
        assert!(!e.contains('\n'), "one line: {e:?}");
    }
    // a program that starts but fails (here: a folder is not a program) is refused as well
    let mut broken = cfg.clone();
    broken.ffprobe = dir.path().to_string_lossy().into_owned();
    let e = check_tools(&broken).await.expect_err("a broken ffprobe stops the start");
    assert!(e.contains("TAKES_FFPROBE") && !e.contains('\n'), "{e}");
}

#[tokio::test]
async fn a_finished_job_has_four_outputs_and_matching_hashes() {
    let mut t = app().await;
    let (api, files) = {
        let s = t.with_standin(300).await;
        (s.api.trim_start_matches("http://").to_string(), s.files.trim_start_matches("http://").to_string())
    };
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!(row["progress"].as_i64(), Some(100), "{row}");
    assert!(row["finished_at"].is_string(), "{row}");
    assert_eq!((row["width"].as_i64(), row["height"].as_i64()), (Some(720), Some(1280)), "{row}");
    assert!((900..=1100).contains(&row["duration_ms"].as_i64().unwrap_or(0)), "{row}");
    // the stand-in's sample is silent, so the proxy is too, although the request asked for sound
    assert_eq!(row["has_audio"].as_bool(), Some(false), "{row}");
    assert!(row["lease_token"].is_null(), "{row}");

    let outs = outputs_of(&t, &id).await;
    let kinds: Vec<&str> = outs.iter().map(|o| o.kind.as_str()).collect();
    assert_eq!(kinds, ["original", "poster", "preview", "proxy"]);
    assert!(outs.iter().all(|o| o.ord == 0));
    // the original keeps its own place and hash
    let original_file = worker::original_path(t.media.path(), uuid(&id));
    let original_bytes = read(&original_file);
    assert_eq!(original_bytes, read(&t.standin_samples()[0]));
    let o = &outs[0];
    assert_eq!((o.hash.as_slice(), o.path.as_str(), o.bytes), (&Hash128::of(&original_bytes).0[..], rel_original(&id).as_str(), original_bytes.len() as i64));
    assert_eq!(t.media.path().join(&o.path), original_file);

    let view = generation_view(&t.db, uuid(&id)).await.expect("the view");
    assert_eq!((view.state, view.progress, view.width, view.height), (2, 100, 720, 1280));
    for (kind, hex, row) in [(MediaKind::Poster, &view.poster, &outs[1]), (MediaKind::Preview, &view.preview, &outs[2]), (MediaKind::Proxy, &view.proxy, &outs[3])] {
        let hex = hex.as_deref().unwrap_or_else(|| panic!("no {kind:?} in the view"));
        assert_eq!(hex.len(), 32, "{hex}");
        let hash = Hash128::from_hex(hex).expect("32 hex");
        let stored = t.state.store.path(kind, hash);
        assert_eq!(Hash128::of(&read(&stored)), hash, "{kind:?}");
        assert_eq!(row.hash, hash.0.to_vec(), "{kind:?}");
        assert_eq!(t.media.path().join(&row.path), stored, "{kind:?}");
        assert_eq!(row.bytes, read(&stored).len() as i64, "{kind:?}");
    }
    assert_eq!((outs[1].width, outs[1].height), (270, 480));
    assert_eq!((outs[2].width, outs[2].height), (360, 640));
    assert_eq!((outs[3].width, outs[3].height), (720, 1280));
    let th = base64::engine::general_purpose::STANDARD.decode(view.thumbhash.as_deref().expect("a thumbhash")).expect("base64");
    assert!(!th.is_empty() && th.len() <= 28, "{th:?}");
    assert_eq!(outs[1].thumbhash.as_deref(), Some(&th[..]));
    assert!(outs.iter().filter(|o| o.kind != "poster").all(|o| o.thumbhash.is_none()));
    assert!(files_under(&t.media.path().join("tmp")).is_empty(), "processing left files behind");
    // nothing of the provider reaches the editor
    let (s, feed) = t.get(Some(&a.token), "/v1/changes?after=0").await;
    assert_eq!(s, StatusCode::OK);
    let seen = format!("{}\n{feed}", serde_json::to_string(&view).unwrap()).to_lowercase();
    for word in [api.as_str(), files.as_str(), "127.0.0.1", "revana", "/content", "0.45", "original/"] {
        assert!(!seen.contains(word), "the editor can see {word:?}: {seen}");
    }
}

#[tokio::test]
async fn a_result_that_is_not_a_video_fails_as_bad_output() {
    let mut t = app().await;
    t.with_standin(300).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat #garbage").await;
    let row = t.wait_state(&id, 3, Duration::from_secs(30)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("bad_output"), Some("unreadable")), "{row}");
    assert!(row["finished_at"].is_string(), "{row}");
    assert!(outputs_of(&t, &id).await.is_empty());
    assert!(files_under(&t.media.path().join("tmp")).is_empty(), "the failed step left files behind");
    for kind in ["poster", "preview", "proxy"] {
        assert!(files_under(&t.media.path().join(kind)).is_empty(), "{kind} files were stored for a failed result");
    }
    // the tool's words stay on the server
    let detail = row["provider_detail"].as_str().expect("a detail for the server log").to_string();
    let view = serde_json::to_string(&generation_view(&t.db, uuid(&id)).await.unwrap()).unwrap();
    assert!(!view.contains(&detail) && !view.contains("ffprobe") && !view.contains("ffmpeg"), "{view}");
}

#[tokio::test]
async fn extra_result_files_are_recorded_beside_the_original() {
    let mut t = app().await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video.clone(), b"its last frame".to_vec()]));
    t.route_to(fake).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    t.wait_state(&id, 2, Duration::from_secs(30)).await;
    let outs = outputs_of(&t, &id).await;
    let kinds: Vec<(&str, i32)> = outs.iter().map(|o| (o.kind.as_str(), o.ord)).collect();
    assert_eq!(kinds, [("original", 0), ("original", 1), ("poster", 0), ("preview", 0), ("proxy", 0)]);
    assert_eq!(outs[0].hash, Hash128::of(&video).0.to_vec());
    let extra = &outs[1];
    assert_eq!(extra.hash, Hash128::of(b"its last frame").0.to_vec());
    assert_eq!(extra.bytes, 14);
    assert_eq!(t.media.path().join(&extra.path), worker::extra_path(t.media.path(), uuid(&id), 1));
    // the view shows the processed video only
    let view = generation_view(&t.db, uuid(&id)).await.unwrap();
    assert_eq!((view.width, view.height), (180, 320));
}

#[tokio::test]
async fn a_lost_lease_mid_processing_writes_nothing() {
    let t = app().await;
    // long enough that the takeover lands while the proxy is being made
    let video = tiny_mp4_bytes(10, 720, 1280, true).await;
    let fake = Arc::new(FakeProvider::new().finishing_with(vec![video]));
    t.route_to(fake).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    // by hand: submit, poll, download
    for _ in 0..3 {
        worker::step(&t.state, t.claim_row(&id).await).await.expect("a step");
    }
    assert_eq!(t.row(&id).await["state"].as_i64(), Some(7));
    let c = t.claim_row(&id).await;
    let st = t.state.clone();
    let processing = tokio::spawn(async move { worker::step(&st, c).await });
    let tmp = t.media.path().join("tmp");
    let deadline = Instant::now() + Duration::from_secs(10);
    while files_under(&tmp).is_empty() {
        assert!(Instant::now() < deadline, "processing never started");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let other = Uuid::new_v4();
    sqlx::query("UPDATE generations SET lease_token = $2, lease_until = now() + interval '1 minute' WHERE id = $1")
        .bind(uuid(&id))
        .bind(other)
        .execute(&t.db)
        .await
        .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(10), processing).await.expect("the step stops once its lease is gone");
    assert!(ended.expect("the step task").is_err(), "a step that lost its lease reports it");
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["progress"].as_i64()), (Some(7), Some(98)), "{row}");
    assert_eq!(row["lease_token"].as_str(), Some(other.to_string().as_str()));
    assert!(outputs_of(&t, &id).await.is_empty());
    assert!(files_under(&tmp).is_empty(), "the cut-off step left files behind");
    for kind in ["poster", "preview", "proxy"] {
        assert!(files_under(&t.media.path().join(kind)).is_empty(), "a step without the lease stored {kind} files");
    }
}

#[tokio::test]
async fn finishing_without_the_lease_writes_no_row_and_no_outputs() {
    let t = app().await;
    t.route_to(Arc::new(FakeProvider::new())).await;
    let (a, p) = editor_with_project(&t).await;
    let id = queued(&t, &a, &p, "a cat").await;
    let ours = Uuid::new_v4();
    sqlx::query("UPDATE generations SET state = 7, progress = 98, lease_token = $2, lease_until = now() + interval '1 minute' WHERE id = $1")
        .bind(uuid(&id))
        .bind(ours)
        .execute(&t.db)
        .await
        .unwrap();
    let seq = t.row(&id).await["seq"].as_i64();
    let output = |kind: &'static str, n: u8| queue::Output {
        kind,
        ord: 0,
        hash: Hash128::of(&[n]),
        path: format!("{kind}/x"),
        bytes: 1,
        width: 2,
        height: 4,
        duration_ms: 1000,
        thumbhash: (kind == "poster").then(|| vec![1, 2, 3]),
    };
    let done = queue::Finished {
        width: 2,
        height: 4,
        duration_ms: 1000,
        has_audio: true,
        outputs: vec![output("original", 0), output("poster", 1), output("preview", 2), output("proxy", 3)],
    };
    let stale = queue::Lease { id: uuid(&id), token: Uuid::new_v4() };
    assert!(!queue::finished(&t.db, &stale, &done).await.unwrap(), "a stale lease wrote");
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["seq"].as_i64()), (Some(7), seq), "{row}");
    assert!(outputs_of(&t, &id).await.is_empty());
    // the holder's write is one change: the row and its four files together
    assert!(queue::finished(&t.db, &queue::Lease { id: uuid(&id), token: ours }, &done).await.unwrap());
    let row = t.row(&id).await;
    assert_eq!((row["state"].as_i64(), row["progress"].as_i64(), row["has_audio"].as_bool()), (Some(2), Some(100), Some(true)), "{row}");
    assert!(row["lease_token"].is_null() && row["finished_at"].is_string(), "{row}");
    assert_eq!(outputs_of(&t, &id).await.len(), 4);
    let view = generation_view(&t.db, uuid(&id)).await.unwrap();
    assert_eq!(view.poster.as_deref(), Some(Hash128::of(&[1]).to_hex().as_str()));
    assert_eq!(view.thumbhash.as_deref(), Some("AQID"));
}

#[tokio::test]
async fn a_long_processing_keeps_its_lease() {
    // a 300 ms lease: processing takes longer, is renewed, and no second worker takes the row over
    let mut t = app_with(|c| c.lease = Duration::from_millis(300)).await;
    let video = tiny_mp4_bytes(5, 720, 1280, true).await;
    t.route_to(Arc::new(FakeProvider::new().finishing_with(vec![video]))).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let mut tokens = BTreeSet::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    let started = loop {
        let row = t.row(&id).await;
        if row["state"].as_i64() == Some(7) {
            break Instant::now();
        }
        assert!(Instant::now() < deadline, "never reached processing: {row}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let row = loop {
        let row = t.row(&id).await;
        match row["state"].as_i64() {
            Some(7) => {
                if let Some(tok) = row["lease_token"].as_str() {
                    tokens.insert(tok.to_string());
                }
            }
            Some(2) => break row,
            other => panic!("ended in state {other:?}: {row}"),
        }
        assert!(Instant::now() < deadline, "never finished: {row}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert!(started.elapsed() > Duration::from_millis(300), "processing was quicker than the lease; the test proves nothing");
    assert_eq!(tokens.len(), 1, "another worker took the row over: {tokens:?}");
    assert_eq!(outputs_of(&t, &id).await.len(), 4, "{row}");
}

#[tokio::test]
async fn a_result_that_cannot_be_moved_is_retried_then_fails() {
    let mut t = app_with(|c| c.max_attempts = 2).await;
    // a file where the originals folder should be: the move into it fails
    std::fs::write(t.media.path().join("original"), b"in the way").unwrap();
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    t.route_to(Arc::new(FakeProvider::new().finishing_with(vec![video]))).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    // the first failure spends an attempt and waits (backoff), still downloading
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let row = t.row(&id).await;
        if row["attempt"].as_i64() == Some(1) {
            assert_eq!(row["state"].as_i64(), Some(6), "{row}");
            assert!(row["lease_token"].is_null(), "{row}");
            break;
        }
        assert!(Instant::now() < deadline, "never retried: {row}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let row = t.wait_state(&id, 3, Duration::from_secs(15)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_error"), Some("error")), "{row}");
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
}

#[tokio::test]
async fn a_store_that_cannot_be_written_is_retried_then_fails() {
    let mut t = app_with(|c| c.max_attempts = 2).await;
    std::fs::write(t.media.path().join("proxy"), b"in the way").unwrap();
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    t.route_to(Arc::new(FakeProvider::new().finishing_with(vec![video]))).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let row = t.row(&id).await;
        if row["attempt"].as_i64() == Some(1) {
            assert_eq!(row["state"].as_i64(), Some(7), "{row}");
            break;
        }
        assert!(Instant::now() < deadline, "never retried: {row}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_error"), Some("error")), "{row}");
    assert!(outputs_of(&t, &id).await.is_empty());
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
    // the original is kept
    assert!(worker::original_path(t.media.path(), uuid(&id)).is_file());
}

/// A path where no program is.
fn missing_tool(name: &str) -> String {
    std::env::temp_dir().join("takes no such folder").join(format!("{name}-missing.exe")).to_string_lossy().into_owned()
}

#[tokio::test]
async fn an_ffmpeg_that_cannot_start_is_retried_not_failed_as_unreadable() {
    // the server's fault, not the video's: the row waits and tries again, and only the last try fails it
    let mut t = app_with(|c| {
        c.ffmpeg = missing_tool("ffmpeg");
        c.max_attempts = 2;
    })
    .await;
    let video = tiny_mp4_bytes(1, 180, 320, false).await;
    t.route_to(Arc::new(FakeProvider::new().finishing_with(vec![video]))).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let row = t.row(&id).await;
        assert!(row["error_code"].is_null(), "failed on the first try: {row}");
        if row["attempt"].as_i64() == Some(1) {
            assert_eq!(row["state"].as_i64(), Some(7), "{row}");
            assert!(row["lease_token"].is_null(), "{row}");
            break;
        }
        assert!(Instant::now() < deadline, "never retried: {row}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let row = t.wait_state(&id, 3, Duration::from_secs(20)).await;
    assert_eq!((row["error_code"].as_str(), row["error_reason"].as_str()), (Some("provider_error"), Some("error")), "{row}");
    assert!(row["provider_detail"].as_str().is_some_and(|d| d.contains("could not start")), "{row}");
    assert!(outputs_of(&t, &id).await.is_empty());
    assert!(files_under(&t.media.path().join("tmp")).is_empty());
    assert!(worker::original_path(t.media.path(), uuid(&id)).is_file(), "the original is kept");
}

/// An H.264 clip with odd sides (4:4:4, which allows them), as a provider could send.
async fn odd_mp4(dir: &Path, w: u32, h: u32) -> PathBuf {
    let out = dir.join(format!("odd-{w}x{h}.mp4"));
    let status = tokio::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i"])
        // testsrc2 rounds its size to even numbers; the scale brings the odd size back
        .arg(format!("testsrc2=size={w}x{h}:rate=30:duration=1"))
        .args(["-vf", &format!("scale={w}:{h},format=yuv444p"), "-c:v", "libx264", "-movflags", "+faststart", "-y"])
        .arg(&out)
        .status()
        .await
        .expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg made the odd-sized clip");
    out
}

#[tokio::test]
async fn an_odd_sized_result_is_made_even() {
    let dir = tempfile::Builder::new().prefix("odd ").tempdir().unwrap();
    let odd = odd_mp4(dir.path(), 721, 1281).await;
    assert_eq!(size_of(&odd).await, (721, 1281));
    let mut t = app().await;
    t.route_to(Arc::new(FakeProvider::new().finishing_with(vec![read(&odd)]))).await;
    let (a, p) = editor_with_project(&t).await;
    t.start_workers();
    let id = queued(&t, &a, &p, "a cat").await;
    let row = t.wait_state(&id, 2, Duration::from_secs(30)).await;
    assert_eq!((row["width"].as_i64(), row["height"].as_i64()), (Some(720), Some(1280)), "{row}");
    let view = generation_view(&t.db, uuid(&id)).await.unwrap();
    let proxy = t.state.store.path(MediaKind::Proxy, Hash128::from_hex(view.proxy.as_deref().expect("a proxy")).unwrap());
    assert_eq!(size_of(&proxy).await, (720, 1280));
    let preview = t.state.store.path(MediaKind::Preview, Hash128::from_hex(view.preview.as_deref().expect("a preview")).unwrap());
    assert_eq!(size_of(&preview).await, (360, 640));
}

#[tokio::test]
async fn a_start_removes_everything_left_in_tmp() {
    let mut t = app().await;
    t.stop_server().await;
    let tmp = t.media.path().join("tmp");
    let deep: PathBuf = tmp.join(Uuid::new_v4().to_string()).join(Uuid::new_v4().to_string());
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("0.mp4"), b"half a download").unwrap();
    std::fs::write(tmp.join("upload.part"), b"half an upload").unwrap();
    std::fs::create_dir_all(tmp.join("empty")).unwrap();
    t.start_server().await;
    let left: Vec<_> = std::fs::read_dir(&tmp).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    assert!(left.is_empty(), "left in tmp: {left:?}");
}
