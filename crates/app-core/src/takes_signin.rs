//! Where the `takes` command line keeps who it is: the server address, the person and the agent token's id in a small
//! settings file (no secret in it), and the tokens themselves in the OS keychain under the service name `takes-cli`
//! (apart from the app's entries). `takes` reads and writes its sign-in through this module (`crates/cli/src/creds.rs`),
//! and so does the app's Connect Claude button (`claude.rs`), so both always mean the same file and the same keychain
//! entries. `TAKES_CONFIG_DIR` names another settings folder and `TAKES_KEYCHAIN_SERVICE` another keychain service, for
//! both alike. Nothing here ever prints a token.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::keychain::{Keychain, OsKeychain};
use crate::remote::{HttpRemote, Remote};

/// The keychain service of the command line's tokens.
pub const SERVICE: &str = "takes-cli";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TokenRef {
    pub id: String,
    pub short: String,
}

/// The settings file: who this computer's command line is. Never a token.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    pub server: String,
    pub user_id: String,
    pub email: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    /// The agent token stored in the keychain for this account, if one was made here.
    #[serde(default)]
    pub agent_token: Option<TokenRef>,
}

fn config_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("TAKES_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("takes-cli")).ok_or_else(|| "Cannot find a settings folder. Set TAKES_CONFIG_DIR to a folder.".to_string())
}

fn config_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join("config.json"))
}

pub fn load() -> Option<Config> {
    let text = std::fs::read_to_string(config_path().ok()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save(cfg: &Config) -> Result<(), String> {
    let path = config_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot write the settings folder {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

pub fn clear() {
    if let Ok(path) = config_path() {
        let _ = std::fs::remove_file(path);
    }
}

/// `SERVICE`, or the service named by `TAKES_KEYCHAIN_SERVICE` (the tests use a name of their own, so they never touch
/// the real entries).
fn service() -> String {
    std::env::var("TAKES_KEYCHAIN_SERVICE").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| SERVICE.to_string())
}

fn keychain() -> OsKeychain {
    OsKeychain::new(&service())
}

fn account(cfg: &Config, kind: &str) -> String {
    format!("{}|{}|{kind}", cfg.server, cfg.user_id)
}

/// `kind` is `session` (the person's own sign-in) or `agent` (the agent token).
pub fn set_secret(cfg: &Config, kind: &str, secret: &str) -> Result<(), String> {
    keychain().set(&account(cfg, kind), secret).map_err(|e| format!("Cannot write to the keychain: {e}"))
}

pub fn get_secret(cfg: &Config, kind: &str) -> Result<Option<String>, String> {
    keychain().get(&account(cfg, kind)).map_err(|e| format!("Cannot read the keychain: {e}"))
}

pub fn delete_secret(cfg: &Config, kind: &str) {
    let _ = keychain().delete(&account(cfg, kind));
}

/// What `takes logout` does, and the app's Disconnect: this computer's agent token is revoked and its own sign-in ended
/// on the server (`DELETE /v1/sessions/current` ends a sign-in, and revokes an agent token used to call it), then both
/// are forgotten here together with the settings file. A server that cannot be reached does not stop it: the answer
/// names what the server could not be told about (`agent`, `session`), so the caller can say so.
pub fn sign_out() -> Vec<&'static str> {
    let Some(cfg) = load() else { return Vec::new() };
    let mut unreached = Vec::new();
    for kind in ["agent", "session"] {
        if let Ok(Some(token)) = get_secret(&cfg, kind) {
            // a token the server no longer knows (401) counts as signed out
            if HttpRemote::new(&cfg.server, &token).sign_out().is_err() {
                unreached.push(kind);
            }
        }
        delete_secret(&cfg, kind);
    }
    clear();
    unreached
}

/// "takes-cli on <computer>": the device name of a sign-in.
pub fn device() -> String {
    let host = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default();
    let host: String = host.chars().filter(|c| !c.is_control()).take(60).collect();
    if host.is_empty() {
        "takes-cli".to_string()
    } else {
        format!("takes-cli on {host}")
    }
}

/// "claude-code <computer>": the name of this computer's agent token in the person's list of tokens.
pub fn agent_token_name() -> String {
    format!("claude-code {}", device().trim_start_matches("takes-cli on "))
}
