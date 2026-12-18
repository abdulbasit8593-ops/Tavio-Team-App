//! The pure function from a media request to an HTTP-style answer.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;

use takes_core::types::{ref_ext, Hash128, MediaKind};

use crate::range::{parse_range, RangeSpec};
use crate::store::{Miss, Store};

/// `path` has no leading slash and no query.
pub struct MediaRequest<'a> {
    pub path: &'a str,
    pub range: Option<&'a str>,
    pub if_none_match: Option<&'a str>,
}

/// Which bytes to read; nothing is read until `read_body`.
#[derive(Debug, PartialEq)]
pub enum Body {
    Empty,
    FileRange { path: PathBuf, start: u64, len: u64 },
}

pub struct MediaResponse {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
}

pub const NO_CHUNK_LIMIT: u64 = u64::MAX;

/// A range request is answered with at most this many bytes, on the `media` scheme and on the loopback server.
pub const MEDIA_CHUNK: u64 = 2 * 1024 * 1024;

fn plain(status: u16) -> MediaResponse {
    MediaResponse { status, headers: Vec::new(), body: Body::Empty }
}

/// What a request names: a store file by kind, a reference file by extension, or a reference's compressed picture.
enum Target {
    Media(MediaKind),
    Ref(&'static str, String),
    RefPreview,
}

/// Accepts exactly `<dir>/<32 lowercase hex>.<ext>` with a matching dir/ext pair, `ref/<32 lowercase hex>.<ext>`
/// with `ext` one of `ref_ext` (lower case), or `refpreview/<32 lowercase hex>.jpg` (the hash is the reference's).
/// Text only, no file system.
fn parse_path(path: &str) -> Option<(Target, Hash128)> {
    let (dir, file) = path.split_once('/')?;
    let (hex, ext) = file.split_once('.')?;
    let hash = Hash128::from_hex(hex)?;
    if dir == "ref" {
        let (_, ctype) = ref_ext(ext)?;
        return Some((Target::Ref(ctype, ext.to_string()), hash));
    }
    if dir == "refpreview" {
        return (ext == "jpg").then_some((Target::RefPreview, hash));
    }
    let kind = MediaKind::parse(dir)?;
    if ext != kind.ext() {
        return None;
    }
    Some((Target::Media(kind), hash))
}

pub fn respond(store: &Store, req: &MediaRequest, max_chunk: u64) -> MediaResponse {
    let Some((target, hash)) = parse_path(req.path) else {
        return plain(404);
    };
    let (file, ctype) = match &target {
        Target::Media(kind) => (store.path(*kind, hash), kind.content_type()),
        Target::Ref(ctype, ext) => (store.ref_path(hash, ext), *ctype),
        Target::RefPreview => (store.ref_preview_path(hash), "image/jpeg"),
    };
    let meta = match std::fs::metadata(&file) {
        Ok(meta) => meta,
        // a miss: the store fetches the file when it can (signed in), else 404 as before
        Err(_) => {
            let miss = match &target {
                Target::Media(kind) => Miss::Media(*kind, hash),
                Target::Ref(_, ext) => Miss::Ref(hash, ext.clone()),
                Target::RefPreview => Miss::RefPreview(hash),
            };
            if !store.fill(&miss) {
                return plain(404);
            }
            match std::fs::metadata(&file) {
                Ok(meta) => meta,
                Err(_) => return plain(404),
            }
        }
    };
    if !meta.is_file() {
        return plain(404);
    }
    if let Target::Media(MediaKind::Preview | MediaKind::Proxy | MediaKind::Picture) = target {
        store.touch_served(&file, &meta);
    }
    let size = meta.len();
    let etag = format!("\"{}\"", hash.to_hex());
    let mut headers = vec![
        ("Content-Type", ctype.to_string()),
        ("Access-Control-Allow-Origin", "*".to_string()),
        ("Accept-Ranges", "bytes".to_string()),
        ("ETag", etag.clone()),
        ("Cache-Control", "public, max-age=31536000, immutable".to_string()),
    ];

    if req.if_none_match.map(str::trim) == Some(etag.as_str()) {
        return MediaResponse { status: 304, headers, body: Body::Empty };
    }

    match parse_range(req.range, size) {
        RangeSpec::Full => {
            headers.push(("Content-Length", size.to_string()));
            MediaResponse { status: 200, headers, body: Body::FileRange { path: file, start: 0, len: size } }
        }
        RangeSpec::Partial { start, end } => {
            let end = end.min(start.saturating_add(max_chunk.max(1) - 1));
            let len = end - start + 1;
            headers.push(("Content-Range", format!("bytes {start}-{end}/{size}")));
            headers.push(("Content-Length", len.to_string()));
            MediaResponse { status: 206, headers, body: Body::FileRange { path: file, start, len } }
        }
        RangeSpec::Unsatisfiable => MediaResponse {
            status: 416,
            headers: vec![("Content-Range", format!("bytes */{size}"))],
            body: Body::Empty,
        },
    }
}

pub fn read_body(body: &Body) -> io::Result<Vec<u8>> {
    match body {
        Body::Empty => Ok(Vec::new()),
        Body::FileRange { path, start, len } => {
            let mut f = std::fs::File::open(path)?;
            f.seek(SeekFrom::Start(*start))?;
            let mut buf = Vec::new();
            f.take(*len).read_to_end(&mut buf)?;
            Ok(buf)
        }
    }
}
