//! Sharing a project with another person of the team (`/v1/projects/{id}/members` and `/v1/team` on the server).
//! Sharing adds the person to the project; it never makes a copy. The server decides who may share (the project's
//! maker, a manager or an admin) and answers with a sentence when someone may not. The answers are passed on to the
//! web view as the server wrote them (their shape is in `app/src/lib/sharing.ts`).

use serde_json::{json, Value};

use crate::host::Host;

const NO_PROJECT: &str = "That project does not exist.";
const NOT_ON_SERVER: &str = "This project has not reached the server yet. Try again in a moment.";
const NEEDS_SERVER: &str = "A project can only be shared while you are signed in to the team server.";

impl Host {
    /// The open account's server and the server's id of the local project `id`.
    fn shared_project(&self, id: i64) -> Result<(std::sync::Arc<dyn crate::remote::Remote>, String), String> {
        let core = self.core()?;
        let remote = core.remote.clone().ok_or_else(|| NEEDS_SERVER.to_string())?;
        let server_id: Option<String> = core
            .db
            .read(|db| Ok(db.conn().prepare_cached("SELECT server_id FROM projects WHERE id = ?1 AND gone = 0")?.query_row([id], |r| r.get(0))?))
            .map_err(|_| NO_PROJECT.to_string())?;
        Ok((remote, server_id.ok_or_else(|| NOT_ON_SERVER.to_string())?))
    }

    /// Who the project is shared with, and (for someone who may share it) the people it can be shared with:
    /// `{project: {id, short, name}, owner: {id, name}, can_share, access, members: [{id, name, access, owner,
    /// added_at, added_by}], people: [{id, name}]}`. `people` is every active person of the team but the caller: an id
    /// and a name, nothing else.
    pub fn project_sharing(&self, id: i64) -> Result<Value, String> {
        let (remote, server_id) = self.shared_project(id)?;
        let mut view = remote.project_members(&server_id).map_err(|e| e.sentence())?;
        let people = if view.get("can_share").and_then(Value::as_bool).unwrap_or(false) {
            remote.team().map_err(|e| e.sentence())?.get("people").cloned().unwrap_or_else(|| json!([]))
        } else {
            json!([])
        };
        if let Value::Object(map) = &mut view {
            map.insert("people".into(), people);
        }
        Ok(view)
    }

    /// Shares the project with the person `user` (their id), or changes what they may do: `access` is `edit` or `view`.
    /// The answer is the project's members, as `project_sharing` gives them (without `people`).
    pub fn project_share(&self, id: i64, user: &str, access: &str) -> Result<Value, String> {
        let (remote, server_id) = self.shared_project(id)?;
        let view = remote.share_project(&server_id, user, access).map_err(|e| e.sentence())?;
        // this person's own card says how many people the project is shared with: read it at once
        self.kick();
        Ok(view)
    }

    /// Takes the share back: the project leaves that person's lists. Nothing is erased.
    pub fn project_unshare(&self, id: i64, user: &str) -> Result<Value, String> {
        let (remote, server_id) = self.shared_project(id)?;
        let view = remote.unshare_project(&server_id, user).map_err(|e| e.sentence())?;
        self.kick();
        Ok(view)
    }
}
