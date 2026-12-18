//! A server whose database stops answering still answers its callers, quickly and with a 5xx: the app then shows
//! "Server trouble" (the server answered but failed) and not "Offline" (no answer within its 30 s). Found by the phase 3b
//! walk-through, step 8: with Postgres stopped every request waited 30 s for a connection, as long as the app waits for
//! an answer, so the app gave up first and said Offline.
mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// How long the app waits for a whole answer before it counts the server as unreachable
/// (`takes_app_core::remote::ANSWER_TIMEOUT`).
const APP_ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

/// A TCP relay in front of Postgres that can be cut like a database that stopped: its listener goes (a new connection
/// is refused) and every relayed connection ends.
struct Relay {
    port: u16,
    accept: Mutex<Option<JoinHandle<()>>>,
    links: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Relay {
    async fn start(to: SocketAddr) -> Relay {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port for the relay");
        let port = listener.local_addr().expect("the relay's address").port();
        let links: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let held = links.clone();
        let accept = tokio::spawn(async move {
            while let Ok((mut inbound, _)) = listener.accept().await {
                let link = tokio::spawn(async move {
                    if let Ok(mut outbound) = TcpStream::connect(to).await {
                        let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                    }
                });
                held.lock().expect("the relay's links").push(link);
            }
        });
        Relay { port, accept: Mutex::new(Some(accept)), links }
    }

    /// The database is gone: the listener closes and every open connection through the relay ends.
    async fn cut(&self) {
        let accept = self.accept.lock().expect("the relay's listener").take();
        if let Some(accept) = accept {
            accept.abort();
            let _ = accept.await;
        }
        let links: Vec<JoinHandle<()>> = self.links.lock().expect("the relay's links").drain(..).collect();
        for link in links {
            link.abort();
            let _ = link.await;
        }
    }
}

#[tokio::test]
async fn a_database_that_stops_answering_gets_a_5xx_well_before_the_app_gives_up() {
    let admin = url::Url::parse(&admin_url()).expect("the admin URL");
    let postgres: SocketAddr = format!("{}:{}", admin.host_str().expect("a host"), admin.port().unwrap_or(5432)).parse().expect("the Postgres address");
    let relay = Relay::start(postgres).await;
    let port = relay.port;
    // the server (its pool and its change listener) reaches the database only through the relay
    let t = app_with(move |cfg| {
        let mut u = url::Url::parse(&cfg.database_url).expect("the test database URL");
        u.set_port(Some(port)).expect("a port");
        cfg.database_url = u.to_string();
    })
    .await;
    let ann = t.editor("ann").await;
    let (status, _) = t.get(Some(&ann.token), "/v1/me").await;
    assert_eq!(status, 200, "the server answers through the relay");

    relay.cut().await;
    for path in ["/v1/me", "/v1/changes?after=0"] {
        let started = Instant::now();
        let (status, _) = t.get(Some(&ann.token), path).await;
        let took = started.elapsed();
        // a 5xx, never a 401: the session is not over because the database is away
        assert!(status.is_server_error(), "{path}: {status}");
        assert!(took < APP_ANSWER_TIMEOUT / 2, "{path}: the server answered after {took:?}; the app gives up after {APP_ANSWER_TIMEOUT:?}");
    }
}
