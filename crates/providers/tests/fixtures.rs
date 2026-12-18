//! The provider answers written by hand from the providers' documents (each file names its source in `_source`), read
//! through the adapters' pure parsers. Nothing secret is in any fixture.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use takes_providers::*;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures")
}

fn load(provider: &str, name: &str) -> Value {
    let path = dir().join(provider).join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn revana(name: &str) -> Value {
    load("revana", name)
}

fn failed(p: Result<Poll, ProviderError>) -> Failure {
    match p {
        Ok(Poll::Failed(f)) => f,
        other => panic!("not a failure: {other:?}"),
    }
}

#[test]
fn revana_fixtures_parse_to_the_neutral_words() {
    assert_eq!(revana_poll(&revana("create_202.json")), Ok(Poll::Queued));
    assert_eq!(revana_poll(&revana("queued.json")), Ok(Poll::Queued));
    assert_eq!(revana_poll(&revana("running.json")), Ok(Poll::Running { progress: None }));
    assert_eq!(
        revana_poll(&revana("succeeded.json")),
        Ok(Poll::Succeeded { files: vec![OutFile { kind: OutKind::Video, url: "https://files.revana.example/out.mp4".into() }], cost_usd: Some(0.36) })
    );
    let f = failed(revana_poll(&revana("failed_real_person.json")));
    assert_eq!((f.code.as_str(), f.reason.as_str(), f.detail.as_str()), ("content_policy", "real_person", "content_policy: real_person"));
    let f = failed(revana_poll(&revana("failed_model_busy.json")));
    assert_eq!((f.code.as_str(), f.reason.as_str()), ("provider_busy", "busy"));
    assert_eq!(f.detail, "model_busy: The model is busy. Try again later.");

    assert_eq!(revana_error(402, None, &revana("error_402.json")), ProviderError::NoCredit);
    assert!(matches!(revana_error(409, None, &revana("error_409.json")), ProviderError::Http { status: 409, .. }));
    assert_eq!(revana_error(429, Some(Duration::from_secs(7)), &revana("error_429.json")), ProviderError::Busy { retry_after: Some(Duration::from_secs(7)) });
    let e = |code: &str| json!({"error": {"code": code, "message": format!("about {code}"), "request_id": "req_00000000000000000000"}});
    assert_eq!(revana_error(422, Some(Duration::from_secs(3)), &e("max_cost_exceeded")), ProviderError::Busy { retry_after: None });
    assert_eq!(revana_error(403, None, &e("account_disabled")), ProviderError::Auth);
    assert_eq!(revana_error(401, None, &e("unauthorized")), ProviderError::Auth);
    assert_eq!(revana_error(422, None, &e("invalid_input")), ProviderError::Invalid("about invalid_input".into()));
    assert_eq!(revana_error(400, None, &e("invalid_request")), ProviderError::Invalid("about invalid_request".into()));
    assert_eq!(revana_error(413, None, &e("body_too_large")), ProviderError::Invalid("about body_too_large".into()));
    assert_eq!(revana_error(503, Some(Duration::from_secs(2)), &e("busy")), ProviderError::Busy { retry_after: Some(Duration::from_secs(2)) });
    assert!(matches!(revana_error(500, None, &e("server_error")), ProviderError::Http { status: 500, .. }));
    // a message-less refusal keeps its code; a body that is not JSON still keeps the status
    assert_eq!(revana_error(422, None, &json!({"error": {"code": "model_not_available"}})), ProviderError::Invalid("model_not_available".into()));
    assert!(matches!(revana_error(502, None, &Value::Null), ProviderError::Http { status: 502, .. }));

    // the quote, the balance and the upload ticket carry the documented fields the adapter reads
    assert_eq!(revana("quote.json")["quoted_usd"].as_f64(), Some(0.45));
    assert_eq!(revana("balance.json")["available_usd"].as_f64(), Some(12.5));
    let up = revana("upload.json");
    for field in ["id", "url", "expires_at", "upload_url", "upload_method", "upload_headers", "upload_expires_at", "content_type", "bytes", "filename"] {
        assert!(!up[field].is_null(), "upload.json lacks {field}");
    }
    let strict = net::UrlRule { local_ok: false, hosts: Vec::new() };
    assert!(net::check_url(up["url"].as_str().unwrap(), &strict).is_ok());
    assert!(net::check_url(up["upload_url"].as_str().unwrap(), &strict).is_ok());
}

#[test]
fn every_failure_code_has_its_neutral_words() {
    let gen = |code: &str, reason: Option<&str>| {
        let mut err = json!({"code": code, "message": "m", "retryable": false});
        if let Some(r) = reason {
            err["reason"] = json!(r);
        }
        json!({"id": "gen_1", "object": "generation", "status": "failed", "output": null, "cost_usd": 0, "error": err})
    };
    for (code, reason, want) in [
        ("content_policy", Some("sexual"), ("content_policy", "sexual")),
        ("content_policy", Some("minors"), ("content_policy", "minors")),
        ("content_policy", Some("copyright"), ("content_policy", "copyright")),
        ("content_policy", None, ("content_policy", "refused")),
        ("model_declined", None, ("content_policy", "refused")),
        ("review_required", None, ("content_policy", "refused")),
        ("invalid_input", None, ("invalid_input", "invalid")),
        ("reference_changed", None, ("invalid_input", "invalid")),
        ("model_busy", None, ("provider_busy", "busy")),
        ("model_unavailable", None, ("provider_busy", "busy")),
        ("all_routes_failed", None, ("provider_busy", "busy")),
        ("max_cost_exceeded", None, ("provider_busy", "busy")),
        ("timeout", None, ("timeout", "timeout")),
        ("processing_failed", None, ("provider_error", "error")),
        ("something_new", None, ("provider_error", "error")),
    ] {
        let f = failed(revana_poll(&gen(code, reason)));
        assert_eq!((f.code.as_str(), f.reason.as_str()), want, "{code}");
        assert_eq!(f.detail, format!("{code}: {}", reason.unwrap_or("m")), "{code}");
    }
    // a success without a file, and a state no one knows, are not taken as anything
    assert!(matches!(revana_poll(&json!({"status": "succeeded", "output": {"urls": []}})), Err(ProviderError::Other(_))));
    assert!(matches!(revana_poll(&json!({"status": "paused"})), Err(ProviderError::Other(_))));
}

/// Every file under `dir`, recursively.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// Every string inside a JSON value (also the strings inside a JSON string, as Kie's `resultJson`).
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            if let Ok(inner) = serde_json::from_str::<Value>(s) {
                if inner.is_object() || inner.is_array() {
                    strings(&inner, out);
                }
            }
            out.push(s.clone());
        }
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.iter().for_each(|(k, x)| {
            out.push(k.clone());
            strings(x, out)
        }),
        _ => {}
    }
}

#[test]
fn no_fixture_holds_a_secret() {
    let all = files(&dir());
    assert!(all.len() >= 12, "the fixtures are missing: {all:?}");
    for path in all {
        let text = std::fs::read_to_string(&path).unwrap();
        for word in ["Bearer ", "api_key", "apiKey", "Authorization", "X-Amz-", "Signature="] {
            assert!(!text.contains(word), "{} holds {word:?}", path.display());
        }
        // a key's "sk-" starts a word ("get-task-detail" in a source address is no key)
        let key_like = text.match_indices("sk-").any(|(i, _)| i == 0 || !text.as_bytes()[i - 1].is_ascii_alphanumeric());
        assert!(!key_like, "{} holds a key-like \"sk-\"", path.display());
        let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(v["_source"].as_str().is_some_and(|s| s.starts_with("https://")), "{} names no source", path.display());
        let mut all_strings = Vec::new();
        strings(&v, &mut all_strings);
        for s in all_strings {
            if let Some((_, query)) = s.split_once('?') {
                assert!(query.is_empty(), "{} has an address with a query: {s}", path.display());
            }
        }
    }
}

fn kie(name: &str) -> Value {
    load("kie", name)
}

const RATE: f64 = 0.005;

#[test]
fn kie_fixtures_parse_to_the_neutral_words() {
    let video = |u: &str| OutFile { kind: OutKind::Video, url: u.to_string() };
    let last = |u: &str| OutFile { kind: OutKind::LastFrame, url: u.to_string() };
    assert_eq!(
        kie_poll(&kie("success.json"), RATE),
        Ok(Poll::Succeeded { files: vec![video("https://tempfile.kie.example/out.mp4")], cost_usd: Some(0.56) })
    );
    assert_eq!(
        kie_poll(&kie("success_last_frame.json"), RATE),
        Ok(Poll::Succeeded { files: vec![video("https://tempfile.kie.example/out.mp4"), last("https://tempfile.kie.example/last.jpg")], cost_usd: Some(0.56) })
    );
    // assumption A7: the last frame may come as one string
    let mut one = kie("success_last_frame.json");
    one["data"]["resultJson"] = json!(json!({"resultUrls": ["https://tempfile.kie.example/out.mp4"], "lastFrameUrl": "https://tempfile.kie.example/last.jpg"}).to_string());
    assert_eq!(
        kie_poll(&one, RATE),
        Ok(Poll::Succeeded { files: vec![video("https://tempfile.kie.example/out.mp4"), last("https://tempfile.kie.example/last.jpg")], cost_usd: Some(0.56) })
    );
    // another account's rate; no charge reported -> none
    assert!(matches!(kie_poll(&kie("success.json"), 0.004), Ok(Poll::Succeeded { cost_usd: Some(c), .. }) if (c - 0.448).abs() < 1e-9));
    let mut free = kie("success.json");
    free["data"]["creditsConsumed"] = json!(0);
    assert!(matches!(kie_poll(&free, RATE), Ok(Poll::Succeeded { cost_usd: None, .. })));
    free["data"].as_object_mut().unwrap().remove("creditsConsumed");
    assert!(matches!(kie_poll(&free, RATE), Ok(Poll::Succeeded { cost_usd: None, .. })));
    // a success without a video, or with a resultJson that is not JSON, is not taken
    let mut empty = kie("success.json");
    empty["data"]["resultJson"] = json!("{\"resultUrls\":[]}");
    assert!(matches!(kie_poll(&empty, RATE), Err(ProviderError::Other(_))));
    empty["data"]["resultJson"] = json!("not json");
    assert!(matches!(kie_poll(&empty, RATE), Err(ProviderError::Other(_))));

    assert_eq!(kie_poll(&kie("waiting.json"), RATE), Ok(Poll::Queued));
    let mut queuing = kie("waiting.json");
    queuing["data"]["state"] = json!("queuing");
    assert_eq!(kie_poll(&queuing, RATE), Ok(Poll::Queued));
    assert_eq!(kie_poll(&kie("generating.json"), RATE), Ok(Poll::Running { progress: Some(40) }));
    let mut no_progress = kie("generating.json");
    no_progress["data"].as_object_mut().unwrap().remove("progress");
    assert_eq!(kie_poll(&no_progress, RATE), Ok(Poll::Running { progress: None }));
    // assumption A8: only a number from 0 to 100 is a progress
    for odd in [json!(140), json!(-3), json!("40"), json!(null)] {
        let mut g = kie("generating.json");
        g["data"]["progress"] = odd.clone();
        assert_eq!(kie_poll(&g, RATE), Ok(Poll::Running { progress: None }), "{odd}");
    }

    let f = failed(kie_poll(&kie("fail_face.json"), RATE));
    assert_eq!((f.code.as_str(), f.reason.as_str()), ("content_policy", "real_person"));
    assert_eq!(f.detail, "501: The input image may contain a real person and cannot be processed");
    let f = failed(kie_poll(&kie("fail_other.json"), RATE));
    assert_eq!((f.code.as_str(), f.reason.as_str()), ("provider_error", "error"));
    assert_eq!(f.detail, "500: Internal error during generation");
    // ruling C6: an unknown task on poll keeps its 422
    assert!(matches!(kie_poll(&kie("unknown_task.json"), RATE), Err(ProviderError::Http { status: 422, .. })));

    let code = |v: &Value| kie_code(v["code"].as_i64().unwrap(), v["msg"].as_str().unwrap());
    assert_eq!(code(&kie("create_402.json")), ProviderError::NoCredit);
    assert_eq!(code(&kie("create_429.json")), ProviderError::Busy { retry_after: None });
    assert_eq!(kie_code(455, "Service maintenance"), ProviderError::Busy { retry_after: None });
    assert_eq!(kie_code(401, "Unauthorized"), ProviderError::Auth);
    assert_eq!(kie_code(422, "bad input"), ProviderError::Invalid("bad input".into()));
    for c in [404, 433, 500, 501, 505] {
        assert!(matches!(kie_code(c, "x"), ProviderError::Http { status, .. } if i64::from(status) == c), "{c}");
    }
    // the documented answers carry what the adapter reads
    assert_eq!(kie("create_ok.json")["data"]["taskId"].as_str(), Some("3f2a9c1e7b4d4e0f9a8b6c5d4e3f2a1b"));
    assert_eq!(kie("credit.json")["data"].as_f64(), Some(20000.0));
    let up = kie("upload.json");
    for field in ["fileName", "filePath", "downloadUrl", "fileSize", "mimeType", "uploadedAt"] {
        assert!(!up["data"][field].is_null(), "upload.json lacks {field}");
    }
    let strict = net::UrlRule { local_ok: false, hosts: Vec::new() };
    assert!(net::check_url(up["data"]["downloadUrl"].as_str().unwrap(), &strict).is_ok());
}

#[test]
fn kie_failure_words_follow_assumption_a6() {
    let fail = |msg: &str| {
        let mut v = kie("fail_other.json");
        v["data"]["failMsg"] = json!(msg);
        failed(kie_poll(&v, RATE))
    };
    for msg in ["Real person detected", "contains a real-person", "A HUMAN face", "face detected", "portrait rights", "likeness", "privacy protection"] {
        let f = fail(msg);
        assert_eq!((f.code.as_str(), f.reason.as_str()), ("content_policy", "real_person"), "{msg}");
    }
    for msg in ["Content policy violation", "sensitive content", "violates the rules", "NSFW", "copyright", "moderation failed"] {
        let f = fail(msg);
        assert_eq!((f.code.as_str(), f.reason.as_str()), ("content_policy", "refused"), "{msg}");
    }
    for msg in ["Service busy, please try again later", "server overloaded", "no capacity", "please Try Again"] {
        let f = fail(msg);
        assert_eq!((f.code.as_str(), f.reason.as_str()), ("provider_busy", "busy"), "{msg}");
    }
    for msg in ["", "unknown", "generation failed"] {
        let f = fail(msg);
        assert_eq!((f.code.as_str(), f.reason.as_str()), ("provider_error", "error"), "{msg}");
    }
    // failCode may come as a number
    let mut v = kie("fail_face.json");
    v["data"]["failCode"] = json!(501);
    assert!(failed(kie_poll(&v, RATE)).detail.starts_with("501: "));
}
