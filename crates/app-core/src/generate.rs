//! One press of Generate: the request is checked, then written in one transaction (the video, its references, its outbox entry).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use takes_client_db::{clean_name, NewRequest, ProjectCard, RefFile};
pub use takes_core::manifest::placeholder_size;
use takes_core::manifest::{builtin_models, normalize, row_fields, stored_params, ModelView, Problem, RefMeta, Request};
use takes_core::types::{Resolution, Status};
use takes_core::wire::{PatchProjectBody, ProjectView};

use crate::core::Core;
use crate::remote::RemoteError;
use crate::sync::{ms_to_s, MODELS_KEY};

#[derive(Deserialize)]
pub struct RefPick {
    pub role: String,
    pub ref_id: i64,
}

#[derive(Deserialize)]
pub struct GenerateRequest {
    pub project_id: i64,
    pub model: String,
    pub mode: String,
    pub prompt: String,
    pub params: Map<String, Value>,
    pub refs: Vec<RefPick>,
}

#[derive(Serialize)]
pub struct Generated {
    pub id: Option<i64>,
    pub problem: Option<Problem>,
}

/// The provider features this build offers when `--caps` is not given.
pub const DEFAULT_CAPS: [&str; 2] = ["return_last_frame", "web_search"];

const NO_VIDEO_TO_CANCEL: &str = "That video does not exist.";
const NOT_CANCELLABLE: &str = "This video is already being made.";
const NO_MODEL: &str = "This model is not available.";
const NO_PROJECT: &str = "That project does not exist.";
const NOT_IN_LIBRARY: &str = "That file is not in the library.";
/// A reference whose full file is on another laptop (it came with another person's item, or from another laptop of
/// this person): the request is made on this laptop, so it cannot be sent from here.
const REF_NOT_HERE: &str = "One of the references is not on this laptop: its file is on the laptop it was added on. Add the file here and send again.";
const PROJECTS_SERVER: &str = "The server has a problem. Try again in a moment.";
const PROJECTS_OFFLINE: &str = "You are offline. Projects can be changed when the connection is back.";

/// A project change the server did not take, as the editor reads it.
fn project_error(e: RemoteError) -> String {
    match e {
        RemoteError::Offline(_) => PROJECTS_OFFLINE.to_string(),
        RemoteError::Server(_) => PROJECTS_SERVER.to_string(),
        other => other.sentence(),
    }
}

fn client_key() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

impl Core {
    /// Cancels a queued video. One the server does not have yet is cancelled here and never sent; one the server has
    /// is cancelled there first (a 409 comes back as the server's sentence, except one saying it is cancelled already:
    /// an earlier press whose answer was lost). The local write lands only while the row still has the server id that
    /// was read, so a send recorded in between (the drain's `mark_sent`) turns this press to the server: two rounds at
    /// most. `Ok(())` once the row shows state 4.
    pub fn cancel(&self, id: i64, now: i64) -> Result<(), String> {
        let (state, server_id) = self.cancel_state(id)?;
        self.cancel_after_read(id, state, server_id, now)
    }

    /// The rest of `cancel` once the row was read as (`state`, `server_id`). Public so a test can hand it a read that a
    /// send has overtaken since: the moment a real `cancel` cannot be paused at.
    #[doc(hidden)]
    pub fn cancel_after_read(&self, id: i64, state: u8, server_id: Option<String>, now: i64) -> Result<(), String> {
        let (mut state, mut server_id) = (state, server_id);
        for _ in 0..2 {
            if state != Status::Queued as u8 {
                // A take that is being sent or made can still be cancelled when it is made with Google Flow (its
                // helper on this laptop has it, and it costs no money): the server knows which takes those are, and
                // answers "already being made" for every other one. The local row follows with the next pull, and the
                // worker, whose next write the server refuses, cancels the take in the helper.
                if matches!(state, 1 | 5) {
                    if let (Some(remote), Some(sid)) = (&self.remote, &server_id) {
                        return match remote.cancel(sid) {
                            Ok(_) => Ok(()),
                            Err(RemoteError::Api { status: 409, code, extra, .. })
                                if code == "not_cancellable" && extra.get("state").and_then(Value::as_str) == Some("cancelled") => Ok(()),
                            Err(e) => Err(e.sentence()),
                        };
                    }
                }
                return Err(NOT_CANCELLABLE.to_string());
            }
            if let (Some(remote), Some(sid)) = (&self.remote, &server_id) {
                match remote.cancel(sid) {
                    Ok(_) => {}
                    Err(RemoteError::Api { status: 409, code, extra, .. })
                        if code == "not_cancellable" && extra.get("state").and_then(Value::as_str) == Some("cancelled") => {}
                    Err(e) => return Err(e.sentence()),
                }
            }
            if self.db.write(|db| db.cancel_queued(id, server_id.as_deref(), now)).map_err(|e| e.to_string())?.is_some() {
                return Ok(());
            }
            // the row changed since it was read: a server id recorded meanwhile sends the next round to the server;
            // cancelled meanwhile (this press's server call already came back through a pull, or another press) is done
            (state, server_id) = self.cancel_state(id)?;
            if state == Status::Cancelled as u8 {
                return Ok(());
            }
        }
        Err(NOT_CANCELLABLE.to_string())
    }

    /// The row's state and server id, as `cancel` reads them.
    fn cancel_state(&self, id: i64) -> Result<(u8, Option<String>), String> {
        self.db
            .read(|db| Ok(db.conn().prepare_cached("SELECT state, server_id FROM generations WHERE id = ?1")?.query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?))
            .map_err(|_| NO_VIDEO_TO_CANCEL.to_string())
    }

    /// The models this build knows, with the provider features switched on for this start-up. With a server: the
    /// server's list as the sync loop last stored it (also offline); empty before it first arrived.
    pub fn models(&self) -> Vec<ModelView> {
        if self.remote.is_some() {
            return self.server_models();
        }
        let caps = self.caps();
        builtin_models().into_iter().map(|manifest| ModelView { manifest, caps: caps.clone() }).collect()
    }

    fn server_models(&self) -> Vec<ModelView> {
        self.db
            .read(|db| db.state_get(MODELS_KEY))
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// The model `id` and the provider features it is offered with. With a server it is the server's own entry: the
    /// model as the managers allow it (their limits and defaults) with that account's features, and a model the
    /// server's list does not have is not available. Before any list arrived: the built-in model without features.
    fn model_and_caps(&self, id: &str) -> Option<ModelView> {
        if self.remote.is_some() {
            let listed = self.server_models();
            if !listed.is_empty() {
                return listed.into_iter().find(|m| m.manifest.id == id);
            }
        }
        let manifest = builtin_models().into_iter().find(|m| m.id == id)?;
        let caps = if self.remote.is_some() { Vec::new() } else { self.caps() };
        Some(ModelView { manifest, caps })
    }

    fn caps(&self) -> Vec<String> {
        self.config.caps.clone().unwrap_or_else(|| DEFAULT_CAPS.iter().map(|c| c.to_string()).collect())
    }

    pub fn running_count(&self) -> Result<i64, String> {
        self.db.read(|db| db.running_count()).map_err(|e| e.to_string())
    }

    /// An unknown model, project or reference is an `Err`; a request the rules refuse is `Generated { id: None, problem }`
    /// and writes nothing.
    pub fn generate(&self, req: &GenerateRequest, now: i64) -> Result<Generated, String> {
        let ModelView { manifest, caps } = self.model_and_caps(&req.model).ok_or_else(|| NO_MODEL.to_string())?;
        let project = self
            .db
            .read(|db| db.project_card(req.project_id))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NO_PROJECT.to_string())?;
        // a project shared "can view": nothing is made in it (the server refuses the same way)
        if project.access == "view" {
            let maker = project.owner_name.unwrap_or_else(|| "its maker".to_string());
            let message = format!("You can look at this project, but not make things in it. Ask {maker} to let you edit it.");
            return Ok(Generated { id: None, problem: Some(Problem { code: "view_only".into(), message }) });
        }
        let ids: Vec<i64> = req.refs.iter().map(|r| r.ref_id).collect();
        let files = self.ref_files(&ids)?;
        let mut metas = Vec::with_capacity(req.refs.len());
        let mut picked: Vec<(&str, &RefFile)> = Vec::with_capacity(req.refs.len());
        for r in &req.refs {
            let f = files.iter().find(|f| f.id == r.ref_id).ok_or_else(|| NOT_IN_LIBRARY.to_string())?;
            metas.push(RefMeta { role: r.role.clone(), kind: f.kind.clone(), duration_ms: f.duration_ms });
            picked.push((&r.role, f));
        }
        // with a team server the request is made on this laptop: every reference's full file must be here
        if self.remote.is_some() {
            let here = |f: &RefFile| takes_core::types::Hash128::from_hex(&f.hash).is_some_and(|h| self.store.ref_path(h, &f.ext).is_file());
            if picked.iter().any(|(_, f)| !here(f)) {
                return Ok(Generated { id: None, problem: Some(Problem { code: "ref_not_here".into(), message: REF_NOT_HERE.into() }) });
            }
        }
        let checked = Request { mode: req.mode.clone(), prompt: req.prompt.clone(), params: req.params.clone(), refs: metas };
        let n = match normalize(&manifest, &caps, &checked) {
            Ok(n) => n,
            Err(problem) => return Ok(Generated { id: None, problem: Some(problem) }),
        };

        let text = |id: &str| n.params.get(id).and_then(Value::as_str).unwrap_or("");
        let resolution = text("resolution");
        // The frame or the source video the result follows, for "auto" ratios; a picture follows its first picture.
        let picture = manifest.kind == "image";
        let basis = picked.iter().find(|(role, _)| *role == "start" || *role == "source" || (picture && *role == "image")).map(|(_, f)| (f.width, f.height));
        let (width, height) = placeholder_size(text("aspect_ratio"), resolution, basis);
        let (duration_ms, resolution_byte, has_audio) = match row_fields(&manifest.kind, &n) {
            Ok(fields) => fields,
            Err(message) => return Ok(Generated { id: None, problem: Some(Problem { code: "bad_resolution".into(), message }) }),
        };
        let resolution = Resolution::try_from(resolution_byte).map_err(|b| format!("unknown resolution byte {b}"))?;
        let stored = stored_params(&req.model, &n);
        let new = NewRequest {
            project_id: req.project_id,
            created_at: now,
            model: req.model.clone(),
            mode: n.mode.clone(),
            prompt: req.prompt.clone(),
            params_json: Value::Object(stored).to_string(),
            width,
            height,
            duration_ms,
            resolution,
            has_audio,
            client_key: client_key()?,
            refs: req.refs.iter().map(|r| (r.role.clone(), r.ref_id)).collect(),
        };
        let id = self.db.write(|db| db.insert_request(&new)).map_err(|e| e.to_string())?;
        Ok(Generated { id: Some(id), problem: None })
    }

    /// With a server: the server first, then the local copy from its answer; offline nothing changes. Without one: here.
    pub fn project_create(&self, name: &str, now: i64) -> Result<ProjectCard, String> {
        let Some(remote) = &self.remote else {
            return self
                .db
                .write(|db| {
                    let id = db.create_project(name, now)?;
                    db.project_card(id)
                })
                .map_err(|e| e.to_string())?
                .ok_or_else(|| NO_PROJECT.to_string());
        };
        let name = clean_name(name).map_err(|e| e.to_string())?;
        let view = remote.create_project(&name).map_err(project_error)?;
        self.db
            .write(|db| {
                let id = db.upsert_project(&local_times(view))?;
                db.touch_project(id, now)?;
                db.project_card(id)
            })
            .map_err(|e| e.to_string())?
            .ok_or_else(|| NO_PROJECT.to_string())
    }

    pub fn project_rename(&self, id: i64, name: &str) -> Result<(), String> {
        match self.project_on_server(id)? {
            Some(server_id) => {
                let name = clean_name(name).map_err(|e| e.to_string())?;
                self.patch_project(&server_id, PatchProjectBody { name: Some(name), archived: None })
            }
            None => self.db.write(|db| db.rename_project(id, name)).map_err(|e| e.to_string()),
        }
    }

    pub fn project_set_archived(&self, id: i64, archived: bool) -> Result<(), String> {
        match self.project_on_server(id)? {
            Some(server_id) => self.patch_project(&server_id, PatchProjectBody { name: None, archived: Some(archived) }),
            None => self.db.write(|db| db.set_project_archived(id, archived)).map_err(|e| e.to_string()),
        }
    }

    /// The project's server id when this account has a server and the project is on it; a project made on this
    /// computer only (before the first sign-in) is changed here.
    fn project_on_server(&self, id: i64) -> Result<Option<String>, String> {
        if self.remote.is_none() {
            return Ok(None);
        }
        self.db
            .read(|db| {
                let mut st = db.conn().prepare_cached("SELECT server_id FROM projects WHERE id = ?1")?;
                let mut rows = st.query([id])?;
                Ok(match rows.next()? {
                    Some(r) => r.get::<_, Option<String>>(0)?,
                    None => None,
                })
            })
            .map_err(|e| e.to_string())
    }

    fn patch_project(&self, server_id: &str, body: PatchProjectBody) -> Result<(), String> {
        let remote = self.remote.as_ref().ok_or_else(|| NO_PROJECT.to_string())?;
        let view = remote.patch_project(server_id, &body).map_err(project_error)?;
        self.db.write(|db| db.upsert_project(&local_times(view)).map(|_| ())).map_err(|e| e.to_string())
    }

    pub fn project_open(&self, id: i64, now: i64) -> Result<(), String> {
        self.db.write(|db| db.touch_project(id, now)).map_err(|e| e.to_string())?;
        self.open_project.store(id, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
}

/// The server's epoch milliseconds as the local unix seconds.
fn local_times(mut view: ProjectView) -> ProjectView {
    view.created_at = ms_to_s(view.created_at);
    view
}
