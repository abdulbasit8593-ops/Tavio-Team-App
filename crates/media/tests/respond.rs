use std::path::PathBuf;
use takes_core::types::MediaKind;
use takes_media::*;

struct Fx {
    _dir: tempfile::TempDir,
    store: Store,
    src: PathBuf,
    hex: String,
    path: String,
}

fn fixture() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let src = dir.path().join("src.mp4");
    let bytes: Vec<u8> = (0..10_000).map(|i| (i % 251) as u8).collect();
    std::fs::write(&src, &bytes).unwrap();
    let h = store.put_file(MediaKind::Proxy, &src).unwrap();
    let hex = h.to_hex();
    let path = format!("proxy/{hex}.mp4");
    Fx { _dir: dir, store, src, hex, path }
}

fn req<'a>(path: &'a str, range: Option<&'a str>) -> MediaRequest<'a> {
    MediaRequest { path, range, if_none_match: None }
}

fn header<'a>(r: &'a MediaResponse, name: &str) -> &'a str {
    r.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("missing header {name}"))
}

#[test]
fn whole_file_and_a_range() {
    let f = fixture();
    let (store, path) = (&f.store, &f.path);
    let r = respond(store, &req(path, None), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Content-Length")), (200, "10000"));
    let r = respond(store, &req(path, Some("bytes=100-199")), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Content-Range"), header(&r, "Content-Length")), (206, "bytes 100-199/10000", "100"));
    assert_eq!(read_body(&r.body).unwrap(), (100..200).map(|i| (i % 251) as u8).collect::<Vec<_>>());
}

#[test]
fn answers_are_cut_to_the_chunk_limit() {
    let f = fixture();
    let r = respond(&f.store, &req(&f.path, Some("bytes=0-")), 4096);
    assert_eq!((r.status, header(&r, "Content-Range")), (206, "bytes 0-4095/10000"));
    assert_eq!(read_body(&r.body).unwrap().len(), 4096);
}

#[test]
fn caching_headers_and_304() {
    let f = fixture();
    let (store, path, hex) = (&f.store, &f.path, &f.hex);
    let r = respond(store, &req(path, None), NO_CHUNK_LIMIT);
    assert_eq!(header(&r, "ETag"), format!("\"{hex}\""));
    assert_eq!(header(&r, "Cache-Control"), "public, max-age=31536000, immutable");
    assert_eq!(header(&r, "Accept-Ranges"), "bytes");
    assert_eq!(header(&r, "Content-Type"), "video/mp4");
    let etag = format!("\"{hex}\"");
    let r = respond(store, &MediaRequest { path, range: None, if_none_match: Some(&etag) }, NO_CHUNK_LIMIT);
    assert_eq!((r.status, &r.body), (304, &Body::Empty));
    assert_eq!(header(&r, "ETag"), etag);
}

#[test]
fn a_start_past_the_end_is_416() {
    let f = fixture();
    let r = respond(&f.store, &req(&f.path, Some("bytes=10000-")), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Content-Range")), (416, "bytes */10000"));
}

#[test]
fn only_store_paths_are_served() {
    let f = fixture();
    let hex = &f.hex;
    let upper = format!("proxy/{}.mp4", hex.to_uppercase());
    let short = format!("proxy/{}.mp4", &hex[..31]);
    let wrong_ext = format!("proxy/{hex}.webp");
    let wrong_dir = format!("poster/{hex}.mp4");
    let extra = format!("proxy/{hex}.mp4/extra");
    let backslash = format!("proxy{}{hex}.mp4", char::from(92u8));
    for p in ["", "../secret.txt", "proxy/../../x.mp4", "C:/Windows/win.ini", "/etc/passwd", &upper, &short, &wrong_ext, &wrong_dir, &extra, &backslash] {
        assert_eq!(respond(&f.store, &req(p, None), NO_CHUNK_LIMIT).status, 404, "{p}");
    }
}

#[test]
fn a_missing_file_is_404() {
    let f = fixture();
    let p = format!("proxy/{}.mp4", "0".repeat(32));
    assert_eq!(respond(&f.store, &req(&p, None), NO_CHUNK_LIMIT).status, 404);
}

#[test]
fn put_is_content_addressed() {
    let f = fixture();
    let store = &f.store;
    let a = store.put_file(MediaKind::Proxy, &f.src).unwrap();
    let b = store.put_file(MediaKind::Proxy, &f.src).unwrap();
    assert_eq!(a, b);
    let hex = a.to_hex();
    assert!(store.path(MediaKind::Proxy, a).ends_with(std::path::Path::new("proxy").join(&hex[..2]).join(format!("{hex}.mp4"))));
    assert!(store.exists(MediaKind::Proxy, a));
}

fn ref_fixture() -> (tempfile::TempDir, Store, String) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let hex = store.put_ref_bytes(b"\x89PNG not really", "png").unwrap().to_hex();
    (dir, store, hex)
}

#[test]
fn a_reference_file_is_served_with_its_content_type_and_cors() {
    let (_dir, store, hex) = ref_fixture();
    let r = respond(&store, &req(&format!("ref/{hex}.png"), None), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Content-Type"), header(&r, "Access-Control-Allow-Origin")), (200, "image/png", "*"));
    assert_eq!(read_body(&r.body).unwrap(), b"\x89PNG not really");
    let r = respond(&store, &req(&format!("ref/{hex}.png"), Some("bytes=1-3")), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Access-Control-Allow-Origin")), (206, "*"));
    let etag = format!("\"{hex}\"");
    let p = format!("ref/{hex}.png");
    let r = respond(&store, &MediaRequest { path: &p, range: None, if_none_match: Some(&etag) }, NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Access-Control-Allow-Origin")), (304, "*"));
}

#[test]
fn only_the_stored_extension_of_a_reference_is_served() {
    let (_dir, store, hex) = ref_fixture();
    // Same hash under another valid extension: nothing is stored there.
    assert_eq!(respond(&store, &req(&format!("ref/{hex}.jpg"), None), NO_CHUNK_LIMIT).status, 404);
    // An extension outside ref_ext, even when such a file exists on disk beside it.
    let exe = store.ref_path(takes_core::types::Hash128::from_hex(&hex).unwrap(), "exe");
    std::fs::write(&exe, b"MZ").unwrap();
    for p in [
        format!("ref/{hex}.exe"),
        format!("ref/{hex}.PNG"),
        format!("ref/{hex}.png.exe"),
        format!("ref/{hex}"),
        format!("ref/{hex}."),
        format!("ref/{}.png", &hex[..31]),
        format!("ref/{}.png", hex.to_uppercase()),
        format!("ref/../{hex}.png"),
        format!("ref/../ref/{hex}.png"),
        format!("ref/sub/{hex}.png"),
        format!("ref//{hex}.png"),
        format!("ref/{hex}.png/extra"),
        format!("ref{}{hex}.png", char::from(92u8)),
        format!("/ref/{hex}.png"),
        format!("Ref/{hex}.png"),
        "ref/".to_string(),
        "ref".to_string(),
        "ref/..%2F..%2Fsecret.png".to_string(),
        format!("ref/{}.png", "0".repeat(32)),
    ] {
        assert_eq!(respond(&store, &req(&p, None), NO_CHUNK_LIMIT).status, 404, "{p}");
    }
}

#[test]
fn poster_answers_carry_the_cors_header() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let hex = store.put_bytes(MediaKind::Poster, b"RIFFxxxxWEBP").unwrap().to_hex();
    let r = respond(&store, &req(&format!("poster/{hex}.webp"), None), NO_CHUNK_LIMIT);
    assert_eq!((r.status, header(&r, "Access-Control-Allow-Origin")), (200, "*"));
}

#[test]
fn put_ref_bytes_refuses_unknown_extensions() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    for ext in ["exe", "PNG", "", "../x", "png/../../x", "gif"] {
        assert!(store.put_ref_bytes(b"x", ext).is_err(), "{ext}");
    }
    assert!(!dir.path().join("store").join("ref").exists());
}
