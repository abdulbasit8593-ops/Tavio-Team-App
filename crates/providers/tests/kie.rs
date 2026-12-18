use std::sync::atomic::Ordering;
use std::sync::Arc;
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

const MAX: FetchMax = FetchMax { video_bytes: 1 << 30, image_bytes: 50 << 20 };

#[test]
fn bodies_by_mode() {
    assert_eq!(
        kie_body(&job("text", json!({"duration": 6, "aspect_ratio": "9:16", "resolution": "480p", "sound": false}), &[])),
        json!({"model": "bytedance/seedance-2-5", "input": {"prompt": "p", "resolution": "480p", "aspect_ratio": "9:16", "duration": 6, "generate_audio": false}})
    );
    assert_eq!(
        kie_body(&job("frames", json!({"duration": 5, "aspect_ratio": "auto", "resolution": "720p", "sound": true}), &[("start", "U1"), ("end", "U2")])),
        json!({"model": "bytedance/seedance-2-5", "input": {"prompt": "p", "first_frame_url": "U1", "last_frame_url": "U2", "resolution": "720p", "aspect_ratio": "adaptive", "duration": 5, "generate_audio": true}})
    );
    assert_eq!(
        kie_body(&job("refs", json!({"duration": 5, "sound": true}), &[("image", "U1"), ("image", "U2"), ("video", "U3"), ("audio", "U4")])),
        json!({"model": "bytedance/seedance-2-5", "input": {"prompt": "p", "reference_image_urls": ["U1", "U2"], "reference_video_urls": ["U3"], "reference_audio_urls": ["U4"], "duration": 5, "generate_audio": true}})
    );
    assert_eq!(
        kie_body(&job("edit", json!({"duration": 8, "aspect_ratio": "9:16", "resolution": "480p", "sound": true}), &[("image", "U2"), ("source", "U1"), ("video", "U3")])),
        json!({"model": "bytedance/seedance-2-5", "input": {
            "prompt": "p", "reference_video_urls": ["U1", "U3"], "reference_image_urls": ["U2"], "omni_reference_task_type": "edit",
            "resolution": "480p", "aspect_ratio": "adaptive", "duration": -1, "generate_audio": true}})
    );
    let auto = kie_body(&job("text", json!({"duration": "auto", "sound": true}), &[]));
    assert_eq!(auto["input"]["duration"], json!(-1));
    assert!(auto.get("callBackUrl").is_none() && auto.get("max_cost_usd").is_none());
    // provider-only options: sent only when switched on
    let on = kie_body(&job("text", json!({"duration": 5, "sound": true, "return_last_frame": true, "web_search": true}), &[]));
    assert_eq!((on["input"]["return_last_frame"].as_bool(), on["input"]["web_search"].as_bool()), (Some(true), Some(true)));
    for params in [json!({"duration": 5, "sound": true, "return_last_frame": false, "web_search": false}), json!({"duration": 5, "sound": true})] {
        let off = kie_body(&job("text", params, &[]));
        assert!(off["input"].get("return_last_frame").is_none() && off["input"].get("web_search").is_none(), "{off}");
    }
    // no empty arrays, no sound left out
    let plain = kie_body(&job("text", json!({"duration": 5}), &[]));
    let input = plain["input"].as_object().unwrap();
    assert!(input.keys().all(|k| !k.starts_with("reference_")), "{plain}");
    assert_eq!(input["generate_audio"], json!(true));
}

fn kie_at(api: &str, key: &str, rate: f64) -> Arc<dyn Provider> {
    build("kie", api, key, &json!({"usd_per_credit": rate, "upload_base": api}), true).unwrap()
}

async fn walk(p: &dyn Provider, id: &str) -> (Vec<Poll>, Poll) {
    let mut seen = Vec::new();
    for _ in 0..400 {
        let r = p.poll(id).await.unwrap();
        if !matches!(r, Poll::Queued | Poll::Running { .. }) {
            return (seen, r);
        }
        if seen.last() != Some(&r) {
            seen.push(r);
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the task did not finish");
}

#[tokio::test]
async fn a_job_through_the_stand_in() {
    let (s, dir, sample) = start(400).await;
    let p = kie_at(&s.api, KEY, 0.005);
    assert_eq!(p.id(), "kie");
    assert_eq!(p.caps(), &["return_last_frame", "web_search"]);
    assert!(!p.idempotent_submit());
    assert_eq!(p.ref_limits(), RefLimits { image_bytes: 30_000_000, video_bytes: 200_000_000, audio_bytes: 15_000_000 });
    assert_eq!(p.auto_seconds(), 30);

    let file = dir.path().join("ref.png");
    std::fs::write(&file, png(64, 64)).unwrap();
    let before = std::time::SystemTime::now();
    let up = p
        .upload_reference(&RefUpload { path: &file, filename: "ref.png", content_type: "image/png", bytes: std::fs::metadata(&file).unwrap().len() })
        .await
        .unwrap();
    // Kie deletes an upload after 24 h and says no time of its own
    let left = up.expires_at.expect("an expiry").duration_since(before).unwrap();
    assert!(left >= Duration::from_secs(24 * 3600) && left < Duration::from_secs(24 * 3600 + 60), "{left:?}");
    let url = up.url;
    assert!(url.starts_with(&format!("{}/f/", s.files)), "{url} on {}", s.files);
    assert_eq!(s.stats.uploads.load(Ordering::SeqCst), 1);

    // no idempotency: the same request twice makes two tasks
    let mut j = job("refs", json!({"duration": 5, "aspect_ratio": "9:16", "resolution": "480p", "sound": false}), &[("image", &url)]);
    j.prompt = "a calm shot".into();
    let a = p.submit(&j, "k1").await.unwrap();
    let b = p.submit(&j, "k1").await.unwrap();
    assert_ne!(a, b);
    assert_eq!(s.stats.jobs.load(Ordering::SeqCst), 2);

    let (seen, end) = walk(&*p, &a).await;
    assert!(seen.iter().any(|x| *x == Poll::Queued), "{seen:?}");
    assert!(seen.iter().any(|x| matches!(x, Poll::Running { progress: Some(_) })), "{seen:?}");
    let pos = |want: fn(&Poll) -> bool| seen.iter().position(want).unwrap();
    assert!(pos(|x| *x == Poll::Queued) < pos(|x| matches!(x, Poll::Running { .. })), "{seen:?}");
    let Poll::Succeeded { files, cost_usd } = end else { panic!("{end:?}") };
    assert_eq!(files.iter().map(|f| f.kind).collect::<Vec<_>>(), [OutKind::Video]);
    assert_eq!(cost_usd, Some(0.45));

    // the last frame, when asked for
    let mut lf = j.clone();
    lf.params.insert("return_last_frame".into(), json!(true));
    let c = p.submit(&lf, "k2").await.unwrap();
    let (_, end) = walk(&*p, &c).await;
    let Poll::Succeeded { files, .. } = end else { panic!("{end:?}") };
    assert_eq!(files.iter().map(|f| f.kind).collect::<Vec<_>>(), [OutKind::Video, OutKind::LastFrame]);
    let got = p.fetch_outputs(&c, &files, &dir.path().join("out"), &MAX).await.unwrap();
    let names: Vec<String> = got.iter().map(|(_, p)| p.file_name().unwrap().to_string_lossy().to_string()).collect();
    assert_eq!(names, ["0.mp4", "1.jpg"]);
    assert_eq!(std::fs::read(&got[0].1).unwrap(), std::fs::read(&sample).unwrap());
    assert_eq!(image::image_dimensions(&got[1].1).unwrap(), (180, 320), "the last frame is the sample's picture");

    assert_eq!(p.balance().await.unwrap(), 100.0);
    assert_eq!(p.estimate(&j).await, Err(ProviderError::Other("Kie has no quote".into())));
    assert_eq!(s.stats.key_on_file_host.load(Ordering::SeqCst), 0);
    s.stop().await;
}

fn failure(p: Poll) -> (String, String) {
    match p {
        Poll::Failed(f) => (f.code, f.reason),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn refusals_busy_credit_and_auth() {
    let (s, dir, _) = start(120).await;
    let p = kie_at(&s.api, KEY, 0.005);
    let tagged = |tag: &str| {
        let mut j = job("text", json!({"duration": 5, "resolution": "480p", "sound": true}), &[]);
        j.prompt = format!("x {tag}");
        j
    };
    for (tag, want) in [
        ("#fail", ("content_policy", "real_person")),
        ("#refuse", ("content_policy", "refused")),
        ("#error", ("provider_error", "error")),
        ("#late-busy", ("provider_busy", "busy")),
    ] {
        let id = p.submit(&tagged(tag), "k").await.unwrap();
        let (_, end) = walk(&*p, &id).await;
        assert_eq!(failure(end), (want.0.to_string(), want.1.to_string()), "{tag}");
    }
    assert_eq!(p.submit(&tagged("#busy"), "k").await, Err(ProviderError::Busy { retry_after: None }));
    assert_eq!(p.submit(&tagged("#down-kie"), "k").await, Err(ProviderError::Busy { retry_after: None }));
    assert_eq!(p.submit(&tagged("#nocredit"), "k").await, Err(ProviderError::NoCredit));
    // Revana's tag leaves Kie alone
    assert!(p.submit(&tagged("#down-revana"), "k").await.is_ok());
    // #inside: the result address is refused and nothing is written
    let id = p.submit(&tagged("#inside"), "k").await.unwrap();
    let (_, end) = walk(&*p, &id).await;
    let Poll::Succeeded { files, .. } = end else { panic!("{end:?}") };
    let out = dir.path().join("inside");
    assert!(matches!(p.fetch_outputs(&id, &files, &out, &MAX).await, Err(ProviderError::BadUrl(_))));
    assert!(std::fs::read_dir(&out).map(|d| d.count()).unwrap_or(0) == 0);

    // a wrong key: Auth on every call, and the key is in no error
    let wrong = "k-wrong-5e1d7c9a3b";
    let bad = kie_at(&s.api, wrong, 0.005);
    let file = dir.path().join("r.png");
    std::fs::write(&file, png(8, 8)).unwrap();
    let up = RefUpload { path: &file, filename: "r.png", content_type: "image/png", bytes: 10 };
    let errors = [
        bad.submit(&tagged("hello"), "k").await.unwrap_err(),
        bad.poll(&id).await.unwrap_err(),
        bad.upload_reference(&up).await.unwrap_err(),
        bad.balance().await.unwrap_err(),
    ];
    for e in &errors {
        assert_eq!(*e, ProviderError::Auth);
        assert!(!format!("{e:?} {e}").contains(wrong));
    }
    assert!(!format!("{bad:?}").contains(wrong));
    // an unknown task (C6)
    assert!(matches!(p.poll("nope").await, Err(ProviderError::Http { status: 422, .. })));
    s.stop().await;
}

#[tokio::test]
async fn a_reference_above_kies_limits_is_refused_before_any_call() {
    let (s, dir, _) = start(100).await;
    let p = kie_at(&s.api, KEY, 0.005);
    let big = dir.path().join("big.bin");
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(31_000_000).unwrap();
    drop(f);
    for ct in ["image/png", "audio/mpeg", "application/octet-stream"] {
        let up = RefUpload { path: &big, filename: "big", content_type: ct, bytes: 31_000_000 };
        assert!(matches!(p.upload_reference(&up).await, Err(ProviderError::Invalid(_))), "{ct}");
    }
    assert_eq!(s.stats.uploads.load(Ordering::SeqCst), 0);
    // a 31 MB video fits Kie (200 MB) where Revana would refuse it
    let up = RefUpload { path: &big, filename: "big.mp4", content_type: "video/mp4", bytes: 31_000_000 };
    assert!(p.upload_reference(&up).await.is_ok());
    s.stop().await;
}

#[tokio::test]
async fn answers_that_are_not_kies_shape() {
    use std::io::{Read, Write};
    // /api/v1/jobs/createTask answers 502; recordInfo answers HTML with 200; the credit route answers 200 without a code
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in l.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let (status, body) = if req.contains("createTask") {
                ("502 Bad Gateway", "<html>bad gateway</html>".to_string())
            } else if req.contains("recordInfo") {
                ("200 OK", "<html>hello</html>".to_string())
            } else {
                ("200 OK", "{\"msg\":\"ok\"}".to_string())
            };
            let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
        }
    });
    let p = kie_at(&format!("http://{addr}"), KEY, 0.005);
    let j = job("text", json!({"duration": 5}), &[]);
    assert!(matches!(p.submit(&j, "k").await, Err(ProviderError::Http { status: 502, .. })));
    // a 200 that is not JSON (or has no code) may have made a task: never a definite refusal
    assert!(matches!(p.poll("t1").await, Err(ProviderError::Other(_))));
    assert!(matches!(p.balance().await, Err(ProviderError::Other(_))));
}

#[test]
fn build_knows_both_and_kie_needs_its_rate() {
    assert!(build("kie", "https://api.kie.ai", "k", &json!({"usd_per_credit": 0.005}), false).is_ok());
    assert!(build("revana", "https://api.revana.si", "k", &json!({}), false).is_ok());
    assert_eq!(build("kie", "https://api.kie.ai", "k", &json!({}), false).err().unwrap(), "a Kie account needs usd_per_credit");
    for bad in [json!({"usd_per_credit": 0}), json!({"usd_per_credit": -0.005}), json!({"usd_per_credit": "0.005"})] {
        assert_eq!(build("kie", "https://api.kie.ai", "k", &bad, false).err().unwrap(), "a Kie account needs usd_per_credit", "{bad}");
    }
    assert_eq!(build("nope", "https://x.example", "k", &json!({}), false).err().unwrap(), "unknown provider nope");
    // the key never travels over plain http outside development (Q3); the upload host is checked like any address (C23)
    let e = build("kie", "http://api.kie.ai", "k-secret-1234", &json!({"usd_per_credit": 0.005}), false).err().unwrap();
    assert!(e.contains("https://") && !e.contains("k-secret-1234"), "{e}");
    for upload in ["http://kieai.redpandaai.co", "https://10.0.0.8", "https://[::1]", "not a url"] {
        assert!(build("kie", "https://api.kie.ai", "k", &json!({"usd_per_credit": 0.005, "upload_base": upload}), false).is_err(), "{upload}");
    }
    assert!(build("kie", "https://api.kie.ai", "k", &json!({"usd_per_credit": 0.005, "upload_base": "https://kieai.redpandaai.co"}), false).is_ok());
    assert!(build("kie", "http://127.0.0.1:9", "k", &json!({"usd_per_credit": 0.005, "upload_base": "http://127.0.0.1:9"}), true).is_ok());
}
