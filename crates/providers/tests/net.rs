use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::json;
use takes_providers::net::{check_url, download, is_public, plain_client, UrlRule};
use takes_providers::ProviderError;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn strict() -> UrlRule {
    UrlRule { local_ok: false, hosts: vec![] }
}

fn dev() -> UrlRule {
    UrlRule { local_ok: true, hosts: vec![] }
}

#[test]
fn private_and_odd_addresses_are_refused() {
    let strict = strict();
    for bad in [
        "http://files.example/a.mp4",
        "ftp://files.example/a",
        "file:///etc/passwd",
        "https://10.1.2.3/a",
        "https://192.168.0.5/a",
        "https://172.16.0.1/a",
        "https://127.0.0.1/a",
        "https://127.1/a",
        "https://2130706433/a",
        "https://0x7f.0.0.1/a",
        "https://169.254.169.254/latest",
        "https://[::1]/a",
        "https://[fd00::1]/a",
        "https://[fe80::1]/a",
        "https://[::ffff:10.0.0.1]/a",
        "https://[::ffff:127.0.0.1]/a",
        "https://[::ffff:169.254.169.254]/a",
        "https://[64:ff9b::a9fe:a9fe]/a",
        "https://[2002:a9fe:a9fe::1]/a",
        "https://0.0.0.0/a",
        "https://100.64.1.1/a",
        "https://224.0.0.1/a",
        "https://255.255.255.255/a",
        "https://192.0.2.1/a",
        "https://user:pw@files.example/a",
        "https://user@files.example/a",
        "not a url",
        "https://localhost/a",
        "https://LOCALHOST./a",
        "https://x.localhost/a",
    ] {
        assert!(matches!(check_url(bad, &strict), Err(ProviderError::BadUrl(_))), "{bad}");
    }
    assert!(check_url("https://files.example/a.mp4?sig=1", &strict).is_ok());
    assert!(check_url("https://8.8.8.8/a", &strict).is_ok());
    assert!(check_url("https://[2606:4700::1111]/a", &strict).is_ok());
    // development: loopback (http or https, every form) is fine, other private addresses still are not
    let dev = dev();
    for good in ["http://127.0.0.1:8789/r/x.mp4", "http://localhost:8789/r", "http://[::1]:8789/r", "https://127.0.0.1/a", "http://[::ffff:127.0.0.1]/a", "http://x.localhost/a"] {
        assert!(check_url(good, &dev).is_ok(), "{good}");
    }
    for bad in ["http://10.1.2.3/r/x.mp4", "https://10.1.2.3/a", "https://169.254.169.254/a", "http://files.example/a", "https://[fd00::1]/a", "http://[::ffff:10.0.0.1]/a", "https://user:pw@127.0.0.1/a"] {
        assert!(matches!(check_url(bad, &dev), Err(ProviderError::BadUrl(_))), "{bad}");
    }
    // the refusal's words never repeat any part of the address, a signed query least of all
    for raw in ["http://files.example/a.mp4?sig=SECRET", "https://10.9.9.9/a?sig=SECRET", "https://u:SECRET@files.example/a?sig=SECRET", "https://[::1]/a?sig=SECRET"] {
        let Err(ProviderError::BadUrl(why)) = check_url(raw, &strict) else { panic!("{raw}") };
        assert!(!why.contains("SECRET") && !why.contains("files.example") && !why.contains("10.9.9.9"), "{why}");
    }
    assert!(!is_public("10.0.0.1".parse().unwrap()) && is_public("8.8.8.8".parse().unwrap()));
}

#[test]
fn a_host_list_narrows_it() {
    let rule = UrlRule::from_options(&json!({"download_hosts": ["Files.Example", "cdn.example.net"]}), false);
    assert_eq!(rule.hosts, vec!["files.example".to_string(), "cdn.example.net".to_string()]);
    assert!(check_url("https://files.example/a", &rule).is_ok());
    assert!(check_url("https://FILES.example./a", &rule).is_ok());
    assert!(check_url("https://eu.cdn.example.net/a", &rule).is_ok());
    assert!(check_url("https://evilfiles.example/a", &rule).is_err());
    assert!(check_url("https://files.example.evil.org/a", &rule).is_err());
    assert!(check_url("https://8.8.8.8/a", &rule).is_err(), "an address literal is on no list");
    // the list never lets a private address in either
    let both = UrlRule::from_options(&json!({"download_hosts": ["localhost"]}), false);
    assert!(check_url("https://localhost/a", &both).is_err());
    // loopback with local_ok is exempt from the list (the stand-in); other hosts still are not
    let dev_list = UrlRule::from_options(&json!({"download_hosts": ["files.example"]}), true);
    assert!(check_url("http://127.0.0.1:1/a", &dev_list).is_ok());
    assert!(check_url("https://other.example/a", &dev_list).is_err());
    // no list, no option, a wrong type: any public host
    assert!(UrlRule::from_options(&json!({}), false).hosts.is_empty());
    assert!(UrlRule::from_options(&json!({"download_hosts": []}), false).hosts.is_empty());
}

/// A tiny server: `handler(path, request_number)` writes the whole answer on the stream, then the connection closes.
async fn serve<F, Fut>(handler: F) -> (SocketAddr, Arc<AtomicUsize>)
where
    F: Fn(String, usize, tokio::net::TcpStream) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let (count, handler) = (seen.clone(), Arc::new(handler));
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else { return };
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let got = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..got]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                handler(path, n, s).await;
            });
        }
    });
    (addr, seen)
}

fn sample(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

fn left_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default()
}

#[tokio::test]
async fn a_download_stops_at_the_limit() {
    let body = sample(100_000);
    let served = body.clone();
    let (addr, _) = serve(move |path, _, mut s| {
        let served = served.clone();
        async move {
            match path.as_str() {
                // an honest length
                "/sized" => {
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", served.len()).as_bytes()).await;
                    let _ = s.write_all(&served).await;
                }
                // no length at all: the body runs to the end of the connection
                "/unsized" => {
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").await;
                    let _ = s.write_all(&served).await;
                }
                // chunked: no length either
                "/chunked" => {
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n").await;
                    for part in served.chunks(10_000) {
                        let _ = s.write_all(format!("{:x}\r\n", part.len()).as_bytes()).await;
                        let _ = s.write_all(part).await;
                        let _ = s.write_all(b"\r\n").await;
                    }
                    let _ = s.write_all(b"0\r\n\r\n").await;
                }
                // a length that is false in the small direction: claims 10 bytes, sends the whole file
                "/lying" => {
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n").await;
                    let _ = s.write_all(&served).await;
                }
                // never ends: the server writes until the client hangs up
                _ => {
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").await;
                    let block = vec![7u8; 64 * 1024];
                    let mut sent: u64 = 0;
                    while sent < 2_000_000_000 && s.write_all(&block).await.is_ok() {
                        sent += block.len() as u64;
                    }
                    // record how far it got in the path of a file the test can read back
                    let _ = tokio::fs::write(std::env::temp_dir().join("takes-endless-sent.txt"), sent.to_string()).await;
                }
            }
        }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let client = plain_client(&dev()).unwrap();
    let n = body.len() as u64;
    for path in ["sized", "unsized", "chunked"] {
        let dest = dir.path().join(format!("{path}.mp4"));
        let url = format!("http://{addr}/{path}");
        // at the limit: fine and byte for byte
        download(&client, None, &url, &dest, &dev(), n).await.unwrap_or_else(|e| panic!("{path}: {e:?}"));
        assert_eq!(std::fs::read(&dest).unwrap(), body, "{path}");
        std::fs::remove_file(&dest).unwrap();
        // one byte under: refused, and nothing is left
        let e = download(&client, None, &url, &dest, &dev(), n - 1).await.unwrap_err();
        assert_eq!(e, ProviderError::TooLarge { limit: n - 1 }, "{path}");
        assert!(!dest.exists(), "{path}: a partial file was left");
    }
    // a length above the limit is refused before a byte is written, however much really follows
    let dest = dir.path().join("lying.mp4");
    let r = download(&client, None, &format!("http://{addr}/lying"), &dest, &dev(), 5).await;
    assert!(matches!(r, Err(ProviderError::TooLarge { limit: 5 })), "{r:?}");
    assert!(!dest.exists());
    // an endless body is cut at the limit while it streams
    let dest = dir.path().join("endless.mp4");
    let started = std::time::Instant::now();
    let e = download(&client, None, &format!("http://{addr}/endless"), &dest, &dev(), 1_000_000).await.unwrap_err();
    assert_eq!(e, ProviderError::TooLarge { limit: 1_000_000 });
    assert!(!dest.exists());
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    // the server was cut off long before the 2 GB it was ready to send
    let mut sent = None;
    for _ in 0..100 {
        if let Ok(t) = std::fs::read_to_string(std::env::temp_dir().join("takes-endless-sent.txt")) {
            sent = t.trim().parse::<u64>().ok();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let _ = std::fs::remove_file(std::env::temp_dir().join("takes-endless-sent.txt"));
    assert!(sent.expect("the server noticed the hang-up") < 500_000_000);
    assert!(left_in(dir.path()).is_empty(), "{:?}", left_in(dir.path()));
}

#[tokio::test]
async fn a_file_that_ends_early_leaves_no_file() {
    let (addr, _) = serve(|_, _, mut s| async move {
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\nshort").await;
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("a.mp4");
    let e = download(&plain_client(&dev()).unwrap(), None, &format!("http://{addr}/x"), &dest, &dev(), 1_000_000).await.unwrap_err();
    assert!(matches!(e, ProviderError::Network(_)), "{e:?}");
    assert!(!dest.exists());
}

#[tokio::test]
async fn a_redirect_to_a_private_address_is_refused() {
    for target in ["http://10.1.2.3/x", "http://169.254.169.254/latest/meta-data", "https://[fd00::1]/x", "http://[::ffff:10.0.0.1]/x", "file:///etc/passwd", "https://user:pw@files.example/x"] {
        let t = target.to_string();
        let (addr, seen) = serve(move |_, _, mut s| {
            let t = t.clone();
            async move {
                let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {t}\r\nContent-Length: 0\r\n\r\n").as_bytes()).await;
            }
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("a.mp4");
        let e = download(&plain_client(&dev()).unwrap(), None, &format!("http://{addr}/start"), &dest, &dev(), 1_000_000).await.unwrap_err();
        assert!(matches!(e, ProviderError::BadUrl(_)), "{target}: {e:?}");
        assert_eq!(seen.load(Ordering::SeqCst), 1, "{target}: only the first hop was asked");
        assert!(!dest.exists());
    }
    // a relative Location that stays on the host is followed
    let body = sample(5000);
    let served = body.clone();
    let (addr, seen) = serve(move |path, _, mut s| {
        let served = served.clone();
        async move {
            if path == "/start" {
                let _ = s.write_all(b"HTTP/1.1 302 Found\r\nLocation: /real\r\nContent-Length: 0\r\n\r\n").await;
            } else {
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", served.len()).as_bytes()).await;
                let _ = s.write_all(&served).await;
            }
        }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("a.mp4");
    download(&plain_client(&dev()).unwrap(), None, &format!("http://{addr}/start"), &dest, &dev(), 1_000_000).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    assert_eq!(seen.load(Ordering::SeqCst), 2);
    // a first address that is itself private is refused before any request, in production rules
    let e = download(&plain_client(&strict()).unwrap(), None, &format!("http://{addr}/start"), &dest, &strict(), 1_000_000).await.unwrap_err();
    assert!(matches!(e, ProviderError::BadUrl(_)));
    assert_eq!(seen.load(Ordering::SeqCst), 2, "nothing was asked");
}

#[tokio::test]
async fn too_many_redirects_are_refused() {
    let (addr, seen) = serve(|path, _, mut s| async move {
        let n: u32 = path.trim_start_matches("/h").parse().unwrap_or(0);
        let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nLocation: /h{}\r\nContent-Length: 0\r\n\r\n", n + 1).as_bytes()).await;
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("a.mp4");
    let e = download(&plain_client(&dev()).unwrap(), None, &format!("http://{addr}/h0"), &dest, &dev(), 1_000_000).await.unwrap_err();
    assert_eq!(e, ProviderError::Other("the provider redirected too many times".to_string()));
    assert_eq!(seen.load(Ordering::SeqCst), 4, "the first address and three redirects");
    assert!(!dest.exists());
}

#[tokio::test]
async fn the_key_goes_to_the_providers_own_origin_for_the_first_hop_only() {
    // origin A answers 302 -> origin B (another port); B must not see the Authorization header
    let b_headers = Arc::new(std::sync::Mutex::new(String::new()));
    let b_headers2 = b_headers.clone();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b2 = l.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else { return };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).await.unwrap_or(0);
            *b_headers2.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).to_lowercase();
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await;
        }
    });
    let a_headers = Arc::new(std::sync::Mutex::new(String::new()));
    let a_headers2 = a_headers.clone();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else { return };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).await.unwrap_or(0);
            *a_headers2.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).to_lowercase();
            let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://{b2}/f\r\nContent-Length: 0\r\n\r\n").as_bytes()).await;
        }
    });
    let mut h = reqwest::header::HeaderMap::new();
    h.insert(reqwest::header::AUTHORIZATION, "Bearer the-key".parse().unwrap());
    let keyed = reqwest::Client::builder().default_headers(h).redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let origin: reqwest::Url = format!("http://{a}").parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("a.mp4");
    download(&plain_client(&dev()).unwrap(), Some((&keyed, &origin)), &format!("http://{a}/content"), &dest, &dev(), 1000).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"ok");
    assert!(a_headers.lock().unwrap().contains("authorization: bearer the-key"));
    assert!(!b_headers.lock().unwrap().contains("authorization"));
}

#[tokio::test]
async fn a_name_that_points_inside_is_not_resolved() {
    // production rules: "localhost" resolves to loopback only, so the resolver leaves nothing and the request fails as a
    // network error without ever connecting
    let (addr, seen) = serve(|_, _, mut s| async move {
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await;
    })
    .await;
    let strict_client = plain_client(&strict()).unwrap();
    let e = strict_client.get(format!("http://localhost:{}/", addr.port())).send().await.unwrap_err();
    assert!(e.is_connect(), "{e}");
    assert_eq!(seen.load(Ordering::SeqCst), 0, "no connection reached the local server");
    let e = strict_client.get("https://localhost:9/").send().await.unwrap_err();
    assert!(e.is_connect(), "{e}");
    // a name that resolves to loopback by a subdomain of localhost is dropped too
    let e = strict_client.get(format!("http://x.localhost:{}/", addr.port())).send().await.unwrap_err();
    assert!(e.is_connect() || e.is_request(), "{e}");
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    // development rules keep loopback, so the same name works
    let dev_client = plain_client(&dev()).unwrap();
    let r = dev_client.get(format!("http://localhost:{}/", addr.port())).send().await.unwrap();
    assert_eq!(r.text().await.unwrap(), "ok");
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_answer_code_keeps_its_status_and_leaves_no_file() {
    let (addr, _) = serve(|path, _, mut s| async move {
        let status = match path.as_str() {
            "/gone" => "404 Not Found",
            "/busy" => "503 Service Unavailable\r\nRetry-After: 7",
            "/key" => "403 Forbidden",
            _ => "500 Internal Server Error",
        };
        let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").as_bytes()).await;
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("a.mp4");
    let c = plain_client(&dev()).unwrap();
    let get = |p: &'static str| {
        let (c, dest, url) = (c.clone(), dest.clone(), format!("http://{addr}/{p}"));
        async move { download(&c, None, &url, &dest, &dev(), 1000).await }
    };
    assert!(matches!(get("gone").await, Err(ProviderError::Http { status: 404, .. })));
    assert!(matches!(get("oops").await, Err(ProviderError::Http { status: 500, .. })));
    assert_eq!(get("busy").await, Err(ProviderError::Busy { retry_after: Some(std::time::Duration::from_secs(7)) }));
    assert_eq!(get("key").await, Err(ProviderError::Auth));
    assert!(!dest.exists());
}
