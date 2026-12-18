//! The HTTP API. `ROUTES` is the one table the router is built from; every route a later task adds goes in it.

pub mod agent_tokens;
pub mod batches;
pub mod changes;
pub mod company_drive;
pub mod generations;
pub mod google;
pub mod invites;
pub mod keys;
pub mod library;
pub mod manage_models;
pub mod media;
pub mod models;
pub mod oversight;
pub mod overview;
pub mod pages;
pub mod people;
pub mod projects;
pub mod refs;
pub mod resets;
pub mod sessions;
pub mod sharing;
pub mod status;
pub mod stream;
pub mod updates;
pub mod work;

use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::{on, MethodFilter, MethodRouter};
use axum::{Json, Router};
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::AppState;

/// JSON bodies above this are refused.
pub const JSON_LIMIT: usize = 1024 * 1024;

/// A manager route's body as a JSON object. The routes take the raw body and read it after their role check, so an
/// editor is refused (403) before anything in it is looked at. An empty body is `{}`; anything else that is no JSON
/// object is 422 `bad_request` with a fixed sentence (the parser's own words could quote the body, a key in it say).
pub(crate) fn object_body(bytes: &[u8]) -> Result<Map<String, Value>, ApiError> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(fields)) => Ok(fields),
        _ => Err(ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_request", "The request is not a JSON object.")),
    }
}

/// (method, path, needs a token). The role a route needs is checked in its handler (`Auth::require`).
pub const ROUTES: &[(&str, &str, bool)] = &[
    ("GET", "/v1/health", false),
    ("POST", "/v1/sessions", false),
    ("POST", "/v1/invites/accept", false),
    ("DELETE", "/v1/sessions/current", true),
    ("GET", "/v1/me", true),
    ("GET", "/v1/admin/overview", true),
    ("GET", "/v1/models", true),
    // the change mark of that list: an app asks for it each sync round and reads the list again when it moved
    ("GET", "/v1/models/rev", true),
    ("POST", "/v1/generations", true),
    ("GET", "/v1/changes", true),
    ("GET", "/v1/stream", true),
    ("POST", "/v1/projects", true),
    ("PATCH", "/v1/projects/{id}", true),
    ("POST", "/v1/refs/{hash}/claim", true),
    // the facts of a reference (JSON): the file itself stays on the laptop, and no route takes or gives it any more
    ("PUT", "/v1/refs/{hash}", true),
    ("GET", "/v1/media/{kind}/{hex}", true),
    ("GET", "/v1/generations/{id}/original", true),
    ("GET", "/v1/generations/{id}/last-frame", true),
    // one cancel for the app and the command line (id or short id; a batch's cancel uses the same function per row)
    ("POST", "/v1/generations/{id}/cancel", true),
    // app updates: public, the updater asks without a session (see `updates`)
    ("GET", "/v1/app/update/{target}/{arch}/{current_version}", false),
    ("GET", "/v1/app/files/{name}", false),
    // the update deadline: every app reads it without a session; the owner sets and clears it (see `updates`)
    ("GET", "/v1/app/deadline", false),
    ("GET", "/v1/manage/update-deadline", true),
    ("PUT", "/v1/manage/update-deadline", true),
    ("DELETE", "/v1/manage/update-deadline", true),
    // phase 5: the command line and Claude Code
    ("GET", "/v1/status", true),
    ("GET", "/v1/projects", true),
    ("POST", "/v1/agent-tokens", true),
    ("GET", "/v1/agent-tokens", true),
    ("DELETE", "/v1/agent-tokens/{id}", true),
    ("POST", "/v1/batches", true),
    ("GET", "/v1/batches/{id}", true),
    ("POST", "/v1/batches/{id}/cancel", true),
    ("POST", "/v1/batches/{id}/retry", true),
    ("GET", "/v1/generations", true),
    ("GET", "/v1/generations/{id}", true),
    ("GET", "/v1/admin/cost", true),
    // the manager side (2026-11-14): people, invites by name and keys, managers and admins only
    ("GET", "/v1/admin/people", true),
    ("PATCH", "/v1/admin/people/{id}", true),
    ("POST", "/v1/admin/invites", true),
    ("DELETE", "/v1/admin/invites/{id}", true),
    ("GET", "/v1/admin/keys", true),
    ("POST", "/v1/admin/keys", true),
    ("POST", "/v1/admin/keys/{id}/key", true),
    ("PATCH", "/v1/admin/keys/{id}", true),
    ("DELETE", "/v1/admin/keys/{id}", true),
    ("POST", "/v1/admin/keys/{id}/balance", true),
    ("PUT", "/v1/admin/flow", true),
    // version 2: models as data, the managers' limits on their settings and the accounts that serve them
    ("GET", "/v1/manage/models", true),
    ("PATCH", "/v1/manage/models/{id}", true),
    ("PUT", "/v1/manage/models/{id}/routes", true),
    // the providers' own lists of models: read them again, several models switched at once, "I have looked"
    ("POST", "/v1/manage/models/refresh", true),
    ("POST", "/v1/manage/models/switch", true),
    ("POST", "/v1/manage/models/seen", true),
    ("POST", "/v1/manage/models/made-with", true),
    // version 2: what managers see of everyone's work, an editor's remove (it only hides) and a reference's
    // compressed picture
    ("GET", "/v1/manage/projects", true),
    ("GET", "/v1/manage/history", true),
    // a manager gives up on a take whose laptop went silent (the history says which: `stuck`)
    ("POST", "/v1/manage/generations/{id}/give-up", true),
    ("POST", "/v1/generations/{id}/remove", true),
    // the way back: the item is in its maker's gallery, and in the project of the other members, again
    ("POST", "/v1/generations/{id}/restore", true),
    ("GET", "/v1/refs/{id}/preview", true),
    // version 2: sharing a project (the people to pick from, who is in a project, share or change, take back)
    ("GET", "/v1/team", true),
    ("GET", "/v1/projects/{id}/members", true),
    ("PUT", "/v1/projects/{id}/members/{user}", true),
    ("DELETE", "/v1/projects/{id}/members/{user}", true),
    // version 2: the team's library (everyone reads it; a take's maker or a manager saves it and takes it out)
    ("GET", "/v1/library", true),
    ("GET", "/v1/library/rev", true),
    ("GET", "/v1/library/marks", true),
    ("PUT", "/v1/library/{id}", true),
    ("DELETE", "/v1/library/{id}", true),
    // public: who an invite is for (the app's join screen), the invite link's page and the installer download
    ("GET", "/v1/invites/{token}", false),
    ("GET", "/invite/{token}", false),
    ("GET", "/download", false),
    // public: the home page and the privacy policy that Google's consent screen links to
    ("GET", "/", false),
    ("GET", "/privacy", false),
    // version 2: sign in with Google (public, like the password sign-in): the ways this server offers, the address the
    // app opens in the browser, and the two exchanges (sign in, join with an invite)
    ("GET", "/v1/sign-in-ways", false),
    ("POST", "/v1/sessions/google/start", false),
    ("POST", "/v1/sessions/google", false),
    ("POST", "/v1/invites/accept/google", false),
    // version 2: a forgotten password. A manager makes a reset link for a person and can take it back; the app asks
    // who a link is for and sets the new password with it (both public, like joining with an invite); the link's own
    // page; and a signed-in person's own password (whether there is one, set or change it)
    ("POST", "/v1/admin/people/{id}/reset-link", true),
    ("DELETE", "/v1/admin/reset-links/{id}", true),
    ("GET", "/v1/reset-links/{token}", false),
    ("POST", "/v1/reset-links/use", false),
    ("GET", "/reset/{token}", false),
    ("GET", "/v1/me/password", true),
    ("PUT", "/v1/me/password", true),
    // version 2: making on the laptop (docs/v2/LAPTOP.md). The app core of the laptop that sent a request takes the row
    // (with the route and the key) and tells the server each step; a reference's small picture comes from the laptop
    ("POST", "/v1/work/claim", true),
    ("POST", "/v1/work/{id}/renew", true),
    ("POST", "/v1/work/{id}/uploaded", true),
    ("POST", "/v1/work/{id}/quote", true),
    ("POST", "/v1/work/{id}/task", true),
    ("POST", "/v1/work/{id}/progress", true),
    ("POST", "/v1/work/{id}/succeeded", true),
    ("POST", "/v1/work/{id}/downloaded", true),
    ("PUT", "/v1/work/{id}/poster", true),
    ("POST", "/v1/work/{id}/finished", true),
    ("POST", "/v1/work/{id}/error", true),
    ("PUT", "/v1/refs/{id}/preview", true),
    // version 2: one company Google Drive. The owner connects the company's Google account once (its sign-in is kept
    // sealed here); a laptop asks for a one-time upload link per file and sends the file straight to Google
    ("GET", "/v1/drive/status", true),
    ("GET", "/v1/drive/client", true),
    ("PUT", "/v1/manage/drive", true),
    ("DELETE", "/v1/manage/drive", true),
    ("POST", "/v1/drive/uploads", true),
    ("PUT", "/v1/generations/{id}/drive", true),
    ("PUT", "/v1/projects/{id}/drive", true),
];

/// The handler for one row of `ROUTES`.
fn handler(method: &str, path: &str) -> MethodRouter<AppState> {
    let filter = match method {
        "GET" => MethodFilter::GET,
        "POST" => MethodFilter::POST,
        "PATCH" => MethodFilter::PATCH,
        "PUT" => MethodFilter::PUT,
        "DELETE" => MethodFilter::DELETE,
        other => panic!("ROUTES has an unknown method {other}"),
    };
    match (method, path) {
        ("GET", "/v1/health") => on(filter, health),
        ("POST", "/v1/sessions") => on(filter, sessions::sign_in),
        ("POST", "/v1/invites/accept") => on(filter, sessions::accept),
        ("DELETE", "/v1/sessions/current") => on(filter, sessions::sign_out),
        ("GET", "/v1/me") => on(filter, sessions::me),
        ("GET", "/v1/admin/overview") => on(filter, overview::overview),
        ("GET", "/v1/models") => on(filter, models::list),
        ("GET", "/v1/models/rev") => on(filter, models::rev),
        ("POST", "/v1/generations") => on(filter, generations::submit),
        ("GET", "/v1/changes") => on(filter, changes::pull),
        ("GET", "/v1/stream") => on(filter, stream::stream),
        ("POST", "/v1/projects") => on(filter, projects::create),
        ("PATCH", "/v1/projects/{id}") => on(filter, projects::patch),
        ("POST", "/v1/refs/{hash}/claim") => on(filter, refs::claim),
        // only the facts are put; asking for the file itself (the old `GET`) is the same 404 as a file nobody has
        ("PUT", "/v1/refs/{hash}") => on(filter, refs::put).fallback(|| async { ApiError::not_found() }),
        ("GET", "/v1/media/{kind}/{hex}") => on(filter, media::get),
        ("GET", "/v1/generations/{id}/original") => on(filter, media::original),
        ("GET", "/v1/generations/{id}/last-frame") => on(filter, media::last_frame),
        ("POST", "/v1/generations/{id}/cancel") => on(filter, generations::cancel),
        ("GET", "/v1/app/update/{target}/{arch}/{current_version}") => on(filter, updates::check),
        ("GET", "/v1/app/files/{name}") => on(filter, updates::file),
        ("GET", "/v1/app/deadline") => on(filter, updates::deadline),
        ("GET", "/v1/manage/update-deadline") => on(filter, updates::manage_deadline),
        ("PUT", "/v1/manage/update-deadline") => on(filter, updates::set_deadline),
        ("DELETE", "/v1/manage/update-deadline") => on(filter, updates::clear_deadline),
        ("GET", "/v1/status") => on(filter, status::status),
        ("GET", "/v1/projects") => on(filter, status::projects),
        ("POST", "/v1/agent-tokens") => on(filter, agent_tokens::create),
        ("GET", "/v1/agent-tokens") => on(filter, agent_tokens::list),
        ("DELETE", "/v1/agent-tokens/{id}") => on(filter, agent_tokens::revoke),
        // a manifest of up to 500 rows with long prompts: the 1 MB limit is raised here only
        ("POST", "/v1/batches") => on(filter, batches::create).layer(DefaultBodyLimit::max(batches::BODY_LIMIT)),
        ("GET", "/v1/batches/{id}") => on(filter, batches::get),
        ("POST", "/v1/batches/{id}/cancel") => on(filter, batches::cancel),
        ("POST", "/v1/batches/{id}/retry") => on(filter, batches::retry),
        ("GET", "/v1/generations") => on(filter, batches::list),
        ("GET", "/v1/generations/{id}") => on(filter, batches::show),
        ("GET", "/v1/admin/cost") => on(filter, status::cost),
        ("GET", "/v1/admin/people") => on(filter, people::list),
        ("PATCH", "/v1/admin/people/{id}") => on(filter, people::patch),
        ("POST", "/v1/admin/invites") => on(filter, invites::create),
        ("DELETE", "/v1/admin/invites/{id}") => on(filter, invites::revoke),
        ("GET", "/v1/admin/keys") => on(filter, keys::list),
        ("POST", "/v1/admin/keys") => on(filter, keys::create),
        ("POST", "/v1/admin/keys/{id}/key") => on(filter, keys::rotate),
        ("PATCH", "/v1/admin/keys/{id}") => on(filter, keys::patch),
        ("DELETE", "/v1/admin/keys/{id}") => on(filter, keys::remove),
        ("POST", "/v1/admin/keys/{id}/balance") => on(filter, keys::balance),
        ("PUT", "/v1/admin/flow") => on(filter, keys::flow_switch),
        ("GET", "/v1/manage/models") => on(filter, manage_models::list),
        ("PATCH", "/v1/manage/models/{id}") => on(filter, manage_models::patch),
        ("PUT", "/v1/manage/models/{id}/routes") => on(filter, manage_models::set_routes),
        ("POST", "/v1/manage/models/refresh") => on(filter, manage_models::refresh),
        ("POST", "/v1/manage/models/switch") => on(filter, manage_models::switch),
        ("POST", "/v1/manage/models/seen") => on(filter, manage_models::seen),
        ("POST", "/v1/manage/models/made-with") => on(filter, manage_models::made_with_all),
        ("GET", "/v1/manage/projects") => on(filter, oversight::projects),
        ("GET", "/v1/manage/history") => on(filter, oversight::history),
        ("POST", "/v1/manage/generations/{id}/give-up") => on(filter, oversight::give_up),
        ("POST", "/v1/generations/{id}/remove") => on(filter, generations::remove),
        ("POST", "/v1/generations/{id}/restore") => on(filter, generations::restore),
        ("GET", "/v1/refs/{id}/preview") => on(filter, refs::preview),
        ("GET", "/v1/team") => on(filter, sharing::team),
        ("GET", "/v1/projects/{id}/members") => on(filter, sharing::members),
        ("PUT", "/v1/projects/{id}/members/{user}") => on(filter, sharing::put),
        ("DELETE", "/v1/projects/{id}/members/{user}") => on(filter, sharing::delete),
        ("GET", "/v1/library") => on(filter, library::list),
        ("GET", "/v1/library/rev") => on(filter, library::rev),
        ("GET", "/v1/library/marks") => on(filter, library::marks),
        ("PUT", "/v1/library/{id}") => on(filter, library::save),
        ("DELETE", "/v1/library/{id}") => on(filter, library::remove),
        ("GET", "/v1/invites/{token}") => on(filter, invites::lookup),
        ("GET", "/invite/{token}") => on(filter, pages::invite),
        ("GET", "/download") => on(filter, pages::download),
        ("GET", "/") => on(filter, pages::home),
        ("GET", "/privacy") => on(filter, pages::privacy),
        ("GET", "/v1/sign-in-ways") => on(filter, google::ways),
        ("POST", "/v1/sessions/google/start") => on(filter, google::start),
        ("POST", "/v1/sessions/google") => on(filter, google::sign_in),
        ("POST", "/v1/invites/accept/google") => on(filter, google::join),
        ("POST", "/v1/admin/people/{id}/reset-link") => on(filter, resets::create),
        ("DELETE", "/v1/admin/reset-links/{id}") => on(filter, resets::revoke),
        ("GET", "/v1/reset-links/{token}") => on(filter, resets::lookup),
        ("POST", "/v1/reset-links/use") => on(filter, resets::use_link),
        ("GET", "/reset/{token}") => on(filter, pages::reset),
        ("GET", "/v1/me/password") => on(filter, resets::my_password),
        ("PUT", "/v1/me/password") => on(filter, resets::set_my_password),
        ("POST", "/v1/work/claim") => on(filter, work::claim),
        ("POST", "/v1/work/{id}/renew") => on(filter, work::renew),
        ("POST", "/v1/work/{id}/uploaded") => on(filter, work::uploaded),
        ("POST", "/v1/work/{id}/quote") => on(filter, work::quote),
        ("POST", "/v1/work/{id}/task") => on(filter, work::task),
        ("POST", "/v1/work/{id}/progress") => on(filter, work::progress),
        ("POST", "/v1/work/{id}/succeeded") => on(filter, work::succeeded),
        ("POST", "/v1/work/{id}/downloaded") => on(filter, work::downloaded),
        ("PUT", "/v1/work/{id}/poster") => on(filter, work::poster),
        ("POST", "/v1/work/{id}/finished") => on(filter, work::finished),
        ("POST", "/v1/work/{id}/error") => on(filter, work::error),
        ("PUT", "/v1/refs/{id}/preview") => on(filter, refs::put_preview),
        ("GET", "/v1/drive/status") => on(filter, company_drive::status),
        ("GET", "/v1/drive/client") => on(filter, company_drive::client),
        ("PUT", "/v1/manage/drive") => on(filter, company_drive::connect),
        ("DELETE", "/v1/manage/drive") => on(filter, company_drive::disconnect),
        ("POST", "/v1/drive/uploads") => on(filter, company_drive::uploads),
        ("PUT", "/v1/generations/{id}/drive") => on(filter, company_drive::put_file),
        ("PUT", "/v1/projects/{id}/drive") => on(filter, company_drive::put_folder),
        _ => panic!("ROUTES lists {method} {path} but no handler answers it"),
    }
}

pub fn router(state: AppState) -> Router {
    let mut r = Router::new();
    for &(method, path, _needs_token) in ROUTES {
        r = r.route(path, handler(method, path));
    }
    r.fallback(|| async { ApiError::not_found() })
        .layer(DefaultBodyLimit::max(JSON_LIMIT))
        // once an update deadline has passed, an app or `takes` on an older version is refused here (426)
        .layer(axum::middleware::from_fn_with_state(state.clone(), updates::gate))
        .with_state(state)
}

async fn health() -> Json<Value> {
    Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")}))
}
