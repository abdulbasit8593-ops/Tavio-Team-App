//! The team server: accounts, projects, the generation queue and its records, the keys and small pictures, over a JSON
//! API backed by Postgres. Since making moved to the laptop (docs/v2/LAPTOP.md) the server sends nothing to a provider
//! for a generation, fetches no result, runs no ffmpeg and keeps no full file: the app on the maker's laptop does the
//! work and tells the server each step (`work.rs`, `http/work.rs`). `worker.rs`, `mediaproc.rs` and `drive/archive.rs`
//! are still in the tree, switched off. `drive/` holds the sign-in of the company's one Google Drive account and hands
//! the laptops one-time upload links (`drive/company.rs`): the files go from the laptops straight to Google.

pub mod admin;
pub mod auth;
pub mod balance;
pub mod budgets;
pub mod catalogue;
pub mod cli;
pub mod config;
pub mod crypto;
pub mod db;
pub mod drive;
pub mod error;
pub mod fallback;
pub mod guard;
pub mod http;
pub mod hub;
pub mod ledger;
pub mod mediaproc;
pub mod models;
pub mod netaddr;
pub mod queue;
pub mod routing;
pub mod spend;
#[cfg(feature = "test-util")]
pub mod testutil;
pub mod work;
pub mod worker;

use std::sync::Arc;

use sqlx::PgPool;
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub use config::Config;
pub use db::connect;
pub use error::ApiError;
pub use http::router;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub cfg: Arc<Config>,
    pub store: Arc<takes_media::Store>,
    /// Caps how many password hashes run at once (each takes 19 MiB and tens of milliseconds).
    pub argon: Arc<tokio::sync::Semaphore>,
    /// Which provider account serves which model; holds the built adapters.
    pub providers: Arc<routing::Providers>,
    /// Passes the database's change notifications to the open streams.
    pub hub: hub::Hub,
    /// Submits per provider account in the last 10 s.
    pub throttle: Arc<queue::Throttle>,
    /// The company Drive's Google client, its access token while it is good, and the folder locks
    /// (`drive/company.rs`). `None` when the server has no Google client (`TAKES_GOOGLE_SIGNIN_CLIENT_ID` and
    /// `_SECRET`): Google Drive is then "not set up for this team yet". The old archive stays off either way.
    pub drive: Option<Arc<drive::Drive>>,
    /// The update deadline that holds now ("everyone on version X or newer by a moment"), read by every request.
    pub deadline: http::updates::DeadlineCell,
}

/// A started server. Dropping it also stops it, without waiting.
pub struct Running {
    pub base: String,
    pub state: AppState,
    shutdown: watch::Sender<bool>,
    server: JoinHandle<()>,
    workers: Vec<JoinHandle<()>>,
}

/// How long `stop` lets a worker finish the step it is in before cutting it off (its lease then runs out and another
/// start picks the row up).
const WORKER_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

impl Running {
    /// Starts the server's small background loops, once: the keys' balances, and the watch for requests that wait
    /// for their laptop. No generation worker is started any more (`worker::run` stays in the tree, switched off: the
    /// app on the maker's laptop does that work), and neither are the Drive archive's workers and planner
    /// (`drive::archive::run` and `plan`).
    pub fn start_workers(&mut self) {
        if !self.workers.is_empty() {
            return;
        }
        // the provider accounts' balances against the ledger, once per `balance_every`
        self.workers.push(tokio::spawn(balance::run(self.state.clone(), self.shutdown.subscribe())));
        // requests that have been ready for their laptop for `laptop_wait` are told to every app that sees them
        self.workers.push(tokio::spawn(work::watch(self.state.clone(), self.shutdown.subscribe())));
        // the providers' own lists of models, at start and once a day
        self.workers.push(tokio::spawn(catalogue::run(self.state.clone(), self.shutdown.subscribe())));
    }

    /// Stops accepting and ends the workers (an idle one at once, a busy one after its step), lets open requests
    /// finish, then closes the pool.
    pub async fn stop(self) {
        let _ = self.shutdown.send(true);
        let _ = self.server.await;
        let deadline = tokio::time::Instant::now() + WORKER_GRACE;
        for mut w in self.workers {
            if tokio::time::timeout_at(deadline, &mut w).await.is_err() {
                w.abort();
                let _ = w.await;
            }
        }
        self.state.db.close().await;
    }
}

/// Connects (running the migrations), opens the media store and serves on `cfg.listen`.
/// `with_workers` starts the generation workers; the HTTP API runs either way.
pub async fn start(cfg: Config, with_workers: bool) -> Result<Running, String> {
    let db = connect(&cfg.database_url).await?;
    // the budget days and months follow this zone's calendar: refuse one Postgres cannot use
    if let Err(e) = budgets::check_tz(&db, &cfg.budget_tz).await {
        db.close().await;
        return Err(e);
    }
    // models are data: every built-in model this build knows gets its row (a row that is there is never overwritten)
    models::seed_builtin(&db).await.map_err(|e| format!("could not put the built-in models in the database: {e}"))?;
    // a database from before a built-in model existed: its list price and its list of accounts, once
    models::seed_new_models(&db).await.map_err(|e| format!("could not set up the new models: {e}"))?;
    // holds left open by a stop between a row's end and its ledger write
    let closed = ledger::sweep(&db).await.map_err(|e| format!("could not close the holds of finished videos: {e}"))?;
    tracing::info!("ledger sweep: {closed} open holds of finished videos closed");
    let deadline = http::updates::load_deadline(&db).await.map_err(|e| format!("could not read the update deadline: {e}"))?;
    let store = takes_media::Store::open(&cfg.media_dir)
        .map_err(|e| format!("could not open the media folder {}: {e}", cfg.media_dir.display()))?;
    http::refs::sweep_tmp(&cfg.media_dir);
    let listener = tokio::net::TcpListener::bind(cfg.listen)
        .await
        .map_err(|e| format!("could not listen on {}: {e}", cfg.listen))?;
    let addr = listener.local_addr().map_err(|e| format!("could not read the listening address: {e}"))?;
    let providers = Arc::new(routing::Providers::new(cfg.master_key, cfg.dev));
    match &cfg.guard {
        Some(guard) => tracing::info!("the key guard is at {}; a sealed key is good for {:?}", guard.url, guard.sealed_life),
        None => tracing::warn!("{} No work is handed out to any laptop (set TAKES_GUARD_URL and TAKES_GUARD_KEY).", guard::NOT_SET_UP),
    }
    let hub = hub::Hub::start(&cfg.database_url).await?;
    // the company Drive: the Google client people sign in with is the one its sign-in is used with. (The old
    // archive's workers are never started: `drive::archive::run` and `plan`.)
    let company_drive: Option<Arc<drive::Drive>> = if cfg.google_signin_configured() { Some(Arc::new(drive::Drive::new(&cfg)?)) } else { None };
    let state = AppState {
        db,
        cfg: Arc::new(cfg),
        store: Arc::new(store),
        argon: Arc::new(tokio::sync::Semaphore::new(auth::ARGON_PARALLEL)),
        providers,
        hub,
        throttle: Arc::new(queue::Throttle::new()),
        drive: company_drive,
        deadline: Arc::new(std::sync::RwLock::new(deadline)),
    };
    let (shutdown, mut stopped) = watch::channel(false);
    let app = router(state.clone());
    let hub = state.hub.clone();
    let server = tokio::spawn(async move {
        let wait = async move {
            // a send or a dropped `Running` both end the wait
            let _ = stopped.wait_for(|stop| *stop).await;
            // open streams would hold the graceful shutdown for ever: end them first
            hub.close();
        };
        if let Err(e) = axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(wait).await {
            tracing::error!("the server stopped: {e}");
        }
    });
    let mut running = Running { base: format!("http://{addr}"), state, shutdown, server, workers: Vec::new() };
    if with_workers {
        running.start_workers();
    }
    Ok(running)
}

/// Waits for Ctrl+C, or for SIGTERM where there is one (what `docker stop` sends).
async fn wait_for_stop() -> Result<(), String> {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).map_err(|e| format!("could not wait for SIGTERM: {e}"))?;
        tokio::select! {
            r = tokio::signal::ctrl_c() => r.map_err(|e| format!("could not wait for Ctrl+C: {e}")),
            _ = term.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await.map_err(|e| format!("could not wait for Ctrl+C: {e}"))
}

/// Serves until Ctrl+C: prints `takes-server on <address>`, then stops and waits up to 10 s for its background loops.
/// Refuses to start (an `Err` with one line) when the database cannot be reached; the settings come from
/// `Config::from_env`, which refuses a missing master key. The server needs no ffmpeg any more: it makes no picture
/// and no copy of anything (`mediaproc::check_tools` is not asked).
pub async fn serve(cfg: Config) -> Result<(), String> {
    tokio::task::spawn_blocking(auth::warm_dummy).await.expect("the fixed password hash is made");
    let running = start(cfg, true).await?;
    println!("takes-server on {} (making happens on the laptops)", running.base);
    wait_for_stop().await?;
    tracing::info!("stopping");
    running.stop().await;
    Ok(())
}

/// Log lines go to stderr; `RUST_LOG` picks the level (default `info`).
pub fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let _ = tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).try_init();
}
