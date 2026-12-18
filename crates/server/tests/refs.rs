mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use takes_core::types::{Hash128, MediaKind};
use takes_server::mediaproc;
use takes_server::Config;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use uuid::Uuid;

type Row = (String, String, i32, i32, i32, Option<Vec<u8>>);

async fn ref_row(t: &TestApp, hash: &str) -> Row {
    let h = Hash128::from_hex(hash).expect("a hash");
    sqlx::query_as("SELECT kind, ext, width, height, duration_ms, thumb_hash FROM ref_files WHERE hash = $1")
        .bind(&h.0[..])
        .fetch_one(&t.db)
        .await
        .expect("the reference row")
}

async fn upload_count(t: &TestApp, hash: &str) -> i64 {
    let h = Hash128::from_hex(hash).unwrap();
    sqlx::query_scalar("SELECT count(*) FROM ref_uploads u JOIN ref_files f ON f.id = u.ref_id WHERE f.hash = $1")
        .bind(&h.0[..])
        .fetch_one(&t.db)
        .await
        .unwrap()
}

/// Every regular file under `dir`.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push(p);
        }
    }
    out
}

fn tmp_files(t: &TestApp) -> Vec<PathBuf> {
    files_under(&t.media.path().join("tmp"))
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..100 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("gave up waiting for: {what}");
}

#[tokio::test]
async fn upload_probe_thumb_and_claim() {
    let t = app().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let hash = t.upload_ref(&a.token, &png(720, 1280), "png").await;
    let (kind, ext, w, h, duration, thumb) = ref_row(&t, &hash).await;
    assert_eq!((kind.as_str(), ext.as_str(), w, h, duration), ("image", "png", 720, 1280, 0));
    // the thumbnail is a poster in the store, a WebP whose long side is 384
    let thumb = Hash128(thumb.expect("a thumbnail").try_into().expect("16 bytes"));
    let poster = t.state.store.path(MediaKind::Poster, thumb);
    let p = mediaproc::probe(&t.state.cfg, &poster).await.expect("the poster is readable");
    assert_eq!((p.width, p.height), (216, 384));
    assert_eq!(upload_count(&t, &hash).await, 1);
    // another editor claims it; a hash the server lacks is 404
    assert_eq!(t.post(Some(&b.token), &format!("/v1/refs/{hash}/claim"), json!({})).await.0, 204);
    assert_eq!(upload_count(&t, &hash).await, 2);
    assert_eq!(t.post(Some(&b.token), &format!("/v1/refs/{hash}/claim"), json!({})).await.0, 204, "a second claim is harmless");
    assert_eq!(upload_count(&t, &hash).await, 2);
    let (s, e) = t.post(Some(&b.token), &format!("/v1/refs/{}/claim", "0".repeat(32)), json!({})).await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    // uploading what the server has is the same as a claim
    let c = t.editor("cy").await;
    assert_eq!(t.upload_ref(&c.token, &png(720, 1280), "png").await, hash);
    assert_eq!(upload_count(&t, &hash).await, 3);
    let files: i64 = sqlx::query_scalar("SELECT count(*) FROM ref_files").fetch_one(&t.db).await.unwrap();
    assert_eq!(files, 1);
    assert!(tmp_files(&t).is_empty(), "no temporary file is left");
}

#[tokio::test]
async fn a_video_gets_its_length_from_the_server() {
    let t = app().await;
    let a = t.editor("ann").await;
    let dir = tempfile::tempdir().unwrap();
    let mp4 = tiny_mp4(dir.path(), 5, 320, 240, true).await;
    let hash = t.upload_ref(&a.token, &std::fs::read(&mp4).unwrap(), "mp4").await;
    let (kind, _, w, h, duration, thumb) = ref_row(&t, &hash).await;
    assert_eq!((kind.as_str(), w, h), ("video", 320, 240));
    assert!((4900..=5100).contains(&duration), "duration_ms is {duration}");
    let thumb = Hash128(thumb.expect("a video has a thumbnail").try_into().unwrap());
    assert!(t.state.store.exists(MediaKind::Poster, thumb));
    let p = mediaproc::probe(&t.state.cfg, &t.state.store.ref_path(Hash128::from_hex(&hash).unwrap(), "mp4")).await.unwrap();
    assert!(p.has_video && p.has_audio);
}

#[tokio::test]
async fn an_audio_file_has_a_length_and_no_thumbnail() {
    let t = app().await;
    let a = t.editor("ann").await;
    // one second of silence: 8 kHz, 8 bit, mono
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36u32 + 8000).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(8000u32.to_le_bytes());
    wav.extend(8000u32.to_le_bytes());
    wav.extend([1, 0, 8, 0]);
    wav.extend(b"data");
    wav.extend(8000u32.to_le_bytes());
    wav.extend(vec![128u8; 8000]);
    let hash = t.upload_ref(&a.token, &wav, "wav").await;
    let (kind, _, w, h, duration, thumb) = ref_row(&t, &hash).await;
    assert_eq!((kind.as_str(), w, h), ("audio", 0, 0));
    assert!((950..=1050).contains(&duration), "duration_ms is {duration}");
    assert!(thumb.is_none());
}

#[tokio::test]
async fn a_file_ffprobe_cannot_read_is_still_accepted() {
    let t = app().await;
    let a = t.editor("ann").await;
    let hash = t.upload_ref(&a.token, b"this is not a picture", "png").await;
    let (kind, _, w, h, duration, thumb) = ref_row(&t, &hash).await;
    assert_eq!((kind.as_str(), w, h, duration, thumb), ("image", 0, 0, 0, None));
}

#[tokio::test]
async fn wrong_hash_wrong_type_and_too_large_are_refused() {
    let t = app_with(|c| c.ref_max_bytes = 1024).await;
    let a = t.editor("ann").await;
    let body = vec![7u8; 100];
    let other = "1".repeat(32);
    let (s, e) = t.put_raw(Some(&a.token), &format!("/v1/refs/{other}?ext=png"), body.clone()).await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("hash_mismatch")));
    assert_eq!(e["error"]["message"], "That file did not arrive whole. Try again.");
    let real = Hash128::of(&body).to_hex();
    let (s, e) = t.put_raw(Some(&a.token), &format!("/v1/refs/{real}?ext=gif"), body.clone()).await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("bad_file")));
    assert_eq!(e["error"]["message"], "That file cannot be used here.");
    for ext in ["PNG", "", "png/../../x", "..%2f..%2fx", "png%00"] {
        let (s, e) = t.put_raw(Some(&a.token), &format!("/v1/refs/{real}?ext={ext}"), body.clone()).await;
        assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("bad_file")), "ext={ext:?}");
    }
    assert_eq!(t.put_raw(Some(&a.token), &format!("/v1/refs/{real}"), body.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY, "no ext at all");
    // one byte over the limit is 413, exactly at the limit is taken
    let big = vec![9u8; 1025];
    let (s, e) = t.put_raw(Some(&a.token), &format!("/v1/refs/{}?ext=png", Hash128::of(&big).to_hex()), big).await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")));
    assert_eq!(e["error"]["message"], "That file is too large. The limit is 200 MB.");
    let fits = vec![9u8; 1024];
    t.upload_ref(&a.token, &fits, "png").await;
    // nothing but that one file reached the media folder, and no temporary file is left
    let stored: Vec<_> = files_under(t.media.path()).into_iter().filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
    assert_eq!(stored.len(), 1, "{stored:?}");
    assert!(tmp_files(&t).is_empty());
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ref_files").fetch_one(&t.db).await.unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn a_path_that_is_not_a_hash_never_reaches_a_file() {
    let t = app().await;
    let a = t.editor("ann").await;
    for hash in ["zz", "ABCDEF0123456789ABCDEF0123456789", &"0".repeat(31), &"0".repeat(33), "..%2f..%2f..%2f..%2fx", "%2e%2e"] {
        let (s, _) = t.put_raw(Some(&a.token), &format!("/v1/refs/{hash}?ext=png"), vec![1, 2, 3]).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "PUT {hash}");
        assert_eq!(t.get(Some(&a.token), &format!("/v1/refs/{hash}")).await.0, StatusCode::NOT_FOUND, "GET {hash}");
        assert_eq!(t.post(Some(&a.token), &format!("/v1/refs/{hash}/claim"), json!({})).await.0, StatusCode::NOT_FOUND, "claim {hash}");
    }
    assert!(files_under(t.media.path()).is_empty());
}

#[tokio::test]
async fn only_someone_who_has_the_file_may_download_it() {
    let t = app().await;
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let c = t.editor("cy").await;
    let d = t.editor("di").await;
    let bytes = png(40, 30);
    let hash = t.upload_ref(&a.token, &bytes, "png").await;
    let (s, kind, body) = t.get_raw(Some(&a.token), &format!("/v1/refs/{hash}")).await;
    assert_eq!((s, kind.as_deref(), body), (StatusCode::OK, Some("image/png"), bytes.clone()));
    // c never claimed it: 404, the same answer as for a file the server does not have
    let (s, e) = t.get(Some(&c.token), &format!("/v1/refs/{hash}")).await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    let (s, e) = t.get(Some(&c.token), &format!("/v1/refs/{}", "0".repeat(32))).await;
    assert_eq!((s, e["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    assert_eq!(t.get(None, &format!("/v1/refs/{hash}")).await.0, StatusCode::UNAUTHORIZED);
    // a claim gives access
    assert_eq!(t.post(Some(&b.token), &format!("/v1/refs/{hash}/claim"), json!({})).await.0, 204);
    assert_eq!(t.get_raw(Some(&b.token), &format!("/v1/refs/{hash}")).await.2, bytes);
    // so does a generation of one's own that uses it (here d has one without ever claiming)
    let project: Uuid = sqlx::query_scalar("INSERT INTO projects (name, created_by) VALUES ('p', $1) RETURNING id").bind(d.id).fetch_one(&t.db).await.unwrap();
    let gen: Uuid = sqlx::query_scalar(
        "INSERT INTO generations (short_id, client_key, user_id, project_id, model, mode, prompt, params, width, height,
           duration_ms, resolution, has_audio, created_at)
         VALUES ('g' || nextval('gen_short_seq'), 'k', $1, $2, 'm', 'text', 'p', '{}', 720, 1280, 5000, 0, true, now()) RETURNING id",
    )
    .bind(d.id)
    .bind(project)
    .fetch_one(&t.db)
    .await
    .unwrap();
    let h = Hash128::from_hex(&hash).unwrap();
    sqlx::query("INSERT INTO generation_refs (generation_id, role, ord, ref_id, name) SELECT $1, 'image', 0, id, 'x' FROM ref_files WHERE hash = $2")
        .bind(gen)
        .bind(&h.0[..])
        .execute(&t.db)
        .await
        .unwrap();
    assert_eq!(t.get_raw(Some(&d.token), &format!("/v1/refs/{hash}")).await.2, bytes);
    assert_eq!(t.get(Some(&c.token), &format!("/v1/refs/{hash}")).await.0, StatusCode::NOT_FOUND, "c is still outside");
}

#[tokio::test]
async fn an_uploaded_file_cannot_make_ffmpeg_read_another_file() {
    let t = app().await;
    let a = t.editor("ann").await;
    let secret_hash = t.upload_ref(&a.token, &png(64, 64), "png").await;
    let secret_path = t.state.store.ref_path(Hash128::from_hex(&secret_hash).unwrap(), "png");
    // a concat script and a playlist that point at a real image inside the store
    let target = secret_path.to_string_lossy().replace('\\', "/");
    let concat = format!("ffconcat version 1.0\nfile '{target}'\n");
    let playlist = format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\nfile:{target}\n#EXT-X-ENDLIST\n");
    for (text, ext) in [(&concat, "mp4"), (&concat, "png"), (&concat, "webm"), (&playlist, "mp4"), (&playlist, "mov"), (&playlist, "m4a")] {
        let hash = t.upload_ref(&a.token, text.as_bytes(), ext).await;
        let (_, _, w, h, duration, thumb) = ref_row(&t, &hash).await;
        assert_eq!((w, h, duration, thumb), (0, 0, 0, None), "a .{ext} file that is really a script");
    }
}

#[tokio::test]
async fn a_body_without_a_length_is_cut_off_at_the_limit_and_leaves_nothing() {
    let t = app_with(|c| c.ref_max_bytes = 1024).await;
    let a = t.editor("ann").await;
    let hash = "2".repeat(32);
    let mut s = TcpStream::connect(t.base.trim_start_matches("http://")).await.unwrap();
    let head = format!(
        "PUT /v1/refs/{hash}?ext=png HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        a.token
    );
    s.write_all(head.as_bytes()).await.unwrap();
    for _ in 0..4 {
        // a chunk of 512 bytes
        let _ = s.write_all(b"200\r\n").await;
        let _ = s.write_all(&[5u8; 512]).await;
        let _ = s.write_all(b"\r\n").await;
    }
    let _ = s.write_all(b"0\r\n\r\n").await;
    let mut answer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut answer)).await;
    let text = String::from_utf8_lossy(&answer);
    assert!(text.starts_with("HTTP/1.1 413"), "{text}");
    assert!(text.contains("too_large"), "{text}");
    until("the temporary file to be removed", || tmp_files(&t).is_empty()).await;
    assert!(files_under(t.media.path()).is_empty());
}

#[tokio::test]
async fn a_dropped_connection_leaves_no_temporary_file() {
    let t = app().await;
    let a = t.editor("ann").await;
    let hash = "3".repeat(32);
    let mut s = TcpStream::connect(t.base.trim_start_matches("http://")).await.unwrap();
    let head = format!(
        "PUT /v1/refs/{hash}?ext=png HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\nContent-Length: 100000\r\n\r\n",
        a.token
    );
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(&[5u8; 5000]).await.unwrap();
    until("the upload to reach a temporary file", || tmp_files(&t).iter().any(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 0))).await;
    drop(s);
    until("the temporary file to be removed", || tmp_files(&t).is_empty()).await;
    assert!(files_under(t.media.path()).is_empty());
}

#[tokio::test]
async fn a_tool_that_runs_too_long_is_stopped() {
    // an endless source against a limit far shorter than the real 60 s
    let cfg = Config::for_tests(String::new(), std::env::temp_dir());
    let started = std::time::Instant::now();
    let err = mediaproc::run_tool(
        &cfg.ffmpeg,
        &["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=64x64:rate=30", "-f", "null", "-"],
        Duration::from_millis(400),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, mediaproc::ToolError::TimedOut(_)), "{err:?}");
    assert!(err.to_string().contains("too long"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(10));
}
