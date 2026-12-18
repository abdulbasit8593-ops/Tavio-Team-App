//! The sync loop of one signed-in account: it pulls the server's changes into the local database, drains the outbox
//! (`drain.rs`) and follows the live stream. Every local write is one SQLite transaction, so the threads are never joined
//! at exit; `halt` makes sure that nothing is written or emitted once the account is closed.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use takes_client_db::{Db, DbError};
use takes_core::wire::Changes;

use crate::core::Core;
use crate::fetch::PosterFailures;
use crate::host::Event;
use crate::remote::{Remote, RemoteError};
use crate::sim::Change;

/// Rows per `changes` page.
pub const PAGE: u32 = 500;
/// A page that touches more videos of one project than this tells the web view to read that project again.
pub const RESYNC_OVER: usize = 200;
/// Posters asked for per call of `fetch_posters_once` by the loop.
pub const POSTER_BATCH: usize = 64;

/// Whether the sync loop reaches the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Link {
    #[default]
    Online,
    /// No answer at all.
    Offline,
    /// The server answers but fails (5xx or an unreadable answer).
    Trouble,
}

/// How long the loop waits between rounds and between failed tries.
#[derive(Clone, Copy, Debug)]
pub struct SyncTiming {
    /// After a good round, the wait for a wake (a kick or a stream event) before pulling anyway.
    pub idle: Duration,
    /// The first wait after a failed round or a lost stream; it doubles up to `retry_max`.
    pub retry_first: Duration,
    pub retry_max: Duration,
    /// The model list is fetched again after this long whatever the server says (it is also fetched on connect, after
    /// an offline round, after a refused `no_route`, and whenever its change mark on the server moved: `models_once`).
    pub models_every: Duration,
}

impl Default for SyncTiming {
    fn default() -> SyncTiming {
        SyncTiming { idle: Duration::from_secs(30), retry_first: Duration::from_secs(1), retry_max: Duration::from_secs(30), models_every: Duration::from_secs(600) }
    }
}

impl SyncTiming {
    fn next_retry(&self, current: Duration) -> Duration {
        (current * 2).min(self.retry_max)
    }
}

pub struct SyncEngine {
    pub(crate) core: Arc<Core>,
    emit: Arc<dyn Fn(Event) + Send + Sync>,
    timing: SyncTiming,
    link: Mutex<Link>,
    on_link: Option<Box<dyn Fn(Link) + Send + Sync>>,
    /// Called with the signed-in person as the server has them, after each round's small call (`me_once`).
    on_me: Option<Box<dyn Fn(takes_core::wire::UserView) + Send + Sync>>,
    /// Set by `halt`: no local write or event from now on.
    halted: AtomicBool,
    /// Held around every local write and its events, so `halt` can wait for the one in flight.
    writing: Mutex<()>,
    /// Posters whose hash check failed in this run.
    pub(crate) poster_failures: PosterFailures,
    /// When the model list was last fetched successfully (None: not since this engine started).
    models_fetched: Mutex<Option<Instant>>,
    /// Set when the list is worth asking for again at once: a round ended offline, or a request met `no_route`.
    models_wanted: AtomicBool,
    /// The library's change number as the server last said it (`LIBRARY_UNREAD` until the first answer).
    library_rev: AtomicI64,
    /// The change mark of the model list that the stored list was read under (None: no mark read yet).
    models_rev: Mutex<Option<String>>,
    /// Called after every round that went well (a request may have been sent, the stream may have woken the loop):
    /// the laptop's worker then asks the server for work (`work.rs`).
    after_round: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// No change number of the library has been read yet.
const LIBRARY_UNREAD: i64 = i64::MIN;

/// What the stopped engine answers instead of writing.
fn stopped() -> RemoteError {
    RemoteError::Offline("sync stopped".into())
}

/// A local database failure: the round is tried again later like an unreachable server.
pub(crate) fn local(e: DbError) -> RemoteError {
    RemoteError::Offline(format!("local database: {e}"))
}

/// The server's times are epoch milliseconds; the local rows keep unix seconds.
pub(crate) fn ms_to_s(ms: i64) -> i64 {
    ms.div_euclid(1000)
}

fn to_local_times(c: &mut Changes) {
    for p in &mut c.projects {
        p.created_at = ms_to_s(p.created_at);
    }
    // the person's own removed ones are whole rows too
    for g in c.generations.iter_mut().chain(c.removed.iter_mut()) {
        g.created_at = ms_to_s(g.created_at);
    }
}

/// One page's `Gens` events: per project, the ids, or a resync when the page touched more than `RESYNC_OVER` of them.
fn gens_events(gens: Vec<(i64, Vec<i64>)>) -> Vec<Event> {
    gens.into_iter()
        .map(|(project_id, ids)| {
            if ids.len() > RESYNC_OVER {
                Event::Gens(Change { project_id, ids: Vec::new(), resync: true })
            } else {
                Event::Gens(Change { project_id, ids, resync: false })
            }
        })
        .collect()
}

/// (project, id) pairs as one `Gens` event per project, ids ascending; like a page, a project with more than
/// `RESYNC_OVER` of them gets a resync instead (one poster can light 50,000 rows, more ids than `tiles_for` can ask).
pub(crate) fn rows_events(rows: &[(i64, i64)]) -> Vec<Event> {
    let mut by_project: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for &(project, id) in rows {
        by_project.entry(project).or_default().push(id);
    }
    gens_events(
        by_project
            .into_iter()
            .map(|(project_id, mut ids)| {
                ids.sort_unstable();
                ids.dedup();
                (project_id, ids)
            })
            .collect(),
    )
}

/// Sleeps `d` in short slices; returns early (true) when `stop` is set.
fn sleep_unless(stop: &AtomicBool, d: Duration) -> bool {
    let end = Instant::now() + d;
    loop {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        let now = Instant::now();
        if now >= end {
            return false;
        }
        std::thread::sleep((end - now).min(Duration::from_millis(25)));
    }
}

impl SyncEngine {
    pub fn new(core: Arc<Core>, emit: Arc<dyn Fn(Event) + Send + Sync>) -> SyncEngine {
        SyncEngine {
            core,
            emit,
            timing: SyncTiming::default(),
            link: Mutex::new(Link::Online),
            on_link: None,
            on_me: None,
            halted: AtomicBool::new(false),
            writing: Mutex::new(()),
            poster_failures: PosterFailures::default(),
            models_fetched: Mutex::new(None),
            models_wanted: AtomicBool::new(false),
            library_rev: AtomicI64::new(LIBRARY_UNREAD),
            models_rev: Mutex::new(None),
            after_round: None,
        }
    }

    /// Called after every round that went well (the Host wakes the laptop's worker with it).
    pub fn after_round(mut self, f: Arc<dyn Fn() + Send + Sync>) -> SyncEngine {
        self.after_round = Some(f);
        self
    }

    /// Other waits (tests use short ones).
    pub fn with_timing(mut self, timing: SyncTiming) -> SyncEngine {
        self.timing = timing;
        self
    }

    /// Called with the new state each time the link changes (the Host turns it into `Event::Session`).
    pub fn on_link(mut self, f: impl Fn(Link) + Send + Sync + 'static) -> SyncEngine {
        self.on_link = Some(Box::new(f));
        self
    }

    /// Called each round with the signed-in person as the server has them now (the Host stores a changed role or
    /// name and tells the web view).
    pub fn on_me(mut self, f: impl Fn(takes_core::wire::UserView) + Send + Sync + 'static) -> SyncEngine {
        self.on_me = Some(Box::new(f));
        self
    }

    pub fn link(&self) -> Link {
        *self.link.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// True only while rounds go well (posters and media wait for it).
    pub fn online(&self) -> bool {
        self.link() == Link::Online
    }

    /// No local write and no event after this returns; a write in flight is waited for. The network call in flight, if
    /// any, ends on its own and its answer is dropped.
    pub fn halt(&self) {
        self.halted.store(true, Ordering::SeqCst);
        drop(self.writing.lock().unwrap_or_else(|e| e.into_inner()));
    }

    pub(crate) fn is_halted(&self) -> bool {
        self.halted.load(Ordering::SeqCst)
    }

    pub(crate) fn remote(&self) -> Result<Arc<dyn Remote>, RemoteError> {
        if self.halted.load(Ordering::SeqCst) {
            return Err(stopped());
        }
        self.core.remote.clone().ok_or_else(|| RemoteError::Offline("no server for this account".into()))
    }

    /// One local write (one transaction) and the events it makes, unless the engine is halted.
    pub(crate) fn write<T>(
        &self,
        f: impl FnOnce(&mut Db) -> Result<T, DbError>,
        events: impl FnOnce(&T) -> Vec<Event>,
    ) -> Result<T, RemoteError> {
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if self.halted.load(Ordering::SeqCst) {
            return Err(stopped());
        }
        let out = self.core.db.write(f).map_err(local)?;
        for e in events(&out) {
            (self.emit)(e);
        }
        Ok(out)
    }

    /// Pages of `PAGE` from the stored cursor until `more` is false; true when anything changed.
    pub fn pull_once(&self) -> Result<bool, RemoteError> {
        let remote = self.remote()?;
        let mut changed = false;
        loop {
            let after = self.core.db.read(|db| db.cursor()).map_err(local)?;
            let mut page = remote.changes(after, PAGE)?;
            to_local_times(&mut page);
            let more = page.more && page.cursor > after;
            let applied = self.write(
                |db| db.apply_changes(&page),
                |applied| {
                    let mut events = Vec::new();
                    if applied.projects_changed {
                        events.push(Event::Projects);
                    }
                    events.extend(gens_events(applied.gens.clone()));
                    events
                },
            )?;
            changed |= applied.projects_changed || !applied.gens.is_empty();
            self.find_own_files(&page);
            // a project was shared with this person after its generations were made: the cursor is back at 0, and
            // the pages from there bring the whole project (`Db::apply_changes`)
            if applied.restart {
                continue;
            }
            if !more {
                return Ok(changed);
            }
        }
    }

    /// A take this laptop made whose local row does not know its file: the local database is new (the account's
    /// folder was moved aside, or the app's data was read again from the server). The server says the file is on this
    /// device, so it is looked for where the worker saves a take, and the row is marked downloaded with that path
    /// when it is there. Best effort: a file that is somewhere else is said to be moved or deleted.
    fn find_own_files(&self, page: &Changes) {
        let core = &self.core;
        if core.device.is_empty() {
            return;
        }
        for g in page.generations.iter().chain(page.removed.iter()) {
            let Some(file) = g.file.as_ref().filter(|f| f.place == "laptop" && f.device == core.device) else { continue };
            if !matches!(file.ext.as_str(), "mp4" | "png" | "jpg" | "webp") {
                continue;
            }
            let Ok(Some(take)) = core.db.read(|db| db.take_by_server_id(&g.id)) else { continue };
            if take.file.is_some() {
                continue;
            }
            let (dir, stem) = crate::work::take_place(core, &take.project_name, take.created_at, take.short_id.as_deref(), take.id);
            let path = dir.join(format!("{stem}.{}", file.ext));
            if path.is_file() {
                let text = path.display().to_string();
                let _ = self.write(|db| db.set_downloaded(take.id, &text), |_| rows_events(&[(take.project_id, take.id)]));
            }
        }
    }

    /// Stores the server's model list (as JSON) for the composer. When it is another list than the one stored, the web
    /// view is told (`Event::Models`), so an open Make form follows.
    fn store_models(&self, remote: &dyn Remote) -> Result<(), RemoteError> {
        let text = models_json(remote)?;
        self.write(
            |db| {
                if db.state_get(MODELS_KEY)?.as_deref() == Some(text.as_str()) {
                    return Ok(false);
                }
                db.state_set(MODELS_KEY, &text)?;
                Ok(true)
            },
            |changed| if *changed { vec![Event::Models] } else { Vec::new() },
        )
        .map(|_| ())
    }

    /// The next round should fetch the model list again (a request met `no_route`, or the server was out of reach).
    pub(crate) fn want_models(&self) {
        self.models_wanted.store(true, Ordering::SeqCst);
    }

    /// Whether this round fetches the models: none since start, asked for, or `models_every` has passed.
    fn models_due(&self) -> bool {
        if self.models_wanted.load(Ordering::SeqCst) {
            return true;
        }
        match *self.models_fetched.lock().unwrap_or_else(|e| e.into_inner()) {
            None => true,
            Some(at) => at.elapsed() >= self.timing.models_every,
        }
    }

    /// Models (only when due or changed; best effort: the composer keeps the last list), pull, drain.
    fn round(&self) -> Result<(), RemoteError> {
        let remote = self.remote()?;
        self.models_once(remote.as_ref());
        self.me_once(remote.as_ref());
        self.pull_once()?;
        self.library_once(remote.as_ref());
        self.drain_once(unix_now())?;
        Ok(())
    }

    /// Who the server says is signed in (one small call a round): when the owner makes an editor a manager, or a
    /// manager an editor, this app follows within a round and needs no new sign-in. Best effort: no answer changes
    /// nothing.
    fn me_once(&self, remote: &dyn Remote) {
        if let Some(f) = &self.on_me {
            if let Ok(user) = remote.me() {
                f(user);
            }
        }
    }

    /// What a manager sets reaches this app within seconds: each round reads the change mark of the model list (one
    /// small call; the server wakes every app's stream when a model, a model's keys, a key or a price changes), and
    /// the list itself is read again only when the mark moved or the list is due anyway (`models_due`). The mark is
    /// read before the list, so a change that lands between the two is caught by the next round. A server without
    /// the mark, or no answer, leaves the old rule: at start, on a timer, after an offline round and after `no_route`.
    fn models_once(&self, remote: &dyn Remote) {
        let rev = remote.models_rev().ok();
        let moved = rev.is_some() && *self.models_rev.lock().unwrap_or_else(|e| e.into_inner()) != rev;
        if !moved && !self.models_due() {
            return;
        }
        // cleared before the call, so a `no_route` met later in this round is not lost
        self.models_wanted.store(false, Ordering::SeqCst);
        match self.store_models(remote) {
            Ok(()) => {
                *self.models_fetched.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                if rev.is_some() {
                    *self.models_rev.lock().unwrap_or_else(|e| e.into_inner()) = rev;
                }
            }
            // not stored: the next round tries again
            Err(_) => self.want_models(),
        }
    }

    /// Reads the library's change number (one small call a round; the server wakes every app's stream when the
    /// library changes). When it moved since the last round, the web view is told to read the Library again. Best
    /// effort: a server without a library, or no answer, changes nothing.
    fn library_once(&self, remote: &dyn Remote) {
        let Ok(rev) = remote.library_rev() else { return };
        let before = self.library_rev.swap(rev, Ordering::SeqCst);
        if before == rev || before == LIBRARY_UNREAD {
            return;
        }
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if !self.halted.load(Ordering::SeqCst) {
            (self.emit)(Event::Library);
        }
    }

    fn set_link(&self, link: Link) {
        {
            let mut cur = self.link.lock().unwrap_or_else(|e| e.into_inner());
            if *cur == link {
                return;
            }
            *cur = link;
        }
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if self.halted.load(Ordering::SeqCst) {
            return;
        }
        if let Some(f) = &self.on_link {
            f(link);
        }
    }

    /// The loop: a listener thread follows the live stream and wakes the worker (this thread) on every event; the
    /// worker runs rounds until `stop` is set or the session ends (`on_expired` is called once, `stop` is set).
    pub fn run(self: Arc<Self>, stop: Arc<AtomicBool>, wake: mpsc::Receiver<()>, on_expired: Box<dyn Fn() + Send>) {
        let (tx, rx) = mpsc::channel::<()>();
        // the outside wakes (kicks) and the stream's wakes reach the worker through one channel
        let forward = tx.clone();
        let _ = std::thread::Builder::new().name("takes-sync-wake".into()).spawn(move || {
            while wake.recv().is_ok() {
                if forward.send(()).is_err() {
                    break;
                }
            }
        });
        if let Ok(remote) = self.remote() {
            let listen_stop = stop.clone();
            let timing = self.timing;
            let _ = std::thread::Builder::new()
                .name("takes-sync-stream".into())
                .spawn(move || listen_loop(remote.as_ref(), &listen_stop, &tx, timing));
        }
        // the poster thread is woken after every good round and ends with the worker (its channel closes)
        let (posters, posters_rx) = mpsc::channel::<()>();
        {
            let (engine, stop, idle) = (self.clone(), stop.clone(), self.timing.idle);
            let _ = std::thread::Builder::new()
                .name("takes-sync-posters".into())
                .spawn(move || poster_loop(&engine, &stop, &posters_rx, idle));
        }

        let mut retry = self.timing.retry_first;
        while !stop.load(Ordering::SeqCst) {
            let wait = match self.round() {
                Ok(()) => {
                    self.set_link(Link::Online);
                    let _ = posters.send(());
                    if let Some(wake_work) = &self.after_round {
                        wake_work();
                    }
                    retry = self.timing.retry_first;
                    self.timing.idle
                }
                Err(RemoteError::Unauthorized) => {
                    stop.store(true, Ordering::SeqCst);
                    if !self.halted.load(Ordering::SeqCst) {
                        on_expired();
                    }
                    return;
                }
                Err(RemoteError::Offline(_)) => {
                    if stop.load(Ordering::SeqCst) || self.halted.load(Ordering::SeqCst) {
                        return;
                    }
                    self.set_link(Link::Offline);
                    self.want_models();
                    let wait = retry;
                    retry = self.timing.next_retry(retry);
                    wait
                }
                // the server answered but failed (5xx or unreadable): trouble, backed off like offline
                Err(RemoteError::Server(_)) => {
                    if stop.load(Ordering::SeqCst) || self.halted.load(Ordering::SeqCst) {
                        return;
                    }
                    self.set_link(Link::Trouble);
                    self.want_models();
                    let wait = retry;
                    retry = self.timing.next_retry(retry);
                    wait
                }
                // the server answered but refused a pull or the models: it is there, try again later
                Err(RemoteError::Api { .. }) => {
                    self.set_link(Link::Online);
                    let wait = retry;
                    retry = self.timing.next_retry(retry);
                    wait
                }
            };
            match rx.recv_timeout(wait) {
                Ok(()) => while rx.try_recv().is_ok() {},
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if sleep_unless(&stop, wait) {
                        return;
                    }
                }
            }
        }
    }
}

/// Fetches posters while there are some and the loop is online, then sleeps until the next wake (or `idle`).
fn poster_loop(engine: &SyncEngine, stop: &AtomicBool, wake: &mpsc::Receiver<()>, idle: Duration) {
    loop {
        match wake.recv_timeout(idle) {
            Ok(()) => while wake.try_recv().is_ok() {},
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        while !stop.load(Ordering::SeqCst) && !engine.is_halted() && engine.online() {
            match engine.fetch_posters_once(POSTER_BATCH) {
                Ok(n) if n > 0 => {}
                _ => break,
            }
        }
        if stop.load(Ordering::SeqCst) || engine.is_halted() {
            return;
        }
    }
}

/// Where the server's model list is kept (JSON of `ModelView[]`).
pub(crate) const MODELS_KEY: &str = "models";

/// The server's model list as JSON.
pub(crate) fn models_json(remote: &dyn Remote) -> Result<String, RemoteError> {
    let models = remote.models()?;
    serde_json::to_string(&models).map_err(|e| RemoteError::Offline(e.to_string()))
}

/// Holds the live stream, waking the worker on every event and whenever the stream ends; between tries waits 1, 2, 4
/// ... 30 s (reset after a stream that delivered something).
fn listen_loop(remote: &dyn Remote, stop: &AtomicBool, wake: &mpsc::Sender<()>, timing: SyncTiming) {
    let mut retry = timing.retry_first;
    while !stop.load(Ordering::SeqCst) {
        let mut got = false;
        let _ = remote.listen(
            &mut || {
                got = true;
                let _ = wake.send(());
            },
            stop,
        );
        if got {
            retry = timing.retry_first;
        }
        // a lost stream may mean a lost server or an ended session: the worker tries a round and finds out
        let _ = wake.send(());
        if sleep_unless(stop, retry) {
            return;
        }
        retry = timing.next_retry(retry);
    }
}

/// Unix seconds.
pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
