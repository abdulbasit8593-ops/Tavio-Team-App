mod common;

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use takes_app_core::{account_dir, check_server_url, parse_invite_link, Gate, HttpGate, HttpRemote, Remote, RemoteError};
use takes_core::wire::{NewGenerationBody, SignInBody};

/// A tiny HTTP server on this computer answering by "METHOD path": (status, body). It records every
/// Authorization header it sees. Returns its origin.
fn serve(answers: Vec<(&'static str, u16, &'static str)>, seen: Arc<Mutex<Vec<String>>>) -> String {
    serve_at("127.0.0.1:0", answers.into_iter().map(|(k, s, b)| (k, s, b.to_string())).collect(), seen)
}

/// `serve` on the address `addr` (port 0: a free one).
fn serve_at(addr: &str, answers: Vec<(&'static str, u16, String)>, seen: Arc<Mutex<Vec<String>>>) -> String {
    let server = tiny_http::Server::http(addr).unwrap();
    let origin = format!("http://127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let key = format!("{} {}", req.method(), req.url());
            let auth = req.headers().iter().find(|h| h.field.equiv("Authorization")).map(|h| h.value.to_string());
            seen.lock().unwrap().push(auth.unwrap_or_default());
            let (status, body) =
                answers.iter().find(|(k, _, _)| *k == key).map(|(_, s, b)| (*s, b.clone())).unwrap_or((404, "{}".into()));
            let json = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            let _ = req.respond(tiny_http::Response::from_string(body).with_status_code(status).with_header(json));
        }
    });
    origin
}

#[test]
fn http_answers_become_plain_errors() {
    let token = common::random_hex(24);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let unauthorized = r#"{"error":{"code":"unauthorized","message":"Sign in again."}}"#;
    let origin = serve(
        vec![
            ("GET /v1/models", 200, "[]"),
            ("GET /v1/changes?after=7&limit=500", 401, unauthorized),
            ("POST /v1/projects", 409, r#"{"error":{"code":"name_taken","message":"You already have a project with that name.","id":"p1"}}"#),
            ("POST /v1/refs/00ff/claim", 404, r#"{"error":{"code":"not_found","message":"That does not exist."}}"#),
            ("POST /v1/generations", 500, r#"{"error":{"code":"internal","message":"x"}}"#),
            ("DELETE /v1/sessions/current", 204, ""),
            ("GET /v1/stream", 200, "event: change\ndata: {}\n\n:keep-alive\n\nevent: change\ndata: {}\n\n"),
            ("POST /v1/sessions", 401, r#"{"error":{"code":"bad_credentials","message":"The email or the password is not right."}}"#),
        ],
        seen.clone(),
    );
    let remote = HttpRemote::new(&origin, &token);
    assert!(!format!("{remote:?}").contains(&token), "Debug never shows the token");
    assert!(remote.models().unwrap().is_empty());
    assert!(matches!(remote.changes(7, 500), Err(RemoteError::Unauthorized)));
    match remote.create_project("Joint drops") {
        Err(RemoteError::Api { status, code, message, extra }) => {
            assert_eq!((status, code.as_str(), message.as_str()), (409, "name_taken", "You already have a project with that name."));
            assert_eq!(extra["id"], "p1");
        }
        other => panic!("expected the server's refusal, got {other:?}"),
    }
    assert!(!remote.claim_ref("00ff").unwrap(), "404 means the server lacks the file");
    match remote.create_generation(&serde_json::from_value(serde_json::json!({
        "client_key": "k", "project_id": "p", "created_at": 1, "model": "m", "mode": "text", "prompt": "", "params": {}, "refs": []
    })).unwrap()) {
        // the server answered, so a 5xx is its trouble, not "offline" (phase 3b)
        Err(e @ RemoteError::Server(_)) => {
            assert!(!format!("{e:?}").contains(&token));
            assert_eq!(e.sentence(), "The server has a problem. Try again in a moment.");
        }
        other => panic!("a 5xx is server trouble, got {other:?}"),
    }
    remote.sign_out().unwrap();
    let mut events = 0;
    remote.listen(&mut || events += 1, &AtomicBool::new(false)).unwrap();
    assert_eq!(events, 2);
    // a stop that is already set returns at once without a call
    let calls = seen.lock().unwrap().len();
    remote.listen(&mut || events += 1, &AtomicBool::new(true)).unwrap();
    assert_eq!(seen.lock().unwrap().len(), calls);
    assert!(seen.lock().unwrap().iter().all(|a| *a == format!("Bearer {token}")), "every signed-in call carries the token");

    // sign-in: a 401 with the server's sentence is that sentence (C3), and no token is sent
    let body = SignInBody { email: "a@x.co".into(), password: "long enough pw".into(), device: "desk".into() };
    match HttpGate::new().sign_in(&origin, &body) {
        Err(e) => assert_eq!(e.sentence(), "The email or the password is not right."),
        Ok(_) => panic!("refused"),
    }
    assert_eq!(seen.lock().unwrap().last().unwrap(), "");
}

#[test]
fn a_poster_is_read_into_memory_only_up_to_the_cap_and_larger_files_stream_to_disk() {
    let big = vec![7u8; takes_app_core::remote::MEDIA_MAX as usize + 1];
    let small = b"a small poster".to_vec();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let origin = format!("http://127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
    let (b, s) = (big.clone(), small.clone());
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let body = if req.url().ends_with("/big") { b.clone() } else { s.clone() };
            let _ = req.respond(tiny_http::Response::from_data(body));
        }
    });
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    assert_eq!(remote.media(takes_core::types::MediaKind::Poster, "small").unwrap(), small);
    // over the cap: a refusal (the server did answer), so a poster fetch counts it as a failure instead of offline
    assert!(matches!(remote.media(takes_core::types::MediaKind::Poster, "big"), Err(RemoteError::Api { status: 413, .. })), "over the cap");
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("proxy.mp4");
    remote.media_to(takes_core::types::MediaKind::Proxy, "big", &dest).unwrap();
    assert_eq!(std::fs::metadata(&dest).unwrap().len(), big.len() as u64);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no .part left");
}

/// The server answers 410 `original_gone` when the archived original was deleted by hand in Drive (the Drive side's
/// fix): the editor reads the server's own sentence, and nothing is written.
#[test]
fn a_deleted_original_is_the_servers_own_sentence() {
    let sentence = "The original of this video was deleted from the archive.";
    let gone = format!(r#"{{"error":{{"code":"original_gone","message":"{sentence}"}}}}"#);
    let origin = serve_at("127.0.0.1:0", vec![("GET /v1/generations/G1/original", 410, gone)], Arc::new(Mutex::new(Vec::new())));
    let remote = Arc::new(HttpRemote::new(&origin, &common::random_hex(24)));
    let dir = tempfile::tempdir().unwrap();
    match remote.original("G1", &dir.path().join("G1.mp4")) {
        Err(e @ RemoteError::Api { .. }) => {
            assert_eq!(e.sentence(), sentence);
            let RemoteError::Api { status, code, .. } = e else { unreachable!() };
            assert_eq!((status, code.as_str()), (410, "original_gone"));
        }
        other => panic!("expected the server's refusal, got {other:?}"),
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "nothing written");

    // Download says the same: it is what the app's `download` command returns, and the preview shows it in its toast
    let (_d, mut core) = common::core();
    let mut done = common::gen_view("G1", "P1", 1_794_000_000);
    (done.state, done.progress) = (2, 100);
    core.db.write(|db| db.apply_generation(&done)).unwrap();
    core.remote = Some(remote);
    let id: i64 = core.db.read(|db| Ok(db.conn().query_row("SELECT id FROM generations WHERE server_id = 'G1'", [], |r| r.get(0))?)).unwrap();
    assert_eq!(core.download(id, 0).unwrap_err(), sentence);
    let mut files = 0;
    let mut todo = vec![core.downloads.clone()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            if e.path().is_dir() { todo.push(e.path()) } else { files += 1 }
        }
    }
    assert_eq!(files, 0, "no file left in the downloads folder");
    assert!(!core.rows(&[id]).unwrap()[0].downloaded);
}

#[test]
fn no_answer_is_offline() {
    // a port nobody listens on
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let remote = HttpRemote::new(&format!("http://127.0.0.1:{port}"), &common::random_hex(24));
    let e = remote.models().unwrap_err();
    assert!(matches!(e, RemoteError::Offline(_)), "{e:?}");
    assert_eq!(e.sentence(), "Could not reach the server. Try again.");
}

/// Reads one HTTP/1.1 request (its head and a `Content-Length` body) from `s`; returns the body.
fn read_request(s: &mut std::net::TcpStream) -> Vec<u8> {
    use std::io::Read;
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&head).to_ascii_lowercase();
    let len: usize = text.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).unwrap();
    body
}

/// Ends `s` with a reset (SO_LINGER 0): what Windows does to the connections of a server process that was killed.
fn reset(s: TcpStream) {
    socket2::SockRef::from(&s).set_linger(Some(Duration::ZERO)).unwrap();
    drop(s);
}

/// An answer with `status` and a JSON `body` (the connection stays open).
fn respond(s: &mut TcpStream, status: u16, body: &str) {
    write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    s.flush().unwrap();
}

/// The old server: on a free port it answers the first request with 200 and `body` on a connection it keeps open, then
/// closes its listener and hands that connection over (to be reset). Returns the port.
fn old_server(body: &'static str) -> (u16, mpsc::Receiver<TcpStream>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (kept_tx, kept_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        drop(listener);
        read_request(&mut s);
        respond(&mut s, 200, body);
        kept_tx.send(s).unwrap();
    });
    (port, kept_rx)
}

/// A server that resets each of its first `resets` connections once the whole request has arrived (it went away during
/// the call), and answers the later ones with `status` and `body`. Returns its origin and every request body it read.
fn resetting_server(resets: usize, status: u16, body: String) -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let seen = bodies.clone();
    std::thread::spawn(move || {
        for (n, s) in listener.incoming().enumerate() {
            let mut s = s.unwrap();
            // a client that sends less than it announced fails this thread instead of hanging the test
            s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let read = read_request(&mut s);
            seen.lock().unwrap().push(read);
            if n < resets {
                reset(s);
            } else {
                respond(&mut s, status, &body);
            }
        }
    });
    (origin, bodies)
}

fn new_generation() -> NewGenerationBody {
    serde_json::from_value(serde_json::json!({
        "client_key": "k", "project_id": "P1", "created_at": 1, "model": "m", "mode": "text", "prompt": "", "params": {}, "refs": []
    }))
    .unwrap()
}

/// After the server restarted (phase 3b walk-through, step 8): the old server process was killed, which on Windows
/// resets the connection the app kept, and a new one listens on the same address. The next signed-in call (a pull, a
/// new request, a cancel) reaches the new server instead of saying "Could not reach the server", and is sent there once.
#[test]
fn signed_in_calls_after_the_server_restarted_reach_the_new_server() {
    let changes = r#"{"cursor":7,"more":false,"projects":[],"generations":[]}"#.to_string();
    let made = serde_json::to_string(&common::gen_view("G1", "P1", 1)).unwrap();
    for call in ["changes", "create_generation", "cancel"] {
        let token = common::random_hex(24);
        let (port, kept) = old_server("[]");
        let remote = HttpRemote::new(&format!("http://127.0.0.1:{port}"), &token);
        assert!(remote.models().unwrap().is_empty(), "the old server answered on a connection the app keeps");
        // the old server dies, and the reset reaches the app's end of the connection
        reset(kept.recv().unwrap());
        std::thread::sleep(Duration::from_millis(200));
        let seen = Arc::new(Mutex::new(Vec::new()));
        serve_at(
            &format!("127.0.0.1:{port}"),
            vec![
                ("GET /v1/changes?after=0&limit=500", 200, changes.clone()),
                ("POST /v1/generations", 201, made.clone()),
                ("POST /v1/generations/G1/cancel", 200, made.clone()),
            ],
            seen.clone(),
        );
        let got = match call {
            "changes" => remote.changes(0, 500).map(|c| c.cursor.to_string()),
            "create_generation" => remote.create_generation(&new_generation()).map(|v| v.id),
            _ => remote.cancel("G1").map(|v| v.id),
        };
        match got {
            Ok(v) => assert_eq!(v, if call == "changes" { "7" } else { "G1" }, "{call}"),
            Err(e) => panic!("{call}: the new server is up, but the call said \"{}\" ({e:?})", e.sentence()),
        }
        assert_eq!(*seen.lock().unwrap(), [format!("Bearer {token}")], "{call}: sent once to the new server, with the token");
    }
}

#[test]
fn a_call_cut_off_by_a_reset_is_sent_once_more_and_never_a_third_time() {
    let made = serde_json::to_string(&common::gen_view("G1", "P1", 1)).unwrap();
    // the server went away while the request was there: once more, on a new connection
    let (origin, bodies) = resetting_server(1, 201, made);
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    match remote.create_generation(&new_generation()) {
        Ok(v) => assert_eq!(v.id, "G1"),
        Err(e) => panic!("the server answered the second try, but the call said \"{}\" ({e:?})", e.sentence()),
    }
    assert_eq!(bodies.lock().unwrap().len(), 2);
    // a server that resets every connection: two tries, then Offline
    let (origin, bodies) = resetting_server(usize::MAX, 0, String::new());
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    let e = remote.create_generation(&new_generation()).unwrap_err();
    assert!(matches!(e, RemoteError::Offline(_)), "{e:?}");
    assert_eq!(bodies.lock().unwrap().len(), 2, "one try and one more, never a third");
}

#[test]
fn a_file_upload_cut_off_by_a_reset_sends_the_whole_file_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ref.png");
    let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(&file, &bytes).unwrap();
    let (origin, bodies) = resetting_server(1, 201, String::new());
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    remote.put_ref("00ff", "png", &file).expect("the second try was taken");
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert!(bodies.iter().all(|b| *b == bytes), "each try sent the whole file");
}

#[test]
fn a_sign_out_whose_answer_was_lost_finds_the_session_ended_and_is_signed_out() {
    let unauthorized = r#"{"error":{"code":"unauthorized","message":"Sign in again."}}"#;
    // the first try ended the session, its answer was lost: the second try is told the session is over
    let (origin, bodies) = resetting_server(1, 401, unauthorized.into());
    let remote = HttpRemote::new(&origin, &common::random_hex(24));
    remote.sign_out().expect("signed out");
    assert_eq!(bodies.lock().unwrap().len(), 2);
}

#[test]
fn a_refused_connection_is_offline_at_once_and_not_tried_again() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let addr = format!("127.0.0.1:{port}");
    // one refused connection on this computer (on Windows about 2 s: the connection is tried again before it is given up)
    let started = Instant::now();
    assert!(TcpStream::connect(&addr).is_err(), "nobody listens there");
    let one = started.elapsed();
    let remote = HttpRemote::new(&format!("http://{addr}"), &common::random_hex(24));
    let started = Instant::now();
    let e = remote.models().unwrap_err();
    let took = started.elapsed();
    assert!(matches!(e, RemoteError::Offline(_)), "{e:?}");
    assert_eq!(e.sentence(), "Could not reach the server. Try again.");
    assert!(took < one + one / 2 + Duration::from_millis(500), "one refused connection takes {one:?}; the call took {took:?}: it was tried again");
}

/// After the server restarted (phase 3b walk-through, step 9): the old server process was killed, which on Windows
/// resets every connection it kept open, and a new one listens on the same address. A sign-in from the same app must
/// reach the new server, not say "Could not reach the server".
#[test]
fn a_sign_in_after_the_server_restarted_reaches_the_new_server() {
    use std::io::Write;
    use std::time::Duration;
    let session = r#"{"token":"tok","user":{"id":"u1","email":"a@x.co","name":"A","role":"editor"}}"#;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let origin = format!("http://127.0.0.1:{port}");
    // the old server answers one sign-in on a connection it keeps open, then hands that connection over
    let (kept_tx, kept_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        read_request(&mut s);
        write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{session}", session.len()).unwrap();
        s.flush().unwrap();
        kept_tx.send(s).unwrap();
    });
    let gate = HttpGate::new();
    let body = SignInBody { email: "a@x.co".into(), password: "long enough pw".into(), device: "desk".into() };
    assert_eq!(gate.sign_in(&origin, &body).unwrap().token, "tok");
    // the old server dies: its connection ends with a reset (SO_LINGER 0), its address is free
    let kept = kept_rx.recv().unwrap();
    socket2::SockRef::from(&kept).set_linger(Some(Duration::ZERO)).unwrap();
    drop(kept);
    std::thread::sleep(Duration::from_millis(200));
    // the new server on the same address
    let server = tiny_http::Server::http(format!("127.0.0.1:{port}")).unwrap();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let json = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            let _ = req.respond(tiny_http::Response::from_string(session).with_header(json));
        }
    });
    match gate.sign_in(&origin, &body) {
        Ok(s) => assert_eq!(s.token, "tok"),
        Err(e) => panic!("the new server is up, but the sign-in said \"{}\" ({e:?})", e.sentence()),
    }
}

#[test]
fn server_addresses_and_invite_links() {
    assert_eq!(check_server_url(" https://takes.example.com/ ").unwrap(), "https://takes.example.com");
    assert_eq!(check_server_url("http://127.0.0.1:8787").unwrap(), "http://127.0.0.1:8787");
    assert_eq!(check_server_url("http://takes.example.com").unwrap_err(), "The server address must start with https://");
    assert_eq!(parse_invite_link("http://127.0.0.1:8787/invite/abc_-1").unwrap(), ("http://127.0.0.1:8787".into(), "abc_-1".into()));
    assert_eq!(parse_invite_link("https://x.co/abc").unwrap_err(), "That is not an invite link.");
    assert_eq!(account_dir(Path::new("C:/d"), "http://127.0.0.1:8787", "u1"), Path::new("C:/d/accounts/127_0_0_1_8787_u1"));
}

#[test]
fn only_https_or_this_computer_is_accepted() {
    let refuse = "The server address must start with https://";
    assert_eq!(check_server_url("http://localhost:8787/").unwrap(), "http://localhost:8787");
    assert_eq!(check_server_url("http://[::1]:8787").unwrap(), "http://[::1]:8787");
    assert_eq!(check_server_url("HTTPS://Takes.Example.com:8443/v1").unwrap(), "https://takes.example.com:8443");
    for bad in [
        "",
        "takes.example.com",
        "ftp://takes.example.com",
        "http://127.0.0.2:8787",
        "http://localhost.evil.com",
        "file:///C:/x",
        "http://localhost@evil.com",
        "http://127.0.0.1.evil.com",
        "http://127.0.0.1:99999",
        // a name and password in the address are refused outright, not stripped
        "http://user:pw@127.0.0.1:1",
        "https://user@takes.example.com",
        "https://:pw@takes.example.com",
    ] {
        assert_eq!(check_server_url(bad).unwrap_err(), refuse, "{bad}");
    }
}

#[test]
fn invite_links_need_the_invite_path_and_a_token() {
    let not = "That is not an invite link.";
    assert_eq!(
        parse_invite_link(" https://takes.example.com/invite/Zz09_- ").unwrap(),
        ("https://takes.example.com".into(), "Zz09_-".into())
    );
    for bad in ["", "invite/abc", "https://x.co/invite/", "https://x.co/invite/a/b", "https://x.co/invite/a%20b", "https://x.co/join/abc"] {
        assert_eq!(parse_invite_link(bad).unwrap_err(), not, "{bad}");
    }
}

#[test]
fn account_folders_name_the_server_and_the_user() {
    let d = Path::new("C:/d");
    assert_eq!(account_dir(d, "https://takes.example.com", "u-2"), d.join("accounts").join("takes_example_com_u-2"));
    assert_eq!(account_dir(d, "https://takes.example.com:8443", "u2"), d.join("accounts").join("takes_example_com_8443_u2"));
    // a user id from the server never leaves the accounts folder
    let odd = account_dir(d, "https://takes.example.com", "../../x");
    assert_eq!(odd.parent().unwrap(), d.join("accounts"));
}

#[test]
fn errors_say_one_plain_sentence() {
    assert_eq!(RemoteError::Offline("connection refused".into()).sentence(), "Could not reach the server. Try again.");
    assert_eq!(RemoteError::Unauthorized.sentence(), "Sign in again.");
    let api = RemoteError::Api {
        status: 409,
        code: "name_taken".into(),
        message: "You already have a project with that name.".into(),
        extra: Default::default(),
    };
    assert_eq!(api.sentence(), "You already have a project with that name.");
}
