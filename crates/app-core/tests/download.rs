mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{core, gen_view, generate_text, local_project, project_view, synced_core, FakeRemote};
use takes_app_core::{safe_folder_name, Core, SyncEngine};
use takes_client_db::NewGeneration;
use takes_core::types::{Hash128, MediaKind, Resolution, Status};

#[test]
fn folder_names_windows_accepts() {
    for (raw, want) in [
        ("Joint drops UGC", "Joint drops UGC"),
        ("a/b:c", "a_b_c"),
        ("CON", "CON_"),
        ("nul.txt", "nul_.txt"), // P10
        ("com1", "com1_"),
        ("Lpt9.log", "Lpt9_.log"),
        ("console", "console"),
        ("dots. ", "dots"),
        ("", "Project"),
        ("  ", "Project"),
        ("q?*|<>\"\\", "q_______"),
        ("tab\there", "tab_here"),
    ] {
        assert_eq!(safe_folder_name(raw), want, "{raw:?}");
    }
    assert_eq!(safe_folder_name(&"x".repeat(200)).chars().count(), 80);
    // The reserved-name fix adds a character; the cap still holds.
    let long = format!("nul.{}", "y".repeat(100));
    let fixed = safe_folder_name(&long);
    assert_eq!(fixed.chars().count(), 80);
    assert!(fixed.starts_with("nul_.yy"));
}

fn generation(project_id: i64, status: Status, proxy: Option<Hash128>) -> NewGeneration {
    NewGeneration {
        project_id,
        created_at: 1_794_000_000,
        status,
        progress: 100,
        mode: "text".into(),
        prompt: "p".into(),
        params_json: "{}".into(),
        width: 480,
        height: 854,
        duration_ms: 5000,
        resolution: Resolution::P480,
        has_audio: true,
        downloaded: false,
        error_code: None,
        error_reason: None,
        poster: None,
        preview: None,
        proxy,
        thumbhash: None,
        model: "seedance-2.5".into(),
        refs: vec![],
    }
}

#[test]
fn download_copies_the_proxy_and_marks_the_video() {
    let (dir, core) = core();
    let pid = core.project_create("a/b:c", 1).unwrap().id;
    let proxy = core.store.put_bytes(MediaKind::Proxy, b"video bytes").unwrap();
    core.db
        .write(|db| {
            db.insert_generations(&[
                generation(pid, Status::Done, Some(proxy)),
                generation(pid, Status::Running, None),
                generation(pid, Status::Done, Some(Hash128([9; 16]))),
            ])
        })
        .unwrap();
    let want = dir.path().join("dl").join("Tavio Generator").join("a_b_c").join("2026-11-07_0220_1.mp4");
    let got = core.download(1, 300).unwrap();
    assert_eq!(std::path::PathBuf::from(&got), want);
    assert_eq!(std::fs::read(&want).unwrap(), b"video bytes");
    let row = &core.rows(&[1]).unwrap()[0];
    assert_eq!((row.downloaded, row.download_path.as_deref()), (true, Some(got.as_str())));
    // Again: the same path, one file, no leftovers.
    assert_eq!(core.download(1, 300).unwrap(), got);
    assert_eq!(std::fs::read_dir(want.parent().unwrap()).unwrap().count(), 1);
    // Another offset names another time.
    assert!(core.download(1, -480).unwrap().ends_with("2026-11-06_1320_1.mp4"));

    assert_eq!(core.download(2, 0).unwrap_err(), "Only finished videos can be downloaded.");
    assert_eq!(core.download(3, 0).unwrap_err(), "This video is not on this computer yet.");
    assert!(core.download(99, 0).is_err());
}

#[test]
fn a_proxy_deleted_from_the_store_is_not_on_this_computer() {
    let (_dir, core) = core();
    let pid = core.project_create("P", 1).unwrap().id;
    let proxy = core.store.put_bytes(MediaKind::Proxy, b"x").unwrap();
    core.db.write(|db| db.insert_generations(&[generation(pid, Status::Done, Some(proxy))])).unwrap();
    std::fs::remove_file(core.store.path(MediaKind::Proxy, proxy)).unwrap();
    assert_eq!(core.download(1, 0).unwrap_err(), "This video is not on this computer yet.");
}

fn one_done(core: &takes_app_core::Core, project: &str, bytes: &[&[u8]]) {
    let pid = core.project_create(project, 1).unwrap().id;
    let rows: Vec<_> = bytes
        .iter()
        .map(|b| generation(pid, Status::Done, Some(core.store.put_bytes(MediaKind::Proxy, b).unwrap())))
        .collect();
    core.db.write(|db| db.insert_generations(&rows)).unwrap();
}

#[test]
fn concurrent_downloads_into_one_folder_each_get_their_own_bytes() {
    let (_dir, core) = core();
    let a = vec![1u8; 3_000_000];
    let b = vec![2u8; 3_000_000];
    one_done(&core, "P", &[&a, &b]);
    let core = std::sync::Arc::new(core);
    let handles: Vec<_> = [1i64, 2, 1, 2, 1, 2]
        .into_iter()
        .map(|id| {
            let core = core.clone();
            std::thread::spawn(move || (id, core.download(id, 0).unwrap()))
        })
        .collect();
    for h in handles {
        let (id, path) = h.join().unwrap();
        let want = if id == 1 { &a } else { &b };
        assert_eq!(&std::fs::read(path).unwrap(), want);
    }
    let folder = core.downloads.join("Tavio Generator").join("P");
    let names: Vec<_> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|n| !n.starts_with(".tmp")));
}

#[test]
fn a_long_project_name_gives_a_capped_folder() {
    let (_dir, core) = core();
    let name = "n".repeat(60);
    one_done(&core, &name, &[b"v"]);
    let path = std::path::PathBuf::from(core.download(1, 0).unwrap());
    assert_eq!(path.parent().unwrap().file_name().unwrap().to_string_lossy().chars().count(), 60);
    assert!(path.is_file());
}

#[test]
fn an_existing_file_is_overwritten_and_a_missing_downloads_folder_is_created() {
    let (_dir, core) = core();
    one_done(&core, "P", &[b"new bytes"]);
    std::fs::remove_dir_all(&core.downloads).unwrap();
    let path = std::path::PathBuf::from(core.download(1, 0).unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), b"new bytes");
    std::fs::write(&path, b"old and longer content").unwrap();
    assert_eq!(std::path::PathBuf::from(core.download(1, 0).unwrap()), path);
    assert_eq!(std::fs::read(&path).unwrap(), b"new bytes");
}

// ---------- the name: the server's short id, else the local id ----------

fn pull(core: &Arc<Core>) {
    SyncEngine::new(core.clone(), Arc::new(|_| {})).pull_once().unwrap();
}

fn local_id_of(core: &Core, server_id: &str) -> i64 {
    core.db
        .read(|db| Ok(db.conn().query_row("SELECT id FROM generations WHERE server_id = ?1", [server_id], |r| r.get(0))?))
        .unwrap()
}

/// The file names in `folder`, sorted.
fn names(folder: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}

/// A finished video on the fake server, made at epoch millisecond 1_794_000_000_000 (2026-11-07 02:20 at UTC+5).
fn finished_view(fake: &FakeRemote, id: &str, project: &str, short_id: &str, last_frame: bool) {
    let mut v = gen_view(id, project, 1_794_000_000_000);
    v.short_id = short_id.into();
    (v.state, v.progress) = (2, 100);
    if last_frame {
        v.params.insert("return_last_frame".into(), true.into());
    }
    fake.push(v);
    fake.set_original(id, format!("original of {id}").as_bytes());
}

#[test]
fn a_video_from_the_server_is_named_with_its_short_id_and_its_last_frame_follows() {
    let fake = FakeRemote::new();
    let s = fake.push_project(project_view("S1", "Spring ads", 1)).id;
    finished_view(&fake, "0d1f6c2a-5b7e-4c1d-9f00-aa11bb22cc33", &s, "g1a", true);
    fake.set_last_frame("0d1f6c2a-5b7e-4c1d-9f00-aa11bb22cc33", b"the last frame");
    let (_d, core) = synced_core(&fake);
    pull(&core);
    let id = local_id_of(&core, "0d1f6c2a-5b7e-4c1d-9f00-aa11bb22cc33");
    assert_ne!(id.to_string(), "g1a");

    let path = PathBuf::from(core.download(id, 300).unwrap());
    let folder = core.downloads.join(&core.app_name).join("Spring ads");
    assert_eq!(path, folder.join("2026-11-07_0220_g1a.mp4"), "the short id its Drive archive files carry, not the local id {id}");
    assert_eq!(std::fs::read(&path).unwrap(), b"original of 0d1f6c2a-5b7e-4c1d-9f00-aa11bb22cc33");
    assert_eq!(std::fs::read(folder.join("2026-11-07_0220_g1a_last.jpg")).unwrap(), b"the last frame", "the last frame beside it, same name");
    assert_eq!(names(&folder), ["2026-11-07_0220_g1a.mp4", "2026-11-07_0220_g1a_last.jpg"]);
    let row = &core.rows(&[id]).unwrap()[0];
    assert_eq!((row.downloaded, row.download_path.as_deref()), (true, path.to_str()));
    // again: the same two files, nothing new
    assert_eq!(PathBuf::from(core.download(id, 300).unwrap()), path);
    assert_eq!(names(&folder).len(), 2);
}

#[test]
fn a_video_made_here_takes_the_short_id_the_server_gave_it() {
    let fake = FakeRemote::new();
    let (_d, core) = synced_core(&fake);
    let pid = local_project(&core, "Clinic story");
    let id = generate_text(&core, pid, "a dog runs on the beach", "9:16", 1_794_000_000);
    let eng = SyncEngine::new(core.clone(), Arc::new(|_| {}));
    assert_eq!(eng.drain_once(1_794_000_001).unwrap().sent, 1);
    let key: String =
        core.db.read(|db| Ok(db.conn().query_row("SELECT client_key FROM generations WHERE id = ?1", [id], |r| r.get(0))?)).unwrap();
    let sent = fake.by_key(&key).expect("the server has it");
    assert!(sent.short_id.starts_with('g') && sent.short_id != id.to_string(), "{}", sent.short_id);
    let (poster, preview, proxy) = (fake.add_media(b"p"), fake.add_media(b"v"), fake.add_media(b"x"));
    fake.finish(&key, &poster, &preview, &proxy);
    fake.set_original(&sent.id, b"the original");
    pull(&core);

    let path = PathBuf::from(core.download(id, 0).unwrap());
    assert_eq!(path.file_name().unwrap().to_string_lossy(), format!("2026-11-06_2120_{}.mp4", sent.short_id));
    assert_eq!(std::fs::read(&path).unwrap(), b"the original");
}

#[test]
fn without_a_usable_short_id_the_local_id_names_the_file() {
    let fake = FakeRemote::new();
    let s = fake.push_project(project_view("S1", "Spring ads", 1)).id;
    // a row the server sent before short ids were kept here, and short ids no server makes: never part of a file name
    let long = "g".repeat(33);
    let odd: [&str; 8] = ["", "../g1", r"g1\..\x", "g 1", "g1:x", "g1.mp4", "g1\u{e9}", &long];
    for (n, short) in odd.iter().enumerate() {
        finished_view(&fake, &format!("G{n}"), &s, short, false);
    }
    let (_d, core) = synced_core(&fake);
    pull(&core);
    let folder = core.downloads.join(&core.app_name).join("Spring ads");
    for (n, short) in odd.iter().enumerate() {
        let id = local_id_of(&core, &format!("G{n}"));
        let path = PathBuf::from(core.download(id, 300).unwrap());
        assert_eq!(path, folder.join(format!("2026-11-07_0220_{id}.mp4")), "short id {short:?}");
    }
    assert_eq!(names(&folder).len(), odd.len(), "{:?}", names(&folder));

    // a video made on this computer only (no server id) keeps its local id, in the same folder
    let pid = core.db.read(|db| Ok(db.conn().query_row("SELECT id FROM projects WHERE server_id = ?1", [&s], |r| r.get::<_, i64>(0))?)).unwrap();
    let proxy = core.store.put_bytes(MediaKind::Proxy, b"made here").unwrap();
    core.db.write(|db| db.insert_generations(&[generation(pid, Status::Done, Some(proxy))])).unwrap();
    let mine = core.db.read(|db| Ok(db.conn().query_row("SELECT MAX(id) FROM generations", [], |r| r.get::<_, i64>(0))?)).unwrap();
    let path = PathBuf::from(core.download(mine, 300).unwrap());
    assert_eq!(path, folder.join(format!("2026-11-07_0220_{mine}.mp4")));
    assert_eq!(std::fs::read(&path).unwrap(), b"made here");
}

// ---------- Show in folder ----------

#[test]
fn show_in_folder_finds_the_downloaded_file_and_has_explorer_select_it() {
    let (_dir, core) = core();
    // a comma in the folder name: Explorer splits an unquoted path there
    one_done(&core, "Spring, final cut", &[b"v"]);
    assert_eq!(core.downloaded_file(1).unwrap_err(), "This video is not downloaded yet.");
    assert_eq!(core.downloaded_file(99).unwrap_err(), "That video does not exist.");

    let saved = PathBuf::from(core.download(1, 0).unwrap());
    let file = core.downloaded_file(1).unwrap();
    assert_eq!(file, saved);
    assert!(file.is_absolute());
    // Explorer opens the folder with the file selected: "/select," then the path, quoted, as its own argument; no shell
    let cmd = takes_app_core::download::reveal_command(&file);
    assert_eq!(cmd.get_program(), "explorer.exe");
    let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(args, ["/select,".to_string(), format!("\"{}\"", file.display())]);

    // a path kept with forward slashes still reaches Explorer with the system's separators
    let slashed = saved.to_string_lossy().replace('\\', "/");
    core.db.write(|db| Ok(db.conn().execute("UPDATE generations SET download_path = ?1 WHERE id = 1", [&slashed])?)).unwrap();
    let file = core.downloaded_file(1).unwrap();
    assert!(!file.to_string_lossy().contains('/'), "{}", file.display());
    assert_eq!(file, saved);

    // the file was moved or deleted since: a sentence, and nothing for Explorer
    std::fs::remove_file(&saved).unwrap();
    assert_eq!(core.downloaded_file(1).unwrap_err(), "The downloaded file is not there any more. Download it again.");
}
