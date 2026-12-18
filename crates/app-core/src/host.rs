//! Who is using the app and on which files. Local mode opens one `Core` at once on the configured files. Server mode
//! opens a `Core` per signed-in account (`<data>/accounts/<host>_<user id>/`), keeps the token in the keychain under
//! `<origin>|<user id>` and the server and user (never the token) in `<data>/settings.json`, and runs that account's
//! sync loop. The loop is stopped before the account changes, so it never writes or emits for another account.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{Map, Value};
use takes_client_db::RefFile;
use takes_core::types::MediaKind;
use takes_core::wire::{AcceptInviteBody, SessionView, SignInBody, UserView};

use crate::config::{Config, Mode};
use crate::core::Core;
use crate::door::UiShow;
use crate::fetch::{media_fetcher, MEDIA_CACHE_BYTES};
use crate::keychain::Keychain;
use crate::manage::MANAGERS_ONLY;
use crate::remote::{account_dir, check_server_url, parse_invite_link, Gate, Remote};
use crate::sim::Change;
use crate::sync::{models_json, rows_events, Link, SyncEngine, SyncTiming, MODELS_KEY};
use crate::work::{PosterMade, PosterWanted, Worker};

pub const SIGN_IN_FIRST: &str = "Sign in first.";
const NOT_SAVED: &str = "The sign-in could not be saved on this computer.";
const NOT_REMOVED: &str = "You are signed out, but the saved sign-in could not be removed from this computer.";
const NO_SERVER_HERE: &str = "This mode runs on local files without a server.";
const SETTINGS: &str = "settings.json";

/// What the web view knows about the session.
#[derive(Clone, Debug, Serialize)]
pub struct AuthState {
    /// "local" or "server"
    pub mode: String,
    /// True while a `Core` is open: always in local mode, after sign-in in server mode.
    pub signed_in: bool,
    pub server: Option<String>,
    pub user: Option<UserView>,
    /// False while the sync loop gets no answer from the server (server trouble still counts as reached).
    pub online: bool,
    /// "online", "offline" or "trouble" (the server answers but fails).
    pub link: Link,
    /// Requests made before this database's first sign-in that wait for the editor's answer.
    pub presignin: i64,
}

/// What the host tells the web view.
#[derive(Clone, Debug)]
pub enum Event {
    Gens(Change),
    Projects,
    Session(AuthState),
    /// The person's agent asks to see a page (`door.rs`).
    UiShow(UiShow),
    /// The team's library changed (a save, a new name, a take-out, by anyone): the web view reads it again.
    Library,
    /// The list of models this person is offered changed (a manager switched a model, changed what can be picked, or
    /// added a key): the web view reads `models` again and brings the open Make form in line.
    Models,
    /// A video this laptop made is in its folder: the web view draws one frame of it as its small picture and hands
    /// it back (`poster_made`).
    PosterWanted(PosterWanted),
    /// A video or sound file the person's agent put into the app as a reference (`door_work.rs`): the web view reads
    /// its length, and a frame of a video, and stores them with the file (`ref_set_probe`), as it does for a file
    /// dropped into the Make form.
    RefProbe(RefFile),
    /// Where a "Send to Drive" of a project is (`drive.rs`): how many files went, how far the one in hand is.
    Drive(crate::drive::DriveProgress),
    /// Google Flow on this laptop changed (`flow.rs`): the helper started or stopped, Chrome connected, a sign-in,
    /// a pause, a take that waits or no longer does. The web view reads `flow_state` again.
    Flow,
}

#[derive(Default)]
struct Inner {
    server: Option<String>,
    user: Option<UserView>,
    core: Option<Arc<Core>>,
    link: Link,
    /// The sync loop of the open account.
    sync: Option<SyncHandle>,
}

/// The running loop of one account.
struct SyncHandle {
    engine: Arc<SyncEngine>,
    stop: Arc<AtomicBool>,
    wake: mpsc::Sender<()>,
    /// The laptop's worker of this account (`work.rs`): it makes what this laptop sent.
    work: Option<Arc<Worker>>,
}

impl SyncHandle {
    /// After this returns the loop writes and emits nothing more, and the worker holds no key. Never called while
    /// `Inner` is locked: the loop takes that lock to report an online flip.
    fn stop(self) {
        if let Some(work) = &self.work {
            work.stop();
        }
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.wake.send(());
        self.engine.halt();
    }
}

/// Who is using the app. Its sync loops hold it only weakly.
pub struct Host {
    shared: Arc<Shared>,
}

struct Shared {
    config: Config,
    data_dir: PathBuf,
    /// This app's device id: random, made once, kept in `settings.json`. Every request names it, and the server
    /// hands a row's work only to the device that sent it.
    device: String,
    default_downloads: PathBuf,
    app_name: String,
    keychain: Arc<dyn Keychain>,
    gate: Arc<dyn Gate>,
    emit: Arc<dyn Fn(Event) + Send + Sync>,
    /// The sync loop of a signed-in account runs only when this is true (tests that drive it by hand pass false).
    start_sync: bool,
    sync_timing: Mutex<SyncTiming>,
    inner: Mutex<Inner>,
    /// The Google Flow helper of this app (`flow.rs`): started when there is work for it, ended with the app.
    flow: Arc<crate::flow::FlowHelper>,
}

/// The keychain account and the database binding of one person on one server.
fn account_key(origin: &str, user_id: &str) -> String {
    format!("{origin}|{user_id}")
}

/// The computer's name, sent at sign-in so the editor can tell sessions apart.
pub(crate) fn device_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "desktop".to_string())
}

/// Unix seconds.
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// True when `core` is the open one (or no particular one is asked for).
fn is_current(inner: &Inner, only: Option<&Arc<Core>>) -> bool {
    match only {
        None => true,
        Some(c) => inner.core.as_ref().is_some_and(|open| Arc::ptr_eq(open, c)),
    }
}

impl Host {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        config: Config,
        data_dir: PathBuf,
        default_downloads: PathBuf,
        app_name: &str,
        keychain: Arc<dyn Keychain>,
        gate: Arc<dyn Gate>,
        emit: Arc<dyn Fn(Event) + Send + Sync>,
        start_sync: bool,
    ) -> Result<Host, String> {
        let device = device_id(&data_dir.join(SETTINGS))?;
        let flow = crate::flow::FlowHelper::new(data_dir.clone(), emit.clone());
        let shared = Arc::new(Shared {
            flow,
            config,
            data_dir,
            device,
            default_downloads,
            app_name: app_name.to_string(),
            keychain,
            gate,
            emit,
            start_sync,
            sync_timing: Mutex::new(SyncTiming::default()),
            inner: Mutex::new(Inner { link: Link::Online, ..Inner::default() }),
        });
        match shared.config.mode() {
            Mode::Local => {
                let core = Core::open(shared.config.clone(), shared.default_downloads.clone(), &shared.app_name)?;
                shared.lock().core = Some(Arc::new(core));
            }
            Mode::Server => {
                shared.resume();
            }
        }
        Ok(Host { shared })
    }

    /// The open account's `Core`; "Sign in first." when nobody is signed in.
    pub fn core(&self) -> Result<Arc<Core>, String> {
        self.shared.core()
    }

    pub fn auth_state(&self) -> AuthState {
        self.shared.auth_state()
    }

    pub fn sign_in(&self, server: &str, email: &str, password: &str) -> Result<AuthState, String> {
        self.shared.sign_in(server, email, password)
    }

    pub fn accept_invite(&self, link: &str, name: &str, password: &str) -> Result<AuthState, String> {
        self.shared.accept_invite(link, name, password)
    }

    /// Stops the sync loop, tells the server (an unreachable server does not stop it), removes the keychain entry and
    /// the `user` of `settings.json`; the account's files stay.
    pub fn sign_out(&self) -> Result<AuthState, String> {
        self.shared.sign_out()
    }

    /// The server said 401: like sign-out without the server call, then one `Event::Session`.
    pub fn expire(&self) {
        self.shared.expire(None)
    }

    /// Opens the account of `settings.json` with the token from the keychain, without the network. Without both,
    /// nobody is signed in and the sign-in screen starts with the server address.
    pub fn resume(&self) -> AuthState {
        self.shared.resume()
    }

    /// Wakes the sync loop (after Generate and after the pre-sign-in answer); nothing when no loop runs.
    pub fn kick(&self) {
        if let Some(h) = &self.shared.lock().sync {
            let _ = h.wake.send(());
        }
    }

    /// This app's device id (random, kept in `settings.json`).
    pub fn device(&self) -> &str {
        &self.shared.device
    }

    /// The open account's worker, when one runs.
    fn worker(&self) -> Option<Arc<Worker>> {
        self.shared.lock().sync.as_ref().and_then(|h| h.work.clone())
    }

    /// The videos whose small picture the web view should draw now (`work.rs`).
    pub fn posters_wanted(&self) -> Vec<PosterWanted> {
        self.worker().map(|w| w.posters_wanted()).unwrap_or_default()
    }

    /// The web view drew one frame of video `id` and measured it.
    pub fn poster_made(&self, id: i64, made: PosterMade) -> Result<(), String> {
        match self.worker() {
            Some(w) => w.poster_made(id, made),
            None => Ok(()),
        }
    }

    /// The web view could not read video `id`.
    pub fn poster_failed(&self, id: i64, why: &str) {
        if let Some(w) = self.worker() {
            w.poster_failed(id, why);
        }
    }

    /// Ends the worker (the app is closing): every key it holds is dropped. The rows it worked wait on the server and
    /// are gone on with at the next start.
    pub fn stop_work(&self) {
        if let Some(w) = self.worker() {
            w.stop();
        }
    }

    /// The editor's answer to "Send N requests made before you signed in?": `send` lets the outbox take them, `keep`
    /// cancels them here (their rows are emitted).
    pub fn presignin_answer(&self, send: bool) -> Result<AuthState, String> {
        let core = self.core()?;
        let cancelled = core.db.write(|db| db.presignin_answer(send)).map_err(|e| e.to_string())?;
        for e in rows_events(&cancelled) {
            (self.shared.emit)(e);
        }
        self.kick();
        Ok(self.auth_state())
    }

    /// The waits of sync loops started from now on (tests use short ones).
    pub fn set_sync_timing(&self, timing: SyncTiming) {
        *self.shared.sync_timing.lock().unwrap_or_else(|e| e.into_inner()) = timing;
    }

    /// The open account's server, only while its person is a manager or an admin (`manage.rs`). Anyone else gets
    /// `MANAGERS_ONLY`, so an editor's app never even asks for a manager's answer.
    pub(crate) fn manager_remote(&self) -> Result<Arc<dyn Remote>, String> {
        let inner = self.shared.lock();
        let core = inner.core.as_ref().ok_or_else(|| SIGN_IN_FIRST.to_string())?;
        let remote = core.remote.clone().ok_or_else(|| NO_SERVER_HERE.to_string())?;
        match inner.user.as_ref().map(|u| u.role.as_str()) {
            Some("manager" | "admin") => Ok(remote),
            _ => Err(MANAGERS_ONLY.to_string()),
        }
    }

    /// The open account on its team server: the server's address, the person, and the calls made with the app's own
    /// sign-in (`claude.rs`: Connect Claude signs the `takes` program in as this person on this server).
    pub(crate) fn account_remote(&self) -> Result<(String, UserView, Arc<dyn Remote>), String> {
        let inner = self.shared.lock();
        let core = inner.core.as_ref().ok_or_else(|| SIGN_IN_FIRST.to_string())?;
        let remote = core.remote.clone().ok_or_else(|| NO_SERVER_HERE.to_string())?;
        match (&inner.server, &inner.user) {
            (Some(server), Some(user)) => Ok((server.clone(), user.clone(), remote)),
            _ => Err(SIGN_IN_FIRST.to_string()),
        }
    }

    /// The open account with its `Core` (`door_work.rs`: what the person's agent asks for is done on the account that
    /// is open at that moment, and sent with its own sign-in): the server's address, the person, the account's files.
    pub(crate) fn account_core(&self) -> Result<(String, UserView, Arc<Core>), String> {
        let inner = self.shared.lock();
        let core = inner.core.clone().ok_or_else(|| SIGN_IN_FIRST.to_string())?;
        if core.remote.is_none() {
            return Err(NO_SERVER_HERE.to_string());
        }
        match (&inner.server, &inner.user) {
            (Some(server), Some(user)) => Ok((server.clone(), user.clone(), core)),
            _ => Err(SIGN_IN_FIRST.to_string()),
        }
    }

    /// After a manager changed a model or a key in this app: the app's own list of models is read again at once, so
    /// the Make form shows the change without a wait (best effort; every other app hears of it through its sync loop
    /// within seconds: `SyncEngine::models_once`).
    pub(crate) fn models_changed(&self) {
        let Ok(core) = self.core() else { return };
        let Some(remote) = &core.remote else { return };
        if let Ok(text) = models_json(remote.as_ref()) {
            let _ = core.db.write(|db| db.state_set(MODELS_KEY, &text));
            self.emit(Event::Models);
        }
    }

    /// Tells the web view something changed (`oversight.rs`: the project of a removed video is read again).
    pub(crate) fn emit(&self, event: Event) {
        (self.shared.emit)(event);
    }

    /// The app's data folder: `settings.json`, the accounts and the agent's door file (`door.rs`).
    pub(crate) fn data_dir(&self) -> &Path {
        &self.shared.data_dir
    }

    /// True when the app was started with a data folder of its own (`--data`, `TAKES_DATA`), not the installed app's.
    pub(crate) fn has_own_data_dir(&self) -> bool {
        self.shared.config.data.is_some()
    }

    /// The sign-in calls (no session), in server mode only.
    pub(crate) fn sign_in_gate(&self) -> Result<Arc<dyn Gate>, String> {
        self.shared.server_mode()?;
        Ok(self.shared.gate.clone())
    }

    /// Opens the account of a session the server has just started (`google.rs`): from here on a sign-in with Google is
    /// the password sign-in.
    pub(crate) fn start_session(&self, origin: &str, session: SessionView) -> Result<AuthState, String> {
        self.shared.start_session(origin, session)
    }

    /// What the Drive part needs of the open account on its team server (`drive.rs`): its files, and a way to tell
    /// that the account is still the open one.
    pub(crate) fn drive_parts(&self) -> Result<crate::drive::DriveParts, String> {
        self.shared.drive_parts()
    }

    /// The Google Flow helper of this app.
    pub fn flow(&self) -> Arc<crate::flow::FlowHelper> {
        self.shared.flow.clone()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.shared.stop_sync(None);
        self.shared.flow.shutdown();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// See `Host::drive_parts`.
    fn drive_parts(self: &Arc<Self>) -> Result<crate::drive::DriveParts, String> {
        let core = self.lock().core.clone().ok_or_else(|| SIGN_IN_FIRST.to_string())?;
        if core.remote.is_none() {
            return Err(NO_SERVER_HERE.to_string());
        }
        let (weak, mine) = (Arc::downgrade(self), core.clone());
        let alive = Arc::new(move || weak.upgrade().is_some_and(|shared| is_current(&shared.lock(), Some(&mine))));
        Ok(crate::drive::DriveParts { core, emit: self.emit.clone(), alive })
    }

    /// A "Send to Drive" that was running when the app was closed, or when this person signed out, goes on. And the
    /// signed-in person's Drive sign-in of the first design (each person's own Google Drive, kept in the Windows
    /// keychain as `drive|<server>|<person>`) is the app's own entry and of no use any more: it is removed. Nobody
    /// but the owner signs in to Google for Drive now, and that sign-in is kept on the team server.
    fn carry_on_drive(self: &Arc<Self>) {
        let who = {
            let inner = self.lock();
            inner.server.clone().zip(inner.user.as_ref().map(|u| u.id.clone()))
        };
        if let Some((server, user)) = who {
            let _ = self.keychain.delete(&format!("drive|{}", account_key(&server, &user)));
        }
        if !self.start_sync {
            return;
        }
        if let Ok(parts) = self.drive_parts() {
            crate::drive::carry_on(parts);
        }
    }

    fn core(&self) -> Result<Arc<Core>, String> {
        self.lock().core.clone().ok_or_else(|| SIGN_IN_FIRST.to_string())
    }

    fn auth_state(&self) -> AuthState {
        let (server, user, core, link) = {
            let inner = self.lock();
            (inner.server.clone(), inner.user.clone(), inner.core.clone(), inner.link)
        };
        let presignin = core.as_ref().and_then(|c| c.db.read(|db| db.presignin_count()).ok()).unwrap_or(0);
        AuthState {
            mode: match self.config.mode() {
                Mode::Local => "local",
                Mode::Server => "server",
            }
            .to_string(),
            signed_in: core.is_some(),
            server,
            user,
            online: link != Link::Offline,
            link,
            presignin,
        }
    }

    fn sign_in(self: &Arc<Self>, server: &str, email: &str, password: &str) -> Result<AuthState, String> {
        self.server_mode()?;
        let origin = check_server_url(server)?;
        let body = SignInBody { email: email.trim().to_string(), password: password.to_string(), device: device_name() };
        let session = self.gate.sign_in(&origin, &body).map_err(|e| e.sentence())?;
        self.start_session(&origin, session)
    }

    fn accept_invite(self: &Arc<Self>, link: &str, name: &str, password: &str) -> Result<AuthState, String> {
        self.server_mode()?;
        let (origin, token) = parse_invite_link(link)?;
        let origin = check_server_url(&origin)?;
        let body =
            AcceptInviteBody { token, name: name.trim().to_string(), password: password.to_string(), device: device_name() };
        let session = self.gate.accept_invite(&origin, &body).map_err(|e| e.sentence())?;
        self.start_session(&origin, session)
    }

    fn sign_out(&self) -> Result<AuthState, String> {
        if self.config.mode() == Mode::Local {
            return Ok(self.auth_state());
        }
        // the loop stops first: nothing of this account is written or emitted from here on
        self.stop_sync(None);
        let remote = self.lock().core.as_ref().and_then(|c| c.remote.clone());
        if let Some(remote) = remote {
            let _ = remote.sign_out();
        }
        let removed = self.end_session(None).unwrap_or(Ok(()));
        let state = self.auth_state();
        removed.map(|_| state)
    }

    /// Like sign-out without the server call, then one `Event::Session`. With `only`, nothing happens unless that
    /// `Core` is still the open account's: a 401 from an old session never signs out a newer one.
    fn expire(&self, only: Option<&Arc<Core>>) {
        if self.config.mode() == Mode::Local {
            return;
        }
        {
            let inner = self.lock();
            if inner.core.is_none() || !is_current(&inner, only) {
                return;
            }
        }
        if !self.stop_sync(only) {
            return;
        }
        if self.end_session(only).is_none() {
            return;
        }
        (self.emit)(Event::Session(self.auth_state()));
    }

    fn resume(self: &Arc<Self>) -> AuthState {
        if self.config.mode() == Mode::Local {
            return self.auth_state();
        }
        self.stop_sync(None);
        let settings = self.read_settings();
        let saved_server = settings.get("server").and_then(Value::as_str).and_then(|s| check_server_url(s).ok());
        let saved_user = settings.get("user").and_then(|u| serde_json::from_value::<UserView>(u.clone()).ok());
        let mut opened = None;
        if let (Some(origin), Some(user)) = (&saved_server, saved_user) {
            if let Ok(Some(token)) = self.keychain.get(&account_key(origin, &user.id)) {
                if let Ok(core) = self.open_account(origin, &user, &token) {
                    opened = Some((core, user));
                }
            }
        }
        {
            let mut inner = self.lock();
            match opened {
                Some((core, user)) => {
                    inner.server = saved_server;
                    inner.user = Some(user);
                    inner.sync = self.start_loop(&core);
                    inner.core = Some(core);
                    inner.link = Link::Online;
                }
                None => {
                    // the address given at start, else the one of the last sign-in, else the one this build was made for
                    inner.server = self.config.server.as_deref().and_then(|s| check_server_url(s).ok()).or(saved_server).or_else(crate::config::default_server);
                    inner.user = None;
                    inner.core = None;
                }
            }
        }
        self.carry_on_drive();
        self.auth_state()
    }

    fn server_mode(&self) -> Result<(), String> {
        match self.config.mode() {
            Mode::Server => Ok(()),
            Mode::Local => Err(NO_SERVER_HERE.to_string()),
        }
    }

    /// The account's files (or the explicit ones), bound to the account, with its remote. Its store fetches missing
    /// files from that remote only, and its cache is trimmed once (in the background).
    fn open_account(&self, origin: &str, user: &UserView, token: &str) -> Result<Arc<Core>, String> {
        let mut config = self.config.clone();
        if !config.explicit_paths {
            let dir = account_dir(&self.data_dir, origin, &user.id);
            config.db = dir.join("takes.db");
            config.media = dir.join("media");
        }
        let mut core = Core::open(config, self.default_downloads.clone(), &self.app_name)?;
        let account = account_key(origin, &user.id);
        core.db.write(|db| db.bind_account(&account, now())).map_err(|e| e.to_string())?;
        let remote = self.gate.connect_from(origin, token, &self.device);
        core.device = self.device.clone();
        core.store.set_fetcher(media_fetcher(remote.clone(), core.store.clone()));
        core.remote = Some(remote);
        let store = core.store.clone();
        let _ = std::thread::Builder::new().name("takes-evict".into()).spawn(move || {
            let _ = store.evict(&[MediaKind::Preview, MediaKind::Proxy, MediaKind::Picture], MEDIA_CACHE_BYTES);
        });
        Ok(Arc::new(core))
    }

    /// Starts the sync loop of `core` (when the Host runs loops and the account has a server).
    fn start_loop(self: &Arc<Self>, core: &Arc<Core>) -> Option<SyncHandle> {
        if !self.start_sync || core.remote.is_none() {
            return None;
        }
        let timing = *self.sync_timing.lock().unwrap_or_else(|e| e.into_inner());
        let (wake, rx) = mpsc::channel();
        // the laptop's worker: it wakes the sync loop after each of its steps, and the loop wakes it after each round
        let pull = wake.clone();
        let work = Worker::start(core.clone(), self.emit.clone(), Box::new(move || {
            let _ = pull.send(());
        }), self.flow.clone()).map(Arc::new);
        let weak = Arc::downgrade(self);
        let mine = core.clone();
        let mut engine = SyncEngine::new(core.clone(), self.emit.clone()).with_timing(timing).on_link(move |link| {
            if let Some(shared) = weak.upgrade() {
                shared.link_changed(&mine, link);
            }
        });
        let weak = Arc::downgrade(self);
        let mine = core.clone();
        engine = engine.on_me(move |user| {
            if let Some(shared) = weak.upgrade() {
                shared.user_changed(&mine, user);
            }
        });
        if let Some(work) = &work {
            engine = engine.after_round(work.kicker());
        }
        let engine = Arc::new(engine);
        let weak = Arc::downgrade(self);
        let mine = core.clone();
        let on_expired: Box<dyn Fn() + Send> = Box::new(move || {
            if let Some(shared) = weak.upgrade() {
                shared.expire(Some(&mine));
            }
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (runner, run_stop) = (engine.clone(), stop.clone());
        std::thread::Builder::new().name("takes-sync".into()).spawn(move || runner.run(run_stop, rx, on_expired)).ok()?;
        Some(SyncHandle { engine, stop, wake, work })
    }

    /// The loop of `core` reached or lost the server: stored and told to the web view while `core` is the open one.
    fn link_changed(&self, core: &Arc<Core>, link: Link) {
        {
            let mut inner = self.lock();
            if !is_current(&inner, Some(core)) {
                return;
            }
            inner.link = link;
        }
        (self.emit)(Event::Session(self.auth_state()));
    }

    /// The server's word on who is signed in (each sync round). A role, a name or an address that changed there is
    /// stored and told to the web view while `core` is the open account, so the Manage pages come or go without a
    /// new sign-in. Another person's id is never taken.
    fn user_changed(&self, core: &Arc<Core>, user: UserView) {
        let server = {
            let mut inner = self.lock();
            if !is_current(&inner, Some(core)) {
                return;
            }
            match &inner.user {
                Some(have) if have.id == user.id && (have.role != user.role || have.name != user.name || have.email != user.email) => {}
                _ => return,
            }
            inner.user = Some(user.clone());
            inner.server.clone()
        };
        let _ = self.write_settings(server.as_deref(), Some(&user));
        (self.emit)(Event::Session(self.auth_state()));
    }

    /// Stops the open account's loop (with `only`: only when that `Core` is the open one). False when `only` is not.
    fn stop_sync(&self, only: Option<&Arc<Core>>) -> bool {
        let handle = {
            let mut inner = self.lock();
            if !is_current(&inner, only) {
                return false;
            }
            inner.sync.take()
        };
        if let Some(h) = handle {
            h.stop();
        }
        true
    }

    /// Opens the account first; only then is the token stored. Anything failing closes the new server session.
    /// A session that was open before (another person, or the same person again) is ended once the new one is
    /// stored: its loop stops before the swap, its keychain entry goes (unless the new token just replaced it) and the
    /// server is told, best effort.
    fn start_session(self: &Arc<Self>, origin: &str, session: SessionView) -> Result<AuthState, String> {
        let SessionView { token, user } = session;
        let close = || {
            let _ = self.gate.connect(origin, &token).sign_out();
        };
        let core = match self.open_account(origin, &user, &token) {
            Ok(core) => core,
            Err(e) => {
                close();
                return Err(e);
            }
        };
        // the composer's models before the first loop round (best effort: the loop stores them too)
        if let Some(remote) = &core.remote {
            if let Ok(text) = models_json(remote.as_ref()) {
                let _ = core.db.write(|db| db.state_set(MODELS_KEY, &text));
            }
        }
        let account = account_key(origin, &user.id);
        if self.keychain.set(&account, &token).is_err() {
            close();
            return Err(NOT_SAVED.to_string());
        }
        if self.write_settings(Some(origin), Some(&user)).is_err() {
            let _ = self.keychain.delete(&account);
            close();
            return Err(NOT_SAVED.to_string());
        }
        self.stop_sync(None);
        let previous = {
            let mut inner = self.lock();
            let previous = match (&inner.server, &inner.user) {
                (Some(old_origin), Some(old_user)) => Some((
                    account_key(old_origin, &old_user.id),
                    inner.core.as_ref().and_then(|c| c.remote.clone()),
                )),
                _ => None,
            };
            inner.server = Some(origin.to_string());
            inner.user = Some(user);
            inner.sync = self.start_loop(&core);
            inner.core = Some(core);
            inner.link = Link::Online;
            previous
        };
        if let Some((old_account, old_remote)) = previous {
            if old_account != account {
                let _ = self.keychain.delete(&old_account);
            }
            if let Some(old_remote) = old_remote {
                let _ = old_remote.sign_out();
            }
        }
        self.carry_on_drive();
        Ok(self.auth_state())
    }

    /// Closes the open account locally (with `only`: only when that `Core` is the open one, else `None`): its loop
    /// stops, the keychain entry and the `user` of `settings.json` go, the files stay.
    fn end_session(&self, only: Option<&Arc<Core>>) -> Option<Result<(), String>> {
        let (server, user, handle) = {
            let mut inner = self.lock();
            if !is_current(&inner, only) {
                return None;
            }
            inner.core = None;
            (inner.server.clone(), inner.user.take(), inner.sync.take())
        };
        if let Some(h) = handle {
            h.stop();
        }
        let Some(user) = user else { return Some(Ok(())) };
        let removed = match &server {
            Some(origin) => self.keychain.delete(&account_key(origin, &user.id)).map_err(|_| NOT_REMOVED.to_string()),
            None => Ok(()),
        };
        // without the keychain entry nothing resumes, so a failed write here signs nobody back in
        let _ = self.write_settings(server.as_deref(), None);
        Some(removed)
    }

    fn settings_path(&self) -> PathBuf {
        self.data_dir.join(SETTINGS)
    }

    fn read_settings(&self) -> Map<String, Value> {
        std::fs::read_to_string(self.settings_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Sets (or removes) `server` and `user`, keeping any other key; written whole through a temporary file.
    fn write_settings(&self, server: Option<&str>, user: Option<&UserView>) -> Result<(), String> {
        let mut m = self.read_settings();
        match server {
            Some(s) => m.insert("server".into(), Value::String(s.to_string())),
            None => m.remove("server"),
        };
        match user {
            Some(u) => m.insert("user".into(), serde_json::to_value(u).map_err(|e| e.to_string())?),
            None => m.remove("user"),
        };
        let text = serde_json::to_string_pretty(&Value::Object(m)).map_err(|e| e.to_string())?;
        write_whole(&self.settings_path(), text.as_bytes()).map_err(|e| e.to_string())
    }
}

/// The device id kept in `settings.json` (32 hex characters); made and written when the file has none. Every other
/// key of the file stays as it is.
fn device_id(settings: &Path) -> Result<String, String> {
    let mut m = std::fs::read_to_string(settings)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default();
    let is_id = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(id) = m.get("device").and_then(Value::as_str).filter(|s| is_id(s)) {
        return Ok(id.to_string());
    }
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    let id: String = b.iter().map(|x| format!("{x:02x}")).collect();
    m.insert("device".into(), Value::String(id.clone()));
    let text = serde_json::to_string_pretty(&Value::Object(m)).map_err(|e| e.to_string())?;
    write_whole(settings, text.as_bytes()).map_err(|e| format!("The app could not write its settings: {e}"))?;
    Ok(id)
}

fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
