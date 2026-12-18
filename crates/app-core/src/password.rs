//! A forgotten password, and a password for a person who has none (they joined with Google). A manager makes a reset
//! link for a person and can take it back (`/v1/admin/...`, managers and the owner); the sign-in screen asks who a
//! pasted reset link is for and sets the new password with it, which signs the person in (`/v1/reset-links/...`, no
//! session); and a signed-in person sets or changes their own password in Settings (`/v1/me/password`).
//!
//! A reset link carries a secret that sets a password, and a password is one: neither is part of a `Debug` output, an
//! error sentence or anything the app keeps.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::host::{device_name, AuthState, Host};
use crate::remote::{check_server_url, parse_reset_link, RemoteError};

/// Who a reset link was made for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResetPerson {
    pub id: String,
    pub name: String,
    pub email: String,
}

/// The server's answer to a new reset link (`POST /v1/admin/people/{id}/reset-link`): the link, and `message`, a short
/// text to send to the person.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ResetMade {
    pub id: String,
    pub reset_url: String,
    pub expires_at: i64,
    pub message: String,
    pub person: ResetPerson,
}

/// The link and the message carry the link's secret: they are for the person, never for a log.
impl fmt::Debug for ResetMade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResetMade").field("id", &self.id).field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// `GET /v1/reset-links/{token}` (no sign-in): whose password the link sets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResetInfo {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub server_name: Option<String>,
}

/// What the sign-in screen learns from a pasted reset link.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResetLookup {
    /// The link works: the screen says whose password it sets.
    Found { reset: ResetInfo },
    /// The link does not work: the server's sentence, or the app's own ("That is not a reset link.").
    Refused { message: String },
    /// No answer about it (no connection, server trouble): the screen says nothing until the form is sent.
    Unknown,
}

/// `POST /v1/reset-links/use`.
#[derive(Clone, Serialize)]
pub struct UseReset {
    pub token: String,
    pub password: String,
    pub device: String,
}

/// `PUT /v1/me/password`: `current` only from a person who has a password.
#[derive(Clone, Serialize)]
pub struct MyPassword {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    pub password: String,
}

/// What the server says of the signed-in person's password: whether there is one, and after a change how many of the
/// person's sign-ins on other computers it ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordState {
    pub has_password: bool,
    #[serde(default)]
    pub sessions_ended: i64,
}

impl Host {
    /// Makes a reset link for the person `person` (their id). Managers and the owner only (anyone else gets
    /// `MANAGERS_ONLY` and nothing is sent); the server says who may make one for whom.
    pub fn reset_link(&self, person: &str) -> Result<ResetMade, String> {
        self.manager_remote()?.make_reset_link(person).map_err(|e| e.sentence())
    }

    /// Takes a reset link back: it stops working.
    pub fn cancel_reset_link(&self, id: &str) -> Result<(), String> {
        self.manager_remote()?.cancel_reset_link(id).map_err(|e| e.sentence())
    }

    /// Whose password a pasted reset link sets, asked of its server without a session. Only a link the server says does
    /// not work is refused with its sentence; no answer leaves the screen as it was.
    pub fn reset_info(&self, link: &str) -> ResetLookup {
        let refused = |message: String| ResetLookup::Refused { message };
        let gate = match self.sign_in_gate() {
            Ok(g) => g,
            Err(e) => return refused(e),
        };
        let (origin, token) = match parse_reset_link(link).and_then(|(o, t)| Ok((check_server_url(&o)?, t))) {
            Ok(v) => v,
            Err(e) => return refused(e),
        };
        match gate.reset_info(&origin, &token) {
            Ok(reset) => ResetLookup::Found { reset },
            Err(RemoteError::Api { code, message, .. }) if code == "reset_not_found" || code == "reset_invalid" => refused(message),
            Err(_) => ResetLookup::Unknown,
        }
    }

    /// Sets the new password with the reset link and opens the person's account, as a sign-in does. The error is the one
    /// sentence to show.
    pub fn use_reset_link(&self, link: &str, password: &str) -> Result<AuthState, String> {
        let gate = self.sign_in_gate()?;
        let (origin, token) = parse_reset_link(link)?;
        let origin = check_server_url(&origin)?;
        let body = UseReset { token, password: password.to_string(), device: device_name() };
        let session = gate.use_reset(&origin, &body).map_err(|e| e.sentence())?;
        self.start_session(&origin, session)
    }

    /// Whether the signed-in person has a password.
    pub fn my_password(&self) -> Result<PasswordState, String> {
        let (_, _, remote) = self.account_remote()?;
        remote.my_password().map_err(|e| e.sentence())
    }

    /// Sets the signed-in person's first password, or changes the one they have (`current` is then asked for).
    pub fn set_my_password(&self, current: Option<&str>, password: &str) -> Result<PasswordState, String> {
        let (_, _, remote) = self.account_remote()?;
        let body = MyPassword { current: current.filter(|c| !c.is_empty()).map(str::to_string), password: password.to_string() };
        remote.set_my_password(&body).map_err(|e| e.sentence())
    }
}
