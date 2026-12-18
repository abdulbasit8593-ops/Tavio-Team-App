//! App updates through the team server: the update check and the release files route (phase 7). Both are public.
//! The files route is the dangerous one: it must never serve anything outside the releases folder.
mod common;

use std::fs;
use std::path::Path;

use common::*;
use takes_server::http::updates::valid_name;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PUBLIC: &str = "https://takes.example.com";
const SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHRlc3Qgc2lnbmF0dXJl";

struct Folder {
    /// Holds `releases/` and, next to it, files no request may ever get.
    root: tempfile::TempDir,
}

impl Folder {
    fn new() -> Folder {
        let root = tempfile::tempdir().expect("a temp folder");
        fs::create_dir(root.path().join("releases")).unwrap();
        fs::write(root.path().join("outside.exe"), b"TOP-SECRET-OUTSIDE").unwrap();
        fs::write(root.path().join("secret.json"), b"TOP-SECRET-OUTSIDE").unwrap();
        Folder { root }
    }
    fn dir(&self) -> std::path::PathBuf {
        self.root.path().join("releases")
    }
    fn put(&self, name: &str, bytes: &[u8]) {
        fs::write(self.dir().join(name), bytes).unwrap();
    }
    fn latest(&self, text: &str) {
        self.put("latest.json", text.as_bytes());
    }
    /// A `latest.json` for a Windows installer of `version`, with the platform's `url` as given (JSON-escaped here).
    fn release(&self, version: &str, url: &str) {
        let url = serde_json::to_string(url).unwrap();
        self.latest(&format!(
            r#"{{"version":"{version}","notes":"New things.","pub_date":"2026-11-01T10:00:00Z","platforms":{{"windows-x86_64":{{"url":{url},"signature":"{SIG}\n"}}}}}}"#
        ));
    }
}

async fn app_in(dir: Option<&Path>) -> TestApp {
    let dir = dir.map(Path::to_path_buf);
    app_with(move |c| {
        c.releases_dir = dir;
        c.public_url = PUBLIC.to_string();
    })
    .await
}

fn update_path(target: &str, arch: &str, version: &str) -> String {
    format!("/v1/app/update/{target}/{arch}/{version}")
}

async fn check(t: &TestApp, current: &str) -> (StatusCode, Value) {
    t.get(None, &update_path("windows", "x86_64", current)).await
}

/// A request with the path exactly as written (no client-side clean-up of `..` or `%2e`): status and body.
async fn raw_get(t: &TestApp, path: &str) -> (u16, Vec<u8>) {
    let addr = t.base.trim_start_matches("http://");
    let mut s = tokio::net::TcpStream::connect(addr).await.expect("connect");
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut all = Vec::new();
    s.read_to_end(&mut all).await.unwrap();
    let split = all.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4).unwrap_or(all.len());
    let head = String::from_utf8_lossy(&all[..split]).into_owned();
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, all[split..].to_vec())
}

fn no_leak(body: &[u8], folder: &Folder) {
    let text = String::from_utf8_lossy(body);
    assert!(!text.contains("TOP-SECRET-OUTSIDE"), "an outside file leaked: {text}");
    let root = folder.root.path().to_string_lossy().replace('\\', "/");
    let plain = text.replace('\\', "/");
    assert!(!plain.contains(&root), "a path is in the answer: {text}");
    assert!(!text.contains("releases"), "a folder name is in the answer: {text}");
}

// ---------- the update check ----------

#[tokio::test]
async fn no_releases_folder_set_means_no_update() {
    let t = app_in(None).await;
    let (s, b) = check(&t, "0.1.0").await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(b, Value::Null);
    let (s, _, _) = t.get_raw(None, "/v1/app/files/setup.exe").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn no_latest_json_means_no_update() {
    let f = Folder::new();
    let t = app_in(Some(&f.dir())).await;
    assert_eq!(check(&t, "0.1.0").await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn nothing_newer_means_no_update_and_semver_decides() {
    let f = Folder::new();
    f.put("Takes_0.1.10_x64-setup.exe", b"installer");
    f.release("0.1.10", "Takes_0.1.10_x64-setup.exe");
    let t = app_in(Some(&f.dir())).await;
    for current in ["0.1.10", "0.1.11", "0.2.0", "1.0.0", "v0.1.10"] {
        assert_eq!(check(&t, current).await.0, StatusCode::NO_CONTENT, "{current}");
    }
    // 0.1.10 is newer than 0.1.9 (not compared as text)
    for current in ["0.1.9", "0.1.2", "0.1.0", "0.0.99", "v0.1.9"] {
        let (s, b) = check(&t, current).await;
        assert_eq!(s, StatusCode::OK, "{current}");
        assert_eq!(b["version"], "0.1.10");
    }
    // a pre-release of the published version is older than it
    assert_eq!(check(&t, "0.1.10-beta.1").await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_version_that_is_not_one_is_refused() {
    let f = Folder::new();
    f.release("0.2.0", "Takes_0.2.0_x64-setup.exe");
    let t = app_in(Some(&f.dir())).await;
    let (s, b) = check(&t, "banana").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(b.to_string().contains("bad_version"), "{b}");
}

#[tokio::test]
async fn an_installer_not_copied_yet_is_not_offered() {
    let f = Folder::new();
    f.release("0.2.0", "Takes_0.2.0_x64-setup.exe"); // latest.json is there, the installer is not
    let t = app_in(Some(&f.dir())).await;
    assert_eq!(check(&t, "0.1.0").await.0, StatusCode::NO_CONTENT);
    f.put("Takes_0.2.0_x64-setup.exe", b"installer");
    assert_eq!(check(&t, "0.1.0").await.0, StatusCode::OK);
    // a folder with the installer's name is not an installer either
    fs::remove_file(f.dir().join("Takes_0.2.0_x64-setup.exe")).unwrap();
    fs::create_dir(f.dir().join("Takes_0.2.0_x64-setup.exe")).unwrap();
    assert_eq!(check(&t, "0.1.0").await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn an_unknown_target_or_arch_means_no_update() {
    let f = Folder::new();
    f.put("Takes_0.2.0_x64-setup.exe", b"installer");
    f.release("0.2.0", "Takes_0.2.0_x64-setup.exe");
    let t = app_in(Some(&f.dir())).await;
    for (target, arch) in [("linux", "x86_64"), ("darwin", "aarch64"), ("windows", "aarch64"), ("windows", "i686"), ("windows", "x64"), ("Windows", "x86_64")] {
        assert_eq!(t.get(None, &update_path(target, arch, "0.1.0")).await.0, StatusCode::NO_CONTENT, "{target}-{arch}");
    }
    let long = "a".repeat(40);
    for (target, arch) in [("win%20dows", "x86_64"), ("windows", "x86-64"), (long.as_str(), "x86_64"), ("windows", "%5c")] {
        let (s, _) = t.get(None, &update_path(target, arch, "0.1.0")).await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{target}-{arch}");
    }
    // dot segments sent as they are (a client would clean them up): never a path, never an answer with a body
    for path in ["/v1/app/update/%2e%2e/x86_64/0.1.0", "/v1/app/update/windows/..%5c/0.1.0", "/v1/app/update/win%2fdows/x86_64/0.1.0"] {
        let (s, body) = raw_get(&t, path).await;
        assert!(matches!(s, 204 | 400 | 404), "{path} answered {s}");
        no_leak(&body, &f);
    }
}

#[tokio::test]
async fn a_newer_version_answers_what_the_updater_reads() {
    let f = Folder::new();
    f.put("Takes_0.2.0_x64-setup.exe", b"installer");
    f.release("0.2.0", "Takes_0.2.0_x64-setup.exe");
    let t = app_in(Some(&f.dir())).await;
    let res = t.http.get(format!("{}{}", t.base, update_path("windows", "x86_64", "0.1.0"))).send().await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["cache-control"], "no-store");
    let b: Value = res.json().await.unwrap();
    assert_eq!(
        b,
        json!({
            "version": "0.2.0",
            "notes": "New things.",
            "pub_date": "2026-11-01T10:00:00Z",
            "url": format!("{PUBLIC}/v1/app/files/Takes_0.2.0_x64-setup.exe"),
            "signature": SIG,
        })
    );
}

#[tokio::test]
async fn a_bare_file_name_gets_the_public_address_and_a_full_url_is_kept() {
    let f = Folder::new();
    f.put("Takes_0.2.0_x64-setup.exe", b"installer");
    let t = app_in(Some(&f.dir())).await;
    let own = format!("{PUBLIC}/v1/app/files/Takes_0.2.0_x64-setup.exe");
    for url in ["Takes_0.2.0_x64-setup.exe", "/v1/app/files/Takes_0.2.0_x64-setup.exe", own.as_str()] {
        f.release("0.2.0", url);
        let (s, b) = check(&t, "0.1.0").await;
        assert_eq!(s, StatusCode::OK, "{url}");
        assert_eq!(b["url"], own, "{url}");
    }
    // a full address elsewhere is kept as it is (the signature is what protects the app)
    f.release("0.2.0", "https://downloads.example.org/x/Takes.exe");
    let (s, b) = check(&t, "0.1.0").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["url"], "https://downloads.example.org/x/Takes.exe");
    // a public address with a trailing slash does not double it
    let dir = f.dir();
    let t2 = app_with(move |c| {
        c.releases_dir = Some(dir);
        c.public_url = format!("{PUBLIC}/");
    })
    .await;
    f.release("0.2.0", "Takes_0.2.0_x64-setup.exe");
    assert_eq!(check(&t2, "0.1.0").await.1["url"], own);
}

#[tokio::test]
async fn a_url_in_latest_json_cannot_name_a_path_outside_the_folder() {
    let f = Folder::new();
    let t = app_in(Some(&f.dir())).await;
    for url in ["../outside.exe", "..\\outside.exe", "sub/outside.exe", "/etc/passwd", "C:\\Windows\\x.exe", "nul.exe", "x.txt", ""] {
        f.release("0.2.0", url);
        let (s, b) = check(&t, "0.1.0").await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{url}: {b}");
    }
}

#[tokio::test]
async fn a_broken_latest_json_means_no_update_and_names_no_path() {
    let f = Folder::new();
    let t = app_in(Some(&f.dir())).await;
    let cases = [
        "{not json",
        "",
        "[]",
        r#"{"version":"banana","platforms":{}}"#,
        r#"{"notes":"no version"}"#,
        r#"{"version":"0.2.0","platforms":{"windows-x86_64":{"url":"a.exe"}}}"#, // no signature
        r#"{"version":"0.2.0"}"#,                                                  // no platforms
    ];
    for text in cases {
        f.latest(text);
        let res = t.http.get(format!("{}{}", t.base, update_path("windows", "x86_64", "0.1.0"))).send().await.unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT, "{text:?}");
        assert!(res.bytes().await.unwrap().is_empty(), "{text:?}");
    }
    // a latest.json that is a folder cannot be read: also nothing, and no path
    fs::remove_file(f.dir().join("latest.json")).unwrap();
    fs::create_dir(f.dir().join("latest.json")).unwrap();
    let res = t.http.get(format!("{}{}", t.base, update_path("windows", "x86_64", "0.1.0"))).send().await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    no_leak(&res.bytes().await.unwrap(), &f);
}

#[tokio::test]
async fn a_byte_order_mark_and_a_bad_date_are_handled() {
    let f = Folder::new();
    f.put("Takes_0.2.0_x64-setup.exe", b"installer");
    f.latest(&format!(
        "\u{feff}{{\"version\":\"0.2.0\",\"pub_date\":\"yesterday\",\"platforms\":{{\"windows-x86_64\":{{\"url\":\"Takes_0.2.0_x64-setup.exe\",\"signature\":\"{SIG}\"}}}}}}"
    ));
    let t = app_in(Some(&f.dir())).await;
    let (s, b) = check(&t, "0.1.0").await;
    assert_eq!(s, StatusCode::OK);
    // the updater refuses the whole answer over a date it cannot read, so it is left out
    assert!(b.get("pub_date").is_none(), "{b}");
    assert_eq!(b["notes"], "");
    assert_eq!(b["version"], "0.2.0");
}

#[tokio::test]
async fn the_update_routes_need_no_sign_in() {
    let f = Folder::new();
    f.put("Takes_0.2.0_x64-setup.exe", b"installer");
    f.release("0.2.0", "Takes_0.2.0_x64-setup.exe");
    let t = app_in(Some(&f.dir())).await;
    assert_eq!(t.get(None, &update_path("windows", "x86_64", "0.1.0")).await.0, StatusCode::OK);
    assert_eq!(t.get(Some("not-a-real-token"), &update_path("windows", "x86_64", "0.1.0")).await.0, StatusCode::OK);
    let (s, _, bytes) = t.get_raw(None, "/v1/app/files/Takes_0.2.0_x64-setup.exe").await;
    assert_eq!((s, bytes.as_slice()), (StatusCode::OK, b"installer".as_slice()));
    let (s, _, _) = t.get_raw(Some("not-a-real-token"), "/v1/app/files/Takes_0.2.0_x64-setup.exe").await;
    assert_eq!(s, StatusCode::OK);
}

// ---------- the files route ----------

#[tokio::test]
async fn a_file_streams_with_the_right_bytes_and_length() {
    let f = Folder::new();
    // bigger than one stream chunk
    let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    f.put("Takes_0.2.0_x64-setup.exe", &big);
    f.put("Takes_0.2.0_x64-setup.exe.sig", SIG.as_bytes());
    f.put("empty.zip", b"");
    let t = app_in(Some(&f.dir())).await;

    let res = t.http.get(format!("{}/v1/app/files/Takes_0.2.0_x64-setup.exe", t.base)).send().await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-length"], big.len().to_string());
    assert_eq!(res.headers()["content-type"], "application/octet-stream");
    assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    assert_eq!(res.headers()["cache-control"], "no-cache");
    assert!(res.headers()["content-disposition"].to_str().unwrap().contains("Takes_0.2.0_x64-setup.exe"));
    assert_eq!(res.bytes().await.unwrap().as_ref(), big.as_slice());

    let res = t.http.get(format!("{}/v1/app/files/Takes_0.2.0_x64-setup.exe.sig", t.base)).send().await.unwrap();
    assert_eq!(res.headers()["content-type"], "text/plain; charset=utf-8");
    assert_eq!(res.text().await.unwrap(), SIG);

    let (s, _, body) = t.get_raw(None, "/v1/app/files/empty.zip").await;
    assert_eq!((s, body.len()), (StatusCode::OK, 0));
}

#[tokio::test]
async fn a_missing_file_and_a_folder_are_the_same_404_with_no_path_and_a_link_is_not_followed() {
    let f = Folder::new();
    fs::create_dir(f.dir().join("folder.exe")).unwrap();
    let t = app_in(Some(&f.dir())).await;
    let mut seen = Vec::new();
    for path in ["/v1/app/files/missing.exe", "/v1/app/files/folder.exe"] {
        let (s, bytes) = raw_get(&t, path).await;
        assert_eq!(s, 404, "{path}");
        no_leak(&bytes, &f);
        seen.push(bytes);
    }
    assert_eq!(seen[0], seen[1], "a folder and a missing file must look the same");

    // a link to a file outside the folder is never followed (a machine may refuse to make links)
    let link = f.dir().join("link.exe");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(f.root.path().join("outside.exe"), &link).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(f.root.path().join("outside.exe"), &link).is_ok();
    if made {
        let (s, bytes) = raw_get(&t, "/v1/app/files/link.exe").await;
        assert_eq!(s, 404);
        no_leak(&bytes, &f);
    } else {
        eprintln!("note: this machine would not make a symbolic link, so the link case did not run");
    }
}

#[tokio::test]
async fn a_path_that_leaves_the_folder_is_never_served() {
    let f = Folder::new();
    f.put("ok.exe", b"fine");
    let t = app_in(Some(&f.dir())).await;
    let attacks = [
        "/v1/app/files/../outside.exe",
        "/v1/app/files/..%2foutside.exe",
        "/v1/app/files/..%2Foutside.exe",
        "/v1/app/files/%2e%2e/outside.exe",
        "/v1/app/files/%2e%2e%2foutside.exe",
        "/v1/app/files/%2E%2E%2Foutside.exe",
        "/v1/app/files/..%5coutside.exe",
        "/v1/app/files/..%5Coutside.exe",
        "/v1/app/files/..\\outside.exe",
        "/v1/app/files/%2e%2e%5coutside.exe",
        "/v1/app/files/%252e%252e%252foutside.exe",
        "/v1/app/files/..%c0%afoutside.exe",
        "/v1/app/files/..%00.exe",
        "/v1/app/files/ok.exe%00.txt",
        "/v1/app/files/ok.exe%00",
        "/v1/app/files//outside.exe",
        "/v1/app/files/%2fetc%2fpasswd",
        "/v1/app/files/%5cWindows%5cwin.ini",
        "/v1/app/files/C:%5coutside.exe",
        "/v1/app/files/C%3a%5coutside.exe",
        "/v1/app/files/ok.exe::$DATA",
        "/v1/app/files/ok.exe:stream",
        "/v1/app/files/ok.exe%3astream",
        "/v1/app/files/ok.exe.",
        "/v1/app/files/ok.exe%20",
        "/v1/app/files/ok.exe%2e",
        "/v1/app/files/OK~1.EXE",
        "/v1/app/files/%2e%2e",
        "/v1/app/files/..",
        "/v1/app/files/.",
        "/v1/app/files/",
        "/v1/app/files",
        "/v1/app/files/..%2fsecret.json",
        "/v1/app/files/ok.exe/../../outside.exe",
        "/v1/app/files/ok.exe%2f..%2f..%2foutside.exe",
        "/v1/app/files/%EF%BC%8E%EF%BC%8E%EF%BC%8Foutside.exe",
    ];
    for path in attacks {
        let (s, bytes) = raw_get(&t, path).await;
        assert!(matches!(s, 400 | 404 | 405), "{path} answered {s}");
        no_leak(&bytes, &f);
    }
    // the good name still works, so the checks above are not just a broken route
    assert_eq!(raw_get(&t, "/v1/app/files/ok.exe").await, (200, b"fine".to_vec()));
}

#[tokio::test]
async fn windows_device_names_and_other_extensions_are_refused() {
    let f = Folder::new();
    // even if such files were in the folder, they are not served
    for name in ["nul.exe", "aux.zip", "plain.txt", "plain.dll", "plain", "script.bat", "page.html", "x.exe.txt", "x.ps1"] {
        let _ = fs::write(f.dir().join(name), b"TOP-SECRET-OUTSIDE");
    }
    let t = app_in(Some(&f.dir())).await;
    let bad = [
        "CON", "con", "NUL", "nul", "PRN", "AUX", "COM1", "com9", "LPT1", "lpt9", "CON.exe", "con.exe", "NUL.sig", "nul.zip", "COM1.exe",
        "com1.sig", "LPT1.msi", "lpt1.exe", "Nul.Exe", "con.tar.gz", "aux.json", "con.txt", "com1.", "prn.msi", "nul.exe", "aux.zip",
        "plain.txt", "plain.dll", "plain", "script.bat", "page.html", "x.exe.txt", "x.ps1", ".exe", ".hidden.exe", "-dash.exe", "_under.exe",
    ];
    for name in bad {
        let (s, bytes) = raw_get(&t, &format!("/v1/app/files/{name}")).await;
        assert_eq!(s, 404, "{name}");
        no_leak(&bytes, &f);
        assert!(!valid_name(name), "{name} passes the name check");
    }
    // a name over 128 characters
    let long = format!("{}.exe", "a".repeat(125));
    assert_eq!(long.len(), 129);
    assert_eq!(raw_get(&t, &format!("/v1/app/files/{long}")).await.0, 404);
    assert!(!valid_name(&long));
    assert!(valid_name(&format!("{}.exe", "a".repeat(124))));
    // fine names, including look-alikes of device names
    for name in ["Takes_0.2.0_x64-setup.exe", "a.sig", "console.exe", "com10.exe", "lpt.exe", "communal.zip", "nulled.exe", "latest.json", "A.MSI"] {
        assert!(valid_name(name), "{name}");
    }
}

#[test]
fn the_name_check_alone_holds_against_every_odd_character() {
    for bad in ["", "..", ".", "a/b.exe", "a\\b.exe", "a b.exe", "a:b.exe", "a*b.exe", "a?b.exe", "a\0b.exe", "é.exe", "a\u{202e}.exe", "a..exe", "..a.exe", "a.exe\n", "a%2e.exe"] {
        assert!(!valid_name(bad), "{bad:?}");
    }
}
