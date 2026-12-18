mod claude;
mod drive;
mod flow;
mod google;
mod library;
mod updates;
mod manage;
mod manage_models;
mod oversight;
mod password;
mod sharing;
mod window;

use std::sync::Arc;

use serde::Serialize;
use takes_app_core::report::write_report;
use takes_app_core::{
    answer_scheme_of, parse_config, scheme_base, AuthState, Config, Core, Event, GenerateRequest, Generated, Host, HttpGate,
    Mode, ModelView, OsKeychain, PosterMade, PosterWanted,
};
use takes_client_db::{Filter, ProjectCard, RefFile, Row};
use takes_media::Loopback;
use std::sync::{mpsc, Mutex};
use takes_app_core::sim::{Simulator, SIM_TICK_MS};
use tauri::{Emitter, Manager};

/// Nothing here holds a `Core`: every command asks the host for the signed-in account's one, so an account switch
/// takes effect everywhere at once. Tokens stay in the host and the keychain; nothing the web view gets carries one.
pub struct AppState {
    host: Arc<Host>,
    loopback: Loopback,
    /// The start-up settings, for `app_info` before anyone is signed in.
    config: Config,
    /// App updates from the signed-in server (`updates.rs`).
    updates: Arc<updates::Updates>,
}

/// Runs `f` on a blocking thread, never on the IPC thread.
async fn on_host<T: Send + 'static>(
    state: &tauri::State<'_, AppState>,
    f: impl FnOnce(&Host) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let host = state.host.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // counted while it runs: an update that cannot be put off lets it finish first (`updates::force`)
        let _busy = updates::Busy::start();
        f(&host)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Runs `f` on a blocking thread with the signed-in account's `Core`; "Sign in first." when nobody is signed in.
async fn blocking<T: Send + 'static>(
    state: &tauri::State<'_, AppState>,
    f: impl FnOnce(&Core) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    on_host(state, move |host| f(&*host.core()?)).await
}

#[derive(Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub bench: bool,
    pub simulate: bool,
    pub scheme_base: String,
    pub loopback_base: String,
    pub default_transport: String,
    /// "local" (`--simulate`, `--bench`, `--local`: local files, no server) or "server" (sign-in first).
    pub mode: String,
    /// The team server this build was made for, when it was built with one: the join and reset forms start with it.
    pub default_server: Option<String>,
}

#[tauri::command]
async fn app_info(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> Result<AppInfo, String> {
    let config = &state.config;
    Ok(AppInfo {
        name: app.package_info().name.clone(),
        version: env!("CARGO_PKG_VERSION").into(),
        bench: config.bench,
        simulate: config.simulate,
        scheme_base: scheme_base().into(),
        loopback_base: state.loopback.base(),
        // The spec's first choice; its URLs stay the same across launches. Loopback is the fallback.
        default_transport: "scheme".into(),
        mode: match config.mode() {
            Mode::Local => "local",
            Mode::Server => "server",
        }
        .into(),
        default_server: takes_app_core::default_server(),
    })
}

#[tauri::command]
async fn auth_state(state: tauri::State<'_, AppState>) -> Result<AuthState, String> {
    on_host(&state, |host| Ok(host.auth_state())).await
}

#[tauri::command]
async fn sign_in(
    state: tauri::State<'_, AppState>,
    server: String,
    email: String,
    password: String,
) -> Result<AuthState, String> {
    let updates = state.updates.clone();
    let auth = on_host(&state, move |host| host.sign_in(&server, &email, &password)).await?;
    // a new sign-in asks its server for a newer app at once
    updates.kick();
    Ok(auth)
}

#[tauri::command]
async fn accept_invite(
    state: tauri::State<'_, AppState>,
    link: String,
    name: String,
    password: String,
) -> Result<AuthState, String> {
    let updates = state.updates.clone();
    let auth = on_host(&state, move |host| host.accept_invite(&link, &name, &password)).await?;
    updates.kick();
    Ok(auth)
}

#[tauri::command]
async fn sign_out(state: tauri::State<'_, AppState>) -> Result<AuthState, String> {
    on_host(&state, |host| host.sign_out()).await
}

/// The answer to "Send N requests made before you signed in?": true sends them, false keeps them here (cancelled).
#[tauri::command]
async fn presignin_answer(state: tauri::State<'_, AppState>, send: bool) -> Result<AuthState, String> {
    on_host(&state, move |host| host.presignin_answer(send)).await
}

/// The app version that is downloaded and waits for a restart, if any (`update-ready` says it too).
#[tauri::command]
async fn update_ready(state: tauri::State<'_, AppState>) -> Result<Option<String>, String> {
    Ok(state.updates.ready_version())
}

/// Installs the waiting version. On Windows the app closes here and the installer opens the new version; elsewhere this
/// returns and the web view restarts the app (`plugin:process|restart`).
#[tauri::command]
async fn update_install(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let updates = state.updates.clone();
    tauri::async_runtime::spawn_blocking(move || updates.install()).await.map_err(|e| e.to_string())?
}

/// The update that cannot be put off: downloads the newer version when it is not here yet (the web view hears
/// `update-progress`), lets the running commands finish, then installs it. On Windows the app closes inside this call;
/// an error is the one sentence that says what is wrong ("Try again" calls this again).
#[tauri::command]
async fn update_now(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let origin = on_host(&state, |host| Ok(host.auth_state().server)).await?;
    updates::force(&app, state.updates.clone(), origin).await
}

/// The update deadline as every signed-in app reads it: `{newest, min_version, deadline, now}` (Unix milliseconds;
/// `min_version` and `deadline` are null when no deadline is set).
#[tauri::command]
async fn update_deadline(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    on_host(&state, |host| host.update_deadline()).await
}

/// The same with who set it and when (`set_by`, `set_at`), for the owner's part of Settings.
#[tauri::command]
async fn update_deadline_manage(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    on_host(&state, |host| host.manage_update_deadline()).await
}

/// Sets or changes the deadline: everyone on `version` (the newest the server offers when none) or newer by
/// `deadline` (Unix milliseconds). The owner only; the server's sentence says so to anyone else.
#[tauri::command]
async fn update_deadline_set(state: tauri::State<'_, AppState>, version: Option<String>, deadline: i64) -> Result<serde_json::Value, String> {
    on_host(&state, move |host| host.set_update_deadline(version.as_deref(), deadline)).await
}

/// Clears the deadline. The owner only.
#[tauri::command]
async fn update_deadline_clear(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    on_host(&state, |host| host.clear_update_deadline()).await
}

#[tauri::command]
async fn list_projects(state: tauri::State<'_, AppState>, archived: bool) -> Result<Vec<ProjectCard>, String> {
    blocking(&state, move |core| core.list_projects(archived)).await
}

#[tauri::command]
async fn tile_index(
    state: tauri::State<'_, AppState>,
    project_id: i64,
    filter: Filter,
) -> Result<tauri::ipc::Response, String> {
    let bytes = blocking(&state, move |core| core.tile_index(project_id, &filter)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn tiles_for(
    state: tauri::State<'_, AppState>,
    project_id: i64,
    filter: Filter,
    ids: Vec<i64>,
) -> Result<tauri::ipc::Response, String> {
    let bytes = blocking(&state, move |core| core.tiles_for(project_id, &filter, &ids)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn rows(state: tauri::State<'_, AppState>, ids: Vec<i64>) -> Result<Vec<Row>, String> {
    blocking(&state, move |core| core.rows(&ids)).await
}

/// Unix seconds.
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Takes one chosen or dropped file into the Make form's references, as it is: checked, copied and recorded, with
/// nothing decoded, so it answers at once also for a large picture. The web view calls this once for each file, all at
/// the same time, and each file shows as soon as its own answer is there. A picture's small picture is made
/// afterwards (`ref_thumb`).
#[tauri::command]
async fn ref_add_path(state: tauri::State<'_, AppState>, path: String) -> Result<RefFile, String> {
    blocking(&state, move |core| core.ref_take_path(std::path::Path::new(&path), now())).await
}

/// Makes the small picture of a picture reference that has none yet and answers with the file as it is then. Rejects
/// with the sentence to show when the picture cannot be read.
#[tauri::command]
async fn ref_thumb(state: tauri::State<'_, AppState>, id: i64) -> Result<RefFile, String> {
    blocking(&state, move |core| core.ref_thumb(id)).await
}

/// `ref_add_path` for a pasted file: the body is the file's bytes; the name is percent-encoded in the `x-name` header.
#[tauri::command]
async fn ref_add_bytes(state: tauri::State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<RefFile, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("That file could not be opened.".into());
    };
    let bytes = bytes.clone();
    let name = request
        .headers()
        .get("x-name")
        .and_then(|v| v.to_str().ok())
        .map(takes_app_core::percent_decode)
        .unwrap_or_default();
    blocking(&state, move |core| core.ref_take_bytes(&name, &bytes, now())).await
}

#[tauri::command]
async fn ref_set_probe(
    state: tauri::State<'_, AppState>,
    id: i64,
    width: u32,
    height: u32,
    duration_ms: u32,
    thumb: Option<Vec<u8>>,
) -> Result<RefFile, String> {
    blocking(&state, move |core| core.ref_set_probe(id, width, height, duration_ms, thumb.as_deref())).await
}

#[tauri::command]
async fn ref_files(state: tauri::State<'_, AppState>, ids: Vec<i64>) -> Result<Vec<RefFile>, String> {
    blocking(&state, move |core| core.ref_files(&ids)).await
}

#[tauri::command]
async fn models(state: tauri::State<'_, AppState>) -> Result<Vec<ModelView>, String> {
    blocking(&state, |core| Ok(core.models())).await
}

#[tauri::command]
async fn generate(state: tauri::State<'_, AppState>, req: GenerateRequest) -> Result<Generated, String> {
    on_host(&state, move |host| {
        let generated = host.core()?.generate(&req, now())?;
        // the request is written: the outbox sends it now instead of at the next round
        host.kick();
        Ok(generated)
    })
    .await
}

/// Copies the video into the downloads folder; the file is named in this machine's local time.
#[tauri::command]
async fn download(state: tauri::State<'_, AppState>, id: i64) -> Result<String, String> {
    let offset_min = chrono::Local::now().offset().local_minus_utc() / 60;
    blocking(&state, move |core| core.download(id, offset_min)).await
}

/// Opens Windows Explorer at the video's downloaded file, selected (the toast's Show in folder). The web view names the
/// video, never a path: only a file this app downloaded can be shown.
#[tauri::command]
async fn show_in_folder(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    blocking(&state, move |core| {
        let file = core.downloaded_file(id)?;
        let mut explorer =
            takes_app_core::download::reveal_command(&file).spawn().map_err(|_| "Could not open the folder.".to_string())?;
        // Explorer hands the window to the running shell and exits at once (with code 1 even when it worked)
        std::thread::spawn(move || {
            let _ = explorer.wait();
        });
        Ok(())
    })
    .await
}

/// The videos this laptop made whose small picture is still to be drawn: the web view draws one frame of each (the
/// file is `<scheme base>/<file>`) and hands it back with `poster_made`. Also told one by one as `poster-wanted`.
#[tauri::command]
async fn posters_wanted(state: tauri::State<'_, AppState>) -> Result<Vec<PosterWanted>, String> {
    on_host(&state, |host| Ok(host.posters_wanted())).await
}

/// The small picture of a video this laptop made: the body is the WebP's bytes; the headers `x-id` (the item),
/// `x-width`, `x-height` and `x-duration-ms` carry what the web view measured.
#[tauri::command]
async fn poster_made(state: tauri::State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("That picture could not be used.".into());
    };
    let webp = bytes.clone();
    let number = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    let (Some(id), Some(width), Some(height), Some(duration_ms)) = (number("x-id"), number("x-width"), number("x-height"), number("x-duration-ms")) else {
        return Err("That picture could not be used.".into());
    };
    let small = |n: i64| u32::try_from(n).unwrap_or(0);
    let made = PosterMade { width: small(width), height: small(height), duration_ms: small(duration_ms), webp };
    on_host(&state, move |host| host.poster_made(id, made)).await
}

/// The web view could not read a video this laptop made (`why` is for the record, never shown).
#[tauri::command]
async fn poster_failed(state: tauri::State<'_, AppState>, id: i64, why: String) -> Result<(), String> {
    on_host(&state, move |host| {
        host.poster_failed(id, &why);
        Ok(())
    })
    .await
}

/// Cancels a queued video (the server's sentence comes back as the error when it is already being made).
#[tauri::command]
async fn cancel_generation(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    blocking(&state, move |core| core.cancel(id, now())).await
}

#[tauri::command]
async fn running_count(state: tauri::State<'_, AppState>) -> Result<i64, String> {
    blocking(&state, |core| core.running_count()).await
}

#[tauri::command]
async fn project_create(state: tauri::State<'_, AppState>, name: String) -> Result<ProjectCard, String> {
    blocking(&state, move |core| core.project_create(&name, now())).await
}

#[tauri::command]
async fn project_rename(state: tauri::State<'_, AppState>, id: i64, name: String) -> Result<(), String> {
    blocking(&state, move |core| core.project_rename(id, &name)).await
}

#[tauri::command]
async fn project_set_archived(state: tauri::State<'_, AppState>, id: i64, archived: bool) -> Result<(), String> {
    blocking(&state, move |core| core.project_set_archived(id, archived)).await
}

#[tauri::command]
async fn project_open(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    blocking(&state, move |core| core.project_open(id, now())).await
}

/// Writes the bench report to `<current dir>/bench/results/<local time>.json` and returns its path. Bench mode only.
#[tauri::command]
async fn bench_report(state: tauri::State<'_, AppState>, report: serde_json::Value) -> Result<String, String> {
    blocking(&state, move |core| {
        core.config.bench_only("bench_report")?;
        let dir = std::env::current_dir().map_err(|e| e.to_string())?.join("bench").join("results");
        let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
        write_report(&dir, &stamp, &report).map(|p| p.display().to_string()).map_err(|e| e.to_string())
    })
    .await
}

/// Moves the project's running videos on by `step` percent and returns their ids. Bench mode only.
#[tauri::command]
async fn bench_tick(state: tauri::State<'_, AppState>, project_id: i64, step: u8) -> Result<Vec<i64>, String> {
    blocking(&state, move |core| core.bench_tick(project_id, step)).await
}

/// A new finished video arrives in the project (a copy of its newest finished one); its id. Bench mode only.
#[tauri::command]
async fn bench_arrive(state: tauri::State<'_, AppState>, project_id: i64) -> Result<i64, String> {
    blocking(&state, move |core| core.bench_arrive(project_id, now())).await
}

/// Deletes the videos `bench_arrive` made. Bench mode only.
#[tauri::command]
async fn bench_remove(state: tauri::State<'_, AppState>, ids: Vec<i64>) -> Result<(), String> {
    blocking(&state, move |core| core.bench_remove(&ids)).await
}

/// Bench mode only.
#[tauri::command]
async fn exit_app(app: tauri::AppHandle, state: tauri::State<'_, AppState>, code: i32) -> Result<(), String> {
    state.config.bench_only("exit_app")?;
    app.exit(code);
    Ok(())
}

/// The simulator thread and the sender that stops it: dropping the sender ends the thread.
struct SimHandle(Mutex<Option<(mpsc::Sender<()>, std::thread::JoinHandle<()>)>>);

/// Runs a step every `SIM_TICK_MS` and emits `gens-changed` once per changed project, until the sender is dropped.
/// Local mode only (its `Core` is open from the start and never changes); the `Core` is still asked of the host.
fn start_simulator(app: tauri::AppHandle, host: Arc<Host>) -> (mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    let (stop, stopped) = mpsc::channel::<()>();
    let handle = std::thread::spawn(move || {
        let mut sim = Simulator::new();
        while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(std::time::Duration::from_millis(SIM_TICK_MS)) {
            let Ok(core) = host.core() else { continue };
            match sim.step(&core, now()) {
                Ok(changes) => {
                    for c in changes {
                        let _ = app.emit("gens-changed", c);
                    }
                }
                Err(e) => eprintln!("simulator: {e}"),
            }
        }
    });
    (stop, handle)
}

/// The host's events as Tauri events: `gens-changed` (`Change`, with `resync`), `projects-changed` (no payload),
/// `session-changed` (`AuthState`, which carries no token), `ui-show` (`UiShow`: the page the person's agent asks to
/// see, with its project and filters), `library-changed` (no payload: the team's library changed), `models-changed`
/// (no payload: the list of models this person is offered changed), `poster-wanted` (a take this laptop made needs
/// its small picture), `ref-probe-wanted` (`RefFile`: a video or sound file the person's agent put into the app
/// as a reference; the web view reads its length) and `drive-changed` (`DriveProgress`: where a "Send to Drive" of a
/// project is).
fn emitter(app: tauri::AppHandle) -> Arc<dyn Fn(Event) + Send + Sync> {
    Arc::new(move |event| {
        let _ = match event {
            Event::Gens(change) => app.emit("gens-changed", change),
            Event::Projects => app.emit("projects-changed", ()),
            Event::Session(auth) => app.emit("session-changed", auth),
            Event::UiShow(show) => app.emit("ui-show", show),
            Event::Library => app.emit("library-changed", ()),
            Event::Models => app.emit("models-changed", ()),
            Event::PosterWanted(wanted) => app.emit("poster-wanted", wanted),
            Event::RefProbe(file) => app.emit("ref-probe-wanted", file),
            Event::Drive(progress) => app.emit("drive-changed", progress),
            Event::Flow => app.emit("flow-changed", ()),
        };
    })
}

fn not_found() -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder().status(404).body(Vec::new()).expect("static response")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Before anything is opened: `--help`, and a test build that would open the installed app's data, stop here.
    let args: Vec<String> = std::env::args().collect();
    let env = |k: &str| std::env::var(k).ok();
    let test_build = cfg!(debug_assertions)
        || std::env::current_exe().is_ok_and(|exe| exe.components().any(|c| c.as_os_str() == "target"));
    if let Some(why) = takes_app_core::config::start_refusal(&args, &env, test_build) {
        eprintln!("{why}");
        std::process::exit(2);
    }
    // A start with a data folder of its own gets a web view profile of its own too; without this it would share the
    // installed app's (`%LOCALAPPDATA%\com.tavio.generator\EBWebView`).
    if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
        if let Some(data) = parse_config(&args, &env, std::path::Path::new("")).data {
            let profile = data.join("webview");
            let profile = std::env::current_dir().map(|here| here.join(&profile)).unwrap_or(profile);
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", profile);
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // the updater's own commands are not granted to the web view: checks and installs run in `updates.rs`
        .plugin(tauri_plugin_updater::Builder::new().build())
        // the web view may only restart the app (capability `process:allow-restart`), after an update is installed
        .plugin(tauri_plugin_process::init())
        // only the app's own pages load in the window (`window.rs`)
        .plugin(window::stay_on_the_app())
        .register_asynchronous_uri_scheme_protocol("media", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            // The file is read on a blocking thread, never on the UI thread.
            tauri::async_runtime::spawn_blocking(move || {
                // the signed-in account's store, looked up per request; nobody signed in: 404
                let answer = match app.state::<AppState>().host.core() {
                    Ok(core) => answer_scheme_of(&core, &request),
                    Err(_) => not_found(),
                };
                responder.respond(answer.map(std::borrow::Cow::Owned));
            });
        })
        .setup(|app| {
            let default_dir = app.path().app_local_data_dir()?;
            let args: Vec<String> = std::env::args().collect();
            let config = parse_config(&args, &|k| std::env::var(k).ok(), &default_dir);
            // Never abort start-up over the downloads folder: system Downloads, else a folder in the app's data.
            let default_downloads = app.path().download_dir().unwrap_or_else(|_| default_dir.join("downloads"));
            let data_dir = config.data.clone().unwrap_or(default_dir);
            let app_name = app.package_info().name.clone();
            // Local mode opens its `Core` here; server mode resumes the saved sign-in (keychain + settings.json,
            // no network) and starts that account's sync loop.
            let host = Arc::new(Host::open(
                config.clone(),
                data_dir,
                default_downloads,
                &app_name,
                Arc::new(OsKeychain::new(&app_name)),
                Arc::new(HttpGate::new()),
                emitter(app.handle().clone()),
                true,
            )?);
            // One loopback server per launch; each request is answered from the signed-in account's store (404 when
            // nobody is signed in). It is also the door of the person's agent (`POST /ui/show`, behind its own secret).
            // It holds the host weakly.
            let loopback = takes_app_core::door::serve(&host)?;
            let sim = (config.mode() == Mode::Local && config.simulate)
                .then(|| start_simulator(app.handle().clone(), host.clone()));
            // checks for a newer app after sign-in and every 6 hours (release builds with a public key only)
            let updates = updates::start(app.handle(), Arc::downgrade(&host));
            app.manage(AppState { host, loopback, config, updates });
            app.manage(SimHandle(Mutex::new(sim)));
            // the window is an app's window: the web view's own keys, menu and second windows are off
            window::no_browser_habits(app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            auth_state,
            sign_in,
            accept_invite,
            sign_out,
            presignin_answer,
            google::sign_in_ways,
            google::google_sign_in,
            google::google_join,
            google::google_cancel,
            flow::flow_state,
            flow::flow_open,
            flow::flow_act,
            flow::flow_settings,
            flow::flow_settings_set,
            flow::flow_extension_folder,
            flow::flow_items,
            flow::flow_bigger,
            flow::flow_bigger_show,
            drive::drive_status,
            drive::drive_connect,
            drive::drive_cancel,
            drive::drive_disconnect,
            drive::drive_plan,
            drive::drive_send,
            drive::drive_stop,
            drive::drive_progress,
            drive::drive_share,
            drive::drive_open,
            manage::invite_info,
            manage::manage_people,
            manage::manage_patch_person,
            manage::manage_invite,
            manage::manage_cancel_invite,
            manage::manage_keys,
            manage::manage_add_key,
            manage::manage_replace_key,
            manage::manage_patch_key,
            manage::manage_remove_key,
            manage::manage_refresh_balance,
            password::manage_reset_link,
            password::manage_cancel_reset_link,
            password::reset_info,
            password::use_reset_link,
            password::my_password,
            password::set_my_password,
            manage_models::manage_models,
            manage_models::manage_patch_model,
            manage_models::manage_set_routes,
            manage_models::manage_refresh_models,
            manage_models::manage_switch_models,
            manage_models::manage_models_seen,
            manage_models::manage_made_with_all,
            manage_models::manage_flow_switch,
            oversight::manage_projects,
            oversight::manage_history,
            oversight::manage_spend,
            oversight::manage_give_up,
            oversight::generation_remove,
            oversight::generation_restore,
            sharing::project_sharing,
            sharing::project_share,
            sharing::project_unshare,
            library::library_list,
            library::library_marks,
            library::library_save,
            library::library_remove,
            library::library_download,
            library::library_show_in_folder,
            claude::claude_connect_line,
            claude::claude_connect,
            claude::claude_disconnect,
            claude::claude_tools,
            update_ready,
            update_install,
            update_now,
            update_deadline,
            update_deadline_manage,
            update_deadline_set,
            update_deadline_clear,
            list_projects,
            tile_index,
            tiles_for,
            rows,
            ref_add_path,
            ref_add_bytes,
            ref_thumb,
            ref_set_probe,
            ref_files,
            models,
            generate,
            download,
            show_in_folder,
            posters_wanted,
            poster_made,
            poster_failed,
            cancel_generation,
            running_count,
            project_create,
            project_rename,
            project_set_archived,
            project_open,
            bench_report,
            bench_tick,
            bench_arrive,
            bench_remove,
            exit_app
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // the laptop's worker stops here: every key it was handed is dropped before the app is gone
                app.state::<AppState>().host.stop_work();
                // the Google Flow helper is told to stop (it lets go of Chrome; its takes are kept on disk)
                app.state::<AppState>().host.flow().shutdown();
                // Stop the simulator: dropping the sender wakes it at once, then wait for it to finish.
                let taken = app.state::<SimHandle>().0.lock().ok().and_then(|mut g| g.take());
                if let Some((stop, thread)) = taken {
                    drop(stop);
                    let _ = thread.join();
                }
            }
        });
}
