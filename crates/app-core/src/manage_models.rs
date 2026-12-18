//! The manager's Models page (`/v1/manage/models`, managers and admins only): every model with its switch, the
//! managers' limit on its settings and the keys that serve it; switching a model, limiting it, and setting its list of
//! keys. What goes to the server is typed here; its answers are passed on to the web view as the server wrote them
//! (their shape is in `app/src/lib/manageModels.ts`). Anyone who is not a manager or an admin gets `MANAGERS_ONLY`
//! and nothing is sent.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::host::Host;

/// `PATCH /v1/manage/models/{id}`: only the fields that are set are sent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The whole limit: `{"<setting id>": [allowed values]}`. A setting left out allows everything; `{}` lifts every
    /// limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Where the model is made: `flow` (Google Flow, on each maker's laptop) or `api` (its API).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_with: Option<String>,
}

/// One entry of a model's list of keys; the list's order is the order of the keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteEntry {
    pub account_id: String,
    pub enabled: bool,
}

impl Host {
    /// `{models: [{id, label, kind, enabled, allowed, manifest, routes}]}`.
    pub fn manage_models(&self) -> Result<Value, String> {
        self.manager_remote()?.manage_models().map_err(|e| e.sentence())
    }

    /// The model as changed.
    pub fn patch_model(&self, id: &str, patch: &ModelPatch) -> Result<Value, String> {
        let model = self.manager_remote()?.patch_model(id, patch).map_err(|e| e.sentence())?;
        self.models_changed();
        Ok(model)
    }

    /// Reads the providers' own lists of models again (the server does it, with the keys it holds; nothing is made):
    /// `{refresh: {at, ok, summary}}`.
    pub fn refresh_models(&self) -> Result<Value, String> {
        let answer = self.manager_remote()?.refresh_models().map_err(|e| e.sentence())?;
        self.models_changed();
        Ok(answer)
    }

    /// Switches several models on or off at once: `{changed: [id], skipped: [{id, why}]}`.
    pub fn switch_models(&self, ids: &[String], enabled: bool) -> Result<Value, String> {
        let answer = self.manager_remote()?.switch_models(ids, enabled).map_err(|e| e.sentence())?;
        self.models_changed();
        Ok(answer)
    }

    /// The managers' switch for all: `flow` true sets Omni 1.1 Flash and the Nano Banana models to be made with Google
    /// Flow, false sets them back to their API. `{changed: [id], flow_on}`.
    pub fn made_with_all(&self, flow: bool) -> Result<Value, String> {
        let answer = self.manager_remote()?.made_with_all(flow).map_err(|e| e.sentence())?;
        self.models_changed();
        Ok(answer)
    }

    /// Switches the team's Google Flow option on or off: `{exists, enabled, models, in_hand}`.
    pub fn flow_switch(&self, enabled: bool) -> Result<Value, String> {
        let answer = self.manager_remote()?.flow_switch(enabled).map_err(|e| e.sentence())?;
        self.models_changed();
        Ok(answer)
    }

    /// The manager has looked at the list: what arrived before now is no longer new to them. `{seen_at}`.
    pub fn models_seen(&self) -> Result<Value, String> {
        self.manager_remote()?.models_seen().map_err(|e| e.sentence())
    }

    /// The model with its new list of keys. A key the list no longer names stays in the list, switched off.
    pub fn set_routes(&self, id: &str, routes: &[RouteEntry]) -> Result<Value, String> {
        let model = self.manager_remote()?.set_routes(id, routes).map_err(|e| e.sentence())?;
        self.models_changed();
        Ok(model)
    }
}
