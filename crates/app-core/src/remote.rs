//! The team server as the app sees it: sign-in (`Gate`), the signed-in calls (`Remote`) and their HTTP versions.
//! The session token is sent only in the `Authorization` header and is never part of an error, a log line or `Debug`.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value};
use takes_core::manifest::ModelView;
use takes_core::types::MediaKind;
use takes_core::wire::{
    AcceptInviteBody, Changes, DriveStatusView, ErrorBody, GenerationView, NewGenerationBody, NewProjectBody, PatchProjectBody,
    ProjectView, SessionView, SignInBody, ACTOR_AGENT, ACTOR_HEADER,
};
use url::{Host, Url};

use crate::google::{GoogleJoin, GoogleSignIn, GoogleStart, SignInWays};
use crate::manage::{InviteInfo, InviteMade, Key, KeyPatch, KeyText, Keys, NewInvite, NewKey, People, Person, PersonPatch};
use crate::manage_models::{ModelPatch, RouteEntry};
use crate::password::{MyPassword, PasswordState, ResetInfo, ResetMade, UseReset};
use crate::work::{Answer, Claim};

pub const OFFLINE: &str = "Could not reach the server. Try again.";
/// A 5xx answer or one the app cannot read.
pub const SERVER_TROUBLE: &str = "The server has a problem. Try again in a moment.";
pub const SIGN_IN_AGAIN: &str = "Sign in again.";
pub const NEED_HTTPS: &str = "The server address must start with https://";
pub const NOT_INVITE: &str = "That is not an invite link.";
pub const NOT_RESET: &str = "That is not a reset link.";

/// Time to open a connection.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// A whole JSON answer.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);
/// A whole file body (references up to 200 MB, originals).
pub const FILE_TIMEOUT: Duration = Duration::from_secs(600);
/// Silence on the live stream after which the connection counts as lost (the server pings every 15 s).
pub const STREAM_SILENCE: Duration = Duration::from_secs(45);

/// JSON answers larger than this are not read.
const JSON_MAX: u64 = 256 * 1024 * 1024;
/// Error bodies larger than this are not read.
const ERROR_MAX: u64 = 64 * 1024;
/// A media file read into memory (`Remote::media`, used for posters) may be at most this large; larger files go to disk
/// through `Remote::media_to`.
pub const MEDIA_MAX: u64 = 20 * 1024 * 1024;

#[derive(Clone, Debug)]
pub enum RemoteError {
    /// No answer (transport errors, local IO). The text is for diagnosis only.
    Offline(String),
    /// The server answered with a 5xx or with something the app cannot read. The text is for diagnosis only.
    Server(String),
    /// The session is no longer valid.
    Unauthorized,
    /// The server refused with its own code and sentence.
    Api { status: u16, code: String, message: String, extra: Map<String, Value> },
}

impl RemoteError {
    /// The one plain sentence the editor sees.
    pub fn sentence(&self) -> String {
        match self {
            RemoteError::Offline(_) => OFFLINE.to_string(),
            RemoteError::Server(_) => SERVER_TROUBLE.to_string(),
            RemoteError::Unauthorized => SIGN_IN_AGAIN.to_string(),
            RemoteError::Api { message, .. } => message.clone(),
        }
    }
}

/// The calls a signed-in app makes.
pub trait Remote: Send + Sync {
    fn models(&self) -> Result<Vec<ModelView>, RemoteError>;
    /// `GET /v1/models/rev`: the change mark of the list `models` gives. Another mark than last time: the list changed.
    fn models_rev(&self) -> Result<String, RemoteError> {
        Err(RemoteError::Offline("this server has no change mark for its models".into()))
    }
    /// `GET /v1/me`: the signed-in person as the server has them now (a manager can change their role and name).
    fn me(&self) -> Result<takes_core::wire::UserView, RemoteError> {
        Err(RemoteError::Offline("this server does not say who is signed in".into()))
    }
    fn changes(&self, after: i64, limit: u32) -> Result<Changes, RemoteError>;
    fn create_project(&self, name: &str) -> Result<ProjectView, RemoteError>;
    fn patch_project(&self, id: &str, body: &PatchProjectBody) -> Result<ProjectView, RemoteError>;
    /// False when the server does not know the reference (404).
    fn claim_ref(&self, hash: &str) -> Result<bool, RemoteError>;
    fn create_generation(&self, body: &NewGenerationBody) -> Result<GenerationView, RemoteError>;
    /// A small media file (a poster) in memory; at most `MEDIA_MAX` bytes, else a refusal (`Api`, status 413).
    fn media(&self, kind: MediaKind, hex: &str) -> Result<Vec<u8>, RemoteError>;
    /// A media file of any size streamed into `dest` (whole or absent).
    fn media_to(&self, kind: MediaKind, hex: &str, dest: &Path) -> Result<(), RemoteError> {
        let bytes = self.media(kind, hex)?;
        std::fs::write(dest, bytes).map_err(|e| RemoteError::Offline(e.to_string()))
    }
    /// The original of a take from before making moved to the laptop (the server still has its file). A take made on
    /// a laptop has none on the server: 404.
    fn original(&self, generation_id: &str, dest: &Path) -> Result<(), RemoteError>;
    /// Cancels a video that is still queued on the server (`POST /v1/generations/{id}/cancel`): the row, or a 409
    /// `not_cancellable` once it is being made.
    fn cancel(&self, _server_id: &str) -> Result<GenerationView, RemoteError> {
        Err(RemoteError::Offline("this server cannot cancel".into()))
    }
    /// The video's last frame (a JPEG) into `dest`; false when the server has none.
    fn last_frame(&self, _server_id: &str, _dest: &Path) -> Result<bool, RemoteError> {
        Ok(false)
    }
    /// Blocks on the live stream, calling `on_event` for every change; returns when the stream ends or `stop` is set
    /// (checked at every line).
    fn listen(&self, on_event: &mut dyn FnMut(), stop: &AtomicBool) -> Result<(), RemoteError>;
    fn sign_out(&self) -> Result<(), RemoteError>;

    // The manager's calls (`/v1/admin/...`, managers and admins only; `manage.rs`).

    /// `GET /v1/admin/people`: the team's spend, its people and the open invites.
    fn people(&self) -> Result<People, RemoteError> {
        Err(no_manager_calls())
    }
    /// `PATCH /v1/admin/people/{id}`: the person as changed.
    fn patch_person(&self, _id: &str, _patch: &PersonPatch) -> Result<Person, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/admin/invites`: the links and the message to paste into Slack.
    fn invite(&self, _body: &NewInvite) -> Result<InviteMade, RemoteError> {
        Err(no_manager_calls())
    }
    /// `DELETE /v1/admin/invites/{id}`: the link stops working.
    fn cancel_invite(&self, _id: &str) -> Result<(), RemoteError> {
        Err(no_manager_calls())
    }
    /// `GET /v1/admin/keys`.
    fn keys(&self) -> Result<Keys, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/admin/keys`: the new key (a key the provider refuses is saved with its fault).
    fn add_key(&self, _body: &NewKey) -> Result<Key, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/admin/keys/{id}/key`: a key's new text, used at once.
    fn rotate_key(&self, _id: &str, _body: &KeyText) -> Result<Key, RemoteError> {
        Err(no_manager_calls())
    }
    /// `PATCH /v1/admin/keys/{id}`.
    fn patch_key(&self, _id: &str, _patch: &KeyPatch) -> Result<Key, RemoteError> {
        Err(no_manager_calls())
    }
    /// `DELETE /v1/admin/keys/{id}`: the key is removed for good, its secret erased.
    fn remove_key(&self, _id: &str) -> Result<(), RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/admin/keys/{id}/balance`: the key with a balance read now.
    fn refresh_balance(&self, _id: &str) -> Result<Key, RemoteError> {
        Err(no_manager_calls())
    }

    // Version 2: models as data and what managers see of everyone's work (`/v1/manage/...`; `manage_models.rs`,
    // `oversight.rs`). The answers are passed on as the server wrote them.

    /// `GET /v1/manage/models`: every model with its switch, the limit on its settings and its list of keys.
    fn manage_models(&self) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `PATCH /v1/manage/models/{id}`: the model as changed.
    fn patch_model(&self, _id: &str, _patch: &ModelPatch) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `PUT /v1/manage/models/{id}/routes`: the model with its new list of keys.
    fn set_routes(&self, _id: &str, _routes: &[RouteEntry]) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/manage/models/refresh`: the providers' own lists of models are read again; `{refresh}`.
    fn refresh_models(&self) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/manage/models/switch`: several models switched on or off; `{changed, skipped}`.
    fn switch_models(&self, _ids: &[String], _enabled: bool) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/manage/models/seen`: the manager has looked at the list; `{seen_at}`.
    fn models_seen(&self) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/manage/models/made-with` `{flow}`: the switch for all the models Google Flow can make.
    fn made_with_all(&self, _flow: bool) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `PUT /v1/admin/flow` `{enabled}`: the team's Google Flow option on or off.
    fn flow_switch(&self, _enabled: bool) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `GET /v1/manage/projects`: every project of the team, filtered by `query`.
    fn manage_projects(&self, _query: &[(String, String)]) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `GET /v1/manage/history`: one page of everyone's generations, filtered by `query`.
    fn manage_history(&self, _query: &[(String, String)]) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `GET /v1/admin/cost`: what was spent since a moment, grouped as `query` says (`by`, `since`).
    fn manage_spend(&self, _query: &[(String, String)]) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/manage/generations/{id}/give-up`: a manager gives up on a take whose laptop went silent.
    fn give_up_generation(&self, _server_id: &str) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }
    /// `POST /v1/generations/{id}/remove`: the caller's own video leaves their gallery (the server keeps the record).
    /// The answer is the row's `seq` after that, when the server says it.
    fn remove_generation(&self, _server_id: &str) -> Result<Option<i64>, RemoteError> {
        Err(RemoteError::Offline("this server cannot remove".into()))
    }
    /// `POST /v1/generations/{id}/restore`: a video the caller removed is back in their gallery. The answer is the
    /// row's `seq` after that.
    fn restore_generation(&self, _server_id: &str) -> Result<Option<i64>, RemoteError> {
        Err(RemoteError::Offline("this server cannot put a removed item back".into()))
    }
    /// `GET /v1/refs/{hash}/preview`: the compressed picture of a reference into `dest` (whole or absent).
    fn ref_preview(&self, _hash: &str, _dest: &Path) -> Result<(), RemoteError> {
        Err(RemoteError::Offline("this server has no reference previews".into()))
    }

    // Sharing a project (`sharing.rs`). The answers are passed on as the server wrote them.

    /// `GET /v1/team`: the id and the name of the people a project can be shared with.
    fn team(&self) -> Result<Value, RemoteError> {
        Err(no_sharing())
    }
    /// `GET /v1/projects/{id}/members`: who the project is shared with.
    fn project_members(&self, _project: &str) -> Result<Value, RemoteError> {
        Err(no_sharing())
    }
    /// `PUT /v1/projects/{id}/members/{user}`: shares the project with that person or changes their access.
    fn share_project(&self, _project: &str, _user: &str, _access: &str) -> Result<Value, RemoteError> {
        Err(no_sharing())
    }
    /// `DELETE /v1/projects/{id}/members/{user}`: takes the share back.
    fn unshare_project(&self, _project: &str, _user: &str) -> Result<Value, RemoteError> {
        Err(no_sharing())
    }

    // The team's library (`library.rs`). The answers are passed on as the server wrote them.

    /// `GET /v1/library`: one page of the team's library, filtered by `query`.
    fn library_list(&self, _query: &[(String, String)]) -> Result<Value, RemoteError> {
        Err(no_library())
    }
    /// `GET /v1/library/rev`: the library's change number.
    fn library_rev(&self) -> Result<i64, RemoteError> {
        Err(no_library())
    }
    /// `GET /v1/library/marks`: which of the takes this person can open in a project are in the library.
    fn library_marks(&self) -> Result<Value, RemoteError> {
        Err(no_library())
    }
    /// `PUT /v1/library/{id}`: saves a finished take to the library, or gives its clip a new name.
    fn library_save(&self, _generation: &str, _name: &str) -> Result<Value, RemoteError> {
        Err(no_library())
    }
    /// `DELETE /v1/library/{id}`: takes a clip out of the library (nothing is erased).
    fn library_remove(&self, _generation: &str) -> Result<Value, RemoteError> {
        Err(no_library())
    }

    // Agent tokens of the signed-in person (`claude.rs`: Connect Claude signs the `takes` program in with one).

    /// `POST /v1/agent-tokens`: a new agent token of the signed-in person, `{id, short, name, token}`. The token is in
    /// this answer only; it acts with the person's rights and its work is marked as an agent's.
    fn new_agent_token(&self, _name: &str) -> Result<Value, RemoteError> {
        Err(RemoteError::Offline("this server has no agent tokens".into()))
    }
    /// `DELETE /v1/agent-tokens/{id}`: one of the person's agent tokens stops working (one already revoked is fine).
    fn revoke_agent_token(&self, _id: &str) -> Result<(), RemoteError> {
        Err(RemoteError::Offline("this server has no agent tokens".into()))
    }

    // The update deadline (`update_deadline.rs`). The answers are passed on as the server wrote them.

    /// `GET /v1/app/deadline`: the newest version the server offers, the deadline that holds and the server's clock.
    fn update_deadline(&self) -> Result<Value, RemoteError> {
        Err(RemoteError::Offline("this server has no update deadline".into()))
    }
    /// `/v1/manage/update-deadline` with `method` GET (read, with who set it), PUT (set, with `body`) or DELETE
    /// (clear): the deadline as it stands after the call.
    fn manage_update_deadline(&self, _method: &str, _body: Option<&Value>) -> Result<Value, RemoteError> {
        Err(no_manager_calls())
    }

    // A forgotten password (`password.rs`).

    /// `POST /v1/admin/people/{id}/reset-link`: a reset link for that person, with the message to send them.
    fn make_reset_link(&self, _person: &str) -> Result<ResetMade, RemoteError> {
        Err(no_manager_calls())
    }
    /// `DELETE /v1/admin/reset-links/{id}`: the link stops working.
    fn cancel_reset_link(&self, _id: &str) -> Result<(), RemoteError> {
        Err(no_manager_calls())
    }
    /// `GET /v1/me/password`: whether the signed-in person has a password.
    fn my_password(&self) -> Result<PasswordState, RemoteError> {
        Err(RemoteError::Offline("this server cannot say whether there is a password".into()))
    }
    /// `PUT /v1/me/password`: the signed-in person's first password, or a new one for the one they have.
    fn set_my_password(&self, _body: &MyPassword) -> Result<PasswordState, RemoteError> {
        Err(RemoteError::Offline("this server cannot set a password".into()))
    }

    // Making on the laptop (`work.rs`, `docs/v2/LAPTOP.md`).

    /// `POST /v1/work/claim`: the next row of this person and this device that may be worked, with the sealed key
    /// its requests go to the key guard with; `None` when there is none (204).
    /// `holding`: the ids of the rows this app is working on right now (a row of this device that is leased but not
    /// in the list was left behind by an app that was closed, and is handed out again at once).
    fn work_claim(&self, _holding: &[String]) -> Result<Option<Claim>, RemoteError> {
        Err(no_work())
    }
    /// `POST /v1/work/{id}/{step}`: tells the server one step of a claimed row (the header `X-Takes-Lease` names the
    /// lease). The answer is `{"ok": true}` or what the server decided: what to do next. 409 `lease_lost`: the row
    /// was cancelled or is no longer this claim's.
    fn work_tell(&self, _id: &str, _lease: &str, _step: &str, _body: &Value) -> Result<Answer, RemoteError> {
        Err(no_work())
    }
    /// `PUT /v1/work/{id}/poster`: the small picture of a claimed row's result (a WebP).
    fn work_poster(&self, _id: &str, _lease: &str, _webp: &[u8]) -> Result<Answer, RemoteError> {
        Err(no_work())
    }
    /// `PUT /v1/refs/{hash}` with the facts of a reference as JSON: the server keeps the facts, never the file.
    fn put_ref_facts(&self, _hash: &str, _facts: &Value) -> Result<(), RemoteError> {
        Err(no_work())
    }
    /// `PUT /v1/refs/{hash}/preview`: the small picture of a reference (a WebP).
    // The team's Google Drive (`drive.rs`): one company account, whose sign-in the team server keeps.

    /// `GET /v1/drive/status`: whether the team's Drive can be used; the owner is also told whose account it is.
    fn drive_status(&self) -> Result<DriveStatusView, RemoteError> {
        Err(no_drive())
    }

    /// `GET /v1/drive/client` (the owner only): the Google client and where Google is. It carries the client's
    /// secret, so it is read straight into `Client` (whose `Debug` shows none of it) and never kept as text.
    fn drive_client(&self) -> Result<crate::drive::Client, RemoteError> {
        Err(no_drive())
    }

    /// `PUT /v1/manage/drive` (the owner only): hands the team server Google's refresh token for the company's
    /// account. The token is in no log line and no error text.
    fn drive_connect(&self, _refresh_token: &crate::drive::Hidden) -> Result<DriveStatusView, RemoteError> {
        Err(no_drive())
    }

    /// `DELETE /v1/manage/drive` (the owner only): the team server forgets the company account's sign-in.
    fn drive_disconnect(&self) -> Result<DriveStatusView, RemoteError> {
        Err(no_drive())
    }

    /// `POST /v1/drive/uploads` `{generation, name, bytes, mime}`: the one-time upload link of one of the caller's
    /// own finished takes. It is read straight into `UploadLink` (whose `Debug` shows none of it).
    fn drive_upload(&self, _body: &Value) -> Result<crate::drive::UploadLink, RemoteError> {
        Err(no_drive())
    }

    /// `PUT /v1/generations/{id}/drive` `{file_id}`: Google has the whole file of this take. The server checks it at
    /// Google and answers `{ok, link, open}`.
    fn drive_file(&self, _generation: &str, _body: &Value) -> Result<Value, RemoteError> {
        Err(no_drive())
    }

    /// `PUT /v1/projects/{id}/drive` `{anyone}` (managers and the owner): "Anyone with the link can view" for the
    /// project's folder. Answers `{anyone, link}`.
    fn drive_folder(&self, _project: &str, _body: &Value) -> Result<Value, RemoteError> {
        Err(no_drive())
    }

    fn put_ref_preview(&self, _hash: &str, _webp: &[u8]) -> Result<(), RemoteError> {
        Err(no_work())
    }

    // The person's agent through the app's door (`door_work.rs`, `docs/v2/MCP.md`).

    /// A call the app makes for the person's AI agent: `method` on the path `segments`, with a JSON body or none. It
    /// goes out with the app's own sign-in and device, like everything the app sends, and is marked as the agent's
    /// (`X-Takes-Actor: agent`), so the server records the work as the agent's. The answer is the server's JSON
    /// (`Null` for an empty one).
    fn agent_call(&self, _method: &str, _segments: &[&str], _body: Option<&Value>) -> Result<Value, RemoteError> {
        Err(RemoteError::Offline("this server takes no work from the app's door".into()))
    }
}

/// What a `Remote` without the work calls answers them.
fn no_drive() -> RemoteError {
    RemoteError::Api { status: 404, code: "drive_off".into(), message: crate::drive::NOT_SET_UP.into(), extra: Map::new() }
}

fn no_work() -> RemoteError {
    RemoteError::Offline("this server does not hand out work".into())
}

/// What a `Remote` without the library calls answers them.
fn no_library() -> RemoteError {
    RemoteError::Offline("this server has no library".into())
}

/// What a `Remote` without the sharing calls answers them.
fn no_sharing() -> RemoteError {
    RemoteError::Offline("this server cannot share projects".into())
}

/// What a `Remote` without the manager's calls answers them.
fn no_manager_calls() -> RemoteError {
    RemoteError::Offline("this server has no manager calls".into())
}

/// The calls made before there is a session.
pub trait Gate: Send + Sync {
    fn sign_in(&self, server: &str, body: &SignInBody) -> Result<SessionView, RemoteError>;
    fn accept_invite(&self, server: &str, body: &AcceptInviteBody) -> Result<SessionView, RemoteError>;
    fn connect(&self, server: &str, token: &str) -> Arc<dyn Remote>;
    /// `connect` for the app itself: every request names the device it comes from (`X-Takes-Device`), so the server
    /// knows which laptop a request is made on.
    fn connect_from(&self, server: &str, token: &str, _device: &str) -> Arc<dyn Remote> {
        self.connect(server, token)
    }
    /// `GET /v1/invites/{token}`: who an invite is for (404 `invite_not_found` for one that does not work).
    fn invite_info(&self, _server: &str, _token: &str) -> Result<InviteInfo, RemoteError> {
        Err(RemoteError::Offline("this server cannot look up invites".into()))
    }

    // Sign in with Google (`google.rs`).

    /// `GET /v1/sign-in-ways`: the ways the server lets a person in.
    fn sign_in_ways(&self, _server: &str) -> Result<SignInWays, RemoteError> {
        Err(no_google())
    }
    /// `POST /v1/sessions/google/start`: the address to open in the person's browser.
    fn google_start(&self, _server: &str, _body: &GoogleStart) -> Result<String, RemoteError> {
        Err(no_google())
    }
    /// `POST /v1/sessions/google`: the session of the person Google says signed in.
    fn google_sign_in(&self, _server: &str, _body: &GoogleSignIn) -> Result<SessionView, RemoteError> {
        Err(no_google())
    }
    /// `POST /v1/invites/accept/google`: the invite is used by the person Google says signed in.
    fn google_join(&self, _server: &str, _body: &GoogleJoin) -> Result<SessionView, RemoteError> {
        Err(no_google())
    }

    // A forgotten password (`password.rs`).

    /// `GET /v1/reset-links/{token}`: whose password a reset link sets (404 `reset_not_found` for one that does not work).
    fn reset_info(&self, _server: &str, _token: &str) -> Result<ResetInfo, RemoteError> {
        Err(RemoteError::Offline("this server cannot look up reset links".into()))
    }
    /// `POST /v1/reset-links/use`: the new password is set and the person is signed in.
    fn use_reset(&self, _server: &str, _body: &UseReset) -> Result<SessionView, RemoteError> {
        Err(RemoteError::Offline("this server has no reset links".into()))
    }
}

/// What a `Gate` without the Google calls answers them.
fn no_google() -> RemoteError {
    RemoteError::Offline("this server has no Google sign-in".into())
}

/// The server's origin from what the editor typed: `https` always, `http` only for this computer.
pub fn check_server_url(raw: &str) -> Result<String, String> {
    let url = Url::parse(raw.trim()).map_err(|_| NEED_HTTPS.to_string())?;
    // a name or password in the address is refused, not stripped: "http://localhost@evil.com" must not look local
    if !url.username().is_empty() || url.password().is_some() {
        return Err(NEED_HTTPS.to_string());
    }
    let local = match url.host() {
        Some(Host::Domain(d)) => d == "localhost",
        Some(Host::Ipv4(ip)) => ip == std::net::Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(ip)) => ip == std::net::Ipv6Addr::LOCALHOST,
        None => return Err(NEED_HTTPS.to_string()),
    };
    match url.scheme() {
        "https" => {}
        "http" if local => {}
        _ => return Err(NEED_HTTPS.to_string()),
    }
    Ok(url.origin().ascii_serialization())
}

/// `<origin>/invite/<token>` into the origin and the token.
pub fn parse_invite_link(link: &str) -> Result<(String, String), String> {
    parse_link(link, "invite", NOT_INVITE)
}

/// `<origin>/reset/<token>` into the origin and the token.
pub fn parse_reset_link(link: &str) -> Result<(String, String), String> {
    parse_link(link, "reset", NOT_RESET)
}

/// `<origin>/<word>/<token>` into the origin and the token; anything else is refused with `not`.
fn parse_link(link: &str, word: &str, not: &str) -> Result<(String, String), String> {
    let not = || not.to_string();
    let url = Url::parse(link.trim()).map_err(|_| not())?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(not());
    }
    let segments: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
    match segments.as_slice() {
        [first, token] if *first == word && is_token(token) => Ok((url.origin().ascii_serialization(), token.to_string())),
        _ => Err(not()),
    }
}

fn is_token(t: &str) -> bool {
    !t.is_empty() && t.len() <= 256 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `<data>/accounts/<host and port, every character outside a-z and 0-9 turned into _>_<user id>`.
pub fn account_dir(data: &Path, origin: &str, user_id: &str) -> PathBuf {
    let place = match Url::parse(origin) {
        Ok(u) => match u.port() {
            Some(port) => format!("{}:{port}", u.host_str().unwrap_or_default()),
            None => u.host_str().unwrap_or_default().to_string(),
        },
        Err(_) => origin.to_string(),
    };
    let place: String = place.chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { '_' }).collect();
    // the user id comes from the server; it never names a folder outside `accounts`
    let user: String = user_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    data.join("accounts").join(format!("{place}_{user}"))
}

/// One agent for every call: 5 s to connect, no redirects (a redirect could carry the password elsewhere).
fn agent() -> ureq::Agent {
    agent_builder().build()
}

fn agent_builder() -> ureq::AgentBuilder {
    ureq::AgentBuilder::new()
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(STREAM_SILENCE)
        .timeout_write(ANSWER_TIMEOUT)
        .redirects(0)
        .user_agent(concat!("takes-app/", env!("CARGO_PKG_VERSION")))
        // every request names the app's version: after an update deadline the server refuses an older one (426)
        .middleware(|req: ureq::Request, next: ureq::MiddlewareNext| next.handle(req.set(VERSION_HEADER, env!("CARGO_PKG_VERSION"))))
}

/// The header every request of the app and of `takes` names its version in (the workspace's one version).
pub const VERSION_HEADER: &str = "X-Takes-Version";
/// The header the app names its device in: a random id made once and kept in the data folder (`settings.json`).
pub const DEVICE_HEADER: &str = "X-Takes-Device";
/// The header a body that is no JSON (the small picture) names its lease in.
pub const LEASE_HEADER: &str = "X-Takes-Lease";
/// The server's code for "this version is too old to go on" (426, after an update deadline has passed).
pub const UPGRADE_REQUIRED: &str = "upgrade_required";

/// Whether a call failed because its connection was reset or aborted (os error 10054 / 10053 on Windows): what a kept
/// connection to a server process that was killed and started again gives. ureq checks a kept connection before it
/// reuses it, but takes a reset as a failed request instead of dropping the connection. A refused connection or a
/// time-out is not this. (ureq also reports a connection closed before any answer came as aborted.)
fn connection_reset(e: &ureq::Error) -> bool {
    let ureq::Error::Transport(t) = e else { return false };
    let Some(io) = std::error::Error::source(t).and_then(|s| s.downcast_ref::<std::io::Error>()) else { return false };
    matches!(io.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted)
}

/// A 2xx answer, or the error it stands for. `unauthorized`: a 401 means the session ended (signed-in calls);
/// otherwise a 401 with an error body is the server's sentence (sign-in: a wrong password).
fn answer(result: Result<ureq::Response, ureq::Error>, unauthorized: bool) -> Result<ureq::Response, RemoteError> {
    match result {
        Ok(resp) if (200..300).contains(&resp.status()) => Ok(resp),
        Ok(resp) => Err(RemoteError::Server(format!("unexpected answer {}", resp.status()))),
        Err(ureq::Error::Status(status, resp)) => Err(status_error(status, resp, unauthorized)),
        Err(ureq::Error::Transport(t)) => Err(RemoteError::Offline(t.to_string())),
    }
}

fn status_error(status: u16, resp: ureq::Response, unauthorized: bool) -> RemoteError {
    if status == 401 && unauthorized {
        return RemoteError::Unauthorized;
    }
    if status >= 500 {
        return RemoteError::Server(format!("server error {status}"));
    }
    match serde_json::from_reader::<_, ErrorBody>(resp.into_reader().take(ERROR_MAX)) {
        Ok(b) => RemoteError::Api { status, code: b.error.code, message: b.error.message, extra: b.error.extra },
        Err(_) if status == 401 => RemoteError::Unauthorized,
        Err(_) => RemoteError::Server(format!("unreadable answer {status}")),
    }
}

/// A manager call's answer (`HttpRemote::admin`): as `answer`, except that a 5xx carrying the server's error body is its
/// sentence (a provider that fails a balance read is 502 with one). A 5xx without it (a proxy in front of the server)
/// is still server trouble.
fn admin_answer(reply: Reply) -> Result<ureq::Response, RemoteError> {
    match reply {
        Err(ureq::Error::Status(status, resp)) if status >= 500 => {
            Err(match serde_json::from_reader::<_, ErrorBody>(resp.into_reader().take(ERROR_MAX)) {
                Ok(b) => RemoteError::Api { status, code: b.error.code, message: b.error.message, extra: b.error.extra },
                Err(_) => RemoteError::Server(format!("server error {status}")),
            })
        }
        reply => answer(reply, true),
    }
}

/// The error without `secret` in its diagnosis text (a transport error names the address it went to).
fn hide_in(e: RemoteError, secret: &str) -> RemoteError {
    let hide = |text: String| if secret.is_empty() { text } else { text.replace(secret, "...") };
    match e {
        RemoteError::Offline(t) => RemoteError::Offline(hide(t)),
        RemoteError::Server(t) => RemoteError::Server(hide(t)),
        other => other,
    }
}

fn json<T: DeserializeOwned>(resp: ureq::Response) -> Result<T, RemoteError> {
    serde_json::from_reader(resp.into_reader().take(JSON_MAX))
        .map_err(|e| RemoteError::Server(format!("unreadable answer: {e}")))
}

fn body<T: Serialize>(v: &T) -> Result<String, RemoteError> {
    serde_json::to_string(v).map_err(|e| RemoteError::Offline(e.to_string()))
}

/// `origin` + the path segments (each encoded) + the query.
fn build_url(origin: &str, segments: &[&str], query: &[(&str, &str)]) -> Result<String, RemoteError> {
    let mut url = Url::parse(origin).map_err(|_| RemoteError::Offline("bad server address".into()))?;
    url.path_segments_mut().map_err(|_| RemoteError::Offline("bad server address".into()))?.clear().extend(segments);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url.into())
}

/// Streams a body into `dest` through a `.part` file next to it, so `dest` is either whole or absent.
fn save(resp: ureq::Response, dest: &Path) -> Result<(), RemoteError> {
    let local = |e: std::io::Error| RemoteError::Offline(e.to_string());
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(local)?;
    }
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = (|| {
        let mut out = File::create(&part)?;
        std::io::copy(&mut resp.into_reader(), &mut out)?;
        out.sync_all()?;
        drop(out);
        std::fs::rename(&part, dest)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map_err(local)
}

/// Sign-in over HTTP.
#[derive(Clone)]
pub struct HttpGate {
    agent: ureq::Agent,
}

impl Default for HttpGate {
    fn default() -> HttpGate {
        HttpGate::new()
    }
}

impl HttpGate {
    /// Its agent keeps no connection between calls. Sign-ins are rare, and ureq takes a kept connection that the
    /// server reset (a server process that was killed and started again does that on Windows) as a failed request
    /// instead of dropping it: the first sign-in after a server restart said "Could not reach the server".
    pub fn new() -> HttpGate {
        HttpGate { agent: agent_builder().max_idle_connections(0).build() }
    }

    fn post<B: Serialize>(&self, server: &str, path: &[&str], b: &B) -> Result<SessionView, RemoteError> {
        let url = build_url(server, path, &[])?;
        let req = self.agent.post(&url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json");
        json(answer(req.send_string(&body(b)?), false)?)
    }

    /// A Google sign-in call: as `post`, but a 5xx that carries the server's own sentence is that sentence ("Google
    /// could not be reached" is a 503 of the server), not "the server has a problem".
    fn post_google<B: Serialize, T: DeserializeOwned>(&self, server: &str, path: &[&str], b: &B) -> Result<T, RemoteError> {
        let url = build_url(server, path, &[])?;
        let req = self.agent.post(&url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json");
        match req.send_string(&body(b)?) {
            Err(ureq::Error::Status(status, resp)) if status >= 500 => {
                Err(match serde_json::from_reader::<_, ErrorBody>(resp.into_reader().take(ERROR_MAX)) {
                    Ok(b) => RemoteError::Api { status, code: b.error.code, message: b.error.message, extra: b.error.extra },
                    Err(_) => RemoteError::Server(format!("server error {status}")),
                })
            }
            reply => json(answer(reply, false)?),
        }
    }
}

impl Gate for HttpGate {
    fn sign_in(&self, server: &str, body: &SignInBody) -> Result<SessionView, RemoteError> {
        self.post(server, &["v1", "sessions"], body)
    }

    fn accept_invite(&self, server: &str, body: &AcceptInviteBody) -> Result<SessionView, RemoteError> {
        self.post(server, &["v1", "invites", "accept"], body)
    }

    fn connect(&self, server: &str, token: &str) -> Arc<dyn Remote> {
        Arc::new(HttpRemote::new(server, token))
    }

    fn connect_from(&self, server: &str, token: &str, device: &str) -> Arc<dyn Remote> {
        Arc::new(HttpRemote::new(server, token).from_device(device))
    }

    /// No session is sent. The token is in the address, so it is taken out of any diagnosis text.
    fn invite_info(&self, server: &str, token: &str) -> Result<InviteInfo, RemoteError> {
        let url = build_url(server, &["v1", "invites", token], &[])?;
        let reply = self.agent.get(&url).timeout(ANSWER_TIMEOUT).call();
        answer(reply, false).and_then(json).map_err(|e| hide_in(e, token))
    }

    /// Asked while the person is still typing the address: a short wait, so a server that is not there costs little.
    fn sign_in_ways(&self, server: &str) -> Result<SignInWays, RemoteError> {
        let url = build_url(server, &["v1", "sign-in-ways"], &[])?;
        answer(self.agent.get(&url).timeout(CONNECT_TIMEOUT).call(), false).and_then(json)
    }

    fn google_start(&self, server: &str, b: &GoogleStart) -> Result<String, RemoteError> {
        let made: Value = self.post_google(server, &["v1", "sessions", "google", "start"], b)?;
        made.get("url").and_then(Value::as_str).map(str::to_string).ok_or_else(|| RemoteError::Server("the answer has no address".into()))
    }

    fn google_sign_in(&self, server: &str, b: &GoogleSignIn) -> Result<SessionView, RemoteError> {
        self.post_google(server, &["v1", "sessions", "google"], b)
    }

    fn google_join(&self, server: &str, b: &GoogleJoin) -> Result<SessionView, RemoteError> {
        self.post_google(server, &["v1", "invites", "accept", "google"], b).map_err(|e| hide_in(e, &b.token))
    }

    /// No session is sent. The link's secret is in the address, so it is taken out of any diagnosis text.
    fn reset_info(&self, server: &str, token: &str) -> Result<ResetInfo, RemoteError> {
        let url = build_url(server, &["v1", "reset-links", token], &[])?;
        let reply = self.agent.get(&url).timeout(ANSWER_TIMEOUT).call();
        answer(reply, false).and_then(json).map_err(|e| hide_in(e, token))
    }

    fn use_reset(&self, server: &str, b: &UseReset) -> Result<SessionView, RemoteError> {
        self.post(server, &["v1", "reset-links", "use"], b).map_err(|e| hide_in(e, &b.token))
    }
}

/// What one try of a request came to: the answer, or ureq's error (local failures, such as a file that cannot be
/// opened, are a `RemoteError` around it).
type Reply = Result<ureq::Response, ureq::Error>;

/// The signed-in calls over HTTP with `Authorization: Bearer <token>`. Every call is safe to send twice, so one whose
/// connection was reset is sent once more (`call`):
/// - the GETs (models, changes, media, references, originals, last frames, the stream) only read;
/// - a new request (`create_generation`): the server answers a known `client_key` with the row it stored;
/// - `claim_ref`, `put_ref_facts` and `put_ref_preview`: a reference is named by its hash, and the same facts or the
///   same small picture again change nothing;
/// - the work calls (`work_claim`, `work_tell`, `work_poster`): the server takes the same step of the same lease
///   again as done, and a claim sent twice hands the same row out once;
/// - `patch_project` sends the same name and archive flag again;
/// - `create_project`: a second try answers `name_taken` with the project's id, which the drain binds to;
/// - `cancel`: a second try answers 409 `not_cancellable` naming `cancelled`, which counts as cancelled;
/// - `sign_out`: a second try finds the session ended (401), which counts as signed out;
/// - the manager's calls: the GETs and the balance read only read, a PATCH or a key's new text sends the same values
///   again, and a second try of a new key whose first one arrived answers 409 `label_taken`. A second try of an invite
///   whose first one arrived makes a second open invite for the same person: both are listed, either can be cancelled.
///   A model's change and its list of keys (`patch_model`, `set_routes`) send the same values again;
/// - `remove_generation` and `restore_generation`: a second try finds the video removed (or put back) already and
///   answers the same;
/// - `revoke_agent_token`: a second try finds the token revoked already and answers the same. `new_agent_token` is the
///   one call that is never sent twice (a second one would make a token nobody holds): it goes out on a new connection.
pub struct HttpRemote {
    origin: String,
    token: String,
    /// The device this app runs on (a random id of its data folder), named in every request; empty for a caller
    /// that is no app.
    device: String,
    /// Keeps connections between calls (posters and media over the internet).
    agent: ureq::Agent,
    /// Keeps none: the second try of a call whose connection was reset goes out on a new connection.
    fresh: ureq::Agent,
}

/// Shows the server only: the token never appears in `Debug`.
impl std::fmt::Debug for HttpRemote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRemote").field("origin", &self.origin).finish_non_exhaustive()
    }
}

impl HttpRemote {
    pub fn new(origin: &str, token: &str) -> HttpRemote {
        HttpRemote {
            origin: origin.to_string(),
            token: token.to_string(),
            device: String::new(),
            agent: agent(),
            fresh: agent_builder().max_idle_connections(0).build(),
        }
    }

    /// The same remote, naming `device` in every request (`X-Takes-Device`).
    pub fn from_device(mut self, device: &str) -> HttpRemote {
        self.device = device.to_string();
        self
    }

    /// `method` on `url` through `agent`, with the session token and the device.
    fn authed(&self, agent: &ureq::Agent, method: &str, url: &str) -> ureq::Request {
        let req = agent.request(method, url).set("Authorization", &format!("Bearer {}", self.token));
        if self.device.is_empty() {
            req
        } else {
            req.set(DEVICE_HEADER, &self.device)
        }
    }

    /// One call: `send` builds and sends the request on the agent it is given, and the answer is read (`answer`). When
    /// the connection was reset or aborted (`connection_reset`: a kept connection to a server that was restarted), the
    /// request is sent once more, on a new connection, so the editor sees no error. Never for a refused connection or a
    /// time-out, never a third time.
    fn call(&self, send: impl Fn(&ureq::Agent) -> Result<Reply, RemoteError>) -> Result<ureq::Response, RemoteError> {
        answer(self.try_twice(send)?, true)
    }

    /// `send` on the kept connection, and once more on a new one when that was reset (see `call`); the reply as it came.
    fn try_twice(&self, send: impl Fn(&ureq::Agent) -> Result<Reply, RemoteError>) -> Result<Reply, RemoteError> {
        Ok(match send(&self.agent)? {
            Err(e) if connection_reset(&e) => send(&self.fresh)?,
            reply => reply,
        })
    }

    /// A manager call (`/v1/admin/...`) with an optional JSON body, through `try_twice` like every other call; the
    /// answer is read by `admin_answer`, so a 5xx with the server's sentence is that sentence.
    fn admin(&self, method: &str, segments: &[&str], body: Option<String>) -> Result<ureq::Response, RemoteError> {
        let url = build_url(&self.origin, segments, &[])?;
        admin_answer(self.try_twice(|agent| {
            let req = self.authed(agent, method, &url).timeout(ANSWER_TIMEOUT);
            Ok(match &body {
                Some(text) => req.set("Content-Type", "application/json").send_string(text),
                None => req.call(),
            })
        })?)
    }

    /// A manager's read with a query (`/v1/manage/...`): sent like every other call, answered like `admin`.
    fn manage_get(&self, segments: &[&str], query: &[(String, String)]) -> Result<Value, RemoteError> {
        let pairs: Vec<(&str, &str)> = query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let url = build_url(&self.origin, segments, &pairs)?;
        json(admin_answer(self.try_twice(|agent| Ok(self.authed(agent, "GET", &url).timeout(ANSWER_TIMEOUT).call()))?)?)
    }

    fn get_json<T: DeserializeOwned>(&self, segments: &[&str], query: &[(&str, &str)]) -> Result<T, RemoteError> {
        let url = build_url(&self.origin, segments, query)?;
        json(self.call(|agent| Ok(self.authed(agent, "GET", &url).timeout(ANSWER_TIMEOUT).call()))?)
    }

    fn send_json<B: Serialize, T: DeserializeOwned>(&self, method: &str, segments: &[&str], b: &B) -> Result<T, RemoteError> {
        let url = build_url(&self.origin, segments, &[])?;
        let text = body(b)?;
        json(self.call(|agent| {
            Ok(self.authed(agent, method, &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json").send_string(&text))
        })?)
    }

    fn get_file(&self, segments: &[&str]) -> Result<ureq::Response, RemoteError> {
        let url = build_url(&self.origin, segments, &[])?;
        self.call(|agent| Ok(self.authed(agent, "GET", &url).timeout(FILE_TIMEOUT).call()))
    }
}

impl Remote for HttpRemote {
    fn models(&self) -> Result<Vec<ModelView>, RemoteError> {
        self.get_json(&["v1", "models"], &[])
    }

    fn models_rev(&self) -> Result<String, RemoteError> {
        let v: Value = self.get_json(&["v1", "models", "rev"], &[])?;
        v.get("rev").and_then(Value::as_str).map(str::to_string).ok_or_else(|| RemoteError::Server("unreadable answer: no rev".into()))
    }

    fn me(&self) -> Result<takes_core::wire::UserView, RemoteError> {
        self.get_json(&["v1", "me"], &[])
    }

    fn changes(&self, after: i64, limit: u32) -> Result<Changes, RemoteError> {
        self.get_json(&["v1", "changes"], &[("after", &after.to_string()), ("limit", &limit.to_string())])
    }

    fn create_project(&self, name: &str) -> Result<ProjectView, RemoteError> {
        self.send_json("POST", &["v1", "projects"], &NewProjectBody { name: name.to_string() })
    }

    fn patch_project(&self, id: &str, body: &PatchProjectBody) -> Result<ProjectView, RemoteError> {
        self.send_json("PATCH", &["v1", "projects", id], body)
    }

    fn claim_ref(&self, hash: &str) -> Result<bool, RemoteError> {
        let url = build_url(&self.origin, &["v1", "refs", hash, "claim"], &[])?;
        match self.call(|agent| Ok(self.authed(agent, "POST", &url).timeout(ANSWER_TIMEOUT).call())) {
            Ok(_) => Ok(true),
            // only a 404 with the server's error body means "no such file"; a bare 404 (a proxy, a wrong address) is
            // no answer from the team server and stays Offline, so a file is never wrongly re-sent or given up on
            Err(RemoteError::Api { status: 404, .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn create_generation(&self, body: &NewGenerationBody) -> Result<GenerationView, RemoteError> {
        self.send_json("POST", &["v1", "generations"], body)
    }

    fn media(&self, kind: MediaKind, hex: &str) -> Result<Vec<u8>, RemoteError> {
        let resp = self.get_file(&["v1", "media", kind.dir(), hex])?;
        let mut out = Vec::new();
        // one byte more than allowed tells a file that is too large from one that is exactly at the limit
        resp.into_reader().take(MEDIA_MAX + 1).read_to_end(&mut out).map_err(|e| RemoteError::Offline(e.to_string()))?;
        if out.len() as u64 > MEDIA_MAX {
            // the server answered: this is a file the app will not use, not a lost connection (a poster fetch counts it
            // as a failure and gives up after its tries, instead of waiting for ever)
            return Err(RemoteError::Api {
                status: 413,
                code: "local".into(),
                message: format!("A media file larger than {MEDIA_MAX} bytes was not read into memory."),
                extra: Map::new(),
            });
        }
        Ok(out)
    }

    fn media_to(&self, kind: MediaKind, hex: &str, dest: &Path) -> Result<(), RemoteError> {
        save(self.get_file(&["v1", "media", kind.dir(), hex])?, dest)
    }

    fn original(&self, generation_id: &str, dest: &Path) -> Result<(), RemoteError> {
        save(self.get_file(&["v1", "generations", generation_id, "original"])?, dest)
    }

    fn cancel(&self, server_id: &str) -> Result<GenerationView, RemoteError> {
        self.send_json("POST", &["v1", "generations", server_id, "cancel"], &serde_json::json!({}))
    }

    fn last_frame(&self, server_id: &str, dest: &Path) -> Result<bool, RemoteError> {
        match self.get_file(&["v1", "generations", server_id, "last-frame"]) {
            Ok(resp) => save(resp, dest).map(|()| true),
            Err(RemoteError::Api { status: 404, .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn listen(&self, on_event: &mut dyn FnMut(), stop: &AtomicBool) -> Result<(), RemoteError> {
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        // no overall deadline: the stream stays open; 45 s of silence (three missed pings) ends it
        let url = build_url(&self.origin, &["v1", "stream"], &[])?;
        let resp = self.call(|agent| Ok(self.authed(agent, "GET", &url).set("Accept", "text/event-stream").call()))?;
        let mut lines = BufReader::new(resp.into_reader());
        let mut line = String::new();
        loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            line.clear();
            match lines.read_line(&mut line) {
                Ok(0) => return Ok(()),
                Ok(_) => {
                    if let Some(name) = line.trim_end().strip_prefix("event:") {
                        if name.trim() == "change" {
                            on_event();
                        }
                    }
                }
                Err(e) => return Err(RemoteError::Offline(e.to_string())),
            }
        }
    }

    /// A session the server says is over (401) is signed out too: a second try after a reset finds it ended by the
    /// first.
    fn sign_out(&self) -> Result<(), RemoteError> {
        let url = build_url(&self.origin, &["v1", "sessions", "current"], &[])?;
        match self.call(|agent| Ok(self.authed(agent, "DELETE", &url).timeout(ANSWER_TIMEOUT).call())) {
            Ok(_) | Err(RemoteError::Unauthorized) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn people(&self) -> Result<People, RemoteError> {
        json(self.admin("GET", &["v1", "admin", "people"], None)?)
    }

    fn patch_person(&self, id: &str, patch: &PersonPatch) -> Result<Person, RemoteError> {
        json(self.admin("PATCH", &["v1", "admin", "people", id], Some(body(patch)?))?)
    }

    fn invite(&self, b: &NewInvite) -> Result<InviteMade, RemoteError> {
        json(self.admin("POST", &["v1", "admin", "invites"], Some(body(b)?))?)
    }

    fn cancel_invite(&self, id: &str) -> Result<(), RemoteError> {
        self.admin("DELETE", &["v1", "admin", "invites", id], None).map(|_| ())
    }

    fn keys(&self) -> Result<Keys, RemoteError> {
        json(self.admin("GET", &["v1", "admin", "keys"], None)?)
    }

    fn add_key(&self, b: &NewKey) -> Result<Key, RemoteError> {
        json(self.admin("POST", &["v1", "admin", "keys"], Some(body(b)?))?)
    }

    fn rotate_key(&self, id: &str, b: &KeyText) -> Result<Key, RemoteError> {
        json(self.admin("POST", &["v1", "admin", "keys", id, "key"], Some(body(b)?))?)
    }

    fn patch_key(&self, id: &str, patch: &KeyPatch) -> Result<Key, RemoteError> {
        json(self.admin("PATCH", &["v1", "admin", "keys", id], Some(body(patch)?))?)
    }

    fn remove_key(&self, id: &str) -> Result<(), RemoteError> {
        self.admin("DELETE", &["v1", "admin", "keys", id], None).map(|_| ())
    }

    fn refresh_balance(&self, id: &str) -> Result<Key, RemoteError> {
        json(self.admin("POST", &["v1", "admin", "keys", id, "balance"], Some("{}".into()))?)
    }

    fn manage_models(&self) -> Result<Value, RemoteError> {
        self.manage_get(&["v1", "manage", "models"], &[])
    }

    fn patch_model(&self, id: &str, patch: &ModelPatch) -> Result<Value, RemoteError> {
        json(self.admin("PATCH", &["v1", "manage", "models", id], Some(body(patch)?))?)
    }

    fn set_routes(&self, id: &str, routes: &[RouteEntry]) -> Result<Value, RemoteError> {
        let list = serde_json::json!({ "routes": routes });
        json(self.admin("PUT", &["v1", "manage", "models", id, "routes"], Some(body(&list)?))?)
    }

    fn refresh_models(&self) -> Result<Value, RemoteError> {
        json(self.admin("POST", &["v1", "manage", "models", "refresh"], Some("{}".into()))?)
    }

    fn switch_models(&self, ids: &[String], enabled: bool) -> Result<Value, RemoteError> {
        let wanted = serde_json::json!({ "ids": ids, "enabled": enabled });
        json(self.admin("POST", &["v1", "manage", "models", "switch"], Some(body(&wanted)?))?)
    }

    fn models_seen(&self) -> Result<Value, RemoteError> {
        json(self.admin("POST", &["v1", "manage", "models", "seen"], Some("{}".into()))?)
    }

    fn made_with_all(&self, flow: bool) -> Result<Value, RemoteError> {
        json(self.admin("POST", &["v1", "manage", "models", "made-with"], Some(body(&serde_json::json!({ "flow": flow }))?))?)
    }

    fn flow_switch(&self, enabled: bool) -> Result<Value, RemoteError> {
        json(self.admin("PUT", &["v1", "admin", "flow"], Some(body(&serde_json::json!({ "enabled": enabled }))?))?)
    }

    fn manage_projects(&self, query: &[(String, String)]) -> Result<Value, RemoteError> {
        self.manage_get(&["v1", "manage", "projects"], query)
    }

    fn manage_history(&self, query: &[(String, String)]) -> Result<Value, RemoteError> {
        self.manage_get(&["v1", "manage", "history"], query)
    }

    fn manage_spend(&self, query: &[(String, String)]) -> Result<Value, RemoteError> {
        self.manage_get(&["v1", "admin", "cost"], query)
    }

    fn give_up_generation(&self, server_id: &str) -> Result<Value, RemoteError> {
        json(self.admin("POST", &["v1", "manage", "generations", server_id, "give-up"], None)?)
    }

    fn remove_generation(&self, server_id: &str) -> Result<Option<i64>, RemoteError> {
        let v: Value = self.send_json("POST", &["v1", "generations", server_id, "remove"], &serde_json::json!({}))?;
        Ok(v.get("seq").and_then(Value::as_i64))
    }

    fn restore_generation(&self, server_id: &str) -> Result<Option<i64>, RemoteError> {
        let v: Value = self.send_json("POST", &["v1", "generations", server_id, "restore"], &serde_json::json!({}))?;
        Ok(v.get("seq").and_then(Value::as_i64))
    }

    fn ref_preview(&self, hash: &str, dest: &Path) -> Result<(), RemoteError> {
        save(self.get_file(&["v1", "refs", hash, "preview"])?, dest)
    }

    fn team(&self) -> Result<Value, RemoteError> {
        self.get_json(&["v1", "team"], &[])
    }

    fn project_members(&self, project: &str) -> Result<Value, RemoteError> {
        self.get_json(&["v1", "projects", project, "members"], &[])
    }

    /// Sent twice it shares once: the same access again changes nothing.
    fn share_project(&self, project: &str, user: &str, access: &str) -> Result<Value, RemoteError> {
        self.send_json("PUT", &["v1", "projects", project, "members", user], &serde_json::json!({ "access": access }))
    }

    /// Sent twice it takes back once: a share that is not there changes nothing.
    fn unshare_project(&self, project: &str, user: &str) -> Result<Value, RemoteError> {
        let url = build_url(&self.origin, &["v1", "projects", project, "members", user], &[])?;
        json(self.call(|agent| Ok(self.authed(agent, "DELETE", &url).timeout(ANSWER_TIMEOUT).call()))?)
    }

    fn library_list(&self, query: &[(String, String)]) -> Result<Value, RemoteError> {
        let pairs: Vec<(&str, &str)> = query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        self.get_json(&["v1", "library"], &pairs)
    }

    fn library_rev(&self) -> Result<i64, RemoteError> {
        let v: Value = self.get_json(&["v1", "library", "rev"], &[])?;
        v.get("rev").and_then(Value::as_i64).ok_or_else(|| RemoteError::Server("unreadable answer: no rev".into()))
    }

    fn library_marks(&self) -> Result<Value, RemoteError> {
        self.get_json(&["v1", "library", "marks"], &[])
    }

    /// Sent twice it saves once: the same take with the same name again changes nothing.
    fn library_save(&self, generation: &str, name: &str) -> Result<Value, RemoteError> {
        self.send_json("PUT", &["v1", "library", generation], &serde_json::json!({ "name": name }))
    }

    /// Sent twice it takes out once: a take that is not in the library changes nothing.
    fn library_remove(&self, generation: &str) -> Result<Value, RemoteError> {
        let url = build_url(&self.origin, &["v1", "library", generation], &[])?;
        json(self.call(|agent| Ok(self.authed(agent, "DELETE", &url).timeout(ANSWER_TIMEOUT).call()))?)
    }

    fn new_agent_token(&self, name: &str) -> Result<Value, RemoteError> {
        let url = build_url(&self.origin, &["v1", "agent-tokens"], &[])?;
        let text = body(&serde_json::json!({ "name": name }))?;
        let req = self.authed(&self.fresh, "POST", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json");
        json(answer(req.send_string(&text), true)?)
    }

    fn revoke_agent_token(&self, id: &str) -> Result<(), RemoteError> {
        let url = build_url(&self.origin, &["v1", "agent-tokens", id], &[])?;
        self.call(|agent| Ok(self.authed(agent, "DELETE", &url).timeout(ANSWER_TIMEOUT).call())).map(|_| ())
    }

    fn update_deadline(&self) -> Result<Value, RemoteError> {
        self.get_json(&["v1", "app", "deadline"], &[])
    }

    /// Sent twice it sets the same deadline again, or clears one that is cleared.
    fn manage_update_deadline(&self, method: &str, b: Option<&Value>) -> Result<Value, RemoteError> {
        let text = match b {
            Some(b) => Some(body(b)?),
            None => None,
        };
        json(self.admin(method, &["v1", "manage", "update-deadline"], text)?)
    }

    /// Sent twice it makes two links, and the second ends the first: only the one in the answer works.
    fn make_reset_link(&self, person: &str) -> Result<ResetMade, RemoteError> {
        json(self.admin("POST", &["v1", "admin", "people", person, "reset-link"], Some("{}".into()))?)
    }

    fn cancel_reset_link(&self, id: &str) -> Result<(), RemoteError> {
        self.admin("DELETE", &["v1", "admin", "reset-links", id], None).map(|_| ())
    }

    fn my_password(&self) -> Result<PasswordState, RemoteError> {
        self.get_json(&["v1", "me", "password"], &[])
    }

    /// Never sent twice (a second try would find the password already changed and refuse the old one): it goes out on
    /// a new connection. A refusal is the server's own sentence, never "sign in again".
    fn set_my_password(&self, b: &MyPassword) -> Result<PasswordState, RemoteError> {
        let url = build_url(&self.origin, &["v1", "me", "password"], &[])?;
        let req = self.authed(&self.fresh, "PUT", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json");
        json(answer(req.send_string(&body(b)?), true)?)
    }

    /// Sent twice it claims the same row once: the second answer is the next row, or none. The answer carries a
    /// sealed key (never an API key: only the key guard can open it), so it is read straight into `Claim` (whose
    /// `Debug` shows none of it) and never kept as text.
    fn work_claim(&self, holding: &[String]) -> Result<Option<Claim>, RemoteError> {
        let url = build_url(&self.origin, &["v1", "work", "claim"], &[])?;
        let text = body(&serde_json::json!({ "holding": holding }))?;
        let resp = self.call(|agent| Ok(self.authed(agent, "POST", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json").send_string(&text)))?;
        if resp.status() == 204 {
            return Ok(None);
        }
        // an answer that cannot be read says nothing of its content: it may hold a sealed key
        serde_json::from_reader(resp.into_reader().take(JSON_MAX)).map(Some).map_err(|_| RemoteError::Server("unreadable answer to a claim".into()))
    }

    /// Every step is safe to tell twice: the server takes the same step of the same lease again as done.
    fn work_tell(&self, id: &str, lease: &str, step: &str, b: &Value) -> Result<Answer, RemoteError> {
        let url = build_url(&self.origin, &["v1", "work", id, step], &[])?;
        let text = body(b)?;
        let resp = self.call(|agent| {
            Ok(self.authed(agent, "POST", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json").set(LEASE_HEADER, lease).send_string(&text))
        })?;
        if resp.status() == 204 {
            return Ok(Answer { ok: true, ..Answer::default() });
        }
        serde_json::from_reader(resp.into_reader().take(JSON_MAX)).map_err(|_| RemoteError::Server("unreadable answer to a step".into()))
    }

    fn work_poster(&self, id: &str, lease: &str, webp: &[u8]) -> Result<Answer, RemoteError> {
        let url = build_url(&self.origin, &["v1", "work", id, "poster"], &[])?;
        let resp = self.call(|agent| {
            Ok(self.authed(agent, "PUT", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "image/webp").set(LEASE_HEADER, lease).send_bytes(webp))
        })?;
        if resp.status() == 204 {
            return Ok(Answer { ok: true, ..Answer::default() });
        }
        serde_json::from_reader(resp.into_reader().take(JSON_MAX)).map_err(|_| RemoteError::Server("unreadable answer to a step".into()))
    }

    fn put_ref_facts(&self, hash: &str, facts: &Value) -> Result<(), RemoteError> {
        let url = build_url(&self.origin, &["v1", "refs", hash], &[])?;
        let text = body(facts)?;
        self.call(|agent| Ok(self.authed(agent, "PUT", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json").send_string(&text))).map(|_| ())
    }

    fn put_ref_preview(&self, hash: &str, webp: &[u8]) -> Result<(), RemoteError> {
        let url = build_url(&self.origin, &["v1", "refs", hash, "preview"], &[])?;
        self.call(|agent| Ok(self.authed(agent, "PUT", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "image/webp").send_bytes(webp))).map(|_| ())
    }

    /// Safe to send twice: a batch is found again by its name and its rows by their keys, a second cancel finds
    /// nothing left to cancel. A set of up to 200 requests is checked row by row, so the answer may take a while.
    fn agent_call(&self, method: &str, segments: &[&str], b: Option<&Value>) -> Result<Value, RemoteError> {
        let url = build_url(&self.origin, segments, &[])?;
        let text = match b {
            Some(b) => Some(body(b)?),
            None => None,
        };
        let resp = self.call(|agent| {
            let req = self.authed(agent, method, &url).timeout(FILE_TIMEOUT).set(ACTOR_HEADER, ACTOR_AGENT);
            Ok(match &text {
                Some(text) => req.set("Content-Type", "application/json").send_string(text),
                None => req.call(),
            })
        })?;
        if resp.status() == 204 {
            return Ok(Value::Null);
        }
        json(resp)
    }

    fn drive_status(&self) -> Result<DriveStatusView, RemoteError> {
        self.get_json(&["v1", "drive", "status"], &[])
    }

    fn drive_client(&self) -> Result<crate::drive::Client, RemoteError> {
        let url = build_url(&self.origin, &["v1", "drive", "client"], &[])?;
        let resp = self.call(|agent| Ok(self.authed(agent, "GET", &url).timeout(ANSWER_TIMEOUT).call()))?;
        // an answer that cannot be read says nothing of its content: it holds the client's secret
        serde_json::from_reader(resp.into_reader().take(ERROR_MAX)).map_err(|_| RemoteError::Server("unreadable answer about Google Drive".into()))
    }

    /// The body holds the refresh token: it is built here, sent, and wiped. Safe to send twice (the same sign-in is
    /// stored again).
    fn drive_connect(&self, refresh_token: &crate::drive::Hidden) -> Result<DriveStatusView, RemoteError> {
        let url = build_url(&self.origin, &["v1", "manage", "drive"], &[])?;
        let mut text = body(&serde_json::json!({"refresh_token": refresh_token.text()}))?;
        let sent = self.call(|agent| Ok(self.authed(agent, "PUT", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json").send_string(&text)));
        // SAFETY: every byte becomes 0, which is valid UTF-8
        unsafe { text.as_bytes_mut() }.fill(0);
        json(sent?)
    }

    fn drive_disconnect(&self) -> Result<DriveStatusView, RemoteError> {
        let url = build_url(&self.origin, &["v1", "manage", "drive"], &[])?;
        json(self.call(|agent| Ok(self.authed(agent, "DELETE", &url).timeout(ANSWER_TIMEOUT).call()))?)
    }

    /// Never sent twice by itself when its connection was reset: a second open would leave an upload nobody uses (the
    /// sender asks again on its own).
    fn drive_upload(&self, b: &Value) -> Result<crate::drive::UploadLink, RemoteError> {
        let url = build_url(&self.origin, &["v1", "drive", "uploads"], &[])?;
        let text = body(b)?;
        let resp = answer(self.authed(&self.fresh, "POST", &url).timeout(ANSWER_TIMEOUT).set("Content-Type", "application/json").send_string(&text), true)?;
        // an answer that cannot be read says nothing of its content: it holds the upload link
        serde_json::from_reader(resp.into_reader().take(ERROR_MAX)).map_err(|_| RemoteError::Server("unreadable answer about an upload".into()))
    }

    /// Safe to send twice: the same file again answers the same.
    fn drive_file(&self, generation: &str, b: &Value) -> Result<Value, RemoteError> {
        self.send_json("PUT", &["v1", "generations", generation, "drive"], b)
    }

    fn drive_folder(&self, project: &str, b: &Value) -> Result<Value, RemoteError> {
        self.send_json("PUT", &["v1", "projects", project, "drive"], b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    #[test]
    fn only_a_reset_or_aborted_connection_is_tried_again() {
        let transport = |e: Error| ureq::Error::from(e);
        for kind in [ErrorKind::ConnectionReset, ErrorKind::ConnectionAborted] {
            assert!(connection_reset(&transport(Error::from(kind))), "{kind:?}");
        }
        // a refused connection, a time-out (a read that waited too long), a cut-off body, a local file
        for kind in [ErrorKind::ConnectionRefused, ErrorKind::TimedOut, ErrorKind::WouldBlock, ErrorKind::UnexpectedEof, ErrorKind::NotFound] {
            assert!(!connection_reset(&transport(Error::from(kind))), "{kind:?}");
        }
        #[cfg(windows)]
        {
            // WSAECONNRESET and WSAECONNABORTED; WSAECONNREFUSED and WSAETIMEDOUT are not
            for code in [10054, 10053] {
                assert!(connection_reset(&transport(Error::from_raw_os_error(code))), "os error {code}");
            }
            for code in [10061, 10060] {
                assert!(!connection_reset(&transport(Error::from_raw_os_error(code))), "os error {code}");
            }
        }
        // the server answered: an answer is never sent again here
        let answered = ureq::Error::Status(503, ureq::Response::new(503, "Service Unavailable", "").unwrap());
        assert!(!connection_reset(&answered));
    }
}
