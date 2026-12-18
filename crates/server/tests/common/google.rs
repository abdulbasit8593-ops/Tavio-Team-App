//! A fake Google for the Drive archive tests: an axum server on 127.0.0.1 (port 0) that answers exactly the calls
//! `takes_server::drive::google` makes:
//! - the sign-in service: the device code, the device and refresh token grants, and revoke;
//! - Drive v3: about, files list (the `q` search the server builds), get (metadata and `alt=media`), create (folders,
//!   shortcuts, sheets), update, multipart uploads and resumable upload sessions (308 with `Range`, the last piece
//!   answered with the file and its `md5Checksum`);
//! - Sheets v4: `values.get` of a range in A1 notation (`A1:F1`, a whole column `F:F`), `values:append` and
//!   `values.update` of one row (`A7:F7`).
//!
//! It keeps files in memory (name, parents, mimeType, md5, trashed, bytes), records every call (never a token or a
//! form body) and can inject faults: any status with Google's error body (5xx, 403 with a reason, 404), a wrong MD5, an
//! upload or a sheet row stored but not answered, and a connection cut in the middle of a piece. Nothing in it ever
//! reaches a real Google address, and it never deletes a file: a delete call is recorded and refused, so a test can
//! assert there was none.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::Body;
use axum::extract::connect_info::Connected;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use axum::serve::{IncomingStream, Listener};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};

pub const FOLDER: &str = "application/vnd.google-apps.folder";
pub const SHORTCUT: &str = "application/vnd.google-apps.shortcut";
pub const SHEET: &str = "application/vnd.google-apps.spreadsheet";
/// The only scope the server may ask for.
pub const DRIVE_FILE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
/// Made-up client settings the tests configure; they are secrets as far as the server knows.
pub const CLIENT_ID: &str = "fake-client-7.apps.example";
pub const CLIENT_SECRET: &str = "fake-client-secret-Qx81LmZ";
/// Drive keeps a resumable upload in whole units of this; every piece but the last must be a multiple of it.
pub const UNIT: usize = 256 * 1024;

/// A file or folder in the fake Drive.
#[derive(Clone, Debug)]
pub struct File {
    pub id: String,
    pub name: String,
    pub parents: Vec<String>,
    pub mime: String,
    pub bytes: Vec<u8>,
    /// What Drive answers as `md5Checksum`: only for uploaded content.
    pub md5: Option<String>,
    pub trashed: bool,
    pub description: Option<String>,
    /// `contentHints.indexableText`.
    pub search_text: Option<String>,
    pub shortcut_target: Option<String>,
    /// A sheet's rows, as appended.
    pub rows: Vec<Vec<String>>,
}

/// What a request was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    DeviceCode,
    DeviceToken,
    RefreshToken,
    Revoke,
    About,
    List,
    Get,
    Media,
    Create,
    Update,
    Delete,
    UploadMultipart,
    UploadStart,
    UploadPiece,
    UploadStatus,
    SheetRead,
    SheetAppend,
    SheetUpdate,
    Unknown,
}

/// One request the fake received. It never holds a token, a code or a form body.
#[derive(Clone, Debug)]
pub struct Call {
    pub kind: Kind,
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    /// The request had an `Authorization` header.
    pub authorized: bool,
    /// The file name the call made or uploaded, when it named one.
    pub name: Option<String>,
    /// The answer's status; 0 when the connection was cut instead.
    pub status: u16,
    /// An upload piece's first byte (its `Content-Range`).
    pub start: Option<usize>,
}

/// A fault the next matching call gets.
#[derive(Clone, Debug)]
pub enum Fault {
    /// This status with Google's error body (Drive's shape, reason `backendError`, `notFound` ...).
    Status(u16),
    /// This status with this reason in `errors[0].reason` (403 `rateLimitExceeded`, `dailyLimitExceeded` ...).
    Reason(u16, &'static str),
    /// 429 Too Many Requests with `Retry-After: <seconds>`.
    RetryAfter(u64),
    /// An upload piece: read at least this many of its bytes, keep them in whole 256 KiB units (as Drive does), then
    /// cut the connection without an answer.
    Cut { after: usize },
    /// An upload: Drive keeps the file, but its bytes were damaged on the way, so its MD5 is not the one sent.
    WrongMd5,
    /// An upload (or a sheet row appended or written): Drive keeps it, then answers this status (the server never
    /// learns it is there).
    StoredThenStatus(u16),
    /// An upload (or a sheet row appended or written): Drive keeps it, then the connection is cut without an answer.
    StoredThenCut,
    /// A resumable upload's start: the session address it answers is on another host (`localhost`, not
    /// `127.0.0.1`), which the server must refuse rather than send the file to.
    ForeignSession,
    /// A download: answered `302` to this address (which the server must not follow off Google's https hosts).
    Redirect(String),
}

/// What one poll of the device sign-in answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAnswer {
    Pending,
    Deny,
    Expire,
    Approve,
}

struct Rule {
    kind: Kind,
    /// Only calls whose file name contains this.
    name: Option<String>,
    /// Matching calls let through before the fault starts.
    skip: usize,
    fault: Fault,
    times: usize,
}

/// A resumable upload session.
struct Session {
    meta: Value,
    len: usize,
    data: Vec<u8>,
    /// The file it made once every byte was in.
    done: Option<String>,
}

struct Store {
    email: String,
    root: String,
    files: BTreeMap<String, File>,
    /// Creation order of the ids (lists answer in it).
    order: Vec<String>,
    next: u64,
    sessions: HashMap<String, Session>,
    calls: Vec<Call>,
    rules: Vec<Rule>,
    slow: HashMap<Kind, Duration>,
    // the sign-in service
    device_answers: VecDeque<DeviceAnswer>,
    device_codes: Vec<String>,
    scopes: Vec<String>,
    refresh_issued: Vec<String>,
    /// Revoked by a call to the revoke address.
    refresh_revoked: Vec<String>,
    /// Refused since the owner removed the app's access (`remove_access`).
    refresh_removed: Vec<String>,
    access_issued: Vec<String>,
    access_valid: HashSet<String>,
    // checks on the server's behaviour
    range_mismatches: u32,
    bad_pieces: u32,
    appends: Vec<(String, Option<String>, Vec<String>)>,
    /// Every `values.update`: the sheet, its `valueInputOption`, the range and the row.
    updates: Vec<(String, Option<String>, String, Vec<String>)>,
}

/// Which connections are cut, and whether the whole fake is down.
#[derive(Default)]
struct Conns {
    next: AtomicU64,
    cut: Mutex<HashSet<u64>>,
    down: AtomicBool,
}

impl Conns {
    fn is_cut(&self, n: u64) -> bool {
        self.down.load(Ordering::SeqCst) || self.cut.lock().expect("the cut set").contains(&n)
    }
}

struct Inner {
    base: String,
    store: Mutex<Store>,
    conns: Arc<Conns>,
}

/// The running fake. Dropping it stops it.
pub struct FakeGoogle {
    /// `http://127.0.0.1:<port>`: the sign-in service, Drive and Sheets all answer here.
    pub base: String,
    inner: Arc<Inner>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for FakeGoogle {
    fn drop(&mut self) {
        self.server.abort();
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The listener: each connection gets a number the handler learns, so a fault can cut exactly that connection.

#[derive(Clone, Copy, Debug)]
pub struct ConnNo(pub u64);

struct CutListener {
    tcp: TcpListener,
    conns: Arc<Conns>,
}

impl Listener for CutListener {
    type Io = CutStream;
    type Addr = ConnNo;

    async fn accept(&mut self) -> (CutStream, ConnNo) {
        loop {
            match self.tcp.accept().await {
                Ok((inner, _)) => {
                    let n = self.conns.next.fetch_add(1, Ordering::SeqCst) + 1;
                    return (CutStream { inner, n, conns: self.conns.clone() }, ConnNo(n));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    }

    fn local_addr(&self) -> io::Result<ConnNo> {
        Ok(ConnNo(0))
    }
}

impl Connected<IncomingStream<'_, CutListener>> for ConnNo {
    fn connect_info(stream: IncomingStream<'_, CutListener>) -> Self {
        *stream.remote_addr()
    }
}

/// A TCP connection that fails every read and write once it is cut (or the fake is down), so hyper drops it at once.
struct CutStream {
    inner: TcpStream,
    n: u64,
    conns: Arc<Conns>,
}

fn cut_error() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionReset, "the fake Google cut the connection")
}

impl AsyncRead for CutStream {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        if me.conns.is_cut(me.n) {
            return Poll::Ready(Err(cut_error()));
        }
        Pin::new(&mut me.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for CutStream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let me = self.get_mut();
        if me.conns.is_cut(me.n) {
            return Poll::Ready(Err(cut_error()));
        }
        Pin::new(&mut me.inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let me = self.get_mut();
        if me.conns.is_cut(me.n) {
            return Poll::Ready(Err(cut_error()));
        }
        Pin::new(&mut me.inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Starting it, and what a test can ask or change.

pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    Md5::digest(bytes).as_slice().iter().map(|b| format!("{b:02x}")).collect()
}

fn token(prefix: &str) -> String {
    format!("{prefix}{}", uuid::Uuid::new_v4().simple())
}

impl FakeGoogle {
    /// Starts a fake whose Drive belongs to `archive@example.com` and holds only its My Drive folder.
    pub async fn start() -> FakeGoogle {
        let tcp = TcpListener::bind("127.0.0.1:0").await.expect("the fake Google binds a port");
        let addr = tcp.local_addr().expect("the fake's address");
        assert!(addr.ip().is_loopback(), "the fake Google listens on loopback only");
        let base = format!("http://{addr}");
        let root = "fkroot0000".to_string();
        let mut files = BTreeMap::new();
        files.insert(
            root.clone(),
            File {
                id: root.clone(),
                name: "My Drive".to_string(),
                parents: Vec::new(),
                mime: FOLDER.to_string(),
                bytes: Vec::new(),
                md5: None,
                trashed: false,
                description: None,
                search_text: None,
                shortcut_target: None,
                rows: Vec::new(),
            },
        );
        let store = Store {
            email: "archive@example.com".to_string(),
            root: root.clone(),
            files,
            order: vec![root],
            next: 0,
            sessions: HashMap::new(),
            calls: Vec::new(),
            rules: Vec::new(),
            slow: HashMap::new(),
            device_answers: VecDeque::new(),
            device_codes: Vec::new(),
            scopes: Vec::new(),
            refresh_issued: Vec::new(),
            refresh_revoked: Vec::new(),
            refresh_removed: Vec::new(),
            access_issued: Vec::new(),
            access_valid: HashSet::new(),
            range_mismatches: 0,
            bad_pieces: 0,
            appends: Vec::new(),
            updates: Vec::new(),
        };
        let conns = Arc::new(Conns::default());
        let inner = Arc::new(Inner { base: base.clone(), store: Mutex::new(store), conns: conns.clone() });
        let app = Router::new().fallback(handle).with_state(inner.clone());
        let listener = CutListener { tcp, conns };
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app.into_make_service_with_connect_info::<ConnNo>()).await;
        });
        FakeGoogle { base, inner, server }
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.inner.store.lock().expect("the fake's store")
    }

    /// Points `cfg` at this fake: the made-up client, the three Google addresses (asserted to be loopback, so a test
    /// can never reach Google), and 256 KiB upload pieces for files above 256 KiB.
    pub fn configure(&self, cfg: &mut takes_server::Config) {
        cfg.google_client_id = Some(CLIENT_ID.to_string());
        cfg.google_client_secret = Some(CLIENT_SECRET.to_string());
        self.point(cfg);
        cfg.drive_small_upload_bytes = UNIT as u64;
        cfg.drive_piece_bytes = UNIT as u64;
    }

    /// Only the three addresses (no client): for tests of a server without one.
    pub fn point(&self, cfg: &mut takes_server::Config) {
        cfg.google_oauth_url = self.base.clone();
        cfg.google_api_url = self.base.clone();
        cfg.google_sheets_url = self.base.clone();
        assert_loopback(cfg);
    }

    // --- the sign-in service

    /// What the next device sign-in polls answer, in order; after them, or with none set, a poll approves.
    pub fn device_answers(&self, answers: Vec<DeviceAnswer>) {
        self.store().device_answers = answers.into();
    }

    /// The refresh tokens handed out, in order.
    pub fn refresh_tokens(&self) -> Vec<String> {
        self.store().refresh_issued.clone()
    }

    /// The access tokens handed out, in order.
    pub fn access_tokens(&self) -> Vec<String> {
        self.store().access_issued.clone()
    }

    /// The device codes handed out.
    pub fn device_codes(&self) -> Vec<String> {
        self.store().device_codes.clone()
    }

    /// Tokens Google was asked to revoke (and did).
    pub fn revoked(&self) -> Vec<String> {
        self.store().refresh_revoked.clone()
    }

    /// The scopes the device sign-ins asked for.
    pub fn scopes(&self) -> Vec<String> {
        self.store().scopes.clone()
    }

    /// Every access token handed out stops working (they ran out early).
    pub fn expire_access_tokens(&self) {
        self.store().access_valid.clear();
    }

    /// The account's owner removed the app's access in their Google account: every refresh token is refused from now
    /// on and every access token stops working (not a call the server made).
    pub fn remove_access(&self) {
        let mut s = self.store();
        let issued = s.refresh_issued.clone();
        s.refresh_removed.extend(issued);
        s.access_valid.clear();
    }

    /// Whose Drive the `about` call names.
    pub fn set_email(&self, email: &str) {
        self.store().email = email.to_string();
    }

    // --- faults

    /// The next `times` calls of `kind` get `fault`.
    pub fn fail(&self, kind: Kind, fault: Fault, times: usize) {
        self.store().rules.push(Rule { kind, name: None, skip: 0, fault, times });
    }

    /// Like `fail`, only for calls whose file name contains `name`.
    pub fn fail_named(&self, kind: Kind, name: &str, fault: Fault, times: usize) {
        self.store().rules.push(Rule { kind, name: Some(name.to_string()), skip: 0, fault, times });
    }

    /// Like `fail_named`, after `skip` such calls went through.
    pub fn fail_later(&self, kind: Kind, name: &str, skip: usize, fault: Fault, times: usize) {
        self.store().rules.push(Rule { kind, name: Some(name.to_string()), skip, fault, times });
    }

    /// Like `fail`, after `skip` calls of `kind` went through (for calls that name no file, such as sheet rows).
    pub fn fail_after(&self, kind: Kind, skip: usize, fault: Fault, times: usize) {
        self.store().rules.push(Rule { kind, name: None, skip, fault, times });
    }

    /// Faults not used yet are dropped.
    pub fn clear_faults(&self) {
        self.store().rules.clear();
    }

    /// Every call of `kind` waits `d` before it is answered.
    pub fn slow(&self, kind: Kind, d: Duration) {
        self.store().slow.insert(kind, d);
    }

    /// Google cannot be reached any more: open connections fail and no new one is taken.
    pub fn go_down(&self) {
        self.inner.conns.down.store(true, Ordering::SeqCst);
        self.server.abort();
    }

    // --- what it holds

    pub fn root_id(&self) -> String {
        self.store().root.clone()
    }

    pub fn file(&self, id: &str) -> Option<File> {
        self.store().files.get(id).cloned()
    }

    /// Every file and folder (My Drive itself left out), in the order they were made.
    pub fn files(&self) -> Vec<File> {
        let s = self.store();
        s.order.iter().filter(|id| **id != s.root).filter_map(|id| s.files.get(id).cloned()).collect()
    }

    /// The files in `parent` (trashed ones too), in the order they were made.
    pub fn children(&self, parent: &str) -> Vec<File> {
        self.files().into_iter().filter(|f| f.parents.iter().any(|p| p == parent)).collect()
    }

    /// The files called `name` in `parent`.
    pub fn named(&self, parent: &str, name: &str) -> Vec<File> {
        self.children(parent).into_iter().filter(|f| f.name == name).collect()
    }

    /// The one file called `name` in `parent`; panics when there is none or more than one.
    pub fn child(&self, parent: &str, name: &str) -> File {
        let mut found = self.named(parent, name);
        assert_eq!(found.len(), 1, "exactly one {name:?} in {parent}: {:?}", found.iter().map(|f| &f.id).collect::<Vec<_>>());
        found.remove(0)
    }

    /// The file at `path` below My Drive (each step exactly one file of that name).
    pub fn at(&self, path: &[&str]) -> File {
        let mut here = self.root_id();
        let mut last = None;
        for step in path {
            let f = self.child(&here, step);
            here = f.id.clone();
            last = Some(f);
        }
        last.expect("a path of at least one step")
    }

    /// The archive's folder (`Tavio Generator Archive` in My Drive).
    pub fn archive_root(&self) -> File {
        self.at(&["Tavio Generator Archive"])
    }

    // --- changes made in Drive by a person, not by the server (never recorded as calls)

    /// Someone deleted the file (and, for a folder, everything in it) for good in Drive.
    pub fn remove_in_drive(&self, id: &str) {
        let mut s = self.store();
        let mut gone = vec![id.to_string()];
        let mut i = 0;
        while i < gone.len() {
            let p = gone[i].clone();
            let kids: Vec<String> = s.files.values().filter(|f| f.parents.contains(&p)).map(|f| f.id.clone()).collect();
            gone.extend(kids);
            i += 1;
        }
        for g in gone {
            s.files.remove(&g);
            s.order.retain(|o| *o != g);
        }
    }

    /// Someone moved the file to the trash in Drive.
    pub fn trash_in_drive(&self, id: &str) {
        self.store().files.get_mut(id).expect("the file").trashed = true;
    }

    /// Someone replaced the file's content in Drive.
    pub fn change_in_drive(&self, id: &str, bytes: &[u8]) {
        let mut s = self.store();
        let f = s.files.get_mut(id).expect("the file");
        f.bytes = bytes.to_vec();
        f.md5 = Some(md5_hex(bytes));
    }

    /// A file put into `parent` some other way (an earlier try, a person); its id.
    pub fn put_file(&self, parent: &str, name: &str, mime: &str, bytes: &[u8]) -> String {
        let mut s = self.store();
        let id = s.new_id();
        s.insert(File {
            id: id.clone(),
            name: name.to_string(),
            parents: vec![parent.to_string()],
            mime: mime.to_string(),
            bytes: bytes.to_vec(),
            md5: Some(md5_hex(bytes)),
            trashed: false,
            description: None,
            search_text: None,
            shortcut_target: None,
            rows: Vec::new(),
        });
        id
    }

    // --- what the server did

    pub fn calls(&self) -> Vec<Call> {
        self.store().calls.clone()
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.store().calls.iter().filter(|c| c.kind == kind).count()
    }

    /// Calls of `kind` for a file whose name contains `name`.
    pub fn count_named(&self, kind: Kind, name: &str) -> usize {
        self.store().calls.iter().filter(|c| c.kind == kind && c.name.as_deref().is_some_and(|n| n.contains(name))).count()
    }

    /// Pieces whose first byte was not where Drive stood.
    pub fn range_mismatches(&self) -> u32 {
        self.store().range_mismatches
    }

    /// Pieces that were not the last and not a whole number of 256 KiB units.
    pub fn bad_pieces(&self) -> u32 {
        self.store().bad_pieces
    }

    /// Every `values:append`: the sheet, its `valueInputOption` and the row.
    pub fn appends(&self) -> Vec<(String, Option<String>, Vec<String>)> {
        self.store().appends.clone()
    }

    /// Every `values.update`: the sheet, its `valueInputOption`, the range and the row.
    pub fn updates(&self) -> Vec<(String, Option<String>, String, Vec<String>)> {
        self.store().updates.clone()
    }

    /// The range of every `values.get`, in order (`A1:F1`, `F:F` ...).
    pub fn sheet_reads(&self) -> Vec<String> {
        self.store().calls.iter().filter(|c| c.kind == Kind::SheetRead).filter_map(|c| c.path.rsplit('/').next().map(percent_decode)).collect()
    }

    /// Nothing in Drive was deleted or trashed by the server: no DELETE call of any kind, no update that trashes or
    /// renames, and no call the fake did not know.
    pub fn assert_nothing_deleted(&self) {
        let s = self.store();
        let bad: Vec<String> = s
            .calls
            .iter()
            .filter(|c| c.method == "DELETE" || c.kind == Kind::Delete || c.kind == Kind::Update || c.kind == Kind::Unknown)
            .map(|c| format!("{} {}", c.method, c.path))
            .collect();
        assert!(bad.is_empty(), "the server deleted, changed or asked something unknown in Drive: {bad:?}");
    }
}

/// The three Google addresses of `cfg` are on this machine (a test must never reach googleapis.com).
pub fn assert_loopback(cfg: &takes_server::Config) {
    for (name, u) in [("oauth", &cfg.google_oauth_url), ("api", &cfg.google_api_url), ("sheets", &cfg.google_sheets_url)] {
        let url = url::Url::parse(u).unwrap_or_else(|_| panic!("the {name} address is an address"));
        assert_eq!(url.host_str(), Some("127.0.0.1"), "a test must never reach Google: the {name} address is {u}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The store's own work.

impl Store {
    fn new_id(&mut self) -> String {
        self.next += 1;
        format!("fkid{:04}{}", self.next, &uuid::Uuid::new_v4().simple().to_string()[..10])
    }

    fn insert(&mut self, f: File) {
        self.order.push(f.id.clone());
        self.files.insert(f.id.clone(), f);
    }

    fn resolve(&self, id: &str) -> String {
        if id == "root" {
            self.root.clone()
        } else {
            id.to_string()
        }
    }

    fn folder_exists(&self, id: &str) -> bool {
        self.files.get(&self.resolve(id)).is_some_and(|f| f.mime == FOLDER)
    }

    /// The fault for this call, if a rule matches (each use counts down).
    fn take_fault(&mut self, kind: Kind, name: Option<&str>) -> Option<Fault> {
        self.take_fault_where(kind, name, |_| true)
    }

    /// Like `take_fault`, only among the faults `fits` accepts.
    fn take_fault_where(&mut self, kind: Kind, name: Option<&str>, fits: impl Fn(&Fault) -> bool) -> Option<Fault> {
        let i = self.rules.iter().position(|r| {
            r.times > 0 && r.kind == kind && r.name.as_deref().is_none_or(|want| name.is_some_and(|n| n.contains(want))) && fits(&r.fault)
        })?;
        if self.rules[i].skip > 0 {
            self.rules[i].skip -= 1;
            return None;
        }
        self.rules[i].times -= 1;
        let fault = self.rules[i].fault.clone();
        if self.rules[i].times == 0 {
            self.rules.remove(i);
        }
        Some(fault)
    }

    fn authorized(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .is_some_and(|t| self.access_valid.contains(t))
    }

    /// A finished upload becomes a file (`wrong_md5`: its bytes were damaged on the way).
    fn make_file(&mut self, meta: &Value, bytes: Vec<u8>, wrong_md5: bool) -> Result<String, Response> {
        let parent = meta["parents"][0].as_str().unwrap_or("root").to_string();
        if !self.folder_exists(&parent) {
            return Err(not_found(&parent));
        }
        let id = self.new_id();
        let md5 = if wrong_md5 { md5_hex(b"damaged on the way") } else { md5_hex(&bytes) };
        let f = File {
            id: id.clone(),
            name: meta["name"].as_str().unwrap_or("Untitled").to_string(),
            parents: vec![self.resolve(&parent)],
            mime: meta["mimeType"].as_str().unwrap_or("application/octet-stream").to_string(),
            bytes,
            md5: Some(md5),
            trashed: false,
            description: meta["description"].as_str().map(str::to_string),
            search_text: meta["contentHints"]["indexableText"].as_str().map(str::to_string),
            shortcut_target: None,
            rows: Vec::new(),
        };
        self.insert(f);
        Ok(id)
    }

    fn file_json(&self, id: &str) -> Value {
        let f = &self.files[id];
        let mut v = json!({ "id": f.id, "trashed": f.trashed });
        if let Some(m) = &f.md5 {
            v["md5Checksum"] = json!(m);
            v["size"] = json!(f.bytes.len().to_string());
        }
        v
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Answers.

fn json_answer(status: StatusCode, v: Value) -> Response {
    let mut r = Response::new(Body::from(v.to_string()));
    *r.status_mut() = status;
    r.headers_mut().insert(header::CONTENT_TYPE, "application/json; charset=UTF-8".parse().expect("a header"));
    r
}

/// Drive's and Sheets' error body.
fn google_error(status: u16, reason: &str, message: &str) -> Response {
    let code = StatusCode::from_u16(status).expect("a status");
    json_answer(
        code,
        json!({ "error": { "code": status, "message": message, "errors": [{ "domain": "global", "reason": reason, "message": message }] } }),
    )
}

fn not_found(id: &str) -> Response {
    google_error(404, "notFound", &format!("File not found: {id}."))
}

fn unauthorized() -> Response {
    let mut r = json_answer(
        StatusCode::UNAUTHORIZED,
        json!({ "error": { "code": 401, "message": "Request had invalid authentication credentials.", "status": "UNAUTHENTICATED",
                           "errors": [{ "reason": "authError", "message": "Invalid Credentials" }] } }),
    );
    r.headers_mut().insert(header::WWW_AUTHENTICATE, "Bearer realm=\"https://accounts.google.com/\"".parse().expect("a header"));
    r
}

/// The sign-in service's error body.
fn oauth_error(status: u16, error: &str, description: &str) -> Response {
    json_answer(StatusCode::from_u16(status).expect("a status"), json!({ "error": error, "error_description": description }))
}

fn fault_answer(f: &Fault) -> Response {
    match f {
        Fault::Status(404) => google_error(404, "notFound", "File not found."),
        Fault::Status(s) if *s >= 500 => google_error(*s, "backendError", "Backend Error"),
        Fault::Status(s) => google_error(*s, "badRequest", "Bad Request"),
        Fault::Reason(s, reason) => google_error(*s, reason, &format!("The request was refused: {reason}.")),
        Fault::RetryAfter(secs) => {
            let mut r = google_error(429, "rateLimitExceeded", "Too Many Requests");
            r.headers_mut().insert(header::RETRY_AFTER, (*secs).into());
            r
        }
        // the stored-then-* and cut faults are handled where they apply; anywhere else they act as a 503
        _ => google_error(503, "backendError", "Backend Error"),
    }
}

fn form(body: &[u8]) -> HashMap<String, String> {
    url::form_urlencoded::parse(body).into_owned().collect()
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// A `multipart/related` upload: its metadata and its content.
fn multipart(content_type: &str, body: &[u8]) -> Option<(Value, Vec<u8>)> {
    let boundary = content_type.split(';').find_map(|p| p.trim().strip_prefix("boundary="))?.trim_matches('"');
    let open = format!("--{boundary}\r\n");
    let mid = format!("\r\n--{boundary}\r\n");
    let close = format!("\r\n--{boundary}--");
    let rest = body.strip_prefix(open.as_bytes())?;
    let meta_start = find(rest, b"\r\n\r\n")? + 4;
    let mid_at = find(&rest[meta_start..], mid.as_bytes())? + meta_start;
    let meta: Value = serde_json::from_slice(&rest[meta_start..mid_at]).ok()?;
    let part = &rest[mid_at + mid.len()..];
    let content_start = find(part, b"\r\n\r\n")? + 4;
    let close_at = rfind(part, close.as_bytes())?;
    (close_at >= content_start).then(|| (meta, part[content_start..close_at].to_vec()))
}

/// A string literal of a Drive query (`'...'` with `\'` and `\\`) and what follows it.
fn literal(s: &str) -> Option<(String, &str)> {
    let mut chars = s.strip_prefix('\'')?.char_indices();
    let mut out = String::new();
    let body = &s[1..];
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => out.push(chars.next()?.1),
            '\'' => return Some((out, &body[i + 1..])),
            c => out.push(c),
        }
    }
    None
}

/// The search the server sends: `'<parent>' in parents and name = '<name>' and trashed = false[ and mimeType = '<m>']`.
fn parse_q(q: &str) -> Option<(String, String, Option<String>)> {
    let (mut parent, mut name, mut mime, mut not_trashed) = (None, None, None, false);
    let mut rest = q.trim();
    loop {
        if rest.starts_with('\'') {
            let (p, after) = literal(rest)?;
            rest = after.trim_start().strip_prefix("in parents")?;
            parent = Some(p);
        } else if let Some(r) = rest.strip_prefix("name = ") {
            let (n, after) = literal(r)?;
            name = Some(n);
            rest = after;
        } else if let Some(r) = rest.strip_prefix("mimeType = ") {
            let (m, after) = literal(r)?;
            mime = Some(m);
            rest = after;
        } else if let Some(r) = rest.strip_prefix("trashed = false") {
            not_trashed = true;
            rest = r;
        } else {
            return None;
        }
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        rest = rest.strip_prefix("and ")?;
    }
    not_trashed.then_some(())?;
    Some((parent?, name?, mime))
}

/// `bytes a-b/len` -> (Some((a, b)), len); `bytes */len` -> (None, len).
fn content_range(headers: &HeaderMap) -> Option<(Option<(usize, usize)>, usize)> {
    let v = headers.get(header::CONTENT_RANGE)?.to_str().ok()?.strip_prefix("bytes ")?;
    let (span, len) = v.split_once('/')?;
    let len = len.trim().parse().ok()?;
    if span == "*" {
        return Some((None, len));
    }
    let (a, b) = span.split_once('-')?;
    Some((Some((a.trim().parse().ok()?, b.trim().parse().ok()?)), len))
}

fn held_answer(held: usize) -> Response {
    let mut r = Response::new(Body::empty());
    *r.status_mut() = StatusCode::PERMANENT_REDIRECT;
    if held > 0 {
        r.headers_mut().insert(header::RANGE, format!("bytes=0-{}", held - 1).parse().expect("a header"));
    }
    r
}

/// A range of the first sheet in A1 notation, as the server sends it (`A1:F1`, `F:F`, `A7:F7`): columns from 0, rows
/// from 1 (none: the whole column).
struct Span {
    col0: usize,
    col1: usize,
    row0: Option<usize>,
    row1: Option<usize>,
}

/// One end of a range: `F`, `F7`, `AB12`.
fn a1_end(p: &str) -> Option<(usize, Option<usize>)> {
    let letters = p.bytes().take_while(u8::is_ascii_uppercase).count();
    if letters == 0 || letters > 2 {
        return None;
    }
    let col = p[..letters].bytes().fold(0usize, |n, b| n * 26 + usize::from(b - b'A' + 1)) - 1;
    let digits = &p[letters..];
    let row = if digits.is_empty() { None } else { Some(digits.parse::<usize>().ok().filter(|r| *r >= 1)?) };
    Some((col, row))
}

fn a1(range: &str) -> Option<Span> {
    let (a, b) = range.split_once(':')?;
    let ((col0, row0), (col1, row1)) = (a1_end(a)?, a1_end(b)?);
    (col0 <= col1 && row0.is_some() == row1.is_some() && row0 <= row1).then_some(Span { col0, col1, row0, row1 })
}

impl Span {
    /// What Sheets answers for the range: one list per row, without the empty cells at a row's end, and without the
    /// empty rows at the end (an empty row in between is `[]`).
    fn read(&self, rows: &[Vec<String>]) -> Vec<Vec<String>> {
        let first = self.row0.unwrap_or(1);
        let last = self.row1.unwrap_or(rows.len()).min(rows.len());
        let mut out: Vec<Vec<String>> = (first..=last)
            .map(|r| {
                let mut cells: Vec<String> = (self.col0..=self.col1).map(|c| rows[r - 1].get(c).cloned().unwrap_or_default()).collect();
                while cells.last().is_some_and(String::is_empty) {
                    cells.pop();
                }
                cells
            })
            .collect();
        while out.last().is_some_and(Vec::is_empty) {
            out.pop();
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The handler.

fn kind_of(method: &str, segs: &[&str], query: &BTreeMap<String, String>, headers: &HeaderMap) -> Kind {
    match (method, segs) {
        ("POST", ["device", "code"]) => Kind::DeviceCode,
        ("POST", ["token"]) => Kind::DeviceToken, // told apart from a refresh by its grant below
        ("POST", ["revoke"]) => Kind::Revoke,
        ("GET", ["drive", "v3", "about"]) => Kind::About,
        ("GET", ["drive", "v3", "files"]) => Kind::List,
        ("POST", ["drive", "v3", "files"]) => Kind::Create,
        ("GET", ["drive", "v3", "files", _]) if query.get("alt").map(String::as_str) == Some("media") => Kind::Media,
        ("GET", ["drive", "v3", "files", _]) => Kind::Get,
        ("PATCH", ["drive", "v3", "files", _]) => Kind::Update,
        ("DELETE", _) => Kind::Delete,
        ("POST", ["upload", "drive", "v3", "files"]) if query.get("uploadType").map(String::as_str) == Some("multipart") => Kind::UploadMultipart,
        ("POST", ["upload", "drive", "v3", "files"]) if query.get("uploadType").map(String::as_str) == Some("resumable") => Kind::UploadStart,
        ("PUT", ["upload", "drive", "v3", "files"]) if matches!(content_range(headers), Some((None, _))) => Kind::UploadStatus,
        ("PUT", ["upload", "drive", "v3", "files"]) => Kind::UploadPiece,
        ("GET", ["v4", "spreadsheets", _, "values", _]) => Kind::SheetRead,
        ("POST", ["v4", "spreadsheets", _, "values", r]) if r.ends_with(":append") => Kind::SheetAppend,
        ("PUT", ["v4", "spreadsheets", _, "values", _]) => Kind::SheetUpdate,
        _ => Kind::Unknown,
    }
}

async fn handle(State(g): State<Arc<Inner>>, ConnectInfo(ConnNo(conn)): ConnectInfo<ConnNo>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let method = parts.method.as_str().to_string();
    let path = parts.uri.path().to_string();
    let query: BTreeMap<String, String> = url::form_urlencoded::parse(parts.uri.query().unwrap_or("").as_bytes()).into_owned().collect();
    let headers = parts.headers;
    let decoded: Vec<String> =
        path.split('/').filter(|s| !s.is_empty()).map(|s| percent_decode(s)).collect();
    let segs: Vec<&str> = decoded.iter().map(String::as_str).collect();
    let mut kind = kind_of(&method, &segs, &query, &headers);
    let authorized_header = headers.contains_key(header::AUTHORIZATION);

    // the piece of an upload session streams (a cut reads only part of it); every other body is read whole
    if kind == Kind::UploadPiece {
        return piece(&g, conn, &method, &path, query, &headers, body).await;
    }
    let bytes = axum::body::to_bytes(body, 512 * 1024 * 1024).await.unwrap_or_default().to_vec();
    if kind == Kind::DeviceToken && form(&bytes).get("grant_type").map(String::as_str) == Some("refresh_token") {
        kind = Kind::RefreshToken;
    }
    let name = match kind {
        Kind::Create => serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| v["name"].as_str().map(str::to_string)),
        Kind::UploadStart => serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| v["name"].as_str().map(str::to_string)),
        Kind::UploadMultipart => headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|ct| multipart(ct, &bytes))
            .and_then(|(m, _)| m["name"].as_str().map(str::to_string)),
        _ => None,
    };
    let delay = g.store.lock().expect("the store").slow.get(&kind).copied();
    if let Some(d) = delay {
        tokio::time::sleep(d).await;
    }
    let (answer, cut) = answer(&g, kind, &segs, &query, &headers, &bytes, name.as_deref());
    let status = if cut { 0 } else { answer.status().as_u16() };
    {
        let mut s = g.store.lock().expect("the store");
        s.calls.push(Call { kind, method, path, query, authorized: authorized_header, name, status, start: None });
    }
    if cut {
        g.conns.cut.lock().expect("the cut set").insert(conn);
    }
    answer
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

/// The answer to a call that is not an upload piece, and whether the connection is to be cut instead.
fn answer(g: &Inner, kind: Kind, segs: &[&str], query: &BTreeMap<String, String>, headers: &HeaderMap, body: &[u8], name: Option<&str>) -> (Response, bool) {
    let mut s = g.store.lock().expect("the store");
    // an upload session's address is itself the permission: its status question carries no token
    let needs_token = !matches!(kind, Kind::DeviceCode | Kind::DeviceToken | Kind::RefreshToken | Kind::Revoke | Kind::UploadStatus | Kind::Unknown);
    if needs_token && !s.authorized(headers) {
        return (unauthorized(), false);
    }
    let fault = s.take_fault(kind, name);
    // faults that act on an upload once it is stored
    let (wrong_md5, stored_then) = match &fault {
        Some(Fault::WrongMd5) => (true, None),
        Some(f @ (Fault::StoredThenStatus(_) | Fault::StoredThenCut)) => (false, Some(f.clone())),
        Some(Fault::Cut { .. }) => return (google_error(500, "backendError", "never sent: the connection is cut"), true),
        Some(Fault::ForeignSession) if kind == Kind::UploadStart => (false, Some(Fault::ForeignSession)),
        Some(Fault::Redirect(to)) => {
            let mut r = Response::new(Body::empty());
            *r.status_mut() = StatusCode::FOUND;
            r.headers_mut().insert(header::LOCATION, to.parse().expect("a header"));
            return (r, false);
        }
        Some(f) => return (fault_answer(f), false),
        None => (false, None),
    };
    let ok = |r: Response| -> (Response, bool) {
        match &stored_then {
            Some(Fault::StoredThenStatus(st)) => (fault_answer(&Fault::Status(*st)), false),
            Some(Fault::StoredThenCut) => (r, true),
            _ => (r, false),
        }
    };
    match kind {
        Kind::DeviceCode => {
            let f = form(body);
            if f.get("client_id").map(String::as_str) != Some(CLIENT_ID) {
                return (oauth_error(401, "invalid_client", "The OAuth client was not found."), false);
            }
            s.scopes.push(f.get("scope").cloned().unwrap_or_default());
            let code = token("dc-");
            s.device_codes.push(code.clone());
            (
                json_answer(
                    StatusCode::OK,
                    json!({ "device_code": code, "user_code": "FAKE-CODE", "verification_url": "https://www.google.com/device",
                            "expires_in": 1800, "interval": 1 }),
                ),
                false,
            )
        }
        Kind::DeviceToken | Kind::RefreshToken => {
            let f = form(body);
            if f.get("client_id").map(String::as_str) != Some(CLIENT_ID) || f.get("client_secret").map(String::as_str) != Some(CLIENT_SECRET) {
                return (oauth_error(401, "invalid_client", "Unauthorized"), false);
            }
            if kind == Kind::RefreshToken {
                let t = f.get("refresh_token").cloned().unwrap_or_default();
                if !s.refresh_issued.contains(&t) || s.refresh_revoked.contains(&t) || s.refresh_removed.contains(&t) {
                    return (oauth_error(400, "invalid_grant", "Token has been expired or revoked."), false);
                }
                let access = token("ya29.fake-");
                s.access_issued.push(access.clone());
                s.access_valid.insert(access.clone());
                return (
                    json_answer(StatusCode::OK, json!({ "access_token": access, "expires_in": 3599, "scope": DRIVE_FILE_SCOPE, "token_type": "Bearer" })),
                    false,
                );
            }
            if f.get("grant_type").map(String::as_str) != Some("urn:ietf:params:oauth:grant-type:device_code") {
                return (oauth_error(400, "unsupported_grant_type", "Invalid grant_type."), false);
            }
            let code = f.get("device_code").cloned().unwrap_or_default();
            if !s.device_codes.contains(&code) {
                return (oauth_error(400, "invalid_grant", "Malformed auth code."), false);
            }
            match s.device_answers.pop_front().unwrap_or(DeviceAnswer::Approve) {
                DeviceAnswer::Pending => (oauth_error(428, "authorization_pending", "Precondition Required"), false),
                DeviceAnswer::Deny => (oauth_error(403, "access_denied", "Forbidden"), false),
                DeviceAnswer::Expire => (oauth_error(400, "expired_token", "Expired"), false),
                DeviceAnswer::Approve => {
                    let refresh = token("1//fake-refresh-");
                    let access = token("ya29.fake-");
                    s.refresh_issued.push(refresh.clone());
                    s.access_issued.push(access.clone());
                    s.access_valid.insert(access.clone());
                    (
                        json_answer(
                            StatusCode::OK,
                            json!({ "access_token": access, "expires_in": 3599, "refresh_token": refresh, "scope": DRIVE_FILE_SCOPE,
                                    "token_type": "Bearer" }),
                        ),
                        false,
                    )
                }
            }
        }
        Kind::Revoke => {
            let t = form(body).get("token").cloned().unwrap_or_default();
            if s.refresh_issued.contains(&t) {
                s.refresh_revoked.push(t);
                (json_answer(StatusCode::OK, json!({})), false)
            } else {
                (oauth_error(400, "invalid_token", "Bad Request"), false)
            }
        }
        Kind::About => (json_answer(StatusCode::OK, json!({ "user": { "emailAddress": s.email } })), false),
        Kind::List => {
            let Some((parent, name, mime)) = query.get("q").and_then(|q| parse_q(q)) else {
                return (google_error(400, "invalid", "Invalid Value"), false);
            };
            let parent = s.resolve(&parent);
            let page: usize = query.get("pageSize").and_then(|p| p.parse().ok()).unwrap_or(100);
            let found: Vec<Value> = s
                .order
                .iter()
                .filter_map(|id| s.files.get(id))
                .filter(|f| !f.trashed && f.name == name && f.parents.contains(&parent) && mime.as_ref().is_none_or(|m| *m == f.mime))
                .take(page)
                .map(|f| s.file_json(&f.id))
                .collect();
            (json_answer(StatusCode::OK, json!({ "files": found })), false)
        }
        Kind::Get => {
            let id = segs[3];
            if !s.files.contains_key(id) {
                return (not_found(id), false);
            }
            (json_answer(StatusCode::OK, s.file_json(id)), false)
        }
        Kind::Media => {
            let id = segs[3];
            let Some(f) = s.files.get(id) else { return (not_found(id), false) };
            let mut r = Response::new(Body::from(f.bytes.clone()));
            r.headers_mut().insert(header::CONTENT_TYPE, f.mime.parse().unwrap_or_else(|_| "application/octet-stream".parse().expect("a header")));
            r.headers_mut().insert(header::CONTENT_LENGTH, f.bytes.len().into());
            (r, false)
        }
        Kind::Create => {
            let Ok(meta) = serde_json::from_slice::<Value>(body) else {
                return (google_error(400, "parseError", "Parse Error"), false);
            };
            let parent = meta["parents"][0].as_str().unwrap_or("root").to_string();
            if !s.folder_exists(&parent) {
                return (not_found(&parent), false);
            }
            let target = meta["shortcutDetails"]["targetId"].as_str().map(str::to_string);
            if let Some(t) = &target {
                if !s.files.contains_key(t) {
                    return (not_found(t), false);
                }
            }
            let id = s.new_id();
            let resolved = s.resolve(&parent);
            s.insert(File {
                id: id.clone(),
                name: meta["name"].as_str().unwrap_or("Untitled").to_string(),
                parents: vec![resolved],
                mime: meta["mimeType"].as_str().unwrap_or("application/octet-stream").to_string(),
                bytes: Vec::new(),
                md5: None,
                trashed: false,
                description: meta["description"].as_str().map(str::to_string),
                search_text: None,
                shortcut_target: target,
                rows: Vec::new(),
            });
            (json_answer(StatusCode::OK, json!({ "id": id })), false)
        }
        Kind::Update => {
            let id = segs[3];
            let Ok(meta) = serde_json::from_slice::<Value>(body) else {
                return (google_error(400, "parseError", "Parse Error"), false);
            };
            let Some(f) = s.files.get_mut(id) else { return (not_found(id), false) };
            if let Some(n) = meta["name"].as_str() {
                f.name = n.to_string();
            }
            if let Some(t) = meta["trashed"].as_bool() {
                f.trashed = t;
            }
            (json_answer(StatusCode::OK, json!({ "id": id })), false)
        }
        Kind::Delete => (google_error(403, "forbidden", "The fake Google never deletes."), false),
        Kind::UploadMultipart => {
            let content_type = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
            let Some((meta, content)) = multipart(content_type, body) else {
                return (google_error(400, "badContent", "Bad multipart body"), false);
            };
            match s.make_file(&meta, content, wrong_md5) {
                Ok(id) => ok(json_answer(StatusCode::OK, s.file_json(&id))),
                Err(r) => (r, false),
            }
        }
        Kind::UploadStart => {
            let Ok(meta) = serde_json::from_slice::<Value>(body) else {
                return (google_error(400, "parseError", "Parse Error"), false);
            };
            let parent = meta["parents"][0].as_str().unwrap_or("root").to_string();
            if !s.folder_exists(&parent) {
                return (not_found(&parent), false);
            }
            let Some(len) = headers.get("x-upload-content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()) else {
                return (google_error(400, "badRequest", "No X-Upload-Content-Length"), false);
            };
            let id = token("up");
            s.sessions.insert(id.clone(), Session { meta, len, data: Vec::new(), done: None });
            let mut r = json_answer(StatusCode::OK, json!({}));
            let base = if matches!(stored_then, Some(Fault::ForeignSession)) { g.base.replace("127.0.0.1", "localhost") } else { g.base.clone() };
            let location = format!("{base}/upload/drive/v3/files?uploadType=resumable&upload_id={id}");
            r.headers_mut().insert(header::LOCATION, location.parse().expect("a header"));
            (r, false)
        }
        Kind::UploadStatus => {
            let Some(sid) = query.get("upload_id") else { return (google_error(404, "notFound", "No session"), false) };
            let Some(sess) = s.sessions.get(sid) else { return (google_error(404, "notFound", "No session"), false) };
            match sess.done.clone() {
                Some(id) if s.files.contains_key(&id) => (json_answer(StatusCode::OK, s.file_json(&id)), false),
                _ => (held_answer(sess.data.len()), false),
            }
        }
        Kind::SheetRead | Kind::SheetAppend | Kind::SheetUpdate => {
            let id = segs[2].to_string();
            let is_sheet = s.files.get(&id).is_some_and(|f| f.mime == SHEET);
            if !is_sheet {
                return (
                    json_answer(StatusCode::NOT_FOUND, json!({ "error": { "code": 404, "message": "Requested entity was not found.", "status": "NOT_FOUND" } })),
                    false,
                );
            }
            let range = segs[4].to_string();
            let bad_range = || (google_error(400, "badRequest", &format!("Unable to parse range: {range}")), false);
            if kind == Kind::SheetRead {
                let Some(span) = a1(&range) else { return bad_range() };
                let values = span.read(&s.files[&id].rows);
                let mut v = json!({ "range": format!("Sheet1!{range}"), "majorDimension": "ROWS" });
                if !values.is_empty() {
                    v["values"] = json!(values);
                }
                return (json_answer(StatusCode::OK, v), false);
            }
            let Ok(v) = serde_json::from_slice::<Value>(body) else {
                return (google_error(400, "parseError", "Parse Error"), false);
            };
            let rows: Vec<Vec<String>> = v["values"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .map(|r| r.as_array().map(|cells| cells.iter().map(|c| c.as_str().map_or_else(|| c.to_string(), str::to_string)).collect()).unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default();
            let option = query.get("valueInputOption").cloned();
            if kind == Kind::SheetUpdate {
                // one row written over the cells of its range, in place (the sheet grows when the row is below its end)
                let (Some(span), [row]) = (a1(&range), rows.as_slice()) else { return bad_range() };
                let (Some(n), true) = (span.row0, span.row0 == span.row1 && row.len() <= span.col1 + 1 - span.col0) else { return bad_range() };
                let sheet = s.files.get_mut(&id).expect("the sheet");
                while sheet.rows.len() < n {
                    sheet.rows.push(Vec::new());
                }
                let cells = &mut sheet.rows[n - 1];
                for (k, value) in row.iter().enumerate() {
                    let c = span.col0 + k;
                    while cells.len() <= c {
                        cells.push(String::new());
                    }
                    cells[c] = value.clone();
                }
                s.updates.push((id.clone(), option, range.clone(), row.clone()));
                return ok(json_answer(StatusCode::OK, json!({ "spreadsheetId": id, "updatedRange": format!("Sheet1!{range}"), "updatedRows": 1 })));
            }
            for row in rows {
                s.appends.push((id.clone(), option.clone(), row.clone()));
                s.files.get_mut(&id).expect("the sheet").rows.push(row);
            }
            ok(json_answer(StatusCode::OK, json!({ "spreadsheetId": id, "updates": { "updatedRows": 1 } })))
        }
        Kind::UploadPiece => unreachable!("pieces are answered by `piece`"),
        Kind::Unknown => (google_error(404, "notFound", "The fake Google does not know this call."), false),
    }
}

/// One piece of a resumable upload (`PUT <session>` with `Content-Range: bytes a-b/len`).
async fn piece(g: &Inner, conn: u64, method: &str, path: &str, query: BTreeMap<String, String>, headers: &HeaderMap, body: Body) -> Response {
    let authorized = headers.contains_key(header::AUTHORIZATION);
    let sid = query.get("upload_id").cloned().unwrap_or_default();
    // the faults that act on a stored file wait for the piece that finishes it
    let last = matches!(content_range(headers), Some((Some((_, end)), len)) if end + 1 == len);
    let (name, fault, delay) = {
        let mut s = g.store.lock().expect("the store");
        let name = s.sessions.get(&sid).and_then(|x| x.meta["name"].as_str().map(str::to_string));
        let fault = s.take_fault_where(Kind::UploadPiece, name.as_deref(), |f| {
            last || !matches!(f, Fault::WrongMd5 | Fault::StoredThenStatus(_) | Fault::StoredThenCut)
        });
        (name, fault, s.slow.get(&Kind::UploadPiece).copied())
    };
    if let Some(d) = delay {
        tokio::time::sleep(d).await;
    }
    let record = |status: u16| {
        let mut s = g.store.lock().expect("the store");
        let start = content_range(headers).and_then(|(span, _)| span).map(|(a, _)| a);
        s.calls.push(Call { kind: Kind::UploadPiece, method: method.to_string(), path: path.to_string(), query: query.clone(), authorized, name: name.clone(), status, start });
    };
    let Some((Some((start, end)), total)) = content_range(headers) else {
        record(400);
        return google_error(400, "badRequest", "No Content-Range");
    };
    // a cut: read part of the piece, keep what reached Drive in whole units, then drop the connection
    if let Some(Fault::Cut { after }) = fault {
        let mut got = Vec::new();
        let mut body = body;
        while got.len() < after {
            match body.frame().await {
                Some(Ok(f)) => {
                    if let Some(d) = f.data_ref() {
                        got.extend_from_slice(d);
                    }
                }
                _ => break,
            }
        }
        {
            let mut s = g.store.lock().expect("the store");
            if let Some(sess) = s.sessions.get_mut(&sid) {
                if sess.data.len() == start {
                    let keep = (got.len() / UNIT) * UNIT;
                    let keep = keep.min(end + 1 - start);
                    sess.data.extend_from_slice(&got[..keep]);
                }
            }
        }
        record(0);
        g.conns.cut.lock().expect("the cut set").insert(conn);
        return google_error(500, "backendError", "never sent: the connection is cut");
    }
    let bytes = axum::body::to_bytes(body, 512 * 1024 * 1024).await.unwrap_or_default().to_vec();
    if let Some(f) = &fault {
        if !matches!(f, Fault::WrongMd5 | Fault::StoredThenStatus(_) | Fault::StoredThenCut) {
            let r = fault_answer(f);
            record(r.status().as_u16());
            return r;
        }
    }
    let mut s = g.store.lock().expect("the store");
    let Some((held, len)) = s.sessions.get(&sid).map(|x| (x.data.len(), x.len)) else {
        drop(s);
        record(404);
        return google_error(404, "notFound", "No such upload session");
    };
    if total != len || bytes.len() != end + 1 - start {
        drop(s);
        record(400);
        return google_error(400, "badRequest", "The piece does not match its Content-Range");
    }
    if start != held {
        s.range_mismatches += 1;
        drop(s);
        record(308);
        return held_answer(held);
    }
    let last = end + 1 == len;
    if !last && bytes.len() % UNIT != 0 {
        s.bad_pieces += 1;
        drop(s);
        record(400);
        return google_error(400, "badRequest", "A piece that is not the last must be a multiple of 256 KiB");
    }
    let sess = s.sessions.get_mut(&sid).expect("the session");
    sess.data.extend_from_slice(&bytes);
    if !last {
        let held = sess.data.len();
        drop(s);
        record(308);
        return held_answer(held);
    }
    let meta = sess.meta.clone();
    let data = std::mem::take(&mut sess.data);
    let wrong = matches!(fault, Some(Fault::WrongMd5));
    match s.make_file(&meta, data.clone(), wrong) {
        Ok(id) => {
            let sess = s.sessions.get_mut(&sid).expect("the session");
            sess.data = data;
            sess.done = Some(id.clone());
            let answer = json_answer(StatusCode::OK, s.file_json(&id));
            drop(s);
            match fault {
                Some(Fault::StoredThenStatus(st)) => {
                    let r = fault_answer(&Fault::Status(st));
                    record(r.status().as_u16());
                    r
                }
                Some(Fault::StoredThenCut) => {
                    record(0);
                    g.conns.cut.lock().expect("the cut set").insert(conn);
                    answer
                }
                _ => {
                    record(200);
                    answer
                }
            }
        }
        Err(r) => {
            drop(s);
            record(r.status().as_u16());
            r
        }
    }
}
