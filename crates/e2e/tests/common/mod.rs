//! The world of an end-to-end test: one tokio runtime holding the team server (workers on) and the provider stand-in,
//! and laptops: `Host`s in server mode talking HTTP to that server, driven by hand from the test thread (no sync
//! thread runs, so every step happens when the test says).

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use takes_app_core::{Core, DrainReport, Event, GenerateRequest, HttpGate, Host, Keychain, MemoryKeychain, RemoteError, SyncEngine};
use takes_client_db::{Filter, Row};
use takes_core::tile::{decode_tiles, TileRecord};
use takes_server::auth::Role;
use takes_server::testutil::{app_with, StatusCode, TestApp, Value};

/// The made-up key the stand-in of `keys_world` takes. Long, so the last four characters a manager sees of it say
/// nothing of the rest.
pub const STANDIN_KEY: &str = "e2e-mgr-standin-key-5R7T";

/// Unix seconds (the laptop's clock).
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// A temporary folder whose path has a space in it, like the project's.
pub fn folder() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("takes e2e ").tempdir().expect("a temporary folder")
}

/// A random text (passwords in these tests are generated, never written down).
pub fn random_text() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// The server (workers on) and the provider stand-in, in one multi-thread runtime.
pub struct World {
    app: Option<TestApp>,
    pub rt: tokio::runtime::Runtime,
    /// The stand-in's API and file host, as `127.0.0.1:<port>`.
    pub standin: Vec<String>,
    /// `keys_world`'s own stand-in (started before the server) and the folder of its videos.
    own_standin: Option<(takes_standin::Standin, tempfile::TempDir)>,
}

/// A server on a throwaway database with its workers running, routed to a stand-in whose jobs take `job_ms`.
pub fn world(job_ms: u64) -> World {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().expect("a runtime");
    let (app, standin) = rt.block_on(async {
        // ffmpeg in a debug build on a busy machine: give a job more than the harness's 5 s
        let mut app = app_with(|c| c.job_timeout = Duration::from_secs(60)).await;
        let s = app.with_standin(job_ms).await;
        let standin = [&s.api, &s.files].iter().map(|a| a.trim_start_matches("http://").to_string()).collect::<Vec<_>>();
        app.start_workers();
        (app, standin)
    });
    World { app: Some(app), rt, standin, own_standin: None }
}

/// A server (workers on) whose provider addresses (`TAKES_REVANA_URL`, `TAKES_KIE_URL`, `TAKES_KIE_UPLOAD_URL`) are a
/// stand-in's that takes `STANDIN_KEY` (jobs of `job_ms`), with no provider account yet: the keys are added through the
/// app, as a manager adds them. The server's public address is its own, so the invite links it writes point at it. A
/// request on an account that cannot take it (a refused key) waits ten minutes instead of the harness's two seconds.
pub fn keys_world(job_ms: u64) -> World {
    keys_world_with(job_ms, |_| {})
}

/// `keys_world`, after `f` changed the server's settings.
pub fn keys_world_with(job_ms: u64, f: impl FnOnce(&mut takes_server::Config)) -> World {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().expect("a runtime");
    let (app, own, standin) = rt.block_on(async {
        let videos = tempfile::Builder::new().prefix("standin ").tempdir().expect("a folder for the stand-in's videos");
        let tall = takes_server::testutil::tiny_mp4(videos.path(), 1, 720, 1280, false).await;
        let wide = takes_server::testutil::tiny_mp4(videos.path(), 1, 1280, 720, false).await;
        let s = takes_standin::serve(takes_standin::Options {
            api: "127.0.0.1:0".parse().expect("an address"),
            files: "127.0.0.1:0".parse().expect("an address"),
            samples: vec![tall, wide],
            job_ms,
            key: STANDIN_KEY.to_string(),
        })
        .await
        .expect("the stand-in starts");
        let listen = free_address();
        let api = s.api.clone();
        let mut app = app_with(|c| {
            // ffmpeg in a debug build on a busy machine: give a job more than the harness's 5 s
            c.job_timeout = Duration::from_secs(60);
            c.ops_wait = Duration::from_secs(600);
            c.listen = listen;
            c.public_url = format!("http://{listen}");
            c.revana_url = api.clone();
            c.kie_url = api.clone();
            c.kie_upload_url = api.clone();
            f(c);
        })
        .await;
        app.start_workers();
        let standin = [&s.api, &s.files].iter().map(|a| a.trim_start_matches("http://").to_string()).collect::<Vec<_>>();
        (app, (s, videos), standin)
    });
    World { app: Some(app), rt, standin, own_standin: Some(own) }
}

/// A free address on this computer for a server to listen on, never one of the development stack's ports.
fn free_address() -> std::net::SocketAddr {
    loop {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = probe.local_addr().expect("its address");
        if !matches!(address.port(), 8787..=8789 | 9223 | 9224) {
            return address;
        }
    }
}

impl World {
    pub fn app(&self) -> &TestApp {
        self.app.as_ref().expect("the server")
    }

    /// `http://127.0.0.1:<port>` (the same after a restart).
    pub fn base(&self) -> String {
        self.app().base.clone()
    }

    /// An editor invite for `email`, as a link to this server. The server writes links with its configured public
    /// address; the test server listens on a free port, so the link is made to point there.
    pub fn invite(&self, email: &str) -> String {
        let app = self.app();
        let link = self
            .rt
            .block_on(takes_server::admin::create_invite(&app.db, &app.state.cfg, email, Role::Editor, None))
            .expect("an invite");
        let token = link.rsplit('/').next().expect("the invite token");
        format!("{}/invite/{token}", app.base)
    }

    /// Stops the server (its database, media folder and the stand-in stay).
    pub fn stop_server(&mut self) {
        let app = self.app.as_mut().expect("the server");
        self.rt.block_on(app.stop_server());
    }

    /// Starts the server again on the same database, media folder and port, with its workers.
    pub fn start_server(&mut self) {
        let app = self.app.as_mut().expect("the server");
        self.rt.block_on(app.start_server());
        // the workers are tasks of the server's runtime
        let _inside = self.rt.enter();
        app.start_workers();
    }

    /// Waits for the server's generation `id` to reach `state`; its row.
    pub fn wait_state(&self, id: &str, state: u8, within: Duration) -> Value {
        self.rt.block_on(self.app().wait_state(id, state, within))
    }

    /// The server's `created_at` of generation `id`, in epoch milliseconds.
    pub fn created_ms(&self, id: &str) -> i64 {
        self.rt
            .block_on(
                sqlx::query_scalar::<_, i64>("SELECT (extract(epoch FROM created_at) * 1000)::bigint FROM generations WHERE id = $1::uuid")
                    .bind(id)
                    .fetch_one(&self.app().db),
            )
            .expect("the generation's time")
    }

    /// The server's short id of generation `id` (the one its Drive archive files carry).
    pub fn short_id(&self, id: &str) -> String {
        self.rt
            .block_on(sqlx::query_scalar::<_, String>("SELECT short_id FROM generations WHERE id = $1::uuid").bind(id).fetch_one(&self.app().db))
            .expect("the generation's short id")
    }

    /// How many generations the server holds with this `client_key`.
    pub fn count_with_key(&self, client_key: &str) -> i64 {
        self.rt
            .block_on(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM generations WHERE client_key = $1").bind(client_key).fetch_one(&self.app().db))
            .expect("a count")
    }

    /// The server's original MP4 of generation `id`.
    pub fn original(&self, id: &str) -> Vec<u8> {
        let uuid = uuid::Uuid::parse_str(id).expect("a generation id");
        std::fs::read(takes_server::worker::original_path(self.app().media.path(), uuid)).expect("the server's original")
    }

    /// How many reference files the server keeps.
    pub fn ref_files(&self) -> i64 {
        self.rt
            .block_on(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ref_files").fetch_one(&self.app().db))
            .expect("a count")
    }

    /// Puts the person with `email` in the server project `project`.
    pub fn add_member(&self, project: &str, email: &str) {
        let uuid = uuid::Uuid::parse_str(project).expect("a project id");
        self.rt.block_on(takes_server::admin::add_member(&self.app().db, uuid, email)).expect("add the member");
    }

    /// Adds the Kie-shape account `standin-kie` on the same stand-in (Kie's list prices, 0.005 USD per credit) as the
    /// last entry of the model's list: the fallback when the Revana shape is busy.
    pub fn add_kie_fallback(&mut self) {
        let app = self.app.as_mut().expect("the server");
        self.rt.block_on(async {
            // the stand-in already runs, so its job time stays as `world` set it
            app.with_standin_kie(0).await;
            takes_server::admin::set_route(&app.db, "seedance-2.5", "standin").await.expect("the Revana shape first again");
        });
    }

    /// Puts the Kie-shape account (`add_kie_fallback`) first in the model's list.
    pub fn kie_first(&self) {
        self.rt.block_on(takes_server::admin::set_route(&self.app().db, "seedance-2.5", "standin-kie")).expect("the Kie shape first");
    }

    /// Sets the person's own spending limit for one day or one month.
    pub fn set_person_limit(&self, email: &str, period: takes_server::budgets::Period, usd: f64) {
        let db = &self.app().db;
        self.rt
            .block_on(takes_server::admin::set_budget(db, takes_server::budgets::Scope::User, Some(email), period, usd))
            .expect("the limit is set");
    }

    /// Switches the person off on the server, as `takes-server user disable` does: (sessions ended, requests cancelled).
    pub fn switch_off(&self, email: &str) -> (u64, u64) {
        self.rt.block_on(takes_server::admin::disable_user(&self.app().db, email)).expect("switched off")
    }

    /// The provider (`revana` or `kie`) that has the server's generation `id`.
    pub fn provider_of(&self, id: &str) -> String {
        self.rt
            .block_on(sqlx::query_scalar::<_, String>("SELECT provider FROM generations WHERE id = $1::uuid").bind(id).fetch_one(&self.app().db))
            .expect("the generation's provider")
    }

    /// The server's ledger rows of generation `id`, in order: (kind, amount in USD, detail).
    pub fn ledger_of(&self, id: &str) -> Vec<(String, f64, Value)> {
        self.rt
            .block_on(
                sqlx::query_as::<_, (String, f64, Value)>(
                    "SELECT kind, amount_usd::float8, detail FROM usage_ledger WHERE generation_id = $1::uuid ORDER BY id",
                )
                .bind(id)
                .fetch_all(&self.app().db),
            )
            .expect("the ledger rows")
    }

    /// Every ledger row on the server.
    pub fn ledger_rows(&self) -> i64 {
        self.rt.block_on(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM usage_ledger").fetch_one(&self.app().db)).expect("a count")
    }

    /// An account made on the server, as `takes-server user add` makes one; returns its password (generated).
    pub fn person(&self, email: &str, name: &str, role: Role) -> String {
        let password = random_text();
        self.rt.block_on(takes_server::admin::create_user(&self.app().db, email, name, role, &password)).expect("the account");
        password
    }

    /// One call by plain HTTP (no app in between): `method` on `path` with `token` and an optional JSON body; the status
    /// and the answer's JSON (`null` for an empty body).
    pub fn http(&self, method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> (StatusCode, Value) {
        let app = self.app();
        self.rt.block_on(async {
            match body {
                Some(b) => app.send_json(method, path, token, b).await,
                None => app.call(method, path, token).await,
            }
        })
    }

    /// The provider account (its id) that has the server's generation `id`.
    pub fn account_of(&self, id: &str) -> String {
        self.rt
            .block_on(
                sqlx::query_scalar::<_, String>("SELECT provider_account_id::text FROM generations WHERE id = $1::uuid").bind(id).fetch_one(&self.app().db),
            )
            .expect("the generation's account")
    }

    /// The model `seedance-2.5`'s list of accounts as `takes-server route list` prints it: `<n> <label> <provider> on|off`.
    pub fn routes(&self) -> Vec<String> {
        self.rt.block_on(takes_server::admin::list_routes(&self.app().db, "seedance-2.5")).expect("the route")
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // the server's pools and tasks are dropped inside their runtime; the database goes with the TestApp
        let _inside = self.rt.enter();
        drop(self.app.take());
        drop(self.own_standin.take());
    }
}

pub type Events = Arc<Mutex<Vec<Event>>>;

/// One computer running the app against the server: a `Host` in server mode with the HTTP gate and a keychain in
/// memory; its sync loop is off (`sync_until` drives it).
pub struct Laptop {
    pub host: Host,
    pub dir: PathBuf,
    pub events: Events,
    server: String,
    keychain: Arc<MemoryKeychain>,
}

/// A laptop whose data folder is `dir`, pointed at `server`.
pub fn laptop(server: &str, dir: &Path) -> Laptop {
    open_laptop(server, dir, Arc::new(MemoryKeychain::default()))
}

fn open_laptop(server: &str, dir: &Path, keychain: Arc<MemoryKeychain>) -> Laptop {
    let args: Vec<String> = ["app.exe", "--server", server].iter().map(|a| a.to_string()).collect();
    let config = takes_app_core::parse_config(&args, &|_| None, dir);
    let events: Events = Default::default();
    let sink = events.clone();
    let emit: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(move |e| sink.lock().expect("the events").push(e));
    let host = Host::open(config, dir.to_path_buf(), dir.join("downloads"), "Tavio Generator", keychain.clone(), Arc::new(HttpGate::new()), emit, false)
        .expect("the app opens");
    Laptop { host, dir: dir.to_path_buf(), events, server: server.to_string(), keychain }
}

/// A laptop that was closed: what it needs to open again (its folder and its keychain).
pub struct Closed {
    dir: PathBuf,
    server: String,
    keychain: Arc<MemoryKeychain>,
}

impl Closed {
    /// Starts the app again: it resumes the saved session without the network.
    pub fn open(self) -> Laptop {
        open_laptop(&self.server, &self.dir, self.keychain)
    }
}

impl Laptop {
    /// Joins with the invite link; returns the password it chose (generated).
    pub fn join(&self, link: &str, name: &str) -> String {
        let password = random_text();
        let state = self.host.accept_invite(link, name, &password).expect("the invite is taken");
        assert!(state.signed_in, "{state:?}");
        password
    }

    pub fn sign_in(&self, email: &str, password: &str) {
        let state = self.host.sign_in(&self.server, email, password).expect("signed in");
        assert!(state.signed_in, "{state:?}");
    }

    /// Quits the app (the Host is dropped).
    pub fn close(self) -> Closed {
        let Laptop { host, dir, server, keychain, .. } = self;
        drop(host);
        Closed { dir, server, keychain }
    }

    pub fn core(&self) -> Arc<Core> {
        self.host.core().expect("someone is signed in")
    }

    /// The open account's session token, from this laptop's keychain: for calls a test makes by plain HTTP as this
    /// laptop's own session.
    pub fn token(&self) -> String {
        let state = self.host.auth_state();
        let (server, user) = (state.server.expect("a server"), state.user.expect("someone is signed in"));
        self.keychain.get(&format!("{server}|{}", user.id)).expect("the keychain answers").expect("a saved session")
    }

    /// An engine for the open account whose events land in `events`.
    pub fn engine(&self) -> SyncEngine {
        let sink = self.events.clone();
        SyncEngine::new(self.core(), Arc::new(move |e| sink.lock().expect("the events").push(e)))
    }

    pub fn pull(&self) -> Result<bool, RemoteError> {
        self.engine().pull_once()
    }

    pub fn drain(&self) -> Result<DrainReport, RemoteError> {
        self.engine().drain_once(now())
    }

    /// Rounds of pull, drain and poster fetch (64), by hand, until `what` holds; panics after `within` with the last
    /// errors.
    pub fn sync_until(&self, what: impl Fn(&Core) -> bool, within: Duration) {
        let core = self.core();
        let engine = self.engine();
        let deadline = Instant::now() + within;
        let mut errors: Vec<String> = Vec::new();
        loop {
            if let Err(e) = engine.pull_once() {
                errors.push(format!("pull: {e:?}"));
            }
            if let Err(e) = engine.drain_once(now()) {
                errors.push(format!("drain: {e:?}"));
            }
            if let Err(e) = engine.fetch_posters_once(64) {
                errors.push(format!("posters: {e:?}"));
            }
            if what(&core) {
                return;
            }
            if Instant::now() >= deadline {
                let last = &errors[errors.len().saturating_sub(3)..];
                panic!("not reached within {within:?}; last errors {last:?}; videos {:?}", videos(&core));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// One round of pull, drain and poster fetch.
    pub fn sync_once(&self) {
        self.sync_until(|_| true, Duration::ZERO);
    }

    /// One Generate press in text mode (9:16) at this moment; the new row's id.
    pub fn generate_text(&self, project: i64, prompt: &str) -> i64 {
        self.generate_text_at(project, prompt, now())
    }

    /// `generate_text` with the laptop's clock reading `at` (unix seconds).
    pub fn generate_text_at(&self, project: i64, prompt: &str, at: i64) -> i64 {
        self.generate_with_at(project, prompt, serde_json::json!({"aspect_ratio": "9:16"}), at)
    }

    /// One Generate press in text mode with these settings at this moment; the new row's id.
    pub fn generate_with(&self, project: i64, prompt: &str, params: Value) -> i64 {
        self.generate_with_at(project, prompt, params, now())
    }

    /// One Generate press in text mode of 5 s at 480p (9:16), as an editor picks it to stay within a small limit (ruling
    /// C17: the default 10 s would hold 0.90 USD); the new row's id.
    pub fn generate_short(&self, project: i64, prompt: &str) -> i64 {
        self.generate_with(project, prompt, serde_json::json!({"aspect_ratio": "9:16", "duration": 5, "resolution": "480p"}))
    }

    fn generate_with_at(&self, project: i64, prompt: &str, params: Value, at: i64) -> i64 {
        let req = GenerateRequest {
            project_id: project,
            model: "seedance-2.5".into(),
            mode: "text".into(),
            prompt: prompt.into(),
            params: params.as_object().cloned().unwrap_or_default(),
            refs: Vec::new(),
        };
        let made = self.core().generate(&req, at).expect("Generate");
        made.id.unwrap_or_else(|| panic!("the request was refused: {:?}", made.problem.map(|p| p.message)))
    }
}

impl Laptop {
    /// One Generate press in reference mode with one picture (the same 720x1280 picture every time); the new row's id.
    pub fn generate_with_image(&self, project: i64, prompt: &str) -> i64 {
        let core = self.core();
        let picture = core.ref_add_bytes("start.png", &takes_server::testutil::png(720, 1280), now()).expect("the picture is added");
        let req = GenerateRequest {
            project_id: project,
            model: "seedance-2.5".into(),
            mode: "refs".into(),
            prompt: prompt.into(),
            params: serde_json::json!({"aspect_ratio": "9:16"}).as_object().cloned().unwrap_or_default(),
            refs: vec![takes_app_core::RefPick { role: "image".into(), ref_id: picture.id }],
        };
        let made = core.generate(&req, now()).expect("Generate");
        made.id.unwrap_or_else(|| panic!("the request was refused: {:?}", made.problem.map(|p| p.message)))
    }
}

/// Every local video, oldest id first.
pub fn videos(core: &Core) -> Vec<Row> {
    let ids: Vec<i64> = core
        .db
        .read(|db| {
            let mut st = db.conn().prepare("SELECT id FROM generations ORDER BY id")?;
            let ids = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
            Ok(ids)
        })
        .expect("the local videos");
    core.rows(&ids).expect("the rows")
}

pub fn row(core: &Core, id: i64) -> Row {
    core.rows(&[id]).expect("the row").pop().unwrap_or_else(|| panic!("no local video {id}"))
}

/// The server's id of a local video, once it was sent or pulled.
pub fn server_id(core: &Core, id: i64) -> Option<String> {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT server_id FROM generations WHERE id = ?1", [id], |r| r.get(0))?))
        .expect("the server id")
}

/// The server's id of a local project.
pub fn project_server_id(core: &Core, id: i64) -> String {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT server_id FROM projects WHERE id = ?1", [id], |r| r.get::<_, Option<String>>(0))?))
        .expect("the project's server id")
        .expect("the project is on the server")
}

/// The `client_key` a local request was sent with.
pub fn client_key(core: &Core, id: i64) -> String {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT client_key FROM generations WHERE id = ?1", [id], |r| r.get::<_, Option<String>>(0))?))
        .expect("the client key")
        .expect("a request made here has a client key")
}

/// The tile the wall shows for video `id` of `project`.
pub fn tile(core: &Core, project: i64, id: i64) -> TileRecord {
    let all = Filter { query: String::new(), since: None, hide_failed: false, downloaded_only: false };
    let bytes = core.tiles_for(project, &all, &[id]).expect("the tile");
    decode_tiles(&bytes).expect("tiles decode").into_iter().find(|t| i64::from(t.id) == id).expect("the video's tile")
}

/// True when the video is finished here: done, and its poster is in the local store.
pub fn finished(core: &Core, id: i64) -> bool {
    let r = row(core, id);
    r.status == 2 && r.poster.is_some()
}

/// Every text and blob cell of every table of the local database holding one of `words` (case-insensitive), as
/// `table.column: word`.
pub fn provider_words(core: &Core, words: &[String]) -> Vec<String> {
    core.db
        .read(|db| {
            let conn = db.conn();
            let tables: Vec<String> = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            assert!(tables.len() >= 8, "every table is read: {tables:?}");
            let mut hits = Vec::new();
            for table in &tables {
                let mut st = conn.prepare(&format!("SELECT * FROM \"{}\"", table.replace('"', "\"\"")))?;
                let columns: Vec<String> = st.column_names().iter().map(|c| c.to_string()).collect();
                let mut rows = st.query([])?;
                while let Some(r) = rows.next()? {
                    for (i, column) in columns.iter().enumerate() {
                        let text = match r.get_ref(i)? {
                            rusqlite::types::ValueRef::Text(b) | rusqlite::types::ValueRef::Blob(b) => String::from_utf8_lossy(b).to_lowercase(),
                            _ => continue,
                        };
                        for word in words {
                            if text.contains(word.as_str()) {
                                hits.push(format!("{table}.{column}: {word}"));
                            }
                        }
                    }
                }
            }
            Ok(hits)
        })
        .expect("the local database is read")
}
