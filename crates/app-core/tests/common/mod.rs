use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use serde_json::Value;
use takes_app_core::manage::{
    InviteInfo, InviteMade, Key, KeyPatch, KeyText, Keys, NewInvite, NewKey, OpenInvite, People, Person, PersonPatch, Spend,
};
use takes_app_core::{Config, Event, Gate, Host, MemoryKeychain, Remote, RemoteError};
use takes_core::types::{Hash128, MediaKind};
use takes_core::wire::{
    AcceptInviteBody, Changes, GenerationView, NewGenerationBody, PatchProjectBody, ProjectView, RefView, SessionView,
    SignInBody, UserView,
};

/// A config whose database and media folders live under `dir` (not yet created).
pub fn config_in(dir: &Path) -> Config {
    Config {
        db: dir.join("a").join("takes.db"),
        media: dir.join("m"),
        bench: false,
        simulate: false,
        downloads: None,
        caps: None,
        server: None,
        data: None,
        local: false,
        explicit_paths: false,
    }
}

/// A Core in a fresh temp folder.
#[allow(dead_code)]
pub fn core() -> (tempfile::TempDir, takes_app_core::Core) {
    let dir = tempfile::tempdir().unwrap();
    let core = takes_app_core::Core::open(config_in(dir.path()), dir.path().join("dl"), "Tavio Generator").unwrap();
    (dir, core)
}

/// PNG bytes of a `w` x `h` image with some content.
#[allow(dead_code)]
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// A Core with one project; returns its id.
#[allow(dead_code)]
pub fn core_with_project() -> (tempfile::TempDir, takes_app_core::Core, i64) {
    let (dir, core) = core();
    let pid = core.project_create("Joint drops", 1).unwrap().id;
    (dir, core, pid)
}

/// A project made on this computer only (no server id): what a project made before sign-in is.
#[allow(dead_code)]
pub fn local_project(core: &takes_app_core::Core, name: &str) -> i64 {
    core.db.write(|db| db.create_project(name, 1)).unwrap()
}

/// A Core whose database is bound to an account (at unix second 1) and whose remote is `fake`.
#[allow(dead_code)]
pub fn synced_core(fake: &Arc<FakeRemote>) -> (tempfile::TempDir, Arc<takes_app_core::Core>) {
    let (dir, mut core) = core();
    core.db.write(|db| db.bind_account("http://127.0.0.1:8787|u1", 1)).unwrap();
    core.remote = Some(fake.clone());
    (dir, Arc::new(core))
}

/// Adds a `w` x `h` PNG reference (name made from its size) and returns its id.
#[allow(dead_code)]
pub fn img_sized(core: &takes_app_core::Core, w: u32, h: u32) -> i64 {
    core.ref_add_bytes(&format!("img{w}x{h}.png"), &png(w, h), 1).unwrap().id
}

/// Adds a 720x1280 PNG reference.
#[allow(dead_code)]
pub fn img(core: &takes_app_core::Core) -> i64 {
    img_sized(core, 720, 1280)
}

/// A generate request for the one built-in model.
#[allow(dead_code)]
pub fn request(
    project_id: i64,
    mode: &str,
    prompt: &str,
    params: serde_json::Value,
    refs: &[(&str, i64)],
) -> takes_app_core::GenerateRequest {
    takes_app_core::GenerateRequest {
        project_id,
        model: "seedance-2.5".into(),
        mode: mode.into(),
        prompt: prompt.into(),
        params: params.as_object().cloned().unwrap_or_default(),
        refs: refs.iter().map(|(role, id)| takes_app_core::RefPick { role: role.to_string(), ref_id: *id }).collect(),
    }
}

/// One Generate press (text mode) with a chosen ratio; returns the new row's id.
#[allow(dead_code)]
pub fn generate_text(core: &takes_app_core::Core, project_id: i64, prompt: &str, ratio: &str, now: i64) -> i64 {
    let req = request(project_id, "text", prompt, serde_json::json!({"aspect_ratio": ratio}), &[]);
    core.generate(&req, now).unwrap().id.unwrap()
}

/// The stored row.
#[allow(dead_code)]
pub fn row(core: &takes_app_core::Core, id: i64) -> takes_client_db::Row {
    core.rows(&[id]).unwrap().remove(0)
}

/// A finished history row of the given shape without a `client_key` (what a seeded database holds).
#[allow(dead_code)]
pub fn done_row(project_id: i64, w: u32, h: u32, tag: u8) -> takes_client_db::NewGeneration {
    use takes_core::types::{Hash128, Resolution, Status};
    takes_client_db::NewGeneration {
        project_id,
        created_at: 1,
        status: Status::Done,
        progress: 100,
        mode: "text".into(),
        prompt: format!("old {w}x{h}"),
        params_json: "{}".into(),
        width: w,
        height: h,
        duration_ms: 5000,
        resolution: Resolution::P480,
        has_audio: tag % 2 == 0,
        downloaded: false,
        error_code: None,
        error_reason: None,
        poster: Some(Hash128([tag; 16])),
        preview: Some(Hash128([tag + 100; 16])),
        proxy: Some(Hash128([tag + 50; 16])),
        thumbhash: None,
        model: "seedance-2.5".into(),
        refs: vec![],
    }
}

/// A random hex text (tokens and ids in the fakes are generated, never written into the tests).
#[allow(dead_code)]
pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).unwrap();
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The server side of sign-in for host tests: users with passwords, invites, and the tokens it handed out.
#[allow(dead_code)]
#[derive(Default)]
pub struct FakeGate {
    inner: Mutex<GateInner>,
    /// How many times a remote it connected was asked to sign out.
    pub sign_outs: Arc<AtomicUsize>,
    /// The tokens whose server sessions were ended, in order.
    pub ended: Arc<Mutex<Vec<String>>>,
    /// email -> the server its sessions talk to (otherwise every signed-in call is offline)
    served: Mutex<HashMap<String, Arc<FakeRemote>>>,
}

#[derive(Default)]
struct GateInner {
    offline: bool,
    /// email -> (password, user)
    users: HashMap<String, (String, UserView)>,
    /// invite token -> email
    invites: HashMap<String, String>,
    /// email -> the last token handed out
    tokens: HashMap<String, String>,
    /// invite token -> (the name the manager typed, the role): the account gets this name, whatever the app sends
    named: HashMap<String, (String, String)>,
    /// A server from before invite lookups: `GET /v1/invites/{token}` is a plain 404 `not_found`.
    old_server: bool,
    /// The tokens `invite_info` was asked about, in order.
    looked_up: Vec<String>,
}

#[allow(dead_code)]
impl FakeGate {
    pub fn new() -> Arc<FakeGate> {
        Arc::new(FakeGate::default())
    }

    /// Adds an editor with a generated id.
    pub fn add_user(&self, email: &str, password: &str) {
        let name = email.split('@').next().unwrap_or_default().to_string();
        let user = UserView { id: random_hex(8), email: email.into(), name, role: "editor".into() };
        self.inner.lock().unwrap().users.insert(email.into(), (password.into(), user));
    }

    /// An invite for `email`; returns its token.
    pub fn add_invite(&self, email: &str) -> String {
        let token = random_hex(12);
        self.inner.lock().unwrap().invites.insert(token.clone(), email.into());
        token
    }

    pub fn set_offline(&self, offline: bool) {
        self.inner.lock().unwrap().offline = offline;
    }

    /// The last token handed to `email`.
    pub fn token_of(&self, email: &str) -> String {
        self.inner.lock().unwrap().tokens.get(email).cloned().expect("signed in once")
    }

    /// Sessions of `email` talk to `remote` from now on.
    pub fn serve(&self, email: &str, remote: &Arc<FakeRemote>) {
        self.served.lock().unwrap().insert(email.into(), remote.clone());
    }

    pub fn user_of(&self, email: &str) -> UserView {
        self.inner.lock().unwrap().users.get(email).map(|(_, u)| u.clone()).expect("known user")
    }

    /// Adds a person with `role` ("editor", "manager" or "admin") and a generated id.
    pub fn add_person(&self, email: &str, password: &str, role: &str) {
        let name = email.split('@').next().unwrap_or_default().to_string();
        let user = UserView { id: random_hex(8), email: email.into(), name, role: role.into() };
        self.inner.lock().unwrap().users.insert(email.into(), (password.into(), user));
    }

    /// An invite for `email` that carries the name a manager typed (as it shows in Slack) and a role; its token.
    pub fn add_named_invite(&self, email: &str, name: &str, role: &str) -> String {
        let token = self.add_invite(email);
        self.inner.lock().unwrap().named.insert(token.clone(), (name.into(), role.into()));
        token
    }

    /// Answers invite lookups as a server from before them did (a plain 404 `not_found`).
    pub fn set_old_server(&self, old: bool) {
        self.inner.lock().unwrap().old_server = old;
    }

    /// The tokens `invite_info` was asked about, in order.
    pub fn looked_up(&self) -> Vec<String> {
        self.inner.lock().unwrap().looked_up.clone()
    }

    fn session(inner: &mut GateInner, email: &str) -> SessionView {
        let token = random_hex(24);
        inner.tokens.insert(email.into(), token.clone());
        SessionView { token, user: inner.users[email].1.clone() }
    }
}

fn api_error(status: u16, code: &str, message: &str) -> RemoteError {
    RemoteError::Api { status, code: code.into(), message: message.into(), extra: Default::default() }
}

/// A state's name as the server writes it in a 409 `not_cancellable` (`batches::state_name`).
fn state_name(state: u8) -> &'static str {
    match state {
        0 => "queued",
        1 => "running",
        2 => "done",
        3 => "failed",
        4 => "cancelled",
        5 => "submitting",
        6 => "downloading",
        7 => "processing",
        _ => "unknown",
    }
}

fn offline() -> RemoteError {
    RemoteError::Offline("the fake server is offline".into())
}

impl Gate for FakeGate {
    fn sign_in(&self, _server: &str, body: &SignInBody) -> Result<SessionView, RemoteError> {
        let mut inner = self.inner.lock().unwrap();
        if inner.offline {
            return Err(offline());
        }
        assert!(!body.device.is_empty(), "a device name is sent");
        match inner.users.get(&body.email) {
            Some((pw, _)) if *pw == body.password => Ok(FakeGate::session(&mut inner, &body.email)),
            _ => Err(api_error(401, "bad_credentials", "The email or the password is not right.")),
        }
    }

    fn accept_invite(&self, _server: &str, body: &AcceptInviteBody) -> Result<SessionView, RemoteError> {
        let mut inner = self.inner.lock().unwrap();
        if inner.offline {
            return Err(offline());
        }
        let Some(email) = inner.invites.remove(&body.token) else {
            return Err(api_error(410, "invite_invalid", "This invite link is not valid any more. Ask for a new one."));
        };
        // an invite with a name gives the account that name (the body's is ignored), as the server does
        let (name, role) = inner.named.remove(&body.token).unwrap_or_else(|| (body.name.clone(), "editor".into()));
        let user = UserView { id: random_hex(8), email: email.clone(), name, role };
        inner.users.insert(email.clone(), (body.password.clone(), user));
        Ok(FakeGate::session(&mut inner, &email))
    }

    /// As the server's `GET /v1/invites/{token}`: the invite's name (None without one), email and role; 404
    /// `invite_not_found` for a token that does not work.
    fn invite_info(&self, _server: &str, token: &str) -> Result<InviteInfo, RemoteError> {
        let mut inner = self.inner.lock().unwrap();
        if inner.offline {
            return Err(offline());
        }
        inner.looked_up.push(token.to_string());
        if inner.old_server {
            return Err(api_error(404, "not_found", "That does not exist."));
        }
        let Some(email) = inner.invites.get(token).cloned() else {
            return Err(api_error(404, "invite_not_found", "This invite link does not work any more. Ask your manager for a new one."));
        };
        let (name, role) = match inner.named.get(token) {
            Some((name, role)) => (Some(name.clone()), role.clone()),
            None => (None, "editor".to_string()),
        };
        Ok(InviteInfo { name, email, role, server_name: Some("Tavio".into()) })
    }

    fn connect(&self, _server: &str, token: &str) -> Arc<dyn Remote> {
        let email = self.inner.lock().unwrap().tokens.iter().find(|(_, t)| *t == token).map(|(e, _)| e.clone());
        if let Some(remote) = email.and_then(|e| self.served.lock().unwrap().get(&e).cloned()) {
            return remote;
        }
        Arc::new(GateRemote { token: token.to_string(), sign_outs: self.sign_outs.clone(), ended: self.ended.clone() })
    }
}

/// The remote a FakeGate connects: every call is offline except sign-out, which is counted.
struct GateRemote {
    token: String,
    sign_outs: Arc<AtomicUsize>,
    ended: Arc<Mutex<Vec<String>>>,
}

impl Remote for GateRemote {
    fn models(&self) -> Result<Vec<takes_app_core::ModelView>, RemoteError> {
        Err(offline())
    }
    fn changes(&self, _after: i64, _limit: u32) -> Result<Changes, RemoteError> {
        Err(offline())
    }
    fn create_project(&self, _name: &str) -> Result<ProjectView, RemoteError> {
        Err(offline())
    }
    fn patch_project(&self, _id: &str, _body: &PatchProjectBody) -> Result<ProjectView, RemoteError> {
        Err(offline())
    }
    fn claim_ref(&self, _hash: &str) -> Result<bool, RemoteError> {
        Err(offline())
    }
    fn put_ref(&self, _hash: &str, _ext: &str, _file: &Path) -> Result<(), RemoteError> {
        Err(offline())
    }
    fn create_generation(&self, _body: &NewGenerationBody) -> Result<GenerationView, RemoteError> {
        Err(offline())
    }
    fn media(&self, _kind: MediaKind, _hex: &str) -> Result<Vec<u8>, RemoteError> {
        Err(offline())
    }
    fn ref_file(&self, _hash: &str, _dest: &Path) -> Result<(), RemoteError> {
        Err(offline())
    }
    fn original(&self, _generation_id: &str, _dest: &Path) -> Result<(), RemoteError> {
        Err(offline())
    }
    fn listen(&self, _on_event: &mut dyn FnMut(), _stop: &AtomicBool) -> Result<(), RemoteError> {
        Err(offline())
    }
    fn sign_out(&self) -> Result<(), RemoteError> {
        self.sign_outs.fetch_add(1, Ordering::SeqCst);
        self.ended.lock().unwrap().push(self.token.clone());
        Ok(())
    }
}

/// Events a Host emitted, in order.
#[allow(dead_code)]
pub type Events = Arc<Mutex<Vec<Event>>>;

/// A Host on `data` with `args` (program name included), sharing `keychain` and `gate`; start_sync is off.
#[allow(dead_code)]
pub fn open_host(args: &[&str], data: &Path, keychain: &Arc<MemoryKeychain>, gate: &Arc<FakeGate>) -> (Host, Events) {
    open_host_with(args, data, keychain, gate, false)
}

/// `open_host` with the sync loop switched on or off.
#[allow(dead_code)]
pub fn open_host_with(
    args: &[&str],
    data: &Path,
    keychain: &Arc<MemoryKeychain>,
    gate: &Arc<FakeGate>,
    start_sync: bool,
) -> (Host, Events) {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let config = takes_app_core::parse_config(&args, &|_| None, data);
    let events: Events = Default::default();
    let sink = events.clone();
    let emit: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(move |e| sink.lock().unwrap().push(e));
    let host = Host::open(config, data.to_path_buf(), data.join("downloads"), "Tavio Generator", keychain.clone(), gate.clone(), emit, start_sync)
        .unwrap();
    (host, events)
}

/// Every file under `dir` whose bytes contain `needle`.
#[allow(dead_code)]
pub fn files_containing(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if let Ok(bytes) = std::fs::read(&p) {
                if bytes.windows(needle.len()).any(|w| w == needle.as_bytes()) {
                    hits.push(p);
                }
            }
        }
    }
    hits
}

/// Waits up to `limit` for `done`, checking every 10 ms; true when it came true.
#[allow(dead_code)]
pub fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A project as the server describes it (created at `created_ms`, epoch milliseconds); the fake gives it its seq.
#[allow(dead_code)]
pub fn project_view(id: &str, name: &str, created_ms: i64) -> ProjectView {
    ProjectView { access: String::new(), joined: 0, shared_with: 0, id: id.into(), name: name.into(), archived: false, created_at: created_ms, seq: 0, created_by: String::new(), owner_name: String::new() }
}

/// A queued video someone made on another laptop (no client key here), at `created_ms`; the fake gives it its seq.
#[allow(dead_code)]
pub fn gen_view(id: &str, project: &str, created_ms: i64) -> GenerationView {
    GenerationView { made_by: String::new(), made_by_name: String::new(),
        id: id.into(),
        short_id: id.chars().take(6).collect(),
        client_key: String::new(),
        project_id: project.into(),
        created_at: created_ms,
        state: 0,
        progress: 0,
        model: "seedance-2.5".into(),
        mode: "text".into(),
        prompt: format!("prompt of {id}"),
        params: serde_json::Map::new(),
        width: 720,
        height: 1280,
        duration_ms: 5000,
        resolution: 0,
        has_audio: false,
        error_code: None,
        error_reason: None,
        poster: None,
        preview: None,
        proxy: None,
        thumbhash: None,
        refs: vec![],
        seq: 0,
        archived: false,
    }
}

/// An in-memory team server for one editor. Every call counts in `calls()`; `set_offline` and `expire` make every call
/// fail; `lose_next_answer` and `refuse_next` act on the next `create_generation` only.
#[allow(dead_code)]
#[derive(Default)]
pub struct FakeRemote {
    s: Mutex<FakeState>,
    changed: Condvar,
}

#[derive(Default)]
struct FakeState {
    offline: bool,
    expired: bool,
    lose_next: bool,
    refuse_next: Option<(u16, String, String)>,
    seq: i64,
    /// Rises on every change the live stream reports.
    events: u64,
    projects: Vec<ProjectView>,
    gens: Vec<GenerationView>,
    /// Files the server holds.
    files: HashSet<String>,
    /// Files this editor put or claimed.
    mine: HashSet<String>,
    /// Files the media routes serve: hex -> the bytes sent (wrong bytes for a broken file).
    media: HashMap<String, Vec<u8>>,
    /// Every media call, in order: (kind, hex).
    media_calls: Vec<(MediaKind, String)>,
    media_delay: Duration,
    /// Reference bytes the server holds, by hash (put or added).
    ref_bytes: HashMap<String, Vec<u8>>,
    /// Originals by generation id.
    originals: HashMap<String, Vec<u8>>,
    /// Last frames (JPEG bytes) by generation id; a video without one answers "none".
    last_frames: HashMap<String, Vec<u8>>,
    /// Caps every model is offered with.
    caps: Vec<String>,
    models_fail: bool,
    /// `Remote::models` calls that reached the fake (answered or failed).
    models_calls: usize,
    /// `create_generation` with this prompt gets no answer (`Offline`) every time.
    broken_prompt: Option<String>,
    /// `create_generation` with this prompt is answered 500 (`Server`) every time.
    trouble_prompt: Option<String>,
    /// `create_generation` calls that reached the fake, by prompt.
    sends: HashMap<String, usize>,
    /// The next created video gets this id.
    next_id: Option<String>,
    /// Every `cancel` call that reached the fake: the server id asked for, in order.
    cancels: Vec<String>,
    /// Every `cancel` is refused with this (status, code, message) while it is set.
    cancel_refusal: Option<(u16, String, String)>,
    /// The next `cancel` is carried out, but its answer is lost on the way back (`Offline`).
    lose_next_cancel: bool,
    /// Every `cancel` is answered 500 (`Server`, as `HttpRemote` reads a 5xx) while this is set.
    cancel_trouble: bool,
    /// While set, `create_generation` stores the video and then waits before it answers.
    hold_creates: bool,
    /// While set, `put_ref` waits before it stores the file.
    hold_puts: bool,
    patches: usize,
    created: usize,
    puts: usize,
    claims: usize,
    calls: usize,
    pulls: usize,
    /// The manager side (`/v1/admin/...`).
    admin: AdminState,
}

/// The manager side of the fake server: the team's spend, its people, open invites and provider keys, and every
/// manager call that reached it.
#[derive(Default)]
struct AdminState {
    team: Spend,
    people: Vec<Person>,
    invites: Vec<OpenInvite>,
    keys: Vec<Key>,
    /// "METHOD path" and the JSON body the call carried (Null for none), in order. Kept in memory by the fake server
    /// only, so a test can count how often a key's text was sent.
    calls: Vec<(String, Value)>,
    /// The next manager call is refused with (status, code, message).
    refuse_next: Option<(u16, String, String)>,
    /// Every balance read fails as a provider that does not answer does (502 with the server's sentence).
    balance_fails: bool,
}

/// A person on the team default key who has spent nothing.
#[allow(dead_code)]
pub fn person(id: &str, name: &str, role: &str) -> Person {
    Person {
        id: id.into(),
        name: name.into(),
        email: format!("{}@x.co", name.split(' ').next().unwrap_or_default().to_lowercase()),
        role: role.into(),
        disabled: false,
        key_id: None,
        key_label: None,
        spent_today_usd: 0.0,
        spent_week_usd: 0.0,
        spent_month_usd: 0.0,
        spent_total_usd: 0.0,
        videos_today: 0,
        videos_total: 0,
        last_active_at: None,
        signs_in_with: None,
        reset_link: None,
    }
}

/// A switched-on key that is not the default, has no balance read yet and has spent nothing.
#[allow(dead_code)]
pub fn key(id: &str, provider: &str, label: &str) -> Key {
    Key {
        id: id.into(),
        provider: provider.into(),
        label: label.into(),
        key_last4: "ab12".into(),
        enabled: true,
        is_default: false,
        people: 0,
        in_flight: 0,
        last_fault: None,
        balance_usd: None,
        balance_at: None,
        spent_today_usd: 0.0,
        spent_week_usd: 0.0,
        spent_month_usd: 0.0,
        spent_total_usd: 0.0,
    }
}

/// The last four characters of a key, as the server keeps them.
fn last4(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    chars[chars.len().saturating_sub(4)..].iter().collect()
}

#[allow(dead_code)]
impl FakeRemote {
    pub fn new() -> Arc<FakeRemote> {
        Arc::new(FakeRemote::default())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.s.lock().unwrap()
    }

    fn changed(&self, s: &mut FakeState) {
        s.events += 1;
        self.changed.notify_all();
    }

    pub fn set_offline(&self, offline: bool) {
        let mut s = self.state();
        s.offline = offline;
        self.changed(&mut s);
    }

    /// The next `create_generation` is stored but its answer is lost (`Offline`).
    pub fn lose_next_answer(&self) {
        self.state().lose_next = true;
    }

    /// The next `create_generation` is refused with 422 `code` and `message`.
    pub fn refuse_next(&self, code: &str, message: &str) {
        self.state().refuse_next = Some((422, code.into(), message.into()));
    }

    /// The next `create_generation` is refused with 429 `too_many_active`.
    pub fn busy_next(&self) {
        self.state().refuse_next =
            Some((429, "too_many_active".into(), "You have too many videos in the making. Wait for some to finish.".into()));
    }

    /// The session ends: every call from now on is `Unauthorized`.
    pub fn expire(&self) {
        let mut s = self.state();
        s.expired = true;
        self.changed(&mut s);
    }

    /// Adds or replaces the video with the next seq; returns it as stored.
    pub fn push(&self, mut v: GenerationView) -> GenerationView {
        let mut s = self.state();
        s.seq += 1;
        v.seq = s.seq;
        s.gens.retain(|g| g.id != v.id);
        s.gens.push(v.clone());
        self.changed(&mut s);
        v
    }

    /// Adds or replaces the project with the next seq; returns it as stored.
    pub fn push_project(&self, mut p: ProjectView) -> ProjectView {
        let mut s = self.state();
        s.seq += 1;
        p.seq = s.seq;
        s.projects.retain(|q| q.id != p.id);
        s.projects.push(p.clone());
        self.changed(&mut s);
        p
    }

    /// The video made with `client_key` is done with these media hashes (hex).
    pub fn finish(&self, client_key: &str, poster: &str, preview: &str, proxy: &str) -> GenerationView {
        let mut v = self.by_key(client_key).expect("a video with that key");
        (v.state, v.progress) = (2, 100);
        (v.poster, v.preview, v.proxy) = (Some(poster.into()), Some(preview.into()), Some(proxy.into()));
        self.push(v)
    }

    /// The server's copy of a file another editor uploaded: a claim finds it.
    pub fn hold_file(&self, hash: &str) {
        self.state().files.insert(hash.into());
    }

    /// Videos made with `client_key` (the server keeps at most one).
    pub fn with_key(&self, client_key: &str) -> Vec<GenerationView> {
        self.state().gens.iter().filter(|g| g.client_key == client_key).cloned().collect()
    }

    pub fn by_key(&self, client_key: &str) -> Option<GenerationView> {
        self.with_key(client_key).into_iter().next()
    }

    pub fn project_named(&self, name: &str) -> Option<ProjectView> {
        self.state().projects.iter().find(|p| p.name == name).cloned()
    }

    pub fn project_count(&self) -> usize {
        self.state().projects.len()
    }

    /// Videos the server made from requests (a lost answer counts; a replay of a known key does not).
    pub fn created(&self) -> usize {
        self.state().created
    }

    pub fn puts(&self) -> usize {
        self.state().puts
    }

    pub fn claims(&self) -> usize {
        self.state().claims
    }

    /// Every call that reached the fake, failed ones included.
    pub fn calls(&self) -> usize {
        self.state().calls
    }

    /// `changes` calls that were answered.
    pub fn pulls(&self) -> usize {
        self.state().pulls
    }

    /// The media routes serve `bytes` under their hash from now on; returns the hex.
    pub fn add_media(&self, bytes: &[u8]) -> String {
        let hex = Hash128::of(bytes).to_hex();
        self.state().media.insert(hex.clone(), bytes.to_vec());
        hex
    }

    /// The file `hex` arrives with other bytes (its hash check fails).
    pub fn break_media(&self, hex: &str) {
        self.state().media.insert(hex.into(), b"not the file that was asked for".to_vec());
    }

    /// Every media call so far: (kind, hex), in order.
    pub fn media_calls(&self) -> Vec<(MediaKind, String)> {
        self.state().media_calls.clone()
    }

    /// Each media call takes this long (keeps the order of parallel calls clear in tests).
    pub fn set_media_delay(&self, d: Duration) {
        self.state().media_delay = d;
    }

    /// The server holds this reference file; returns its hash (hex).
    pub fn add_ref_bytes(&self, bytes: &[u8]) -> String {
        let hex = Hash128::of(bytes).to_hex();
        let mut s = self.state();
        s.files.insert(hex.clone());
        s.ref_bytes.insert(hex.clone(), bytes.to_vec());
        hex
    }

    pub fn set_original(&self, generation_id: &str, bytes: &[u8]) {
        self.state().originals.insert(generation_id.into(), bytes.to_vec());
    }

    /// The server holds this last frame for the video from now on.
    pub fn set_last_frame(&self, generation_id: &str, bytes: &[u8]) {
        self.state().last_frames.insert(generation_id.into(), bytes.to_vec());
    }

    pub fn set_caps(&self, caps: &[&str]) {
        self.state().caps = caps.iter().map(|c| c.to_string()).collect();
    }

    /// `models` calls the fake answered.
    pub fn models_calls(&self) -> usize {
        self.state().models_calls
    }

    /// `models` fails with a server error (Offline) while this is on; every other call still works.
    pub fn fail_models(&self, fail: bool) {
        self.state().models_fail = fail;
    }

    /// Every `create_generation` of a request with `prompt` gets no answer (`Offline`); the others work.
    pub fn break_prompt(&self, prompt: &str) {
        self.state().broken_prompt = Some(prompt.into());
    }

    /// Every `create_generation` of a request with `prompt` is answered 500 (`Server`, as `HttpRemote` reads a 5xx);
    /// the others work.
    pub fn answer_500_to(&self, prompt: &str) {
        self.state().trouble_prompt = Some(prompt.into());
    }

    /// How many times a request with `prompt` reached `create_generation` (answered or failed).
    pub fn sends_of(&self, prompt: &str) -> usize {
        self.state().sends.get(prompt).copied().unwrap_or(0)
    }

    /// The next video the fake creates gets `id` (even one another row already has).
    pub fn answer_next_with_id(&self, id: &str) {
        self.state().next_id = Some(id.into());
    }

    /// Project changes (PATCH) that were answered.
    pub fn patches(&self) -> usize {
        self.state().patches
    }

    /// The server ids every `cancel` call asked for (refused ones included), in order.
    pub fn cancels(&self) -> Vec<String> {
        self.state().cancels.clone()
    }

    /// Every `cancel` from now on is refused with `status`, `code` and `message`.
    pub fn refuse_cancel(&self, status: u16, code: &str, message: &str) {
        self.state().cancel_refusal = Some((status, code.into(), message.into()));
    }

    /// The next `cancel` is carried out on the server, but its answer never reaches the laptop (`Offline`).
    pub fn lose_next_cancel_answer(&self) {
        self.state().lose_next_cancel = true;
    }

    /// While `on`, every `cancel` is answered 500 (`Server`) and changes nothing.
    pub fn answer_500_to_cancels(&self, on: bool) {
        self.state().cancel_trouble = on;
    }

    /// While `on`, `create_generation` stores each new video and then holds its answer (the request reached the server,
    /// its answer has not reached the laptop); `false` lets the held answers go.
    pub fn hold_create_answers(&self, on: bool) {
        let mut s = self.state();
        s.hold_creates = on;
        self.changed(&mut s);
    }

    /// While `on`, `put_ref` waits before it stores the file (an upload under way); `false` lets them go.
    pub fn hold_uploads(&self, on: bool) {
        let mut s = self.state();
        s.hold_puts = on;
        self.changed(&mut s);
    }

    /// The video `id` is being made on the server now (state 1): a cancel is refused from here on.
    pub fn start(&self, id: &str) -> GenerationView {
        let mut v = self.state().gens.iter().find(|g| g.id == id).cloned().expect("a video with that id");
        (v.state, v.progress) = (1, 1);
        self.push(v)
    }

    /// Counts the call, then fails it when the fake is offline or the session ended.
    fn enter(&self) -> Result<std::sync::MutexGuard<'_, FakeState>, RemoteError> {
        let mut s = self.state();
        s.calls += 1;
        if s.expired {
            return Err(RemoteError::Unauthorized);
        }
        if s.offline {
            return Err(offline());
        }
        Ok(s)
    }

    /// The team's spend, its people and its open invites, as `GET /v1/admin/people` answers them.
    pub fn set_people(&self, team: Spend, people: Vec<Person>, invites: Vec<OpenInvite>) {
        let mut s = self.state();
        (s.admin.team, s.admin.people, s.admin.invites) = (team, people, invites);
    }

    /// The provider keys, as `GET /v1/admin/keys` answers them.
    pub fn set_keys(&self, keys: Vec<Key>) {
        self.state().admin.keys = keys;
    }

    /// Every manager call that reached the fake: "METHOD path" and the JSON body (Null for none), in order.
    pub fn admin_calls(&self) -> Vec<(String, Value)> {
        self.state().admin.calls.clone()
    }

    /// The next manager call is refused with `status`, `code` and `message`.
    pub fn refuse_next_admin(&self, status: u16, code: &str, message: &str) {
        self.state().admin.refuse_next = Some((status, code.into(), message.into()));
    }

    /// While `on`, every balance read fails as a provider that does not answer does.
    pub fn fail_balance(&self, on: bool) {
        self.state().admin.balance_fails = on;
    }

    pub fn open_invites(&self) -> Vec<OpenInvite> {
        self.state().admin.invites.clone()
    }

    /// Counts and records a manager call, then fails it when the fake is offline, the session ended or a refusal waits.
    fn admin_enter(&self, call: String, body: Value) -> Result<std::sync::MutexGuard<'_, FakeState>, RemoteError> {
        let mut s = self.enter()?;
        s.admin.calls.push((call, body));
        if let Some((status, code, message)) = s.admin.refuse_next.take() {
            return Err(api_error(status, &code, &message));
        }
        Ok(s)
    }
}

fn no_key() -> RemoteError {
    api_error(404, "no_such_key", "That key does not exist.")
}

/// The keys in the server's order: the default first, then by label.
fn key_order(keys: &mut [Key]) {
    keys.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.label.cmp(&b.label)));
}

impl Remote for FakeRemote {
    fn models(&self) -> Result<Vec<takes_app_core::ModelView>, RemoteError> {
        let mut s = self.enter()?;
        if s.models_fail {
            return Err(RemoteError::Offline("server error 500".into()));
        }
        s.models_calls += 1;
        let caps = s.caps.clone();
        Ok(takes_core::manifest::builtin_models()
            .into_iter()
            .map(|manifest| takes_app_core::ModelView { manifest, caps: caps.clone() })
            .collect())
    }

    fn changes(&self, after: i64, limit: u32) -> Result<Changes, RemoteError> {
        let mut s = self.enter()?;
        s.pulls += 1;
        // projects and videos in one seq order; a page holds `limit` of them
        type Item = (i64, Option<ProjectView>, Option<GenerationView>);
        let mut items: Vec<Item> = s
            .projects
            .iter()
            .filter(|p| p.seq > after)
            .map(|p| (p.seq, Some(p.clone()), None))
            .chain(s.gens.iter().filter(|g| g.seq > after).map(|g| (g.seq, None, Some(g.clone()))))
            .collect();
        items.sort_by_key(|i| i.0);
        let more = items.len() > limit as usize;
        items.truncate(limit as usize);
        let cursor = items.last().map_or(after, |i| i.0);
        let (mut projects, mut generations) = (Vec::new(), Vec::new());
        for (_, p, g) in items {
            projects.extend(p);
            generations.extend(g);
        }
        Ok(Changes { gone: Vec::new(), removed: Vec::new(), hidden: Vec::new(), cursor, more, projects, generations })
    }

    fn create_project(&self, name: &str) -> Result<ProjectView, RemoteError> {
        let mut s = self.enter()?;
        if let Some(p) = s.projects.iter().find(|p| p.name.to_lowercase() == name.to_lowercase()) {
            let mut extra = serde_json::Map::new();
            extra.insert("id".into(), p.id.clone().into());
            return Err(RemoteError::Api {
                status: 409,
                code: "name_taken".into(),
                message: "You already have a project with that name.".into(),
                extra,
            });
        }
        s.seq += 1;
        let p = ProjectView { access: String::new(), joined: 0, shared_with: 0,
            id: random_hex(16),
            name: name.into(),
            archived: false,
            created_at: 1_800_000_000_000,
            seq: s.seq,
            created_by: String::new(),
            owner_name: String::new(),
        };
        s.projects.push(p.clone());
        self.changed(&mut s);
        Ok(p)
    }

    fn patch_project(&self, id: &str, body: &PatchProjectBody) -> Result<ProjectView, RemoteError> {
        let mut s = self.enter()?;
        if !s.projects.iter().any(|p| p.id == id) {
            return Err(api_error(404, "not_found", "That does not exist."));
        }
        if let Some(name) = &body.name {
            if let Some(other) = s.projects.iter().find(|p| p.id != id && p.name.to_lowercase() == name.to_lowercase()) {
                let mut extra = serde_json::Map::new();
                extra.insert("id".into(), other.id.clone().into());
                return Err(RemoteError::Api {
                    status: 409,
                    code: "name_taken".into(),
                    message: "You already have a project with that name.".into(),
                    extra,
                });
            }
        }
        s.seq += 1;
        let seq = s.seq;
        let p = s.projects.iter_mut().find(|p| p.id == id).expect("checked above");
        if let Some(name) = &body.name {
            p.name = name.clone();
        }
        if let Some(archived) = body.archived {
            p.archived = archived;
        }
        p.seq = seq;
        let p = p.clone();
        s.patches += 1;
        self.changed(&mut s);
        Ok(p)
    }

    fn claim_ref(&self, hash: &str) -> Result<bool, RemoteError> {
        let mut s = self.enter()?;
        s.claims += 1;
        if s.files.contains(hash) {
            s.mine.insert(hash.into());
            return Ok(true);
        }
        Ok(false)
    }

    fn put_ref(&self, hash: &str, _ext: &str, file: &Path) -> Result<(), RemoteError> {
        let mut s = self.enter()?;
        s.puts += 1;
        while s.hold_puts {
            s = self.changed.wait(s).unwrap();
        }
        let bytes = std::fs::read(file).map_err(|e| RemoteError::Offline(e.to_string()))?;
        if Hash128::of(&bytes).to_hex() != hash {
            return Err(api_error(422, "hash_mismatch", "That file did not arrive whole. Try again."));
        }
        s.files.insert(hash.into());
        s.mine.insert(hash.into());
        s.ref_bytes.insert(hash.into(), bytes);
        Ok(())
    }

    fn create_generation(&self, body: &NewGenerationBody) -> Result<GenerationView, RemoteError> {
        let mut s = self.enter()?;
        *s.sends.entry(body.prompt.clone()).or_default() += 1;
        if let Some((status, code, message)) = s.refuse_next.take() {
            return Err(api_error(status, &code, &message));
        }
        if s.broken_prompt.as_deref() == Some(body.prompt.as_str()) {
            return Err(RemoteError::Offline("the fake server did not answer".into()));
        }
        if s.trouble_prompt.as_deref() == Some(body.prompt.as_str()) {
            return Err(RemoteError::Server("server error 500".into()));
        }
        if !s.projects.iter().any(|p| p.id == body.project_id) {
            return Err(api_error(404, "not_found", "That does not exist."));
        }
        if let Some(seen) = s.gens.iter().find(|g| g.client_key == body.client_key) {
            return Ok(seen.clone());
        }
        let missing: Vec<String> = body.refs.iter().filter(|r| !s.mine.contains(&r.hash)).map(|r| r.hash.clone()).collect();
        if !missing.is_empty() {
            let mut extra = serde_json::Map::new();
            extra.insert("hashes".into(), missing.into());
            return Err(RemoteError::Api {
                status: 409,
                code: "refs_missing".into(),
                message: "Some files are not on the server yet.".into(),
                extra,
            });
        }
        let mut params = body.params.clone();
        params.insert("v".into(), 1.into());
        params.insert("model".into(), body.model.clone().into());
        params.insert("mode".into(), body.mode.clone().into());
        s.seq += 1;
        let id = s.next_id.take().unwrap_or_else(|| random_hex(16));
        let v = GenerationView {
            id,
            short_id: format!("g{}", s.seq),
            client_key: body.client_key.clone(),
            model: body.model.clone(),
            mode: body.mode.clone(),
            prompt: body.prompt.clone(),
            params,
            refs: body
                .refs
                .iter()
                .enumerate()
                .map(|(n, r)| RefView {
                    role: r.role.clone(),
                    ord: n as u32,
                    hash: r.hash.clone(),
                    ext: "png".into(),
                    kind: "image".into(),
                    name: r.name.clone(),
                    bytes: 1,
                    width: 720,
                    height: 1280,
                    duration_ms: 0,
                    thumb: None,
                })
                .collect(),
            seq: s.seq,
            ..gen_view("", &body.project_id, body.created_at)
        };
        s.gens.push(v.clone());
        s.created += 1;
        self.changed(&mut s);
        if std::mem::take(&mut s.lose_next) {
            return Err(RemoteError::Offline("the answer was lost".into()));
        }
        while s.hold_creates {
            s = self.changed.wait(s).unwrap();
        }
        Ok(v)
    }

    fn media(&self, kind: MediaKind, hex: &str) -> Result<Vec<u8>, RemoteError> {
        let delay = {
            let mut s = self.enter()?;
            s.media_calls.push((kind, hex.to_string()));
            s.media_delay
        };
        std::thread::sleep(delay);
        let s = self.state();
        s.media.get(hex).cloned().ok_or_else(|| api_error(404, "not_found", "That does not exist."))
    }

    fn ref_file(&self, hash: &str, dest: &Path) -> Result<(), RemoteError> {
        let bytes = {
            let s = self.enter()?;
            s.ref_bytes.get(hash).cloned().ok_or_else(|| api_error(404, "not_found", "That does not exist."))?
        };
        write_file(dest, &bytes)
    }

    fn original(&self, generation_id: &str, dest: &Path) -> Result<(), RemoteError> {
        let bytes = {
            let s = self.enter()?;
            s.originals.get(generation_id).cloned().ok_or_else(|| api_error(409, "not_ready", "This video is not finished yet."))?
        };
        write_file(dest, &bytes)
    }

    /// As `HttpRemote::last_frame`: the frame into `dest` and true, or false when the server has none (its 404).
    fn last_frame(&self, server_id: &str, dest: &Path) -> Result<bool, RemoteError> {
        let Some(bytes) = self.enter()?.last_frames.get(server_id).cloned() else { return Ok(false) };
        write_file(dest, &bytes).map(|()| true)
    }

    /// As the server's `POST /v1/generations/{id}/cancel`: a queued video becomes cancelled (state 4, with the next
    /// seq); one past the queue is refused with 409 `not_cancellable` and its state's name in `state` (also one cancelled
    /// already: `"cancelled"`), an unknown id with 404.
    fn cancel(&self, server_id: &str) -> Result<GenerationView, RemoteError> {
        let mut s = self.enter()?;
        s.cancels.push(server_id.to_string());
        if let Some((status, code, message)) = s.cancel_refusal.clone() {
            return Err(api_error(status, &code, &message));
        }
        if s.cancel_trouble {
            return Err(RemoteError::Server("server error 500".into()));
        }
        let Some(mut v) = s.gens.iter().find(|g| g.id == server_id).cloned() else {
            return Err(api_error(404, "not_found", "That does not exist."));
        };
        if v.state != 0 {
            let mut e = api_error(409, "not_cancellable", "This video is already being made.");
            if let RemoteError::Api { extra, .. } = &mut e {
                extra.insert("state".into(), state_name(v.state).into());
            }
            return Err(e);
        }
        (v.state, v.progress) = (4, 0);
        (v.error_code, v.error_reason) = (Some("cancelled".into()), Some("cancelled".into()));
        s.seq += 1;
        v.seq = s.seq;
        s.gens.retain(|g| g.id != v.id);
        s.gens.push(v.clone());
        self.changed(&mut s);
        if std::mem::take(&mut s.lose_next_cancel) {
            return Err(RemoteError::Offline("the answer was lost".into()));
        }
        Ok(v)
    }

    /// Reports one change at connect, then one per change, until `stop`, offline or an ended session.
    fn listen(&self, on_event: &mut dyn FnMut(), stop: &AtomicBool) -> Result<(), RemoteError> {
        let mut seen = self.enter()?.events;
        on_event();
        loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            let s = self.state();
            let (s, _) = self.changed.wait_timeout(s, Duration::from_millis(20)).unwrap();
            if s.expired {
                return Err(RemoteError::Unauthorized);
            }
            if s.offline {
                return Err(offline());
            }
            if s.events != seen {
                seen = s.events;
                drop(s);
                on_event();
            }
        }
    }

    fn sign_out(&self) -> Result<(), RemoteError> {
        Ok(())
    }

    /// People sorted by name, with the team's spend and the open invites (newest first).
    fn people(&self) -> Result<People, RemoteError> {
        let s = self.admin_enter("GET /v1/admin/people".into(), Value::Null)?;
        let mut people = s.admin.people.clone();
        people.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(People { team: s.admin.team.clone(), people, invites: s.admin.invites.clone() })
    }

    /// Only the fields that are set change; `key_id: null` puts the person on the team default.
    fn patch_person(&self, id: &str, patch: &PersonPatch) -> Result<Person, RemoteError> {
        let mut s = self.admin_enter(format!("PATCH /v1/admin/people/{id}"), serde_json::to_value(patch).unwrap())?;
        let a = &mut s.admin;
        let label = match &patch.key_id {
            Some(Some(k)) => Some(Some(a.keys.iter().find(|x| x.id == *k).map(|x| x.label.clone()).ok_or_else(no_key)?)),
            Some(None) => Some(None),
            None => None,
        };
        let p = a.people.iter_mut().find(|p| p.id == id).ok_or_else(|| api_error(404, "not_found", "That does not exist."))?;
        if let Some(name) = &patch.name {
            p.name = name.clone();
        }
        if let (Some(k), Some(label)) = (&patch.key_id, label) {
            (p.key_id, p.key_label) = (k.clone(), label);
        }
        if let Some(disabled) = patch.disabled {
            p.disabled = disabled;
        }
        if let Some(role) = &patch.role {
            p.role = role.clone();
        }
        Ok(p.clone())
    }

    /// A new open invite that keeps the name; 409 `email_taken` for an email that has an account.
    fn invite(&self, body: &NewInvite) -> Result<InviteMade, RemoteError> {
        let mut s = self.admin_enter("POST /v1/admin/invites".into(), serde_json::to_value(body).unwrap())?;
        if s.admin.people.iter().any(|p| p.email == body.email) {
            return Err(api_error(409, "email_taken", "That email already has an account."));
        }
        let (id, token) = (random_hex(8), random_hex(12));
        let invite_url = format!("http://127.0.0.1:8787/invite/{token}");
        let download_url = "http://127.0.0.1:8787/download".to_string();
        let expires_at = 1_800_604_800_000;
        let message = format!(
            "Hello {}, you are invited to Tavio Generator.\nDownload it here: {download_url}\nThen open Tavio Generator and paste this link: {invite_url}",
            body.name
        );
        let open = OpenInvite {
            id: id.clone(),
            name: Some(body.name.clone()),
            email: body.email.clone(),
            role: body.role.clone(),
            created_at: 1_800_000_000_000,
            expires_at,
            wrong_google: None,
        };
        s.admin.invites.insert(0, open);
        Ok(InviteMade { id, invite_url, download_url, expires_at, message })
    }

    fn cancel_invite(&self, id: &str) -> Result<(), RemoteError> {
        let mut s = self.admin_enter(format!("DELETE /v1/admin/invites/{id}"), Value::Null)?;
        let before = s.admin.invites.len();
        s.admin.invites.retain(|i| i.id != id);
        if s.admin.invites.len() == before {
            return Err(api_error(404, "not_found", "That does not exist."));
        }
        Ok(())
    }

    fn keys(&self) -> Result<Keys, RemoteError> {
        let s = self.admin_enter("GET /v1/admin/keys".into(), Value::Null)?;
        let mut keys = s.admin.keys.clone();
        key_order(&mut keys);
        Ok(Keys { keys, providers: vec!["revana".into(), "kie".into()], guard: None })
    }

    /// A new key (the first one becomes the default); a key that starts with "refused" is saved with the fault
    /// "key refused", as the server does with a key the provider refuses. 409 `label_taken` for a used label.
    fn add_key(&self, body: &NewKey) -> Result<Key, RemoteError> {
        let mut s = self.admin_enter("POST /v1/admin/keys".into(), serde_json::to_value(body).unwrap())?;
        if s.admin.keys.iter().any(|k| k.label == body.label) {
            return Err(api_error(409, "label_taken", "That label is already used by another key."));
        }
        let k = Key {
            key_last4: last4(&body.key),
            is_default: s.admin.keys.is_empty(),
            last_fault: body.key.starts_with("refused").then(|| "key refused".to_string()),
            ..key(&random_hex(8), &body.provider, &body.label)
        };
        s.admin.keys.push(k.clone());
        Ok(k)
    }

    fn rotate_key(&self, id: &str, body: &KeyText) -> Result<Key, RemoteError> {
        let mut s = self.admin_enter(format!("POST /v1/admin/keys/{id}/key"), serde_json::to_value(body).unwrap())?;
        let k = s.admin.keys.iter_mut().find(|k| k.id == id).ok_or_else(no_key)?;
        (k.key_last4, k.last_fault) = (last4(&body.key), None);
        Ok(k.clone())
    }

    fn patch_key(&self, id: &str, patch: &KeyPatch) -> Result<Key, RemoteError> {
        let mut s = self.admin_enter(format!("PATCH /v1/admin/keys/{id}"), serde_json::to_value(patch).unwrap())?;
        if !s.admin.keys.iter().any(|k| k.id == id) {
            return Err(no_key());
        }
        for k in s.admin.keys.iter_mut() {
            if k.id == id {
                if let Some(label) = &patch.label {
                    k.label = label.clone();
                }
                if let Some(enabled) = patch.enabled {
                    k.enabled = enabled;
                }
                if patch.make_default == Some(true) {
                    k.is_default = true;
                }
            } else if patch.make_default == Some(true) {
                k.is_default = false;
            }
        }
        Ok(s.admin.keys.iter().find(|k| k.id == id).cloned().expect("checked above"))
    }

    fn refresh_balance(&self, id: &str) -> Result<Key, RemoteError> {
        let mut s = self.admin_enter(format!("POST /v1/admin/keys/{id}/balance"), Value::Null)?;
        if s.admin.balance_fails {
            return Err(api_error(502, "provider_failed", "Revana did not answer. Try again in a moment."));
        }
        let k = s.admin.keys.iter_mut().find(|k| k.id == id).ok_or_else(no_key)?;
        (k.balance_usd, k.balance_at) = (Some(12.34), Some(1_800_000_100_000));
        Ok(k.clone())
    }
}

/// What the HTTP remote does with a file body: the whole file at `dest`, its folder made.
fn write_file(dest: &Path, bytes: &[u8]) -> Result<(), RemoteError> {
    let local = |e: std::io::Error| RemoteError::Offline(e.to_string());
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(local)?;
    }
    std::fs::write(dest, bytes).map_err(local)
}
