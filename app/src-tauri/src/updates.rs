//! App updates from the team server.
//!
//! After a sign-in, at start-up when a saved sign-in was resumed, and every 6 hours after that, the signed-in server is
//! asked for a newer version (`<origin>/v1/app/update/{{target}}/{{arch}}/{{current_version}}`). A newer one is
//! downloaded and its signature checked against the public key in tauri.conf.json (`plugins.updater.pubkey`; with
//! `requireSignedVersion` the signature must also name the version announced). The web view then hears `update-ready`
//! and shows "A new version is ready." until the editor presses Restart, which installs it (`update_install`): on
//! Windows the installer closes the app and opens the new version itself. Everything runs here in Rust: the web view
//! makes no network request.
//!
//! Off in debug builds, while the public key is empty (the placeholder until the owner runs `release.mjs keygen`), in
//! local mode and while nobody is signed in.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use takes_app_core::Host;
use tauri::{AppHandle, Emitter, Url};
use tauri_plugin_updater::{Error as UpdaterError, Update, UpdaterExt};

/// How long after one check the next one is made.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How often the loop looks whether a check is due; a sign-in wakes it at once.
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);
/// The longest a check or the installer's download may take.
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

pub const NOT_READY: &str = "No new version is ready.";
const NOT_INSTALLED: &str = "The new version could not be installed. Try again later.";
const NO_SERVER: &str = "The team server cannot be reached. Check the connection, then try again.";
const NO_FILE: &str = "The new version is not on the team server yet. Tell the owner, then try again.";
const NO_DOWNLOAD: &str = "The new version could not be downloaded. Check the connection, then try again.";
const NOT_OURS: &str = "The file of the new version did not pass the check that it is ours, so it was not installed. Tell the owner.";

/// The `update-ready` event's payload.
#[derive(Clone, Serialize)]
pub struct UpdateReady {
    pub version: String,
}

/// The `update-progress` event's payload: what the update that cannot be put off is doing, and how far a download is.
#[derive(Clone, Serialize)]
pub struct Progress {
    pub step: &'static str,
    pub done: u64,
    pub total: Option<u64>,
}

/// A downloaded installer whose signature was checked.
struct Ready {
    update: Update,
    bytes: Vec<u8>,
}

pub struct Updates {
    /// Wakes the check loop; none when updates are off.
    wake: Mutex<Option<mpsc::Sender<()>>>,
    ready: Mutex<Option<Ready>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Updates {
    /// Asks for a check now (after a sign-in); nothing when updates are off.
    pub fn kick(&self) {
        if let Some(wake) = &*lock(&self.wake) {
            let _ = wake.send(());
        }
    }

    /// The version that waits for a restart.
    pub fn ready_version(&self) -> Option<String> {
        lock(&self.ready).as_ref().map(|r| r.update.version.clone())
    }

    /// Installs the waiting version (its signature is checked again first). On Windows this does not return: the
    /// installer closes the app and opens the new version when it is done. Elsewhere it returns and the web view
    /// restarts the app through the process plugin.
    pub fn install(&self) -> Result<(), String> {
        let mut slot = lock(&self.ready);
        let ready = slot.as_ref().ok_or_else(|| NOT_READY.to_string())?;
        ready.update.install(&ready.bytes).map_err(|e| {
            eprintln!("update install: {e}");
            NOT_INSTALLED.to_string()
        })?;
        *slot = None;
        Ok(())
    }
}

/// Whether tauri.conf.json carries the updater's public key; the empty placeholder turns updates off.
fn has_pubkey(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.trim().is_empty())
}

/// Starts the check loop (when updates are on) and returns the handle the commands use. The loop holds the host and
/// the handle weakly and ends with the app.
pub fn start(app: &AppHandle, host: Weak<Host>) -> Arc<Updates> {
    let updates = Arc::new(Updates { wake: Mutex::new(None), ready: Mutex::new(None) });
    if cfg!(debug_assertions) || !has_pubkey(app) {
        return updates;
    }
    let (wake, woken) = mpsc::channel();
    *lock(&updates.wake) = Some(wake);
    let (app, mine) = (app.clone(), Arc::downgrade(&updates));
    let started = std::thread::Builder::new().name("takes-updates".into()).spawn(move || {
        // the server asked last and when: another server (a new sign-in) is asked at once
        let mut last: Option<(String, Instant)> = None;
        loop {
            let (Some(host), Some(updates)) = (host.upgrade(), mine.upgrade()) else { return };
            let auth = host.auth_state();
            drop(host);
            let origin = auth.server.filter(|_| auth.signed_in && auth.mode == "server");
            if let (Some(origin), None) = (origin, updates.ready_version()) {
                let due = last.as_ref().is_none_or(|(asked, at)| *asked != origin || at.elapsed() >= EVERY);
                if due {
                    last = Some((origin.clone(), Instant::now()));
                    if let Err(e) = tauri::async_runtime::block_on(check(&app, &updates, &origin)) {
                        eprintln!("update check: {e}");
                    }
                }
            }
            drop(updates);
            if let Err(mpsc::RecvTimeoutError::Disconnected) = woken.recv_timeout(LOOK_EVERY) {
                return;
            }
        }
    });
    if let Err(e) = started {
        eprintln!("update checks could not start: {e}");
    }
    updates
}

/// Asks `origin` for a newer version; a newer one is downloaded (its signature checked), kept and told to the web view.
async fn check(app: &AppHandle, updates: &Updates, origin: &str) -> Result<(), String> {
    fetch(app, updates, origin, false).await.map(|_| ())
}

/// Asks `origin` for a newer version and downloads it (its signature is checked against the built-in public key),
/// keeps it and tells the web view (`update-ready`). `Ok(false)`: the server offers nothing newer. An error is the one
/// sentence a person reads; its cause goes to the log. `show` sends the download's progress (`update-progress`).
async fn fetch(app: &AppHandle, updates: &Updates, origin: &str, show: bool) -> Result<bool, String> {
    let failed = |sentence: &'static str, cause: &dyn std::fmt::Display| {
        eprintln!("update: {cause}");
        sentence.to_string()
    };
    // the updater fills in {{target}}, {{arch}} and {{current_version}}; plain http is refused in release builds
    let endpoint = Url::parse(&format!("{origin}/v1/app/update/{{{{target}}}}/{{{{arch}}}}/{{{{current_version}}}}"))
        .map_err(|e| failed(NO_SERVER, &e))?;
    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|e| failed(NO_SERVER, &e))?
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| failed(NO_SERVER, &e))?;
    let Some(update) = updater.check().await.map_err(|e| failed(NO_SERVER, &e))? else { return Ok(false) };
    let (mut done, mut told) = (0u64, 0u64);
    let on_chunk = |chunk: usize, total: Option<u64>| {
        done += chunk as u64;
        // a line of progress for every 256 KB, and for the last byte
        if show && (done - told >= 256 * 1024 || Some(done) == total) {
            told = done;
            let _ = app.emit("update-progress", Progress { step: "downloading", done, total });
        }
    };
    let bytes = update.download(on_chunk, || {}).await.map_err(|e| {
        let sentence = match e {
            UpdaterError::Minisign(_) | UpdaterError::Base64(_) | UpdaterError::SignatureUtf8(_) => NOT_OURS,
            _ => NO_DOWNLOAD,
        };
        failed(sentence, &e)
    })?;
    let version = update.version.clone();
    *lock(&updates.ready) = Some(Ready { update, bytes });
    let _ = app.emit("update-ready", UpdateReady { version });
    Ok(true)
}

/// How many commands of the web view are running now (`Busy`). The update that cannot be put off waits for them, so
/// what is being saved finishes before the app closes.
static BUSY: AtomicUsize = AtomicUsize::new(0);

/// Held by a command of the web view for as long as it runs.
pub struct Busy;

impl Busy {
    pub fn start() -> Busy {
        BUSY.fetch_add(1, Ordering::SeqCst);
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The longest the update waits for running commands before it installs all the same.
const SAVE_WAIT: Duration = Duration::from_secs(30);

/// The update that cannot be put off (the "Update by ..." line's button, and the page that covers the app once the
/// deadline has passed): gets the newer version from `origin` when it is not downloaded yet, showing the progress
/// (`update-progress`: `{step: "checking" | "downloading" | "saving" | "installing", done, total}`), lets the running
/// commands finish, then asks the updater to install it. On Windows the installer closes the app and opens the new
/// version, so this returns only when something went wrong: the error is the one sentence that says what.
pub async fn force(app: &AppHandle, updates: Arc<Updates>, origin: Option<String>) -> Result<(), String> {
    let step = |step: &'static str| {
        let _ = app.emit("update-progress", Progress { step, done: 0, total: None });
    };
    if updates.ready_version().is_none() {
        step("checking");
        let origin = origin.ok_or_else(|| NO_SERVER.to_string())?;
        if !fetch(app, &updates, &origin, true).await? {
            return Err(NO_FILE.to_string());
        }
    }
    step("saving");
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        while BUSY.load(Ordering::SeqCst) > 0 && started.elapsed() < SAVE_WAIT {
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = app.emit("update-progress", Progress { step: "installing", done: 0, total: None });
        updates.install()
    })
    .await
    .map_err(|e| e.to_string())?
}
