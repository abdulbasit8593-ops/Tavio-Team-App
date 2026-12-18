//! The outbox drain: each queued request that may leave is sent once per round, its project and the facts of its
//! reference files first (the files themselves stay on this laptop: `docs/v2/LAPTOP.md`). The request's `client_key`
//! makes a resend after a lost answer return the same server row.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};
use takes_client_db::{OutboxJob, OutboxRef};
use takes_core::manifest::request_params;
use takes_core::types::{Hash128, MediaKind, Status};
use takes_core::wire::{NewGenRef, NewGenerationBody};

use crate::core::Core;
use crate::host::Event;
use crate::remote::{Remote, RemoteError};
use crate::sim::Change;
use crate::sync::{local, ms_to_s, rows_events, SyncEngine};

/// What one round of the outbox did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrainReport {
    pub sent: usize,
    pub rejected: usize,
    /// Still waiting: tried again next round.
    pub left: usize,
}

/// A request whose reference file is gone from this computer can never be sent.
pub const MISSING_FILE: &str = "A reference file of this request is no longer on this computer.";

/// A request that failed this many rounds in a way of its own is given up with `STUCK`.
pub const MAX_TRIES: i64 = 8;

/// Why a request that kept failing was given up.
pub const STUCK: &str = "This request could not be sent after several tries. Make it again.";

/// What one request came to in this round.
enum Step {
    Sent,
    Rejected,
    Left,
    /// The server is busy (429): the rest waits for the next round.
    StopRound,
    /// The editor cancelled it here after the round read the outbox: it is not sent.
    Dropped,
}

/// What a round remembers between its requests.
#[derive(Default)]
struct Round {
    /// Files claimed or uploaded earlier in this round (the jobs were read before the round started).
    confirmed: HashSet<String>,
    /// Local project -> its server id, for projects created or bound in this round.
    projects: HashMap<i64, String>,
}

impl SyncEngine {
    /// Sends every `outbox_ready` request in order. `Unauthorized` ends the round with that error and the request stays
    /// in the outbox. One failed call (`Offline`: no answer; `Server`: a 5xx or an unreadable answer) does not stop the
    /// round: the next request is tried, and when the server answers that one, the failure was the first request's own
    /// and counts as a try. A second failure in a row ends the round with that error, counting nothing. A failure at the
    /// end with nothing after it counts when it is `Server` (the server answered: the request's own failure, and the
    /// round went well) and ends the round counting nothing when it is `Offline` (nothing shows the server is up).
    /// A counted try spaces the request's next one out (`retry_wait_secs`). A request with `MAX_TRIES` tries is
    /// rejected with `STUCK` without being sent. Before the requests, the round sends the cancels still to send whose
    /// time has come (`send_cancels`).
    pub fn drain_once(&self, now: i64) -> Result<DrainReport, RemoteError> {
        let remote = self.remote()?;
        self.send_cancels(remote.as_ref(), now)?;
        let jobs = self.core.db.read(|db| db.outbox_ready(now)).map_err(local)?;
        let mut report = DrainReport::default();
        let mut round = Round::default();
        // the request whose call just failed (no answer, or a 5xx), and that failure
        let mut suspect: Option<(i64, RemoteError)> = None;
        for (i, job) in jobs.iter().enumerate() {
            let step = match self.send_one(remote.as_ref(), job, now, &mut round) {
                Ok(step) => step,
                Err(e @ (RemoteError::Offline(_) | RemoteError::Server(_))) => match suspect {
                    // two in a row: the server is down, not one request
                    Some(_) => return Err(e),
                    None => {
                        suspect = Some((job.generation_id, e));
                        report.left += 1;
                        continue;
                    }
                },
                Err(e) => return Err(e),
            };
            if matches!(step, Step::Dropped) {
                // the server may not have been asked anything: this says nothing about the request before
                continue;
            }
            if let Some((id, _)) = suspect.take() {
                // the server answered this request, so the one before failed on its own
                self.write(|db| db.bump_tries(id, now), |_| Vec::new())?;
            }
            match step {
                Step::Sent => report.sent += 1,
                Step::Rejected => report.rejected += 1,
                Step::Left => report.left += 1,
                Step::StopRound => {
                    report.left += jobs.len() - i;
                    break;
                }
                Step::Dropped => {}
            }
        }
        match suspect {
            // the last request was answered with a failure: its own, so it counts like one answered before another
            Some((id, RemoteError::Server(_))) => {
                self.write(|db| db.bump_tries(id, now), |_| Vec::new())?;
                Ok(report)
            }
            Some((_, e)) => Err(e),
            None => Ok(report),
        }
    }

    fn send_one(&self, remote: &dyn Remote, job: &OutboxJob, now: i64, round: &mut Round) -> Result<Step, RemoteError> {
        if job.tries >= MAX_TRIES {
            return self.refused(job, api_sentence(STUCK), now);
        }
        let project = match self.server_project(remote, job, round) {
            Ok(id) => id,
            Err(e) => return self.refused(job, e, now),
        };
        for r in &job.refs {
            if r.uploaded || round.confirmed.contains(&r.hash) {
                continue;
            }
            match upload(self, remote, r) {
                Ok(true) => {}
                Ok(false) => return self.refused(job, api_sentence(MISSING_FILE), now),
                Err(e) => return self.refused(job, e, now),
            }
            self.write(|db| db.set_ref_uploaded(&r.hash, true), |_| Vec::new())?;
            round.confirmed.insert(r.hash.clone());
        }
        // Cancel answers at once for a request the server does not have yet: one cancelled while its files went up is
        // not sent at all
        if self.cancelled_here(job.generation_id) {
            return Ok(Step::Dropped);
        }

        let stored: Map<String, Value> = serde_json::from_str(&job.params_json).unwrap_or_default();
        let body = NewGenerationBody {
            client_key: job.client_key.clone(),
            project_id: project,
            // the local row keeps unix seconds; the server takes epoch milliseconds
            created_at: job.created_at.saturating_mul(1000),
            model: job.model.clone(),
            mode: job.mode.clone(),
            prompt: job.prompt.clone(),
            params: request_params(&stored),
            refs: job.refs.iter().map(|r| NewGenRef { role: r.role.clone(), hash: r.hash.clone(), name: r.name.clone() }).collect(),
        };
        match remote.create_generation(&body) {
            Ok(mut view) => {
                view.created_at = ms_to_s(view.created_at);
                match self.write(|db| db.mark_sent(job.generation_id, &view, now), |s| rows_events(&[(s.project_id, s.id)])) {
                    // cancelled here while the request was on its way: the row stayed cancelled, now the server's copy
                    // (marked, so a try that fails here is made again; an ended session shows at the next call)
                    Ok(sent) if sent.cancelled_here => {
                        let _ = self.cancel_on_server(remote, job.generation_id, &view.id, now);
                        Ok(Step::Sent)
                    }
                    Ok(_) => Ok(Step::Sent),
                    // the engine stopped: nothing more this round
                    Err(e) if self.is_halted() => Err(e),
                    // the row could not take the answer (Q29): it stays unsent, counted, and the next round asks again
                    Err(e) => {
                        let why = match &e {
                            RemoteError::Offline(text) | RemoteError::Server(text) => text.clone(),
                            other => other.sentence(),
                        };
                        eprintln!("takes: request {} was sent but could not be recorded here; asking again: {why}", job.generation_id);
                        self.write(|db| db.bump_tries(job.generation_id, now), |_| Vec::new())?;
                        Ok(Step::Left)
                    }
                }
            }
            Err(RemoteError::Api { status: 409, code, extra, .. }) if code == "refs_missing" => {
                let hashes: Vec<String> = extra
                    .get("hashes")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default();
                for h in &hashes {
                    round.confirmed.remove(h);
                }
                self.write(
                    |db| {
                        for h in &hashes {
                            // a hash this laptop does not know is skipped; the others are uploaded again next round
                            let _ = db.set_ref_uploaded(h, false);
                        }
                        db.bump_tries(job.generation_id, now)
                    },
                    |_| Vec::new(),
                )?;
                Ok(Step::Left)
            }
            Err(e) => self.refused(job, e, now),
        }
    }

    /// The cancels still to send whose time has come (`cancels_due`), oldest first. One that gets no answer is spaced
    /// on its own and does not end the round; an ended session does (`Unauthorized`), with every mark kept.
    fn send_cancels(&self, remote: &dyn Remote, now: i64) -> Result<(), RemoteError> {
        let due = self.core.db.read(|db| db.cancels_due(now)).map_err(local)?;
        for (generation_id, server_id) in due {
            self.cancel_on_server(remote, generation_id, &server_id, now)?;
        }
        Ok(())
    }

    /// The editor cancelled the request here while it was on its way and the server took it (`mark_sent` kept the row
    /// cancelled and marked it): the server's copy is cancelled too, so it is never made. Until the server answers
    /// about it the mark stays, the row keeps saying cancelled (a pull does not turn it back to queued), and the next
    /// rounds ask again, spaced like the outbox's tries (`bump_tries`), also after a restart. The answers that clear the
    /// mark: cancelled (the row lands; a 409 `not_cancellable` naming `cancelled` means an earlier try landed), any
    /// other 409 `not_cancellable` (the server is making it: the row takes the state the server named, so it never
    /// says cancelled for a video that is being made), and 404 (the server does not have it: the next pull says what it
    /// has). No connection, a 5xx, a timeout or any other refusal is no answer about it. `Err` only for `Unauthorized`
    /// or a local write that failed (the mark is kept either way).
    fn cancel_on_server(&self, remote: &dyn Remote, generation_id: i64, server_id: &str, now: i64) -> Result<(), RemoteError> {
        let (view, state) = match remote.cancel(server_id) {
            Ok(mut cancelled) => {
                cancelled.created_at = ms_to_s(cancelled.created_at);
                (Some(cancelled), None)
            }
            Err(RemoteError::Api { status: 409, code, extra, .. }) if code == "not_cancellable" => {
                (None, extra.get("state").and_then(Value::as_str).and_then(state_named))
            }
            Err(RemoteError::Api { status: 404, .. }) => (None, None),
            Err(RemoteError::Unauthorized) => return Err(RemoteError::Unauthorized),
            Err(_) => return self.write(|db| db.bump_tries(generation_id, now), |_| Vec::new()),
        };
        self.write(|db| db.cancel_answered(generation_id, view.as_ref(), state), |row| rows_events(&[*row])).map(|_| ())
    }

    /// Whether the editor cancelled the request on this computer (state 4) since the round read the outbox. A local
    /// read that fails counts as not cancelled: the request is then sent as it always was.
    fn cancelled_here(&self, generation_id: i64) -> bool {
        self.core
            .db
            .read(|db| Ok(db.conn().prepare_cached("SELECT state FROM generations WHERE id = ?1")?.query_row([generation_id], |r| r.get::<_, u8>(0))?))
            .is_ok_and(|state| state == Status::Cancelled as u8)
    }

    /// The project's server id; a project without one is created on the server first (a taken name joins the server's
    /// project of that name).
    fn server_project(&self, remote: &dyn Remote, job: &OutboxJob, round: &mut Round) -> Result<String, RemoteError> {
        if let Some(id) = &job.project_server_id {
            return Ok(id.clone());
        }
        if let Some(id) = round.projects.get(&job.project_id) {
            return Ok(id.clone());
        }
        let server_id = match remote.create_project(&job.project_name) {
            Ok(view) => view.id,
            Err(RemoteError::Api { code, extra, .. }) if code == "name_taken" && extra.get("id").and_then(Value::as_str).is_some() => {
                extra["id"].as_str().unwrap_or_default().to_string()
            }
            Err(e) => return Err(e),
        };
        let local_id = job.project_id;
        self.write(
            |db| db.bind_project(local_id, &server_id),
            |&survivor| {
                let mut events = vec![Event::Projects];
                if survivor != local_id {
                    // the editor's videos moved into the project this laptop already had
                    events.push(Event::Gens(Change { project_id: survivor, ids: Vec::new(), resync: true }));
                }
                events
            },
        )?;
        round.projects.insert(local_id, server_id.clone());
        Ok(server_id)
    }

    /// The answers every step shares: 429 stops the round and keeps the request; `no_route` (the model has no provider
    /// now; it may come back) keeps the request for a later round and lets the requests behind it go (they may be for
    /// another model); any other refusal fails the request with the server's sentence; `Offline` and `Unauthorized`
    /// go to the round.
    fn refused(&self, job: &OutboxJob, e: RemoteError, now: i64) -> Result<Step, RemoteError> {
        match e {
            // 426: this app is too old since an update deadline passed. The request stays as it is and goes out after
            // the update, like one a busy server (429) sent back.
            RemoteError::Api { status: 429 | 426, .. } => Ok(Step::StopRound),
            RemoteError::Api { code, .. } if code == "no_route" => {
                // the model list may have changed: the next round asks for it again
                self.want_models();
                Ok(Step::Left)
            }
            RemoteError::Api { code, message, .. } => {
                if code == "setting_not_allowed" {
                    // the managers changed what a model may do: the next round reads the list again
                    self.want_models();
                }
                self.write(|db| db.reject_request(job.generation_id, &message, now), |row| rows_events(&[*row]))?;
                Ok(Step::Rejected)
            }
            other => Err(other),
        }
    }
}

/// Tells the server of a reference: claims it when the server knows it, else sends its facts (name, kind, size) and
/// its small picture (a picture's thumbnail, a video's frame from the web view; sound has none). The full file never
/// leaves this laptop here: the worker sends it to the provider when the request is made (`work.rs`). False when the
/// file is not on this computer.
fn upload(engine: &SyncEngine, remote: &dyn Remote, r: &OutboxRef) -> Result<bool, RemoteError> {
    tell_ref(&engine.core, remote, &r.hash, &r.ext)
}

/// `upload` for any caller that has the account's `Core` (the outbox, and the app's door for the person's agent:
/// `door_work.rs`): the reference with this content hash and file type.
pub(crate) fn tell_ref(core: &Core, remote: &dyn Remote, hash_hex: &str, ext: &str) -> Result<bool, RemoteError> {
    let Some(hash) = Hash128::from_hex(hash_hex) else { return Ok(false) };
    // the request is made on this laptop, so the file must be here whatever the server knows
    if !core.store.ref_path(hash, ext).is_file() {
        return Ok(false);
    }
    if remote.claim_ref(hash_hex)? {
        return Ok(true);
    }
    let Some(mut stored) = core.db.read(|db| db.stored_ref(hash)).map_err(local)? else { return Ok(false) };
    // The Make form shows a picture as soon as its file is in, and its small picture is made a moment later
    // (`intake.rs`). When it is not there yet (the request was sent at once, or the window was closed meanwhile), it
    // is made now: the server gets the small picture with the facts either way.
    if stored.kind == "image" && stored.thumb.is_none() && core.ref_thumb_of(hash) {
        if let Some(now) = core.db.read(|db| db.stored_ref(hash)).map_err(local)? {
            stored = now;
        }
    }
    let known = |n: u32| (n > 0).then_some(n);
    let facts = json!({
        "name": stored.name,
        "ext": stored.ext,
        "kind": stored.kind,
        "bytes": stored.bytes,
        "width": known(stored.width),
        "height": known(stored.height),
        "duration_ms": known(stored.duration_ms),
    });
    remote.put_ref_facts(hash_hex, &facts)?;
    if let Some(thumb) = stored.thumb {
        if let Ok(webp) = std::fs::read(core.store.path(MediaKind::Poster, thumb)) {
            remote.put_ref_preview(hash_hex, &webp)?;
        }
    }
    Ok(true)
}

/// A refusal made on this computer, answered like one from the server.
fn api_sentence(message: &str) -> RemoteError {
    RemoteError::Api { status: 422, code: "local".into(), message: message.into(), extra: Map::new() }
}

/// A state's number from the name the server gives it in a 409 `not_cancellable` (the server's `state_name`).
fn state_named(name: &str) -> Option<u8> {
    let state = match name {
        "queued" => Status::Queued,
        "running" => Status::Running,
        "done" => Status::Done,
        "failed" => Status::Failed,
        "cancelled" => Status::Cancelled,
        "submitting" => Status::Submitting,
        "downloading" => Status::Downloading,
        "processing" => Status::Processing,
        _ => return None,
    };
    Some(state as u8)
}
