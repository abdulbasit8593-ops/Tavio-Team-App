//! Google Flow on this laptop (`docs/v2/FLOW.md`): the hidden helper program, and the adapter that makes a take
//! through it.
//!
//! **The helper** (`tavio-flow-helper.exe`) works in the person's own Chrome through the app's Chrome extension. The
//! app starts it hidden when it has work for it or when the person opens Settings > Google Flow, never twice, with a
//! new random token for each start (handed over in the environment, never on the start line), its data folder under
//! the app's own data folder, and tied to the app so it ends when the app ends (a Windows job object). It is stopped
//! with `POST /api/shutdown` when the app exits. The token lives in this file's memory only and is never printed.
//!
//! **A take** that the team server marks as made with Google Flow (`WorkRoute.provider` is `flow`) is worked by the
//! same worker as every other take (`work.rs`): `FlowTake` is its adapter. It sends the take to the helper under the
//! generation's own id (the helper makes a take with an id it has seen only once), asks how it is doing, and copies
//! the finished file from the helper's folder into the take's place; from there on the worker does what it does for
//! every result (the `.part` name, the small picture, the report to the server). Why a take waits (Chrome is not
//! connected, sign in to Google Flow, a pause after Flow's warning) is the helper's own sentence, kept per take for
//! the tile and for the person's "Needs you" page.

use std::collections::HashMap;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{json, Value};
use takes_core::types::{ref_ext, Hash128};
use takes_providers::flow as table;
use takes_providers::{Failure, FetchMax, Job, OutFile, OutKind, Poll, Provider, ProviderError, RefUpload, Uploaded};

use crate::core::Core;
use crate::host::Event;

/// The helper's port on this computer. The extension has the same number (`flow/extension/background.js`).
pub const PORT: u16 = 8612;
/// The setting that names the helper program while developing (`tavio-flow-helper.exe`).
pub const HELPER_ENV: &str = "TAKES_FLOW_HELPER";
/// The setting that names the folder of the extension while developing (`flow/extension`).
pub const EXTENSION_ENV: &str = "TAKES_FLOW_EXTENSION";
const HELPER_EXE: &str = "tavio-flow-helper.exe";
/// How long a started helper has to answer its first call.
const START_WAIT: Duration = Duration::from_secs(40);
/// How often the helper's status is read while it runs.
const WATCH_EVERY: Duration = Duration::from_secs(3);

const MISSING: &str = "The Google Flow helper is not installed with this app. Install Tavio Generator again, or ask your manager.";
const PORT_TAKEN: &str = "Another program on this computer already uses the Google Flow helper's place (port 8612): a second Tavio Generator window, or an old helper. Close it, then try again.";

/// A take of this laptop that waits for something on Google Flow: the helper's own code and sentence.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Wait {
    /// The item's local id.
    pub id: i64,
    pub code: String,
    pub text: String,
}

struct Running {
    child: Child,
    token: String,
}

/// What a call to the helper came to when it did not answer `ok`.
#[derive(Debug)]
pub enum FlowError {
    /// The helper is not running or did not answer: the plain reason.
    Down(String),
    /// The helper refused: its status, code and plain sentence.
    Refused { status: u16, code: String, text: String },
}

impl FlowError {
    pub fn text(&self) -> &str {
        match self {
            FlowError::Down(t) | FlowError::Refused { text: t, .. } => t,
        }
    }
}

/// The Google Flow helper of this app: one for the whole app, whoever is signed in.
pub struct FlowHelper {
    /// The app's own data folder: the helper's data is `<data>/flow`, the extension's copy `<data>/flow-extension`.
    data_dir: PathBuf,
    emit: Arc<dyn Fn(Event) + Send + Sync>,
    run: Mutex<Option<Running>>,
    /// One start at a time.
    starting: Mutex<()>,
    /// Why the helper is not running, in plain words; `None` while it runs or was never asked for.
    problem: Mutex<Option<String>>,
    /// The helper's last answer to `GET /api/status`.
    status: Mutex<Value>,
    waits: Mutex<HashMap<i64, Wait>>,
    /// The items whose bigger file is being fetched from Google Flow now ("Get in 4K"): the item's local id and the
    /// size.
    getting: Mutex<HashMap<i64, String>>,
    watching: AtomicBool,
    stopped: AtomicBool,
    me: Weak<FlowHelper>,
}

/// The folder the app's own program is in.
fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// Where the helper program is: the setting `TAKES_FLOW_HELPER` (developing), else next to the app as the installer
/// puts it (`flow/helper/`), else this repository's own build (`flow/dist/`, for a debug build run from `target`).
pub fn helper_program() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os(HELPER_ENV).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()) {
        let exe = if named.is_dir() { named.join(HELPER_EXE) } else { named };
        return exe.is_file().then_some(exe);
    }
    let dir = exe_dir()?;
    [dir.join("flow").join("helper").join(HELPER_EXE), dir.join("resources").join("flow").join("helper").join(HELPER_EXE), dir.join("../../flow/dist/tavio-flow-helper").join(HELPER_EXE)]
        .into_iter()
        .find(|p| p.is_file())
}

/// Where the extension's files come from: `TAKES_FLOW_EXTENSION`, else next to the app (`flow/extension/`), else this
/// repository's own folder.
fn extension_source() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os(EXTENSION_ENV).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()) {
        return named.join("manifest.json").is_file().then_some(named);
    }
    let dir = exe_dir()?;
    [dir.join("flow").join("extension"), dir.join("resources").join("flow").join("extension"), dir.join("../../flow/extension")].into_iter().find(|p| p.join("manifest.json").is_file())
}

fn token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "This computer gave no random numbers.".to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn port_in_use() -> bool {
    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], PORT)), Duration::from_millis(400)).is_ok()
}

/// Ties the child to this app: a job object that ends its processes when the app's last handle to it closes, which
/// Windows does when the app ends, however it ends. The handle is kept for the app's whole life on purpose.
#[cfg(windows)]
fn tie_to_app(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // SAFETY: plain Win32 calls with a zeroed, correctly sized structure and handles that are valid here.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, std::ptr::addr_of!(info).cast(), std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
        AssignProcessToJobObject(job, child.as_raw_handle().cast());
    }
}

#[cfg(not(windows))]
fn tie_to_app(_child: &Child) {}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

fn manifest_version(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).ok()?;
    serde_json::from_str::<Value>(&text).ok()?.get("version")?.as_str().map(str::to_string)
}

impl FlowHelper {
    pub fn new(data_dir: PathBuf, emit: Arc<dyn Fn(Event) + Send + Sync>) -> Arc<FlowHelper> {
        Arc::new_cyclic(|me| FlowHelper {
            data_dir,
            emit,
            run: Mutex::new(None),
            starting: Mutex::new(()),
            problem: Mutex::new(None),
            status: Mutex::new(Value::Null),
            waits: Mutex::new(HashMap::new()),
            getting: Mutex::new(HashMap::new()),
            watching: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            me: me.clone(),
        })
    }

    fn changed(&self) {
        (self.emit)(Event::Flow);
    }

    fn set_problem(&self, words: Option<&str>) {
        let mut now = self.problem.lock().unwrap_or_else(|e| e.into_inner());
        if now.as_deref() != words {
            *now = words.map(str::to_string);
            drop(now);
            self.changed();
        }
    }

    /// Whether the helper program this app started is still running. One that ended is forgotten here.
    fn alive(&self) -> bool {
        let mut run = self.run.lock().unwrap_or_else(|e| e.into_inner());
        match run.as_mut().map(|r| r.child.try_wait()) {
            Some(Ok(None)) => true,
            Some(_) => {
                *run = None;
                false
            }
            None => false,
        }
    }

    /// Starts the helper when it is not running, and waits until it answers. `Err`: the plain reason (the program is
    /// missing, its port is taken, it did not start), which `view` also says.
    pub fn start(&self) -> Result<(), String> {
        if self.stopped.load(Ordering::SeqCst) {
            return Err("Tavio Generator is closing.".to_string());
        }
        if self.alive() {
            return Ok(());
        }
        let _one = self.starting.lock().unwrap_or_else(|e| e.into_inner());
        if self.alive() {
            return Ok(());
        }
        let started = self.start_now();
        self.set_problem(started.as_ref().err().map(String::as_str));
        if started.is_ok() {
            self.watch();
        }
        started
    }

    fn start_now(&self) -> Result<(), String> {
        let exe = helper_program().ok_or_else(|| MISSING.to_string())?;
        // never two helpers: only one can hold the port the extension talks to
        if port_in_use() {
            return Err(PORT_TAKEN.to_string());
        }
        let data = self.data_dir.join("flow");
        std::fs::create_dir_all(&data).map_err(|e| format!("The Google Flow helper's folder could not be made: {e}"))?;
        let token = token()?;
        let mut cmd = Command::new(&exe);
        cmd.arg("--port").arg(PORT.to_string()).arg("--data").arg(&data).env("TAVIO_FLOW_TOKEN", &token).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Some(dir) = exe.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: never a console window
            cmd.creation_flags(0x0800_0000);
        }
        let child = cmd.spawn().map_err(|e| format!("The Google Flow helper could not be started: {e}"))?;
        tie_to_app(&child);
        *self.run.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { child, token });
        let since = Instant::now();
        loop {
            if let Ok(status) = self.call("GET", "/api/status", None) {
                *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
                return Ok(());
            }
            let ended = {
                let mut run = self.run.lock().unwrap_or_else(|e| e.into_inner());
                match run.as_mut().map(|r| r.child.try_wait()) {
                    Some(Ok(Some(code))) => {
                        *run = None;
                        Some(code.code())
                    }
                    _ => None,
                }
            };
            if let Some(code) = ended {
                return Err(match code {
                    Some(3) => PORT_TAKEN.to_string(),
                    Some(4) => "Another Google Flow helper already uses this app's folder. Close the other Tavio Generator window, then try again.".to_string(),
                    _ => "The Google Flow helper stopped right after it started. Try again; if it happens again, install Tavio Generator again.".to_string(),
                });
            }
            if since.elapsed() > START_WAIT {
                self.kill();
                return Err("The Google Flow helper did not answer after it was started. Try again.".to_string());
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn kill(&self) {
        if let Some(mut r) = self.run.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    }

    /// Reads the helper's status every few seconds while it runs, so the pages can show it without a call of their
    /// own, and says so when what a person would read changed.
    fn watch(&self) {
        if self.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(me) = self.me.upgrade() else { return };
        let spawned = std::thread::Builder::new().name("takes-flow".into()).spawn(move || {
            let mut last = String::new();
            loop {
                std::thread::sleep(WATCH_EVERY);
                if me.stopped.load(Ordering::SeqCst) || !me.alive() {
                    break;
                }
                if let Ok(status) = me.call("GET", "/api/status", None) {
                    let mark = mark_of(&status);
                    *me.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
                    if mark != last {
                        last = mark;
                        me.changed();
                    }
                }
            }
            me.watching.store(false, Ordering::SeqCst);
            if !me.stopped.load(Ordering::SeqCst) {
                *me.status.lock().unwrap_or_else(|e| e.into_inner()) = Value::Null;
                me.changed();
            }
        });
        if spawned.is_err() {
            self.watching.store(false, Ordering::SeqCst);
        }
    }

    /// One call to the helper's local API. The token goes in a header; an answer that is not `ok` is the helper's own
    /// plain sentence.
    pub fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, FlowError> {
        let token = match self.run.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            Some(r) => r.token.clone(),
            None => return Err(FlowError::Down(self.problem.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| "The Google Flow helper is not running.".to_string()))),
        };
        let url = format!("http://127.0.0.1:{PORT}{path}");
        // the stop at the app's exit never holds the app up for long: a helper that does not end is ended (`shutdown`)
        let wait = Duration::from_secs(if path == "/api/shutdown" { 5 } else { 20 });
        let request = ureq::AgentBuilder::new().timeout(wait).build().request(method, &url).set("X-Flow-Token", &token);
        let answer = match body {
            Some(b) => request.set("Content-Type", "application/json").send_string(&b.to_string()),
            None if method == "GET" => request.call(),
            None => request.set("Content-Type", "application/json").send_string("{}"),
        };
        let read = |resp: ureq::Response| -> Value {
            let mut text = String::new();
            let _ = resp.into_reader().take(4 * 1024 * 1024).read_to_string(&mut text);
            serde_json::from_str(&text).unwrap_or(Value::Null)
        };
        match answer {
            Ok(resp) => Ok(read(resp)),
            Err(ureq::Error::Status(status, resp)) => {
                let v = read(resp);
                let e = &v["error"];
                Err(FlowError::Refused {
                    status,
                    code: e["code"].as_str().unwrap_or("").to_string(),
                    text: e["text"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("The Google Flow helper refused that.").to_string(),
                })
            }
            Err(ureq::Error::Transport(_)) => Err(FlowError::Down("The Google Flow helper did not answer.".to_string())),
        }
    }

    /// Stops the helper cleanly (`POST /api/shutdown`); it lets go of Chrome and its tabs stay open. Called when the
    /// app exits. A helper that does not end by itself within a few seconds is ended.
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if !self.alive() {
            return;
        }
        let _ = self.call("POST", "/api/shutdown", None);
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(8) {
            if !self.alive() {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        self.kill();
    }

    /// The folder Chrome loads the extension from: a copy under the app's data folder, which an update of the app
    /// does not touch. It is copied there when it is missing, and again when the app carries a newer version.
    pub fn extension_dir(&self) -> Result<PathBuf, String> {
        let dest = self.data_dir.join("flow-extension");
        let source = extension_source();
        let have = manifest_version(&dest);
        match (&source, &have) {
            (Some(src), have) if have.is_none() || manifest_version(src) != *have => {
                copy_dir(src, &dest).map_err(|e| format!("The extension's folder could not be made: {e}"))?;
            }
            (None, None) => return Err("The Chrome extension is not installed with this app. Install Tavio Generator again.".to_string()),
            _ => {}
        }
        Ok(dest)
    }

    /// A take of this laptop waits (or no longer does). Says so to the pages when it changed.
    fn set_wait(&self, local_id: i64, wait: Option<(String, String)>) {
        let mut waits = self.waits.lock().unwrap_or_else(|e| e.into_inner());
        let new = wait.map(|(code, text)| Wait { id: local_id, code, text });
        if waits.get(&local_id) == new.as_ref() {
            return;
        }
        match new {
            Some(w) => waits.insert(local_id, w),
            None => waits.remove(&local_id),
        };
        drop(waits);
        self.changed();
    }

    /// The takes of this laptop that wait for something on Google Flow.
    pub fn waits(&self) -> Vec<Wait> {
        let mut list: Vec<Wait> = self.waits.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        list.sort_by_key(|w| w.id);
        list
    }

    /// Everything the pages show of Google Flow on this laptop, without a call to the helper: whether the helper
    /// program is there, whether it runs, why not, what it last said of itself (Chrome, the sign-in, the queue), the
    /// takes that wait, and the extension's folder. `with_account` false leaves the Google address out (the tile and
    /// the "Needs you" page do not need it).
    pub fn view(&self, with_account: bool) -> Value {
        let running = self.alive();
        let mut status = if running { self.status.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { Value::Null };
        if !with_account {
            if let Some(o) = status.as_object_mut() {
                o.remove("account");
            }
        }
        let mut getting: Vec<Value> = self.getting.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(id, size)| json!({"id": id, "size": size})).collect();
        getting.sort_by_key(|g| g["id"].as_i64());
        json!({
            "installed": helper_program().is_some(),
            "running": running,
            "problem": if running { None } else { self.problem.lock().unwrap_or_else(|e| e.into_inner()).clone() },
            "status": status,
            "waits": self.waits(),
            "getting": getting,
        })
    }
}

/// What a person would read of a status: when this changes, the pages are told.
fn mark_of(status: &Value) -> String {
    let q = &status["queue"];
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}",
        status["ready"], status["code"], status["chrome_connected"], status["signed_in"], status["account"]["email"], q["paused"], q["code"], q["until"], q["queued"]
    )
}

/// The adapter of one take that is made with Google Flow.
pub struct FlowTake {
    helper: Arc<FlowHelper>,
    core: Arc<Core>,
    /// The generation's id on the server: the take's id for the helper.
    id: String,
    /// The managers' yes for a model that uses the Google account's credits, as the server's route said it.
    allow_credits: bool,
    /// The item's local id, once known (the waiting sentence is kept under it).
    local: Mutex<Option<i64>>,
    /// The helper's own id of the take, once known.
    take: Mutex<Option<String>>,
}

impl std::fmt::Debug for FlowTake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FlowTake({})", self.id)
    }
}

impl Drop for FlowTake {
    fn drop(&mut self) {
        // this claim's work is over, however it ended: the take no longer waits here
        if let Some(local) = *self.local.lock().unwrap_or_else(|e| e.into_inner()) {
            self.helper.set_wait(local, None);
        }
    }
}

fn other(text: impl Into<String>) -> ProviderError {
    ProviderError::Other(text.into())
}

/// Runs a blocking call off the worker's own threads.
async fn off<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, ProviderError> {
    tokio::task::spawn_blocking(f).await.map_err(|_| other("the app is closing"))
}

impl FlowTake {
    /// `options` are the route's (`{flow_model, allow_credits}`), `id` the generation's id, `task_id` the helper's id
    /// of the take when the row was sent before.
    pub fn new(helper: Arc<FlowHelper>, core: Arc<Core>, id: &str, options: &Value, task_id: Option<&str>) -> FlowTake {
        FlowTake {
            helper,
            core,
            id: id.to_string(),
            allow_credits: options.get("allow_credits").and_then(Value::as_bool).unwrap_or(false),
            local: Mutex::new(None),
            take: Mutex::new(task_id.map(str::to_string)),
        }
    }

    /// The local row of this take (its id and its project's name), read once.
    async fn local_take(&self) -> Option<takes_client_db::OwnTake> {
        let (core, id) = (self.core.clone(), self.id.clone());
        let take = off(move || core.db.read(|db| db.take_by_server_id(&id)).ok().flatten()).await.ok().flatten()?;
        *self.local.lock().unwrap_or_else(|e| e.into_inner()) = Some(take.id);
        Some(take)
    }

    async fn local_id(&self) -> Option<i64> {
        let known = *self.local.lock().unwrap_or_else(|e| e.into_inner());
        match known {
            Some(id) => Some(id),
            None => self.local_take().await.map(|t| t.id),
        }
    }

    async fn wait(&self, wait: Option<(&str, &str)>) {
        if let Some(local) = self.local_id().await {
            self.helper.set_wait(local, wait.map(|(c, t)| (c.to_string(), t.to_string())));
        }
    }

    /// Starts the helper if needed. While it cannot be started (the program is missing, its port is taken) the take
    /// waits with that sentence and this asks again every few seconds: it never fails for that.
    async fn helper_up(&self) -> Result<(), ProviderError> {
        loop {
            let helper = self.helper.clone();
            match off(move || helper.start()).await? {
                Ok(()) => return Ok(()),
                Err(why) => {
                    self.wait(Some(("NO_HELPER", &why))).await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    async fn call(&self, method: &'static str, path: String, body: Option<Value>) -> Result<Result<Value, FlowError>, ProviderError> {
        let helper = self.helper.clone();
        off(move || helper.call(method, &path, body.as_ref())).await
    }

    /// Cancels the take in the helper (the app's Cancel, or the server gave the row to nobody). A take Flow already
    /// started cannot be stopped there: the helper stops following it. Tried a few times: while the helper types a
    /// take into Flow it answers "try again in a few seconds".
    pub async fn cancel(&self) {
        let Some(take) = self.take.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        for _ in 0..5 {
            match self.call("POST", format!("/api/takes/{take}/cancel"), None).await {
                Ok(Err(FlowError::Refused { code, .. })) if code == "BEING_SENT" => tokio::time::sleep(Duration::from_secs(3)).await,
                _ => return,
            }
        }
    }
}

#[async_trait]
impl Provider for FlowTake {
    fn id(&self) -> &'static str {
        table::PROVIDER
    }

    fn caps(&self, _model: &str) -> &'static [&'static str] {
        &[]
    }

    fn idempotent_submit(&self) -> bool {
        true
    }

    /// Never called: a reference goes to the helper as a file of this computer (`JobRef.url` is its path).
    async fn upload_reference(&self, _file: &RefUpload<'_>) -> Result<Uploaded, ProviderError> {
        Err(other("Google Flow takes a reference as a file of this computer"))
    }

    /// Google Flow has no price in dollars.
    async fn estimate(&self, _job: &Job) -> Result<f64, ProviderError> {
        Err(other("Google Flow has no price"))
    }

    async fn submit(&self, job: &Job, idempotency_key: &str) -> Result<String, ProviderError> {
        // the project's name: the helper keeps one Flow project per name
        let mut take = None;
        for _ in 0..40 {
            take = self.local_take().await;
            if take.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let take = take.ok_or_else(|| other("this take is not on this laptop yet"))?;
        self.helper_up().await?;
        let pictures = job.refs.iter().filter(|r| r.role == "image").count();
        let mut body = table::take_body(&job.model, &job.mode, &job.prompt, &job.params, pictures, self.allow_credits).ok_or_else(|| ProviderError::Invalid("Google Flow cannot make this model".to_string()))?;
        body["client_id"] = json!(idempotency_key);
        body["project"] = json!(take.project_name);
        let refs: Vec<Value> = job
            .refs
            .iter()
            .map(|r| {
                let role = match r.role.as_str() {
                    "start" => "start",
                    "end" => "end",
                    _ => "ingredient",
                };
                json!({"role": role, "path": r.url})
            })
            .collect();
        if !refs.is_empty() {
            body["references"] = json!(refs);
        }
        match self.call("POST", "/api/takes".to_string(), Some(body)).await? {
            Ok(v) => {
                let id = v["id"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| other("the Google Flow helper gave no id for the take"))?.to_string();
                *self.take.lock().unwrap_or_else(|e| e.into_inner()) = Some(id.clone());
                Ok(id)
            }
            // the helper will not make this request as it is: its own plain sentence is the take's reason
            Err(FlowError::Refused { code, text, .. }) => Err(ProviderError::Refused(Failure { code: "flow".to_string(), reason: text, detail: code })),
            Err(FlowError::Down(why)) => Err(other(why)),
        }
    }

    async fn poll(&self, task_id: &str) -> Result<Poll, ProviderError> {
        *self.take.lock().unwrap_or_else(|e| e.into_inner()) = Some(task_id.to_string());
        self.helper_up().await?;
        let v = match self.call("GET", format!("/api/takes/{task_id}"), None).await? {
            Ok(v) => v,
            Err(FlowError::Refused { status: 404, .. }) => {
                return Ok(Poll::Failed(Failure {
                    code: "flow".to_string(),
                    reason: "Google Flow's helper on this laptop no longer knows this take. Make it again.".to_string(),
                    detail: "the helper answered 404 for the take".to_string(),
                }))
            }
            // the helper is restarting or did not answer: asked again
            Err(_) => return Ok(Poll::Queued),
        };
        let state = v["state"].as_str().unwrap_or("");
        match state {
            "waiting" => {
                let (code, text) = (v["waiting"]["code"].as_str().unwrap_or("WAITING"), v["waiting"]["text"].as_str().unwrap_or("It waits for Google Flow."));
                self.wait(Some((code, text))).await;
                Ok(Poll::Queued)
            }
            "queued" | "preparing" => {
                self.wait(None).await;
                Ok(Poll::Queued)
            }
            "generating" | "downloading" => {
                self.wait(None).await;
                let percent = v["progress"].as_f64().map(|p| p.clamp(0.0, 100.0) as u8);
                Ok(Poll::Running { progress: if state == "downloading" { Some(95) } else { percent } })
            }
            "done" => {
                self.wait(None).await;
                let files: Vec<OutFile> = v["outputs"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .enumerate()
                            // one file for a take: the first
                            .take(1)
                            .map(|(n, o)| OutFile { kind: if o["kind"].as_str() == Some("video") { OutKind::Video } else { OutKind::Image }, url: format!("flow:{n}") })
                            .collect()
                    })
                    .unwrap_or_default();
                if files.is_empty() {
                    return Ok(Poll::Failed(Failure { code: "flow".to_string(), reason: "Google Flow finished without a result. Try again.".to_string(), detail: "done without outputs".to_string() }));
                }
                Ok(Poll::Succeeded { files, cost_usd: Some(0.0) })
            }
            "failed" | "canceled" => {
                self.wait(None).await;
                let e = &v["error"];
                let reason = match state {
                    "canceled" => "It was canceled in Google Flow.".to_string(),
                    _ => e["text"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("Google Flow could not make this.").to_string(),
                };
                let detail = format!("{} {} {}", e["code"].as_str().unwrap_or(state), e["kind"].as_str().unwrap_or(""), e["detail"].as_str().unwrap_or("")).trim().to_string();
                Ok(Poll::Failed(Failure { code: "flow".to_string(), reason, detail }))
            }
            _ => Ok(Poll::Queued),
        }
    }

    /// Copies the finished file from the helper's folder into `dest_dir` as the worker expects a fetched result
    /// (`<n>.mp4`, or a picture's `<n>.img`). The helper's own copy stays where it is.
    async fn fetch_outputs(&self, task_id: &str, files: &[OutFile], dest_dir: &Path, max: &FetchMax) -> Result<Vec<(OutFile, PathBuf)>, ProviderError> {
        self.helper_up().await?;
        let v = match self.call("GET", format!("/api/takes/{task_id}"), None).await? {
            Ok(v) => v,
            Err(e) => return Err(other(e.text().to_string())),
        };
        let mut out = Vec::new();
        for (n, file) in files.iter().enumerate().filter(|(_, f)| f.kind.is_result()) {
            let at = file.url.strip_prefix("flow:").and_then(|i| i.parse::<usize>().ok()).unwrap_or(n);
            let Some(from) = v["outputs"][at]["path"].as_str().map(PathBuf::from) else {
                return Err(other("Google Flow's helper no longer has the finished file"));
            };
            // Flow's own ids of the take are kept with the row: the same file can be fetched there again in a bigger
            // size ("Get in 4K"), also after the helper forgot the take
            if let (Some(local), Some(project), Some(media)) = (self.local_id().await, v["flow_project"].as_str(), v["outputs"][at]["media_id"].as_str()) {
                let (core, take, project, media) = (self.core.clone(), task_id.to_string(), project.to_string(), media.to_string());
                let _ = off(move || core.db.write(|db| db.set_flow_ids(local, &take, &project, &media))).await;
                self.helper.changed();
            }
            let limit = if file.kind == OutKind::Video { max.video_bytes } else { max.image_bytes };
            let dest = dest_dir.join(format!("{n}.{}", if file.kind == OutKind::Video { "mp4" } else { "img" }));
            let to = dest.clone();
            let copied = off(move || -> Result<(), ProviderError> {
                let len = std::fs::metadata(&from).map_err(|_| other("the finished file is not in the Google Flow helper's folder"))?.len();
                if limit > 0 && len > limit {
                    return Err(ProviderError::TooLarge { limit });
                }
                std::fs::copy(&from, &to).map_err(|e| other(format!("the finished file could not be copied: {e}")))?;
                Ok(())
            })
            .await?;
            copied?;
            out.push((file.clone(), dest));
        }
        Ok(out)
    }

    async fn balance(&self) -> Result<f64, ProviderError> {
        Err(other("Google Flow has no balance"))
    }
}

/// The path of a reference's full file in this laptop's own store, for the helper; `None` when it is not here.
pub fn ref_file(core: &Core, hash: &str, ext: &str) -> Option<PathBuf> {
    let hash = Hash128::from_hex(hash)?;
    ref_ext(ext)?;
    Some(core.store.ref_path(hash, ext)).filter(|p| p.is_file())
}

impl FlowHelper {
    /// Reads the helper's status now and keeps it (after an action of the person).
    fn refresh(&self) {
        if let Ok(status) = self.call("GET", "/api/status", None) {
            *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
        }
        self.changed();
    }

    /// What a person presses about Google Flow, done by the helper: `resume` (the queue goes on), `pause` (pause
    /// `minutes`, then go on by itself), `wait` (pause until Resume), `show` (bring the Flow window to the front:
    /// only ever on the person's own press), `check` (look again whether Chrome is connected and who is signed in).
    /// Answers the helper's own sentence of what it did.
    pub fn act(&self, action: &str, minutes: Option<u32>) -> Result<String, String> {
        self.start()?;
        let (path, body) = match action {
            "resume" => ("/api/queue/resume", json!({"retry_models": true})),
            "pause" => ("/api/queue/pause", json!({"minutes": minutes.unwrap_or(15).clamp(1, 1440)})),
            "wait" => ("/api/queue/wait", json!({})),
            "show" => ("/api/flow/show", json!({})),
            "check" => ("/api/flow/check", json!({})),
            _ => return Err("That is not something Google Flow can do.".to_string()),
        };
        let answer = self.call("POST", path, Some(&body)).map_err(|e| e.text().to_string());
        self.refresh();
        let v = answer?;
        Ok(v["did"].as_str().unwrap_or("Done.").to_string())
    }

    /// The person's rules for Google Flow's warnings, as the helper keeps them (`GET /api/settings`): `{settings,
    /// limits}`.
    pub fn settings(&self) -> Result<Value, String> {
        self.start()?;
        self.call("GET", "/api/settings", None).map_err(|e| e.text().to_string())
    }

    /// Changes some of those rules (`PUT /api/settings`); answers them all.
    pub fn set_settings(&self, part: &Value) -> Result<Value, String> {
        self.start()?;
        self.call("PUT", "/api/settings", Some(part)).map_err(|e| e.text().to_string())
    }
}

// ---------------------------------------------------------------------------------------------- "Get in 4K"

/// The sizes a finished take can be fetched in from Google Flow, by the helper's names: a picture in `2k` and `4k`
/// (Flow's own upscale), a video in `1080p` and `4k` (when Flow's download menu offers it).
pub const PICTURE_SIZES: [&str; 2] = ["2k", "4k"];
pub const VIDEO_SIZES: [&str; 2] = ["1080p", "4k"];
/// How long the app waits for Google Flow to hand over a bigger file.
const BIGGER_WAIT: Duration = Duration::from_secs(25 * 60);
const NOT_FLOW: &str = "This item was not made with Google Flow, or it was made before Google Flow's own name for it was kept.";

/// The name this laptop's helper knows a take under: its own for a take it made; for a take another laptop made, a
/// name made from Flow's id of the file (the helper takes any name of the shape `t` + hex for a take it never knew,
/// and knows the take from Flow's ids that go with the request).
fn helper_take(item: &takes_client_db::FlowItem) -> String {
    item.take.clone().unwrap_or_else(|| {
        let hex: String = item.media.chars().filter(char::is_ascii_hexdigit).take(32).collect::<String>().to_ascii_lowercase();
        format!("t{hex}")
    })
}

/// A size as people read it and as a file name carries it: `4K`, `2K`, `1080p`.
pub fn size_label(size: &str) -> String {
    if size.ends_with('k') {
        size.to_uppercase()
    } else {
        size.to_string()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The bigger files of a take that are still where they were saved: `(size, file)`.
fn big_files_here(json_text: &str) -> Vec<(String, PathBuf)> {
    let map: serde_json::Map<String, Value> = serde_json::from_str(json_text).unwrap_or_default();
    map.into_iter().filter_map(|(size, path)| Some((size, PathBuf::from(path.as_str()?)))).filter(|(_, p)| p.is_file()).collect()
}

/// Takes the item out of the list of what is being fetched, however the fetch ends.
struct Getting<'a>(&'a FlowHelper, i64);

impl Drop for Getting<'_> {
    fn drop(&mut self) {
        self.0.getting.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
        self.0.changed();
    }
}

impl FlowHelper {
    /// Every finished item that was made with Google Flow (on this laptop, or on another one of the team whose ids
    /// at Flow came with the take), with the sizes of its bigger files that are on this laptop: `{items: [{id,
    /// sizes}]}`. The pages offer "Get in 4K" on these and on no other item.
    pub fn items(&self, core: &Core) -> Result<Value, String> {
        let rows = core.db.read(|db| db.flow_items()).map_err(|e| e.to_string())?;
        let list: Vec<Value> = rows
            .into_iter()
            .map(|(id, big)| {
                let sizes: Vec<String> = if big.is_empty() { Vec::new() } else { big_files_here(&big).into_iter().map(|(s, _)| s).collect() };
                json!({"id": id, "sizes": sizes})
            })
            .collect();
        Ok(json!({"items": list}))
    }

    /// The bigger file of the item in `size`, when it was fetched and is still there.
    pub fn big_file(&self, core: &Core, id: i64, size: &str) -> Result<PathBuf, String> {
        let item = core.db.read(|db| db.flow_item(id)).map_err(|e| e.to_string())?.ok_or_else(|| NOT_FLOW.to_string())?;
        big_files_here(&item.big_files)
            .into_iter()
            .find(|(s, _)| s == size)
            .map(|(_, p)| p)
            .ok_or_else(|| format!("The {} file is not on this computer any more. Get it again.", size_label(size)))
    }

    /// "Get in 4K": fetches the finished take `id` from Google Flow in `size` and saves it beside the original in the
    /// project's folder, as `<the original's name>_4K.<type>`. The original stays as it is. A take another laptop
    /// made has no original here: its bigger file goes into this laptop's own folder of the project, under the name
    /// the original would have. Answers one of
    /// `{state: "done", size, file}` (saved; `file` is the file's name), `{state: "credits", credits, text}` (Flow's
    /// menu shows a price and nothing was spent: ask the person, then call again with `allow_credits`), or
    /// `{state: "limit", text, flow_says}` (Flow's limit for these downloads is reached). Everything else that goes
    /// wrong is `Err` with one plain sentence. The call lasts as long as Google Flow needs (a picture: about a minute).
    pub fn bigger(&self, core: &Core, id: i64, size: &str, allow_credits: bool) -> Result<Value, String> {
        let item = core.db.read(|db| db.flow_item(id)).map_err(|e| e.to_string())?.ok_or_else(|| NOT_FLOW.to_string())?;
        let picture = takes_core::manifest::is_picture_size(item.resolution);
        let sizes = if picture { PICTURE_SIZES } else { VIDEO_SIZES };
        if !sizes.contains(&size) {
            return Err(format!("Google Flow has no {} for a {}.", size_label(size), if picture { "picture" } else { "video" }));
        }
        let label = size_label(size);
        if let Some((_, have)) = big_files_here(&item.big_files).into_iter().find(|(s, _)| s == size) {
            return Ok(json!({"state": "done", "size": size, "file": file_name(&have), "repeat": true}));
        }
        {
            let mut getting = self.getting.lock().unwrap_or_else(|e| e.into_inner());
            if getting.contains_key(&id) {
                return Err("This item is already being fetched from Google Flow. Wait until it is there.".to_string());
            }
            getting.insert(id, size.to_string());
        }
        let _busy = Getting(self, id);
        self.changed();
        self.start()?;
        let take = helper_take(&item);
        let ask = json!({"size": size, "allow_credits": allow_credits, "flow_project": item.project, "media_id": item.media, "kind": if picture { "image" } else { "video" }});
        let mut job = match self.call("POST", &format!("/api/takes/{take}/bigger"), Some(&ask)) {
            Ok(v) => v["bigger"].clone(),
            // an older helper has no such route
            Err(FlowError::Refused { code, .. }) if code == "NO_SUCH_ROUTE" => return Err("This app's Google Flow helper is too old for this. Install Tavio Generator again.".to_string()),
            Err(e) => return Err(e.text().to_string()),
        };
        let since = Instant::now();
        let mut silent = 0;
        while job["state"].as_str() == Some("working") {
            if self.stopped.load(Ordering::SeqCst) {
                return Err("Tavio Generator is closing.".to_string());
            }
            if since.elapsed() > BIGGER_WAIT {
                return Err(format!("Google Flow did not hand over the {label} file in time. Try again later."));
            }
            std::thread::sleep(Duration::from_secs(2));
            match self.call("GET", &format!("/api/takes/{take}"), None) {
                Ok(v) => {
                    silent = 0;
                    job = v["bigger"][size].clone();
                }
                Err(e) => {
                    silent += 1;
                    if silent > 15 || !self.alive() {
                        return Err(format!("{} The {label} file was not fetched.", e.text()));
                    }
                }
            }
        }
        if job["state"].as_str() != Some("done") {
            let e = &job["error"];
            let says = e["flow_says"].as_str().map(str::trim).filter(|s| !s.is_empty());
            return match e["code"].as_str().unwrap_or("") {
                "BIGGER_COSTS_CREDITS" => Ok(json!({"state": "credits", "size": size, "credits": e["credits"], "text": e["text"]})),
                "BIGGER_LIMIT" => Ok(json!({
                    "state": "limit", "size": size, "flow_says": says,
                    "text": format!("Google Flow's limit for {label} downloads is reached. Try again later."),
                })),
                _ => {
                    let text = e["text"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("Google Flow did not hand over the file. Try again.");
                    Err(match says {
                        Some(says) => format!("{text} Google Flow said: \"{says}\""),
                        None => text.to_string(),
                    })
                }
            };
        }
        let from = job["path"].as_str().map(PathBuf::from).filter(|p| p.is_file()).ok_or_else(|| format!("Google Flow's helper no longer has the {label} file. Get it again."))?;
        // beside the original, under its name plus the size; the type is the fetched file's own (a 4K picture of
        // Google Flow is a JPEG whatever the original is)
        let (dir, stem) = match item.file.as_deref().map(Path::new) {
            Some(own) => (own.parent().map(Path::to_path_buf).unwrap_or_default(), own.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
            None => crate::work::take_place(core, &item.project_name, item.created_at, item.short_id.as_deref(), id),
        };
        let ext = from.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).filter(|e| !e.is_empty()).unwrap_or_else(|| if picture { "jpg".to_string() } else { "mp4".to_string() });
        let dest = dir.join(format!("{stem}_{label}.{ext}"));
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::copy(&from, &dest).map(|_| ())).map_err(|e| format!("The {label} file could not be saved: {e}"))?;
        core.db.write(|db| db.set_big_file(id, size, &dest.display().to_string())).map_err(|e| e.to_string())?;
        (self.emit)(Event::Gens(crate::sim::Change { project_id: item.project_id, ids: vec![id], resync: false }));
        Ok(json!({"state": "done", "size": size, "file": file_name(&dest)}))
    }
}
