use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use reqwest::{Client, Response};
use serde_json::{json, Value};
use takes_standin::testutil::{start, KEY};

fn client() -> Client {
    Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

fn body(prompt: &str) -> Value {
    json!({"model": "seedance-2.5", "input": {"prompt": prompt, "duration": 5, "resolution": "480p", "aspect_ratio": "9:16"}})
}

async fn create(c: &Client, api: &str, key: Option<&str>, idem: &str, b: &Value) -> Response {
    let mut r = c.post(format!("{api}/v1/generations")).header("Idempotency-Key", idem).body(b.to_string());
    if let Some(k) = key {
        r = r.header("Authorization", format!("Bearer {k}"));
    }
    r.send().await.unwrap()
}

async fn get_json(c: &Client, url: &str) -> (u16, Value) {
    let r = c.get(url).header("Authorization", format!("Bearer {KEY}")).send().await.unwrap();
    let status = r.status().as_u16();
    (status, serde_json::from_slice(&r.bytes().await.unwrap()).unwrap_or(Value::Null))
}

/// Every error body carries a request id: `req_` and 20 hex digits.
fn assert_request_id(v: &Value) {
    let id = v["error"]["request_id"].as_str().unwrap_or_else(|| panic!("no request_id: {v}"));
    let hex = id.strip_prefix("req_").unwrap_or_else(|| panic!("{id}"));
    assert!(hex.len() == 20 && hex.chars().all(|c| c.is_ascii_hexdigit()), "{id}");
}

/// The documented fields of a Generation, and no `progress`.
fn assert_generation(v: &Value) {
    let o = v.as_object().unwrap_or_else(|| panic!("not an object: {v}"));
    for field in ["id", "object", "model", "status", "output", "quoted_usd", "reserved_usd", "cost_usd", "attempts", "error", "created_at", "completed_at"] {
        assert!(o.contains_key(field), "the generation lacks {field}: {v}");
    }
    assert_eq!(v["object"], "generation");
    assert!(v["created_at"].as_str().is_some_and(|t| t.len() == 20 && t.ends_with('Z')), "{v}");
    assert!(!o.contains_key("progress"), "Revana has no progress: {v}");
}

async fn make(c: &Client, api: &str, prompt: &str, idem: &str) -> String {
    let r = create(c, api, Some(KEY), idem, &body(prompt)).await;
    assert_eq!(r.status().as_u16(), 202);
    serde_json::from_slice::<Value>(&r.bytes().await.unwrap()).unwrap()["id"].as_str().unwrap().to_string()
}

/// Polls until the job's status is `want` or the time is up; returns every status seen and the last answer.
async fn wait_for(c: &Client, api: &str, id: &str, want: &str, within: Duration) -> (Vec<String>, Value) {
    let end = Instant::now() + within;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (_, v) = get_json(c, &format!("{api}/v1/generations/{id}")).await;
        let s = v["status"].as_str().unwrap().to_string();
        if seen.last() != Some(&s) {
            seen.push(s.clone());
        }
        if s == want || Instant::now() > end {
            return (seen, v);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_job_runs_to_succeeded_and_the_same_key_makes_one_job() {
    let (s, _dir, _mp4) = start(300).await;
    let c = client();
    let b = body("a dog runs");
    let first = create(&c, &s.api, Some(KEY), "k1", &b).await;
    assert_eq!(first.status().as_u16(), 202);
    let first: Value = serde_json::from_slice(&first.bytes().await.unwrap()).unwrap();
    assert_eq!(first["status"], "queued");
    assert_generation(&first);
    assert!(first["output"].is_null() && first["error"].is_null() && first["cost_usd"].is_null() && first["completed_at"].is_null(), "{first}");
    assert_eq!((first["quoted_usd"].as_f64(), first["model"].as_str()), (Some(0.45), Some("seedance-2.5")), "{first}");
    let second = create(&c, &s.api, Some(KEY), "k1", &b).await;
    assert_eq!(second.status().as_u16(), 200);
    let second: Value = serde_json::from_slice(&second.bytes().await.unwrap()).unwrap();
    assert_eq!(second["id"], first["id"]);
    // the same key with another body: 409, and no new job
    let third = create(&c, &s.api, Some(KEY), "k1", &body("a dog sits")).await;
    assert_eq!(third.status().as_u16(), 409);
    let third: Value = serde_json::from_slice(&third.bytes().await.unwrap()).unwrap();
    assert_eq!(third["error"]["code"], "idempotency_conflict");
    assert_request_id(&third);
    assert_eq!(s.stats.creates.load(Ordering::SeqCst), 3);
    assert_eq!(s.stats.jobs.load(Ordering::SeqCst), 1);

    let id = first["id"].as_str().unwrap();
    let (seen, last) = wait_for(&c, &s.api, id, "succeeded", Duration::from_secs(3)).await;
    assert_eq!(last["status"], "succeeded", "seen {seen:?}");
    assert!(seen.iter().any(|x| x == "queued" || x == "running"), "seen {seen:?}");
    assert_generation(&last);
    assert_eq!(last["cost_usd"], 0.45);
    assert_eq!(last["output"]["urls"].as_array().unwrap().len(), 1);
    // C22: the url is the API's content route.
    assert_eq!(last["output"]["urls"][0], format!("{}/v1/generations/{id}/content", s.api));
    assert_eq!((last["output"]["width"].as_u64(), last["output"]["height"].as_u64()), (Some(180), Some(320)), "{last}");
    assert_eq!((last["output"]["duration_s"].as_f64(), last["output"]["has_audio"].as_bool()), (Some(5.0), Some(false)), "{last}");
    assert!(last["error"].is_null() && last["completed_at"].is_string(), "{last}");
    assert!(s.stats.polls.load(Ordering::SeqCst) >= 2);
    s.stop().await;
}

#[tokio::test]
async fn the_content_redirects_and_the_file_host_refuses_the_key() {
    let (s, _dir, mp4) = start(200).await;
    let c = client();
    let id = make(&c, &s.api, "a cat", "k").await;
    wait_for(&c, &s.api, &id, "succeeded", Duration::from_secs(3)).await;

    let r = c.get(format!("{}/v1/generations/{id}/content", s.api)).header("Authorization", format!("Bearer {KEY}")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 302);
    let location = r.headers()["location"].to_str().unwrap().to_string();
    assert!(location.starts_with(&s.files), "{location} on {}", s.files);

    let r = c.get(&location).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.bytes().await.unwrap().to_vec(), std::fs::read(&mp4).unwrap());
    assert_eq!(s.stats.key_on_file_host.load(Ordering::SeqCst), 0);

    let r = c.get(&location).header("Authorization", format!("Bearer {KEY}")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);
    assert_eq!(s.stats.key_on_file_host.load(Ordering::SeqCst), 1);
    s.stop().await;
}

#[tokio::test]
async fn hashtags_steer_the_job() {
    let (s, _dir, _mp4) = start(200).await;
    let c = client();

    let id = make(&c, &s.api, "face #fail", "a").await;
    let (_, v) = wait_for(&c, &s.api, &id, "failed", Duration::from_secs(3)).await;
    assert_eq!(v["status"], "failed");
    assert_generation(&v);
    assert_eq!(v["error"], json!({"code": "content_policy", "message": "The input may show a real person.", "retryable": false, "reason": "real_person"}));
    assert!(v["output"].is_null() && v["cost_usd"] == json!(0.0) && v["completed_at"].is_string(), "{v}");

    let id = make(&c, &s.api, "song #refuse", "b").await;
    let (_, v) = wait_for(&c, &s.api, &id, "failed", Duration::from_secs(3)).await;
    assert_eq!((v["error"]["code"].as_str(), v["error"]["reason"].as_str()), (Some("content_policy"), Some("copyright")));

    let id = make(&c, &s.api, "oops #error", "c").await;
    let (_, v) = wait_for(&c, &s.api, &id, "failed", Duration::from_secs(3)).await;
    assert_eq!(v["error"], json!({"code": "processing_failed", "message": "The generation could not be processed.", "retryable": false}));

    // #late-busy: taken, then failed as busy (retryable)
    let id = make(&c, &s.api, "later #late-busy", "lb").await;
    let (_, v) = wait_for(&c, &s.api, &id, "failed", Duration::from_secs(3)).await;
    assert_eq!((v["error"]["code"].as_str(), v["error"]["retryable"].as_bool()), (Some("model_busy"), Some(true)), "{v}");
    assert!(v["error"].get("reason").is_none(), "{v}");

    // #inside: succeeds with an address inside a private network
    let id = make(&c, &s.api, "here #inside", "in").await;
    let (_, v) = wait_for(&c, &s.api, &id, "succeeded", Duration::from_secs(3)).await;
    assert_eq!(v["output"]["urls"], json!(["http://10.1.2.3/r.mp4"]));

    // #busy: refused twice with Retry-After, then accepted.
    let busy = body("rush #busy");
    for n in 0..2 {
        let r = create(&c, &s.api, Some(KEY), &format!("busy{n}"), &busy).await;
        assert_eq!(r.status().as_u16(), 429);
        assert_eq!(r.headers()["retry-after"], "1");
        let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
        assert_eq!(v["error"]["code"], "rate_limited");
        assert_request_id(&v);
    }
    assert_eq!(create(&c, &s.api, Some(KEY), "busy2", &busy).await.status().as_u16(), 202);

    // #down-revana: always 503 busy; #nocredit: 402
    for n in 0..3 {
        let r = create(&c, &s.api, Some(KEY), &format!("down{n}"), &body("x #down-revana")).await;
        assert_eq!((r.status().as_u16(), r.headers()["retry-after"].to_str().unwrap()), (503, "1"));
        let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
        assert_eq!(v["error"]["code"], "busy");
        assert_request_id(&v);
    }
    let r = create(&c, &s.api, Some(KEY), "nc", &body("x #nocredit")).await;
    assert_eq!(r.status().as_u16(), 402);
    let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
    assert_eq!(v["error"]["code"], "insufficient_credits");
    assert_request_id(&v);
    // Kie's tag leaves Revana alone
    assert_eq!(create(&c, &s.api, Some(KEY), "dk", &body("x #down-kie")).await.status().as_u16(), 202);

    // a ceiling below the price: 422 max_cost_exceeded; at the price: taken
    let mut capped = body("capped");
    capped["max_cost_usd"] = json!(0.44);
    let r = create(&c, &s.api, Some(KEY), "cap1", &capped).await;
    assert_eq!(r.status().as_u16(), 422);
    let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
    assert_eq!(v["error"]["code"], "max_cost_exceeded");
    capped["max_cost_usd"] = json!(0.45);
    let r = create(&c, &s.api, Some(KEY), "cap2", &capped).await;
    assert_eq!(r.status().as_u16(), 202);
    let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
    assert_eq!(v["reserved_usd"].as_f64(), Some(0.45), "{v}");

    // #timeout: still running long after the job time.
    let id = make(&c, &s.api, "stuck #timeout", "t").await;
    tokio::time::sleep(Duration::from_millis(5 * 200)).await;
    let (_, v) = get_json(&c, &format!("{}/v1/generations/{id}", s.api)).await;
    assert_eq!(v["status"], "running");
    assert!(v.get("progress").is_none(), "Revana has no progress: {v}");

    // #slow: not done at the normal time.
    let id = make(&c, &s.api, "later #slow", "sl").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let (_, v) = get_json(&c, &format!("{}/v1/generations/{id}", s.api)).await;
    assert_ne!(v["status"], "succeeded");

    // #garbage: succeeds with text instead of a video.
    let id = make(&c, &s.api, "junk #garbage", "g").await;
    wait_for(&c, &s.api, &id, "succeeded", Duration::from_secs(3)).await;
    let r = c.get(format!("{}/v1/generations/{id}/content", s.api)).header("Authorization", format!("Bearer {KEY}")).send().await.unwrap();
    let location = r.headers()["location"].to_str().unwrap().to_string();
    assert_eq!(c.get(&location).send().await.unwrap().text().await.unwrap(), "<html>error</html>");
    s.stop().await;
}

#[tokio::test]
async fn uploads_and_the_key() {
    let (s, _dir, _mp4) = start(200).await;
    let c = client();
    let auth = format!("Bearer {KEY}");

    let ticket = c
        .post(format!("{}/v1/uploads", s.api))
        .header("Authorization", &auth)
        .body(json!({"content_type": "image/png", "bytes": 5, "filename": "ref.png"}).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(ticket.status().as_u16(), 201);
    let ticket: Value = serde_json::from_slice(&ticket.bytes().await.unwrap()).unwrap();
    let url = ticket["url"].as_str().unwrap().to_string();
    assert!(url.starts_with(&format!("{}/f/", s.files)) && url.ends_with("/ref.png"), "{url}");
    assert!(ticket["id"].as_str().unwrap().starts_with("upl_"), "{ticket}");
    assert_eq!((ticket["object"].as_str(), ticket["upload_method"].as_str()), (Some("upload"), Some("PUT")));
    assert_eq!((ticket["content_type"].as_str(), ticket["bytes"].as_u64(), ticket["filename"].as_str()), (Some("image/png"), Some(5), Some("ref.png")));
    assert!(ticket["expires_at"].as_str().is_some_and(|t| t.ends_with('Z')) && ticket["upload_expires_at"].is_string(), "{ticket}");

    // above the limits (decimal MB): 413 too_large
    for (ct, bytes) in [("image/png", 30_000_001u64), ("video/mp4", 50_000_001), ("audio/mpeg", 15_000_001)] {
        let r = c
            .post(format!("{}/v1/uploads", s.api))
            .header("Authorization", &auth)
            .body(json!({"content_type": ct, "bytes": bytes, "filename": "big"}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 413, "{ct}");
        let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
        assert_eq!(v["error"]["code"], "too_large");
        assert_request_id(&v);
    }

    // The PUT needs the token header.
    let upload_url = ticket["upload_url"].as_str().unwrap();
    assert_eq!(c.put(upload_url).body("hello").send().await.unwrap().status().as_u16(), 403);
    let token = ticket["upload_headers"]["x-upload-token"].as_str().unwrap();
    assert_eq!(c.put(upload_url).header("x-upload-token", token).body("hello").send().await.unwrap().status().as_u16(), 200);
    assert_eq!(s.stats.uploads.load(Ordering::SeqCst), 1);
    assert_eq!(c.get(&url).send().await.unwrap().text().await.unwrap(), "hello");

    // A create naming the issued url is accepted; an outside url is not.
    let mut good = body("with a picture");
    good["input"]["image_url"] = json!(url);
    assert_eq!(create(&c, &s.api, Some(KEY), "u1", &good).await.status().as_u16(), 202);
    let mut bad = body("with a picture");
    bad["input"]["image_url"] = json!("http://elsewhere/x.png");
    let r = create(&c, &s.api, Some(KEY), "u2", &bad).await;
    assert_eq!(r.status().as_u16(), 422);
    let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
    assert_eq!(v["error"]["code"], "invalid_input");
    assert_eq!(v["error"]["message"], "unknown url");

    // The quote and the balance, on the documented routes.
    let q = c.post(format!("{}/v1/generations/quote", s.api)).header("Authorization", &auth).body(body("x").to_string()).send().await.unwrap();
    assert_eq!(q.status().as_u16(), 200);
    let q: Value = serde_json::from_slice(&q.bytes().await.unwrap()).unwrap();
    assert_eq!((q["object"].as_str(), q["currency"].as_str(), q["quoted_usd"].as_f64()), (Some("quote"), Some("usd"), Some(0.45)), "{q}");
    for field in ["model", "reserved_usd", "estimated_seconds"] {
        assert!(!q[field].is_null(), "the quote lacks {field}: {q}");
    }
    let old = c.post(format!("{}/v1/quotes", s.api)).header("Authorization", &auth).body(body("x").to_string()).send().await.unwrap();
    assert_eq!(old.status().as_u16(), 404, "the guessed route of 3a is gone");
    let (_, bal) = get_json(&c, &format!("{}/v1/balance", s.api)).await;
    assert_eq!((bal["object"].as_str(), bal["available_usd"].as_f64()), (Some("balance"), Some(100.0)), "{bal}");
    for field in ["currency", "held_usd", "balance_usd", "available_credits", "held_credits", "balance_credits"] {
        assert!(!bal[field].is_null(), "the balance lacks {field}: {bal}");
    }

    // No key, or a wrong key: 401 on every call.
    for key in [None, Some("wrong")] {
        assert_eq!(create(&c, &s.api, key, "z", &body("x")).await.status().as_u16(), 401);
        let mut r = c.get(format!("{}/v1/generations/gen_000001", s.api));
        if let Some(k) = key {
            r = r.header("Authorization", format!("Bearer {k}"));
        }
        let r = r.send().await.unwrap();
        assert_eq!(r.status().as_u16(), 401);
        let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
        assert_eq!(v["error"]["code"], "unauthorized");
        assert_request_id(&v);
    }
    assert_eq!(c.post(format!("{}/v1/uploads", s.api)).body("{}").send().await.unwrap().status().as_u16(), 401);
    s.stop().await;
}

#[tokio::test]
async fn the_result_is_the_sample_nearest_to_the_asked_ratio_and_video_input_costs_less() {
    let dir = tempfile::tempdir().unwrap();
    let tall = takes_standin::testutil::tiny_mp4(dir.path(), 1, 90, 160, false).await;
    let wide = takes_standin::testutil::tiny_mp4(dir.path(), 1, 160, 90, false).await;
    let s = takes_standin::serve(takes_standin::Options {
        api: "127.0.0.1:0".parse().unwrap(),
        files: "127.0.0.1:0".parse().unwrap(),
        samples: vec![tall.clone(), wide.clone()],
        job_ms: 60,
        key: KEY.to_string(),
    })
    .await
    .unwrap();
    let c = client();
    for (ratio, want) in [("16:9", &wide), ("9:16", &tall), ("adaptive", &tall)] {
        let mut b = body("x");
        b["input"]["aspect_ratio"] = json!(ratio);
        let r = create(&c, &s.api, Some(KEY), ratio, &b).await;
        assert_eq!(r.status().as_u16(), 202);
        let id = serde_json::from_slice::<Value>(&r.bytes().await.unwrap()).unwrap()["id"].as_str().unwrap().to_string();
        wait_for(&c, &s.api, &id, "succeeded", Duration::from_secs(3)).await;
        let r = c.get(format!("{}/r/{id}.mp4", s.files)).send().await.unwrap();
        assert_eq!(r.bytes().await.unwrap().to_vec(), std::fs::read(want).unwrap(), "{ratio}");
    }
    // 5 s at 720p with a video input: 5 x 0.15; a missing duration counts as 5 s.
    let q = |input: Value| {
        let c = c.clone();
        let url = format!("{}/v1/generations/quote", s.api);
        async move {
            let r = c.post(url).header("Authorization", format!("Bearer {KEY}")).body(json!({"input": input}).to_string()).send().await.unwrap();
            serde_json::from_slice::<Value>(&r.bytes().await.unwrap()).unwrap()["quoted_usd"].clone()
        }
    };
    assert_eq!(q(json!({"resolution": "720p", "duration": 5, "video_urls": ["x"]})).await, 0.75);
    assert_eq!(q(json!({"resolution": "720p"})).await, 1.05);
    assert_eq!(q(json!({"duration": 4})).await, 0.36);
    s.stop().await;
}
