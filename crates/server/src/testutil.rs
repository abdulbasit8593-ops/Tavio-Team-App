//! The server's test harness (feature `test-util`): a throwaway database per test and a server on a free port.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use sqlx::postgres::PgPoolOptions;
use takes_providers::{FetchMax, Job, OutFile, OutKind, Poll, Provider, ProviderError, RefLimits, RefUpload, Uploaded};
use sqlx::{Connection, PgConnection, PgPool};

use uuid::Uuid;

use crate::auth::Role;
use crate::{admin, start, AppState, Config, Running};

pub use axum::http::StatusCode;
pub use serde_json::{json, Value};

/// The list prices of `seedance-2.5` on Revana (USD per second), set by `route_to` and `with_standin`.
pub const LIST_PER_SECOND: &[(&str, f64)] = &[("480p", 0.09), ("720p", 0.21)];
/// Revana's input-video prices (USD per second of input video), set with `LIST_PER_SECOND`.
pub const LIST_VIDEO_INPUT: &[(&str, f64)] = &[("480p", 0.06), ("720p", 0.15)];

/// A model's prices on one provider: USD per output second and per second of input video, by resolution.
#[derive(Clone, Copy, Debug)]
pub struct Prices<'a> {
    pub per_second: &'a [(&'a str, f64)],
    pub video_input: &'a [(&'a str, f64)],
}

/// Revana's list prices of `seedance-2.5` (`LIST_PER_SECOND`, `LIST_VIDEO_INPUT`).
pub const REVANA_PRICES: Prices<'static> = Prices { per_second: LIST_PER_SECOND, video_input: LIST_VIDEO_INPUT };
/// Kie's list prices of `seedance-2.5`: 0.14 / 0.315 per second, input video 0.085 / 0.19.
pub const KIE_PRICES: Prices<'static> = Prices { per_second: &[("480p", 0.14), ("720p", 0.315)], video_input: &[("480p", 0.085), ("720p", 0.19)] };
/// The provider-only options Kie has (a `FakeProvider` of Kie's shape gets them with `with_caps`).
pub const KIE_CAPS: &[&str] = &["return_last_frame", "web_search"];
/// Kie's reference limits (picture 30 MB, video 200 MB, sound 15 MB).
pub const KIE_REF_LIMITS: RefLimits = RefLimits { image_bytes: 30_000_000, video_bytes: 200_000_000, audio_bytes: 15_000_000 };

/// Where `route_to_as` puts an account in the model's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// First (`route set`).
    First,
    /// Last (`route add`): the fallback.
    Last,
}

pub const NO_POSTGRES: &str = "Postgres is not running. Start it with: node tools/pg/pg.mjs up";

/// The server's clock in milliseconds since 1970.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The repository root (the server crate sits at `<repo>/crates/server`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// The portable Postgres's admin URL from `<root>/dev-data/pg/url.txt`; `None` when it is not initialised.
pub fn read_admin_url(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("dev-data").join("pg").join("url.txt")).ok()?;
    Some(text.trim().to_string()).filter(|s| !s.is_empty())
}

/// The admin URL from `TAKES_TEST_PG`, else from the repository's `dev-data/pg/url.txt`.
pub fn admin_url() -> String {
    std::env::var("TAKES_TEST_PG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| read_admin_url(&repo_root()))
        .unwrap_or_else(|| panic!("{NO_POSTGRES}"))
}

/// The same URL pointing at another database on that server.
fn with_database(url: &str, name: &str) -> String {
    let (base, query) = match url.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (url, None),
    };
    let after_scheme = base.find("://").map_or(0, |i| i + 3);
    let prefix = match base[after_scheme..].find('/') {
        Some(i) => &base[..after_scheme + i],
        None => base,
    };
    match query {
        Some(q) => format!("{prefix}/{name}?{q}"),
        None => format!("{prefix}/{name}"),
    }
}

/// The database name of a URL made by `with_database`.
fn database_of(url: &str) -> &str {
    let base = url.split('?').next().unwrap_or(url);
    base.rsplit('/').next().unwrap_or("")
}

fn is_test_name(name: &str) -> bool {
    name.len() == 24
        && name.starts_with("takes_t_")
        && name[8..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A new empty database `takes_t_<16 hex>`, migrated, and a small pool on it. Drop it with `drop_db`.
pub async fn test_db() -> (PgPool, String) {
    test_db_at(&admin_url()).await
}

/// `test_db` against the server at `admin` (an admin URL).
pub async fn test_db_at(admin: &str) -> (PgPool, String) {
    let mut conn = PgConnection::connect(admin).await.unwrap_or_else(|_| panic!("{NO_POSTGRES}"));
    let name = format!("takes_t_{}", &uuid::Uuid::new_v4().simple().to_string()[..16]);
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .execute(&mut conn)
        .await
        .expect("create the test database");
    let _ = conn.close().await;
    let url = with_database(admin, &name);
    // a step that fails after the database exists must not leave it behind
    match prepare(&url).await {
        Ok(pool) => (pool, url),
        Err(e) => {
            drop_db(&url).await;
            panic!("{e}");
        }
    }
}

/// Like `test_db`, with only the first `migrations` migrations applied: an older server's database, for testing that
/// the later migrations carry its rows over. `crate::connect` on its URL runs the rest. Drop it with `drop_db`.
pub async fn test_db_until(migrations: usize) -> (PgPool, String) {
    let admin = admin_url();
    let mut conn = PgConnection::connect(&admin).await.unwrap_or_else(|_| panic!("{NO_POSTGRES}"));
    let name = format!("takes_t_{}", &uuid::Uuid::new_v4().simple().to_string()[..16]);
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .execute(&mut conn)
        .await
        .expect("create the test database");
    let _ = conn.close().await;
    let url = with_database(&admin, &name);
    let older = sqlx::migrate::Migrator::with_migrations(crate::db::migrator().iter().take(migrations).cloned().collect());
    let pool = match PgPoolOptions::new().max_connections(5).connect(&url).await {
        Ok(pool) => pool,
        Err(e) => {
            drop_db(&url).await;
            panic!("connect to the test database: {e}");
        }
    };
    if let Err(e) = older.run(&pool).await {
        pool.close().await;
        drop_db(&url).await;
        panic!("migrate the test database to {migrations}: {e}");
    }
    (pool, url)
}

async fn prepare(url: &str) -> Result<PgPool, String> {
    crate::connect(url).await?.close().await;
    PgPoolOptions::new().max_connections(5).connect(url).await.map_err(|e| format!("connect to the test database: {e}"))
}

/// Drops a database made by `test_db`, closing its connections. Refuses any other name.
pub async fn drop_db(url: &str) {
    let name = database_of(url);
    assert!(is_test_name(name), "drop_db only drops takes_t_<16 hex> databases");
    let mut conn = PgConnection::connect(&admin_url()).await.unwrap_or_else(|_| panic!("{NO_POSTGRES}"));
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)")))
        .execute(&mut conn)
        .await
        .expect("drop the test database");
    let _ = conn.close().await;
}

/// An account made by `TestApp::user`; `token` is a live session.
#[derive(Clone, Debug)]
pub struct TestUser {
    pub id: Uuid,
    pub email: String,
    pub token: String,
}

/// A server on its own database and media folder; both are removed when it is dropped.
pub struct TestApp {
    pub base: String,
    pub db: PgPool,
    pub state: AppState,
    pub http: reqwest::Client,
    pub media: tempfile::TempDir,
    cfg: Config,
    running: Option<Running>,
    /// The provider stand-in made by `with_standin`, the folder its sample videos are in, and those videos.
    standin: Option<(takes_standin::Standin, tempfile::TempDir, Vec<PathBuf>)>,
    /// Adapters put in by `route_to`, put in again by `start_server`.
    routed: Mutex<Vec<(Uuid, Arc<dyn Provider>)>>,
}

pub async fn app() -> TestApp {
    app_with(|_| {}).await
}

/// Like `app`, after `f` changed the settings. Workers stay off.
pub async fn app_with(f: impl FnOnce(&mut Config)) -> TestApp {
    let (db, url) = test_db().await;
    let media = tempfile::tempdir().expect("a media folder");
    let mut cfg = Config::for_tests(url, media.path().to_path_buf());
    f(&mut cfg);
    let running = start(cfg.clone(), false).await.expect("start the server");
    // a restart binds the same port, so the base URL stays valid
    cfg.listen = running.base.trim_start_matches("http://").parse().expect("the listening address");
    let http = reqwest::Client::builder().no_proxy().build().expect("an HTTP client");
    TestApp { base: running.base.clone(), db, state: running.state.clone(), http, media, cfg, running: Some(running), standin: None, routed: Mutex::new(Vec::new()) }
}

impl TestApp {
    /// Stops the server; the database and the media folder stay.
    pub async fn stop_server(&mut self) {
        if let Some(r) = self.running.take() {
            r.stop().await;
        }
    }

    /// Starts the server again on the same database, media folder and port.
    pub async fn start_server(&mut self) {
        self.stop_server().await;
        let running = start(self.cfg.clone(), false).await.expect("restart the server");
        self.base = running.base.clone();
        self.state = running.state.clone();
        self.running = Some(running);
        for (account, p) in self.routed.lock().expect("the routed adapters").iter() {
            self.state.providers.set_adapter(*account, p.clone());
        }
    }

    /// Starts the generation workers (`cfg.workers` of them) on the running server.
    pub fn start_workers(&mut self) {
        self.running.as_mut().expect("a running server").start_workers();
    }

    /// The generation row `id` as JSON (every column, as Postgres's `to_jsonb` writes it).
    pub async fn row(&self, id: &str) -> Value {
        sqlx::query_scalar("SELECT to_jsonb(g) FROM generations g WHERE id = $1::uuid")
            .bind(id)
            .fetch_optional(&self.db)
            .await
            .expect("read the generation")
            .unwrap_or_else(|| panic!("no generation {id}"))
    }

    /// Waits until generation `id` is in `state` and returns its row; panics after `within`, or at once when the row
    /// ends in another state (done, failed, cancelled).
    pub async fn wait_state(&self, id: &str, state: u8, within: Duration) -> Value {
        let deadline = Instant::now() + within;
        loop {
            let row = self.row(id).await;
            let now = row["state"].as_u64();
            if now == Some(u64::from(state)) {
                return row;
            }
            if matches!(now, Some(2..=4)) {
                panic!("generation {id} ended in state {now:?}, not {state}: {row}");
            }
            if Instant::now() >= deadline {
                panic!("generation {id} did not reach state {state} within {within:?}: {row}");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Claims rows until `id` comes up (other rows are put back at once), for at most 5 s; the caller then holds it.
    pub async fn claim_row(&self, id: &str) -> crate::queue::Claimed {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(c) = crate::queue::claim(&self.state.db, &self.state.cfg).await.expect("a claim") {
                if c.id.to_string() == id {
                    return c;
                }
                crate::queue::later(&self.state.db, &c.lease(), Duration::ZERO).await.expect("put back");
            }
            assert!(Instant::now() < deadline, "generation {id} was never claimed");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Adds a provider account whose adapter is `p`, prices `seedance-2.5` and routes it there; returns the account id.
    pub async fn route_to(&self, p: Arc<dyn Provider>) -> Uuid {
        self.route_to_as(p, "revana", json!({}), REVANA_PRICES, Place::First).await
    }

    /// Like `route_to`, for an account of `provider` (`revana`, `kie`) with `options` (a Kie account needs
    /// `usd_per_credit`), `seedance-2.5` priced on that provider at `prices`, put `place` in the model's list (`route
    /// set` or `route add`). The account is labelled `fake-<n>` (`label_of`); returns its id.
    pub async fn route_to_as(&self, p: Arc<dyn Provider>, provider: &str, options: Value, prices: Prices<'_>, place: Place) -> Uuid {
        let label = format!("fake-{}", self.routed.lock().expect("the routed adapters").len());
        let cfg = (*self.state.cfg).clone();
        let key = Uuid::new_v4().simple().to_string();
        let id = admin::add_provider(&self.db, &cfg, provider, &label, "http://127.0.0.1:9", &key, &options).await.expect("add the fake account");
        admin::set_price(&self.db, provider, "seedance-2.5", prices.per_second, prices.video_input).await.expect("price the model");
        match place {
            Place::First => admin::set_route(&self.db, "seedance-2.5", &label).await.expect("route the model"),
            Place::Last => admin::add_route(&self.db, "seedance-2.5", &label).await.expect("add the account to the model's list"),
        }
        self.state.providers.set_adapter(id, p.clone());
        self.routed.lock().expect("the routed adapters").push((id, p));
        id
    }

    /// The label of the provider account `account`.
    pub async fn label_of(&self, account: Uuid) -> String {
        sqlx::query_scalar("SELECT label FROM provider_accounts WHERE id = $1").bind(account).fetch_one(&self.db).await.expect("the account's label")
    }

    /// Starts a provider stand-in on free ports (one tiny result video per shape, 720x1280 and 1280x720, each job taking
    /// `job_ms`), adds the account `standin` for it (key `standin-key`), prices `seedance-2.5` and routes it there.
    pub async fn with_standin(&mut self, job_ms: u64) -> &takes_standin::Standin {
        self.start_standin(job_ms).await;
        let api = self.standin.as_ref().expect("the stand-in").0.api.clone();
        let cfg = (*self.state.cfg).clone();
        admin::add_provider(&self.db, &cfg, "revana", "standin", &api, takes_standin::testutil::KEY, &json!({})).await.expect("add the stand-in account");
        admin::set_price(&self.db, "revana", "seedance-2.5", LIST_PER_SECOND, LIST_VIDEO_INPUT).await.expect("price the model");
        admin::set_route(&self.db, "seedance-2.5", "standin").await.expect("route the model");
        &self.standin.as_ref().expect("the stand-in").0
    }

    /// Like `with_standin`, for Kie's shape on the same stand-in (started when none runs yet): adds the account
    /// `standin-kie` (provider `kie`, 0.005 USD per credit, uploads to the stand-in), prices `seedance-2.5` on Kie
    /// (0.14 / 0.315 per second, input video 0.085 / 0.19) and puts the account first in the model's list.
    pub async fn with_standin_kie(&mut self, job_ms: u64) -> &takes_standin::Standin {
        self.start_standin(job_ms).await;
        let api = self.standin.as_ref().expect("the stand-in").0.api.clone();
        let cfg = (*self.state.cfg).clone();
        let options = json!({"usd_per_credit": 0.005, "upload_base": api});
        admin::add_provider(&self.db, &cfg, "kie", "standin-kie", &api, takes_standin::testutil::KEY, &options).await.expect("add the Kie stand-in account");
        admin::set_price(&self.db, "kie", "seedance-2.5", KIE_PRICES.per_second, KIE_PRICES.video_input).await.expect("price the model on Kie");
        admin::set_route(&self.db, "seedance-2.5", "standin-kie").await.expect("route the model to Kie");
        &self.standin.as_ref().expect("the stand-in").0
    }

    /// Starts the stand-in once (later calls keep the running one and its `job_ms`).
    async fn start_standin(&mut self, job_ms: u64) {
        if self.standin.is_some() {
            return;
        }
        let dir = tempfile::Builder::new().prefix("standin ").tempdir().expect("a folder for the stand-in's videos");
        let tall = tiny_mp4(dir.path(), 1, 720, 1280, false).await;
        let wide = tiny_mp4(dir.path(), 1, 1280, 720, false).await;
        let standin = takes_standin::serve(takes_standin::Options {
            api: "127.0.0.1:0".parse().expect("an address"),
            files: "127.0.0.1:0".parse().expect("an address"),
            samples: vec![tall.clone(), wide.clone()],
            job_ms,
            key: takes_standin::testutil::KEY.to_string(),
        })
        .await
        .expect("the stand-in starts");
        self.standin = Some((standin, dir, vec![tall, wide]));
    }

    /// The stand-in's result videos (tall 720x1280 first, then wide 1280x720); empty without `with_standin`.
    pub fn standin_samples(&self) -> &[PathBuf] {
        self.standin.as_ref().map_or(&[], |s| &s.2[..])
    }

    /// A user `<name>@test.local` with a random password and a live session.
    pub async fn user(&self, name: &str, role: Role) -> TestUser {
        let email = format!("{name}@test.local");
        let password = Uuid::new_v4().to_string();
        let id = admin::create_user(&self.db, &email, name, role, &password).await.expect("create the test user");
        let token = admin::session_for(&self.db, id, "test").await.expect("a session for the test user");
        TestUser { id, email, token }
    }

    pub async fn editor(&self, name: &str) -> TestUser {
        self.user(name, Role::Editor).await
    }

    pub async fn get(&self, token: Option<&str>, path: &str) -> (StatusCode, Value) {
        self.send("GET", path, token, None).await
    }

    pub async fn post(&self, token: Option<&str>, path: &str, body: Value) -> (StatusCode, Value) {
        self.send("POST", path, token, Some(body)).await
    }

    pub async fn patch(&self, token: Option<&str>, path: &str, body: Value) -> (StatusCode, Value) {
        self.send("PATCH", path, token, Some(body)).await
    }

    pub async fn put(&self, token: Option<&str>, path: &str, body: Value) -> (StatusCode, Value) {
        self.send("PUT", path, token, Some(body)).await
    }

    /// Any method without a body, for example `DELETE`.
    pub async fn call(&self, method: &str, path: &str, token: Option<&str>) -> (StatusCode, Value) {
        self.send(method, path, token, None).await
    }

    /// Any method with a JSON body.
    pub async fn send_json(&self, method: &str, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
        self.send(method, path, token, Some(body)).await
    }

    /// Any method with these bytes as its body, sent as `application/json` (a body that is no JSON, say); the answer's
    /// JSON as in `send`.
    pub async fn send_raw(&self, method: &str, path: &str, token: Option<&str>, bytes: Vec<u8>) -> (StatusCode, Value) {
        let method = reqwest::Method::from_bytes(method.as_bytes()).expect("an HTTP method");
        let mut req = self.http.request(method, format!("{}{path}", self.base)).header("content-type", "application/json").body(bytes);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = req.send().await.expect("the server answers");
        let status = res.status();
        let bytes = res.bytes().await.expect("the answer's body");
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        (status, value)
    }

    /// A project made by `user`; returns its id.
    pub async fn project(&self, user: &TestUser, name: &str) -> String {
        let (status, body) = self.post(Some(&user.token), "/v1/projects", json!({"name": name})).await;
        assert_eq!(status, StatusCode::CREATED, "making the project: {body}");
        body["id"].as_str().expect("a project id").to_string()
    }

    /// A text-mode request (5 s, 480p, 9:16, sound on) with a fresh `client_key`.
    pub async fn submit(&self, user: &TestUser, project: &str, prompt: &str) -> (StatusCode, Value) {
        let body = json!({
            "client_key": Uuid::new_v4().simple().to_string(), "project_id": project, "created_at": now_ms(),
            "model": "seedance-2.5", "mode": "text", "prompt": prompt,
            "params": {"duration": 5, "aspect_ratio": "9:16", "resolution": "480p", "sound": true}, "refs": [],
        });
        self.submit_body(user, body).await
    }

    /// `POST /v1/generations` with a body made by hand.
    pub async fn submit_body(&self, user: &TestUser, body: Value) -> (StatusCode, Value) {
        self.post(Some(&user.token), "/v1/generations", body).await
    }

    /// `PUT <path>` with raw bytes; the answer's JSON as in `send`.
    pub async fn put_raw(&self, token: Option<&str>, path: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
        let mut req = self.http.put(format!("{}{path}", self.base)).body(bytes);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = req.send().await.expect("the server answers");
        let status = res.status();
        let bytes = res.bytes().await.expect("the answer's body");
        (status, if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
    }

    /// `GET <path>`: the status, the content type and the raw body.
    pub async fn get_raw(&self, token: Option<&str>, path: &str) -> (StatusCode, Option<String>, Vec<u8>) {
        let mut req = self.http.get(format!("{}{path}", self.base));
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = req.send().await.expect("the server answers");
        let status = res.status();
        let kind = res.headers().get("content-type").and_then(|v| v.to_str().ok()).map(str::to_string);
        (status, kind, res.bytes().await.expect("the answer's body").to_vec())
    }

    /// Uploads `bytes` as a reference file of type `ext` and returns its hash (32 hex characters).
    pub async fn upload_ref(&self, token: &str, bytes: &[u8], ext: &str) -> String {
        let hash = takes_core::types::Hash128::of(bytes).to_hex();
        let (status, body) = self.put_raw(Some(token), &format!("/v1/refs/{hash}?ext={ext}"), bytes.to_vec()).await;
        assert_eq!(status, StatusCode::CREATED, "the upload of a .{ext} file: {body}");
        hash
    }

    /// The answer's JSON; an empty body is `null` and a body that is not JSON comes back as a string.
    async fn send(&self, method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> (StatusCode, Value) {
        let method = reqwest::Method::from_bytes(method.as_bytes()).expect("an HTTP method");
        let mut req = self.http.request(method, format!("{}{path}", self.base));
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        if let Some(b) = body {
            req = req.header("content-type", "application/json").body(serde_json::to_vec(&b).expect("JSON"));
        }
        let res = req.send().await.expect("the server answers");
        let status = res.status();
        let bytes = res.bytes().await.expect("the answer's body");
        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        (status, value)
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        drop(self.running.take()); // stops the server without waiting
        let url = self.cfg.database_url.clone();
        // Drop cannot await: drop the database from a thread with its own runtime.
        let dropped = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime")
                .block_on(drop_db(&url));
        })
        .join();
        if dropped.is_err() && !std::thread::panicking() {
            panic!("could not drop the test database");
        }
    }
}

/// A provider for tests: answers submits as told and counts them. It has no idempotency key unless `idempotent(true)`.
/// Polls answer `Running` with no progress unless `polling` says otherwise; `fetch_outputs` fails unless `with_outputs`
/// gave it files.
#[derive(Debug)]
pub struct FakeProvider {
    /// This fake's own number (`FAKES`): its upload addresses carry it, as each provider account's do.
    fake: u64,
    /// Errors for the first submits, in order.
    first: Mutex<VecDeque<ProviderError>>,
    /// The answer after those: this error for ever, or (`None`) a new task id `fake_<n>` where n counts submits.
    then: Option<ProviderError>,
    idempotent: bool,
    delay: Duration,
    upload_delay: Duration,
    submits: AtomicU64,
    uploads: AtomicU64,
    /// The idempotency key of every submit, in order.
    keys: Mutex<Vec<String>>,
    /// Poll answers in order; the last one is given again for ever.
    poll_answers: Mutex<VecDeque<Result<Poll, ProviderError>>>,
    polls: AtomicU64,
    /// The files `fetch_outputs` writes (`<n>.mp4`, in order); `None`: it fails.
    outputs: Option<Vec<Vec<u8>>>,
    /// How many fetches fail (with `fetch_error`) before they work.
    fetch_errors: AtomicU64,
    fetch_error: ProviderError,
    /// Each fetch writes half of the first file, waits this long, then writes the rest.
    fetch_delay: Duration,
    fetches: AtomicU64,
    /// Places in `with_outputs` whose download answers 404 (a last frame is skipped, a video fails the call).
    missing: Vec<usize>,
    /// Every job a submit carried, in order.
    jobs: Mutex<Vec<Job>>,
    /// The provider-only options it offers (`caps`): none unless `with_caps`.
    caps: &'static [&'static str],
    /// The reference limits it names (`ref_limits`): the smallest (Revana's) unless `with_ref_limits`.
    ref_limits: RefLimits,
    /// The seconds an auto duration is held as (`auto_seconds`): 5 unless `with_auto_seconds`.
    auto_seconds: u32,
    /// The answer every reference upload gets instead of an address (`failing_uploads`).
    upload_error: Option<ProviderError>,
}

/// Numbers every `FakeProvider` made in this process, so two of them (two accounts) never give the same upload address.
static FAKES: AtomicU64 = AtomicU64::new(0);

impl FakeProvider {
    /// Takes every submit.
    pub fn new() -> FakeProvider {
        FakeProvider {
            fake: FAKES.fetch_add(1, Ordering::SeqCst) + 1,
            first: Mutex::new(VecDeque::new()),
            then: None,
            idempotent: false,
            delay: Duration::ZERO,
            upload_delay: Duration::ZERO,
            submits: AtomicU64::new(0),
            uploads: AtomicU64::new(0),
            keys: Mutex::new(Vec::new()),
            poll_answers: Mutex::new(VecDeque::from([Ok(Poll::Running { progress: None })])),
            polls: AtomicU64::new(0),
            outputs: None,
            fetch_errors: AtomicU64::new(0),
            fetch_error: ProviderError::Network("the fake's download broke off".to_string()),
            fetch_delay: Duration::ZERO,
            fetches: AtomicU64::new(0),
            missing: Vec::new(),
            jobs: Mutex::new(Vec::new()),
            caps: &[],
            ref_limits: RefLimits::SMALLEST,
            auto_seconds: 5,
            upload_error: None,
        }
    }

    /// Answers every reference upload with `e` (each one still counts in `uploads`).
    pub fn failing_uploads(mut self, e: ProviderError) -> FakeProvider {
        self.upload_error = Some(e);
        self
    }

    /// Offers these provider-only options (`KIE_CAPS` for Kie's shape).
    pub fn with_caps(mut self, caps: &'static [&'static str]) -> FakeProvider {
        self.caps = caps;
        self
    }

    /// Names these reference limits.
    pub fn with_ref_limits(mut self, limits: RefLimits) -> FakeProvider {
        self.ref_limits = limits;
        self
    }

    /// Holds an auto duration as `seconds` (Kie: 30).
    pub fn with_auto_seconds(mut self, seconds: u32) -> FakeProvider {
        self.auto_seconds = seconds;
        self
    }

    /// Answers every submit with `e`.
    pub fn failing(e: ProviderError) -> FakeProvider {
        FakeProvider { then: Some(e), ..FakeProvider::new() }
    }

    /// Answers the first submits with `errors`, in order, then takes them.
    pub fn failing_first(errors: Vec<ProviderError>) -> FakeProvider {
        FakeProvider { first: Mutex::new(errors.into()), ..FakeProvider::new() }
    }

    /// After the first answers (`failing_first`), answers every submit with `e` instead of taking it.
    pub fn then_failing(mut self, e: ProviderError) -> FakeProvider {
        self.then = Some(e);
        self
    }

    pub fn idempotent(mut self, yes: bool) -> FakeProvider {
        self.idempotent = yes;
        self
    }

    /// Each submit takes `d` before it answers.
    pub fn slow(mut self, d: Duration) -> FakeProvider {
        self.delay = d;
        self
    }

    /// Each reference upload takes `d` before it answers.
    pub fn slow_uploads(mut self, d: Duration) -> FakeProvider {
        self.upload_delay = d;
        self
    }

    /// Polls answer `answers` in order, then the last one for ever (it must not be empty).
    pub fn polling(mut self, answers: Vec<Result<Poll, ProviderError>>) -> FakeProvider {
        assert!(!answers.is_empty(), "at least one poll answer");
        self.poll_answers = Mutex::new(answers.into());
        self
    }

    /// The `Succeeded` answer `finishing_with` polls give: one made-up video address per file and a cost of 0.3.
    pub fn succeeded(files: usize) -> Poll {
        let videos = (0..files.max(1)).map(|n| OutFile { kind: OutKind::Video, url: format!("http://fake.invalid/result/{n}") }).collect();
        FakeProvider::succeeded_with(videos)
    }

    /// The `Succeeded` answer with exactly these files and a cost of 0.3.
    pub fn succeeded_with(files: Vec<OutFile>) -> Poll {
        Poll::Succeeded { files, cost_usd: Some(0.3) }
    }

    /// Polls answer `succeeded(files.len())` and fetches write `files`.
    pub fn finishing_with(self, files: Vec<Vec<u8>>) -> FakeProvider {
        let done = FakeProvider::succeeded(files.len());
        self.polling(vec![Ok(done)]).with_outputs(files)
    }

    /// `fetch_outputs` writes these files as `<n>.mp4` (`<n>.jpg` for a file the poll named a last frame).
    pub fn with_outputs(mut self, files: Vec<Vec<u8>>) -> FakeProvider {
        self.outputs = Some(files);
        self
    }

    /// The files at these places in `with_outputs` cannot be downloaded (like a 404).
    pub fn with_missing(mut self, places: Vec<usize>) -> FakeProvider {
        self.missing = places;
        self
    }

    /// The first `n` fetches fail with a network error.
    pub fn fetch_failing_first(self, n: u64) -> FakeProvider {
        self.fetch_errors.store(n, Ordering::SeqCst);
        self
    }

    /// The first `n` fetches fail with `e`.
    pub fn fetch_failing_first_with(mut self, n: u64, e: ProviderError) -> FakeProvider {
        self.fetch_error = e;
        self.fetch_failing_first(n)
    }

    /// Each fetch writes half of the first file, waits `d`, then writes the rest.
    pub fn slow_fetch(mut self, d: Duration) -> FakeProvider {
        self.fetch_delay = d;
        self
    }

    /// The idempotency keys the submits carried, in order.
    pub fn keys(&self) -> Vec<String> {
        self.keys.lock().expect("the fake's keys").clone()
    }

    /// The job of every submit call, in order (an answered error counts).
    pub fn jobs(&self) -> Vec<Job> {
        self.jobs.lock().expect("the fake's jobs").clone()
    }

    /// Submit calls so far (an answered error counts).
    pub fn submits(&self) -> u64 {
        self.submits.load(Ordering::SeqCst)
    }

    pub fn uploads(&self) -> u64 {
        self.uploads.load(Ordering::SeqCst)
    }

    pub fn polls(&self) -> u64 {
        self.polls.load(Ordering::SeqCst)
    }

    /// `fetch_outputs` calls so far (a failed one counts).
    pub fn fetches(&self) -> u64 {
        self.fetches.load(Ordering::SeqCst)
    }
}

impl Default for FakeProvider {
    fn default() -> FakeProvider {
        FakeProvider::new()
    }
}

#[async_trait]
impl Provider for FakeProvider {
    fn id(&self) -> &'static str {
        "fake"
    }

    fn caps(&self, _model: &str) -> &'static [&'static str] {
        self.caps
    }

    fn idempotent_submit(&self) -> bool {
        self.idempotent
    }

    fn ref_limits(&self) -> RefLimits {
        self.ref_limits
    }

    fn auto_seconds(&self, _model: &str) -> u32 {
        self.auto_seconds
    }

    /// Each upload gets its own address (`http://fake.invalid/<fake>/<n>/<file name>`: this fake's own number, then n
    /// counting its uploads, so two fakes never make the same one) and no expiry.
    async fn upload_reference(&self, file: &RefUpload<'_>) -> Result<Uploaded, ProviderError> {
        let n = self.uploads.fetch_add(1, Ordering::SeqCst) + 1;
        tokio::time::sleep(self.upload_delay).await;
        if let Some(e) = &self.upload_error {
            return Err(e.clone());
        }
        Ok(Uploaded { url: format!("http://fake.invalid/{}/{n}/{}", self.fake, file.filename), expires_at: None })
    }

    async fn estimate(&self, _job: &Job) -> Result<f64, ProviderError> {
        Ok(0.0)
    }

    async fn submit(&self, job: &Job, idempotency_key: &str) -> Result<String, ProviderError> {
        let n = self.submits.fetch_add(1, Ordering::SeqCst) + 1;
        self.jobs.lock().expect("the fake's jobs").push(job.clone());
        self.keys.lock().expect("the fake's keys").push(idempotency_key.to_string());
        tokio::time::sleep(self.delay).await;
        if let Some(e) = self.first.lock().expect("the fake's answers").pop_front() {
            return Err(e);
        }
        match &self.then {
            Some(e) => Err(e.clone()),
            None => Ok(format!("fake_{n}")),
        }
    }

    async fn poll(&self, _task_id: &str) -> Result<Poll, ProviderError> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        let mut answers = self.poll_answers.lock().expect("the fake's poll answers");
        if answers.len() > 1 {
            answers.pop_front().expect("an answer")
        } else {
            answers.front().cloned().expect("an answer")
        }
    }

    async fn fetch_outputs(&self, _task_id: &str, wanted: &[OutFile], dest_dir: &Path, max: &FetchMax) -> Result<Vec<(OutFile, PathBuf)>, ProviderError> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        if self.fetch_errors.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            return Err(self.fetch_error.clone());
        }
        let Some(files) = &self.outputs else {
            return Err(ProviderError::Other("the fake provider has no outputs".to_string()));
        };
        let io = |e: std::io::Error| ProviderError::Other(format!("the fake could not write a file: {e}"));
        // like a real adapter: a video past the limit (or missing) fails the call and leaves nothing; a last frame past
        // the limit (or missing) is skipped
        let kind = |n: usize| wanted.get(n).map_or(OutKind::Video, |w| w.kind);
        let limit = |n: usize| if kind(n) == OutKind::Video { max.video_bytes } else { max.image_bytes };
        let broken = |n: usize, f: &Vec<u8>| f.len() as u64 > limit(n) || self.missing.contains(&n);
        if let Some(n) = files.iter().enumerate().position(|(n, f)| kind(n) == OutKind::Video && broken(n, f)) {
            return Err(if self.missing.contains(&n) {
                ProviderError::Http { status: 404, message: "the provider answered 404".to_string() }
            } else {
                ProviderError::TooLarge { limit: limit(n) }
            });
        }
        tokio::fs::create_dir_all(dest_dir).await.map_err(io)?;
        let mut made = Vec::new();
        for (n, bytes) in files.iter().enumerate() {
            if kind(n) == OutKind::LastFrame && broken(n, bytes) {
                continue;
            }
            let path = dest_dir.join(if kind(n) == OutKind::Video { format!("{n}.mp4") } else { format!("{n}.jpg") });
            if n == 0 && !self.fetch_delay.is_zero() {
                tokio::fs::write(&path, &bytes[..bytes.len() / 2]).await.map_err(io)?;
                tokio::time::sleep(self.fetch_delay).await;
            }
            tokio::fs::write(&path, bytes).await.map_err(io)?;
            made.push((wanted.get(n).cloned().unwrap_or(OutFile { kind: OutKind::Video, url: String::new() }), path));
        }
        Ok(made)
    }

    async fn balance(&self) -> Result<f64, ProviderError> {
        Ok(0.0)
    }
}

// One copy of these lives in the stand-in crate (the shared test helper).
pub use takes_standin::testutil::{png, tiny_mp4};

/// The bytes of a `tiny_mp4` (made in a throwaway folder).
pub async fn tiny_mp4_bytes(seconds: u32, w: u32, h: u32, audio: bool) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a folder for the test video");
    let path = tiny_mp4(dir.path(), seconds, w, h, audio).await;
    std::fs::read(path).expect("the test video")
}

/// Every file under `dir`, in every subfolder (none when it does not exist).
pub fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_urls_switch_only_the_name() {
        assert_eq!(with_database("postgres://u:p@127.0.0.1:54329/postgres", "takes_t_0123456789abcdef"),
            "postgres://u:p@127.0.0.1:54329/takes_t_0123456789abcdef");
        assert_eq!(with_database("postgres://u:p@h/postgres?sslmode=disable", "x"), "postgres://u:p@h/x?sslmode=disable");
        assert_eq!(with_database("postgres://u:p@h", "x"), "postgres://u:p@h/x");
        assert_eq!(database_of("postgres://u:p@h/takes_t_0123456789abcdef?a=b"), "takes_t_0123456789abcdef");
    }

    #[test]
    fn only_test_names_can_be_dropped() {
        assert!(is_test_name("takes_t_0123456789abcdef"));
        for bad in ["takes_dev", "takes_t_0123456789ABCDEF", "takes_t_0123456789abcde", "takesXt_0123456789abcdef", "takes_t_0123456789abcdef0"] {
            assert!(!is_test_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_admin_url_comes_from_the_url_file() {
        let dir = tempfile::Builder::new().prefix("with space ").tempdir().unwrap();
        assert_eq!(read_admin_url(dir.path()), None);
        std::fs::create_dir_all(dir.path().join("dev-data").join("pg")).unwrap();
        std::fs::write(dir.path().join("dev-data").join("pg").join("url.txt"), "postgres://a:b@127.0.0.1:54329/postgres\r\n").unwrap();
        assert_eq!(read_admin_url(dir.path()).as_deref(), Some("postgres://a:b@127.0.0.1:54329/postgres"));
    }
}
