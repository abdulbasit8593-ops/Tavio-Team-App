//! Connecting Claude Code to this app: the Connect Claude button of Settings. One press does two things. It signs the
//! `takes` program (next to the app) in as the person who is signed in to the app, on the same server, with an agent
//! token made with the app's own sign-in; and it adds `takes mcp` to the MCP servers Claude Code knows (`claude mcp
//! add`). Disconnect takes both back: `takes` is signed out as `takes logout` does it (its agent token is revoked on
//! the server) and `claude mcp remove` takes the connection out. The line is always shown first, so a person whose
//! `claude` program is not found can copy it and run it themselves.
//!
//! `takes` keeps its sign-in where it always did (`takes_signin.rs`: a settings file and the OS keychain, both moved
//! by `TAKES_CONFIG_DIR` and `TAKES_KEYCHAIN_SERVICE`); this writes there through the same code, so nothing is copied
//! and `takes` cannot tell the button's sign-in from one made with `takes agent-token new`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::host::Host;
use crate::remote::SERVER_TROUBLE;
use crate::takes_signin::{self, Config, TokenRef};

/// The name Claude Code knows the door by.
pub const MCP_NAME: &str = "tavio-generator";
/// How long one `claude mcp` call may take.
const WAIT: Duration = Duration::from_secs(30);

const NO_CLAUDE: &str = "Claude is signed in as you, but Claude Code was not found on this computer. Copy the line and run it in a terminal where claude works.";
const NO_CLAUDE_UNDO: &str = "Claude is signed out, but Claude Code was not found on this computer. To remove the connection too, run in a terminal: claude mcp remove --scope user tavio-generator";
const NO_TAKES: &str = "The takes program is not next to the app, so there is nothing to connect yet.";
const NOT_DONE: &str = "Claude is signed in as you, but Claude Code did not finish. Copy the line and run it in a terminal to see what it says.";
const NOT_UNDONE: &str = "Claude is signed out, but Claude Code did not finish. To remove the connection too, run in a terminal: claude mcp remove --scope user tavio-generator";
const NOT_SAVED: &str = "The sign-in for Claude could not be saved on this computer.";
const CONNECTED: &str = "Claude Code is connected and signed in as you. Open a new Claude Code session to use it.";
const DISCONNECTED: &str = "Claude Code is disconnected and signed out.";
const NO_TOOLS: &str = "The list of Claude's tools could not be read.";

/// What the Connect Claude button shows before anything runs.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConnectLine {
    /// The one line that connects Claude Code, with the real path of the `takes` program next to the app.
    pub line: String,
    /// The line that takes the connection out again.
    pub undo_line: String,
    /// The `claude` program was found, so the button can run the line; when not, the page shows the line to copy.
    pub claude_found: bool,
    /// The `takes` program is where the line points.
    pub takes_found: bool,
    /// The `takes` program is signed in as the person who is signed in to the app, with an agent token: Claude's tools
    /// answer at once. False after Disconnect, and when `takes` is signed in as someone else.
    pub signed_in: bool,
}

/// The `takes` program next to the running app.
fn takes_exe() -> PathBuf {
    let name = format!("takes{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(&name))).unwrap_or_else(|| PathBuf::from(name))
}

/// The `claude` program: on the PATH (its own .exe, or npm's .cmd), or where its installer puts it (`~/.local/bin`).
fn find_claude() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd", "claude.bat"] } else { &["claude"] };
    let mut folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|h| !h.is_empty());
    folders.extend(home.map(|home| PathBuf::from(home).join(".local").join("bin")));
    folders.iter().flat_map(|folder| names.iter().map(move |name| folder.join(name))).find(|file| file.is_file())
}

/// What `takes` must be given by Claude Code to find this app and this sign-in when they are not the usual ones, as
/// `NAME=value`: the app's data folder when it was started with one of its own (`--data`, `TAKES_DATA`; `takes` looks
/// for the app's door there), and the two variables that move `takes`' own sign-in. An installed app has none, so its
/// line is the contract's. A test app (`tools/dev/try.mjs`) has all three: its Claude connection then reaches the test
/// app and leaves the person's own `takes` sign-in alone.
fn door_env(host: &Host) -> Vec<String> {
    let mut env = Vec::new();
    if host.has_own_data_dir() {
        let dir = host.data_dir();
        let dir = std::env::current_dir().map(|here| here.join(dir)).unwrap_or_else(|_| dir.to_path_buf());
        env.push(format!("TAKES_DATA={}", dir.display()));
    }
    for name in ["TAKES_CONFIG_DIR", "TAKES_KEYCHAIN_SERVICE"] {
        if let Some(value) = std::env::var(name).ok().filter(|v| !v.is_empty()) {
            env.push(format!("{name}={value}"));
        }
    }
    env
}

/// The line the contract gives (docs/v2/MCP.md), with `-e NAME=value` for each of `env`, and the one that undoes it.
fn lines(takes: &Path, env: &[String]) -> (String, String) {
    let settings: String = env.iter().map(|pair| format!(" -e \"{pair}\"")).collect();
    (
        format!("claude mcp add --scope user {MCP_NAME}{settings} -- \"{}\" mcp", takes.display()),
        format!("claude mcp remove --scope user {MCP_NAME}"),
    )
}

/// Whether `takes` is signed in as the app's own person on the app's own server, with an agent token it still holds.
fn takes_signed_in(host: &Host) -> bool {
    let (Ok((server, user, _)), Some(cfg)) = (host.account_remote(), takes_signin::load()) else { return false };
    cfg.server == server && cfg.user_id == user.id && cfg.agent_token.is_some() && matches!(takes_signin::get_secret(&cfg, "agent"), Ok(Some(_)))
}

/// What the button shows: the line it will run, the line that undoes it, whether both programs are there, and whether
/// `takes` is signed in as the app's person.
pub fn connect_line(host: &Host) -> ConnectLine {
    let takes = takes_exe();
    let (line, undo_line) = lines(&takes, &door_env(host));
    ConnectLine { line, undo_line, claude_found: find_claude().is_some(), takes_found: takes.is_file(), signed_in: takes_signed_in(host) }
}

/// Runs `claude mcp <args>` without a window and waits for it. `Ok(true)` when it ended well; `Err` when it could not
/// start or did not end in time (it is stopped then).
fn claude_mcp(claude: &Path, args: &[&OsStr]) -> Result<bool, ()> {
    let mut command = Command::new(claude);
    command.arg("mcp").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashes up
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| ())?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) if started.elapsed() < WAIT => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                return Err(());
            }
        }
    }
}

/// Signs the `takes` program in as the person who is signed in to the app, on the app's server: a new agent token is
/// made with the app's own sign-in (`POST /v1/agent-tokens`) and kept where `takes agent-token new` keeps it, so
/// `takes` acts with that person's rights and its work is marked as an agent's. What `takes` held before:
/// - the same person on the same server: their own `takes login` (if there is one) stays, and the agent token made on
///   this computer before is revoked (one agent token per computer, as `takes agent-token new` has it);
/// - someone else, or another server: signed out first, as `takes logout` does it.
/// The token itself goes from the server's answer into the keychain and nowhere else.
fn sign_takes_in(host: &Host) -> Result<(), String> {
    let (server, user, remote) = host.account_remote()?;
    let made = remote.new_agent_token(&takes_signin::agent_token_name()).map_err(|e| e.sentence())?;
    let field = |name: &str| made.get(name).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_string);
    let (Some(token), Some(id)) = (field("token"), field("id")) else { return Err(SERVER_TROUBLE.to_string()) };
    let new = TokenRef { id: id.clone(), short: field("short").unwrap_or_default() };
    let cfg = Config { server, user_id: user.id, email: user.email, name: user.name, role: user.role, agent_token: Some(new) };
    match takes_signin::load() {
        Some(old) if old.server == cfg.server && old.user_id == cfg.user_id => {
            if let Some(before) = old.agent_token.filter(|before| before.id != id) {
                let _ = remote.revoke_agent_token(&before.id);
            }
        }
        Some(_) => {
            takes_signin::sign_out();
        }
        None => {}
    }
    let kept = takes_signin::set_secret(&cfg, "agent", &token).and_then(|()| takes_signin::save(&cfg));
    if kept.is_err() {
        // nothing half done: a token this computer does not hold is taken back
        let _ = remote.revoke_agent_token(&id);
        takes_signin::delete_secret(&cfg, "agent");
        return Err(NOT_SAVED.to_string());
    }
    Ok(())
}

/// The button: `takes` is signed in as the app's person first (when the server cannot be reached nothing is changed in
/// Claude Code either), then the line runs: an older connection of the same name is taken out (so the path is this
/// app's own) and ours is added for the Windows user (`--scope user`: every folder Claude Code is opened in). Answers
/// one sentence. A person whose `claude` program is not found is signed in all the same: they run the line themselves,
/// and Claude's tools then answer at once.
pub fn connect(host: &Host) -> Result<String, String> {
    let takes = takes_exe();
    if !takes.is_file() {
        return Err(NO_TAKES.to_string());
    }
    sign_takes_in(host)?;
    let claude = find_claude().ok_or_else(|| NO_CLAUDE.to_string())?;
    let word = OsStr::new;
    let _ = claude_mcp(&claude, &[word("remove"), word("--scope"), word("user"), word(MCP_NAME)]);
    // the same line as `lines` shows: the name first, then a `-e` for each setting, then the program
    let env = door_env(host);
    let mut add = vec![word("add"), word("--scope"), word("user"), word(MCP_NAME)];
    for pair in &env {
        add.extend([word("-e"), word(pair)]);
    }
    add.extend([word("--"), takes.as_os_str(), word("mcp")]);
    match claude_mcp(&claude, &add) {
        Ok(true) => Ok(CONNECTED.to_string()),
        _ => Err(NOT_DONE.to_string()),
    }
}

/// The tools Claude has in this app, for the Docs page: `{tools: [{name, title, about, for, risk, input}]}`, as the
/// `takes` program beside the app prints them from the one table its door is made from (`takes mcp --print-tools
/// --json`), so the page cannot drift from the door. An editor's app gets only the tools for everyone: the managers'
/// tools never reach an editor's web view.
pub fn tools(host: &Host) -> Result<Value, String> {
    let takes = takes_exe();
    if !takes.is_file() {
        return Err(NO_TAKES.to_string());
    }
    let mut command = Command::new(&takes);
    command.args(["mcp", "--print-tools", "--json"]).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashes up
        command.creation_flags(0x0800_0000);
    }
    let printed = command.output().map_err(|_| NO_TOOLS.to_string())?;
    let mut answer: Value = serde_json::from_slice(&printed.stdout).map_err(|_| NO_TOOLS.to_string())?;
    let manager = matches!(host.auth_state().user.as_ref().map(|u| u.role.as_str()), Some("manager" | "admin"));
    if let (false, Some(tools)) = (manager, answer.get_mut("tools").and_then(Value::as_array_mut)) {
        tools.retain(|tool| tool.get("for").and_then(Value::as_str) == Some("everyone"));
    }
    Ok(answer)
}

/// Signs `takes` out (its agent token is revoked on the server; a server that cannot be reached does not stop it) and
/// takes the connection out of Claude Code again. One that is not there is fine.
pub fn disconnect() -> Result<String, String> {
    takes_signin::sign_out();
    let claude = find_claude().ok_or_else(|| NO_CLAUDE_UNDO.to_string())?;
    let word = OsStr::new;
    claude_mcp(&claude, &[word("remove"), word("--scope"), word("user"), word(MCP_NAME)]).map_err(|()| NOT_UNDONE.to_string())?;
    Ok(DISCONNECTED.to_string())
}
