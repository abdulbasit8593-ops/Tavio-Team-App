//! The API types the team server and the app share. Ids are strings; no type here carries a provider key, cost or price.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserView {
    pub id: String,
    pub email: String,
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionView {
    pub token: String,
    pub user: UserView,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignInBody {
    pub email: String,
    pub password: String,
    pub device: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AcceptInviteBody {
    pub token: String,
    pub name: String,
    pub password: String,
    pub device: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub archived: bool,
    pub created_at: i64,
    pub seq: i64,
    /// The id of the person who made the project; empty from a server that does not say.
    #[serde(default)]
    pub created_by: String,
    /// That person's name, for a project someone else made and shared.
    #[serde(default)]
    pub owner_name: String,
    /// What the person this view is for may do in the project: `edit` or `view`. Empty (a server that does not say)
    /// counts as `edit`.
    #[serde(default)]
    pub access: String,
    /// A number the server took when the project was shared with this person (0 for its maker, and from a server that
    /// does not say). A number the app has not stored yet means: the project's older generations were never pulled.
    #[serde(default)]
    pub joined: i64,
    /// How many other people the project is shared with.
    #[serde(default)]
    pub shared_with: u32,
    /// The project's folder in the team's Google Drive (the company's one account), once a file of the project was
    /// sent there: at most one entry. Empty when nothing was sent, and from a server that does not say.
    #[serde(default)]
    pub drive: Vec<DriveFolderView>,
}

/// A project's folder in the team's Google Drive (`Tavio Generator/<project name>` in the company's account): the
/// link that opens it in a browser, and whether anyone with the link can view it. Team members are not signed in to
/// that account, so the link opens for them only while `anyone` is true; the owner can always open it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveFolderView {
    /// Always empty now (the first design had one folder per person here, and named the person).
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub by_name: String,
    pub link: String,
    /// A manager switched "Anyone with the link can view" on.
    #[serde(default)]
    pub anyone: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewProjectBody {
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PatchProjectBody {
    pub name: Option<String>,
    pub archived: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RefView {
    pub role: String,
    pub ord: u32,
    pub hash: String,
    pub ext: String,
    pub kind: String,
    pub name: String,
    pub bytes: i64,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub thumb: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenerationView {
    pub id: String,
    pub short_id: String,
    pub client_key: String,
    pub project_id: String,
    pub created_at: i64,
    pub state: u8,
    pub progress: u8,
    pub model: String,
    pub mode: String,
    pub prompt: String,
    pub params: Map<String, Value>,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub resolution: u8,
    pub has_audio: bool,
    pub error_code: Option<String>,
    pub error_reason: Option<String>,
    pub poster: Option<String>,
    pub preview: Option<String>,
    pub proxy: Option<String>,
    /// base64
    pub thumbhash: Option<String>,
    pub refs: Vec<RefView>,
    pub seq: i64,
    /// The original is in the team's Drive archive, checked against Drive's checksum. Never where (no link, no id).
    #[serde(default)]
    pub archived: bool,
    /// Who made it: the person's id and name (a shared project holds the generations of several people). Empty from
    /// a server that does not say.
    #[serde(default)]
    pub made_by: String,
    #[serde(default)]
    pub made_by_name: String,
    /// The take waits for its maker's laptop: it has been ready to be worked on for ten minutes and the app there is
    /// closed or offline. Every app that shows the row says "Waiting for <made_by_name>'s laptop". The row's state
    /// stays what it was (queued, running, ...); false once the laptop has taken it again, and for a row that is over.
    #[serde(default)]
    pub waiting: bool,
    /// Where the full file of a finished take is. `None`: there is none (not finished, or a server that does not say).
    #[serde(default)]
    pub file: Option<FileAt>,
    /// A take that was made with Google Flow: Flow's own project and Flow's id of the file, as the laptop that made
    /// it reported them. They are no secret. With them any laptop of the team that is signed in to the same Google
    /// account can ask its own helper for the file in a bigger size ("Get in 2K / 4K"). `None` for every other take.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_media: Option<String>,
}

/// Where the full file of a finished take is (the server keeps only its small picture).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAt {
    /// `laptop`: on the laptop of the person who made it (`made_by_name`; "On <name>'s laptop"). `server`: a take
    /// from before making moved to the laptop, whose files the server still has. (A copy in the team's Google Drive is
    /// told by `drive`; `where` stays what it was.)
    #[serde(rename = "where")]
    pub place: String,
    /// For `laptop`: the device it is on (the app compares it with its own device id to know "it is on this one").
    /// Empty otherwise.
    #[serde(default)]
    pub device: String,
    /// The file's type: `mp4`, or a picture's `png`, `jpg` or `webp`.
    #[serde(default)]
    pub ext: String,
    /// Its size in bytes (0 when not known).
    #[serde(default)]
    pub bytes: i64,
    /// The link of the file's copy in the team's Google Drive, once its maker sent it there ("In Drive"). `None`: it
    /// is not in Drive. The file is still where `place` says as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive: Option<String>,
    /// Anyone who has `drive` can open it ("Open in Drive"): a manager let anyone with the link view the project's
    /// folder. False: the link opens only for someone signed in to the company's Google account (the owner), and
    /// everyone else is shown the plain words "In Drive". True from a server that does not say.
    #[serde(default = "yes")]
    pub drive_open: bool,
}

fn yes() -> bool {
    true
}

/// `PUT /v1/generations/{id}/drive`: the laptop says Google has the whole file of this take, as `file_id`. The server
/// asks Google itself before it records anything.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DriveFileBody {
    pub file_id: String,
}

/// `PUT /v1/projects/{id}/drive`: "Anyone with the link can view" for the project's folder in the team's Google
/// Drive, on or off (managers and the owner).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DriveFolderBody {
    #[serde(default)]
    pub anyone: bool,
}

/// `GET /v1/drive/client`: the Google client the OWNER's app signs the company's Google account in with, and where
/// Google is. For the APP CORE only: the secret never reaches a web view, a file or a log. The addresses are
/// Google's own; a test stack hands out its stand-in's.
#[derive(Clone, Serialize, Deserialize)]
pub struct DriveClient {
    pub client_id: String,
    pub client_secret: String,
    /// Where the browser is sent to sign in.
    pub auth_url: String,
    /// Where a code is swapped for the sign-in.
    pub token_url: String,
    /// Drive's API and upload address (`<api_url>/drive/v3/...`, `<api_url>/upload/drive/v3/...`).
    pub api_url: String,
}

impl std::fmt::Debug for DriveClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriveClient").field("client_id", &self.client_id).field("client_secret", &"<hidden>").finish_non_exhaustive()
    }
}

/// `GET /v1/drive/status`: whether the team's Google Drive can be used. Everyone is told the first three; only the
/// owner is told whose Google account it is, since when and who connected it. Never a token.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DriveStatusView {
    /// The team server has a Google client. False: "Google Drive is not set up for this team yet."
    #[serde(default)]
    pub set_up: bool,
    /// The company's Google account is connected and its sign-in is good.
    #[serde(default)]
    pub connected: bool,
    /// Google ended the sign-in: the owner has to connect again. Nothing is lost meanwhile.
    #[serde(default)]
    pub needs_connect: bool,
    /// The owner only: the company's Google address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// The owner only: since when it is connected (Unix milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// The owner only: the name of who connected it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// `PUT /v1/manage/drive`: the refresh token the owner's app got from Google's desktop sign-in. Never logged.
#[derive(Clone, Serialize, Deserialize)]
pub struct DriveConnectBody {
    pub refresh_token: String,
}

impl std::fmt::Debug for DriveConnectBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DriveConnectBody")
    }
}

/// `POST /v1/drive/uploads`: one of the caller's own finished takes is to go to the team's Google Drive. `name` is
/// the file's name on the laptop, `bytes` its size, `mime` its type. `renew`: an upload of this take is under way and
/// the laptop asks only for a new token to go on with (only a server with `TAKES_DRIVE_UPLOAD_BEARER=1` gives one).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DriveUploadBody {
    pub generation: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub bytes: i64,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub renew: bool,
}

/// The answer: `upload_url` is the one-time address the laptop sends the file's bytes to, straight at Google, with
/// no sign-in; `expires_at` (Unix seconds) is until when Google keeps it. `bearer` is left out unless the server runs
/// with `TAKES_DRIVE_UPLOAD_BEARER=1`: a short-lived access token for those upload requests, kept in the app core's
/// memory only. Never logged.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct DriveUpload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearer: Option<String>,
}

impl std::fmt::Debug for DriveUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DriveUpload")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewGenRef {
    pub role: String,
    pub hash: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewGenerationBody {
    pub client_key: String,
    pub project_id: String,
    pub created_at: i64,
    pub model: String,
    pub mode: String,
    pub prompt: String,
    pub params: Map<String, Value>,
    pub refs: Vec<NewGenRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Changes {
    pub cursor: i64,
    pub more: bool,
    pub projects: Vec<ProjectView>,
    pub generations: Vec<GenerationView>,
    /// Projects that are no longer shared with the caller (their ids): the app takes them out of its lists.
    #[serde(default)]
    pub gone: Vec<String>,
    /// The caller's own generations that are removed from their gallery ("Remove from my gallery"), as whole rows:
    /// the app keeps them out of the gallery and lists them under "Removed by me", where they can be put back. A
    /// generation that was put back is among `generations` again. Empty from a server that does not say.
    #[serde(default)]
    pub removed: Vec<GenerationView>,
    /// Generations of other people that their maker removed (their ids alone): they leave the caller's lists.
    #[serde(default)]
    pub hidden: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorView,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ErrorView {
    pub code: String,
    pub message: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// No key of any type above may contain one of these words; the server tests reuse the list.
pub const FORBIDDEN_KEYS: [&str; 6] = ["provider", "cost", "price", "task_id", "api_key", "balance"];

/// Every object key at any depth.
pub fn all_keys(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect(v, &mut out);
    out
}

fn collect(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                out.push(k.clone());
                collect(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect(x, out)),
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Making on the laptop (docs/v2/LAPTOP.md): what the server and the APP CORE of the laptop that sent a request say to
// each other. `Work` carries the route (the provider and its address) and a sealed key, never an API key; none of
// these types may ever reach a web view, the local database, a file or a log all the same; `FORBIDDEN_KEYS` above does
// not hold for them.
// ---------------------------------------------------------------------------------------------------------------

/// The header that names the device a request comes from (a random id the app makes once and keeps).
pub const DEVICE_HEADER: &str = "X-Takes-Device";
/// The header that names the lease a write of the laptop belongs to (the `lease` of the `Work` it was handed).
pub const LEASE_HEADER: &str = "X-Takes-Lease";
/// The header the app marks a request with that it sends for the person's AI agent (the request came in through the
/// app's own door: `docs/v2/MCP.md`). Its one value is `ACTOR_AGENT`; the server then records the work as the agent's.
pub const ACTOR_HEADER: &str = "X-Takes-Actor";
/// The value of `ACTOR_HEADER`.
pub const ACTOR_AGENT: &str = "agent";

/// `POST /v1/work/claim`, the optional body. `holding`: the ids of the rows this app is working on right now. A row
/// of this device that is still leased but is not in the list was left behind by an app that was closed: it is
/// handed out again at once. Without a body (or without `holding`) only rows whose lease ran out are handed out.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ClaimBody {
    #[serde(default)]
    pub holding: Option<Vec<String>>,
}

/// One row to work on, as `POST /v1/work/claim` answers it (204 when nothing is due).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Work {
    /// The generation's id: also the idempotency key of the create.
    pub id: String,
    /// The lease token; every write names it (`LEASE_HEADER`).
    pub lease: String,
    /// How long the lease lasts, in seconds; renew it every third of that.
    pub lease_s: u32,
    /// Where the row is: 0 queued (nothing was sent), 5 submitting (an earlier create may have reached the provider:
    /// send it again under the same idempotency key, with the same body), 1 running (poll `task_id`), 6 downloading
    /// (fetch `files`), 7 processing (make the small picture, then `finished`).
    pub state: u8,
    pub attempt: i32,
    pub model: String,
    pub mode: String,
    pub prompt: String,
    /// The settings as a provider job takes them (`Job.params`).
    pub params: Map<String, Value>,
    pub refs: Vec<WorkRef>,
    /// The provider's task id once the row was sent.
    #[serde(default)]
    pub task_id: Option<String>,
    /// The provider's result files once it finished.
    #[serde(default)]
    pub files: Vec<WorkFile>,
    pub route: WorkRoute,
    /// The model makes pictures: the result files are pictures, whatever its sizes are called.
    #[serde(default)]
    pub picture: bool,
    /// The most the provider may charge for this request (`Job.max_cost_usd`): the row's open hold.
    #[serde(default)]
    pub max_cost_usd: Option<f64>,
    /// How often the server wants a running task asked about, in seconds.
    #[serde(default)]
    pub poll_s: f64,
    /// The most bytes a result may have (`FetchMax`).
    #[serde(default)]
    pub fetch_max: FetchLimits,
}

/// A reference of a row. The file itself is in the laptop's own store, found by `hash`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkRef {
    /// image | video | audio | start | end | source
    pub role: String,
    pub hash: String,
    pub ext: String,
    pub name: String,
    /// image | video | audio
    pub kind: String,
    pub bytes: i64,
    /// This key's provider already holds the file, and for long enough: use it, do not send the file again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload: Option<WorkUpload>,
}

/// A reference at a provider: its id or address there (what goes into `JobRef.url`), and until when the provider
/// keeps it (seconds since 1970; `None`: it does not say).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkUpload {
    pub id: String,
    #[serde(default)]
    pub valid_until: Option<i64>,
}

/// A result file at the provider: `video`, `image` or `last_frame`, and its address.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkFile {
    pub kind: String,
    pub url: String,
}

/// The byte limits of a download.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FetchLimits {
    pub video_bytes: u64,
    pub image_bytes: u64,
}

/// Where a row is sent and through what: what `takes_providers::build_with` takes on a laptop. There is no key in
/// it: a laptop never holds one. `guard` is the key guard and the sealed key that only the guard can open; the laptop
/// sends every request that needs the key there (`guard/README.md`). It lives in the app core's memory only, while the
/// row is worked on. `Debug` never prints the sealed key.
#[derive(Clone, Serialize, Deserialize)]
pub struct WorkRoute {
    /// The server's id of the key (an opaque id).
    pub account: String,
    /// `kie` or `revana`.
    pub provider: String,
    pub base_url: String,
    /// Where references are uploaded when that is another address than `base_url` (it is also in `options`).
    #[serde(default)]
    pub upload_base: Option<String>,
    /// The key guard and the sealed key for this row.
    pub guard: WorkGuard,
    /// The key's options, as the adapter reads them.
    #[serde(default)]
    pub options: Value,
    /// The adapter may reach local addresses: true only when the server itself runs against a local stand-in.
    #[serde(default)]
    pub local_ok: bool,
    /// How this key's provider wants the row's model written (`Job.spec`); null for a model the adapter has a builder
    /// of its own for.
    #[serde(default)]
    pub spec: Value,
}

impl std::fmt::Debug for WorkRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkRoute").field("account", &self.account).field("provider", &self.provider).field("guard", &self.guard).finish_non_exhaustive()
    }
}

/// The key guard a laptop sends through, and the sealed key that goes with each request: the provider's key and the
/// hosts it may go to, sealed so that only the guard can open it. A fresh one comes with every claim, every renewal
/// of the lease and every reroute; `expires_at` (seconds since 1970) is when the guard stops taking this one.
#[derive(Clone, Serialize, Deserialize)]
pub struct WorkGuard {
    /// The guard's address; requests go to `<url>/pass`.
    pub url: String,
    pub sealed: String,
    pub expires_at: i64,
}

impl std::fmt::Debug for WorkGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkGuard").field("url", &self.url).field("sealed", &"<hidden>").field("expires_at", &self.expires_at).finish()
    }
}

/// What every write of the laptop answers (HTTP 200). Either `ok` is true (the write was taken; go on), or `next`
/// says what the server decided: `wait` (keep the row, go on from `state` after `seconds`), `drop` (the row was given
/// back: forget it and drop the key; ask `claim` again after `seconds`), `reroute` (the row is queued on another key:
/// `route`, `refs` and `max_cost_usd` are the new ones, the lease stays; start again from `state` 0) or `failed`
/// (the row is over; `error_code` and `error_reason` are the words the editor may see). A write of a row that was
/// cancelled, or that is no longer this claim's, is not answered with this but with 409 `lease_lost`. `renew` answers
/// `ok` with `guard`: a fresh sealed key for the row.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkAnswer {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<WorkRoute>,
    /// After `renew`: a fresh sealed key for the row's key (left out when none could be made: the laptop goes on with
    /// the one it has).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<WorkGuard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refs: Option<Vec<WorkRef>>,
    /// After `quote` and after a reroute: the most the provider may charge now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cost_usd: Option<f64>,
    /// After `succeeded`: the result files under the kind the row itself says (a picture row's are pictures).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<WorkFile>>,
    /// After the poster was stored: its hash (what `finished` names as `poster_hash`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_reason: Option<String>,
}

/// `POST /v1/work/{id}/uploaded`: a reference is at this key's provider now.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UploadedBody {
    pub hash: String,
    pub upload: WorkUpload,
}

/// `POST /v1/work/{id}/quote`: always sent just before a first create. `usd`: the provider's own price for this very
/// request, `null` when it gives none.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QuoteBody {
    #[serde(default)]
    pub usd: Option<f64>,
}

/// `POST /v1/work/{id}/task`: the provider took the request.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskBody {
    pub task_id: String,
}

/// `POST /v1/work/{id}/progress`: the provider's percent (`null` when it gives none), or `queued` when the provider
/// has not started.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProgressBody {
    #[serde(default)]
    pub percent: Option<f64>,
    #[serde(default)]
    pub queued: bool,
}

/// `POST /v1/work/{id}/succeeded`: the provider's result files and what it says it charged.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SucceededBody {
    pub files: Vec<WorkFile>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
}

/// `POST /v1/work/{id}/finished`: the facts of the full file on the laptop, and the small picture sent before.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FinishedBody {
    /// The full file's size.
    pub bytes: u64,
    /// `mp4`, or a picture's `png`, `jpg` or `webp`.
    pub ext: String,
    pub width: u32,
    pub height: u32,
    /// 0 for a picture.
    #[serde(default)]
    pub duration_ms: u32,
    #[serde(default)]
    pub has_audio: bool,
    /// The hash `PUT /v1/work/{id}/poster` answered.
    pub poster_hash: String,
    /// The poster's ThumbHash, base64.
    #[serde(default)]
    pub thumbhash: Option<String>,
    /// How many further result files of the provider the laptop kept beside the first.
    #[serde(default)]
    pub extras: u32,
    /// The laptop kept the provider's last frame.
    #[serde(default)]
    pub last_frame: bool,
    /// The full file's own content hash (32 hex), when the laptop has it.
    #[serde(default)]
    pub hash: Option<String>,
    /// A take made with Google Flow: Flow's own project and Flow's id of the file (no secret). The server keeps them
    /// with the take, so the team's other laptops can get the file in a bigger size too.
    #[serde(default)]
    pub flow_project: Option<String>,
    #[serde(default)]
    pub flow_media: Option<String>,
}

/// `POST /v1/work/{id}/error`: what went wrong, as the provider said it; the server decides what it means.
/// `step`: `upload`, `submit`, `poll`, `download` or `process`. `kind`: a `ProviderError` in lower case (`busy`,
/// `refused`, `invalid`, `auth`, `network`, `http`, `other`, `no_credit`, `too_large`, `bad_url`, `over_ceiling`), or
/// `failed` (a poll that says the task ended as failed), `unreadable` (the result is empty or not a video or picture),
/// `local` (this laptop could not do its own part: no room on the disk, a folder it cannot write) or `guard` (the key
/// guard refused, or cannot be reached: the provider gave no answer and its key is not to blame; `code` is the
/// guard's own word and `sent` says whether the request may have gone on to the provider all the same).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkErrorBody {
    pub step: String,
    pub kind: String,
    /// `http`: the answer's status code.
    #[serde(default)]
    pub status: Option<u16>,
    /// `busy`: the provider's `Retry-After`, in seconds.
    #[serde(default)]
    pub retry_after_s: Option<f64>,
    /// `too_large`: the byte limit that was passed.
    #[serde(default)]
    pub limit: Option<u64>,
    /// `refused` and `failed`: the `Failure`'s code and reason (neutral words such as `content_policy`, `real_person`).
    /// `guard`: the guard's own code (`guard_expired`, `guard_unreachable`, ...) in `code`.
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    /// `guard`: the request may have been passed on to the provider all the same (left out: it may have).
    #[serde(default)]
    pub sent: Option<bool>,
    /// The error's own words (`Failure.detail`, or the `ProviderError`'s text). Kept on the server for managers; it
    /// must never hold a key.
    #[serde(default)]
    pub message: Option<String>,
}

/// `PUT /v1/refs/{hash}`: the facts of a reference file that stays on the laptop. `ext` is the file's type (`png`,
/// `jpg`, `jpeg`, `webp`, `mp4`, `mov`, `webm`, `mp3`, `wav`, `m4a`); left out, it is read from the end of `name`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RefFactsBody {
    pub name: String,
    #[serde(default)]
    pub ext: Option<String>,
    /// image | video | audio
    pub kind: String,
    pub bytes: i64,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub duration_ms: Option<u32>,
}
