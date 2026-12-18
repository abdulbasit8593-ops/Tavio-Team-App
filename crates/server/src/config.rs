//! Server settings from `TAKES_*` environment variables.

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub listen: SocketAddr,
    pub public_url: String,
    pub media_dir: PathBuf,
    /// Encrypts provider keys at rest. Never logged.
    pub master_key: [u8; 32],
    pub ffmpeg: String,
    pub ffprobe: String,
    /// The largest reference file accepted, in bytes.
    pub ref_max_bytes: u64,
    pub workers: usize,
    /// How often a running provider task is polled.
    pub poll_every: Duration,
    /// How long a worker sleeps when the queue had nothing for it.
    pub idle_every: Duration,
    /// A job still queued or running at the provider this long after it was sent is stopped as timed out
    /// (`TAKES_JOB_TIMEOUT_SECS`, default 30 minutes; the phase 3b walk-through uses 20 s).
    pub job_timeout: Duration,
    pub lease: Duration,
    /// How long a request may be ready for its laptop, with no laptop taking it, before every app that sees it is
    /// told that it waits for that laptop (`TAKES_LAPTOP_WAIT_SECS`, default 10 minutes).
    pub laptop_wait: Duration,
    /// How long a take may be ready for its laptop, with no laptop holding it, before managers are offered "Give up
    /// on it" (`TAKES_LAPTOP_SILENT_S`, default 12 hours).
    pub laptop_silent: Duration,
    pub max_attempts: u32,
    pub max_active_per_user: i64,
    pub session_days: i64,
    pub dev: bool,
    /// The most bytes a result video from a provider may have (`TAKES_MAX_OUTPUT_BYTES`).
    pub max_output_bytes: u64,
    /// The most bytes a last frame from a provider may have.
    pub max_frame_bytes: u64,
    /// Proxies whose `X-Forwarded-For` is believed (`TAKES_TRUSTED_PROXIES`, comma separated addresses or ranges).
    pub trusted_proxies: Vec<ipnet::IpNet>,
    /// Wrong tries from one network address in 15 minutes that lock it (`TAKES_IP_MAX_FAILURES`).
    pub ip_max_failures: i32,
    /// The IANA time zone whose calendar the budget days and months follow (`TAKES_BUDGET_TZ`, default `UTC`). The Drive
    /// archive's month and day folders follow it too.
    pub budget_tz: String,
    /// How long a request waits on an account with a refused key, no credit or switched off before it fails
    /// (`TAKES_OPS_WAIT_HOURS`, default 24 h).
    pub ops_wait: Duration,
    /// How often such a request is tried again (60 s).
    pub ops_retry: Duration,
    /// Busy answers from one account before a request is offered to the next account (`TAKES_FALLBACK_AFTER`, 3).
    pub fallback_after: u32,
    /// The next account's hold may be at most this many times the first hold (`TAKES_FALLBACK_FACTOR`, 2.0).
    pub fallback_factor: f64,
    /// How often an open live stream gets a keep-alive line and re-reads its session (15 s).
    pub stream_keep_alive: Duration,
    /// How often each enabled provider account's balance is checked against the ledger (1 h).
    pub balance_every: Duration,
    /// How long a manager's call waits for a provider's balance (a key added or replaced, a balance read on request)
    /// before it answers without one (10 s): well inside the 30 s the app waits for any answer.
    pub balance_wait: Duration,
    /// The folder of app installers and their `latest.json` that the update routes serve (`TAKES_RELEASES_DIR`).
    /// Unset: app updates are off (every check answers "nothing newer").
    pub releases_dir: Option<PathBuf>,
    /// The Google OAuth client (type "TVs and Limited Input devices") the Drive archive signs in with
    /// (`TAKES_GOOGLE_CLIENT_ID`). Without it and its secret the archive is off.
    pub google_client_id: Option<String>,
    /// That client's secret (`TAKES_GOOGLE_CLIENT_SECRET`). Never logged.
    pub google_client_secret: Option<String>,
    /// The address the privacy page (`GET /privacy`) gives for questions (`TAKES_CONTACT_EMAIL`). Unset: the page sends
    /// people to the team's administrator.
    pub contact_email: Option<String>,
    /// The archive's top folder in Drive (`TAKES_DRIVE_ROOT_NAME`, default `Tavio Generator Archive`).
    pub drive_root_name: String,
    /// Gigabytes (10^9 bytes) sent to Drive in one UTC day at which a warning is written (`TAKES_DRIVE_WARN_GB`, default 600).
    pub drive_warn_gb: u64,
    /// Days a server-disk original is kept after its Drive copy was verified (`TAKES_ARCHIVE_KEEP_DAYS`, default 30).
    pub archive_keep_days: u32,
    /// How many videos are archived at once (`TAKES_DRIVE_WORKERS`, default 2).
    pub drive_workers: usize,
    /// Google's sign-in address (`TAKES_GOOGLE_OAUTH_URL`, default `https://oauth2.googleapis.com`).
    pub google_oauth_url: String,
    /// Drive's API and upload address (`TAKES_GOOGLE_API_URL`, default `https://www.googleapis.com`).
    pub google_api_url: String,
    /// The Sheets API address (`TAKES_GOOGLE_SHEETS_URL`, default `https://sheets.googleapis.com`).
    pub google_sheets_url: String,
    /// Files up to this size go to Drive in one request, larger ones in resumable pieces (5 MiB).
    pub drive_small_upload_bytes: u64,
    /// One resumable piece (32 MiB); rounded down to a multiple of 256 KiB, as Drive requires.
    pub drive_piece_bytes: u64,
    /// How long an archive worker sleeps when no job was due (5 s).
    pub drive_idle: Duration,
    /// How often the archive planner looks for new finished videos (15 s).
    pub drive_plan_every: Duration,
    /// Where a Revana key a manager adds in the app is sent (`TAKES_REVANA_URL`, default `https://api.revana.si`).
    pub revana_url: String,
    /// Where a Kie key a manager adds in the app is sent (`TAKES_KIE_URL`, default `https://api.kie.ai`).
    pub kie_url: String,
    /// Where such a Kie account uploads references (`TAKES_KIE_UPLOAD_URL`, default `https://kieai.redpandaai.co`).
    pub kie_upload_url: String,
    /// The Google OAuth client (type "Desktop app") people sign in with (`TAKES_GOOGLE_SIGNIN_CLIENT_ID`). It is not
    /// the Drive archive's client: that one cannot open a browser sign-in. Without it and its secret the server offers
    /// no Google sign-in and the app shows no Google button.
    pub google_signin_client_id: Option<String>,
    /// That client's secret (`TAKES_GOOGLE_SIGNIN_CLIENT_SECRET`). Never logged.
    pub google_signin_client_secret: Option<String>,
    /// Where a person's browser is sent to sign in (`TAKES_GOOGLE_SIGNIN_AUTH_URL`, default
    /// `https://accounts.google.com/o/oauth2/v2/auth`).
    pub google_signin_auth_url: String,
    /// Where the server swaps the browser's code for the person's ID token (`TAKES_GOOGLE_SIGNIN_TOKEN_URL`, default
    /// `https://oauth2.googleapis.com/token`).
    pub google_signin_token_url: String,
    /// Where the keys that sign Google's ID tokens are read (`TAKES_GOOGLE_SIGNIN_KEYS_URL`, default
    /// `https://www.googleapis.com/oauth2/v3/certs`).
    pub google_signin_keys_url: String,
    /// The company Drive, a switch for one case that is not proven yet (`TAKES_DRIVE_UPLOAD_BEARER=1`; off by
    /// default): Google not taking a file on an upload link alone. With it on, the server hands the laptop a
    /// short-lived access token of the company account beside each upload link (`drive/company.rs`).
    pub drive_upload_bearer: bool,
    /// The key guard: where it is and the secret shared with it (`TAKES_GUARD_URL`, `TAKES_GUARD_KEY`; the life of a
    /// sealed key is `TAKES_GUARD_SEALED_S`). `None`: no work is handed out, and never a plain key (`guard.rs`).
    pub guard: Option<crate::guard::Guard>,
}

/// A reference file may be 200 MB.
pub const REF_MAX_BYTES: u64 = 200 * 1024 * 1024;

/// A result video may be 1 GiB.
pub const MAX_OUTPUT_BYTES: u64 = 1024 * 1024 * 1024;
/// A last frame may be 50 MiB.
pub const MAX_FRAME_BYTES: u64 = 50 * 1024 * 1024;

const DEFAULT_LISTEN: &str = "127.0.0.1:8787";
const DEFAULT_PUBLIC_URL: &str = "http://127.0.0.1:8787";

/// A job's time-out at the provider, in seconds (30 minutes).
pub const DEFAULT_JOB_TIMEOUT_SECS: u64 = 30 * 60;

/// How long a request may be ready for its laptop before it is said to wait for it, in seconds (10 minutes).
pub const DEFAULT_LAPTOP_WAIT_SECS: u64 = 10 * 60;

/// How long the laptop that makes a take may be silent before managers are offered to give up on the take, in seconds
/// (12 hours).
pub const DEFAULT_LAPTOP_SILENT_SECS: u64 = 12 * 3600;

/// How long a manager's call waits for a provider's balance (`Config::balance_wait`).
pub const DEFAULT_BALANCE_WAIT: Duration = Duration::from_secs(10);

pub const DEFAULT_DRIVE_ROOT_NAME: &str = "Tavio Generator Archive";
pub const DEFAULT_DRIVE_WARN_GB: u64 = 600;
pub const DEFAULT_ARCHIVE_KEEP_DAYS: u32 = 30;
pub const DEFAULT_DRIVE_WORKERS: usize = 2;
pub const DEFAULT_GOOGLE_OAUTH_URL: &str = "https://oauth2.googleapis.com";
pub const DEFAULT_GOOGLE_API_URL: &str = "https://www.googleapis.com";
pub const DEFAULT_GOOGLE_SHEETS_URL: &str = "https://sheets.googleapis.com";
pub const DEFAULT_GOOGLE_SIGNIN_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const DEFAULT_GOOGLE_SIGNIN_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const DEFAULT_GOOGLE_SIGNIN_KEYS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";
pub const DEFAULT_DRIVE_SMALL_UPLOAD_BYTES: u64 = 5 * 1024 * 1024;
pub const DEFAULT_DRIVE_PIECE_BYTES: u64 = 32 * 1024 * 1024;
pub const DEFAULT_DRIVE_IDLE: Duration = Duration::from_secs(5);
pub const DEFAULT_DRIVE_PLAN_EVERY: Duration = Duration::from_secs(15);
/// The providers' standard addresses: where the accounts a manager adds in the app go.
pub const DEFAULT_REVANA_URL: &str = "https://api.revana.si";
pub const DEFAULT_KIE_URL: &str = "https://api.kie.ai";
pub const DEFAULT_KIE_UPLOAD_URL: &str = "https://kieai.redpandaai.co";

/// A whole number from `name` within `min..=max`, `default` when the variable is not set.
/// One plain email address: a name, one `@`, and a domain with a dot inside it; at most 254 characters, with no space,
/// control character or the punctuation that would make it a list or a quoted form.
fn one_email(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else { return false };
    let plain = |s: &str| !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control() || "@<>\"'(),;:[]\\".contains(c));
    text.len() <= 254 && plain(name) && plain(domain) && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

fn number<T: std::str::FromStr + PartialOrd + Copy>(env: &dyn Fn(&str) -> Option<String>, name: &str, default: T, min: T, max: T, words: &str) -> Result<T, String> {
    match env(name).filter(|v| !v.trim().is_empty()) {
        None => Ok(default),
        Some(v) => v.trim().parse::<T>().ok().filter(|n| *n >= min && *n <= max).ok_or_else(|| format!("{name} must be {words}")),
    }
}

/// A Google address from `name` (`default` when not set): https, or http in development only (a stand-in), because a
/// token travels to it.
fn google_url(env: &dyn Fn(&str) -> Option<String>, name: &str, default: &str, dev: bool) -> Result<String, String> {
    let text = env(name).map(|v| v.trim().trim_end_matches('/').to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| default.to_string());
    match url::Url::parse(&text) {
        Ok(u) if u.scheme() == "https" || (dev && u.scheme() == "http") => Ok(text),
        _ => Err(format!("{name} must be an https:// address")),
    }
}

impl Config {
    /// `env` answers a variable's value; pass `|n| std::env::var(n).ok()` in production.
    pub fn from_env(env: &dyn Fn(&str) -> Option<String>) -> Result<Config, String> {
        let required = |name: &str| env(name).filter(|v| !v.trim().is_empty()).ok_or_else(|| format!("{name} is not set"));
        let database_url = required("TAKES_DATABASE_URL")?;
        let media_dir = PathBuf::from(required("TAKES_MEDIA_DIR")?);
        let master_key = parse_master_key(&required("TAKES_MASTER_KEY")?)?;
        let listen_text = env("TAKES_LISTEN").unwrap_or_else(|| DEFAULT_LISTEN.to_string());
        let listen = listen_text
            .parse()
            .map_err(|_| format!("TAKES_LISTEN must be an address and port such as {DEFAULT_LISTEN}"))?;
        let workers = match env("TAKES_WORKERS") {
            None => 8,
            Some(v) => v
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("TAKES_WORKERS must be a whole number above 0")?,
        };
        let ops_wait = match env("TAKES_OPS_WAIT_HOURS") {
            None => Duration::from_secs(24 * 3600),
            Some(v) => v
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|h| h.is_finite() && *h > 0.0 && *h <= 24.0 * 365.0)
                .map(|h| Duration::from_secs_f64(h * 3600.0))
                .ok_or("TAKES_OPS_WAIT_HOURS must be a number of hours above 0")?,
        };
        let fallback_after = match env("TAKES_FALLBACK_AFTER") {
            None => 3,
            Some(v) => v.trim().parse::<u32>().ok().filter(|n| *n > 0).ok_or("TAKES_FALLBACK_AFTER must be a whole number above 0")?,
        };
        let fallback_factor = match env("TAKES_FALLBACK_FACTOR") {
            None => 2.0,
            Some(v) => v.trim().parse::<f64>().ok().filter(|f| f.is_finite() && *f >= 1.0).ok_or("TAKES_FALLBACK_FACTOR must be a number of 1 or more")?,
        };
        let max_output_bytes = match env("TAKES_MAX_OUTPUT_BYTES") {
            None => MAX_OUTPUT_BYTES,
            Some(v) => v.trim().parse::<u64>().ok().filter(|n| *n > 0).ok_or("TAKES_MAX_OUTPUT_BYTES must be a whole number of bytes above 0")?,
        };
        let trusted_proxies = parse_trusted_proxies(env("TAKES_TRUSTED_PROXIES").as_deref().unwrap_or(""))?;
        let ip_max_failures = match env("TAKES_IP_MAX_FAILURES") {
            None => IP_MAX_FAILURES,
            Some(v) => v.trim().parse::<i32>().ok().filter(|n| *n > 0).ok_or("TAKES_IP_MAX_FAILURES must be a whole number above 0")?,
        };
        let dev = env("TAKES_DEV").as_deref() == Some("1");
        let optional = |name: &str| env(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let (google_client_id, google_client_secret) = (optional("TAKES_GOOGLE_CLIENT_ID"), optional("TAKES_GOOGLE_CLIENT_SECRET"));
        if google_client_id.is_some() != google_client_secret.is_some() {
            return Err("set both TAKES_GOOGLE_CLIENT_ID and TAKES_GOOGLE_CLIENT_SECRET, or neither (the Drive archive is then off)".to_string());
        }
        let (google_signin_client_id, google_signin_client_secret) = (optional("TAKES_GOOGLE_SIGNIN_CLIENT_ID"), optional("TAKES_GOOGLE_SIGNIN_CLIENT_SECRET"));
        if google_signin_client_id.is_some() != google_signin_client_secret.is_some() {
            return Err("set both TAKES_GOOGLE_SIGNIN_CLIENT_ID and TAKES_GOOGLE_SIGNIN_CLIENT_SECRET, or neither (Google sign-in is then off)".to_string());
        }
        let contact_email = match optional("TAKES_CONTACT_EMAIL") {
            Some(e) if !one_email(&e) => return Err("TAKES_CONTACT_EMAIL must be one email address".to_string()),
            e => e,
        };
        let drive_root_name = optional("TAKES_DRIVE_ROOT_NAME").unwrap_or_else(|| DEFAULT_DRIVE_ROOT_NAME.to_string());
        if drive_root_name.chars().count() > 100 || drive_root_name.chars().any(|c| c.is_control() || c == '/' || c == '\\') {
            return Err("TAKES_DRIVE_ROOT_NAME must be a folder name of up to 100 characters without / or \\".to_string());
        }
        Ok(Config {
            database_url,
            listen,
            public_url: env("TAKES_PUBLIC_URL").unwrap_or_else(|| DEFAULT_PUBLIC_URL.to_string()),
            media_dir,
            master_key,
            ffmpeg: env("TAKES_FFMPEG").unwrap_or_else(|| "ffmpeg".to_string()),
            ffprobe: env("TAKES_FFPROBE").unwrap_or_else(|| "ffprobe".to_string()),
            ref_max_bytes: REF_MAX_BYTES,
            workers,
            poll_every: Duration::from_secs(3),
            idle_every: Duration::from_secs(1),
            job_timeout: Duration::from_secs(number(env, "TAKES_JOB_TIMEOUT_SECS", DEFAULT_JOB_TIMEOUT_SECS, 1, 7 * 24 * 3600, "a whole number of seconds above 0")?),
            lease: Duration::from_secs(2 * 60),
            laptop_wait: Duration::from_secs(number(env, "TAKES_LAPTOP_WAIT_SECS", DEFAULT_LAPTOP_WAIT_SECS, 1, 7 * 24 * 3600, "a whole number of seconds above 0")?),
            laptop_silent: Duration::from_secs(number(env, "TAKES_LAPTOP_SILENT_S", DEFAULT_LAPTOP_SILENT_SECS, 1, 365 * 24 * 3600, "a whole number of seconds above 0")?),
            max_attempts: 8,
            max_active_per_user: 500,
            session_days: 30,
            dev,
            max_output_bytes,
            max_frame_bytes: MAX_FRAME_BYTES,
            trusted_proxies,
            ip_max_failures,
            budget_tz: env("TAKES_BUDGET_TZ").map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| "UTC".to_string()),
            ops_wait,
            ops_retry: Duration::from_secs(60),
            fallback_after,
            fallback_factor,
            stream_keep_alive: Duration::from_secs(15),
            balance_every: Duration::from_secs(3600),
            balance_wait: DEFAULT_BALANCE_WAIT,
            releases_dir: env("TAKES_RELEASES_DIR").map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).map(PathBuf::from),
            google_client_id,
            google_client_secret,
            contact_email,
            drive_root_name,
            drive_warn_gb: number(env, "TAKES_DRIVE_WARN_GB", DEFAULT_DRIVE_WARN_GB, 1, 100_000, "a whole number of gigabytes above 0")?,
            archive_keep_days: number(env, "TAKES_ARCHIVE_KEEP_DAYS", DEFAULT_ARCHIVE_KEEP_DAYS, 1, 36_500, "a whole number of days above 0")?,
            drive_workers: number(env, "TAKES_DRIVE_WORKERS", DEFAULT_DRIVE_WORKERS, 1, 16, "a whole number from 1 to 16")?,
            google_oauth_url: google_url(env, "TAKES_GOOGLE_OAUTH_URL", DEFAULT_GOOGLE_OAUTH_URL, dev)?,
            google_api_url: google_url(env, "TAKES_GOOGLE_API_URL", DEFAULT_GOOGLE_API_URL, dev)?,
            google_sheets_url: google_url(env, "TAKES_GOOGLE_SHEETS_URL", DEFAULT_GOOGLE_SHEETS_URL, dev)?,
            drive_small_upload_bytes: DEFAULT_DRIVE_SMALL_UPLOAD_BYTES,
            drive_piece_bytes: DEFAULT_DRIVE_PIECE_BYTES,
            drive_idle: DEFAULT_DRIVE_IDLE,
            drive_plan_every: DEFAULT_DRIVE_PLAN_EVERY,
            // a provider key travels to these: https, or http in development only (the stand-in), like the Google ones
            revana_url: google_url(env, "TAKES_REVANA_URL", DEFAULT_REVANA_URL, dev)?,
            kie_url: google_url(env, "TAKES_KIE_URL", DEFAULT_KIE_URL, dev)?,
            kie_upload_url: google_url(env, "TAKES_KIE_UPLOAD_URL", DEFAULT_KIE_UPLOAD_URL, dev)?,
            google_signin_client_id,
            google_signin_client_secret,
            // the person's browser, a code and the client's secret travel to these: https, or http in development only
            google_signin_auth_url: google_url(env, "TAKES_GOOGLE_SIGNIN_AUTH_URL", DEFAULT_GOOGLE_SIGNIN_AUTH_URL, dev)?,
            google_signin_token_url: google_url(env, "TAKES_GOOGLE_SIGNIN_TOKEN_URL", DEFAULT_GOOGLE_SIGNIN_TOKEN_URL, dev)?,
            google_signin_keys_url: google_url(env, "TAKES_GOOGLE_SIGNIN_KEYS_URL", DEFAULT_GOOGLE_SIGNIN_KEYS_URL, dev)?,
            drive_upload_bearer: env("TAKES_DRIVE_UPLOAD_BEARER").as_deref().map(str::trim) == Some("1"),
            guard: crate::guard::Guard::from_env(env, dev)?,
        })
    }

    /// The Drive archive can sign in: a Google OAuth client is set. Whether an account is connected is in the database.
    pub fn drive_configured(&self) -> bool {
        self.google_client_id.is_some() && self.google_client_secret.is_some()
    }

    /// People can sign in with Google: the sign-in's own Google client is set.
    pub fn google_signin_configured(&self) -> bool {
        self.google_signin_client_id.is_some() && self.google_signin_client_secret.is_some()
    }

    /// Fast worker settings on port 0 with a fixed test key.
    pub fn for_tests(database_url: String, media_dir: PathBuf) -> Config {
        Config {
            database_url,
            listen: SocketAddr::from(([127, 0, 0, 1], 0)),
            public_url: DEFAULT_PUBLIC_URL.to_string(),
            media_dir,
            master_key: [7; 32],
            ffmpeg: "ffmpeg".to_string(),
            ffprobe: "ffprobe".to_string(),
            ref_max_bytes: REF_MAX_BYTES,
            workers: 2,
            poll_every: Duration::from_millis(50),
            idle_every: Duration::from_millis(50),
            job_timeout: Duration::from_secs(5),
            lease: Duration::from_secs(2),
            laptop_wait: Duration::from_secs(DEFAULT_LAPTOP_WAIT_SECS),
            laptop_silent: Duration::from_secs(DEFAULT_LAPTOP_SILENT_SECS),
            max_attempts: 8,
            max_active_per_user: 500,
            session_days: 30,
            dev: true,
            max_output_bytes: MAX_OUTPUT_BYTES,
            max_frame_bytes: MAX_FRAME_BYTES,
            trusted_proxies: Vec::new(),
            ip_max_failures: IP_MAX_FAILURES,
            budget_tz: "UTC".to_string(),
            ops_wait: Duration::from_secs(2),
            ops_retry: Duration::from_millis(50),
            fallback_after: 2,
            fallback_factor: 2.0,
            stream_keep_alive: Duration::from_millis(100),
            // never during a test run
            balance_every: Duration::from_secs(3600),
            balance_wait: DEFAULT_BALANCE_WAIT,
            releases_dir: None,
            google_client_id: None,
            google_client_secret: None,
            contact_email: None,
            drive_root_name: DEFAULT_DRIVE_ROOT_NAME.to_string(),
            drive_warn_gb: DEFAULT_DRIVE_WARN_GB,
            archive_keep_days: DEFAULT_ARCHIVE_KEEP_DAYS,
            drive_workers: DEFAULT_DRIVE_WORKERS,
            google_oauth_url: DEFAULT_GOOGLE_OAUTH_URL.to_string(),
            google_api_url: DEFAULT_GOOGLE_API_URL.to_string(),
            google_sheets_url: DEFAULT_GOOGLE_SHEETS_URL.to_string(),
            drive_small_upload_bytes: DEFAULT_DRIVE_SMALL_UPLOAD_BYTES,
            drive_piece_bytes: DEFAULT_DRIVE_PIECE_BYTES,
            drive_idle: Duration::from_millis(100),
            drive_plan_every: Duration::from_millis(200),
            revana_url: DEFAULT_REVANA_URL.to_string(),
            kie_url: DEFAULT_KIE_URL.to_string(),
            kie_upload_url: DEFAULT_KIE_UPLOAD_URL.to_string(),
            google_signin_client_id: None,
            google_signin_client_secret: None,
            google_signin_auth_url: DEFAULT_GOOGLE_SIGNIN_AUTH_URL.to_string(),
            google_signin_token_url: DEFAULT_GOOGLE_SIGNIN_TOKEN_URL.to_string(),
            google_signin_keys_url: DEFAULT_GOOGLE_SIGNIN_KEYS_URL.to_string(),
            drive_upload_bearer: false,
            guard: None,
        }
    }
}

/// Wrong tries from one network address in 15 minutes that lock it.
pub const IP_MAX_FAILURES: i32 = 30;

/// `a, b/24, ...`: each entry is an address (one host) or a range. A bad entry names the variable.
fn parse_trusted_proxies(text: &str) -> Result<Vec<ipnet::IpNet>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|e| {
            e.parse::<ipnet::IpNet>()
                .or_else(|_| e.parse::<std::net::IpAddr>().map(ipnet::IpNet::from))
                .map_err(|_| format!("TAKES_TRUSTED_PROXIES must be addresses or ranges separated by commas, such as 172.16.0.0/12; \"{e}\" is not one"))
        })
        .collect()
}

fn parse_master_key(text: &str) -> Result<[u8; 32], String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|_| "TAKES_MASTER_KEY must be base64".to_string())?;
    bytes
        .try_into()
        .map_err(|_| "TAKES_MASTER_KEY must be base64 of 32 bytes".to_string())
}

/// The database URL holds a password and the master key is secret: neither is printed.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<hidden>")
            .field("listen", &self.listen)
            .field("public_url", &self.public_url)
            .field("media_dir", &self.media_dir)
            .field("master_key", &"<hidden>")
            .field("ffmpeg", &self.ffmpeg)
            .field("ffprobe", &self.ffprobe)
            .field("ref_max_bytes", &self.ref_max_bytes)
            .field("workers", &self.workers)
            .field("poll_every", &self.poll_every)
            .field("idle_every", &self.idle_every)
            .field("job_timeout", &self.job_timeout)
            .field("lease", &self.lease)
            .field("laptop_wait", &self.laptop_wait)
            .field("laptop_silent", &self.laptop_silent)
            .field("max_attempts", &self.max_attempts)
            .field("max_active_per_user", &self.max_active_per_user)
            .field("session_days", &self.session_days)
            .field("dev", &self.dev)
            .field("max_output_bytes", &self.max_output_bytes)
            .field("max_frame_bytes", &self.max_frame_bytes)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("ip_max_failures", &self.ip_max_failures)
            .field("budget_tz", &self.budget_tz)
            .field("ops_wait", &self.ops_wait)
            .field("ops_retry", &self.ops_retry)
            .field("fallback_after", &self.fallback_after)
            .field("fallback_factor", &self.fallback_factor)
            .field("stream_keep_alive", &self.stream_keep_alive)
            .field("balance_every", &self.balance_every)
            .field("balance_wait", &self.balance_wait)
            .field("releases_dir", &self.releases_dir)
            .field("google_client_id", &self.google_client_id)
            .field("google_client_secret", &self.google_client_secret.as_ref().map(|_| "<hidden>"))
            .field("contact_email", &self.contact_email)
            .field("drive_root_name", &self.drive_root_name)
            .field("drive_warn_gb", &self.drive_warn_gb)
            .field("archive_keep_days", &self.archive_keep_days)
            .field("drive_workers", &self.drive_workers)
            .field("google_oauth_url", &self.google_oauth_url)
            .field("google_api_url", &self.google_api_url)
            .field("google_sheets_url", &self.google_sheets_url)
            .field("drive_small_upload_bytes", &self.drive_small_upload_bytes)
            .field("drive_piece_bytes", &self.drive_piece_bytes)
            .field("drive_idle", &self.drive_idle)
            .field("drive_plan_every", &self.drive_plan_every)
            .field("revana_url", &self.revana_url)
            .field("kie_url", &self.kie_url)
            .field("kie_upload_url", &self.kie_upload_url)
            .field("google_signin_client_id", &self.google_signin_client_id)
            .field("google_signin_client_secret", &self.google_signin_client_secret.as_ref().map(|_| "<hidden>"))
            .field("google_signin_auth_url", &self.google_signin_auth_url)
            .field("google_signin_token_url", &self.google_signin_token_url)
            .field("google_signin_keys_url", &self.google_signin_keys_url)
            .field("drive_upload_bearer", &self.drive_upload_bearer)
            .field("guard", &self.guard)
            .finish()
    }
}
