//! The manager's screens: the team's people with their spend, open invites, and the provider keys (`/v1/admin/...`,
//! managers and admins only), plus what an invite link says about itself before anyone signs in (`GET
//! /v1/invites/{token}`). The types match the server's JSON field for field: money is US dollars (rounded to cents by
//! the server), times are Unix milliseconds. A provider key's text goes to the server once and is never part of a
//! `Debug` output, an error sentence or anything the app keeps.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::host::Host;
use crate::remote::{check_server_url, parse_invite_link, RemoteError};

/// What an editor (or anyone not a manager or an admin) gets from every manager call; nothing is sent.
pub const MANAGERS_ONLY: &str = "Only managers can do this.";
const NO_LABEL: &str = "Give the key a label.";
const NO_KEY: &str = "Paste the key.";
const NO_RATE: &str = "Enter the dollars per credit, for example 0.005.";
/// What a key's text becomes wherever it would show.
const HIDDEN: &str = "••••";

/// Spend in dollars: today, this week (Monday start), this month and all time, in the server's budget time zone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spend {
    pub spent_today_usd: f64,
    pub spent_week_usd: f64,
    pub spent_month_usd: f64,
    pub spent_total_usd: f64,
}

/// One person of the team (`GET /v1/admin/people`, `PATCH /v1/admin/people/{id}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub email: String,
    /// "editor", "manager" or "admin"
    pub role: String,
    pub disabled: bool,
    /// None: the team default key.
    pub key_id: Option<String>,
    pub key_label: Option<String>,
    pub spent_today_usd: f64,
    pub spent_week_usd: f64,
    pub spent_month_usd: f64,
    pub spent_total_usd: f64,
    pub videos_today: i64,
    pub videos_total: i64,
    /// The newest of the person's videos (Unix ms); None when they made none.
    pub last_active_at: Option<i64>,
    /// How the person signs in: "google", "password" or "google_or_password". None from an older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signs_in_with: Option<String>,
    /// The person's reset link that can still be used, if a manager made one (never the link itself).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_link: Option<OpenReset>,
}

/// A reset link nobody has used yet: when it was made and when it stops working (Unix ms).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenReset {
    pub id: String,
    pub created_at: i64,
    pub expires_at: i64,
}

/// An invite nobody has used yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenInvite {
    pub id: String,
    /// The name the manager typed; None for an invite made without one.
    pub name: Option<String>,
    pub email: String,
    pub role: String,
    pub created_at: i64,
    pub expires_at: i64,
    /// The newest Google address someone tried to join with and was refused for, because it is not the invite's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_google: Option<String>,
}

/// `GET /v1/admin/people`: people sorted by name, open invites newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct People {
    pub team: Spend,
    pub people: Vec<Person>,
    pub invites: Vec<OpenInvite>,
}

/// `PATCH /v1/admin/people/{id}`: only the fields that are set are sent. `key_id: Some(None)` is sent as `null` (the
/// team default); `None` leaves the key as it is. Read from the web view the same way: `null` and a missing field differ.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PersonPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub key_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// A field that is there (a value or `null`) is `Some`; a missing one stays `None` (`serde(default)`).
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

/// `POST /v1/admin/invites`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewInvite {
    pub name: String,
    pub email: String,
    pub role: String,
}

/// The server's answer to an invite: the links, and `message`, a short text to paste into Slack.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct InviteMade {
    pub id: String,
    pub invite_url: String,
    pub download_url: String,
    pub expires_at: i64,
    pub message: String,
}

/// The link and the message carry the invite's token: they are for the person, never for a log.
impl fmt::Debug for InviteMade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InviteMade").field("id", &self.id).field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

/// One provider key, as managers see it: never the key itself, only its last four characters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub id: String,
    /// "revana" or "kie"
    pub provider: String,
    pub label: String,
    pub key_last4: String,
    pub enabled: bool,
    pub is_default: bool,
    /// People put on this key (not those on the team default).
    pub people: i64,
    pub in_flight: i64,
    /// The last problem, such as "key refused"; None when it works.
    pub last_fault: Option<String>,
    /// The last balance the server read and when (Unix ms); None until one was read.
    pub balance_usd: Option<f64>,
    pub balance_at: Option<i64>,
    pub spent_today_usd: f64,
    pub spent_week_usd: f64,
    pub spent_month_usd: f64,
    pub spent_total_usd: f64,
}

/// The key guard as the team server sees it (every laptop's requests to an API go through it; no laptop has a key).
/// `problem` is one plain sentence a manager reads while takes wait for it: it is not set up, or laptops cannot get
/// a request through it. `None`: nothing is known to be wrong. `since`: Unix seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardState {
    pub set_up: bool,
    #[serde(default)]
    pub problem: Option<String>,
    #[serde(default)]
    pub since: Option<i64>,
}

/// `GET /v1/admin/keys`: the default key first, then by label; `providers` are the ones a key can be added for;
/// `guard` is the key guard as it stands (`None` from a server that does not say).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keys {
    pub keys: Vec<Key>,
    pub providers: Vec<String>,
    /// The APIs that had a key once and have none switched on now: nothing can be made with them.
    #[serde(default)]
    pub without_key: Vec<String>,
    #[serde(default)]
    pub guard: Option<GuardState>,
    /// The team's Google Flow option (`None` from a server that does not say).
    #[serde(default)]
    pub flow: Option<FlowOption>,
}

/// The team's Google Flow option: a way of making that has no key. `exists`: it was switched on at least once;
/// `enabled`: it is on; `models`: how many models are set to be made with Google Flow; `in_hand`: its takes that are
/// not finished.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowOption {
    #[serde(default)]
    pub exists: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub models: i64,
    #[serde(default)]
    pub in_hand: i64,
}

/// `POST /v1/admin/keys`. `usd_per_credit` goes only for Kie (dollars paid divided by credits received).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct NewKey {
    pub provider: String,
    pub label: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd_per_credit: Option<f64>,
}

impl fmt::Debug for NewKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewKey")
            .field("provider", &self.provider)
            .field("label", &self.label)
            .field("key", &HIDDEN)
            .field("usd_per_credit", &self.usd_per_credit)
            .finish()
    }
}

/// `POST /v1/admin/keys/{id}/key`: the new text of a key.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyText {
    pub key: String,
}

impl fmt::Debug for KeyText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyText").field("key", &HIDDEN).finish()
    }
}

/// `PATCH /v1/admin/keys/{id}`: only the fields that are set are sent; `default: true` makes it the team default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeyPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(rename = "default", default, skip_serializing_if = "Option::is_none")]
    pub make_default: Option<bool>,
}

/// `GET /v1/invites/{token}` (no sign-in): who the invite is for. `name` is None for an invite made without one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InviteInfo {
    pub name: Option<String>,
    pub email: String,
    pub role: String,
    #[serde(default)]
    pub server_name: Option<String>,
}

/// What the join screen learns from a pasted invite link.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InviteLookup {
    /// The invite; with a name the screen greets the person and asks only for a password.
    Found { invite: InviteInfo },
    /// The link does not work: the server's sentence, or the app's own ("That is not an invite link.").
    Refused { message: String },
    /// No answer about it (no connection, server trouble, a server too old to say): the screen asks for the name.
    Unknown,
}

/// The server's sentence, with the key's text replaced wherever it shows (the server never repeats a key; this makes
/// sure the app never shows one either).
fn without_key(e: RemoteError, key: &str) -> String {
    let said = e.sentence();
    if key.chars().count() >= 4 && said.contains(key) {
        said.replace(key, HIDDEN)
    } else {
        said
    }
}

/// The key as it was pasted, without the spaces and line ends around it; refused when nothing is left.
fn pasted_key(key: &str) -> Result<&str, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err(NO_KEY.to_string());
    }
    Ok(key)
}

/// The manager's calls. Each asks the server of the open account, and only when its person is a manager or an admin
/// (anyone else gets `MANAGERS_ONLY` and nothing is sent); the server checks the role again (403). Errors are the
/// server's own sentences, or the app's plain ones when there is no answer.
impl Host {
    pub fn people(&self) -> Result<People, String> {
        self.manager_remote()?.people().map_err(|e| e.sentence())
    }

    pub fn patch_person(&self, id: &str, patch: &PersonPatch) -> Result<Person, String> {
        self.manager_remote()?.patch_person(id, patch).map_err(|e| e.sentence())
    }

    /// The name is kept as typed (trimmed): the person's account gets it, so it should match the name in Slack.
    pub fn invite_person(&self, name: &str, email: &str, role: &str) -> Result<InviteMade, String> {
        let remote = self.manager_remote()?;
        let body = NewInvite { name: name.trim().to_string(), email: email.trim().to_string(), role: role.trim().to_string() };
        remote.invite(&body).map_err(|e| e.sentence())
    }

    pub fn cancel_invite(&self, id: &str) -> Result<(), String> {
        self.manager_remote()?.cancel_invite(id).map_err(|e| e.sentence())
    }

    pub fn keys(&self) -> Result<Keys, String> {
        self.manager_remote()?.keys().map_err(|e| e.sentence())
    }

    /// Sends the key once (trimmed) and keeps nothing of it. Kie needs the dollars per credit (a positive number);
    /// Revana's is not sent.
    pub fn add_key(&self, provider: &str, label: &str, key: &str, usd_per_credit: Option<f64>) -> Result<Key, String> {
        let remote = self.manager_remote()?;
        let label = label.trim();
        if label.is_empty() {
            return Err(NO_LABEL.to_string());
        }
        let key = pasted_key(key)?;
        let usd_per_credit = match provider {
            "kie" => Some(usd_per_credit.filter(|r| r.is_finite() && *r > 0.0).ok_or_else(|| NO_RATE.to_string())?),
            _ => None,
        };
        let body = NewKey { provider: provider.to_string(), label: label.to_string(), key: key.to_string(), usd_per_credit };
        let added = remote.add_key(&body).map_err(|e| without_key(e, key))?;
        // a first key is what makes a model available: the Make form shows it at once
        self.models_changed();
        Ok(added)
    }

    /// The key's new text, used by the server at once.
    pub fn replace_key(&self, id: &str, key: &str) -> Result<Key, String> {
        let remote = self.manager_remote()?;
        let key = pasted_key(key)?;
        remote.rotate_key(id, &KeyText { key: key.to_string() }).map_err(|e| without_key(e, key))
    }

    pub fn patch_key(&self, id: &str, patch: &KeyPatch) -> Result<Key, String> {
        let key = self.manager_remote()?.patch_key(id, patch).map_err(|e| e.sentence())?;
        // a key switched off or on changes which models have a key
        self.models_changed();
        Ok(key)
    }

    /// Removes the key for good: the server erases its secret and shows it nowhere any more; costs and history stay.
    pub fn remove_key(&self, id: &str) -> Result<(), String> {
        self.manager_remote()?.remove_key(id).map_err(|e| e.sentence())?;
        // a key that left changes which models have a key
        self.models_changed();
        Ok(())
    }

    /// The key with a balance read now (a provider that fails: the server's sentence, the key unchanged).
    pub fn refresh_balance(&self, id: &str) -> Result<Key, String> {
        self.manager_remote()?.refresh_balance(id).map_err(|e| e.sentence())
    }

    /// Who a pasted invite link is for, asked of its server without a session. Only a link the server says does not
    /// work (404 `invite_not_found`) is refused with its sentence; no answer leaves the join screen as it was.
    pub fn invite_info(&self, link: &str) -> InviteLookup {
        let refused = |message: String| InviteLookup::Refused { message };
        let gate = match self.sign_in_gate() {
            Ok(g) => g,
            Err(e) => return refused(e),
        };
        let (origin, token) = match parse_invite_link(link).and_then(|(o, t)| Ok((check_server_url(&o)?, t))) {
            Ok(v) => v,
            Err(e) => return refused(e),
        };
        match gate.invite_info(&origin, &token) {
            Ok(mut invite) => {
                invite.name = invite.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
                InviteLookup::Found { invite }
            }
            Err(RemoteError::Api { code, message, .. }) if code == "invite_not_found" || code == "invite_invalid" => refused(message),
            Err(_) => InviteLookup::Unknown,
        }
    }
}
