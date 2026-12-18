//! The `media` URI scheme: `takes_media::respond` on top of an `http` request.

use std::path::PathBuf;

use http::{Request, Response};
use takes_media::{parse_range, read_body, respond, Body, MediaRequest, RangeSpec, Store, MEDIA_CHUNK};

use crate::core::Core;

/// A range request is answered with at most this many bytes: the one value shared with the loopback server.
pub const SCHEME_CHUNK: u64 = MEDIA_CHUNK;

/// Where the webview finds the `media` scheme: Windows maps custom schemes to `http://<scheme>.localhost`.
pub fn scheme_base() -> &'static str {
    if cfg!(windows) {
        "http://media.localhost"
    } else {
        "media://localhost"
    }
}

fn not_found() -> Response<Vec<u8>> {
    Response::builder().status(404).body(Vec::new()).expect("static response")
}

/// Reads the file range, so call it off the UI thread.
pub fn answer_scheme(store: &Store, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = req.uri().path().trim_start_matches('/');
    let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok());
    let media = MediaRequest { path, range: header("Range"), if_none_match: header("If-None-Match") };
    let answer = respond(store, &media, SCHEME_CHUNK);
    let Ok(body) = read_body(&answer.body) else {
        return not_found();
    };
    let mut res = Response::builder().status(answer.status);
    for (k, v) in &answer.headers {
        res = res.header(*k, v.as_str());
    }
    res.body(body).unwrap_or_else(|_| not_found())
}

/// The `media` scheme of the signed-in account: the files of its store, and under `own/<local id>.<ext>` the item's
/// own file in the project's folder (the file the row is marked downloaded with). The web view names the item, never
/// a path, so only a file this app saved can be read.
pub fn answer_scheme_of(core: &Core, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    match req.uri().path().trim_start_matches('/').strip_prefix("own/") {
        Some(name) => answer_own(core, name, req),
        None => answer_scheme(&core.store, req),
    }
}

/// The media type of an own file, by the extension asked for.
fn own_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "mp4" => "video/mp4",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// `<local id>.<ext>`: the item's own file, with ranges (a range is answered with at most `SCHEME_CHUNK` bytes, so a
/// large video starts at once and seeks). 404 when the item has no file here, or the file was moved or deleted. Never
/// cached: a file that is gone must not seem to be there.
fn answer_own(core: &Core, name: &str, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let Some((id, ext)) = name.split_once('.') else { return not_found() };
    let (Some(ctype), true) = (own_type(ext), !id.is_empty() && id.len() <= 18 && id.bytes().all(|b| b.is_ascii_digit())) else { return not_found() };
    let Ok(id) = id.parse::<i64>() else { return not_found() };
    let Some(file) = core.db.read(|db| db.own_file(id)).ok().flatten().map(PathBuf::from) else { return not_found() };
    // a result that is not checked yet still has `.part` after its type (`work.rs`): the check itself reads it here
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = name.strip_suffix(".part").unwrap_or(&name);
    if !name.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext)) {
        return not_found();
    }
    let Ok(meta) = std::fs::metadata(&file) else { return not_found() };
    if !meta.is_file() {
        return not_found();
    }
    let size = meta.len();
    let range = req.headers().get("Range").and_then(|v| v.to_str().ok());
    let base = || {
        Response::builder()
            .header("Content-Type", ctype)
            .header("Access-Control-Allow-Origin", "*")
            .header("Accept-Ranges", "bytes")
            .header("Cache-Control", "no-store")
    };
    let (res, body) = match parse_range(range, size) {
        RangeSpec::Full => (base().status(200).header("Content-Length", size.to_string()), Body::FileRange { path: file, start: 0, len: size }),
        RangeSpec::Partial { start, end } => {
            let end = end.min(start.saturating_add(SCHEME_CHUNK - 1));
            let len = end - start + 1;
            (
                base().status(206).header("Content-Range", format!("bytes {start}-{end}/{size}")).header("Content-Length", len.to_string()),
                Body::FileRange { path: file, start, len },
            )
        }
        RangeSpec::Unsatisfiable => (Response::builder().status(416).header("Content-Range", format!("bytes */{size}")), Body::Empty),
    };
    match read_body(&body) {
        Ok(bytes) => res.body(bytes).unwrap_or_else(|_| not_found()),
        Err(_) => not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use takes_core::types::MediaKind;

    fn store_with_proxy() -> (tempfile::TempDir, Store, String) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        let src = dir.path().join("clip.mp4");
        std::fs::write(&src, vec![7u8; 5 * 1024 * 1024]).unwrap();
        let hash = store.put_file(MediaKind::Proxy, &src).unwrap();
        (dir, store, hash.to_hex())
    }

    #[test]
    fn answers_ranges_in_chunks_and_ignores_the_query() {
        let (_dir, store, hex) = store_with_proxy();
        let req = Request::builder()
            .uri(format!("http://media.localhost/proxy/{hex}.mp4?o=3"))
            .header("Range", "bytes=0-")
            .body(vec![])
            .unwrap();
        let res = answer_scheme(&store, &req);
        assert_eq!(res.status(), 206);
        assert_eq!(res.headers()["Content-Range"], format!("bytes 0-{}/{}", SCHEME_CHUNK - 1, 5 * 1024 * 1024));
        assert_eq!(res.body().len() as u64, SCHEME_CHUNK);
    }

    #[test]
    fn references_are_served_with_cors_and_foreign_ref_paths_are_404() {
        let (dir, store, _hex) = store_with_proxy();
        let hex = store.put_ref_bytes(b"png bytes", "png").unwrap().to_hex();
        let req = Request::builder().uri(format!("http://media.localhost/ref/{hex}.png")).body(vec![]).unwrap();
        let res = answer_scheme(&store, &req);
        assert_eq!((res.status().as_u16(), res.headers()["Content-Type"].to_str().unwrap()), (200, "image/png"));
        assert_eq!(res.headers()["Access-Control-Allow-Origin"], "*");
        assert_eq!(res.body().as_slice(), b"png bytes");
        std::fs::write(dir.path().join("secret.png"), b"secret").unwrap();
        for uri in [
            "http://media.localhost/ref/../../secret.png".to_string(),
            "http://media.localhost/ref/..%2Fsecret.png".to_string(),
            format!("http://media.localhost/ref/{hex}.exe"),
            format!("http://media.localhost/ref/%2e%2e/{hex}.png"),
        ] {
            let req = Request::builder().uri(&uri).body(vec![]).unwrap();
            assert_eq!(answer_scheme(&store, &req).status(), 404, "{uri}");
        }
    }

    #[test]
    fn foreign_paths_are_404() {
        let (_dir, store, _hex) = store_with_proxy();
        for uri in [
            "http://media.localhost/..%2F..%2Fsecret",
            "http://media.localhost/proxy/../../x.mp4",
            "http://media.localhost/",
        ] {
            let req = Request::builder().uri(uri).body(vec![]).unwrap();
            assert_eq!(answer_scheme(&store, &req).status(), 404, "{uri}");
        }
    }
}
