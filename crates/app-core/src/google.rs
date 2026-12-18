//! Sign in with Google, the app's side. The standard way for a desktop app: the app listens on a loopback address
//! (`http://127.0.0.1:<a free port>/`) for one answer, opens the person's own browser at Google's sign-in page, and
//! Google sends the browser back to that address with a one-use code. The code is protected twice: by `state` (a
//! random value the app made and checks, so only the answer to its own question is taken) and by PKCE (the app keeps a
//! random verifier and showed Google only its SHA-256; the code is worth nothing without the verifier).
//!
//! The app never sees a Google password or a Google token, and it does not know the Google client: the server builds
//! the address the browser opens, and the server swaps the code for the person's identity and checks it. What the
//! server answers is a session, and from there on a Google sign-in is the password sign-in.
//!
//! The browser tab is kept waiting until the app knows how it ended, so the tab says the truth: "You are signed in" or
//! the one sentence why not.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::host::{device_name, AuthState, Host};
use crate::remote::{check_server_url, parse_invite_link, Gate};

/// How long the app waits for the person to finish in the browser.
const WAIT: Duration = Duration::from_secs(10 * 60);
/// How long one browser connection may take to send its request.
const REQUEST_WAIT: Duration = Duration::from_secs(5);
/// A request head larger than this is not read.
const REQUEST_MAX: usize = 16 * 1024;

pub const CANCELLED: &str = "Google sign-in was cancelled.";
const TOOK_TOO_LONG: &str = "Google sign-in took too long and was stopped. Try again.";
const NO_LISTEN: &str = "Google sign-in could not start on this computer. Try again.";
const NO_BROWSER: &str = "Your browser could not be opened for the Google sign-in.";
const BAD_ADDRESS: &str = "The server sent a sign-in address this app will not open.";
const GOOGLE_SAID_NO: &str = "Google could not sign you in. Try again.";

/// The ways a server lets a person in (`GET /v1/sign-in-ways`). The sign-in screen shows its Google buttons only when
/// `google` is true.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInWays {
    #[serde(default)]
    pub google: bool,
}

/// `POST /v1/sessions/google/start`.
#[derive(Clone, Debug, Serialize)]
pub struct GoogleStart {
    pub redirect_uri: String,
    pub state: String,
    pub code_challenge: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_hint: Option<String>,
}

/// `POST /v1/sessions/google`. The code and the verifier are for the server only: never logged.
#[derive(Clone, Serialize)]
pub struct GoogleSignIn {
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub device: String,
}

/// `POST /v1/invites/accept/google`: the invite's token with what `GoogleSignIn` carries, and the name the person typed
/// when the invite has none.
#[derive(Clone, Serialize)]
pub struct GoogleJoin {
    pub token: String,
    pub name: String,
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub device: String,
}

/// The stop flag of the sign-in that is waiting for the browser, if one is. A new sign-in stops the one before it.
static WAITING: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn new_wait() -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let before = WAITING.lock().unwrap_or_else(|e| e.into_inner()).replace(stop.clone());
    if let Some(before) = before {
        before.store(true, Ordering::SeqCst);
    }
    stop
}

/// Stops the sign-in that is waiting for the browser (the Cancel button); nothing when none is.
pub fn cancel() {
    if let Some(stop) = WAITING.lock().unwrap_or_else(|e| e.into_inner()).take() {
        stop.store(true, Ordering::SeqCst);
    }
}

/// 32 random bytes as 43 letters, digits, `-` and `_`.
pub(crate) fn random_text() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| NO_LISTEN.to_string())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// The address the browser may be sent to: `https`, or `http` on this computer only (a stand-in for Google in a
/// check). Anything else a server sends is refused: the address is handed to Windows to open.
pub(crate) fn checked_address(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| BAD_ADDRESS.to_string())?;
    let local = matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip == Ipv4Addr::LOCALHOST) || url.host_str() == Some("localhost");
    match url.scheme() {
        "https" => Ok(url),
        "http" if local => Ok(url),
        _ => Err(BAD_ADDRESS.to_string()),
    }
}

/// Opens `url` in the person's own browser. A check never opens anyone's real browser: it names a program to run in
/// the browser's place in `TAKES_BROWSER` (the program and, after a `|` each, its own arguments, for example
/// `C:\Program Files\nodejs\node.exe|C:\check\browser.mjs`); the address is added as the last argument.
pub(crate) fn open_browser(url: &Url) -> Result<(), String> {
    let mut command = match std::env::var("TAKES_BROWSER").ok().filter(|v| !v.trim().is_empty()) {
        Some(instead) => {
            let mut parts = instead.split('|');
            let mut command = std::process::Command::new(parts.next().unwrap_or_default().trim());
            command.args(parts.map(str::trim));
            command
        }
        None => default_browser(),
    };
    command.arg(url.as_str()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashes up
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| NO_BROWSER.to_string())?;
    // the opener ends at once (the browser is another program); waiting for it leaves nothing behind
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The program that hands an address to the person's default browser.
fn default_browser() -> std::process::Command {
    if cfg!(windows) {
        // what Windows itself does with a clicked link; the address is one argument and never passes through a shell
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Answers one browser connection with a small page in the app's dark look and closes it.
pub(crate) fn page(stream: &mut TcpStream, status: &str, heading: &str, words: &str) {
    let body = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>Tavio Generator</title>\n<style>:root{{color-scheme:dark}}body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;\
         padding:24px;background:#0a0a0a;color:#eeeeee;font:400 14px/1.5 Inter,system-ui,-apple-system,'Segoe UI',Roboto,sans-serif}}\
         main{{width:100%;max-width:440px;background:#131313;border:1px solid #2a2a2a;border-radius:20px;padding:32px}}\
         h1{{margin:0 0 12px;font-size:20px;line-height:1.35;font-weight:600}}p{{margin:12px 0 0;color:#aeaeae}}</style>\n</head>\n<body>\n<main>\n\
         <h1>{}</h1>\n<p>{}</p>\n</main>\n</body>\n</html>\n",
        escape(heading),
        escape(words)
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes())).and_then(|()| stream.flush());
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

/// The target of a request (`/?code=...&state=...`), read from its first line; `None` for anything that is no `GET`.
pub(crate) fn request_target(stream: &mut TcpStream) -> Option<String> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(REQUEST_WAIT));
    let _ = stream.set_write_timeout(Some(REQUEST_WAIT));
    let mut head = Vec::new();
    let mut buffer = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < REQUEST_MAX {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buffer[..n]),
        }
    }
    let line = String::from_utf8_lossy(&head);
    let mut words = line.lines().next()?.split(' ');
    match (words.next(), words.next()) {
        (Some("GET"), Some(target)) => Some(target.to_string()),
        _ => None,
    }
}

/// A sign-in that Google has answered: the code, with the browser tab still waiting to hear how it ended.
struct Answered {
    tab: TcpStream,
    code: String,
    code_verifier: String,
    redirect_uri: String,
}

impl Answered {
    /// Tells the browser tab how the sign-in ended, in plain words, and lets it go.
    fn tell<T>(mut self, ended: &Result<T, String>) {
        match ended {
            Ok(_) => page(&mut self.tab, "200 OK", "You are signed in", "You can close this tab and go back to Tavio Generator."),
            Err(why) => page(
                &mut self.tab,
                "200 OK",
                "Tavio Generator could not sign you in",
                &format!("{why} You can close this tab and go back to Tavio Generator."),
            ),
        }
    }
}

/// Listens, asks the server for the address, opens the browser there and waits for Google's one answer.
fn ask_google(gate: &dyn Gate, origin: &str, login_hint: Option<String>) -> Result<Answered, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| NO_LISTEN.to_string())?;
    let port = listener.local_addr().map_err(|_| NO_LISTEN.to_string())?.port();
    listener.set_nonblocking(true).map_err(|_| NO_LISTEN.to_string())?;
    let redirect_uri = format!("http://127.0.0.1:{port}/");
    let (state, code_verifier) = (random_text()?, random_text()?);
    let code_challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));
    let start = GoogleStart { redirect_uri: redirect_uri.clone(), state: state.clone(), code_challenge, login_hint };
    let address = checked_address(&gate.google_start(origin, &start).map_err(|e| e.sentence())?)?;
    let stop = new_wait();
    open_browser(&address)?;
    let deadline = Instant::now() + WAIT;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err(CANCELLED.to_string());
        }
        if Instant::now() >= deadline {
            return Err(TOOK_TOO_LONG.to_string());
        }
        let Ok((mut tab, _)) = listener.accept() else {
            // nobody yet (or a connection that failed before it was taken)
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let asked = request_target(&mut tab).and_then(|target| Url::parse(&format!("http://127.0.0.1{target}")).ok());
        let Some(asked) = asked.filter(|u| u.path() == "/") else {
            // the browser's own extra requests (its icon): not the answer
            page(&mut tab, "404 Not Found", "Tavio Generator", "There is nothing here.");
            continue;
        };
        let value = |name: &str| asked.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).filter(|v| !v.is_empty());
        if value("state").as_deref() != Some(state.as_str()) {
            // not the answer to this app's own question: it is not taken, and the wait goes on
            page(&mut tab, "400 Bad Request", "This page is not part of a sign-in", "Go back to Tavio Generator and press the Google button again.");
            continue;
        }
        if let Some(code) = value("code") {
            return Ok(Answered { tab, code, code_verifier, redirect_uri });
        }
        // Google answers `error=access_denied` when the person pressed Cancel on its page
        let why = if value("error").as_deref() == Some("access_denied") { CANCELLED } else { GOOGLE_SAID_NO };
        page(&mut tab, "200 OK", "You are not signed in", &format!("{why} You can close this tab and go back to Tavio Generator."));
        return Err(why.to_string());
    }
}

impl Host {
    /// The ways the server at `place` lets a person in; `place` is a server address or an invite link. No answer (no
    /// connection, an older server, an address that is not one) means no Google button, and everything works as before.
    pub fn sign_in_ways(&self, place: &str) -> SignInWays {
        let Ok(gate) = self.sign_in_gate() else { return SignInWays::default() };
        let origin = match parse_invite_link(place) {
            Ok((origin, _)) => origin,
            Err(_) => place.to_string(),
        };
        match check_server_url(&origin) {
            Ok(origin) => gate.sign_in_ways(&origin).unwrap_or_default(),
            Err(_) => SignInWays::default(),
        }
    }

    /// Signs in with Google on `server`: opens the browser, waits for the person, lets the server check who they are and
    /// then opens their account as a password sign-in does. The error is the one sentence to show.
    pub fn google_sign_in(&self, server: &str) -> Result<AuthState, String> {
        let gate = self.sign_in_gate()?;
        let origin = check_server_url(server)?;
        let answered = ask_google(gate.as_ref(), &origin, None)?;
        let body = GoogleSignIn {
            code: answered.code.clone(),
            code_verifier: answered.code_verifier.clone(),
            redirect_uri: answered.redirect_uri.clone(),
            device: device_name(),
        };
        let ended = gate.google_sign_in(&origin, &body).map_err(|e| e.sentence()).and_then(|session| self.start_session(&origin, session));
        answered.tell(&ended);
        ended
    }

    /// Joins with the invite `link` and a Google account: the Google address must be the invite's own (the server
    /// refuses any other with a sentence that names both). `name` is what the person typed for an invite without a name.
    /// Google's page starts with the invite's address when the server tells it.
    pub fn google_join(&self, link: &str, name: &str) -> Result<AuthState, String> {
        let gate = self.sign_in_gate()?;
        let (origin, token) = parse_invite_link(link)?;
        let origin = check_server_url(&origin)?;
        let hint = gate.invite_info(&origin, &token).ok().map(|invite| invite.email);
        let answered = ask_google(gate.as_ref(), &origin, hint)?;
        let body = GoogleJoin {
            token,
            name: name.trim().to_string(),
            code: answered.code.clone(),
            code_verifier: answered.code_verifier.clone(),
            redirect_uri: answered.redirect_uri.clone(),
            device: device_name(),
        };
        let ended = gate.google_join(&origin, &body).map_err(|e| e.sentence()).and_then(|session| self.start_session(&origin, session));
        answered.tell(&ended);
        ended
    }
}
