//! `GET /v1/stream`: server-sent events. An event only says "something changed"; the laptop then pulls `changes`.
//!
//! Each stream has its own small task that reads the hub, keeps the events that are this caller's (or everyone's),
//! folds those that arrive within `COALESCE` into one, and hands the result to the response through a bounded
//! channel with `try_send`: a slow or vanished client can only lose duplicate "something changed" events and
//! never holds up the hub or any other stream.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

use crate::auth::Auth;
use crate::AppState;

/// Events inside this window become one.
pub const COALESCE: Duration = Duration::from_millis(100);

/// A comment line this often keeps proxies and idle timers from closing the connection (production; the server uses
/// `Config.stream_keep_alive`).
pub const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// Whether the stream's session (or, for a call made with an agent token, the token) is still live: not revoked, and
/// its person not switched off.
async fn still_signed_in(db: &sqlx::PgPool, session: Uuid, agent: bool) -> bool {
    let sql = if agent {
        "SELECT EXISTS (SELECT 1 FROM agent_tokens t JOIN users u ON u.id = t.user_id WHERE t.id = $1 AND t.revoked_at IS NULL AND NOT u.disabled)"
    } else {
        "SELECT EXISTS (SELECT 1 FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.id = $1 AND s.revoked_at IS NULL AND NOT u.disabled)"
    };
    let live: Result<bool, sqlx::Error> = sqlx::query_scalar(sql).bind(session).fetch_one(db).await;
    // a database that does not answer ends nothing: the next tick asks again
    live.unwrap_or(true)
}

fn change() -> Result<Event, Infallible> {
    Ok(Event::default().event("change").data("{}"))
}

// The session is read again on every keep-alive tick: a stream ends within one interval after its session was
// revoked or its person switched off (3b, Task 15).
pub async fn stream(State(st): State<AppState>, auth: Auth) -> impl IntoResponse {
    let mut hub = st.hub.subscribe(); // before the first event, so nothing between them is lost
    let mut stopped = st.hub.stopped();
    let me = auth.user_id;
    let session = auth.session_id;
    let agent = auth.agent.is_some();
    let every = st.cfg.stream_keep_alive;
    let db = st.db.clone();
    let (tx, rx) = mpsc::channel(4);
    tokio::spawn(async move {
        if tx.try_send(change()).is_err() {
            return;
        }
        let mut check = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        loop {
            // wait for the first event that concerns this caller (or the next session check)
            let mut tick = false;
            tokio::select! {
                _ = stopped.wait_for(|s| *s) => return,
                _ = tx.closed() => return,
                _ = check.tick() => tick = true,
                got = hub.recv() => match got {
                    Ok(who) if !concerns(who, me) => continue,
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => {} // missed some: one change event covers them all
                    Err(RecvError::Closed) => return,
                },
            }
            if tick {
                if !still_signed_in(&db, session, agent).await {
                    return;
                }
                continue;
            }
            // gather what else comes within the window
            let end = tokio::time::Instant::now() + COALESCE;
            loop {
                tokio::select! {
                    _ = stopped.wait_for(|s| *s) => return,
                    _ = tx.closed() => return,
                    _ = tokio::time::sleep_until(end) => break,
                    got = hub.recv() => if matches!(got, Err(RecvError::Closed)) { return },
                }
            }
            match tx.try_send(change()) {
                Ok(()) => {}
                // the client has not read the events before: they say the same thing
                Err(mpsc::error::TrySendError::Full(_)) => {}
                Err(mpsc::error::TrySendError::Closed(_)) => return,
            }
        }
    });
    Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::new().interval(every).text("keep-alive"))
}

fn concerns(who: Option<Uuid>, me: Uuid) -> bool {
    who.is_none_or(|u| u == me)
}
