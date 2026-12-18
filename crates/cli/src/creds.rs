//! Who the command line is: the token every command uses. Where the sign-in is kept (the settings file without a
//! secret, the tokens in the OS keychain under the service name `takes-cli`) is `takes_app_core::takes_signin`, which
//! the app's Connect Claude button writes through too. `TAKES_SERVER` + `TAKES_TOKEN` in the environment take the
//! place of both (for a machine without a keychain). Nothing here ever prints a token or a password.

use std::io::{BufRead, IsTerminal, Write};

use takes_app_core::{check_server_url, takes_signin};

pub use takes_app_core::takes_signin::{agent_token_name, delete_secret, device, load, Config, TokenRef};

use crate::http::Client;
use crate::Fail;

pub const NOT_SIGNED_IN: &str = "Not signed in. Run: takes login <server> <email> (the password from TAKES_PASSWORD or one line on stdin)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The person's own sign-in.
    Session,
    /// An agent token made with `takes agent-token new`.
    Agent,
    /// `TAKES_TOKEN` from the environment.
    Env,
}

/// The token a command uses, and where it came from.
pub struct Creds {
    pub server: String,
    pub token: String,
    pub kind: Kind,
    pub cfg: Option<Config>,
}

impl std::fmt::Debug for Creds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Creds").field("server", &self.server).field("kind", &self.kind).finish_non_exhaustive()
    }
}

impl Creds {
    pub fn client(&self) -> Client {
        Client::new(&self.server, Some(self.token.clone()))
    }
}

pub fn save(cfg: &Config) -> Result<(), Fail> {
    takes_signin::save(cfg).map_err(Fail)
}

pub fn set_secret(cfg: &Config, kind: &str, secret: &str) -> Result<(), Fail> {
    takes_signin::set_secret(cfg, kind, secret).map_err(Fail)
}

pub fn get_secret(cfg: &Config, kind: &str) -> Result<Option<String>, Fail> {
    takes_signin::get_secret(cfg, kind).map_err(Fail)
}

/// The token every command uses: `TAKES_TOKEN` (with `TAKES_SERVER`) when set, else the agent token stored here, else
/// the person's own sign-in.
pub fn active() -> Result<Creds, Fail> {
    if let Some(token) = std::env::var("TAKES_TOKEN").ok().filter(|t| !t.trim().is_empty()) {
        let server = std::env::var("TAKES_SERVER").ok().filter(|s| !s.trim().is_empty()).ok_or_else(|| Fail("TAKES_TOKEN is set but TAKES_SERVER is not. Set it to the server address.".into()))?;
        let server = check_server_url(&server).map_err(Fail)?;
        return Ok(Creds { server, token: token.trim().to_string(), kind: Kind::Env, cfg: load() });
    }
    let cfg = load().ok_or_else(|| Fail(NOT_SIGNED_IN.into()))?;
    if cfg.agent_token.is_some() {
        if let Some(token) = get_secret(&cfg, "agent")? {
            return Ok(Creds { server: cfg.server.clone(), token, kind: Kind::Agent, cfg: Some(cfg) });
        }
    }
    let token = get_secret(&cfg, "session")?.ok_or_else(|| Fail(NOT_SIGNED_IN.into()))?;
    Ok(Creds { server: cfg.server.clone(), token, kind: Kind::Session, cfg: Some(cfg) })
}

/// The person's own sign-in on this computer (making agent tokens needs it).
pub fn session() -> Result<Creds, Fail> {
    let cfg = load().ok_or_else(|| Fail(NOT_SIGNED_IN.into()))?;
    let token = get_secret(&cfg, "session")?
        .ok_or_else(|| Fail("This needs your own sign-in, not an agent token. Run: takes login <server> <email>".into()))?;
    Ok(Creds { server: cfg.server.clone(), token, kind: Kind::Session, cfg: Some(cfg) })
}

/// The password from `TAKES_PASSWORD`, else one line on stdin (asked for on stderr, without echo on a Windows console).
pub fn password() -> Result<String, Fail> {
    if let Ok(p) = std::env::var("TAKES_PASSWORD") {
        if !p.is_empty() {
            return Ok(p);
        }
    }
    let stdin = std::io::stdin();
    let line = if stdin.is_terminal() {
        eprint!("Password: ");
        let _ = std::io::stderr().flush();
        let line = read_hidden_line();
        eprintln!();
        line
    } else {
        let mut line = String::new();
        stdin.lock().read_line(&mut line).map(|_| line)
    }
    .map_err(|e| Fail(format!("Cannot read the password: {e}")))?;
    let p = line.trim_end_matches(['\r', '\n']).to_string();
    if p.is_empty() {
        return Err(Fail("No password. Set TAKES_PASSWORD or give it on one line on stdin.".into()));
    }
    Ok(p)
}

#[cfg(windows)]
fn read_hidden_line() -> std::io::Result<String> {
    use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, SetConsoleMode, CONSOLE_MODE, ENABLE_ECHO_INPUT, STD_INPUT_HANDLE};
    // SAFETY: plain console calls on this process's own stdin handle; the mode is put back before returning.
    unsafe {
        let handle = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode: CONSOLE_MODE = 0;
        let have = GetConsoleMode(handle, &mut mode) != 0;
        if have {
            SetConsoleMode(handle, mode & !ENABLE_ECHO_INPUT);
        }
        let mut line = String::new();
        let read = std::io::stdin().lock().read_line(&mut line);
        if have {
            SetConsoleMode(handle, mode);
        }
        read.map(|_| line)
    }
}

#[cfg(not(windows))]
fn read_hidden_line() -> std::io::Result<String> {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map(|_| line)
}
