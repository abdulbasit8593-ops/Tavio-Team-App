use std::sync::Arc;
use takes_core::types::MediaKind;
use takes_media::*;

struct Fx {
    _dir: tempfile::TempDir,
    store: Arc<Store>,
    hex: String,
}

fn fixture() -> Fx {
    fixture_of(10_000)
}

fn fixture_of(size: usize) -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let src = dir.path().join("src.mp4");
    let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(&src, &bytes).unwrap();
    let hex = store.put_file(MediaKind::Proxy, &src).unwrap().to_hex();
    Fx { _dir: dir, store: Arc::new(store), hex }
}

#[test]
fn serves_a_range_behind_the_token() {
    let f = fixture();
    let hex = &f.hex;
    let lb = serve_loopback(f.store.clone()).unwrap();
    let r = ureq::get(&format!("{}/proxy/{hex}.mp4", lb.base())).set("Range", "bytes=100-199").call().unwrap();
    assert_eq!(r.status(), 206);
    assert_eq!(r.header("Content-Range"), Some("bytes 100-199/10000"));
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut r.into_reader(), &mut body).unwrap();
    assert_eq!(body, (100..200).map(|i| (i % 251) as u8).collect::<Vec<_>>());
}

#[test]
fn a_wrong_token_is_404() {
    let f = fixture();
    let hex = &f.hex;
    let lb = serve_loopback(f.store.clone()).unwrap();
    let url = format!("http://{}/nope/proxy/{hex}.mp4", lb.addr);
    assert!(matches!(ureq::get(&url).call(), Err(ureq::Error::Status(404, _))));
}

#[test]
fn the_query_is_ignored() {
    let f = fixture();
    let hex = &f.hex;
    let lb = serve_loopback(f.store.clone()).unwrap();
    assert_eq!(ureq::get(&format!("{}/proxy/{hex}.mp4?o=7", lb.base())).call().unwrap().status(), 200);
}

#[test]
fn an_open_range_is_capped_at_the_chunk() {
    let f = fixture();
    let hex = &f.hex;
    let lb = serve_loopback_with_chunk(f.store.clone(), 1000).unwrap();
    let r = ureq::get(&format!("{}/proxy/{hex}.mp4", lb.base())).set("Range", "bytes=0-").call().unwrap();
    assert_eq!(r.status(), 206);
    assert_eq!(r.header("Content-Range"), Some("bytes 0-999/10000"));
    assert_eq!(r.header("Content-Length"), Some("1000"));
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut r.into_reader(), &mut body).unwrap();
    assert_eq!(body.len(), 1000);
}

#[test]
fn the_default_cap_is_the_media_chunk() {
    let f = fixture_of(3 * 1024 * 1024);
    let hex = &f.hex;
    let lb = serve_loopback(f.store.clone()).unwrap();
    let r = ureq::get(&format!("{}/proxy/{hex}.mp4", lb.base())).set("Range", "bytes=0-").call().unwrap();
    assert_eq!(r.status(), 206);
    assert_eq!(r.header("Content-Range").unwrap(), format!("bytes 0-{}/{}", MEDIA_CHUNK - 1, 3 * 1024 * 1024));
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut r.into_reader(), &mut body).unwrap();
    assert_eq!(body.len() as u64, MEDIA_CHUNK);
}

/// Clients that stop reading (Chromium does, once its media buffer is full) never starve the others.
#[test]
fn a_request_is_answered_while_other_clients_hold_theirs_unread() {
    use std::io::Write;
    use std::time::Duration;
    // Large enough that one unread answer fills the socket buffers and blocks its writer.
    let f = fixture_of(64 * 1024 * 1024);
    let hex = &f.hex;
    let lb = serve_loopback_with_chunk(f.store.clone(), u64::MAX).unwrap();
    // More holders than the old fixed pool had workers.
    let holders: Vec<std::net::TcpStream> = (0..6)
        .map(|_| {
            let mut s = std::net::TcpStream::connect(lb.addr).unwrap();
            write!(s, "GET /{}/proxy/{hex}.mp4 HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=0-\r\n\r\n", lb.token).unwrap();
            s
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(1)).build();
    let r = agent.get(&format!("{}/proxy/{hex}.mp4", lb.base())).set("Range", "bytes=0-99").call().unwrap();
    assert!(r.status() == 200 || r.status() == 206, "{}", r.status());
    drop(holders);
}

#[test]
fn listens_on_loopback_only_with_a_long_token() {
    let f = fixture();
    let lb = serve_loopback(f.store.clone()).unwrap();
    assert!(lb.addr.ip().is_loopback());
    assert_eq!(lb.token.len(), 32);
}

#[test]
fn a_reference_is_served_with_cors_and_traversal_is_404() {
    let f = fixture();
    let hex = f.store.put_ref_bytes(b"ref bytes", "png").unwrap().to_hex();
    let lb = serve_loopback(f.store.clone()).unwrap();
    let r = ureq::get(&format!("{}/ref/{hex}.png", lb.base())).call().unwrap();
    assert_eq!((r.status(), r.header("Content-Type"), r.header("Access-Control-Allow-Origin")), (200, Some("image/png"), Some("*")));
    for p in [format!("ref/{hex}.exe"), format!("ref/{hex}.jpg")] {
        assert!(matches!(ureq::get(&format!("{}/{p}", lb.base())).call(), Err(ureq::Error::Status(404, _))), "{p}");
    }
}

/// The store is looked up per request (the signed-in account's), with one token for the whole launch.
#[test]
fn a_resolving_loopback_serves_whichever_store_is_current() {
    use std::sync::Mutex;
    let (a, b) = (fixture(), fixture_of(5_000));
    let current: Arc<Mutex<Option<Arc<Store>>>> = Arc::new(Mutex::new(Some(a.store.clone())));
    let pick = current.clone();
    let lb = serve_loopback_resolving(Arc::new(move || pick.lock().unwrap().clone())).unwrap();
    // the length of a whole answer, or the error status
    let get = |hex: &str| match ureq::get(&format!("{}/proxy/{hex}.mp4", lb.base())).call() {
        Ok(r) => Ok(r.header("Content-Length").unwrap_or_default().to_string()),
        Err(ureq::Error::Status(code, _)) => Err(code),
        Err(e) => panic!("{e}"),
    };
    assert_eq!(get(&a.hex), Ok("10000".to_string()));
    assert_eq!(get(&b.hex), Err(404), "another account's file is not served");
    *current.lock().unwrap() = Some(b.store.clone());
    assert_eq!(get(&b.hex), Ok("5000".to_string()));
    assert_eq!(get(&a.hex), Err(404));
    // nobody signed in: every request is 404
    *current.lock().unwrap() = None;
    assert_eq!(get(&b.hex), Err(404));
    // ranges are capped at the media chunk like serve_loopback
    *current.lock().unwrap() = Some(b.store.clone());
    let r = ureq::get(&format!("{}/proxy/{}.mp4", lb.base(), b.hex)).set("Range", "bytes=0-").call().unwrap();
    assert_eq!(r.status(), 206);
}
