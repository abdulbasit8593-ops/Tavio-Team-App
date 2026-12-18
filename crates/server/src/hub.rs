//! One Postgres listener for the whole server. The database tells the channel `takes_changes` whose rows changed
//! (a user id, or `*` for everyone) and the hub passes that to every open stream.

use std::time::Duration;

use sqlx::postgres::PgListener;
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

pub const CHANNEL: &str = "takes_changes";

/// How long the listener waits before it connects again after an error.
const RECONNECT: Duration = Duration::from_secs(1);

/// Notifications waiting for a slow stream; a stream that falls further behind is told to refresh once.
const BACKLOG: usize = 256;

/// Cloneable handle: `subscribe` for each stream, `close` when the server stops.
#[derive(Clone)]
pub struct Hub {
    tx: broadcast::Sender<Option<Uuid>>,
    stop: watch::Sender<bool>,
}

impl Hub {
    /// Starts listening. The first connection is made before this returns, so a notification sent after `start`
    /// cannot be missed. Fails when Postgres cannot be reached.
    pub async fn start(database_url: &str) -> Result<Hub, String> {
        let first = connect(database_url).await.map_err(|e| format!("could not listen for changes: {e}"))?;
        let (tx, _) = broadcast::channel(BACKLOG);
        let (stop, stopped) = watch::channel(false);
        tokio::spawn(run(first, database_url.to_string(), tx.clone(), stopped));
        Ok(Hub { tx, stop })
    }

    /// `Some(user)` when that user's rows changed, `None` when everyone's did (or when the listener lost its
    /// connection, in which case anything may have changed).
    pub fn subscribe(&self) -> broadcast::Receiver<Option<Uuid>> {
        self.tx.subscribe()
    }

    /// A receiver that turns true when the hub is closed; streams end on it.
    pub fn stopped(&self) -> watch::Receiver<bool> {
        self.stop.subscribe()
    }

    /// Ends the listener task and every stream.
    pub fn close(&self) {
        let _ = self.stop.send(true);
    }
}

async fn connect(url: &str) -> Result<PgListener, sqlx::Error> {
    let mut listener = PgListener::connect(url).await?;
    listener.listen(CHANNEL).await?;
    Ok(listener)
}

/// `*` and anything that is not a user id mean everyone.
fn parse(payload: &str) -> Option<Uuid> {
    payload.parse().ok()
}

async fn run(first: PgListener, url: String, tx: broadcast::Sender<Option<Uuid>>, mut stopped: watch::Receiver<bool>) {
    let mut listener = Some(first);
    loop {
        let mut l = match listener.take() {
            Some(l) => l,
            None => {
                // reconnect; anything may have changed while we were away
                tokio::select! {
                    _ = stopped.wait_for(|s| *s) => return,
                    _ = tokio::time::sleep(RECONNECT) => {}
                }
                match connect(&url).await {
                    Ok(l) => {
                        let _ = tx.send(None);
                        l
                    }
                    Err(e) => {
                        tracing::warn!("the change listener could not connect: {e}");
                        continue;
                    }
                }
            }
        };
        loop {
            tokio::select! {
                _ = stopped.wait_for(|s| *s) => return,
                got = l.try_recv() => match got {
                    Ok(Some(n)) => {
                        let _ = tx.send(parse(n.payload()));
                    }
                    Ok(None) => {
                        tracing::warn!("the change listener lost its connection");
                        break;
                    }
                    Err(e) => {
                        tracing::warn!("the change listener failed: {e}");
                        break;
                    }
                },
            }
        }
    }
}
