//! Making on the laptop (`docs/v2/LAPTOP.md`): the worker that used to run on the team server (`server/src/worker.rs`)
//! runs here. It claims the rows this laptop sent (at most `MAX_AT_ONCE` at once), does each step with the provider's
//! adapter built from the claim's route, tells the server every step, and does what the server answers after an
//! error. Every decision stays on the server: the key, the holds and charges, what an error means.
//!
//! The key rules. This laptop never holds an API key. A claim brings a sealed key that only the key guard can open
//! (`guard/README.md`); every request that needs the key goes to the guard, which puts the real key on. The adapter
//! is only ever built with `Auth::Guard`. The sealed key lives in this file's memory only (`Pass`): a fresh one comes
//! with every renewal of the lease, and it is dropped when the row's work ends, when the worker stops (sign-out, exit)
//! and when the lease is lost. It is taken out of any text before the text leaves this file, and no type that holds
//! it has a `Debug` that prints it. Nothing here is written to the local database except where a take's file is and
//! its small picture. Trouble of the guard itself is told to the server as its own kind (`guard`), never as the
//! provider's: the take waits and goes on when the guard is back.
//!
//! The worker runs on a small runtime of its own, so it never holds up a command of the web view or the sync loop.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use chrono::{Datelike, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use takes_core::manifest::{is_picture_size, size_byte};
use takes_core::types::{picture_type_of, ref_ext, Hash128, Hash128Hasher, MediaKind};
use takes_providers::{Auth, FetchMax, Job, JobRef, OutFile, OutKind, Poll, Provider, ProviderError, RefUpload, Sealed, GUARD_EXPIRED};
use tokio::sync::{oneshot, Notify};

use crate::core::Core;
use crate::download::{name_id, safe_folder_name};
use crate::flow::{FlowHelper, FlowTake};
use crate::host::Event;
use crate::poster::{check_poster, mp4_has_audio, picture_poster};
use crate::remote::{Remote, RemoteError};
use crate::sync::rows_events;

/// Rows one laptop works at once.
pub const MAX_AT_ONCE: usize = 4;
/// How often a running job is asked for at the provider, when the server does not say.
const POLL_EVERY: Duration = Duration::from_secs(3);
/// The server hears of a new percent at most this often.
const PROGRESS_EVERY: Duration = Duration::from_secs(5);
/// While this laptop has takes in the making, it asks for work this often even when nothing woke it.
const CLAIM_EVERY: Duration = Duration::from_secs(5);
/// With nothing in the making it still asks now and then (a row that waited for its laptop).
const CLAIM_IDLE: Duration = Duration::from_secs(30);
/// How long the web view has to hand in a video's small picture before the row is given back for a later try.
const POSTER_WAIT: Duration = Duration::from_secs(10 * 60);
/// How long the web view has to hand in a picture's small picture before the app core makes it itself.
const PICTURE_WAIT: Duration = Duration::from_secs(8);
/// The largest result video and picture the laptop fetches (the server's own limits before).
const MAX_VIDEO_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_PICTURE_BYTES: u64 = 50 * 1024 * 1024;

const MISSING_REF: &str = "a reference file of this request is no longer on this computer";
const SUBMIT_CUT: &str = "the app stopped while sending this request; it may or may not have reached the provider";

// The steps an error report names (`WorkErrorBody.step`).
const UPLOAD: &str = "upload";
const SUBMIT: &str = "submit";
const POLL: &str = "poll";
const DOWNLOAD: &str = "download";
const PROCESS: &str = "process";

/// A sealed key as the server handed it out (only the key guard can open it). It is never printed, and its bytes are
/// wiped when it is dropped.
pub struct Secret(Vec<u8>);

impl Secret {
    fn text(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("")
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Secret, D::Error> {
        Ok(Secret(String::deserialize(d)?.into_bytes()))
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        for b in self.0.iter_mut() {
            *b = 0;
        }
        std::hint::black_box(&self.0);
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// The key guard this laptop sends through and the sealed key for a row (the server's `wire::WorkGuard`).
#[derive(Deserialize)]
pub struct GuardRoute {
    pub url: String,
    pub sealed: Secret,
    #[serde(default)]
    pub expires_at: i64,
}

/// Where a row is sent and through which key guard, as the claim says it. There is no key in it. `Debug` shows
/// nothing of it.
#[derive(Deserialize)]
pub struct Route {
    #[serde(default)]
    pub account: String,
    pub provider: String,
    pub base_url: String,
    #[serde(default)]
    pub upload_base: Option<String>,
    pub guard: GuardRoute,
    #[serde(default)]
    pub options: Value,
    #[serde(default)]
    pub local_ok: bool,
    /// How this key's provider wants the row's model written (`Job.spec`).
    #[serde(default)]
    pub spec: Value,
}

impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Route")
    }
}

/// The provider's copy of a reference that is still good.
#[derive(Clone, Deserialize)]
pub struct Upload {
    pub id: String,
    #[serde(default)]
    pub valid_until: Option<i64>,
}

#[derive(Clone, Deserialize)]
pub struct ClaimRef {
    pub role: String,
    pub hash: String,
    /// The file's type (`png`, `mp4`, ...): with the hash it names the file in the laptop's own store.
    #[serde(default)]
    pub ext: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub upload: Option<Upload>,
}

fn two_minutes() -> u64 {
    120
}

/// The most bytes a result may have.
#[derive(Clone, Copy, Default, Deserialize)]
pub struct FetchLimits {
    #[serde(default)]
    pub video_bytes: u64,
    #[serde(default)]
    pub image_bytes: u64,
}

/// A row this laptop may work: the answer of `POST /v1/work/claim` (the server's `wire::Work`). It is read into this
/// type, whose key is a `Secret`, and never into one that could be printed or copied.
#[derive(Deserialize)]
pub struct Claim {
    pub id: String,
    pub lease: String,
    #[serde(default = "two_minutes")]
    pub lease_s: u64,
    pub state: u8,
    #[serde(default)]
    pub attempt: i64,
    pub model: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub params: Map<String, Value>,
    #[serde(default)]
    pub refs: Vec<ClaimRef>,
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub files: Vec<OutFile>,
    /// The most the provider may charge for this request (the open hold), when the server says it.
    #[serde(default)]
    pub max_cost_usd: Option<f64>,
    /// How often the server wants a running task asked about, in seconds (0: it does not say).
    #[serde(default)]
    pub poll_s: f64,
    #[serde(default)]
    pub fetch_max: FetchLimits,
    /// The model makes pictures.
    #[serde(default)]
    pub picture: bool,
    pub route: Route,
}

impl std::fmt::Debug for Claim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Claim({}, state {})", self.id, self.state)
    }
}

/// What the server answers a step: `{"ok": true}`, or what to do next after an error.
#[derive(Default, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub seconds: Option<f64>,
    #[serde(default)]
    pub route: Option<Route>,
    /// After `renew`: a fresh sealed key for the row.
    #[serde(default)]
    pub guard: Option<GuardRoute>,
    /// The state the row has after the decision: where a `wait` goes on from.
    #[serde(default)]
    pub state: Option<u8>,
    /// After `quote` and after a reroute: the most the provider may charge now.
    #[serde(default)]
    pub max_cost_usd: Option<f64>,
    /// After a reroute: the references as the new key's provider holds them.
    #[serde(default)]
    pub refs: Option<Vec<ClaimRef>>,
    /// After `succeeded`: the result files under the kind the row itself says.
    #[serde(default)]
    pub files: Option<Vec<OutFile>>,
    /// After the small picture was stored: its hash, which `finished` names.
    #[serde(default)]
    pub hash: Option<String>,
}

/// A take whose small picture the web view is asked to draw (a video: one frame of it; a picture: the picture,
/// small): the payload of the `poster-wanted` event, and what `posters_wanted` lists.
#[derive(Clone, Debug, Serialize)]
pub struct PosterWanted {
    /// The item's local id.
    pub id: i64,
    /// Its own file, as the `media` scheme names it (`own/<id>.mp4`, or a picture's `own/<id>.jpg`).
    pub file: String,
}

/// What the web view measured and drew.
pub struct PosterMade {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub webp: Vec<u8>,
}

struct PosterAsk {
    file: String,
    tx: Option<oneshot::Sender<Result<PosterMade, String>>>,
}

/// Why a row's work ended before it was finished.
enum Stop {
    /// The row is no longer this claim's (cancelled, or taken back): nothing more is written.
    Lost,
    /// The server does not know the row, or refused in a way that will not change.
    Gone,
    /// The worker is stopping.
    Halt,
}

/// What a step came to.
enum Step {
    /// On to this state.
    Go(u8),
    /// The same step again after a wait.
    Again(Duration),
    /// Another key: start over from the upload of the references.
    Reroute(Box<Route>),
    /// Finished, failed, or given back: this claim is over.
    End,
}

struct Shared {
    core: Arc<Core>,
    remote: Arc<dyn Remote>,
    emit: Arc<dyn Fn(Event) + Send + Sync>,
    /// Wakes the sync loop, so the local rows follow what the server now says.
    pull: Box<dyn Fn() + Send + Sync>,
    kick: Notify,
    stopped: AtomicBool,
    /// The server ids of the rows being worked now.
    active: Mutex<HashSet<String>>,
    /// Videos waiting for the web view's small picture, by local id.
    posters: Mutex<HashMap<i64, PosterAsk>>,
    /// The Google Flow helper of this app: a take the server marks as made with Google Flow goes through it.
    flow: Arc<FlowHelper>,
}

/// The laptop's worker of one signed-in account. Dropping it (or `stop`) ends every row's work where it is and drops
/// every key.
pub struct Worker {
    shared: Arc<Shared>,
    runtime: Mutex<Option<tokio::runtime::Runtime>>,
}

impl Worker {
    /// Starts the worker for the account of `core` (which must have a server). `pull` wakes the account's sync loop.
    pub fn start(core: Arc<Core>, emit: Arc<dyn Fn(Event) + Send + Sync>, pull: Box<dyn Fn() + Send + Sync>, flow: Arc<FlowHelper>) -> Option<Worker> {
        let remote = core.remote.clone()?;
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("takes-work").enable_all().build().ok()?;
        let shared = Arc::new(Shared {
            core,
            remote,
            emit,
            pull,
            kick: Notify::new(),
            stopped: AtomicBool::new(false),
            active: Mutex::new(HashSet::new()),
            posters: Mutex::new(HashMap::new()),
            flow,
        });
        runtime.spawn(claim_loop(shared.clone()));
        Some(Worker { shared, runtime: Mutex::new(Some(runtime)) })
    }

    /// Asks for work now (after a request was sent, when the stream woke the sync loop).
    pub fn kick(&self) {
        self.shared.kick.notify_one();
    }

    /// A handle that only kicks, for the sync loop.
    pub fn kicker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let shared = self.shared.clone();
        Arc::new(move || shared.kick.notify_one())
    }

    /// Ends every row's work where it is. The adapters, and with them the keys, are dropped here.
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        self.shared.kick.notify_one();
        if let Some(rt) = self.runtime.lock().unwrap_or_else(|e| e.into_inner()).take() {
            rt.shutdown_background();
        }
        self.shared.posters.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// How many rows this laptop is working now.
    pub fn busy(&self) -> usize {
        self.shared.active.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// The videos whose small picture the web view should draw now.
    pub fn posters_wanted(&self) -> Vec<PosterWanted> {
        let asks = self.shared.posters.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<PosterWanted> = asks.iter().filter(|(_, a)| a.tx.is_some()).map(|(id, a)| PosterWanted { id: *id, file: a.file.clone() }).collect();
        out.sort_by_key(|w| w.id);
        out
    }

    /// The web view drew the frame of video `id`. A picture nobody waits for (handed in twice) is left alone.
    pub fn poster_made(&self, id: i64, made: PosterMade) -> Result<(), String> {
        check_poster(&made.webp).map_err(|_| "That picture could not be used.".to_string())?;
        self.answer_poster(id, Ok(made));
        Ok(())
    }

    /// The web view could not read the video `id`.
    pub fn poster_failed(&self, id: i64, why: &str) {
        self.answer_poster(id, Err(why.chars().take(300).collect()));
    }

    fn answer_poster(&self, id: i64, answer: Result<PosterMade, String>) {
        let tx = self.shared.posters.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id).and_then(|a| a.tx.take());
        if let Some(tx) = tx {
            let _ = tx.send(answer);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Shared {
    fn halted(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Whether this person has takes in the making that the server knows of.
    fn has_work(&self) -> bool {
        self.core.db.read(|db| db.own_active_count()).unwrap_or(0) > 0
    }
}

/// Runs a blocking call (the server, the local database, a file) off the runtime's own threads.
async fn off<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Stop> {
    tokio::task::spawn_blocking(f).await.map_err(|_| Stop::Halt)
}

/// Claims rows while a slot is free, then sleeps until it is kicked or the tick comes.
async fn claim_loop(shared: Arc<Shared>) {
    loop {
        if shared.halted() {
            return;
        }
        loop {
            if shared.active.lock().unwrap_or_else(|e| e.into_inner()).len() >= MAX_AT_ONCE {
                break;
            }
            let remote = shared.remote.clone();
            // the rows in hand: a row of this device that is leased but not in the list was left by an app that was
            // closed, and is handed out again at once
            let holding: Vec<String> = shared.active.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
            let claimed = match off(move || remote.work_claim(&holding)).await {
                Ok(c) => c,
                Err(_) => return,
            };
            match claimed {
                Ok(Some(claim)) => {
                    // a row this laptop already works is never worked twice (the server would not hand it out again
                    // while its lease runs; this is the second lock)
                    if !shared.active.lock().unwrap_or_else(|e| e.into_inner()).insert(claim.id.clone()) {
                        break;
                    }
                    tokio::spawn(work_row(shared.clone(), claim));
                }
                Ok(None) => break,
                // an ended session is the sync loop's to deal with; no answer: later
                Err(_) => break,
            }
        }
        let tick = if shared.has_work() { CLAIM_EVERY } else { CLAIM_IDLE };
        tokio::select! {
            () = shared.kick.notified() => {}
            () = tokio::time::sleep(tick) => {}
        }
    }
}

/// Frees the row's slot however its work ends (also when the task is dropped with the runtime).
struct Slot {
    shared: Arc<Shared>,
    id: String,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.shared.active.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.id);
        self.shared.kick.notify_one();
        (self.shared.pull)();
    }
}

/// The sealed key a row's requests go to the key guard with. The row's adapter reads it for each request; the row's
/// renew loop puts a fresh one in at every renewal, and a move to another key puts that key's in. `turn` counts the
/// moves: a renewal that was asked before a move must not put the old key's sealed key back after it.
#[derive(Clone)]
struct Pass {
    sealed: Sealed,
    turn: Arc<Mutex<u64>>,
}

impl Pass {
    fn new(first: &Secret) -> Pass {
        Pass { sealed: Sealed::new(first.text()), turn: Arc::new(Mutex::new(0)) }
    }

    fn turn(&self) -> u64 {
        *self.turn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The fresh sealed key of a renewal that was asked at `turn`.
    fn renewed(&self, fresh: &Secret, turn: u64) {
        let now = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        if *now == turn {
            self.sealed.set(fresh.text());
        }
    }

    /// The row moved to another key: that key's sealed key.
    fn moved(&self, fresh: &Secret) {
        let mut now = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        *now += 1;
        self.sealed.set(fresh.text());
    }

    /// `text` without the sealed key in it.
    fn hide(&self, text: &str) -> String {
        self.sealed.hide(text)
    }
}

/// Works one claimed row to its end while renewing the lease; a lost lease drops the work where it is.
async fn work_row(shared: Arc<Shared>, claim: Claim) {
    let _slot = Slot { shared: shared.clone(), id: claim.id.clone() };
    let (id, lease, every) = (claim.id.clone(), claim.lease.clone(), Duration::from_secs((claim.lease_s / 3).max(1)));
    let pass = Pass::new(&claim.route.guard.sealed);
    // made with Google Flow: no key and no key guard; the take goes through this laptop's helper
    let flow = (claim.route.provider == takes_providers::flow::PROVIDER)
        .then(|| Arc::new(FlowTake::new(shared.flow.clone(), shared.core.clone(), &claim.id, &claim.route.options, claim.task_id.as_deref())));
    let work = run_row(&shared, claim, pass.clone(), flow.clone());
    let renew = renew_loop(&shared, &id, &lease, every, pass);
    tokio::pin!(work);
    let lost = tokio::select! {
        biased;
        lost = &mut work => lost,
        () = renew => true,
    };
    // the row is no longer this laptop's (Cancel in the app, or the server ended it): it is canceled in the helper
    // too, so Google Flow does not go on making what nobody waits for. Not when the app is only closing: the take
    // stays with the helper and is picked up at the next start.
    if let (true, false, Some(flow)) = (lost, shared.halted(), flow) {
        flow.cancel().await;
    }
}

/// Renews the lease every third of its length; each renewal brings a fresh sealed key, which takes the place of the
/// one the row has. Returns when the row is no longer this claim's.
async fn renew_loop(shared: &Arc<Shared>, id: &str, lease: &str, every: Duration, pass: Pass) {
    loop {
        tokio::time::sleep(every).await;
        let (remote, id, lease) = (shared.remote.clone(), id.to_string(), lease.to_string());
        let turn = pass.turn();
        match off(move || remote.work_tell(&id, &lease, "renew", &json!({}))).await {
            Ok(Ok(a)) if matches!(a.next.as_deref(), Some("failed" | "drop")) => return,
            Ok(Ok(a)) => {
                if let Some(fresh) = a.guard {
                    pass.renewed(&fresh.sealed, turn);
                }
            }
            Ok(Err(RemoteError::Api { .. })) => return,
            // no answer: the next tick tries again (the server keeps the row for this laptop either way)
            Ok(Err(_)) => {}
            Err(_) => return,
        }
    }
}

/// One row's work, with what it holds in memory only.
struct Row {
    id: String,
    lease: String,
    state: u8,
    model: String,
    mode: String,
    prompt: String,
    params: Map<String, Value>,
    refs: Vec<ClaimRef>,
    task_id: Option<String>,
    files: Vec<OutFile>,
    max_cost_usd: Option<f64>,
    poll_every: Duration,
    fetch_max: FetchMax,
    told_progress: Option<Instant>,
    provider: Arc<dyn Provider>,
    pass: Pass,
    /// The model makes pictures (the server says so).
    picture: bool,
    /// How the key's provider wants the model written (`Job.spec`); it changes with the key.
    spec: Value,
    /// The take is made with Google Flow: its references go to the helper as files of this computer.
    flow: bool,
}

/// The adapter of a route: it sends through the route's key guard with the row's sealed key, and has no key. The
/// error never carries the sealed key.
fn adapter(route: &Route, pass: &Pass) -> Result<Arc<dyn Provider>, String> {
    let mut options = if route.options.is_object() { route.options.clone() } else { json!({}) };
    if let (Some(base), Some(map)) = (&route.upload_base, options.as_object_mut()) {
        map.entry("upload_base").or_insert_with(|| Value::String(base.clone()));
    }
    let auth = Auth::Guard { url: route.guard.url.clone(), sealed: pass.sealed.clone() };
    takes_providers::build_with(&route.provider, &route.base_url, auth, &options, route.local_ok).map_err(|e| pass.hide(&e))
}

/// The sealed key ran out before its renewal came (`guard_expired`): the lease is renewed at once, which brings a
/// fresh one. `true` when it did.
async fn renew_now(shared: &Arc<Shared>, row: &Row) -> Result<bool, Stop> {
    let turn = row.pass.turn();
    let a = tell(shared, &row.id, &row.lease, "renew", json!({})).await?;
    Ok(match a.guard {
        Some(fresh) => {
            row.pass.renewed(&fresh.sealed, turn);
            true
        }
        None => false,
    })
}

/// One call to the provider through the key guard. When the guard says the sealed key has run out, the lease is
/// renewed at once and the call is made once more, with the fresh one.
macro_rules! through_guard {
    ($shared:expr, $row:expr, $call:expr) => {{
        let mut answer = $call.await;
        if matches!(&answer, Err(ProviderError::Guard { code, .. }) if code == GUARD_EXPIRED) && renew_now($shared, $row).await? {
            answer = $call.await;
        }
        answer
    }};
}

/// Works the row; `true` when it ended because the row is no longer this claim's.
async fn run_row(shared: &Arc<Shared>, claim: Claim, pass: Pass, flow: Option<Arc<FlowTake>>) -> bool {
    let Claim { id, lease, state, model, mode, prompt, params, refs, task_id, files, max_cost_usd, poll_s, fetch_max, route, picture, .. } = claim;
    let spec = route.spec.clone();
    let made_with_flow = flow.is_some();
    let built: Result<Arc<dyn Provider>, String> = match flow {
        Some(take) => Ok(take),
        None => adapter(&route, &pass),
    };
    let provider = match built {
        Ok(p) => p,
        Err(why) => {
            // nothing was done here: the server decides (another key, or later)
            let body = json!({ "step": step_of(state), "kind": "other", "message": format!("the provider account could not be opened: {why}") });
            let _ = tell(shared, &id, &lease, "error", body).await;
            return false;
        }
    };
    let poll_every = if poll_s.is_finite() && poll_s >= 0.5 { Duration::from_secs_f64(poll_s.min(60.0)) } else { POLL_EVERY };
    let fetch_max = FetchMax {
        video_bytes: if fetch_max.video_bytes > 0 { fetch_max.video_bytes } else { MAX_VIDEO_BYTES },
        image_bytes: if fetch_max.image_bytes > 0 { fetch_max.image_bytes } else { MAX_PICTURE_BYTES },
    };
    let mut row = Row {
        id,
        lease,
        state,
        model,
        mode,
        prompt,
        params,
        refs,
        task_id,
        files,
        max_cost_usd,
        poll_every,
        fetch_max,
        told_progress: None,
        provider,
        pass,
        picture,
        spec,
        flow: made_with_flow,
    };
    loop {
        if shared.halted() {
            return false;
        }
        let step = match row.state {
            0 | 5 => submit(shared, &mut row).await,
            1 => poll(shared, &mut row).await,
            6 => download(shared, &mut row).await,
            7 => process(shared, &mut row).await,
            // finished, failed or cancelled: nothing is left to do
            _ => return false,
        };
        match step {
            Ok(Step::Go(state)) => {
                row.state = state;
                // a slot may be free for the next request meanwhile, and the local rows follow
                (shared.pull)();
            }
            Ok(Step::Again(wait)) => tokio::time::sleep(wait).await,
            Ok(Step::Reroute(route)) => {
                // the other key's sealed key takes the place of the old one, which is dropped here with its adapter
                row.pass.moved(&route.guard.sealed);
                match adapter(&route, &row.pass) {
                    Ok(p) => {
                        row.provider = p;
                        row.spec = route.spec.clone();
                        row.state = 0;
                        row.task_id = None;
                        row.files.clear();
                    }
                    Err(why) => {
                        let body = json!({ "step": UPLOAD, "kind": "other", "message": format!("the provider account could not be opened: {why}") });
                        let _ = tell(shared, &row.id, &row.lease, "error", body).await;
                        return false;
                    }
                }
            }
            Err(Stop::Lost) => return true,
            Ok(Step::End) | Err(_) => return false,
        }
    }
}

/// The step an error report names for a row in `state`.
fn step_of(state: u8) -> &'static str {
    match state {
        1 => POLL,
        6 => DOWNLOAD,
        7 => PROCESS,
        _ => UPLOAD,
    }
}

/// One write to the server. No answer (offline, a server fault) is tried again, 1, 2, 4 ... 30 s apart, until it
/// lands: the step was done and the server must hear of it (the lease loop ends the row when it is lost meanwhile).
async fn tell(shared: &Arc<Shared>, id: &str, lease: &str, step: &'static str, body: Value) -> Result<Answer, Stop> {
    let mut wait = Duration::from_secs(1);
    loop {
        if shared.halted() {
            return Err(Stop::Halt);
        }
        let (remote, id2, lease2, body2) = (shared.remote.clone(), id.to_string(), lease.to_string(), body.clone());
        match off(move || remote.work_tell(&id2, &lease2, step, &body2)).await? {
            Ok(a) => return Ok(a),
            // the write does not fit where the row is (an answer was lost and the step was done already, or the row
            // moved on): go on from the state the server names
            Err(RemoteError::Api { status: 409, code, extra, .. }) if code == "wrong_step" => {
                let state = extra.get("state").and_then(Value::as_u64).and_then(|s| u8::try_from(s).ok());
                return Ok(Answer { next: Some("wait".into()), seconds: Some(0.0), state, ..Answer::default() });
            }
            Err(RemoteError::Api { status: 409, .. }) => return Err(Stop::Lost),
            Err(RemoteError::Api { .. }) | Err(RemoteError::Unauthorized) => return Err(Stop::Gone),
            Err(RemoteError::Offline(_) | RemoteError::Server(_)) => {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(30));
            }
        }
    }
}

/// What the server decided after an error report (or any answer that carries a decision).
fn decided(a: Answer, row: &mut Row) -> Step {
    if let Some(state) = a.state {
        row.state = state;
    }
    if let Some(usd) = a.max_cost_usd {
        row.max_cost_usd = Some(usd);
    }
    match a.next.as_deref() {
        Some("wait") => Step::Again(Duration::from_secs_f64(a.seconds.filter(|s| s.is_finite() && *s >= 0.0).unwrap_or(5.0).min(3600.0))),
        Some("reroute") => match a.route {
            Some(route) => {
                // the references as the new key's provider holds them (none, unless the server says so)
                match a.refs {
                    Some(refs) => row.refs = refs,
                    None => row.refs.iter_mut().for_each(|r| r.upload = None),
                }
                Step::Reroute(Box::new(route))
            }
            None => Step::End,
        },
        Some("failed" | "drop") => Step::End,
        // an answer without a decision: the step is simply tried again shortly
        _ => Step::Again(Duration::from_secs(5)),
    }
}

/// The body of an error report: what the provider said, in the fields of `ProviderError` and `Failure`, or the key
/// guard's own trouble as its own kind (`guard`). The sealed key is taken out of every text.
fn error_body(row: &Row, step: &str, e: &ProviderError) -> Value {
    let hide = |text: &str| row.pass.hide(text);
    let mut body = match e {
        ProviderError::Busy { retry_after } => json!({ "kind": "busy", "retry_after_s": retry_after.map(|d| d.as_secs_f64()) }),
        ProviderError::Refused(f) => json!({ "kind": "refused", "code": f.code, "reason": f.reason, "message": hide(&f.detail) }),
        ProviderError::Invalid(m) => json!({ "kind": "invalid", "message": hide(m) }),
        ProviderError::Auth => json!({ "kind": "auth" }),
        ProviderError::Network(m) => json!({ "kind": "network", "message": hide(m) }),
        ProviderError::Http { status, message } => json!({ "kind": "http", "status": status, "message": hide(message) }),
        ProviderError::Other(m) => json!({ "kind": "other", "message": hide(m) }),
        ProviderError::NoCredit => json!({ "kind": "no_credit" }),
        ProviderError::TooLarge { limit } => json!({ "kind": "too_large", "limit": limit }),
        ProviderError::BadUrl(m) => json!({ "kind": "bad_url", "message": hide(m) }),
        ProviderError::OverCeiling => json!({ "kind": "over_ceiling" }),
        // not the provider's failure: the server lets the take wait for the guard and blames no key
        ProviderError::Guard { code, sent, message } => json!({ "kind": "guard", "code": code, "sent": sent, "message": hide(message) }),
    };
    body["step"] = json!(step);
    body
}

/// Reports a provider error and does what the server answers.
async fn report(shared: &Arc<Shared>, row: &mut Row, step: &str, e: &ProviderError) -> Result<Step, Stop> {
    let a = tell(shared, &row.id, &row.lease, "error", error_body(row, step, e)).await?;
    Ok(decided(a, row))
}

/// Reports something that went wrong on this laptop: `local` (its disk, a folder, a file it cannot read) or
/// `unreadable` (the result is empty or no video or picture).
async fn report_local(shared: &Arc<Shared>, row: &mut Row, step: &str, kind: &str, message: &str) -> Result<Step, Stop> {
    let body = json!({ "step": step, "kind": kind, "message": row.pass.hide(message) });
    let a = tell(shared, &row.id, &row.lease, "error", body).await?;
    Ok(decided(a, row))
}

/// Unix seconds.
fn unix(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Sends each reference the provider does not hold yet, asks the provider's price where it gives one, and submits
/// (the idempotency key is the generation's id). A row claimed submitting is sent again only under a provider that
/// takes the same key twice as one request.
async fn submit(shared: &Arc<Shared>, row: &mut Row) -> Result<Step, Stop> {
    let first = row.state == 0;
    if !first && !row.provider.idempotent_submit() {
        // the server does not hand such a row out; should one come, it is never sent again from here
        return report_local(shared, row, SUBMIT, "other", SUBMIT_CUT).await;
    }
    let mut refs = Vec::with_capacity(row.refs.len());
    for i in 0..row.refs.len() {
        let r = row.refs[i].clone();
        if let Some(up) = &r.upload {
            refs.push(JobRef { role: r.role, url: up.id.clone() });
            continue;
        }
        // the full file is in this laptop's own store, named by its hash and type
        let path = match Hash128::from_hex(&r.hash) {
            Some(hash) if ref_ext(&r.ext).is_some() => shared.core.store.ref_path(hash, &r.ext),
            _ => return report_local(shared, row, UPLOAD, "local", MISSING_REF).await,
        };
        if !path.is_file() {
            return report_local(shared, row, UPLOAD, "local", MISSING_REF).await;
        }
        if row.flow {
            // Google Flow's helper takes the file itself, from this computer: nothing is sent anywhere here, and
            // the server is told no address
            refs.push(JobRef { role: r.role, url: path.display().to_string() });
            continue;
        }
        let filename = format!("{}.{}", r.hash, r.ext);
        let content_type = ref_ext(&r.ext).map_or("application/octet-stream", |(_, t)| t);
        let upload = RefUpload { path: &path, filename: &filename, content_type, bytes: r.bytes };
        match through_guard!(shared, row, row.provider.upload_reference(&upload)) {
            Ok(up) => {
                let valid_until = up.expires_at.map(unix);
                tell(shared, &row.id, &row.lease, "uploaded", json!({ "hash": r.hash, "upload": { "id": up.url, "valid_until": valid_until } })).await?;
                // kept for this claim: a later try of the step does not send the file again
                row.refs[i].upload = Some(Upload { id: up.url.clone(), valid_until });
                refs.push(JobRef { role: r.role, url: up.url });
            }
            Err(e) => return report(shared, row, UPLOAD, &e).await,
        }
    }
    let mut job = Job { model: row.model.clone(), mode: row.mode.clone(), prompt: row.prompt.clone(), params: row.params.clone(), refs, max_cost_usd: None, spec: row.spec.clone() };
    // just before a first create the server is told the provider's own price for this very request (none when it
    // gives none): it raises the hold to it, or answers that the request may not be made. From its answer on, the row
    // counts as being sent. A row claimed submitting keeps the hold it has: its resend carries the same body.
    if first {
        let quote = match through_guard!(shared, row, row.provider.estimate(&job)) {
            Ok(q) => Some(q).filter(|q| q.is_finite() && *q >= 0.0),
            // the key guard is in the way: nothing is sent without the provider's price, the take waits for the guard
            Err(e @ ProviderError::Guard { .. }) => return report(shared, row, UPLOAD, &e).await,
            Err(_) => None,
        };
        let a = tell(shared, &row.id, &row.lease, "quote", json!({ "usd": quote })).await?;
        if a.next.is_some() {
            return Ok(decided(a, row));
        }
        if let Some(usd) = a.max_cost_usd {
            row.max_cost_usd = Some(usd);
        }
        row.state = 5;
    }
    job.max_cost_usd = row.max_cost_usd;
    match through_guard!(shared, row, row.provider.submit(&job, &row.id)) {
        Ok(task_id) => {
            // the task id is the only way back to a job the provider may charge for
            let a = tell(shared, &row.id, &row.lease, "task", json!({ "task_id": task_id })).await?;
            row.task_id = Some(task_id);
            if a.next.is_some() {
                return Ok(decided(a, row));
            }
            Ok(Step::Go(1))
        }
        Err(e) => report(shared, row, SUBMIT, &e).await,
    }
}

/// The result files under the kind the row itself says: a picture row's results are pictures and a video row's are
/// videos. What the adapter read from the provider's answer is only a hint. A last frame stays a last frame.
fn results_of(picture: bool, params: &Map<String, Value>, mut files: Vec<OutFile>) -> Vec<OutFile> {
    // a server from before the list of models says nothing: then the size's name tells
    let picture = picture || params.get("resolution").and_then(Value::as_str).and_then(size_byte).is_some_and(is_picture_size);
    let kind = if picture { OutKind::Image } else { OutKind::Video };
    for f in files.iter_mut().filter(|f| f.kind.is_result()) {
        f.kind = kind;
    }
    files
}

/// Asks the provider how the job is doing.
async fn poll(shared: &Arc<Shared>, row: &mut Row) -> Result<Step, Stop> {
    let Some(task_id) = row.task_id.clone() else {
        return report_local(shared, row, POLL, "other", "running without a provider task id").await;
    };
    match through_guard!(shared, row, row.provider.poll(&task_id)) {
        Ok(Poll::Succeeded { files, cost_usd }) => {
            let files = results_of(row.picture, &row.params, files);
            let a = tell(shared, &row.id, &row.lease, "succeeded", json!({ "files": files, "cost_usd": cost_usd })).await?;
            if a.next.is_some() {
                return Ok(decided(a, row));
            }
            // the server answers the files under the kind the row itself says
            row.files = a.files.unwrap_or(files);
            Ok(Step::Go(6))
        }
        Ok(Poll::Failed(f)) => {
            let body = json!({ "step": POLL, "kind": "failed", "code": f.code, "reason": f.reason, "message": row.pass.hide(&f.detail) });
            let a = tell(shared, &row.id, &row.lease, "error", body).await?;
            Ok(decided(a, row))
        }
        Ok(Poll::Queued) => match say_progress(shared, row, None, true).await? {
            Some(step) => Ok(step),
            None => Ok(Step::Again(row.poll_every)),
        },
        Ok(Poll::Running { progress }) => match say_progress(shared, row, progress, false).await? {
            Some(step) => Ok(step),
            None => Ok(Step::Again(row.poll_every)),
        },
        Err(e) => report(shared, row, POLL, &e).await,
    }
}

/// Tells the server how the provider's task is doing, at most every `PROGRESS_EVERY`: the provider's own percent
/// (none when it gives none; the server then counts by the time), or that the provider has not started. The server
/// keeps the time-out, so it may answer with a decision (`Some`).
async fn say_progress(shared: &Arc<Shared>, row: &mut Row, percent: Option<u8>, queued: bool) -> Result<Option<Step>, Stop> {
    if row.told_progress.is_some_and(|t| t.elapsed() < PROGRESS_EVERY) {
        return Ok(None);
    }
    let a = tell(shared, &row.id, &row.lease, "progress", json!({ "percent": percent, "queued": queued })).await?;
    row.told_progress = Some(Instant::now());
    Ok(a.next.is_some().then(|| decided(a, row)))
}

/// Where a take's files go and what they are called: `<files folder>\<app name>\<project>\<date>_<time>_<short id>`
/// (the folder and the name Download uses), in this computer's local time.
pub(crate) fn take_place(core: &Core, project: &str, created_at: i64, short_id: Option<&str>, local_id: i64) -> (PathBuf, String) {
    let dir = core.downloads.join(safe_folder_name(&core.app_name)).join(safe_folder_name(project));
    let at = chrono::Local.timestamp_opt(created_at, 0).single().unwrap_or_else(chrono::Local::now);
    let stem = format!("{:04}-{:02}-{:02}_{:02}{:02}_{}", at.year(), at.month(), at.day(), at.hour(), at.minute(), name_id(short_id, local_id));
    (dir, stem)
}

/// A work folder inside the project's folder (the same disk, so the last move is a rename), removed when dropped.
struct WorkDir(PathBuf);

impl WorkDir {
    fn fresh(path: PathBuf) -> std::io::Result<WorkDir> {
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        Ok(WorkDir(path))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The length of the file at `path`; 0 when it is not there.
fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

/// The end of the name a result has in the project's folder until it was checked (`<name>.mp4.part`): the app's own
/// temporary file, not a take yet. Only a result that could be read gets its real name; one that cannot be read is
/// taken away again, so nothing unreadable stays in the project's folder.
const PART: &str = ".part";

/// A result's real name: `path` without `.part` at its end. `None` when it has none (it was checked already).
fn real_name(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?.strip_suffix(PART)?;
    Some(path.with_file_name(name))
}

/// The files of the take `stem` in `dir` that still have their temporary names: the result itself
/// (`<stem>.<type>.part`) and what was kept beside it (`<stem>_2.mp4.part`, `<stem>_last.jpg.part`).
fn parts_of(dir: &Path, stem: &str) -> Vec<PathBuf> {
    let (own, beside) = (format!("{stem}."), format!("{stem}_"));
    let named = |p: &PathBuf| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(PART) && (n.starts_with(&own) || n.starts_with(&beside)));
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(named).collect()
}

/// The folder and the name (without its type) of a take whose result is, or will be, the file `real`.
fn place_of(real: &Path) -> (PathBuf, String) {
    (real.parent().map(Path::to_path_buf).unwrap_or_default(), real.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
}

/// The result could be read: it and what was kept beside it get their real names (`real` is the result's), the row is
/// marked downloaded with that file, and the open gallery is told. `Err`: a file could not be renamed.
async fn accept_parts(shared: &Arc<Shared>, take: &takes_client_db::OwnTake, real: PathBuf) -> Result<Result<PathBuf, String>, Stop> {
    let (core, local_id, to) = (shared.core.clone(), take.id, real.clone());
    let done = off(move || -> Result<(), String> {
        let (dir, stem) = place_of(&to);
        for part in parts_of(&dir, &stem) {
            if let Some(name) = real_name(&part) {
                std::fs::rename(&part, name).map_err(|e| e.to_string())?;
            }
        }
        core.db.write(|db| db.set_downloaded(local_id, &to.display().to_string())).map_err(|e| e.to_string())
    })
    .await?;
    (shared.emit)(Event::Gens(crate::sim::Change { project_id: take.project_id, ids: vec![take.id], resync: false }));
    Ok(done.map(|()| real))
}

/// The result could not be read. While it still has its temporary name (`file` ends in `.part`) it is the app's own
/// temporary file and not a take: it is taken out of the project's folder, with what was kept beside it, and the row
/// no longer names a file. A file that already has its real name is left where it is.
async fn discard_parts(shared: &Arc<Shared>, take: &takes_client_db::OwnTake, file: &Path) -> Result<(), Stop> {
    let Some(real) = real_name(file) else { return Ok(()) };
    let (core, local_id) = (shared.core.clone(), take.id);
    off(move || {
        let (dir, stem) = place_of(&real);
        for part in parts_of(&dir, &stem) {
            let _ = std::fs::remove_file(part);
        }
        let _ = core.db.write(|db| db.clear_downloaded(local_id));
    })
    .await?;
    (shared.emit)(Event::Gens(crate::sim::Change { project_id: take.project_id, ids: vec![take.id], resync: false }));
    Ok(())
}

/// The local row of this generation. It is there once the sync loop recorded the server's answer to the request; a
/// claim can come a moment before that, so this waits a little for it.
async fn local_take(shared: &Arc<Shared>, id: &str) -> Result<Option<takes_client_db::OwnTake>, Stop> {
    for _ in 0..40 {
        let (core, sid) = (shared.core.clone(), id.to_string());
        if let Some(take) = off(move || core.db.read(|db| db.take_by_server_id(&sid)).ok().flatten()).await? {
            return Ok(Some(take));
        }
        (shared.pull)();
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(None)
}

/// Fetches the result straight into the project's folder (under its temporary name, `.part` at the end, until
/// `process` has checked it), notes that path on the local row at once, and tells the server.
async fn download(shared: &Arc<Shared>, row: &mut Row) -> Result<Step, Stop> {
    let Some(take) = local_take(shared, &row.id).await? else {
        // this laptop has no row of it: given back, a later claim finds the row
        return Ok(Step::End);
    };
    // the file is already there (the app closed between the download and telling the server)
    if take.file.as_deref().is_some_and(|f| file_len(Path::new(f)) > 0) {
        return downloaded(shared, row).await;
    }
    if let Some(step) = fetch_result(shared, row, &take, DOWNLOAD).await? {
        return Ok(step);
    }
    downloaded(shared, row).await
}

/// Fetches the provider's result files into the project's folder (under their temporary names: `keep_files`) and
/// notes the path on the local row.
/// `None`: the file is there. `Some`: it could not be fetched, the server was told (as an error of `step`) and this
/// is what it decided.
async fn fetch_result(shared: &Arc<Shared>, row: &mut Row, take: &takes_client_db::OwnTake, step: &'static str) -> Result<Option<Step>, Stop> {
    let (Some(task_id), true) = (row.task_id.clone(), row.files.iter().any(|f| f.kind.is_result())) else {
        return report_local(shared, row, step, "unreadable", "no result file was saved").await.map(Some);
    };
    let (dir, stem) = take_place(&shared.core, &take.project_name, take.created_at, take.short_id.as_deref(), take.id);
    let work = match WorkDir::fresh(dir.join(format!(".making-{stem}"))) {
        Ok(w) => w,
        Err(e) => return report_local(shared, row, step, "local", &format!("could not make the project's folder: {e}")).await.map(Some),
    };
    let fetched = match through_guard!(shared, row, row.provider.fetch_outputs(&task_id, &row.files, &work.0, &row.fetch_max)) {
        Ok(f) => f,
        Err(e) => return report(shared, row, step, &e).await.map(Some),
    };
    let kept = off(move || keep_files(&dir, &stem, fetched)).await?;
    drop(work);
    let saved = match kept {
        Ok(saved) => saved,
        Err(Kept::Unreadable(why)) => return report_local(shared, row, step, "unreadable", &why).await.map(Some),
        Err(Kept::Local(why)) => return report_local(shared, row, step, "local", &why).await.map(Some),
    };
    let (core, local_id, path) = (shared.core.clone(), take.id, saved.display().to_string());
    // not marked downloaded yet: the file is not checked, and nothing shows or plays it until it is
    let marked = off(move || core.db.write(|db| db.set_unchecked(local_id, &path))).await?;
    if let Err(e) = marked {
        return report_local(shared, row, step, "local", &format!("could not record the file: {e}")).await.map(Some);
    }
    (shared.emit)(Event::Gens(crate::sim::Change { project_id: take.project_id, ids: vec![take.id], resync: false }));
    Ok(None)
}

/// The result is in the project's folder: the server hears of it, and the row goes on to its small picture.
async fn downloaded(shared: &Arc<Shared>, row: &mut Row) -> Result<Step, Stop> {
    let a = tell(shared, &row.id, &row.lease, "downloaded", json!({})).await?;
    if a.next.is_some() {
        return Ok(decided(a, row));
    }
    Ok(Step::Go(7))
}

enum Kept {
    /// The provider's result is no usable file.
    Unreadable(String),
    /// This computer could not keep it.
    Local(String),
}

/// Moves the fetched files into the project's folder under their names with `.part` at the end (they are not checked
/// yet: `process` gives them their real names once the result could be read): the first result as `<stem>.mp4.part`
/// (a picture under the type its first bytes say), every other non-empty video as `<stem>_<n>.mp4.part`, a last frame
/// as `<stem>_last.jpg.part`. Returns the first.
fn keep_files(dir: &Path, stem: &str, files: Vec<(OutFile, PathBuf)>) -> Result<PathBuf, Kept> {
    let local = |e: std::io::Error| Kept::Local(format!("could not keep the result in the project's folder: {e}"));
    let mut first: Option<PathBuf> = None;
    let (mut results, mut frames) = (0usize, 0usize);
    for (out, path) in files {
        match out.kind {
            OutKind::Video | OutKind::Image => {
                let n = results;
                results += 1;
                if file_len(&path) == 0 {
                    if n == 0 {
                        return Err(Kept::Unreadable("the provider's result file is empty".to_string()));
                    }
                    continue;
                }
                let ext = match out.kind {
                    OutKind::Image => match picture_type_of(&path) {
                        Some((ext, _)) => ext,
                        None if n == 0 => return Err(Kept::Unreadable("the provider's result is not a PNG, JPEG or WebP picture".to_string())),
                        None => continue,
                    },
                    _ => "mp4",
                };
                let dest = if n == 0 { dir.join(format!("{stem}.{ext}{PART}")) } else { dir.join(format!("{stem}_{}.{ext}{PART}", n + 1)) };
                std::fs::rename(&path, &dest).map_err(local)?;
                if n == 0 {
                    first = Some(dest);
                }
            }
            OutKind::LastFrame => {
                let n = frames;
                frames += 1;
                if file_len(&path) > 0 && picture_type_of(&path).is_some_and(|(ext, _)| ext == "jpg") {
                    let name = if n == 0 { format!("{stem}_last.jpg{PART}") } else { format!("{stem}_last{}.jpg{PART}", n + 1) };
                    let _ = std::fs::rename(&path, dir.join(name));
                }
            }
        }
    }
    first.ok_or_else(|| Kept::Unreadable("the provider gave no result file".to_string()))
}

/// Drops a video's entry in the list of small pictures the web view is asked for, however the wait ends.
struct PosterSeat<'a> {
    shared: &'a Arc<Shared>,
    id: i64,
}

impl Drop for PosterSeat<'_> {
    fn drop(&mut self) {
        self.shared.posters.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.id);
    }
}

/// What asking the web view for a small picture came to.
enum Asked {
    Made(PosterMade),
    /// The web view could not read the file; its words.
    Unreadable(String),
    /// No window answered in time.
    Nobody,
}

/// Asks the web view to draw the small picture of the item's own file (`poster-wanted`, and the list
/// `posters_wanted`) and waits for it at most `wait`.
async fn ask_web_view(shared: &Arc<Shared>, id: i64, own: String, wait: Duration) -> Asked {
    let (tx, rx) = oneshot::channel();
    shared.posters.lock().unwrap_or_else(|e| e.into_inner()).insert(id, PosterAsk { file: own.clone(), tx: Some(tx) });
    let _seat = PosterSeat { shared, id };
    (shared.emit)(Event::PosterWanted(PosterWanted { id, file: own }));
    match tokio::time::timeout(wait, rx).await {
        Ok(Ok(Ok(made))) => Asked::Made(made),
        Ok(Ok(Err(why))) => Asked::Unreadable(why),
        Ok(Err(_)) | Err(_) => Asked::Nobody,
    }
}

/// The facts of a finished take's file and its small picture.
struct Facts {
    width: u32,
    height: u32,
    duration_ms: u32,
    has_audio: bool,
    poster: Vec<u8>,
}

/// Makes the small picture and reads the facts, keeps the small picture in the laptop's store, sends it, and finishes
/// the row. A picture's is made here; a video's frame comes from the web view.
async fn process(shared: &Arc<Shared>, row: &mut Row) -> Result<Step, Stop> {
    let Some(take) = local_take(shared, &row.id).await? else {
        return Ok(Step::End);
    };
    let Some(mut file) = take.file.as_deref().map(PathBuf::from).filter(|f| f.is_file()) else {
        // the file is not on this laptop (moved, or this is a row the download never wrote here): fetch it again when
        // the provider's answer is still known, else the server decides
        if row.task_id.is_some() && row.files.iter().any(|f| f.kind.is_result()) {
            return match fetch_result(shared, row, &take, PROCESS).await? {
                // it is back: this step runs again and finds it
                None => Ok(Step::Again(Duration::ZERO)),
                Some(step) => Ok(step),
            };
        }
        return report_local(shared, row, PROCESS, "local", "the downloaded result is not on this computer").await;
    };
    // a result that was not checked yet still has `.part` at the end of its name
    let real = real_name(&file);
    let ext = real.as_ref().unwrap_or(&file).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let bytes = file_len(&file);
    let facts = if ext == "mp4" {
        let made = match ask_web_view(shared, take.id, format!("own/{}.mp4", take.id), POSTER_WAIT).await {
            Asked::Made(made) => made,
            Asked::Unreadable(why) => {
                discard_parts(shared, &take, &file).await?;
                return report_local(shared, row, PROCESS, "unreadable", &why).await;
            }
            // no window drew it in time: the row is given back and finished at a later claim (the next start)
            Asked::Nobody => return Ok(Step::End),
        };
        let asked = row.params.get("sound").and_then(Value::as_bool).unwrap_or(false);
        let at = file.clone();
        let has_audio = off(move || mp4_has_audio(&at)).await?.unwrap_or(asked);
        Facts { width: made.width, height: made.height, duration_ms: made.duration_ms, has_audio, poster: made.webp }
    } else {
        // A picture's small picture. The app core can make it by itself, but only without loss (the `image` crate's
        // WebP), which for a photograph comes out larger than the photograph. So the web view is asked first: it
        // draws the same picture small and compressed (some 20 KB). When no window answers within a few seconds, or
        // it cannot read the file, the app core makes it itself: a picture never waits for a window.
        let drawn = match ask_web_view(shared, take.id, format!("own/{}.{ext}", take.id), PICTURE_WAIT).await {
            Asked::Made(made) if made.width > 0 && made.height > 0 => Some(made),
            _ => None,
        };
        match drawn {
            Some(made) => Facts { width: made.width, height: made.height, duration_ms: 0, has_audio: false, poster: made.webp },
            None => {
                let at = file.clone();
                match off(move || picture_poster(&at)).await? {
                    Ok(p) => Facts { width: p.width, height: p.height, duration_ms: 0, has_audio: false, poster: p.poster },
                    Err(why) => {
                        discard_parts(shared, &take, &file).await?;
                        return report_local(shared, row, PROCESS, "unreadable", &why).await;
                    }
                }
            }
        }
    };
    // the result could be read: it gets its real name now, and with it what was kept beside it
    if let Some(real) = real {
        file = match accept_parts(shared, &take, real).await? {
            Ok(real) => real,
            Err(why) => return report_local(shared, row, PROCESS, "local", &format!("could not give the result its name in the project's folder: {why}")).await,
        };
    }
    // the small picture goes into the laptop's own store first: the tile shows it without asking the server
    let (core, poster, local_id) = (shared.core.clone(), facts.poster.clone(), take.id);
    let stored = off(move || -> Result<(Hash128, Vec<u8>, Option<i64>), String> {
        let hash = core.store.put_bytes(MediaKind::Poster, &poster).map_err(|e| e.to_string())?;
        let thumbhash = takes_media::thumbhash_of(&core.store.path(MediaKind::Poster, hash)).unwrap_or_default();
        let project = core.db.write(|db| db.set_own_poster(local_id, hash, (!thumbhash.is_empty()).then_some(thumbhash.as_slice()))).map_err(|e| e.to_string())?;
        Ok((hash, thumbhash, project))
    })
    .await?;
    let (hash, thumbhash, project) = match stored {
        Ok(s) => s,
        Err(why) => return report_local(shared, row, PROCESS, "local", &format!("could not keep the small picture: {why}")).await,
    };
    if let Some(project_id) = project {
        for e in rows_events(&[(project_id, take.id)]) {
            (shared.emit)(e);
        }
    }
    // the server answers the hash it stored the small picture under: `finished` names that one
    let poster_hash = say_poster(shared, row, facts.poster.clone()).await?.unwrap_or_else(|| hash.to_hex());
    let (dir, stem) = (file.parent().map(Path::to_path_buf).unwrap_or_default(), file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let extras = (2..=8).filter(|n| dir.join(format!("{stem}_{n}.{ext}")).is_file()).count();
    let last_frame = dir.join(format!("{stem}_last.jpg")).is_file();
    let at = file.clone();
    let own_hash = off(move || hash_file(&at)).await?;
    // a take made with Google Flow: Flow's own ids of its file go to the team server (they are no secret), so the
    // team's other laptops can get the file in a bigger size too
    let core = shared.core.clone();
    let flow_ids = off(move || core.db.read(|db| db.flow_ids(local_id)).ok().flatten()).await?;
    let (flow_project, flow_media) = match flow_ids {
        Some((project, media)) => (Some(project), Some(media)),
        None => (None, None),
    };
    let body = json!({
        "bytes": bytes,
        "ext": ext,
        "width": facts.width,
        "height": facts.height,
        "duration_ms": facts.duration_ms,
        "has_audio": facts.has_audio,
        "poster_hash": poster_hash,
        "thumbhash": (!thumbhash.is_empty()).then(|| base64::engine::general_purpose::STANDARD.encode(&thumbhash)),
        "extras": extras,
        "last_frame": last_frame,
        "hash": own_hash,
        "flow_project": flow_project,
        "flow_media": flow_media,
    });
    let a = tell(shared, &row.id, &row.lease, "finished", body).await?;
    if a.next.is_some() {
        return Ok(decided(a, row));
    }
    Ok(Step::End)
}

/// The content hash of the full file (32 hex), read in pieces; `None` when it cannot be read.
fn hash_file(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut hasher = Hash128Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            return Some(hasher.finish().to_hex());
        }
        hasher.update(&buf[..n]);
    }
}

/// Sends the small picture (`PUT /v1/work/{id}/poster`), tried again like every write. The hash the server stored
/// it under, when it says so.
async fn say_poster(shared: &Arc<Shared>, row: &Row, webp: Vec<u8>) -> Result<Option<String>, Stop> {
    let webp = Arc::new(webp);
    let mut wait = Duration::from_secs(1);
    loop {
        if shared.halted() {
            return Err(Stop::Halt);
        }
        let (remote, id, lease, bytes) = (shared.remote.clone(), row.id.clone(), row.lease.clone(), webp.clone());
        match off(move || remote.work_poster(&id, &lease, &bytes)).await? {
            Ok(a) => return Ok(a.hash.filter(|h| Hash128::from_hex(h).is_some())),
            Err(RemoteError::Api { status: 409, .. }) => return Err(Stop::Lost),
            Err(RemoteError::Api { .. }) | Err(RemoteError::Unauthorized) => return Err(Stop::Gone),
            Err(RemoteError::Offline(_) | RemoteError::Server(_)) => {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(30));
            }
        }
    }
}
