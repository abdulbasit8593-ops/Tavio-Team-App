//! The loopback server: `respond` on the wire, 127.0.0.1 only, behind a per-launch token.

use std::fmt::Write as _;
use std::io::{self, Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::sync::Arc;
use std::thread;

use tiny_http::{Header, Method, Request, Response, Server};

use crate::respond::{respond, Body, MediaRequest, MEDIA_CHUNK};
use crate::store::Store;

pub struct Loopback {
    pub addr: SocketAddr,
    pub token: String,
}

impl Loopback {
    /// `http://127.0.0.1:<port>/<token>`
    pub fn base(&self) -> String {
        format!("http://{}/{}", self.addr, self.token)
    }
}

fn random_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
    let mut s = String::with_capacity(32);
    for b in bytes {
        write!(s, "{b:02x}").unwrap();
    }
    Ok(s)
}

/// Picks the store a request is answered from (the signed-in account's); `None` answers 404.
pub type StoreResolver = Arc<dyn Fn() -> Option<Arc<Store>> + Send + Sync>;

/// Range answers carry at most `MEDIA_CHUNK` bytes, the same cap as the `media` scheme.
pub fn serve_loopback(store: Arc<Store>) -> io::Result<Loopback> {
    serve_loopback_with_chunk(store, MEDIA_CHUNK)
}

/// `serve_loopback` with another cap on range answers.
pub fn serve_loopback_with_chunk(store: Arc<Store>, max_chunk: u64) -> io::Result<Loopback> {
    serve_loopback_resolving_with_chunk(Arc::new(move || Some(store.clone())), max_chunk)
}

/// One server for the whole launch whose store is looked up per request, so it follows sign-in, sign-out and a change
/// of account; the token stays the same. Range answers carry at most `MEDIA_CHUNK` bytes.
pub fn serve_loopback_resolving(resolve: StoreResolver) -> io::Result<Loopback> {
    serve_loopback_resolving_with_chunk(resolve, MEDIA_CHUNK)
}

/// What the server does with a `POST`: the path (without the query), the `Authorization` header and the body, to a
/// status and a JSON answer. It guards itself: the media token is not part of a `POST`. The body is handed over
/// unread, so the handler can refuse a caller before a byte of it is taken and decide how much it reads (`post_body`).
pub type PostHandler = Arc<dyn Fn(&str, Option<&str>, &mut dyn Read) -> (u16, String) + Send + Sync>;

/// The largest body of a small `POST` (a page to show).
pub const POST_MAX: usize = 64 * 1024;

/// The body of a `POST`, when it has at most `max` bytes; `None` for a larger one or one that breaks off.
pub fn post_body(body: &mut dyn Read, max: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    // one byte past the limit shows a body that is too large
    body.take(max as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= max).then_some(bytes)
}

/// `serve_loopback_resolving` that also answers every `POST` through `post` (the app's door for the person's agent).
pub fn serve_loopback_with_post(resolve: StoreResolver, post: PostHandler) -> io::Result<Loopback> {
    serve(resolve, MEDIA_CHUNK, Some(post))
}

/// `serve_loopback_resolving` with another cap on range answers.
pub fn serve_loopback_resolving_with_chunk(resolve: StoreResolver, max_chunk: u64) -> io::Result<Loopback> {
    serve(resolve, max_chunk, None)
}

/// Every request is answered on its own thread: a client that stops reading (Chromium does once its
/// media buffer is full) holds only its own thread, never a shared worker.
fn serve(resolve: StoreResolver, max_chunk: u64, post: Option<PostHandler>) -> io::Result<Loopback> {
    let server = Server::http("127.0.0.1:0").map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
    let addr = server.server_addr().to_ip().ok_or_else(|| io::Error::new(io::ErrorKind::Other, "not an ip address"))?;
    let token = random_token()?;
    let accept_token = token.clone();
    thread::spawn(move || {
        while let Ok(req) = server.recv() {
            let (resolve, token, post) = (resolve.clone(), accept_token.clone(), post.clone());
            let is_post = *req.method() == Method::Post;
            thread::spawn(move || match (post, resolve()) {
                (Some(post), _) if is_post => answer_post(&post, req),
                (_, Some(store)) => handle(&store, &token, max_chunk, req),
                (_, None) => not_found(req),
            });
        }
    });
    Ok(Loopback { addr, token })
}

/// Hands a `POST` to the handler and sends its JSON answer. The handler reads the body itself (`post_body`).
fn answer_post(post: &PostHandler, mut req: Request) {
    let path = req.url().split('?').next().unwrap_or("").to_string();
    let auth = header_value(&req, "Authorization").map(str::to_string);
    let (status, text) = post(&path, auth.as_deref(), req.as_reader());
    let mut response = Response::from_string(text).with_status_code(status);
    if let Ok(json) = Header::from_bytes("Content-Type", "application/json") {
        response = response.with_header(json);
    }
    let _ = req.respond(response);
}

fn header_value<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

fn not_found(req: Request) {
    let _ = req.respond(Response::empty(404));
}

fn handle(store: &Store, token: &str, max_chunk: u64, req: Request) {
    let head = match req.method() {
        Method::Get => false,
        Method::Head => true,
        _ => {
            let _ = req.respond(Response::empty(405));
            return;
        }
    };
    let url = req.url();
    let path = url.split('?').next().unwrap_or("");
    let rest = path.strip_prefix('/').and_then(|p| p.strip_prefix(token)).and_then(|p| p.strip_prefix('/'));
    let Some(rest) = rest else {
        return not_found(req);
    };
    let media = MediaRequest {
        path: rest,
        range: header_value(&req, "Range"),
        if_none_match: header_value(&req, "If-None-Match"),
    };
    let answer = respond(store, &media, max_chunk);

    let mut headers = Vec::new();
    for (k, v) in &answer.headers {
        // tiny_http sets Content-Length itself from the data length.
        if k.eq_ignore_ascii_case("Content-Length") {
            continue;
        }
        if let Ok(h) = Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            headers.push(h);
        }
    }
    let status = answer.status;
    let _ = match answer.body {
        Body::Empty => req.respond(Response::new(status.into(), headers, io::empty(), Some(0), None)),
        Body::FileRange { path, start, len } => match open_range(&path, start, len) {
            Ok(reader) => {
                let reader: Box<dyn Read + Send> = if head { Box::new(io::empty()) } else { Box::new(reader) };
                req.respond(Response::new(status.into(), headers, reader, Some(len as usize), None))
            }
            Err(_) => req.respond(Response::empty(404)),
        },
    };
}

/// Streams the range from the file; nothing is buffered whole.
fn open_range(path: &std::path::Path, start: u64, len: u64) -> io::Result<impl Read + Send> {
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(start))?;
    Ok(f.take(len))
}
