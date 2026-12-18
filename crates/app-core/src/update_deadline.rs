//! The update deadline: "everyone must be on version X or newer by a moment". Every signed-in app reads it
//! (`GET /v1/app/deadline`) to show "Update by ..." and to count down; the owner sets, changes and clears it
//! (`/v1/manage/update-deadline`; a manager may read it, anyone else gets `MANAGERS_ONLY` and nothing is sent). The
//! answers are passed on to the web view as the server wrote them (their shape is in `app/src/lib/updates.ts`).

use serde_json::{json, Value};

use crate::host::Host;

impl Host {
    /// `{newest, min_version, deadline, now}`: the newest version the server offers, the deadline that holds (null
    /// when none) and the server's clock, in Unix milliseconds.
    pub fn update_deadline(&self) -> Result<Value, String> {
        let (_, _, remote) = self.account_remote()?;
        remote.update_deadline().map_err(|e| e.sentence())
    }

    /// The same with `set_by` and `set_at`, for the owner's part of Settings.
    pub fn manage_update_deadline(&self) -> Result<Value, String> {
        self.manager_remote()?.manage_update_deadline("GET", None).map_err(|e| e.sentence())
    }

    /// Sets or changes the deadline: `version` (the newest the server offers when none) by `deadline` (Unix
    /// milliseconds). The server refuses anyone but the owner with its own sentence.
    pub fn set_update_deadline(&self, version: Option<&str>, deadline: i64) -> Result<Value, String> {
        let body = json!({"version": version, "deadline": deadline});
        self.manager_remote()?.manage_update_deadline("PUT", Some(&body)).map_err(|e| e.sentence())
    }

    /// Clears the deadline: no version is refused any more.
    pub fn clear_update_deadline(&self) -> Result<Value, String> {
        self.manager_remote()?.manage_update_deadline("DELETE", None).map_err(|e| e.sentence())
    }
}
