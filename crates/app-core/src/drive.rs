//! The team's Google Drive, and "Send to Drive" (`docs/v2/LAPTOP.md`, "As built: one company Google Drive").
//!
//! There is one Google account for the whole team: the company's. **Only the owner ever signs in to it**, once, in
//! Settings. Nobody else sees a Google sign-in for Drive, and nobody's app is told whose account it is.
//!
//! **Connect (the owner).** The standard way for a desktop app, as the Google sign-in does it (`google.rs`): the app
//! listens on a loopback address for one answer, opens the owner's own browser at Google, and Google sends the browser
//! back with a one-use code, protected by `state` and by PKCE. The laptop swaps the code for Google's refresh token,
//! hands that token to the team server (`PUT /v1/manage/drive`), which keeps it sealed next to the API keys, and
//! forgets it. On the laptop the token is in this file's memory for those few seconds only: never in the Windows
//! keychain, a file, the local database, a log, an error sentence, a `Debug` output or anything the web view gets.
//!
//! **Send to Drive.** A press on a project writes a send into the local database (`client-db/src/own_drive.rs`) and
//! one thread works it. For each full file this laptop has and Drive does not, it asks the team server for an upload
//! (`POST /v1/drive/uploads`); the server opens it at Google with the company's sign-in and answers a one-time upload
//! link. The laptop sends the file's bytes to that link in pieces, straight to Google, **with no sign-in of any
//! kind**: the link is the permission to send that one file and nothing else. The link is kept per file in the local
//! database, so the pieces go on after a break in the connection and after the app was closed and opened; a link
//! Google no longer knows is asked for again. When Google has the whole file it answers the file's id, and the laptop
//! tells the team server (`PUT /v1/generations/{id}/drive`), which checks the file at Google itself before every app
//! says "In Drive". A file that was moved or deleted is skipped and named at the end. Nothing is ever deleted from
//! the Drive.
//!
//! **When the team's Drive is not connected** (never yet, or Google ended the sign-in), the send says so and waits; it
//! goes on by itself once the owner has connected again.
//!
//! One case is not proven with the real Google yet: that it takes a file on the upload link alone. For the other
//! case the server has a switch (`TAKES_DRIVE_UPLOAD_BEARER=1`): its answer then also carries a short-lived access
//! token (`bearer`), which this file sends as `Authorization: Bearer` on the upload requests and keeps in memory only.

use std::io::{Read, Seek, SeekFrom};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use takes_client_db::{DriveFile, DriveSend, NewDriveFile, FILE_DONE, FILE_SKIPPED, FILE_WAITING, SEND_FAILED, SEND_FINISHED, SEND_RUNNING, SEND_STOPPED};
/// `{set_up, connected, needs_connect}` and, for the owner only, `email`, `since` and `by`: as the team server says it.
pub use takes_core::wire::DriveStatusView;
use url::Url;

use crate::core::Core;
use crate::google::{checked_address, open_browser, page, random_text, request_target};
use crate::host::{Event, Host};
use crate::remote::{Remote, RemoteError};
use crate::sync::rows_events;

/// What the owner's sign-in asks of Google: the files and folders this app itself puts in the Drive (nothing else of
/// it), and the account's address, so the owner is shown which account is connected.
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const SCOPES: &str = "https://www.googleapis.com/auth/drive.file email";
/// One piece of an upload. Drive wants pieces in multiples of 256 KiB.
const PIECE: u64 = 4 * 1024 * 1024;
/// How long the app waits for the owner to finish in the browser.
const WAIT: Duration = Duration::from_secs(10 * 60);
/// The longest wait between two tries while there is no connection.
const RETRY_MAX: Duration = Duration::from_secs(30);
/// How often a send that waits for the team's Drive to be connected asks again.
const ASK_AGAIN: Duration = Duration::from_secs(10);
/// An upload link that Google keeps for less than this much longer is not used any more: a new one is asked for.
const LINK_MARGIN_S: i64 = 10 * 60;

pub const NOT_SET_UP: &str = "Google Drive is not set up for this team yet.";
pub const NOT_CONNECTED: &str = "Your team's Google Drive is not connected yet. Ask the owner.";
pub const CANCELLED: &str = "Connecting Google Drive was cancelled.";
const WAITING_FOR_OWNER: &str = "Your team's Google Drive is not connected. Ask the owner. This send goes on by itself when it is connected.";
const TOOK_TOO_LONG: &str = "Connecting Google Drive took too long and was stopped. Try again.";
const NO_LISTEN: &str = "Connecting Google Drive could not start on this computer. Try again.";
const GOOGLE_SAID_NO: &str = "Google did not connect the Drive. Try again.";
const NO_PERMISSION: &str = "Google did not give Tavio Generator the permission for Drive. Connect again and leave its box ticked.";
const DRIVE_FULL: &str = "Your team's Google Drive is full. Tell the owner.";
const GOOGLE_REFUSED: &str = "Google Drive refused this. Try again in a moment.";
const NO_GOOGLE: &str = "Google Drive could not be reached. Try again.";
const NOT_ON_SERVER: &str = "This project has not reached the server yet. Try again in a moment.";
const NO_PROJECT: &str = "That project does not exist.";
const NOTHING_TO_SEND: &str = "Every file of this project that is on this laptop is already in your team's Google Drive.";
const WAITING_FOR_CONNECTION: &str = "Waiting for the connection. It goes on by itself.";
const BAD_LINK: &str = "This app only opens links to Google Drive.";
const BAD_UPLOAD_LINK: &str = "The team server named an upload address this app will not use.";

/// A secret text (Google's refresh token, the client's secret, an upload link's token). It is never printed, and its
/// bytes are wiped when it is dropped.
pub struct Hidden(Vec<u8>);

impl Hidden {
    fn of(text: &str) -> Hidden {
        Hidden(text.as_bytes().to_vec())
    }

    pub(crate) fn text(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("")
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            *b = 0;
        }
        std::hint::black_box(&self.0);
    }
}

impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hidden")
    }
}

impl<'de> Deserialize<'de> for Hidden {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Hidden, D::Error> {
        Ok(Hidden(String::deserialize(d)?.into_bytes()))
    }
}

/// The Google client the team server hands the OWNER's app (`GET /v1/drive/client`), and where Google is. `Debug`
/// shows none of it.
#[derive(Deserialize)]
pub struct Client {
    client_id: String,
    client_secret: Hidden,
    auth_url: String,
    token_url: String,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Client")
    }
}

/// The team server's answer to `POST /v1/drive/uploads`: the one-time address a file's bytes go to and until when
/// Google keeps it (Unix seconds), and, only from a server with `TAKES_DRIVE_UPLOAD_BEARER=1`, a short-lived access
/// token for those requests. `Debug` shows none of it.
#[derive(Deserialize, Default)]
pub struct UploadLink {
    #[serde(default)]
    upload_url: Option<String>,
    #[serde(default)]
    expires_at: Option<i64>,
    #[serde(default)]
    bearer: Option<Hidden>,
}

impl std::fmt::Debug for UploadLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UploadLink")
    }
}

/// What `drive.rs` needs of the open account (`Host::drive_parts`).
#[derive(Clone)]
pub struct DriveParts {
    pub core: Arc<Core>,
    pub emit: Arc<dyn Fn(Event) + Send + Sync>,
    /// True while this account is still the open one (false after sign-out: the work stops).
    pub alive: Arc<dyn Fn() -> bool + Send + Sync>,
}

/// What a press on "Send to Drive" would send now.
#[derive(Clone, Debug, Default, Serialize)]
pub struct DrivePlan {
    /// The full files of this person in the project that this laptop has and Drive does not: what still has to be
    /// sent, and how big it is.
    pub files: u32,
    pub bytes: u64,
    /// The ones Drive already has.
    pub in_drive: u32,
    /// How many of those the team server has not been told about yet (a send ended between Drive's answer and the
    /// note to the server). The next send only tells them: nothing of them is sent again.
    pub to_tell: u32,
    /// The names of files that were moved or deleted.
    pub gone: Vec<String>,
}

/// Where the send of a project is. Never a path, a token or an upload's address.
#[derive(Clone, Debug, Default, Serialize)]
pub struct DriveProgress {
    pub project_id: i64,
    /// `none` (never sent), `sending`, `stopped`, `done` or `failed`.
    pub state: String,
    /// The files of this send (without the skipped ones), and how many are in Drive.
    pub total: u32,
    pub done: u32,
    pub bytes_total: u64,
    pub bytes_sent: u64,
    /// The name of the file that is being sent.
    pub current: Option<String>,
    /// The names of the files that were moved or deleted, and so skipped.
    pub skipped: Vec<String>,
    /// Why the send could not go on, in a sentence.
    pub error: Option<String>,
    /// While it waits: for the connection, or for the team's Drive to be connected.
    pub note: Option<String>,
    /// The send waits for the team's Google Drive to be connected, which only the owner can do. It goes on by itself.
    pub blocked: bool,
}

/// What went wrong with a call to Google or to the team server.
enum Fault {
    /// No answer, or the other side is busy: wait and try again.
    Net,
    /// Google wants a sign-in for this request (401): the case the server's bearer switch is for.
    SignIn,
    /// The thing asked for is not there (an upload Google no longer knows).
    Gone,
    Full,
    Refused,
    /// The team's Google Drive is not connected: only the owner can change that. The send waits.
    NotConnected,
    /// The team server has the file as "in Drive" already: its link, and whether anyone with the link can open it.
    Already(String, bool),
    /// The team server refused the file this laptop named: it is forgotten here and sent again by the next send.
    WrongFile(String),
    /// A sentence of the team server, or a local one.
    Other(String),
}

impl Fault {
    fn sentence(&self) -> String {
        match self {
            Fault::Net => NO_GOOGLE.to_string(),
            Fault::NotConnected => NOT_CONNECTED.to_string(),
            Fault::SignIn | Fault::Gone | Fault::Refused | Fault::Already(..) => GOOGLE_REFUSED.to_string(),
            Fault::Full => DRIVE_FULL.to_string(),
            Fault::WrongFile(words) | Fault::Other(words) => words.clone(),
        }
    }
}

/// A fault of a call to the team server: no connection is waited for, "not connected" too; anything else is its
/// sentence.
fn server_fault(e: RemoteError) -> Fault {
    match e {
        RemoteError::Offline(_) | RemoteError::Server(_) => Fault::Net,
        RemoteError::Api { code, .. } if code == "drive_off" => Fault::Other(NOT_SET_UP.to_string()),
        RemoteError::Api { code, .. } if code == "drive_not_connected" => Fault::NotConnected,
        RemoteError::Api { code, extra, .. } if code == "in_drive" => Fault::Already(extra.get("link").and_then(Value::as_str).unwrap_or("").to_string(), extra.get("open").and_then(Value::as_bool).unwrap_or(false)),
        RemoteError::Api { code, message, .. } if code == "drive_wrong_file" => Fault::WrongFile(message),
        other => Fault::Other(other.sentence()),
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .timeout_write(Duration::from_secs(60))
        // nothing is followed anywhere else; Drive's "308 Resume Incomplete" is an answer, not a redirect
        .redirects(0)
        .user_agent(concat!("takes-app/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// The answer's body as JSON (at most 1 MiB of it); `Null` when it is none.
fn body_json(resp: ureq::Response) -> Value {
    serde_json::from_reader(resp.into_reader().take(1024 * 1024)).unwrap_or(Value::Null)
}

/// What a failed request to an upload address means. Never keeps the error's own text: it names the address.
fn fault_of(e: ureq::Error) -> Fault {
    match e {
        ureq::Error::Transport(_) => Fault::Net,
        ureq::Error::Status(status, resp) => {
            let body = body_json(resp);
            let reason = body["error"]["errors"][0]["reason"].as_str().unwrap_or("");
            match status {
                401 => Fault::SignIn,
                404 | 410 => Fault::Gone,
                403 if reason == "storageQuotaExceeded" => Fault::Full,
                403 if reason.contains("ateLimit") => Fault::Net,
                429 => Fault::Net,
                s if s >= 500 => Fault::Net,
                _ => Fault::Refused,
            }
        }
    }
}

fn mime_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("mp4") => "video/mp4",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".to_string())
}

/// A link to something in Google Drive that the app may hand to the browser: Google's own pages, or `http` on this
/// computer (a stand-in in a check).
fn drive_address(raw: &str) -> Result<Url, String> {
    let url = checked_address(raw.trim()).map_err(|_| BAD_LINK.to_string())?;
    let google = matches!(url.host_str(), Some("drive.google.com" | "docs.google.com"));
    if url.scheme() == "https" && !google {
        return Err(BAD_LINK.to_string());
    }
    Ok(url)
}

/// An upload address the team server named: `https` (or `http` on this computer: a stand-in for Google in a check),
/// with no name or password in it. A file's bytes go there, and nothing else.
fn upload_address(raw: &str) -> Result<String, Fault> {
    match checked_address(raw) {
        Ok(url) if url.username().is_empty() && url.password().is_none() => Ok(url.into()),
        _ => Err(Fault::Other(BAD_UPLOAD_LINK.to_string())),
    }
}

/// An upload as Google answers a piece or a question about it.
enum Upload {
    /// Google has this many bytes.
    At(u64),
    /// Google has the whole file: its id.
    Done(String),
}

/// Sends bytes `offset..offset + piece.len()` of `total` to an upload address (an empty piece only asks how far the
/// upload is). No sign-in goes with it, unless the team server handed one out for this upload (`bearer`).
fn put_piece(http: &ureq::Agent, address: &str, bearer: Option<&Hidden>, offset: u64, piece: &[u8], total: u64) -> Result<Upload, Fault> {
    let range = if piece.is_empty() { format!("bytes */{total}") } else { format!("bytes {}-{}/{total}", offset, offset + piece.len() as u64 - 1) };
    let mut request = http.put(address).set("Content-Range", &range);
    if let Some(token) = bearer {
        request = request.set("Authorization", &format!("Bearer {}", token.text()));
    }
    let resp = request.send_bytes(piece).map_err(fault_of)?;
    match resp.status() {
        200 | 201 => body_json(resp)["id"].as_str().filter(|id| !id.is_empty()).map(|id| Upload::Done(id.to_string())).ok_or(Fault::Refused),
        // "Resume Incomplete": `Range: bytes=0-<last byte Google has>`; no `Range` means it has none yet
        308 => Ok(Upload::At(resp.header("Range").and_then(|r| r.rsplit_once('-')).and_then(|(_, last)| last.trim().parse::<u64>().ok()).map_or(0, |last| last + 1))),
        _ => Err(Fault::Refused),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Connect (the owner)
// ---------------------------------------------------------------------------------------------------------------

/// The stop flag of the connect that is waiting for the browser, if one is. A new connect stops the one before it.
static WAITING: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Stops the connect that is waiting for the browser (the Cancel button); nothing when none is.
pub fn cancel() {
    if let Some(stop) = WAITING.lock().unwrap_or_else(|e| e.into_inner()).take() {
        stop.store(true, Ordering::SeqCst);
    }
}

fn remote_of(core: &Core) -> Result<Arc<dyn Remote>, String> {
    core.remote.clone().ok_or_else(|| crate::host::SIGN_IN_FIRST.to_string())
}

/// The Google client, asked of the team server. Only the owner gets it.
fn client_of(core: &Core) -> Result<Client, String> {
    let client = remote_of(core)?.drive_client().map_err(|e| server_fault(e).sentence())?;
    for address in [&client.auth_url, &client.token_url] {
        checked_address(address).map_err(|_| "The team server named a Google address this app will not use.".to_string())?;
    }
    Ok(client)
}

/// Waits for Google's one answer on the loopback address: the browser tab (still waiting to hear how it ended) and
/// the code. Only the answer to this app's own question (`state`) is taken.
fn wait_for_code(listener: &TcpListener, state: &str, stop: &AtomicBool) -> Result<(TcpStream, String), String> {
    let deadline = Instant::now() + WAIT;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err(CANCELLED.to_string());
        }
        if Instant::now() >= deadline {
            return Err(TOOK_TOO_LONG.to_string());
        }
        let Ok((mut tab, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let asked = request_target(&mut tab).and_then(|target| Url::parse(&format!("http://127.0.0.1{target}")).ok());
        let Some(asked) = asked.filter(|u| u.path() == "/") else {
            page(&mut tab, "404 Not Found", "Tavio Generator", "There is nothing here.");
            continue;
        };
        let value = |name: &str| asked.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).filter(|v| !v.is_empty());
        if value("state").as_deref() != Some(state) {
            page(&mut tab, "400 Bad Request", "This page is not part of connecting Google Drive", "Go back to Tavio Generator and press Connect again.");
            continue;
        }
        if let Some(code) = value("code") {
            return Ok((tab, code));
        }
        let why = if value("error").as_deref() == Some("access_denied") { CANCELLED } else { GOOGLE_SAID_NO };
        page(&mut tab, "200 OK", "Google Drive is not connected", &format!("{why} You can close this tab and go back to Tavio Generator."));
        return Err(why.to_string());
    }
}

/// The whole connect: the browser, Google's code, the swap for the sign-in (on this laptop), and the hand-over of
/// that sign-in to the team server.
fn connect(parts: &DriveParts) -> Result<DriveStatusView, String> {
    let client = client_of(&parts.core)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| NO_LISTEN.to_string())?;
    let port = listener.local_addr().map_err(|_| NO_LISTEN.to_string())?.port();
    listener.set_nonblocking(true).map_err(|_| NO_LISTEN.to_string())?;
    let redirect_uri = format!("http://127.0.0.1:{port}/");
    let (state, verifier) = (random_text()?, random_text()?);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut address = checked_address(&client.auth_url)?;
    address
        .query_pairs_mut()
        .append_pair("client_id", &client.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPES)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        // a refresh token, so the team stays connected; the account chooser, so the owner picks the company's account
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent select_account");
    let stop = Arc::new(AtomicBool::new(false));
    if let Some(before) = WAITING.lock().unwrap_or_else(|e| e.into_inner()).replace(stop.clone()) {
        before.store(true, Ordering::SeqCst);
    }
    open_browser(&address)?;
    let (mut tab, code) = wait_for_code(&listener, &state, &stop)?;
    let ended = hand_over(parts, client, &code, &verifier, &redirect_uri);
    match &ended {
        Ok(status) => page(
            &mut tab,
            "200 OK",
            "Google Drive is connected",
            &format!(
                "{}You can close this tab and go back to Tavio Generator.",
                match &status.email {
                    Some(email) => format!("Your team's files now go to the Drive of {email}. "),
                    None => String::new(),
                }
            ),
        ),
        Err(why) => page(&mut tab, "200 OK", "Tavio Generator could not connect Google Drive", &format!("{why} You can close this tab and go back to Tavio Generator.")),
    }
    ended
}

/// Swaps Google's code for the sign-in, checks that the Drive permission was given, and hands the refresh token to
/// the team server, which proves it and keeps it sealed. Nothing of it stays on this laptop.
fn hand_over(parts: &DriveParts, client: Client, code: &str, verifier: &str, redirect_uri: &str) -> Result<DriveStatusView, String> {
    let answer = agent().post(&client.token_url).send_form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", &client.client_id),
        ("client_secret", client.client_secret.text()),
        ("redirect_uri", redirect_uri),
        ("code_verifier", verifier),
    ]);
    let body = match answer {
        Ok(resp) => body_json(resp),
        Err(ureq::Error::Transport(_)) => return Err(NO_GOOGLE.to_string()),
        Err(ureq::Error::Status(..)) => return Err(GOOGLE_SAID_NO.to_string()),
    };
    // a person can untick the Drive box on Google's page: the sign-in is then of no use
    if body["scope"].as_str().is_some_and(|granted| !granted.split(' ').any(|s| s == SCOPE)) {
        return Err(NO_PERMISSION.to_string());
    }
    let refresh = Hidden::of(body["refresh_token"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| GOOGLE_SAID_NO.to_string())?);
    // Google's answer goes too (it holds the tokens as text); `refresh` wipes itself when this function ends
    drop(body);
    remote_of(&parts.core)?.drive_connect(&refresh).map_err(|e| e.sentence())
}

// ---------------------------------------------------------------------------------------------------------------
// Send to Drive
// ---------------------------------------------------------------------------------------------------------------

/// The thread that works the sends of the open account.
struct Sender {
    core: Weak<Core>,
    wake: mpsc::Sender<()>,
}

static SENDER: Mutex<Option<Sender>> = Mutex::new(None);

/// What the running send is waiting for, if it waits: the project, the send's number, the words, and whether it is
/// the team's Drive that is not connected.
static WAITS: Mutex<Option<(i64, i64, &'static str, bool)>> = Mutex::new(None);

/// Wakes the account's sender; starts it when it is not running.
fn ensure_sender(parts: &DriveParts) {
    let mut held = SENDER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sender) = &*held {
        if sender.core.upgrade().is_some_and(|c| Arc::ptr_eq(&c, &parts.core)) && sender.wake.send(()).is_ok() {
            return;
        }
    }
    let (wake, woken) = mpsc::channel();
    *held = Some(Sender { core: Arc::downgrade(&parts.core), wake });
    let parts = parts.clone();
    let _ = std::thread::Builder::new().name("takes-drive".into()).spawn(move || run(parts, woken));
}

/// At the start of the app and at sign-in: a send that was running when the app was closed goes on by itself.
pub fn carry_on(parts: DriveParts) {
    if parts.core.db.read(|db| db.drive_running()).ok().flatten().is_some() {
        ensure_sender(&parts);
    }
}

/// How a send ended.
enum End {
    Finished,
    /// The person pressed Stop, or started another send of the project.
    Stopped,
    Failed(String),
    /// The account was closed (sign-out): the send stays as it is and goes on at the next sign-in.
    Away,
}

fn run(parts: DriveParts, woken: mpsc::Receiver<()>) {
    while (parts.alive)() {
        let Some(send) = parts.core.db.read(|db| db.drive_running()).ok().flatten() else {
            // nothing to do: wait for a press (or look again in a moment, and see whether the account is still open)
            if let Err(mpsc::RecvTimeoutError::Disconnected) = woken.recv_timeout(Duration::from_secs(2)) {
                return;
            }
            continue;
        };
        let ended = match try_send(&parts, &send) {
            Ok(()) => End::Finished,
            Err(end) => end,
        };
        waits(&send, None);
        let (state, error) = match &ended {
            End::Finished => (SEND_FINISHED, None),
            End::Failed(why) => (SEND_FAILED, Some(why.as_str())),
            // Stop wrote its own state; a closed account leaves the send running for the next start
            End::Stopped | End::Away => {
                tell(&parts, send.project_id);
                if matches!(ended, End::Away) {
                    return;
                }
                continue;
            }
        };
        let _ = parts.core.db.write(|db| db.drive_set_state(send.project_id, send.batch, state, error));
        tell(&parts, send.project_id);
    }
}

/// Notes what the send waits for (`None`: it waits for nothing).
fn waits(send: &DriveSend, what: Option<(&'static str, bool)>) {
    *WAITS.lock().unwrap_or_else(|e| e.into_inner()) = what.map(|(words, blocked)| (send.project_id, send.batch, words, blocked));
}

/// Tells the web view where the send of a project is.
fn tell(parts: &DriveParts, project_id: i64) {
    (parts.emit)(Event::Drive(progress_of(&parts.core, project_id)));
}

/// `None` while the send `send` is still the one to work on.
fn halted(parts: &DriveParts, send: &DriveSend) -> Option<End> {
    if !(parts.alive)() {
        return Some(End::Away);
    }
    match parts.core.db.read(|db| db.drive_send(send.project_id)) {
        Ok(Some(now)) if now.batch == send.batch && now.state == SEND_RUNNING => None,
        _ => Some(End::Stopped),
    }
}

/// Does `what` until it works. With no connection it waits (1, 2, 4 ... 30 seconds) and tries again, and while the
/// team's Google Drive is not connected it asks again every 10 seconds: both for as long as the send runs, and the
/// web view is told what the send waits for. Any other fault is handed back for the caller to decide.
fn patiently<T>(parts: &DriveParts, send: &DriveSend, mut what: impl FnMut() -> Result<T, Fault>) -> Result<Result<T, Fault>, End> {
    let mut wait = Duration::from_secs(1);
    loop {
        if let Some(end) = halted(parts, send) {
            return Err(end);
        }
        let (words, blocked, pause) = match what() {
            Ok(v) => {
                waits(send, None);
                return Ok(Ok(v));
            }
            Err(Fault::Net) => {
                let pause = wait;
                wait = (wait * 2).min(RETRY_MAX);
                (WAITING_FOR_CONNECTION, false, pause)
            }
            Err(Fault::NotConnected) => (WAITING_FOR_OWNER, true, ASK_AGAIN),
            Err(fault) => return Ok(Err(fault)),
        };
        waits(send, Some((words, blocked)));
        tell(parts, send.project_id);
        let until = Instant::now() + pause;
        while Instant::now() < until {
            if let Some(end) = halted(parts, send) {
                return Err(end);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

/// `patiently` for a call where every other fault ends the send with its sentence.
fn surely<T>(parts: &DriveParts, send: &DriveSend, what: impl FnMut() -> Result<T, Fault>) -> Result<T, End> {
    patiently(parts, send, what)?.map_err(|fault| End::Failed(fault.sentence()))
}

/// What became of one file.
enum Sent {
    /// Google has the whole file, under this id; the team server is told next.
    Whole(String),
    /// The team server already has it as "in Drive": its link, and whether anyone with the link can open it.
    Already(String, bool),
    /// The file is no longer where it was saved (or changed in the middle): skipped.
    Skipped,
}

/// Asks the team server for an upload of this file (or, with `renew`, only for a new token for the one under way).
fn ask_upload(remote: &dyn Remote, take: &str, file: &DriveFile, total: u64, renew: bool) -> Result<UploadLink, Fault> {
    let body = if renew { json!({"generation": take, "renew": true}) } else { json!({"generation": take, "name": file.name, "bytes": total, "mime": mime_of(&file.name)}) };
    remote.drive_upload(&body).map_err(server_fault)
}

/// Sends one file: gets its upload link from the team server (or goes on with the one kept from before), asks Google
/// how far the upload is, and sends the rest in pieces.
fn send_file(parts: &DriveParts, send: &DriveSend, remote: &dyn Remote, file: &DriveFile, take: &str) -> Result<Sent, End> {
    let (core, id, http) = (&parts.core, file.generation_id, agent());
    // the file as it is now: one that was moved or deleted since the press is skipped and named at the end
    let Some(total) = std::fs::metadata(&file.path).ok().filter(|m| m.is_file()).map(|m| m.len()) else { return Ok(Sent::Skipped) };
    let now_s = now_ms() / 1000;
    let mut session = file.session.clone().filter(|_| total == file.bytes.max(0) as u64 && file.session_until > now_s + LINK_MARGIN_S);
    // the token of this upload, when the team server hands one out: in this function's memory only
    let mut bearer: Option<Hidden> = None;
    let mut renewed = false;
    let forget = |session: &mut Option<String>| {
        let _ = core.db.write(|db| db.drive_file_session(id, None, 0, 0));
        *session = None;
    };
    loop {
        let address = match &session {
            Some(address) => address.clone(),
            None => {
                let link = match patiently(parts, send, || ask_upload(remote, take, file, total, false))? {
                    Ok(link) => link,
                    Err(Fault::Already(link, open)) => return Ok(Sent::Already(link, open)),
                    Err(fault) => return Err(End::Failed(fault.sentence())),
                };
                let address = upload_address(link.upload_url.as_deref().unwrap_or("")).map_err(|f| End::Failed(f.sentence()))?;
                let _ = core.db.write(|db| db.drive_file_session(id, Some(&address), link.expires_at.unwrap_or(0), 0));
                bearer = link.bearer;
                session = Some(address.clone());
                tell(parts, send.project_id);
                address
            }
        };
        let mut offset = 0u64;
        // where the upload is (after a restart, and after every break in the connection)
        let mut asked = patiently(parts, send, || put_piece(&http, &address, bearer.as_ref(), 0, &[], total))?;
        loop {
            let at = match asked {
                Ok(at) => at,
                // Google no longer knows this upload (they last a week): a new link is asked for
                Err(Fault::Gone) => {
                    forget(&mut session);
                    break;
                }
                // Google wants a sign-in for this address: the team server is asked for one, once per try
                Err(Fault::SignIn) if !renewed => {
                    renewed = true;
                    bearer = Some(surely(parts, send, || ask_upload(remote, take, file, total, true))?.bearer.ok_or_else(|| End::Failed(GOOGLE_REFUSED.to_string()))?);
                    asked = patiently(parts, send, || put_piece(&http, &address, bearer.as_ref(), 0, &[], total))?;
                    continue;
                }
                Err(fault) => return Err(End::Failed(fault.sentence())),
            };
            match at {
                Upload::Done(drive_id) => return Ok(Sent::Whole(drive_id)),
                Upload::At(n) => {
                    renewed = false;
                    if n != offset {
                        offset = n.min(total);
                        let _ = core.db.write(|db| db.drive_file_sent_so_far(id, offset as i64));
                        tell(parts, send.project_id);
                    }
                }
            }
            if let Some(end) = halted(parts, send) {
                return Err(end);
            }
            // the file went away (or changed) in the middle
            let Some(piece) = read_piece(&file.path, offset, total) else { return Ok(Sent::Skipped) };
            asked = match put_piece(&http, &address, bearer.as_ref(), offset, &piece, total) {
                // a break: wait for the connection, then ask Google how far it got and go on from there
                Err(Fault::Net) => patiently(parts, send, || put_piece(&http, &address, bearer.as_ref(), 0, &[], total))?,
                other => other,
            };
        }
    }
}

fn try_send(parts: &DriveParts, send: &DriveSend) -> Result<(), End> {
    let core = &parts.core;
    let project = send.project_id;
    let failed = |words: &str| End::Failed(words.to_string());
    let (_, server_id) = core.db.read(|db| db.drive_project(project)).ok().flatten().ok_or_else(|| failed(NO_PROJECT))?;
    server_id.ok_or_else(|| failed(NOT_ON_SERVER))?;
    let remote = core.remote.clone().ok_or_else(|| failed(crate::host::SIGN_IN_FIRST))?;
    tell(parts, project);

    let files = core.db.read(|db| db.drive_files(project, send.batch)).map_err(|e| failed(&e.to_string()))?;
    for file in files.into_iter().filter(|f| f.state == FILE_WAITING) {
        if let Some(end) = halted(parts, send) {
            return Err(end);
        }
        let id = file.generation_id;
        let Some(take) = file.server_id.clone() else { continue };
        // Google may have the whole file from a send that ended before the team server was told
        let sent = match file.drive_id.clone() {
            Some(drive_id) => Sent::Whole(drive_id),
            None => send_file(parts, send, remote.as_ref(), &file, &take)?,
        };
        let told = match sent {
            Sent::Skipped => {
                let _ = core.db.write(|db| db.drive_file_skip(id));
                tell(parts, project);
                continue;
            }
            Sent::Already(link, open) => (link, open),
            Sent::Whole(drive_id) => {
                let _ = core.db.write(|db| db.drive_file_sent(id, &drive_id));
                // The team server learns that the file has arrived. It checks the file at Google itself, and every
                // app that sees the take then says "In Drive". Google has the whole file, so this is said also when
                // Stop was pressed meanwhile: the send then ends before the next file, and nothing is left that is in
                // Drive and not known to be. Only without a connection (or while the team's Drive is not connected)
                // it waits, as long as the send runs. (An account that was closed meanwhile says nothing more: the
                // send stays as it is and goes on, with this file first, at the next sign-in.)
                if !(parts.alive)() {
                    return Err(End::Away);
                }
                let body = json!({"file_id": drive_id});
                let say = || remote.drive_file(&take, &body).map_err(server_fault);
                let answer = match say() {
                    Err(Fault::Net | Fault::NotConnected) => patiently(parts, send, say)?,
                    other => other,
                };
                match answer {
                    Ok(said) => (said["link"].as_str().unwrap_or("").to_string(), said["open"].as_bool().unwrap_or(false)),
                    Err(Fault::Already(link, open)) => (link, open),
                    Err(Fault::WrongFile(words)) => {
                        // what this laptop has of that upload is of no use: the next send starts the file again
                        let _ = core.db.write(|db| db.drive_file_reset(id));
                        return Err(End::Failed(words));
                    }
                    Err(fault) => return Err(End::Failed(fault.sentence())),
                }
            }
        };
        if let Ok(Some(p)) = core.db.write(|db| db.drive_file_told(id, &told.0, told.1)) {
            for event in rows_events(&[(p, id)]) {
                (parts.emit)(event);
            }
        }
        tell(parts, project);
    }
    Ok(())
}

/// The next piece of the file from `offset`; `None` when the file cannot be read or is not `total` bytes any more.
fn read_piece(path: &str, offset: u64, total: u64) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != total {
        return None;
    }
    let size = (total - offset.min(total)).min(PIECE) as usize;
    let mut piece = vec![0u8; size];
    file.seek(SeekFrom::Start(offset)).ok()?;
    file.read_exact(&mut piece).ok()?;
    Some(piece)
}

/// Where the send of a project is, from the local database (and what it waits for, when it waits).
fn progress_of(core: &Core, project_id: i64) -> DriveProgress {
    let Some(send) = core.db.read(|db| db.drive_send(project_id)).ok().flatten() else {
        return DriveProgress { project_id, state: "none".to_string(), ..DriveProgress::default() };
    };
    let files = core.db.read(|db| db.drive_files(project_id, send.batch)).unwrap_or_default();
    let sent = |f: &DriveFile| if f.state == FILE_DONE { f.bytes.max(0) as u64 } else { (f.sent.max(0) as u64).min(f.bytes.max(0) as u64) };
    let state = match send.state {
        SEND_RUNNING => "sending",
        SEND_STOPPED => "stopped",
        SEND_FAILED => "failed",
        _ => "done",
    };
    let wait = (*WAITS.lock().unwrap_or_else(|e| e.into_inner())).filter(|w| w.0 == project_id && w.1 == send.batch && send.state == SEND_RUNNING);
    DriveProgress {
        project_id,
        state: state.to_string(),
        total: files.iter().filter(|f| f.state != FILE_SKIPPED).count() as u32,
        done: files.iter().filter(|f| f.state == FILE_DONE).count() as u32,
        bytes_total: files.iter().filter(|f| f.state != FILE_SKIPPED).map(|f| f.bytes.max(0) as u64).sum(),
        bytes_sent: files.iter().filter(|f| f.state != FILE_SKIPPED).map(sent).sum(),
        current: if send.state == SEND_RUNNING { files.iter().find(|f| f.state == FILE_WAITING).map(|f| f.name.clone()) } else { None },
        skipped: files.iter().filter(|f| f.state == FILE_SKIPPED).map(|f| f.name.clone()).collect(),
        error: send.error.clone().filter(|_| send.state == SEND_FAILED),
        note: wait.map(|w| w.2.to_string()),
        blocked: wait.is_some_and(|w| w.3),
    }
}

impl Host {
    /// Whether the team's Google Drive can be used: `{set_up, connected, needs_connect}`, as the team server says it.
    /// The owner is also told whose Google account it is, since when and who connected it; nobody else is.
    pub fn drive_status(&self) -> Result<DriveStatusView, String> {
        let core = self.core()?;
        let Some(remote) = core.remote.clone() else { return Ok(DriveStatusView::default()) };
        match remote.drive_status() {
            Ok(status) => Ok(status),
            // a team server from before this part: the same as one without a Google client
            Err(RemoteError::Api { status: 404, .. }) => Ok(DriveStatusView::default()),
            Err(e) => Err(e.sentence()),
        }
    }

    /// The owner connects the company's Google account: opens the browser at Google, waits (up to ten minutes) for
    /// the owner, and hands the sign-in to the team server. The error is the one sentence to show.
    pub fn drive_connect(&self) -> Result<DriveStatusView, String> {
        let parts = self.drive_parts()?;
        let status = connect(&parts)?;
        // a send of the owner's own that waited for this goes on at once
        carry_on(parts);
        Ok(status)
    }

    /// The owner disconnects the company's Google account: the team server forgets its sign-in. Nothing in the Drive
    /// is touched.
    pub fn drive_disconnect(&self) -> Result<DriveStatusView, String> {
        remote_of(&*self.core()?)?.drive_disconnect().map_err(|e| e.sentence())
    }

    /// What "Send to Drive" would send for the project now: how many files and how big, how many Drive already has,
    /// and the names of files that were moved or deleted.
    pub fn drive_plan(&self, project_id: i64) -> Result<DrivePlan, String> {
        let core = self.core()?;
        let mut plan = DrivePlan::default();
        for take in core.db.read(|db| db.drive_takes(project_id)).map_err(|e| e.to_string())? {
            if take.in_drive {
                plan.in_drive += 1;
                continue;
            }
            if take.whole {
                // Drive has the whole file: it is not counted as one to send
                plan.in_drive += 1;
                plan.to_tell += 1;
                continue;
            }
            match std::fs::metadata(&take.path).ok().filter(|m| m.is_file()) {
                Some(m) => {
                    plan.files += 1;
                    plan.bytes += m.len();
                }
                None => plan.gone.push(file_name(&take.path)),
            }
        }
        Ok(plan)
    }

    /// Starts sending the project's full files to the team's Drive (the answer comes at once; `drive-changed`
    /// events and `drive_progress` say how it goes). While the team's Drive is not connected the send waits, and goes
    /// on by itself when it is.
    pub fn drive_send(&self, project_id: i64) -> Result<DriveProgress, String> {
        let parts = self.drive_parts()?;
        let takes = parts.core.db.read(|db| db.drive_takes(project_id)).map_err(|e| e.to_string())?;
        let files: Vec<NewDriveFile> = takes
            .into_iter()
            .filter(|t| !t.in_drive)
            .map(|t| {
                let size = std::fs::metadata(&t.path).ok().filter(|m| m.is_file()).map(|m| m.len());
                // one Drive has whole is only told to the team server, so it does not matter where its file is now
                NewDriveFile { generation_id: t.id, name: file_name(&t.path), path: t.path, bytes: size.unwrap_or(0) as i64, gone: size.is_none() && !t.whole }
            })
            .collect();
        if files.is_empty() {
            return Err(NOTHING_TO_SEND.to_string());
        }
        parts.core.db.write(|db| db.drive_start(project_id, now_ms(), &files)).map_err(|e| e.to_string())?;
        ensure_sender(&parts);
        Ok(progress_of(&parts.core, project_id))
    }

    /// Stops the send of the project. What Drive already has stays; the next press goes on from there.
    pub fn drive_stop(&self, project_id: i64) -> Result<DriveProgress, String> {
        let core = self.core()?;
        core.db.write(|db| db.drive_stop(project_id)).map_err(|e| e.to_string())?;
        let progress = progress_of(&core, project_id);
        self.emit(Event::Drive(progress.clone()));
        Ok(progress)
    }

    /// Where the send of the project is.
    pub fn drive_progress(&self, project_id: i64) -> Result<DriveProgress, String> {
        Ok(progress_of(&*self.core()?, project_id))
    }

    /// "Anyone with the link can view", on or off, for the folder of the local project `project_id` in the team's
    /// Drive (managers and the owner; the team server sets it at Google). The answer is what holds now. The project
    /// and its takes come again with the next changes, so "Open in Drive" shows or goes for everyone.
    pub fn drive_share(&self, project_id: i64, anyone: bool) -> Result<bool, String> {
        let core = self.core()?;
        let server_id = core.db.read(|db| db.drive_project(project_id)).ok().flatten().and_then(|(_, id)| id).ok_or_else(|| NOT_ON_SERVER.to_string())?;
        self.drive_share_of(&server_id, anyone)
    }

    /// The same for a project by the team server's id (a manager's page lists projects the manager is not in).
    pub fn drive_share_of(&self, project: &str, anyone: bool) -> Result<bool, String> {
        let said = remote_of(&*self.core()?)?.drive_folder(project, &json!({"anyone": anyone})).map_err(|e| e.sentence())?;
        self.kick();
        Ok(said["anyone"].as_bool().unwrap_or(anyone))
    }

    /// Opens a file or a folder of Google Drive in the person's browser ("Open in Drive", "Open the Drive folder").
    /// Only a link to Google Drive is opened.
    pub fn drive_open(&self, link: &str) -> Result<(), String> {
        open_browser(&drive_address(link)?)
    }
}
