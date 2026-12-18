use std::time::Duration;

use serde_json::{json, Map, Value};
use takes_providers::*;
use takes_standin::testutil::{png, start, KEY};

fn job(mode: &str, params: Value, refs: &[(&str, &str)]) -> Job {
    Job {
        model: "seedance-2.5".into(),
        mode: mode.into(),
        prompt: "p".into(),
        params: params.as_object().cloned().unwrap_or_else(Map::new),
        refs: refs.iter().map(|(r, u)| JobRef { role: r.to_string(), url: u.to_string() }).collect(),
        max_cost_usd: None,
        spec: Value::Null,
    }
}

fn video(url: String) -> takes_providers::OutFile {
    takes_providers::OutFile { kind: takes_providers::OutKind::Video, url }
}

const MAX: FetchMax = FetchMax { video_bytes: 1 << 30, image_bytes: 50 << 20 };

#[test]
fn rfc3339_times_are_read() {
    let t = |s: &str| rfc3339_time(s).map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());
    assert_eq!(t("2026-11-26T10:00:00Z"), Some(1_795_687_200_000));
    assert_eq!(t("2026-11-26T10:00:00.250Z"), Some(1_795_687_200_250));
    assert_eq!(t("2026-11-26T15:00:00+05:00"), Some(1_795_687_200_000));
    for bad in ["", "tomorrow", "2026-11-26", "2026-11-26 10:00:00", "1795687200"] {
        assert_eq!(t(bad), None, "{bad:?}");
    }
}

#[test]
fn bodies_by_mode() {
    assert_eq!(
        revana_body(&job("text", json!({"duration": 6, "aspect_ratio": "9:16", "resolution": "480p", "sound": false}), &[])),
        json!({"model": "seedance-2.5", "input": {"prompt": "p", "resolution": "480p", "aspect_ratio": "9:16", "duration": 6, "audio": false}})
    );
    assert_eq!(
        revana_body(&job("frames", json!({"duration": 5, "aspect_ratio": "auto", "resolution": "720p", "sound": true}), &[("start", "U1"), ("end", "U2")])),
        json!({"model": "seedance-2.5", "input": {"prompt": "p", "image_url": "U1", "end_image_url": "U2", "resolution": "720p", "aspect_ratio": "adaptive", "duration": 5, "audio": true}})
    );
    assert_eq!(
        revana_body(&job("refs", json!({"duration": 5, "sound": true}), &[("image", "U1"), ("image", "U2"), ("video", "U3"), ("audio", "U4")])),
        json!({"model": "seedance-2.5", "input": {"prompt": "p", "image_urls": ["U1", "U2"], "video_urls": ["U3"], "audio_urls": ["U4"], "duration": 5, "audio": true}})
    );
    let edit = revana_body(&job("edit", json!({"duration": 8, "aspect_ratio": "auto", "sound": true}), &[("source", "U1"), ("image", "U2")]));
    assert_eq!(edit["input"]["video_url"], "U1");
    assert_eq!(edit["input"]["image_urls"], json!(["U2"]));
    assert!(edit["input"].get("duration").is_none());
    assert_eq!(edit["input"]["aspect_ratio"], "adaptive");
    let auto = revana_body(&job("text", json!({"duration": "auto", "sound": true}), &[]));
    assert!(auto["input"].get("duration").is_none());
    assert!(auto.get("max_cost_usd").is_none());
    let mut j = job("text", json!({"duration": 5, "sound": true}), &[]);
    j.max_cost_usd = Some(0.6);
    assert_eq!(revana_body(&j)["max_cost_usd"], json!(0.6));
}

fn provider(base: &str, key: &str) -> std::sync::Arc<dyn Provider> {
    build("revana", base, key, &json!({}), true).unwrap()
}

async fn wait(p: &dyn Provider, id: &str) -> Poll {
    for _ in 0..200 {
        let r = p.poll(id).await.unwrap();
        if !matches!(r, Poll::Queued | Poll::Running { .. }) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the job did not finish");
}

#[tokio::test]
async fn a_job_through_the_stand_in() {
    let (s, dir, sample) = start(150).await;
    let p = provider(&s.api, KEY);
    assert_eq!(p.id(), "revana");
    assert!(p.caps().is_empty());
    assert!(p.idempotent_submit());
    let file = dir.path().join("ref.png");
    std::fs::write(&file, png(64, 64)).unwrap();
    let before = std::time::SystemTime::now();
    let up = p
        .upload_reference(&RefUpload { path: &file, filename: "ref.png", content_type: "image/png", bytes: std::fs::metadata(&file).unwrap().len() })
        .await
        .unwrap();
    // the ticket's `expires_at` (the stand-in, like Revana, keeps an upload 14 days)
    let left = up.expires_at.expect("Revana says when the upload expires").duration_since(before).unwrap();
    assert!(left > Duration::from_secs(14 * 24 * 3600 - 60) && left < Duration::from_secs(14 * 24 * 3600 + 60), "{left:?}");
    let url = up.url;
    let mut j = job("frames", json!({"duration": 5, "aspect_ratio": "9:16", "resolution": "480p", "sound": true}), &[("start", &url)]);
    j.prompt = "a calm shot".into();
    let id = p.submit(&j, "k1").await.unwrap();
    assert_eq!(p.submit(&j, "k1").await.unwrap(), id);
    assert_eq!(s.stats.jobs.load(std::sync::atomic::Ordering::SeqCst), 1);
    let Poll::Succeeded { files, cost_usd } = wait(&*p, &id).await else { panic!("not succeeded") };
    assert_eq!(files.len(), 1);
    assert_eq!(cost_usd, Some(0.45));
    let out = dir.path().join("out");
    let files = p.fetch_outputs(&id, &files, &out, &MAX).await.unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(std::fs::read(&files[0].1).unwrap(), std::fs::read(&sample).unwrap());
    assert_eq!(s.stats.key_on_file_host.load(std::sync::atomic::Ordering::SeqCst), 0);
    s.stop().await;
}

#[tokio::test]
async fn refusals_busy_and_auth() {
    let (s, _dir, _) = start(80).await;
    let p = provider(&s.api, KEY);
    let mut j = job("text", json!({"duration": 5, "sound": true}), &[]);
    j.prompt = "x #fail".into();
    let id = p.submit(&j, "a").await.unwrap();
    let Poll::Failed(f) = wait(&*p, &id).await else { panic!() };
    assert_eq!((f.code.as_str(), f.reason.as_str()), ("content_policy", "real_person"));
    assert!(f.detail.contains("content_policy") && f.detail.contains("real_person"));
    j.prompt = "x #error".into();
    let id = p.submit(&j, "b").await.unwrap();
    let Poll::Failed(f) = wait(&*p, &id).await else { panic!() };
    assert_eq!((f.code.as_str(), f.reason.as_str()), ("provider_error", "error"));
    assert_eq!(f.detail, "processing_failed: The generation could not be processed.");
    j.prompt = "x #busy".into();
    match p.submit(&j, "c").await {
        Err(ProviderError::Busy { retry_after }) => assert_eq!(retry_after, Some(Duration::from_secs(1))),
        other => panic!("{other:?}"),
    }
    assert!(matches!(provider(&s.api, "not-the-key").submit(&j, "d").await, Err(ProviderError::Auth)));
    j.prompt = "p".into();
    j.refs.push(JobRef { role: "image".into(), url: "http://127.0.0.1:9/never-issued".into() });
    j.mode = "refs".into();
    assert!(matches!(p.submit(&j, "e").await, Err(ProviderError::Invalid(_))));
    j.refs.clear();
    j.params = json!({"duration": 5, "resolution": "480p", "sound": true}).as_object().unwrap().clone();
    assert_eq!(p.estimate(&j).await.unwrap(), 0.45);
    assert_eq!(p.balance().await.unwrap(), 100.0);
    s.stop().await;
}

#[tokio::test]
async fn network_failure_and_the_key_never_shows() {
    let key = "k-secret-7f3a91c2d4e8";
    let p = provider("http://127.0.0.1:9", key);
    let e = p.balance().await.unwrap_err();
    assert!(matches!(e, ProviderError::Network(_)), "{e:?}");
    let (s, _dir, _) = start(80).await;
    let p2 = provider(&s.api, key);
    let e2 = p2.balance().await.unwrap_err();
    assert!(matches!(e2, ProviderError::Auth));
    for text in [format!("{e:?}"), format!("{e2:?}"), format!("{p:?}"), format!("{p2:?}")] {
        assert!(!text.contains(key), "{text}");
    }
    s.stop().await;
}

#[tokio::test]
async fn outputs_with_a_hostile_location_or_a_broken_download_leave_nothing() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    // A server whose /bad/content redirects to a non-http Location, /cut/content redirects to a body cut short.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in l.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            if req.contains("/bad/") {
                let _ = s.write_all(b"HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\n\r\n");
            } else if req.contains("/cut/") {
                let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://{addr}/body\r\nContent-Length: 0\r\n\r\n").as_bytes());
            } else {
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: 1000\r\n\r\nshort");
            }
        }
    });
    let p = provider(&format!("http://{addr}"), KEY);
    let out = dir.path().join("o");
    assert!(p.fetch_outputs("t", &[video(format!("http://{addr}/bad/content"))], &out, &MAX).await.is_err());
    assert!(p.fetch_outputs("t", &[video(format!("http://{addr}/cut/content"))], &out, &MAX).await.is_err());
    let left: Vec<_> = std::fs::read_dir(&out).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test]
async fn a_last_frame_that_cannot_be_fetched_is_skipped_and_a_video_still_fails_the_call() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    // /video/ and /pic/ answer 200 (5 bytes), /gone/ answers 404, /big/ answers 2000 bytes
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in l.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            if req.contains("/gone/") {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found
Content-Length: 0

");
            } else if req.contains("/big/") {
                let _ = s.write_all(format!("HTTP/1.1 200 OK
Content-Length: 2000

{}", "x".repeat(2000)).as_bytes());
            } else {
                let _ = s.write_all(b"HTTP/1.1 200 OK
Content-Length: 5

hello");
            }
        }
    });
    let p = provider(&format!("http://{addr}"), KEY);
    let out = dir.path().join("o");
    let max = FetchMax { video_bytes: 1 << 20, image_bytes: 100 };
    let last = |path: &str| takes_providers::OutFile { kind: takes_providers::OutKind::LastFrame, url: format!("http://{addr}/{path}/content") };
    let wanted = [video(format!("http://{addr}/video/content")), last("gone"), last("big"), last("ok"), takes_providers::OutFile { kind: takes_providers::OutKind::LastFrame, url: "file:///etc/passwd".into() }, last("pic")];
    let got = p.fetch_outputs("t", &wanted, &out, &max).await.unwrap();
    let names: Vec<String> = got.iter().map(|(_, p)| p.file_name().unwrap().to_string_lossy().to_string()).collect();
    assert_eq!(names, ["0.mp4", "3.jpg", "5.jpg"], "{got:?}");
    assert_eq!(got[0].0, wanted[0]);
    assert_eq!(got[2].0, wanted[5]);
    let mut on_disk: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    on_disk.sort();
    assert_eq!(on_disk, ["0.mp4", "3.jpg", "5.jpg"], "no partial file of a skipped last frame is left");
    // a video that fails still fails the whole call and leaves nothing
    let bad = [video(format!("http://{addr}/video/content")), last("pic"), video(format!("http://{addr}/gone/content"))];
    let out2 = dir.path().join("o2");
    assert!(matches!(p.fetch_outputs("t", &bad, &out2, &max).await, Err(ProviderError::Http { status: 404, .. })));
    assert!(std::fs::read_dir(&out2).unwrap().next().is_none());
}

#[tokio::test]
async fn an_answer_code_the_adapter_has_no_word_for_keeps_its_status() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    // /gone/ answers 404, /oops/ answers 500
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in l.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let status = if req.contains("/gone/") { "404 Not Found" } else { "500 Internal Server Error" };
            let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").as_bytes());
        }
    });
    let p = provider(&format!("http://{addr}"), KEY);
    let out = dir.path().join("o");
    for (path, want) in [("gone", 404), ("oops", 500)] {
        match p.fetch_outputs("t", &[video(format!("http://{addr}/{path}/content"))], &out, &MAX).await {
            Err(ProviderError::Http { status, .. }) => assert_eq!(status, want),
            other => panic!("{path}: {other:?}"),
        }
    }
}

#[test]
fn build_knows_revana_and_its_options() {
    assert!(build("revana", "http://x", "k", &json!({}), true).is_ok());
    // Revana needs no credit rate; an unknown provider is refused (kie.rs tests Kie's own options)
    assert_eq!(build("unknown", "http://x", "k", &json!({}), true).err().unwrap(), "unknown provider unknown");
}

#[test]
fn the_key_never_travels_over_plain_http_outside_development() {
    for base in ["http://api.revana.si", "http://127.0.0.1:8788", "http://localhost:8788", "ftp://api.revana.si"] {
        let e = build("revana", base, KEY, &json!({}), false).err().unwrap_or_else(|| panic!("{base} was accepted"));
        assert!(e.contains("https://"), "{base}: {e}");
        assert!(!e.contains(KEY), "{e}");
    }
    assert!(build("revana", "https://api.revana.si", KEY, &json!({}), false).is_ok());
    // development (the stand-in) may use http
    assert!(build("revana", "http://127.0.0.1:8788", KEY, &json!({}), true).is_ok());
    assert!(build("revana", "ftp://127.0.0.1:8788", KEY, &json!({}), true).is_err());
}

#[test]
fn revana_limits_and_auto_seconds() {
    let p = build("revana", "https://api.revana.si", KEY, &json!({}), false).unwrap();
    assert_eq!(p.ref_limits(), RefLimits { image_bytes: 30_000_000, video_bytes: 50_000_000, audio_bytes: 15_000_000 });
    assert_eq!(p.auto_seconds(), 5);
}

async fn wait_any(p: &dyn Provider, id: &str) -> (Vec<Poll>, Poll) {
    let mut seen = Vec::new();
    for _ in 0..300 {
        let r = p.poll(id).await.unwrap();
        if !matches!(r, Poll::Queued | Poll::Running { .. }) {
            return (seen, r);
        }
        seen.push(r);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the job did not finish");
}

#[tokio::test]
async fn the_real_shapes_through_the_stand_in() {
    use std::sync::atomic::Ordering;
    let (s, dir, sample) = start(200).await;
    let p = provider(&s.api, KEY);
    let mut j = job("text", json!({"duration": 5, "aspect_ratio": "9:16", "resolution": "480p", "sound": false}), &[]);
    j.prompt = "a quiet street".into();
    // the stand-in answers 202 to a new create, 200 to the same key and body: the same id
    let id = p.submit(&j, "real-1").await.unwrap();
    assert!(id.starts_with("gen_"), "{id}");
    assert_eq!(p.submit(&j, "real-1").await.unwrap(), id);
    assert_eq!(s.stats.jobs.load(Ordering::SeqCst), 1);
    // the same key with another body is a conflict, never a new job
    let mut other = j.clone();
    other.prompt = "another street".into();
    match p.submit(&other, "real-1").await {
        Err(ProviderError::Http { status: 409, message }) => assert!(message.contains("409"), "{message}"),
        x => panic!("{x:?}"),
    }
    assert_eq!(s.stats.jobs.load(Ordering::SeqCst), 1);
    // no progress ever: Revana has no such field
    let (seen, end) = wait_any(&*p, &id).await;
    assert!(!seen.is_empty(), "the job was never seen running");
    assert!(seen.iter().all(|x| matches!(x, Poll::Queued | Poll::Running { progress: None })), "{seen:?}");
    let Poll::Succeeded { files, cost_usd } = end else { panic!("{end:?}") };
    assert_eq!(files, vec![OutFile { kind: OutKind::Video, url: format!("{}/v1/generations/{id}/content", s.api) }]);
    assert_eq!(cost_usd, Some(0.45));
    let got = p.fetch_outputs(&id, &files, &dir.path().join("o"), &MAX).await.unwrap();
    assert_eq!(std::fs::read(&got[0].1).unwrap(), std::fs::read(&sample).unwrap());
    // the quote route and the balance
    assert_eq!(p.estimate(&j).await.unwrap(), 0.45);
    assert_eq!(p.balance().await.unwrap(), 100.0);
    // a ceiling below the price: the provider will not take it (busy-class, no retry time)
    let mut capped = j.clone();
    capped.prompt = "capped".into();
    capped.max_cost_usd = Some(0.10);
    assert_eq!(p.submit(&capped, "real-2").await, Err(ProviderError::Busy { retry_after: None }));
    capped.max_cost_usd = Some(0.45);
    assert!(p.submit(&capped, "real-2b").await.is_ok());
    // hashtags
    let tagged = |tag: &str| {
        let mut t = j.clone();
        t.prompt = format!("x {tag}");
        t
    };
    assert_eq!(p.submit(&tagged("#nocredit"), "real-3").await, Err(ProviderError::NoCredit));
    assert_eq!(p.submit(&tagged("#down-revana"), "real-4").await, Err(ProviderError::Busy { retry_after: Some(Duration::from_secs(1)) }));
    // #down-kie and the other shape's tags leave Revana alone
    assert!(p.submit(&tagged("#down-kie"), "real-5").await.is_ok());
    let late = p.submit(&tagged("#late-busy"), "real-6").await.unwrap();
    let (_, end) = wait_any(&*p, &late).await;
    let Poll::Failed(f) = end else { panic!("{end:?}") };
    assert_eq!((f.code.as_str(), f.reason.as_str()), ("provider_busy", "busy"));
    assert!(f.detail.starts_with("model_busy: "), "{}", f.detail);
    let inside = p.submit(&tagged("#inside"), "real-7").await.unwrap();
    let (_, end) = wait_any(&*p, &inside).await;
    let Poll::Succeeded { files, .. } = end else { panic!("{end:?}") };
    assert_eq!(files[0].url, "http://10.1.2.3/r.mp4");
    let out = dir.path().join("inside");
    assert!(matches!(p.fetch_outputs(&inside, &files, &out, &MAX).await, Err(ProviderError::BadUrl(_))));
    let left: Vec<_> = std::fs::read_dir(&out).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
    s.stop().await;
}

#[tokio::test]
async fn a_reference_above_the_limit_is_refused_before_any_call() {
    use std::sync::atomic::Ordering;
    let (s, dir, _) = start(100).await;
    let p = provider(&s.api, KEY);
    // 31 MB (decimal) of picture: above Revana's 30 MB
    let big = dir.path().join("big.png");
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(31_000_000).unwrap();
    drop(f);
    let up = RefUpload { path: &big, filename: "big.png", content_type: "image/png", bytes: 31_000_000 };
    assert!(matches!(p.upload_reference(&up).await, Err(ProviderError::Invalid(_))));
    // a smaller declared size changes nothing: the file itself is measured
    let up = RefUpload { path: &big, filename: "big.png", content_type: "image/png", bytes: 10 };
    assert!(matches!(p.upload_reference(&up).await, Err(ProviderError::Invalid(_))));
    // the same bytes as a video fit (50 MB); a sound of 16 MB does not (15 MB)
    let clip = RefUpload { path: &big, filename: "big.mp4", content_type: "video/mp4", bytes: 31_000_000 };
    assert!(p.upload_reference(&clip).await.is_ok());
    let snd = dir.path().join("long.mp3");
    let f = std::fs::File::create(&snd).unwrap();
    f.set_len(16_000_000).unwrap();
    drop(f);
    let up = RefUpload { path: &snd, filename: "long.mp3", content_type: "audio/mpeg", bytes: 16_000_000 };
    assert!(matches!(p.upload_reference(&up).await, Err(ProviderError::Invalid(_))));
    assert_eq!(s.stats.uploads.load(Ordering::SeqCst), 1, "only the video went up");
    assert_eq!(s.stats.tickets.load(Ordering::SeqCst), 1, "no ticket was asked for a refused file");
    s.stop().await;
}

#[tokio::test]
async fn an_upload_address_from_the_provider_is_checked_like_a_download() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("r.png");
    std::fs::write(&file, png(8, 8)).unwrap();
    for target in ["http://10.1.2.3/put", "http://169.254.169.254/put", "https://[fd00::1]/put", "file:///etc/passwd"] {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hits2 = hits.clone();
        let body = format!(r#"{{"id":"upl_1","url":"https://f.example/r.png","upload_url":"{target}","upload_headers":{{}}}}"#);
        std::thread::spawn(move || {
            for stream in l.incoming().flatten() {
                let mut s = stream;
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                hits2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = s.write_all(format!("HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        let p = provider(&format!("http://{addr}"), KEY);
        let up = RefUpload { path: &file, filename: "r.png", content_type: "image/png", bytes: 100 };
        let e = p.upload_reference(&up).await.unwrap_err();
        assert!(matches!(e, ProviderError::BadUrl(_)), "{target}: {e:?}");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1, "{target}: only the ticket was asked for");
    }
}

#[tokio::test]
async fn result_addresses_are_checked_and_production_refuses_loopback() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("o");
    let dev_p = provider("http://127.0.0.1:1", KEY);
    for bad in ["http://10.1.2.3/a.mp4", "https://169.254.169.254/a.mp4", "https://[::ffff:10.0.0.1]/a.mp4"] {
        let e = dev_p.fetch_outputs("t", &[video(bad.to_string())], &out, &MAX).await.unwrap_err();
        assert!(matches!(e, ProviderError::BadUrl(_)), "{bad}: {e:?}");
    }
    // the same loopback address that development allows is refused with local_ok off, before any connection
    let prod = build("revana", "https://api.revana.si", KEY, &json!({}), false).unwrap();
    let e = prod.fetch_outputs("t", &[video("http://127.0.0.1:1/a.mp4".to_string())], &out, &MAX).await.unwrap_err();
    assert!(matches!(e, ProviderError::BadUrl(_)), "{e:?}");
    // download_hosts narrows what a result may come from
    let narrow = build("revana", "https://api.revana.si", KEY, &json!({"download_hosts": ["files.example"]}), false).unwrap();
    let e = narrow.fetch_outputs("t", &[video("https://other.example/a.mp4".to_string())], &out, &MAX).await.unwrap_err();
    assert!(matches!(e, ProviderError::BadUrl(_)), "{e:?}");
    let left: Vec<_> = std::fs::read_dir(&out).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(left.is_empty());
}
