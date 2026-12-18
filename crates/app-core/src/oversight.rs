//! What managers see of everyone's work (`/v1/manage/projects` and `/v1/manage/history`, managers and admins only)
//! and of what it cost (`/v1/admin/cost`), and an editor's Remove, which only hides: the server marks the video
//! removed and keeps it, and this computer keeps its own row out of the gallery, under "Removed by me", from where
//! "Put back in my gallery" takes it back. The managers' answers are passed on to the web view as the server wrote
//! them (their shape is in `app/src/lib/oversight.ts` and `app/src/lib/spend.ts`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::Core;
use crate::host::{Event, Host};
use crate::sim::Change;

const NO_VIDEO: &str = "That video does not exist.";
const NOT_ON_SERVER: &str = "This video has not reached the server yet. Try again in a moment.";
const NEEDS_SERVER: &str = "A video can only be removed while you are signed in to the team server.";
const NEEDS_SERVER_BACK: &str = "An item can only be put back while you are signed in to the team server.";

/// The filters of `GET /v1/manage/projects`; a field left out does not filter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectsQuery {
    /// The person who made the project: their id or email.
    #[serde(default)]
    pub owner: Option<String>,
    /// Words in the project's name.
    #[serde(default)]
    pub q: Option<String>,
}

/// The filters of `GET /v1/manage/history`; a field left out does not filter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HistoryQuery {
    /// A project's id or short id.
    #[serde(default)]
    pub project: Option<String>,
    /// A person's id or email.
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// queued, running, active, done, failed or cancelled; a comma list is fine.
    #[serde(default)]
    pub state: Option<String>,
    /// `true`: only removed videos; `false`: none of them; left out: both.
    #[serde(default)]
    pub removed: Option<bool>,
    /// Words in the prompt.
    #[serde(default)]
    pub q: Option<String>,
    /// `true`: only takes whose laptop went silent (a manager may give up on them); `false`: none of them.
    #[serde(default)]
    pub stuck: Option<bool>,
    /// The `next` of the page before.
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

/// What `GET /v1/admin/cost` is asked; a field left out takes the server's own choice (by person, the last 7 days).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpendQuery {
    /// What the spend is grouped by: `user`, `project`, `model`, `provider` or `actor` (a person or an AI agent).
    #[serde(default)]
    pub by: Option<String>,
    /// From when: `today`, `month`, a number of hours, days or weeks (`24h`, `7d`, `4w`), or a date (`2026-11-01`).
    #[serde(default)]
    pub since: Option<String>,
}

/// The filters that are set, as the pairs of the address' query.
fn pairs(fields: Vec<(&str, Option<String>)>) -> Vec<(String, String)> {
    fields
        .into_iter()
        .filter_map(|(name, value)| value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).map(|v| (name.to_string(), v)))
        .collect()
}

impl Host {
    /// `{total, projects: [{id, short, name, owner, members, created_at, counts, last_at, covers}]}`, newest first.
    pub fn manage_projects(&self, query: &ProjectsQuery) -> Result<Value, String> {
        let query = pairs(vec![("owner", query.owner.clone()), ("q", query.q.clone())]);
        self.manager_remote()?.manage_projects(&query).map_err(|e| e.sentence())
    }

    /// `{total, rows: [...], next}`: one page of everyone's generations, newest first; `next` goes back as `before`.
    pub fn manage_history(&self, query: &HistoryQuery) -> Result<Value, String> {
        let q = query.clone();
        let query = pairs(vec![
            ("project", q.project),
            ("user", q.user),
            ("model", q.model),
            ("state", q.state),
            ("removed", q.removed.map(|r| r.to_string())),
            ("q", q.q),
            ("stuck", q.stuck.map(|s| s.to_string())),
            ("before", q.before),
            ("limit", q.limit.map(|l| l.to_string())),
        ]);
        self.manager_remote()?.manage_history(&query).map_err(|e| e.sentence())
    }

    /// `{by, since_at, rows: [{key, name, videos, spent_usd}], total_usd, videos, held_usd}`: what the providers
    /// charged since a moment, grouped, the largest first. Only what was made through the app is in it.
    pub fn manage_spend(&self, query: &SpendQuery) -> Result<Value, String> {
        let query = pairs(vec![("by", query.by.clone()), ("since", query.since.clone())]);
        self.manager_remote()?.manage_spend(&query).map_err(|e| e.sentence())
    }

    /// A manager gives up on a take whose laptop went silent (the server's id of the take, as the history gives
    /// it): `{id, short, state: "failed", released}`. The server marks it failed, releases the money held for it
    /// (`released` is false when the API had already made it and was paid), and the laptop is told to drop it when it
    /// comes back. Only a manager or the owner; anyone else gets `MANAGERS_ONLY` and nothing is sent.
    pub fn manage_give_up(&self, id: &str) -> Result<Value, String> {
        self.manager_remote()?.give_up_generation(id.trim()).map_err(|e| e.sentence())
    }

    /// The editor's Remove of their own video (its local id): `Core::remove`, then the web view is told to read the
    /// video's project again.
    pub fn remove_generation(&self, id: i64) -> Result<(), String> {
        let project_id = self.core()?.remove(id)?;
        self.emit(Event::Gens(Change { project_id, ids: Vec::new(), resync: true }));
        self.emit(Event::Projects);
        Ok(())
    }

    /// "Put back in my gallery" for a video the editor removed (its local id): `Core::restore`, then the web view is
    /// told to read the video's project again (and the project cards: their counts and covers).
    pub fn restore_generation(&self, id: i64) -> Result<(), String> {
        let project_id = self.core()?.restore(id)?;
        self.emit(Event::Gens(Change { project_id, ids: Vec::new(), resync: true }));
        self.emit(Event::Projects);
        Ok(())
    }
}

impl Core {
    /// Removes a video from the editor's own lists. The server marks it removed (it keeps the record, and managers
    /// still see it); then the row is hidden on this computer. Nothing is deleted, here or there, and a video that is
    /// still being made is made all the same. Returns the project the video is in. Only with a server, and only for a
    /// video the server has.
    pub fn remove(&self, id: i64) -> Result<i64, String> {
        let remote = self.remote.as_ref().ok_or_else(|| NEEDS_SERVER.to_string())?;
        let server_id: Option<String> = self
            .db
            .read(|db| Ok(db.conn().prepare_cached("SELECT server_id FROM generations WHERE id = ?1")?.query_row([id], |r| r.get(0))?))
            .map_err(|_| NO_VIDEO.to_string())?;
        let server_id = server_id.ok_or_else(|| NOT_ON_SERVER.to_string())?;
        let seq = remote.remove_generation(&server_id).map_err(|e| e.sentence())?;
        self.db.write(|db| db.set_removed(id, true, seq)).map_err(|e| e.to_string())?.ok_or_else(|| NO_VIDEO.to_string())
    }

    /// Puts a video the editor removed back into their gallery: the server clears its mark (and tells every other
    /// app: the editor's other computers and the other members of a shared project), then the row is an ordinary
    /// one on this computer again. Returns the project the video is in. Only with a server.
    pub fn restore(&self, id: i64) -> Result<i64, String> {
        let remote = self.remote.as_ref().ok_or_else(|| NEEDS_SERVER_BACK.to_string())?;
        let server_id: Option<String> = self
            .db
            .read(|db| Ok(db.conn().prepare_cached("SELECT server_id FROM generations WHERE id = ?1")?.query_row([id], |r| r.get(0))?))
            .map_err(|_| NO_VIDEO.to_string())?;
        let server_id = server_id.ok_or_else(|| NOT_ON_SERVER.to_string())?;
        let seq = remote.restore_generation(&server_id).map_err(|e| e.sentence())?;
        self.db.write(|db| db.set_removed(id, false, seq)).map_err(|e| e.to_string())?.ok_or_else(|| NO_VIDEO.to_string())
    }
}
