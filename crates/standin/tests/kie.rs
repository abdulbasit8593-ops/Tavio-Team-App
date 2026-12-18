use std::time::{Duration, Instant};

use reqwest::Client;
use serde_json::{json, Value};
use takes_standin::testutil::{start, KEY};

fn client() -> Client {
    Client::builder().no_proxy().build().unwrap()
}

/// Posts to the API with a key; asserts the HTTP status is always 200 and returns the body.
async fn post(c: &Client, url: &str, key: &str, body: Value) -> Value {
    let r = c.post(url).header("Authorization", format!("Bearer {key}")).body(body.to_string()).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200, "Kie answers HTTP 200 whatever happens");
    serde_json::from_slice(&r.bytes().await.unwrap()).unwrap()
}

async fn record(c: &Client, api: &str, id: &str) -> Value {
    let r = c.get(format!("{api}/api/v1/jobs/recordInfo?taskId={id}")).header("Authorization", format!("Bearer {KEY}")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    serde_json::from_slice(&r.bytes().await.unwrap()).unwrap()
}

fn task(prompt: &str) -> Value {
    json!({"model": "bytedance/seedance-2-5", "input": {"prompt": prompt, "duration": 5, "resolution": "480p", "aspect_ratio": "9:16"}})
}

async fn make(c: &Client, api: &str, prompt: &str) -> String {
    let v = post(c, &format!("{api}/api/v1/jobs/createTask"), KEY, task(prompt)).await;
    assert_eq!(v["code"], 200, "{v}");
    assert_eq!(v["msg"], "success");
    v["data"]["taskId"].as_str().unwrap().to_string()
}

async fn until(c: &Client, api: &str, id: &str, state: &str) -> (Vec<String>, Value) {
    let end = Instant::now() + Duration::from_secs(3);
    let mut seen: Vec<String> = Vec::new();
    loop {
        let v = record(c, api, id).await;
        let s = v["data"]["state"].as_str().unwrap().to_string();
        if seen.last() != Some(&s) {
            seen.push(s.clone());
        }
        if s == state || Instant::now() > end {
            return (seen, v);
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

#[tokio::test]
async fn kie_answers_200_and_tells_in_the_body() {
    let (s, _dir, mp4) = start(300).await;
    let c = client();
    let create_url = format!("{}/api/v1/jobs/createTask", s.api);

    let v = post(&c, &create_url, "wrong", task("x")).await;
    assert_eq!(v, json!({"code": 401, "msg": "Unauthorized"}));
    let r = c.get(format!("{}/api/v1/jobs/recordInfo?taskId=x", s.api)).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(serde_json::from_slice::<Value>(&r.bytes().await.unwrap()).unwrap()["code"], 401);

    // No idempotency: two identical creates make two tasks.
    let a = make(&c, &s.api, "a dog").await;
    let b = make(&c, &s.api, "a dog").await;
    assert_ne!(a, b);
    assert_eq!(s.stats.jobs.load(std::sync::atomic::Ordering::SeqCst), 2);

    let (seen, v) = until(&c, &s.api, &a, "success").await;
    assert_eq!(v["data"]["state"], "success", "seen {seen:?}");
    assert!(seen.iter().any(|x| x == "waiting" || x == "queuing"), "seen {seen:?}");
    assert!(seen.iter().any(|x| x == "generating"), "seen {seen:?}");
    assert!(seen.iter().all(|x| ["waiting", "queuing", "generating", "success"].contains(&x.as_str())), "seen {seen:?}");
    let result: Value = serde_json::from_str(v["data"]["resultJson"].as_str().unwrap()).unwrap();
    let urls = result["resultUrls"].as_array().unwrap();
    assert_eq!(urls.len(), 1);
    assert_eq!(v["data"]["creditsConsumed"], 90);
    let got = c.get(urls[0].as_str().unwrap()).send().await.unwrap();
    assert_eq!(got.bytes().await.unwrap().to_vec(), std::fs::read(&mp4).unwrap());

    // #fail: state fail and the real-person sentence.
    let f = make(&c, &s.api, "face #fail").await;
    let (_, v) = until(&c, &s.api, &f, "fail").await;
    assert_eq!(v["data"]["state"], "fail");
    assert_eq!(v["data"]["failCode"], "501");
    assert!(v["data"]["failMsg"].as_str().unwrap().contains("real person"));

    let r = make(&c, &s.api, "song #refuse").await;
    let (_, v) = until(&c, &s.api, &r, "fail").await;
    assert_eq!(v["data"]["failMsg"], "Content policy violation");
    let e = make(&c, &s.api, "oops #error").await;
    let (_, v) = until(&c, &s.api, &e, "fail").await;
    assert_eq!((v["data"]["failCode"].as_str().unwrap(), v["data"]["failMsg"].as_str().unwrap()), ("500", "internal error"));

    // #busy: HTTP 200 with code 429, twice, then a task.
    for _ in 0..2 {
        let v = post(&c, &create_url, KEY, task("rush #busy")).await;
        assert_eq!(v["code"], 429);
    }
    assert_eq!(post(&c, &create_url, KEY, task("rush #busy")).await["code"], 200);
    s.stop().await;
}

#[tokio::test]
async fn kie_uploads_in_one_call_and_knows_only_its_own_urls() {
    let (s, _dir, _mp4) = start(100).await;
    let c = client();
    let boundary = "----standin";
    let mut form = Vec::new();
    for (name, value) in [("uploadPath", "images"), ("fileName", "ref.png")] {
        form.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").into_bytes());
    }
    form.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"ref.png\"\r\nContent-Type: image/png\r\n\r\n").into_bytes());
    form.extend(b"PNGDATA");
    form.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    let r = c
        .post(format!("{}/api/file-stream-upload", s.api))
        .header("Authorization", format!("Bearer {KEY}"))
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(form)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
    assert_eq!(v["code"], 200, "{v}");
    let url = v["data"]["downloadUrl"].as_str().unwrap().to_string();
    assert_eq!(c.get(&url).send().await.unwrap().text().await.unwrap(), "PNGDATA");

    let create_url = format!("{}/api/v1/jobs/createTask", s.api);
    let mut good = task("with a picture");
    good["input"]["image_urls"] = json!([url]);
    assert_eq!(post(&c, &create_url, KEY, good).await["code"], 200);
    let mut bad = task("with a picture");
    bad["input"]["image_urls"] = json!(["http://elsewhere/x.png"]);
    assert_eq!(post(&c, &create_url, KEY, bad).await["code"], 422);
    s.stop().await;
}

#[tokio::test]
async fn kie_takes_an_upload_larger_than_the_default_body_limit() {
    let (s, _dir, _mp4) = start(100).await;
    let c = client();
    let boundary = "----standin";
    let big = vec![7u8; 5 * 1024 * 1024];
    let mut form = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"big.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
    form.extend(&big);
    form.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    let r = c
        .post(format!("{}/api/file-stream-upload", s.api))
        .header("Authorization", format!("Bearer {KEY}"))
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(form)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
    assert_eq!(v["code"], 200, "{v}");
    let url = v["data"]["downloadUrl"].as_str().unwrap().to_string();
    assert_eq!(c.get(&url).send().await.unwrap().bytes().await.unwrap().len(), big.len());
    s.stop().await;
}

#[tokio::test]
async fn the_stand_in_refuses_a_non_loopback_address() {
    let dir = tempfile::tempdir().unwrap();
    let mp4 = takes_standin::testutil::tiny_mp4(dir.path(), 1, 90, 160, false).await;
    for (api, files) in [("0.0.0.0:0", "127.0.0.1:0"), ("127.0.0.1:0", "0.0.0.0:0"), ("192.168.1.5:0", "127.0.0.1:0")] {
        let r = takes_standin::serve(takes_standin::Options {
            api: api.parse().unwrap(),
            files: files.parse().unwrap(),
            samples: vec![mp4.clone()],
            job_ms: 50,
            key: KEY.to_string(),
        })
        .await;
        let e = r.err().unwrap_or_else(|| panic!("{api} / {files} was accepted"));
        assert!(e.contains("loopback"), "{e}");
    }
    let ok = takes_standin::serve(takes_standin::Options {
        api: "[::1]:0".parse().unwrap(),
        files: "127.0.0.1:0".parse().unwrap(),
        samples: vec![mp4],
        job_ms: 50,
        key: KEY.to_string(),
    })
    .await;
    if let Ok(s) = ok {
        s.stop().await;
    }
}

#[tokio::test]
async fn the_3b_hashtags_in_the_kie_shape() {
    let (s, _dir, _mp4) = start(150).await;
    let c = client();
    let create_url = format!("{}/api/v1/jobs/createTask", s.api);
    // #down-kie: always maintenance (455); #nocredit: 402; Revana's tag leaves Kie alone
    for _ in 0..3 {
        assert_eq!(post(&c, &create_url, KEY, task("x #down-kie")).await["code"], 455);
    }
    assert_eq!(post(&c, &create_url, KEY, task("x #nocredit")).await["code"], 402);
    make(&c, &s.api, "x #down-revana").await;
    // #late-busy: taken, then failed as busy
    let id = make(&c, &s.api, "x #late-busy").await;
    let (_, v) = until(&c, &s.api, &id, "fail").await;
    assert_eq!((v["data"]["failCode"].as_str(), v["data"]["failMsg"].as_str()), (Some("500"), Some("Service busy, please try again later")), "{v}");
    // #inside: succeeds with an address inside a private network
    let id = make(&c, &s.api, "x #inside").await;
    let (_, v) = until(&c, &s.api, &id, "success").await;
    let result: Value = serde_json::from_str(v["data"]["resultJson"].as_str().unwrap()).unwrap();
    assert_eq!(result["resultUrls"], json!(["http://10.1.2.3/r.mp4"]));
    s.stop().await;
}

#[tokio::test]
async fn the_documented_kie_fields() {
    let (s, _dir, _mp4) = start(150).await;
    let c = client();
    // the upload answer has every documented field
    let boundary = "----standin";
    let mut form = Vec::new();
    for (name, value) in [("uploadPath", "takes"), ("fileName", "ref.png")] {
        form.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").into_bytes());
    }
    form.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"ref.png\"\r\nContent-Type: image/png\r\n\r\n").into_bytes());
    form.extend(b"PNGDATA");
    form.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    let r = c
        .post(format!("{}/api/file-stream-upload", s.api))
        .header("Authorization", format!("Bearer {KEY}"))
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(form)
        .send()
        .await
        .unwrap();
    let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
    assert_eq!((v["success"].as_bool(), v["code"].as_i64()), (Some(true), Some(200)), "{v}");
    let d = &v["data"];
    assert_eq!((d["fileName"].as_str(), d["filePath"].as_str(), d["fileSize"].as_u64(), d["mimeType"].as_str()), (Some("ref.png"), Some("takes/ref.png"), Some(7), Some("image/png")), "{v}");
    assert!(d["uploadedAt"].is_string() && d["downloadUrl"].is_string(), "{v}");

    // the task record has the documented fields; a last frame when asked for
    let mut body = task("a dog");
    body["input"]["return_last_frame"] = json!(true);
    let v = post(&c, &format!("{}/api/v1/jobs/createTask", s.api), KEY, body.clone()).await;
    let id = v["data"]["taskId"].as_str().unwrap().to_string();
    let first = record(&c, &s.api, &id).await;
    for field in ["taskId", "model", "state", "param", "resultJson", "failCode", "failMsg", "costTime", "createTime", "completeTime", "creditsConsumed", "progress"] {
        assert!(first["data"].get(field).is_some(), "the record lacks {field}: {first}");
    }
    assert_eq!(first["data"]["model"], "bytedance/seedance-2-5");
    assert_eq!(serde_json::from_str::<Value>(first["data"]["param"].as_str().unwrap()).unwrap(), body);
    assert!(first["data"]["completeTime"].is_null(), "{first}");
    let (_, done) = until(&c, &s.api, &id, "success").await;
    let d = &done["data"];
    assert_eq!(d["progress"], 100);
    assert!(d["completeTime"].as_u64().unwrap() >= d["createTime"].as_u64().unwrap() && d["costTime"].as_u64().is_some(), "{done}");
    let result: Value = serde_json::from_str(d["resultJson"].as_str().unwrap()).unwrap();
    let last = result["lastFrameUrl"].as_array().unwrap();
    assert_eq!(last.len(), 1);
    let jpg = c.get(last[0].as_str().unwrap()).send().await.unwrap();
    assert_eq!(jpg.headers()["content-type"], "image/jpeg");
    let bytes = jpg.bytes().await.unwrap();
    assert!(bytes.starts_with(&[0xff, 0xd8]), "not a JPEG");
    // without return_last_frame there is none
    let plain = make(&c, &s.api, "a cat").await;
    let (_, done) = until(&c, &s.api, &plain, "success").await;
    let result: Value = serde_json::from_str(done["data"]["resultJson"].as_str().unwrap()).unwrap();
    assert!(result.get("lastFrameUrl").is_none(), "{result}");
    assert_eq!(c.get(format!("{}/r/{plain}.jpg", s.files)).send().await.unwrap().status().as_u16(), 404);

    // an unknown task, and the credit route
    assert_eq!(record(&c, &s.api, "nope").await, json!({"code": 422, "msg": "recordInfo is null", "data": null}));
    let r = c.get(format!("{}/api/v1/chat/credit", s.api)).header("Authorization", format!("Bearer {KEY}")).send().await.unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&r.bytes().await.unwrap()).unwrap(), json!({"code": 200, "msg": "success", "data": 20000}));
    let r = c.get(format!("{}/api/v1/chat/credit", s.api)).header("Authorization", "Bearer wrong").send().await.unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&r.bytes().await.unwrap()).unwrap()["code"], 401);
    s.stop().await;
}
